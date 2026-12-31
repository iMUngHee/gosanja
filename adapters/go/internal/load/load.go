// Package load loads Go packages with their syntax and types and compiles none of them.
package load

import (
	"errors"
	"fmt"
	"go/ast"
	"go/parser"
	"go/scanner"
	"go/token"
	"go/types"
	"io/fs"
	"os"
	"runtime"
	"sync"
	"sync/atomic"

	"golang.org/x/tools/go/packages"
)

const (
	// metadata is what the type check needs of the go command. None of it compiles a package.
	// The embedded files are asked for because the go command then reports a pattern that
	// matches none, as it does when it compiles. Of a package that has an error or depends on
	// one, the go command does not list the compiled files, and packages.Load takes the files
	// that NeedFiles asks for.
	metadata = packages.NeedName | packages.NeedFiles | packages.NeedImports | packages.NeedDeps |
		packages.NeedCompiledGoFiles | packages.NeedEmbedFiles | packages.NeedTypesSizes |
		packages.NeedModule
	checked = packages.NeedSyntax | packages.NeedTypes | packages.NeedTypesInfo
)

// Packages is packages.Load with the syntax, types and errors of the packages the patterns name.
//
// For these, packages.Load reads the types of every dependency from export data, and the go
// command compiles all of them to make it, the standard library included. Packages takes the
// types from the declarations in their sources instead. A dependency the adapter cannot read
// that way, such as one in a newer Go than its own, makes it load everything as packages.Load
// does.
//
// A dependency keeps no syntax. Of its types it shows what exposeDependencies describes. The
// configuration needs a Context.
func Packages(cfg *packages.Config, patterns ...string) ([]*packages.Package, error) {
	listing := *cfg
	listing.Mode = cfg.Mode&^(checked|packages.NeedExportFile) | metadata
	if listing.Fset == nil {
		listing.Fset = token.NewFileSet()
	}
	pkgs, err := packages.Load(&listing, patterns...)
	if err != nil {
		return nil, err
	}
	if !check(&listing, pkgs) {
		compiling := *cfg
		compiling.Mode |= metadata&^packages.NeedDeps | checked
		return packages.Load(&compiling, patterns...)
	}
	exposeDependencies(pkgs)
	return pkgs, listing.Context.Err()
}

// check gives every package its types, imports first, and the named packages their syntax and
// errors. It reports whether every dependency from outside the main module was read without one.
func check(cfg *packages.Config, named []*packages.Package) bool {
	units := map[*packages.Package]*unit{}
	sources := map[string]*source{}
	var ready []*unit
	packages.Visit(named, nil, func(pkg *packages.Package) {
		u := &unit{pkg: pkg}
		units[pkg] = u
		u.unchecked.Store(int32(len(pkg.Imports)))
		for _, imp := range pkg.Imports {
			units[imp].importers = append(units[imp].importers, u)
		}
		if len(pkg.Imports) == 0 {
			ready = append(ready, u)
		}
	})
	for _, pkg := range named {
		units[pkg].named = true
	}
	for pkg, u := range units {
		for _, name := range pkg.CompiledGoFiles {
			if sources[name] == nil {
				sources[name] = &source{name: name}
			}
			sources[name].full = sources[name].full || u.named
			sources[name].unread.Add(1)
		}
	}

	var unreadable atomic.Bool
	var running sync.WaitGroup
	slots := make(chan struct{}, runtime.GOMAXPROCS(0))
	var start func(*unit)
	start = func(u *unit) {
		running.Go(func() {
			slots <- struct{}{}
			if cfg.Context.Err() == nil && !u.check(cfg.Fset, sources) {
				unreadable.Store(true)
			}
			<-slots
			for _, importer := range u.importers {
				if importer.unchecked.Add(-1) == 0 {
					start(importer)
				}
			}
		})
	}
	for _, u := range ready {
		start(u)
	}
	running.Wait()
	return !unreadable.Load()
}

// unit is a package in the import graph.
type unit struct {
	pkg       *packages.Package
	named     bool // a pattern names it
	importers []*unit
	unchecked atomic.Int32 // imports without types so far
}

