package impls

import (
	"go/types"
	"maps"
	"slices"
)

const (
	// maxParts bounds the comparison of two signatures and the size of the arguments for a type.
	// Code that does not compile can hold types without an end, and the arguments can double in
	// size with each parameter.
	maxParts = 10_000
	// maxAttempts bounds the choices for type parameters that nothing decides.
	maxAttempts = 64
)

// implementsForSome reports whether def implements iface for some type arguments that the
// constraints of both admit. The solver proposes arguments, and go/types decides about the types
// that result.
func implementsForSome(def, iface *ImplDef) bool {
	ids := slices.Sorted(maps.Keys(iface.signatures))
	for _, id := range ids {
		if def.signatures[id] == nil {
			return false
		}
	}
	s := &solver{
		bound: map[*types.TypeParam]types.Type{},
		same:  map[[2]*types.Interface]bool{},
	}
	s.params = slices.AppendSeq(s.params, def.Named.TypeParams().TypeParams())
	s.params = slices.AppendSeq(s.params, iface.Named.TypeParams().TypeParams())
	for _, id := range ids {
		s.parts = maxParts
		if !s.unify(def.signatures[id], iface.signatures[id]) {
			return false
		}
	}
	if !s.unifyCores() {
		return false
	}
	var open []*types.TypeParam
	for _, param := range s.params {
		if s.bound[param] == nil {
			open = append(open, param)
		}
	}
	s.attempts = maxAttempts
	return s.try(open, func() bool {
		s.parts = maxParts
		a := arguments{s, map[*example]types.Type{}}
		typ, ok := a.instantiate(def.Named)
		if !ok {
			return false
		}
		set, ok := a.instantiate(iface.Named)
		// An argument that was cut off can have methods that go/types takes for any others.
		return ok && s.parts >= 0 && implements(typ, set)
	})
}

// solver looks for type arguments with which the methods of one type are those of another.
type solver struct {
	params []*types.TypeParam
	// bound holds the arguments found so far, which can mention other parameters.
	bound map[*types.TypeParam]types.Type
	// Interface literals that are taken for identical while their methods are compared.
	same map[[2]*types.Interface]bool

	parts, attempts int // still allowed
}

// resolve follows the arguments of type parameters.
func (s *solver) resolve(t types.Type) types.Type {
	for {
		t = types.Unalias(t)
		param, ok := t.(*types.TypeParam)
		if !ok || s.bound[param] == nil {
			return t
		}
		t = s.bound[param]
	}
}

// unify binds type parameters so that x and y become identical.
func (s *solver) unify(x, y types.Type) bool {
	if s.parts--; s.parts < 0 {
		return false
	}
	x, y = s.resolve(x), s.resolve(y)
	if x == y {
		return true
	}
	if param, ok := x.(*types.TypeParam); ok {
		return s.bind(param, y)
	}
	if param, ok := y.(*types.TypeParam); ok {
		return s.bind(param, x)
	}
	switch x := x.(type) {
	case *types.Named:
		y, ok := y.(*types.Named)
		return ok && x.Origin() == y.Origin() && s.unifyLists(x.TypeArgs(), y.TypeArgs())
	case *types.Pointer:
		y, ok := y.(*types.Pointer)
		return ok && s.unify(x.Elem(), y.Elem())
	case *types.Slice:
		y, ok := y.(*types.Slice)
		return ok && s.unify(x.Elem(), y.Elem())
	case *types.Array:
		y, ok := y.(*types.Array)
		return ok && x.Len() == y.Len() && s.unify(x.Elem(), y.Elem())
	case *types.Chan:
		y, ok := y.(*types.Chan)
		return ok && x.Dir() == y.Dir() && s.unify(x.Elem(), y.Elem())
	case *types.Map:
		y, ok := y.(*types.Map)
		return ok && s.unify(x.Key(), y.Key()) && s.unify(x.Elem(), y.Elem())
	case *types.Signature:
		y, ok := y.(*types.Signature)
		return ok && x.Variadic() == y.Variadic() &&
			s.unifyTuples(x.Params(), y.Params()) && s.unifyTuples(x.Results(), y.Results())
	case *types.Struct:
		y, ok := y.(*types.Struct)
		return ok && s.unifyStructs(x, y)
	case *types.Interface:
		y, ok := y.(*types.Interface)
		return ok && s.unifyInterfaces(x, y)
	}
	return types.Identical(x, y)
}

