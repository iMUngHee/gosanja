package loader

import (
	"fmt"
	"go/ast"
	"log/slog"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"

	"github.com/scip-code/scip-go/internal/config"
	"github.com/scip-code/scip-go/internal/newtypes"
	"golang.org/x/mod/modfile"
	"golang.org/x/mod/module"
	"golang.org/x/mod/semver"
	"golang.org/x/tools/go/packages"
)

type PackageLookup map[newtypes.PackageID]*packages.Package

// Views groups the packages that were type-checked against one another. The first view holds the
// packages without tests. A package with tests is checked again with them, and so is what lies
// between it and its external tests. Each package under test has a view with these results.
// Types of different views are not identical, even for one declaration.
type Views []PackageLookup

var loadMode = packages.NeedExportFile |
	packages.NeedForTest |
	packages.NeedImports |
	packages.NeedSyntax |
	packages.NeedTypes |
	packages.NeedTypesInfo |
	packages.NeedModule |
	packages.NeedName

func getConfig(root string, opts config.IndexOpts) *packages.Config {
	return &packages.Config{
		Context: opts.Context,
		Env:     opts.ChildEnv,
		Mode:    loadMode,
		Dir:     root,
		Logf:    func(format string, a ...any) { slog.Debug(fmt.Sprintf(format, a...)) },

		// Load test files for matched patterns. This only affects the project's own
		// packages; dependencies are loaded transitively via imports, so their tests
		// are never included.
		Tests: !opts.SkipTests,
	}
}

func addImportsToPkgs(pkgLookup PackageLookup, opts *config.IndexOpts, pkg *packages.Package) {
	// NOTE(id: special-test-handling): When Go code is compiled, tests
	// have special support. There are two forms of adding tests:
	//
	// - Having _test.go files with 'package mypkg' (white-box testing)
	// - Having _test.go files with 'package mypkg_test' (black-box testing)
	//
	// When using the white-box testing approach, the compiler ends up loading
	// two different packages, 'mypkg' and 'mypkg.test', with the latter also
	// including _test.go files with 'package mypkg'. Hence, if 'mypkg.test'
	// exists, then it will have the same PkgPath as 'mypkg', but it may have
	// more files.
	//
	// If it does have more files, then prefer it over the base package.
	// Ideally, we would check that we're actually using a '.test' package,
	// but the IDs are meant to be treated opaquely, so there is no reasonable
	// API to detect this.
	//
	// Apart from the special "_test" suffix, using different package names within
	// the same directory is an error, so we don't need to worry about accidentally
	// dropping information if there are unrelated packages at the same path.
	if gotPkg, ok := pkgLookup[newtypes.GetID(pkg)]; ok && len(pkg.Syntax) <= len(gotPkg.Syntax) {
		return
	}

	// Drop syntax files that the parser couldn't recover a package position
	// for (e.g. unparseable files in a directory with conflicting packages).
	// They have no usable position in pkg.Fset, so any indexer call that does
	// pkg.Fset.File(f.Package).Name() would panic on a nil *token.File.
	pkg.Syntax = slices.DeleteFunc(pkg.Syntax, func(f *ast.File) bool {
		return pkg.Fset == nil || pkg.Fset.File(f.Package) == nil
	})

	normalizePackage(opts, pkg)
	pkgLookup[newtypes.GetID(pkg)] = pkg

	for _, imp := range pkg.Imports {
		addImportsToPkgs(pkgLookup, opts, imp)
	}
}

func newViews(roots []*packages.Package) Views {
	tests := map[string]PackageLookup{"": {}}
	for _, root := range roots {
		if tests[root.ForTest] == nil {
			tests[root.ForTest] = PackageLookup{}
		}
		tests[root.ForTest].add(root)
	}
	views := make(Views, 0, len(tests))
	for _, test := range slices.Sorted(maps.Keys(tests)) {
		views = append(views, tests[test])
	}
	return views
}

// add adds a package and everything that it imports. Of two packages with one path, which a
// packages driver can report without saying that one is for a test, the one with more files stays.
func (view PackageLookup) add(pkg *packages.Package) {
	id := newtypes.GetID(pkg)
	if known, ok := view[id]; ok && len(pkg.Syntax) <= len(known.Syntax) {
		return
	}
	view[id] = pkg
	for _, imported := range pkg.Imports {
		view.add(imported)
	}
}

func LoadPackages(
	opts config.IndexOpts,
	moduleRoot string,
) (PackageLookup, PackageLookup, Views, error) {
	// Force a module version, even if it's just a dot for non-cross repo look ups.
	if opts.ModuleVersion == "" {
		opts.ModuleVersion = "."
	}

	allPackages := make(PackageLookup)
	allPackages["builtin"] = &packages.Package{
		Name:    "builtin",
		PkgPath: "builtin",
		Module: &packages.Module{
			Path:    "github.com/golang/go/src/builtin",
			Version: opts.GoStdlibVersion,
		},
	}
	projectPackages := make(PackageLookup)

	cfg := getConfig(moduleRoot, opts)
	patterns := opts.PackagePatterns
	if len(patterns) == 0 {
		patterns = append(patterns, "./...")
		slog.Warn("No target patterns provided using default './...'")
	}

	load := opts.Load
	if load == nil {
		load = packages.Load
	}
	pkgs, err := load(cfg, patterns...)
	if err != nil {
		return nil, nil, nil, err
	}

	roots := make([]*packages.Package, 0, len(pkgs))
	for _, pkg := range pkgs {
		// Generated test runners import testing/internal/testdeps.
		if pkg.Name == "main" && pkg.Imports["testing/internal/testdeps"] != nil {
			continue
		}
		addImportsToPkgs(allPackages, &opts, pkg)
		projectPackages[newtypes.GetID(pkg)] = allPackages[newtypes.GetID(pkg)]
		roots = append(roots, pkg)
	}
	return projectPackages, allPackages, newViews(roots), nil
}

