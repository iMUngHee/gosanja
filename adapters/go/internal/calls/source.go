package calls

import (
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"path/filepath"
	"slices"
	"strings"

	"github.com/scip-code/scip/bindings/go/scip"
	"gosanja/adapters/go/internal/base"
	"gosanja/adapters/go/internal/contract"
	"gosanja/adapters/go/internal/scipindex"
)

// project is what the listing is compared with: the functions that the compiled packages
// declare, and their calls, each with the symbol that the index has for it.
type project struct {
	packages map[string]*pkg // by import path
	paths    map[string]*pkg // by the path in symbol names
	files    map[string]string
	calls    map[place][]*callSite
	symbols  map[string]bool // of the declarations
}

// declares reports whether one of the symbols is that of a function of the project.
func (p *project) declares(symbols []string) bool {
	return slices.ContainsFunc(symbols, func(symbol string) bool { return p.symbols[symbol] })
}

// pkg is a package without its tests.
type pkg struct {
	importPath string
	command    bool
	files      []string
	functions  map[string]*declaration
}

// declaration is a function or a method as written.
type declaration struct {
	pkg    *pkg
	name   string // as in symbol names, without type arguments
	anchor contract.Anchor
	symbol string // empty when the index has no definition here
	// listed says that the compiler emits it whatever the package does with it.
	listed bool
}

// callSite is a written call of a function that a name stands for.
type callSite struct {
	caller  *declaration
	col     uint32
	symbols []string // that the index refers to at the name
	started bool     // by a go or defer statement
}

// source is a parsed file of a package.
type source struct {
	file string
	fset *token.FileSet
	tree *ast.File
}

func readProject(root string, outcome base.Outcome) (*project, error) {
	p := &project{
		packages: map[string]*pkg{}, paths: map[string]*pkg{}, files: map[string]string{},
		calls: map[place][]*callSite{}, symbols: map[string]bool{},
	}
	index := names(outcome.Index)
	for _, listed := range outcome.Inventory.Packages {
		if !listed.Project() || listed.ForTest != "" || len(listed.GoFiles) == 0 {
			continue
		}
		own := &pkg{importPath: listed.ImportPath, command: listed.Name == "main", functions: map[string]*declaration{}}
		p.packages[own.importPath] = own
		p.paths[linkerPath(own.importPath)] = own
		var sources []source
		for _, name := range listed.GoFiles {
			file, ok := listed.RelativeFile(root, name)
			if !ok {
				continue
			}
			own.files = append(own.files, file)
			if outcome.Reads[file].Code != "" || !outcome.Documents[file] {
				continue
			}
			absolute := filepath.Join(listed.Dir, name)
			p.files[absolute] = file
			fset := token.NewFileSet()
			tree, err := parser.ParseFile(fset, absolute, nil, parser.SkipObjectResolution|parser.ParseComments)
			if err != nil {
				return nil, fmt.Errorf("the Go file %s changed during the run: %w", file, err)
			}
			sources = append(sources, source{file, fset, tree})
		}
		aliases := typeAliases(sources)
		for _, source := range sources {
			p.read(own, source, aliases, index[source.file])
		}
	}
	return p, nil
}

// typeAliases gives what the names stand for that the package declares as aliases.
func typeAliases(sources []source) map[string]ast.Expr {
	aliases := map[string]ast.Expr{}
	for _, source := range sources {
		for _, decl := range source.tree.Decls {
			if types, ok := decl.(*ast.GenDecl); ok && types.Tok == token.TYPE {
				for _, spec := range types.Specs {
					if spec := spec.(*ast.TypeSpec); spec.Assign.IsValid() {
						aliases[spec.Name.Name] = spec.Type
					}
				}
			}
		}
	}
	return aliases
}

// renamed gives the functions to which a `//go:linkname` directive gives another symbol.
func renamed(tree *ast.File) map[string]bool {
	names := map[string]bool{}
	for _, group := range tree.Comments {
		for _, comment := range group.List {
			if words := strings.Fields(comment.Text); len(words) == 3 && words[0] == "//go:linkname" {
				names[words[1]] = true
			}
		}
	}
	return names
}

