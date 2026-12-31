package impls

import (
	"go/types"
	"hash/crc32"
	"maps"
	"slices"

	"github.com/scip-code/scip-go/internal/implementations/fingerprint"
	"github.com/scip-code/scip-go/internal/loader"
	"github.com/scip-code/scip-go/internal/newtypes"
	"github.com/scip-code/scip/bindings/go/scip"
	"golang.org/x/tools/go/packages"
)

// methodID is a unique identifier for a method, using types.Id semantics
// (package-path-qualified for unexported methods, just the name for exported).
type methodID string

type ImplDef struct {
	Symbol  *scip.SymbolInformation
	Named   *types.Named
	Methods map[methodID]*scip.SymbolInformation

	// Precomputed fields for fast filtering before calling types.Implements.
	Mask        uint64 // bitmask of hashed method signatures
	MethodCount int

	methods []*types.Selection
	// signatures holds the methods without type parameters of their own, with those of the type
	// if it is generic. An interface cannot have the others.
	signatures map[methodID]*types.Signature
	// unresolved says that a method mentions a type that the type checker did not find.
	unresolved bool
}

// setMethods fills in the fields that filter and compare the given methods.
//
// The mask is computed with the same algorithm as in gopls's methodsets package. Each method's
// identity (Id + fingerprint) is hashed and mapped to a single bit.
// The resulting mask enables O(1) rejection of non-matching
// type/interface pairs: if ty.Mask & iface.Mask != iface.Mask,
// the type is missing at least one method of the interface.
// Fingerprints do not decide about a method with a type parameter or an interface literal, so an
// interface does not ask for one in its mask, and a type that has one passes for every mask.
func (def *ImplDef) setMethods(methods []*types.Selection) {
	def.MethodCount = len(methods)
	def.methods = methods
	def.signatures = make(map[methodID]*types.Signature, len(methods))
	undecided := false
	var buf []byte
	for _, m := range methods {
		fn := m.Obj().(*types.Func)
		if fn.Signature().TypeParams().Len() > 0 {
			continue
		}
		id := fn.Id()
		def.signatures[methodID(id)] = fn.Signature()
		def.unresolved = def.unresolved || mentions(fn.Signature(), isUnresolved)
		fp, tricky := fingerprint.Encode(fn.Signature())
		if tricky {
			undecided = true
			continue
		}
		buf = append(buf[:0], id...)
		buf = append(buf, fp...)
		sum := crc32.ChecksumIEEE(buf)
		def.Mask |= 1 << uint64(((sum>>24)^(sum>>16)^(sum>>8)^sum)&0x3f)
	}
	if undecided && !types.IsInterface(def.Named) {
		def.Mask = ^uint64(0)
	}
}

// hasMethodsOf reports whether the declarations of the methods are those of other, the same type
// from another check of its package. Every file is parsed once, so they have the same positions.
func (def *ImplDef) hasMethodsOf(other *ImplDef) bool {
	return def.unresolved == other.unresolved &&
		slices.EqualFunc(def.methods, other.methods, func(a, b *types.Selection) bool {
			return a.Obj().Pos() == b.Obj().Pos()
		})
}

// implements reports whether the type or a pointer to it implements iface, for some type
// arguments if one of them is generic. The two have to be of one view.
func (def *ImplDef) implements(iface *ImplDef) bool {
	// The type must have at least as many methods as the interface, with the bits of each.
	if def.MethodCount < iface.MethodCount || def.Mask&iface.Mask != iface.Mask {
		return false
	}
	// go/types takes any two types that it did not find for identical.
	if iface.unresolved {
		return false
	}
	if def.Named.TypeParams().Len() > 0 || iface.Named.TypeParams().Len() > 0 {
		return implementsForSome(def, iface)
	}
	return implements(def.Named, iface.Named)
}

func implements(typ, iface types.Type) bool {
	set, ok := iface.Underlying().(*types.Interface)
	return ok && (types.Implements(typ, set) || types.Implements(types.NewPointer(typ), set))
}

func findImplementations(concretes, interfaces []*ImplDef) {
	for _, ty := range concretes {
		for _, iface := range interfaces {
			if !ty.implements(iface) {
				continue
			}

			// Add implementation details for the struct & interface relationship
			ty.Symbol.Relationships = append(ty.Symbol.Relationships, &scip.Relationship{
				Symbol:           iface.Symbol.Symbol,
				IsImplementation: true,
			})

			// For all methods, add implementation details as well
			for name, implMethod := range iface.Methods {
				tyMethodInfo, ok := ty.Methods[name]
				// A type that embeds the interface has the interface's own method.
				if !ok || tyMethodInfo.Symbol == implMethod.Symbol {
					continue
				}

				tyMethodInfo.Relationships = append(tyMethodInfo.Relationships, &scip.Relationship{
					Symbol:           implMethod.Symbol,
					IsImplementation: true,
				})
			}
		}
	}
}

// sides holds the types of the project and those of the packages that it depends on.
type sides struct{ project, remote defs }

func (s *sides) relate(interfaces *sides) {
	// Project types may implement both project and remote interfaces.
	findImplementations(s.project.concretes, interfaces.project.interfaces)
	findImplementations(s.project.concretes, interfaces.remote.interfaces)

	// Remote types that implement project interfaces are emitted as external symbols.
	findImplementations(s.remote.concretes, interfaces.project.interfaces)
}

// AddImplementationRelationships adds to the symbols of the project the interfaces that they
// implement. It returns the symbols of the types outside it that implement one of its interfaces.
//
// Two types are compared if the packages of both can be in one program, the project's packages
// without their tests or one test. The types that a test declares meet no others.
func AddImplementationRelationships(views loader.Views, extractor *Extractor) []*scip.SymbolInformation {
	untested := map[string]*ImplDef{}
	for i, view := range views {
		ids := slices.Sorted(maps.Keys(view))
		// A type can become an argument of a generic one with the methods that a test adds to it.
		extended := false
		if i > 0 {
			extended = slices.ContainsFunc(ids, func(id newtypes.PackageID) bool {
				return extends(view[id], views[0][id], extractor, untested)
			})
		}
		// A test adds its own types and those of its dependencies, and methods to types of its
		// package. The rest of its view repeats what the first one has.
		var added, repeated sides
		for _, id := range ids {
			for _, def := range extractor.Extract(view[id]).all() {
				symbol := def.Symbol.Symbol
				side := &added
				if i == 0 {
					untested[symbol] = def
				} else if known := untested[symbol]; known != nil && def.hasMethodsOf(known) &&
					!(extended && def.Named.TypeParams().Len() > 0) {
					side = &repeated
				}
				if extractor.isProject(id) {
					side.project.add(def)
				} else {
					side.remote.add(def)
				}
			}
		}
		added.relate(&added)
		added.relate(&repeated)
		repeated.relate(&added)
	}
	return extractor.canonicalize()
}

// extends reports whether a type of the package without tests has other methods in the package that
// was checked for a test.
func extends(tested, plain *packages.Package, extractor *Extractor, untested map[string]*ImplDef) bool {
	if plain == nil || plain == tested || plain.Types == nil {
		return false
	}
	return slices.ContainsFunc(extractor.Extract(tested).all(), func(def *ImplDef) bool {
		if known := untested[def.Symbol.Symbol]; known != nil {
			return !def.hasMethodsOf(known)
		}
		return plain.Types.Scope().Lookup(def.Named.Obj().Name()) != nil
	})
}
