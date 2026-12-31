package index

import (
	"bytes"
	_ "embed"
	"go/ast"
	"go/token"
	"log/slog"
	"maps"
	"net/url"
	"os"
	"slices"
	"sort"
	"strings"
	"unicode/utf8"

	"github.com/scip-code/scip-go/internal/config"
	"github.com/scip-code/scip-go/internal/document"
	impls "github.com/scip-code/scip-go/internal/implementations"
	"github.com/scip-code/scip-go/internal/loader"
	"github.com/scip-code/scip-go/internal/lookup"
	"github.com/scip-code/scip-go/internal/newtypes"
	"github.com/scip-code/scip-go/internal/symbols"
	"github.com/scip-code/scip-go/internal/visitors"
	"github.com/scip-code/scip/bindings/go/scip"
	"golang.org/x/tools/go/packages"
	"google.golang.org/protobuf/proto"
)

//go:embed version.txt
var versionFile string
var ScipGoVersion = strings.TrimSpace(versionFile)

func GetPackages(opts config.IndexOpts) (current []newtypes.PackageID, deps []newtypes.PackageID, err error) {
	pkgs, pkgLookup, err := loader.LoadPackages(opts, opts.ModuleRoot)
	if err != nil {
		return nil, nil, err
	}

	for name := range pkgs {
		current = append(current, name)
	}

	sort.Slice(current, func(i, j int) bool {
		return current[i] < current[j]
	})

	for name := range pkgLookup {
		deps = append(deps, name)
	}

	sort.Slice(deps, func(i, j int) bool {
		return deps[i] < deps[j]
	})

	return
}

func ListMissing(opts config.IndexOpts) (missing []string, err error) {
	projectPackages, _, err := loader.LoadPackages(opts, opts.ModuleRoot)
	if err != nil {
		return nil, err
	}

	composer := symbols.NewComposer(opts.ModuleRoot, opts.ModuleVersion)
	globalSymbols := lookup.NewGlobalSymbols(composer)

	pathToDocuments := map[string]*document.Document{}
	for _, pkg := range projectPackages {
		visitors.VisitPackageSyntax(
			opts.ModuleRoot, pkg, pathToDocuments, globalSymbols)
	}

	for _, pkg := range projectPackages {
		for _, f := range pkg.Syntax {
			docName := pkg.Fset.File(f.Package).Name()
			if _, ok := pathToDocuments[docName]; !ok {
				missing = append(missing, docName)
			}
		}
	}

	return missing, nil
}

func Index(writer func(proto.Message) error, opts config.IndexOpts) error {
	// Emit Metadata.
	//   NOTE: Must be the first field emitted
	projectRoot := url.URL{Scheme: "file", Path: opts.ModuleRoot}
	if err := writer(&scip.Metadata{
		Version: scip.ProtocolVersion_UnspecifiedProtocolVersion,
		ToolInfo: &scip.ToolInfo{
			Name:      "scip-go",
			Version:   ScipGoVersion,
			Arguments: opts.Arguments,
		},
		ProjectRoot:          projectRoot.String(),
		TextDocumentEncoding: scip.TextEncoding_UTF8,
	}); err != nil {
		return err
	}

	projectPackages, allPackages, err := loader.LoadPackages(opts, opts.ModuleRoot)
	if err != nil {
		return err
	}

	var externalSymbols []*scip.SymbolInformation
	pathToDocument, globalSymbols := indexVisitPackages(opts, projectPackages, allPackages)
	if !opts.SkipImplementations {
		implSymbols, err := impls.AddImplementationRelationships(
			projectPackages, allPackages, impls.NewExtractor(globalSymbols),
		)
		if err != nil {
			return err
		}
		externalSymbols = implSymbols
	}

	pkgIDs := slices.Sorted(maps.Keys(projectPackages))
	for _, ID := range pkgIDs {
		pkg := projectPackages[ID]
		pkgSymbols := globalSymbols.GetPackage(pkg)

		for _, file := range pkg.Syntax {
			doc := pathToDocument[pkg.Fset.File(file.Package).Name()]
			if doc == nil {
				continue
			}

			// If possible, any state required for created a scip document
			// should be contained in the visitor. This makes sure that we can
			// garbage collect everything that's there after each loop,
			// rather than holding on to every occurrence and piece of data
			visitor := visitors.NewFileVisitor(
				doc,
				pkg,
				file,
				pkgSymbols,
				globalSymbols,
			)

			// Traverse the file
			ast.Walk(visitor, file)

			// Write the document
			if err := writer(visitor.ToScipDocument()); err != nil {
				return err
			}
		}
	}

	// Emit external symbols for remote types that implement local interfaces
	for _, sym := range externalSymbols {
		if err := writer(sym); err != nil {
			return err
		}
	}

	return nil
}