func (s *solver) unifyLists(x, y *types.TypeList) bool {
	if x.Len() != y.Len() {
		return false
	}
	for i := range x.Len() {
		if !s.unify(x.At(i), y.At(i)) {
			return false
		}
	}
	return true
}

func (s *solver) unifyTuples(x, y *types.Tuple) bool {
	if x.Len() != y.Len() {
		return false
	}
	for i := range x.Len() {
		if !s.unify(x.At(i).Type(), y.At(i).Type()) {
			return false
		}
	}
	return true
}

func (s *solver) unifyStructs(x, y *types.Struct) bool {
	if x.NumFields() != y.NumFields() {
		return false
	}
	for i := range x.NumFields() {
		if x.Field(i).Id() != y.Field(i).Id() || !s.unify(x.Field(i).Type(), y.Field(i).Type()) {
			return false
		}
	}
	return true
}

func (s *solver) unifyInterfaces(x, y *types.Interface) bool {
	pair := [2]*types.Interface{x, y}
	if s.same[pair] {
		return true
	}
	s.same[pair] = true
	if x.NumMethods() != y.NumMethods() {
		return false
	}
	// The methods are ordered by Id.
	for i := range x.NumMethods() {
		if x.Method(i).Id() != y.Method(i).Id() ||
			!s.unify(x.Method(i).Signature(), y.Method(i).Signature()) {
			return false
		}
	}
	return true
}

// bind makes t the argument for param, unless t contains param.
func (s *solver) bind(param *types.TypeParam, t types.Type) bool {
	var contains func(types.Type) bool
	contains = func(part types.Type) bool {
		if s.parts--; s.parts < 0 {
			return true
		}
		other, ok := part.(*types.TypeParam)
		return ok && (other == param || s.bound[other] != nil && mentions(s.bound[other], contains))
	}
	if mentions(t, contains) {
		return false
	}
	s.bound[param] = t
	return true
}

// unifyCores applies the constraints that leave one type, such as *T or ~[]E, or one that fits
// the argument.
func (s *solver) unifyCores() bool {
	for {
		before := len(s.bound)
		underlying := map[*types.TypeParam]types.Type{}
		for _, param := range s.params {
			for _, choice := range choices(param.Constraint()) {
				s.parts = maxParts
				if core := s.fitting(param, choice); core != nil && !s.unifyCore(param, core, underlying) {
					return false
				}
			}
		}
		if len(s.bound) == before {
			return true
		}
	}
}

// fitting returns the term that the argument of a parameter has to be of, if that is clear.
func (s *solver) fitting(param *types.TypeParam, choice []*types.Term) *types.Term {
	if len(choice) == 1 {
		return choice[0]
	}
	if _, isOpen := s.resolve(param).(*types.TypeParam); isOpen {
		return nil
	}
	for _, term := range choice {
		trial := *s
		trial.bound, trial.same = maps.Clone(s.bound), maps.Clone(s.same)
		if trial.unifyCore(param, term, nil) {
			return term
		}
	}
	return nil
}

// unifyCore applies one such constraint. The map holds the underlying types that the parameters
// without an argument have to have.
func (s *solver) unifyCore(param *types.TypeParam, core *types.Term, underlying map[*types.TypeParam]types.Type) bool {
	argument := s.resolve(param)
	open, isOpen := argument.(*types.TypeParam)
	switch {
	case isOpen && core.Tilde():
		// The argument can be a type of that underlying type that has methods.
		if underlying[open] == nil {
			underlying[open] = core.Type()
			return true
		}
		return s.unify(underlying[open], core.Type())
	case core.Tilde():
		return s.unify(argument.Underlying(), core.Type())
	}
	return s.unify(argument, core.Type())
}

