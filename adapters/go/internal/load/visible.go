package load

import (
	"go/token"
	"go/types"

	"golang.org/x/tools/go/packages"
)

// exposeDependencies leaves of every dependency what the packages of pkgs can see. A directly
// imported package keeps its scope, and so does one of pkgs that was checked again for a test. Any
// other package keeps the types that the exported objects of the directly imported ones lead to.
func exposeDependencies(pkgs []*packages.Package) {
	roots, direct := map[*packages.Package]bool{}, map[*packages.Package]bool{}
	paths := map[string]bool{}
	for _, pkg := range pkgs {
		roots[pkg] = true
		paths[pkg.PkgPath] = true
		for _, imp := range pkg.Imports {
			direct[imp] = true
		}
	}
	reached := reach{seen: map[types.Type]bool{}, names: map[*types.Package]map[string]*types.TypeName{}}
	for pkg := range direct {
		if roots[pkg] || pkg.Types == nil {
			continue
		}
		scope := pkg.Types.Scope()
		for _, name := range scope.Names() {
			if token.IsExported(name) {
				reached.object(scope.Lookup(name))
			}
		}
	}
	packages.Visit(pkgs, nil, func(pkg *packages.Package) {
		if roots[pkg] {
			return
		}
		pkg.Syntax, pkg.TypesInfo = nil, nil
		if direct[pkg] || paths[pkg.PkgPath] || pkg.Types == nil {
			return
		}
		visible := types.NewPackage(pkg.PkgPath, pkg.Name)
		for _, name := range reached.names[pkg.Types] {
			visible.Scope().Insert(name)
		}
		pkg.Types = visible
	})
}

// reach collects the package-level type names a set of objects leads to.
type reach struct {
	seen  map[types.Type]bool
	names map[*types.Package]map[string]*types.TypeName
}

func (r *reach) object(obj types.Object) {
	if name, ok := obj.(*types.TypeName); ok && obj.Pkg() != nil && obj.Parent() == obj.Pkg().Scope() {
		if r.names[obj.Pkg()] == nil {
			r.names[obj.Pkg()] = map[string]*types.TypeName{}
		}
		r.names[obj.Pkg()][name.Name()] = name
	}
	r.typ(obj.Type())
}

func (r *reach) tuple(t *types.Tuple) {
	for v := range t.Variables() {
		r.typ(v.Type())
	}
}

func (r *reach) params(list *types.TypeParamList) {
	for p := range list.TypeParams() {
		r.typ(p.Constraint())
	}
}

func (r *reach) args(list *types.TypeList) {
	for t := range list.Types() {
		r.typ(t)
	}
}

func (r *reach) typ(t types.Type) {
	if t == nil || r.seen[t] {
		return
	}
	r.seen[t] = true
	switch t := t.(type) {
	case *types.Alias:
		r.object(t.Obj())
		r.params(t.TypeParams())
		r.args(t.TypeArgs())
		r.typ(t.Rhs())
	case *types.Named:
		r.args(t.TypeArgs())
		if origin := t.Origin(); origin != t {
			r.typ(origin)
			return
		}
		r.object(t.Obj())
		r.params(t.TypeParams())
		r.typ(t.Underlying())
		for m := range t.Methods() {
			r.typ(m.Type())
		}
	case *types.Pointer:
		r.typ(t.Elem())
	case *types.Slice:
		r.typ(t.Elem())
	case *types.Array:
		r.typ(t.Elem())
	case *types.Chan:
		r.typ(t.Elem())
	case *types.Map:
		r.typ(t.Key())
		r.typ(t.Elem())
	case *types.Struct:
		for f := range t.Fields() {
			r.typ(f.Type())
		}
	case *types.Signature:
		r.params(t.TypeParams())
		r.params(t.RecvTypeParams())
		r.tuple(t.Params())
		r.tuple(t.Results())
	case *types.Interface:
		for m := range t.ExplicitMethods() {
			r.typ(m.Type())
		}
		for e := range t.EmbeddedTypes() {
			r.typ(e)
		}
	case *types.Union:
		for term := range t.Terms() {
			r.typ(term.Type())
		}
	}
}
