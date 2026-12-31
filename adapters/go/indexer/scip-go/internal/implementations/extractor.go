package impls

import (
	"fmt"
	"go/types"
	"log/slog"
	"maps"
	"slices"

	"github.com/scip-code/scip-go/internal/loader"
	"github.com/scip-code/scip-go/internal/lookup"
	"github.com/scip-code/scip-go/internal/newtypes"
	"github.com/scip-code/scip/bindings/go/scip"
	"golang.org/x/tools/go/packages"
	"golang.org/x/tools/go/types/typeutil"
)

type Extractor struct {
	global *lookup.Global
	// The packages by path whose symbols stand for every result of checking them.
	project, all   loader.PackageLookup
	methodSetCache typeutil.MethodSetCache

	extracted map[*packages.Package]defs
	// The symbols of the types of other modules.
	remote map[string]*scip.SymbolInformation
	// Every symbol that can have relationships.
	symbols map[*scip.SymbolInformation]struct{}
}

func NewExtractor(global *lookup.Global, project, all loader.PackageLookup) *Extractor {
	return &Extractor{
		global:    global,
		project:   project,
		all:       all,
		extracted: map[*packages.Package]defs{},
		remote:    map[string]*scip.SymbolInformation{},
		symbols:   map[*scip.SymbolInformation]struct{}{},
	}
}

// defs holds named types with methods.
type defs struct{ concretes, interfaces []*ImplDef }

func (d defs) all() []*ImplDef { return slices.Concat(d.concretes, d.interfaces) }

func (d *defs) add(def *ImplDef) {
	if types.IsInterface(def.Named) {
		d.interfaces = append(d.interfaces, def)
	} else {
		d.concretes = append(d.concretes, def)
	}
}

func (e *Extractor) isProject(id newtypes.PackageID) bool {
	_, ok := e.project[id]
	return ok
}

// Extract returns the package-level types of a package that have methods. Of a package outside the
// project these are the exported ones.
func (e *Extractor) Extract(pkg *packages.Package) defs {
	if found, ok := e.extracted[pkg]; ok {
		return found
	}
	var found defs
	switch {
	case pkg.Name == "builtin":
	case pkg.Types == nil:
		slog.Warn("No types for package", "path", pkg.PkgPath)
	default:
		scope := pkg.Types.Scope()
		for _, name := range scope.Names() {
			typeName, ok := scope.Lookup(name).(*types.TypeName)
			if !ok {
				continue
			}
			named, ok := typeName.Type().(*types.Named)
			if !ok {
				continue
			}
			if sym := e.symbol(newtypes.GetID(pkg), typeName); sym != nil {
				e.classify(named, sym, &found)
			}
		}
	}
	e.extracted[pkg] = found
	return found
}

func (e *Extractor) symbol(id newtypes.PackageID, typeName *types.TypeName) *scip.SymbolInformation {
	if pkg, ok := e.project[id]; ok {
		if pkgSymbols := e.global.GetPackage(pkg); pkgSymbols != nil {
			if sym, ok := pkgSymbols.Get(typeName.Pos()); ok {
				return sym
			}
		}
		slog.Debug("No symbol for package-level named type", "package", id, "id", typeName.Id())
		return nil
	}
	pkg := e.all[id]
	if pkg == nil || !typeName.Exported() {
		return nil
	}
	symbol := e.global.Composer().Compose(pkg, typeName)
	if symbol == "" {
		return nil
	}
	if e.remote[symbol] == nil {
		e.remote[symbol] = &scip.SymbolInformation{Symbol: symbol}
	}
	return e.remote[symbol]
}

// withOwnParameters returns a generic type with its own parameters for arguments. The methods of the
// declared type have type parameters of their own each, and those of this one all have the type's.
func withOwnParameters(named *types.Named) *types.Named {
	params := named.TypeParams()
	if params.Len() == 0 || types.IsInterface(named) {
		return named
	}
	args := make([]types.Type, 0, params.Len())
	for param := range params.TypeParams() {
		args = append(args, param)
	}
	instance, err := types.Instantiate(nil, named, args, false)
	if err != nil {
		return named
	}
	return instance.(*types.Named)
}

func (e *Extractor) classify(named *types.Named, sym *scip.SymbolInformation, found *defs) {
	methods := typeutil.IntuitiveMethodSet(withOwnParameters(named), &e.methodSetCache)
	if len(methods) == 0 {
		return
	}

	methodSymbols := map[methodID]*scip.SymbolInformation{}
	for _, method := range methods {
		sym, ok, err := e.global.GetSymbolOfObject(method.Obj())
		if err != nil {
			slog.Debug(fmt.Sprintf("Error while looking for symbol %s | %s", err, method.Obj()))
			continue
		}
		if !ok {
			continue
		}

		methodSymbols[methodID(method.Obj().Id())] = sym
		e.symbols[sym] = struct{}{}
	}
	e.symbols[sym] = struct{}{}

	impl := &ImplDef{
		Symbol:  sym,
		Named:   named,
		Methods: methodSymbols,
	}
	impl.setMethods(methods)
	found.add(impl)
}

// canonicalize brings the relationships of every symbol into their order, once each. It returns
// the types of other modules that have one.
func (e *Extractor) canonicalize() []*scip.SymbolInformation {
	for sym := range e.symbols {
		sym.Relationships = scip.CanonicalizeRelationships(sym.Relationships)
	}
	var remote []*scip.SymbolInformation
	for _, symbol := range slices.Sorted(maps.Keys(e.remote)) {
		if len(e.remote[symbol].Relationships) > 0 {
			remote = append(remote, e.remote[symbol])
		}
	}
	return remote
}