// choices returns, for each part of a constraint that lists types, the types that it lists.
func choices(constraint types.Type) [][]*types.Term {
	if union, ok := types.Unalias(constraint).(*types.Union); ok {
		var all []*types.Term
		for term := range union.Terms() {
			if !types.IsInterface(term.Type()) {
				all = append(all, term)
				continue
			}
			for _, choice := range choices(term.Type()) {
				all = append(all, choice...)
			}
		}
		return [][]*types.Term{all}
	}
	set, ok := constraint.Underlying().(*types.Interface)
	if !ok {
		return [][]*types.Term{{types.NewTerm(false, constraint)}}
	}
	var all [][]*types.Term
	for embedded := range set.EmbeddedTypes() {
		all = append(all, choices(embedded)...)
	}
	return all
}

// try calls check with an argument for each open parameter, one choice after the other, until
// check agrees or no attempt is left.
func (s *solver) try(open []*types.TypeParam, check func() bool) bool {
	if len(open) == 0 {
		s.attempts--
		return check()
	}
	param := open[0]
	var terms []*types.Term
	for _, constrained := range s.params {
		if s.resolve(constrained) == param {
			for _, choice := range choices(constrained.Constraint()) {
				terms = append(terms, choice...)
			}
		}
	}
	if len(terms) == 0 {
		terms = append(terms, nil)
	}
	defer delete(s.bound, param)
	for _, term := range terms {
		if s.attempts <= 0 {
			return false
		}
		s.bound[param] = &example{param, term}
		if s.try(open[1:], check) {
			return true
		}
	}
	return false
}

// example stands for a type that is made up as the argument for a parameter: one of the types
// that a constraint lists, if there is a term, with the methods that the constraints ask for.
type example struct {
	param *types.TypeParam
	term  *types.Term
}

func (e *example) Underlying() types.Type { return e }
func (e *example) String() string         { return "an example for " + e.param.String() }

// methods returns the methods that the constraints ask of an example or of a pointer to it.
func (s *solver) methods(e *example) []*types.Func {
	var methods []*types.Func
	for _, param := range s.params {
		argument := s.resolve(param)
		if pointer, ok := argument.(*types.Pointer); ok {
			argument = s.resolve(pointer.Elem())
		}
		set, ok := param.Constraint().Underlying().(*types.Interface)
		if !ok || argument != types.Type(e) {
			continue
		}
		for method := range set.Methods() {
			known := func(other *types.Func) bool { return other.Id() == method.Id() }
			if !slices.ContainsFunc(methods, known) {
				methods = append(methods, method)
			}
		}
	}
	return methods
}

// arguments replaces type parameters by what a solver found for them.
type arguments struct {
	solver *solver
	made   map[*example]types.Type
}

// instantiate returns a type with its arguments, if they satisfy its constraints.
func (a arguments) instantiate(named *types.Named) (types.Type, bool) {
	if named.TypeParams().Len() == 0 {
		return named, true
	}
	var list []types.Type
	for param := range named.TypeParams().TypeParams() {
		argument := a.in(param)
		if mentions(argument, isUnresolved) {
			return nil, false
		}
		list = append(list, argument)
	}
	instance, err := types.Instantiate(nil, named, list, true)
	return instance, err == nil
}

