package impls

import (
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"go/types"
	"testing"

	"golang.org/x/tools/go/types/typeutil"
)

// implementsWith declares an interface and a type that have a method M with the given parameters, and
// reports whether the type implements the interface for some type arguments.
func implementsWith(t *testing.T, ifaceParams, ifaceArgs, typeParams, typeArgs, args string) bool {
	t.Helper()
	source := fmt.Sprintf(`package p
type Pair[A, B any] struct{}
type I%s interface{ M(%s) }
type X%s struct{}
func (X%s) M(%s) {}
`, ifaceParams, ifaceArgs, typeParams, typeArgs, args)
	fset := token.NewFileSet()
	file, err := parser.ParseFile(fset, "p.go", source, 0)
	if err != nil {
		t.Fatal(err)
	}
	pkg, err := new(types.Config).Check("p", fset, []*ast.File{file}, nil)
	if err != nil {
		t.Fatalf("%v in\n%s", err, source)
	}
	var cache typeutil.MethodSetCache
	def := func(name string) *ImplDef {
		named := pkg.Scope().Lookup(name).Type().(*types.Named)
		def := &ImplDef{Named: named}
		def.setMethods(typeutil.IntuitiveMethodSet(withOwnParameters(named), &cache))
		return def
	}
	return def("X").implements(def("I"))
}

func TestArgumentsAreFoundInEveryFormOfType(t *testing.T) {
	for _, test := range []struct {
		params, iface, method string
		want                  bool
	}{
		{"[T any]", "T", "int", true},
		{"[T any]", "*T, []T", "*int, []int", true},
		{"[T any]", "*T, []T", "*int, []string", false},
		{"[T any]", "[3]T", "[3]int", true},
		{"[T any]", "[3]T", "[4]int", false},
		{"[T any]", "chan T", "chan int", true},
		{"[T any]", "<-chan T", "chan int", false},
		{"[K comparable, V any]", "map[K]V", "map[string]int", true},
		{"[T comparable]", "map[T]T", "map[string]int", false},
		{"[T any]", "func(T) T", "func(int) int", true},
		{"[T any]", "func(T) T", "func(int) string", false},
		{"[T any]", "func(...T)", "func([]int)", false},
		{"[T any]", "struct{ A, B T }", "struct{ A, B int }", true},
		{"[T any]", "struct{ A, B T }", "struct{ A int; B string }", false},
		{"[T any]", "struct{ A T }", "struct{ B int }", false},
		{"[T any]", "interface{ Get() T }", "interface{ Get() int }", true},
		{"[T any]", "interface{ Get() T; Put(T) }", "interface{ Get() int; Put(string) }", false},
		{"[T any]", "Pair[T, T]", "Pair[int, int]", true},
		{"[T any]", "Pair[T, T]", "Pair[int, string]", false},
		{"[T interface{ ~int | ~string }]", "T", "int", true},
		{"[T interface{ ~int | ~string }]", "T", "bool", false},
	} {
		if got := implementsWith(t, test.params, test.iface, "", "", test.method); got != test.want {
			t.Errorf("M(%s) for I%s with M(%s): %t, want %t", test.method, test.params, test.iface, got, test.want)
		}
		// The same with the parameters on the type.
		names := map[string]string{"[K comparable, V any]": "[K, V]"}[test.params]
		if names == "" {
			names = "[T]"
		}
		if got := implementsWith(t, "", test.method, test.params, names, test.iface); got != test.want {
			t.Errorf("X%s with M(%s) for M(%s): %t, want %t", test.params, test.iface, test.method, got, test.want)
		}
	}
}

func TestAnArgumentCanMentionAParameterOfTheOtherType(t *testing.T) {
	for _, form := range []string{
		"T", "*T", "[]T", "[3]T", "chan T", "map[string]T", "func(T) T", "struct{ A T }",
		"interface{ Get() T }", "interface{ interface{ Get() T } }", "Pair[T, int]",
	} {
		if !implementsWith(t, "[U any]", "U", "[T any]", "[T]", form) {
			t.Errorf("no arguments for M(%s) and M(U)", form)
		}
		if form != "T" && implementsWith(t, "[U int | string]", "U", "[T any]", "[T]", form) {
			t.Errorf("M(%s) implements M(U) for a U that is int or string", form)
		}
	}
}