func isStandardLib(pkg *packages.Package) bool {
	return pkg.Module == nil || pkg.Module.Path == "std"
}

func normalizePackage(opts *config.IndexOpts, pkg *packages.Package) *packages.Package {
	// Name string = "template"
	// PkgPath string = "github.com/alecthomas/template"
	// Module:
	//		Path string = "github.com/alecthomas/template"
	//		Version string = "v0.0.0-20190718012654-fb15b899a751"

	if opts.IsGoPackagesDriverSet {
		// As of golang.org/x/tools v0.26, the JSON object for representing packages
		// does not have a Module field:
		//   https://github.com/golang/tools/blob/v0.26.0/go/packages/packages.go#L609-L627
		// which means that cross-repo navigation may not work out-of-the-box
		// for 3rd party build systems like Bazel, Buck2, Please etc. using GOPACKAGESDRIVER
		pkg.Module = &packages.Module{
			Path:    ".",
			Version: ".",
		}

		if opts.ModulePath != "" {
			pkg.Module.Path = opts.ModulePath
		}

		if opts.ModuleVersion != "" {
			pkg.Module.Version = opts.ModuleVersion
		}

		return pkg
	}

	if isStandardLib(pkg) || opts.IsIndexingStdlib {
		pkg.Module = &packages.Module{
			Path:    "github.com/golang/go/src",
			Version: opts.GoStdlibVersion,
		}

		// When indexing the standard library, all packages are prefixed with `std/`.
		//
		// We strip that to standardize all the libraries to make sure we are able to jump-to-definition
		// of the standard library.
		pkg.PkgPath = strings.TrimPrefix(pkg.PkgPath, "std/")
	} else {
		if pkg.Module == nil {
			slog.Warn("Package has nil Module, using fallback",
				"package", pkg.PkgPath)

			pkg.Module = &packages.Module{
				Path:    ".",
				Version: ".",
			}
		}
	}

	// Follow replaced modules
	if pkg.Module.Replace != nil {
		pkg.Module = pkg.Module.Replace

		// Local replaces for local files can have this happen,
		// so short circuit the check here (the following versions should not be able to fail)
		if pkg.Module.Version == "" {
			pkg.Module.Version = opts.ModuleVersion
		}
	}

	// Replace **local** directives with the resolved go package.
	// Attempt to parse the go.mod file (with the builtin `modfile` package) and
	// then update the module path appropriately
	if strings.HasPrefix(pkg.Module.Path, ".") {
		if pkg.Module.GoMod != "" {
			contents, err := os.ReadFile(pkg.Module.GoMod)

			if err != nil {
				slog.Debug(fmt.Sprintf("Failed to read go mod file: %s", err))
			} else {
				parsed, err := modfile.ParseLax(pkg.Module.GoMod, contents, nil)
				if err != nil {
					slog.Debug(fmt.Sprintf("Failed to parse go mod file: %s", err))
				}

				slog.Debug(fmt.Sprintf("[scip.loader] Replacing module path: '%s' with '%s'", pkg.Module.Path, parsed.Module.Mod.Path))
				pkg.Module.Path = parsed.Module.Mod.Path

				// If we have a version specified in this go.mod, we'll use that.
				// Otherwise we'll fall back to whatever the version was previous set to.
				if parsed.Module.Mod.Version != "" {
					slog.Debug(fmt.Sprintf("[scip.loader] Replacing module version: '%s' with '%s'", pkg.Module.Version, parsed.Module.Mod.Version))
					pkg.Module.Version = parsed.Module.Mod.Version
				}
			}
		}
	}

	if pkg.Module.Path == "" {
		pkg.Module.Path = "."
	}

	if pkg.Module.Version == "" {
		if pkg.Module.Main || isNestedDir(pkg.Module.Dir, opts.ModuleRoot) {
			pkg.Module.Version = opts.ModuleVersion
		} else {
			slog.Debug(fmt.Sprintf(
				"Unknown version for userland package: %s %s",
				pkg.Module.Path,
				opts.ModulePath,
			))

			pkg.Module.Version = "."
		}
	} else if module.IsPseudoVersion(pkg.Module.Version) {
		// Unpublished versions of dependencies have pseudo-versions in go.mod.
		// When the dependency itself is indexed, only the revision will be used.
		// For correct cross-repo navigation to such dependencies, only use
		// the revision from a pseudo-version.
		rev, err := module.PseudoVersionRev(pkg.Module.Version)
		if err != nil {
			slog.Debug(fmt.Sprintf(
				"Unable to find rev from pseudo-version: %s %s",
				pkg.Module.Path,
				pkg.Module.Version,
			))
		} else {
			pkg.Module.Version = rev
		}
	} else if build := semver.Build(pkg.Module.Version); build != "" {
		// The revision can also have build metadata following a `+`. Drop that,
		// similar to official Go tooling. (https://go.dev/ref/mod#versions)
		// > The build metadata suffix is ignored for the purpose of comparing versions
		pkg.Module.Version = strings.TrimSuffix(pkg.Module.Version, build)
	}

	return pkg
}

// isNestedDir returns true if either directory is a subdirectory of the other.
// This detects workspace sibling modules (e.g. go.work) that live in the same
// repository but have different VCS import paths.
func isNestedDir(dirA, dirB string) bool {
	if dirA == "" || dirB == "" {
		return false
	}
	if rel, err := filepath.Rel(dirA, dirB); err == nil && filepath.IsLocal(rel) {
		return true
	}
	if rel, err := filepath.Rel(dirB, dirA); err == nil && filepath.IsLocal(rel) {
		return true
	}
	return false
}
