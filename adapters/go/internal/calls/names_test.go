package calls

import "testing"

func TestLinkerPath(t *testing.T) {
	cases := map[string]string{
		"example.com/shapes":     "example.com/shapes",
		"example.com/shapes.v3":  "example.com/shapes%2ev3",
		"example.com/v1.2/shape": "example.com/v1.2/shape",
		"shapes.test":            "shapes%2etest",
		"example.com/형태":         "example.com/%ed%98%95%ed%83%9c",
		"example.com/a%b":        "example.com/a%25b",
	}
	for path, want := range cases {
		if got := linkerPath(path); got != want {
			t.Errorf("linkerPath(%q) = %q, want %q", path, got, want)
		}
	}
}

func TestSplitSymbol(t *testing.T) {
	cases := []struct{ symbol, pkg, name string }{
		{"example.com/shapes.leaf", "example.com/shapes", "leaf"},
		{"example.com/shapes%2ev3.Square.Area", "example.com/shapes%2ev3", "Square.Area"},
		{"example.com/shapes.(*Circle).Area", "example.com/shapes", "(*Circle).Area"},
		{"example.com/shapes.Max[go.shape.int]", "example.com/shapes", "Max[go.shape.int]"},
		{"example.com/a.Max[example.com/b.T]", "example.com/a", "Max[example.com/b.T]"},
		{"example.com/shapes.(*Stack[example.com/b.T]).Push", "example.com/shapes", "(*Stack[example.com/b.T]).Push"},
		{"main.main", "main", "main"},
	}
	for _, c := range cases {
		if pkg, name, ok := splitSymbol(c.symbol); !ok || pkg != c.pkg || name != c.name {
			t.Errorf("splitSymbol(%q) = %q, %q, %v", c.symbol, pkg, name, ok)
		}
	}
	for _, symbol := range []string{"", "leaf", "example.com/shapes", "[x].y"} {
		if pkg, name, ok := splitSymbol(symbol); ok {
			t.Errorf("splitSymbol(%q) = %q, %q", symbol, pkg, name)
		}
	}
}

func TestWithoutTypeArguments(t *testing.T) {
	cases := map[string]string{
		"leaf":                                      "leaf",
		"Max[go.shape.int]":                         "Max",
		"(*Stack[go.shape.int]).Push":               "(*Stack).Push",
		"(*Stack[[]map[string][2]int]).Push":        "(*Stack).Push",
		"Of[struct { A int \"json:\\\"]\\\"\" }].F": "Of.F",
	}
	for name, want := range cases {
		if got := withoutTypeArguments(name); got != want {
			t.Errorf("withoutTypeArguments(%q) = %q, want %q", name, got, want)
		}
	}
}

func TestPassesTypes(t *testing.T) {
	cases := map[string]bool{
		"Max": false, "Max[int]": true, "Max[go.shape.int]": false, "Max[go.shape.int].func1": false,
		"(*Stack[example.com/b.T]).Push": true, "(*Stack[go.shape.struct { A int }]).Push": false,
	}
	for name, want := range cases {
		if got := passesTypes(name); got != want {
			t.Errorf("passesTypes(%q) = %v", name, got)
		}
	}
}

func TestInstanceOf(t *testing.T) {
	cases := []struct{ name, declared, instance string }{
		{"Twice", "Twice", "Twice"},
		{"Twice.func1", "Twice", "Twice"},
		{"Twice.func1.2", "Twice", "Twice"},
		{"Twice.gowrap1", "Twice", "Twice"},
		{"Twice-range1", "Twice", "Twice"},
		{"(*Circle).Area.deferwrap1", "(*Circle).Area", "(*Circle).Area"},
		{"Max[go.shape.int].func1", "Max", "Max[go.shape.int]"},
		{"(*Stack[go.shape.int]).Push", "(*Stack).Push", "(*Stack[go.shape.int]).Push"},
	}
	for _, c := range cases {
		if instance, ok := instanceOf(c.name, c.declared); !ok || instance != c.instance {
			t.Errorf("instanceOf(%q, %q) = %q, %v", c.name, c.declared, instance, ok)
		}
	}
	for _, c := range [][2]string{{"Twice2", "Twice"}, {"Tw", "Twice"}, {"Circle.Area", "(*Circle).Area"}, {"glob..func1", "Twice"}} {
		if instance, ok := instanceOf(c[0], c[1]); ok {
			t.Errorf("instanceOf(%q, %q) = %q", c[0], c[1], instance)
		}
	}
}