// in returns t with the arguments in it. Beyond the size that is allowed it has unresolved parts.
func (a arguments) in(t types.Type) types.Type {
	if a.solver.parts--; a.solver.parts < 0 {
		return types.Typ[types.Invalid]
	}
	t = a.solver.resolve(t)
	switch t := t.(type) {
	case *example:
		return a.make(t)
	case *types.Named:
		if t.TypeArgs().Len() == 0 {
			return t
		}
		var list []types.Type
		for argument := range t.TypeArgs().Types() {
			list = append(list, a.in(argument))
		}
		if instance, err := types.Instantiate(nil, t.Origin(), list, false); err == nil {
			return instance
		}
		return types.Typ[types.Invalid]
	case *types.Pointer:
		return types.NewPointer(a.in(t.Elem()))
	case *types.Slice:
		return types.NewSlice(a.in(t.Elem()))
	case *types.Array:
		return types.NewArray(a.in(t.Elem()), t.Len())
	case *types.Chan:
		return types.NewChan(t.Dir(), a.in(t.Elem()))
	case *types.Map:
		return types.NewMap(a.in(t.Key()), a.in(t.Elem()))
	case *types.Signature:
		return a.inSignature(t, nil)
	case *types.Struct:
		var fields []*types.Var
		var tags []string
		for i := range t.NumFields() {
			field := t.Field(i)
			fields = append(fields,
				types.NewField(field.Pos(), field.Pkg(), field.Name(), a.in(field.Type()), field.Embedded()))
			tags = append(tags, t.Tag(i))
		}
		return types.NewStruct(fields, tags)
	case *types.Interface:
		var methods []*types.Func
		for method := range t.ExplicitMethods() {
			methods = append(methods,
				types.NewFunc(method.Pos(), method.Pkg(), method.Name(), a.inSignature(method.Signature(), nil)))
		}
		var embedded []types.Type
		for part := range t.EmbeddedTypes() {
			embedded = append(embedded, a.in(part))
		}
		return types.NewInterfaceType(methods, embedded).Complete()
	}
	return t
}

func (a arguments) inSignature(t *types.Signature, receiver *types.Var) *types.Signature {
	in := func(tuple *types.Tuple) *types.Tuple {
		var list []*types.Var
		for v := range tuple.Variables() {
			list = append(list, types.NewParam(v.Pos(), v.Pkg(), v.Name(), a.in(v.Type())))
		}
		return types.NewTuple(list...)
	}
	return types.NewSignatureType(receiver, nil, nil, in(t.Params()), in(t.Results()), t.Variadic())
}

func (a arguments) make(e *example) types.Type {
	if made := a.made[e]; made != nil {
		return made
	}
	methods := a.solver.methods(e)
	// A listed type without a tilde stands for itself, with the methods that it has.
	if e.term != nil && (len(methods) == 0 || !e.term.Tilde()) {
		a.made[e] = types.Typ[types.Invalid] // for a type that would contain itself
		a.made[e] = a.in(e.term.Type())
		return a.made[e]
	}
	var pkg *types.Package
	for _, method := range methods {
		if !method.Exported() {
			pkg = method.Pkg()
		}
	}
	named := types.NewNamed(types.NewTypeName(0, pkg, "example", nil), nil, nil)
	a.made[e] = named
	var underlying types.Type = types.NewStruct(nil, nil)
	if e.term != nil {
		underlying = a.in(e.term.Type()).Underlying()
	}
	named.SetUnderlying(underlying)
	for _, method := range methods {
		signature := a.inSignature(method.Signature(), types.NewVar(0, pkg, "", named))
		named.AddMethod(types.NewFunc(0, pkg, method.Name(), signature))
	}
	return named
}

func isUnresolved(t types.Type) bool { return t == types.Typ[types.Invalid] }

// mentions reports whether found holds for t or a part of it. The declaration of a named type is
// no part.
func mentions(t types.Type, found func(types.Type) bool) bool {
	t = types.Unalias(t)
	if found(t) {
		return true
	}
	in := func(part types.Type) bool { return mentions(part, found) }
	inTuple := func(tuple *types.Tuple) bool {
		return slices.ContainsFunc(slices.Collect(tuple.Variables()),
			func(v *types.Var) bool { return in(v.Type()) })
	}
	switch t := t.(type) {
	case *types.Named:
		return slices.ContainsFunc(slices.Collect(t.TypeArgs().Types()), in)
	case *types.Map:
		return in(t.Key()) || in(t.Elem())
	case interface{ Elem() types.Type }:
		return in(t.Elem())
	case *types.Signature:
		return inTuple(t.Params()) || inTuple(t.Results())
	case *types.Struct:
		return slices.ContainsFunc(slices.Collect(t.Fields()),
			func(field *types.Var) bool { return in(field.Type()) })
	case *types.Interface:
		return slices.ContainsFunc(slices.Collect(t.ExplicitMethods()),
			func(method *types.Func) bool { return in(method.Signature()) }) ||
			slices.ContainsFunc(slices.Collect(t.EmbeddedTypes()), in)
	}
	return false
}