func (p *project) read(own *pkg, from source, aliases map[string]ast.Expr, index map[position]*name) {
	file, renamed := from.file, renamed(from.tree)
	at := func(pos token.Pos) position {
		written := from.fset.PositionFor(pos, false)
		return position{uint32(written.Line - 1), uint32(written.Column - 1)}
	}
	for _, decl := range from.tree.Decls {
		fn, ok := decl.(*ast.FuncDecl)
		if !ok || fn.Name.Name == "_" {
			continue
		}
		start := at(fn.Name.Pos())
		d := &declaration{
			pkg: own, name: fn.Name.Name, anchor: contract.Anchor{File: file, Line: start.line, Col: start.col},
		}
		if definition := index[start]; definition != nil {
			d.symbol = definition.defines
			p.symbols[d.symbol] = true
		}
		switch {
		case fn.Recv != nil:
			receiver := receiverName(fn.Recv, aliases)
			if receiver == "" {
				continue
			}
			d.name = receiver + "." + d.name
			own.functions[d.name] = d
		case d.name != "init": // which no call names, and which a package can have several of
			d.listed = fn.Body != nil && fn.Type.TypeParams == nil && !renamed[d.name]
			own.functions[d.name] = d
		}
		if fn.Body == nil {
			continue
		}
		started := map[*ast.CallExpr]bool{}
		ast.Inspect(fn.Body, func(node ast.Node) bool {
			var call *ast.CallExpr
			switch node := node.(type) {
			case *ast.GoStmt:
				started[node.Call] = true
			case *ast.DeferStmt:
				started[node.Call] = true
			case *ast.CallExpr:
				call = node
			}
			if call == nil {
				return true
			}
			callee := calleeName(call.Fun)
			if callee == nil {
				return true
			}
			// The compiler places a call at its parenthesis.
			start, paren := at(callee.Pos()), at(call.Lparen)
			if reference := index[start]; reference != nil && start.line == paren.line {
				line := place{file, int(start.line) + 1}
				p.calls[line] = append(p.calls[line], &callSite{
					caller: d, col: start.col, symbols: reference.refers, started: started[call],
				})
			}
			return true
		})
	}
}

// receiverName gives the method's part before its name, `T` or `(*T)`, where T is no alias.
func receiverName(receivers *ast.FieldList, aliases map[string]ast.Expr) string {
	if len(receivers.List) != 1 {
		return ""
	}
	expr, pointer := receivers.List[0].Type, false
	for range len(aliases) + 2 { // a star and each alias once, since none can stand for itself
		switch written := generic(ast.Unparen(expr)).(type) {
		case *ast.StarExpr:
			expr, pointer = written.X, true
		case *ast.Ident:
			if aliases[written.Name] != nil {
				expr = aliases[written.Name]
				continue
			}
			if pointer {
				return "(*" + written.Name + ")"
			}
			return written.Name
		default:
			return ""
		}
	}
	return ""
}

// calleeName is the name that a call is written with, as in `f(x)`, `x.m()` and `pkg.F[T](x)`.
func calleeName(fun ast.Expr) *ast.Ident {
	switch fun := ast.Unparen(generic(ast.Unparen(fun))).(type) {
	case *ast.Ident:
		return fun
	case *ast.SelectorExpr:
		return fun.Sel
	}
	return nil
}

// generic takes type arguments off an expression.
func generic(expr ast.Expr) ast.Expr {
	switch indexed := expr.(type) {
	case *ast.IndexExpr:
		return indexed.X
	case *ast.IndexListExpr:
		return indexed.X
	}
	return expr
}

// position is a place in a file of the index, from 0, the column in bytes.
type position struct{ line, col uint32 }

// name is what the index records at one name.
type name struct {
	defines string
	refers  []string
}

// names gives the global symbols that the index has for each name of a file.
func names(index *scipindex.Index) map[string]map[position]*name {
	files := make(map[string]map[position]*name, len(index.Documents))
	for _, doc := range index.Documents {
		at := files[doc.RelativePath]
		if at == nil {
			at = map[position]*name{}
			files[doc.RelativePath] = at
		}
		for _, occ := range doc.Occurrences {
			span, ok := scipindex.OccurrenceRange(occ)
			if !ok || span[0] < 0 || span[1] < 0 || strings.HasPrefix(occ.Symbol, "local ") {
				continue
			}
			start := position{uint32(span[0]), uint32(span[1])}
			if at[start] == nil {
				at[start] = &name{}
			}
			if scip.SymbolRole_Definition.Matches(occ) {
				at[start].defines = occ.Symbol
			} else {
				at[start].refers = append(at[start].refers, occ.Symbol)
			}
		}
	}
	return files
}