// check reports whether the package's types can stand for the compiler's. Errors in the main
// module are the project's own and do not decide it.
func (u *unit) check(fset *token.FileSet, sources map[string]*source) bool {
	pkg := u.pkg
	pkg.Fset = fset
	if pkg.PkgPath == "unsafe" {
		pkg.Types = types.Unsafe
		return true
	}
	pkg.Types = types.NewPackage(pkg.PkgPath, pkg.Name)
	failed := false
	report := func(err error) {
		failed = true
		if u.named {
			record(pkg, err)
		}
	}
	var files []*ast.File
	for _, name := range pkg.CompiledGoFiles {
		file, err := sources[name].read(fset)
		if err != nil {
			report(err)
		}
		if file != nil {
			files = append(files, file)
		}
	}
	conf := types.Config{
		Importer:         importer{pkg},
		IgnoreFuncBodies: !u.named,
		Sizes:            pkg.TypesSizes,
		Error:            report,
	}
	if pkg.Module != nil && pkg.Module.GoVersion != "" {
		conf.GoVersion = "go" + pkg.Module.GoVersion
	}
	if u.named {
		pkg.Syntax = files
		pkg.TypesInfo = &types.Info{
			Types:        map[ast.Expr]types.TypeAndValue{},
			Defs:         map[*ast.Ident]types.Object{},
			Uses:         map[*ast.Ident]types.Object{},
			Implicits:    map[ast.Node]types.Object{},
			Instances:    map[*ast.Ident]types.Instance{},
			Scopes:       map[ast.Node]*types.Scope{},
			Selections:   map[*ast.SelectorExpr]*types.Selection{},
			FileVersions: map[*ast.File]string{},
		}
	}
	err := types.NewChecker(&conf, fset, pkg.Types, pkg.TypesInfo).Files(files)
	if err != nil && !failed {
		report(err)
	}
	pkg.IllTyped = failed
	for _, imp := range pkg.Imports {
		pkg.IllTyped = pkg.IllTyped || imp.IllTyped
	}
	return !failed || pkg.Module != nil && pkg.Module.Main
}

// record adds an error in the forms packages.Load gives it.
func record(pkg *packages.Package, err error) {
	var path *fs.PathError
	var list scanner.ErrorList
	var typed types.Error
	switch {
	case errors.As(err, &path):
		pkg.Errors = append(pkg.Errors, packages.Error{Pos: path.Path + ":1", Msg: path.Err.Error(), Kind: packages.ParseError})
	case errors.As(err, &list):
		for _, e := range list {
			pkg.Errors = append(pkg.Errors, packages.Error{Pos: e.Pos.String(), Msg: e.Msg, Kind: packages.ParseError})
		}
	case errors.As(err, &typed):
		pkg.TypeErrors = append(pkg.TypeErrors, typed)
		pkg.Errors = append(pkg.Errors, packages.Error{Pos: typed.Fset.Position(typed.Pos).String(), Msg: typed.Msg, Kind: packages.TypeError})
	default:
		pkg.Errors = append(pkg.Errors, packages.Error{Pos: "-", Msg: err.Error()})
	}
}

// importer finds the packages that a package's sources import.
type importer struct{ pkg *packages.Package }

func (i importer) Import(path string) (*types.Package, error) {
	if path == "unsafe" {
		return types.Unsafe, nil
	}
	if imp := i.pkg.Imports[path]; imp != nil {
		return imp.Types, nil
	}
	return nil, fmt.Errorf("no metadata for %s", path)
}

// source is a file of one or more packages: a package and its test variant share the files that
// are no tests. It is parsed once, so that a definition has the same position in both.
type source struct {
	name   string
	full   bool         // a named package has it
	unread atomic.Int32 // packages still to read it
	parse  sync.Once
	file   *ast.File
	err    error
}

// read returns the file, which can be incomplete or nil beside an error. The last package to
// read it lets go of it.
func (s *source) read(fset *token.FileSet) (*ast.File, error) {
	s.parse.Do(func() {
		mode := parser.AllErrors | parser.SkipObjectResolution
		if s.full {
			mode = parser.AllErrors | parser.ParseComments
		}
		var text []byte
		if text, s.err = os.ReadFile(s.name); s.err == nil {
			s.file, s.err = parser.ParseFile(fset, s.name, text, mode)
		}
	})
	file, err := s.file, s.err
	if s.unread.Add(-1) == 0 {
		s.file = nil
	}
	return file, err
}