func indexVisitPackages(
	opts config.IndexOpts,
	projectPackages loader.PackageLookup,
	allPackages loader.PackageLookup,
) (map[string]*document.Document, *lookup.Global) {
	pathToDocuments := map[string]*document.Document{}

	composer := symbols.NewComposer(opts.ModuleRoot, opts.ModuleVersion)
	globalSymbols := lookup.NewGlobalSymbols(composer)
	for _, pkg := range allPackages {
		globalSymbols.SetPkgSymbol(pkg)
	}

	lookupIDs := slices.Sorted(maps.Keys(projectPackages))

	// Visit project packages to collect definition sites. Dependency packages
	// skip syntax visiting; their symbols are composed on demand.
	for _, pkgID := range lookupIDs {
		pkg := projectPackages[pkgID]
		slog.Debug("Visiting package", "path", pkg.PkgPath)
		visitors.VisitPackageSyntax(opts.ModuleRoot, pkg, pathToDocuments, globalSymbols)

		// A package may have no parsed source files (e.g. a directory
		// that only contains *_test.go files belonging to an external
		// "*_test" package). There is nothing to attach package symbol
		// information or occurrences to, so skip it.
		if len(pkg.Syntax) == 0 {
			continue
		}

		pkgSymbol, _ := globalSymbols.GetPkgSymbol(pkg)

		symInfo := &scip.SymbolInformation{
			Symbol:        pkgSymbol,
			Kind:          scip.SymbolInformation_Package,
			DisplayName:   pkg.Name,
			Documentation: findPackageDocs(pkg),
			SignatureDocumentation: &scip.Signature{
				Language: "go",
				Text:     "package " + pkg.Name,
			},
		}
		firstFile := pkg.Syntax[0]
		firstDoc := pathToDocuments[pkg.Fset.File(firstFile.Package).Name()]
		firstDoc.SetSymbolInformation(firstFile.Name.NamePos, symInfo)

		for _, f := range pkg.Syntax {
			doc := pathToDocuments[pkg.Fset.File(f.Package).Name()]
			position := pkg.Fset.PositionFor(f.Name.NamePos, false)

			// The package extends over all declarations of the file, so that a reference outside
			// each of them, such as an import, belongs to the package.
			end := declarationsEnd(pkg, f)
			extent := scip.Range{End: scip.Position{Line: int32(end.Line - 1), Character: int32(end.Column - 1)}}

			doc.PackageOccurrence = &scip.Occurrence{
				TypedRange:          symbols.RangeFromName(position, f.Name.Name, false).AsTypedRange(),
				TypedEnclosingRange: extent.AsTypedEnclosingRange(),
				Symbol:              pkgSymbol,
				SymbolRoles:         int32(scip.SymbolRole_Definition),
			}
		}
	}

	return pathToDocuments, globalSymbols
}

// declarationsEnd returns where the last declaration of a file ends. An unfinished one has an
// end that the text does not hold: past the file, or after its last line end, where a token.File
// counts no line. The text up to there then tells where its last line ends.
func declarationsEnd(pkg *packages.Package, f *ast.File) token.Position {
	last := f.Name.End()
	if n := len(f.Decls); n > 0 {
		last = f.Decls[n-1].End()
	}
	file := pkg.Fset.File(f.Package)
	broken := slices.ContainsFunc(pkg.Errors, func(err packages.Error) bool {
		return err.Kind == packages.ParseError
	})
	if broken {
		text, err := os.ReadFile(file.Name())
		if err != nil || len(text) != file.Size() {
			return file.PositionFor(f.Name.End(), false)
		}
		// The parser ends a declaration without its closing bracket one byte into the next
		// token, which can be inside a character.
		end := min(file.Offset(last), len(text))
		for end < len(text) && !utf8.RuneStart(text[end]) {
			end++
		}
		last = file.Pos(len(bytes.TrimRight(text[:end], " \t\r\n")))
	}
	return file.PositionFor(last, false)
}
