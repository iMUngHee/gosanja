package syntax

import (
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"path/filepath"
	"strings"
	"testing"

	"github.com/scip-code/scip/bindings/go/scip"
	"gosanja/adapters/go/internal/contract"
	"gosanja/adapters/go/internal/scipindex"
)

func TestOutline(t *testing.T) {
	in := fixtureInput(t)
	index, err := scipindex.Read(filepath.Join(in.Root, "index.scip"))
	if err != nil {
		t.Fatal(err)
	}
	in.Index = index
	status, rows := Layer(t.Context(), in)
	wantLayer(t, status, rows, nil, []string{"external_test.go", "flow.go", "flow_test.go", "meter/meter.go", "tagged.go", "zz_generated.go"})
	flow := outlineAt(t, rows, "flow.go", 60, 5)
	const want = `call [61 14 61 36] callee=[61 20 61 26]
closure [62 20 62 49]
  exit:return [62 33 62 47]
    call [62 40 62 47] callee=[62 40 62 44]
call [63 32 63 46] callee=[63 32 63 35]
call [63 48 63 68] callee=[63 54 63 57]
call [63 70 63 85] callee=[63 76 63 79]
call [63 87 63 97]
  call [63 87 63 94] callee=[63 87 63 92]
call [63 99 63 106]
call [65 19 65 34] callee=[65 19 65 23]
spawn:go [67 1 67 16]
  call [67 4 67 16] callee=[67 4 67 10]
spawn:defer [68 1 68 24]
  call [68 7 68 24] callee=[68 7 68 18]
branch:if [70 1 77 2]
  exit:goto [72 2 72 15]
  arm:else [73 8 77 2]
    branch:if [73 8 77 2]
      arm:else [75 8 77 2]
branch:switch [80 1 88 2]
  arm [81 1 83 13]
    call [82 11 82 18] callee=[82 11 82 15]
    exit:fallthrough [83 2 83 13]
  arm [84 1 85 18]
    call [85 11 85 18] callee=[85 11 85 15]
  arm [86 1 87 18]
    call [87 11 87 18] callee=[87 11 87 15]
branch:type-switch [90 1 97 2]
  arm [91 1 92 16]
  arm [93 1 94 21]
  arm [95 1 96 19]
    call [96 11 96 19] callee=[96 11 96 15]
loop:for [100 1 108 2]
  branch:if [101 2 103 3]
    exit:continue [102 3 102 11]
  branch:if [104 2 106 3]
    branch:&& [104 5 104 27]
      arm [104 15 104 27]
    exit:break [105 3 105 8]
loop:range [109 1 111 2]
branch:select [113 1 118 2]
  arm [114 1 115 16]
  arm [116 1 117 19]
    call [117 11 117 19] callee=[117 11 117 15]
closure [120 9 120 51] name=[120 1 120 5]
  exit:return [120 31 120 49]
    call [120 38 120 49] callee=[120 38 120 42]
exit:return [121 1 121 19]
  call [121 8 121 19] callee=[121 8 121 12] target=[120 1 120 5]
`
	if got := renderOutline(flow); got != want {
		t.Fatalf("Flow outline:\n%s", got)
	}
	generated := outlineAt(t, rows, "zz_generated.go", 5, 5)
	if got := renderOutline(generated); got != "exit:return [5 23 5 38]\n  call [5 30 5 38] callee=[5 30 5 34]\n" {
		t.Fatalf("Generated outline:\n%s", got)
	}
}

func TestOutlineShortCircuit(t *testing.T) {
	const filename = "p.go"
	const body = "func F() bool { _ = a() == b(); return a() && b() && c() || a() }"
	in := tempModule(t, map[string]string{
		filename: "package p\nfunc a() bool { return true }\nfunc b() bool { return true }\nfunc c() bool { return true }\n" + body + "\n",
	}, "")
	in.Index = outlineIndex(filename,
		testDefinition("a", []int32{1, 5, 6}, []int32{1, 0, 1, 29}),
		testDefinition("b", []int32{2, 5, 6}, []int32{2, 0, 2, 29}),
		testDefinition("c", []int32{3, 5, 6}, []int32{3, 0, 3, 29}),
		testDefinition("F", []int32{4, 5, 6}, []int32{4, 0, 4, int32(len(body))}),
	)
	status, rows := Layer(t.Context(), in)
	wantLayer(t, status, rows, nil, []string{filename})
	const want = `call [4 20 4 23] callee=[4 20 4 21]
call [4 27 4 30] callee=[4 27 4 28]
exit:return [4 32 4 63]
  branch:|| [4 39 4 63]
    branch:&& [4 39 4 56]
      branch:&& [4 39 4 49]
        call [4 39 4 42] callee=[4 39 4 40]
        arm [4 46 4 49]
          call [4 46 4 49] callee=[4 46 4 47]
      arm [4 53 4 56]
        call [4 53 4 56] callee=[4 53 4 54]
    arm [4 60 4 63]
      call [4 60 4 63] callee=[4 60 4 61]
`
	if got := renderOutline(outlineAt(t, rows, filename, 4, 5)); got != want {
		t.Fatalf("short-circuit outline:\n%s", got)
	}
}

func TestOutlineShortCircuitArmDepth(t *testing.T) {
	expression := strings.Repeat("true && (", 16) + "true" + strings.Repeat(")", 16)
	for _, test := range []struct {
		name, body, code string
	}{
		{"arm-at-limit", "_ = " + expression + "; return true", ""},
		{"arm-over-limit", "return " + expression, "outline-too-deep"},
	} {
		t.Run(test.name, func(t *testing.T) {
			const filename = "p.go"
			body := "func F() bool { " + test.body + " }"
			in := tempModule(t, map[string]string{filename: "package p\n" + body + "\n"}, "")
			in.Index = outlineIndex(filename, testDefinition("F", []int32{1, 5, 6}, []int32{1, 0, 1, int32(len(body))}))
			status, rows := Layer(t.Context(), in)
			var skipped []contract.Skipped
			if test.code != "" {
				skipped = []contract.Skipped{{File: filename, Code: test.code}}
			}
			wantLayer(t, status, rows, skipped, []string{filename})
			nodes := outlineAt(t, rows, filename, 1, 5)
			if test.code != "" {
				if len(nodes) != 0 {
					t.Fatalf("outline over the limit retained: %s", renderOutline(nodes))
				}
				return
			}
			for depth := 1; depth <= maxOutlineDepth; depth++ {
				if len(nodes) == 0 {
					t.Fatalf("outline ends before depth %d", depth)
				}
				nodes = nodes[0].Children
			}
		})
	}
}

func TestOutlineClosureNames(t *testing.T) {
	const src = `package p
func f() {
	first := func() {}
	var second = func() {}
	first = func() {}
	_, third := func() {}, func() {}
	var fourth, fifth = func() {}, func() {}
	_ = func() {}
	var _ = func() {}
}`
	fset := token.NewFileSet()
	file, err := parser.ParseFile(fset, "p.go", src, 0)
	if err != nil {
		t.Fatal(err)
	}
	walker := outline{fset: fset}
	got := renderOutline(walker.walk(file.Decls[0].(*ast.FuncDecl).Body, 1))
	const want = `closure [2 10 2 19] name=[2 1 2 6]
closure [3 14 3 23] name=[3 5 3 11]
closure [4 9 4 18]
closure [5 13 5 22]
closure [5 24 5 33]
closure [6 21 6 30]
closure [6 32 6 41]
closure [7 5 7 14]
closure [8 9 8 18]
`
	if got != want {
		t.Fatalf("closure outline:\n%s", got)
	}
}

func TestOutlineFailuresKeepDeclaration(t *testing.T) {
	for _, test := range []struct {
		name string
		n    int
		code string
	}{
		{"depth-32", 32, ""},
		{"depth-33", 33, "outline-too-deep"},
		{"outside-definition", 1, "outline-outside-definition"},
		{"missing-definition", 1, "outline-outside-definition"},
	} {
		t.Run(test.name, func(t *testing.T) {
			const filename = "p.go"
			src := "package p\nfunc step(value int) int { return value }\nfunc F() { " +
				strings.Repeat("step(", test.n) + "1" + strings.Repeat(")", test.n) + " }\n"
			in := tempModule(t, map[string]string{filename: src}, "")
			extent := []int32{2, 0, 2, int32(len(strings.Split(src, "\n")[2]))}
			if test.code == "outline-outside-definition" {
				extent[3] = 10
			}
			definitions := []*scip.Occurrence{testDefinition("step", []int32{1, 5, 9}, []int32{1, 0, 1, 41})}
			if test.name != "missing-definition" {
				definitions = append(definitions, testDefinition("F", []int32{2, 5, 6}, extent))
			}
			in.Index = outlineIndex(filename, definitions...)
			status, rows := Layer(t.Context(), in)
			if len(rows) != 2 {
				t.Fatalf("wanted both declaration rows, got %+v", rows)
			}
			var skipped []contract.Skipped
			if test.code != "" {
				skipped = []contract.Skipped{{File: filename, Code: test.code}}
			}
			wantLayer(t, status, rows, skipped, []string{filename})
			nodes := outlineAt(t, rows, filename, 2, 5)
			if test.code != "" {
				if len(nodes) != 0 {
					t.Fatalf("bad outline retained: %s", renderOutline(nodes))
				}
				return
			}
			for level := 1; level <= test.n; level++ {
				if len(nodes) != 1 || nodes[0].K != "call" || nodes[0].Callee == nil {
					t.Fatalf("depth %d: expected one named call, got %+v", level, nodes)
				}
				nodes = nodes[0].Children
			}
			if len(nodes) != 0 {
				t.Fatalf("extra call descendants: %+v", nodes)
			}
		})
	}
}

func TestOutlineAdditionalFunctionForms(t *testing.T) {
	const filename = "p.go"
	const src = "package p\n" +
		"func Apply[Fn ~func()](f Fn) { (f)() }\n" +
		"func pick[A, B any](a A, b B) A { return a }\n" +
		"func Use() { pick[int, string](1, \"one\") }\n"
	in := tempModule(t, map[string]string{filename: src}, "")
	lines := strings.Split(src, "\n")
	in.Index = outlineIndex(filename,
		testDefinition("Apply", []int32{1, 5, 10}, []int32{1, 0, 1, int32(len(lines[1]))}),
		testDefinition("pick", []int32{2, 5, 9}, []int32{2, 0, 2, int32(len(lines[2]))}),
		testDefinition("Use", []int32{3, 5, 8}, []int32{3, 0, 3, int32(len(lines[3]))}),
	)
	status, rows := Layer(t.Context(), in)
	wantLayer(t, status, rows, nil, []string{filename})
	apply := renderOutline(outlineAt(t, rows, filename, 1, 5))
	use := renderOutline(outlineAt(t, rows, filename, 3, 5))
	if apply != "call [1 31 1 36] callee=[1 32 1 33]\n" || use != "call [3 13 3 40] callee=[3 13 3 17]\n" {
		t.Fatalf("Apply outline %q, Use outline %q", apply, use)
	}
}

func TestOutlineUntypedCallKeepsArguments(t *testing.T) {
	const filename = "p.go"
	in := tempModule(t, map[string]string{filename: "package p\nfunc Good() int { return 1 }\nfunc F() { Unknown(Good()) }\n"}, "")
	in.Index = outlineIndex(filename,
		testDefinition("Good", []int32{1, 5, 9}, []int32{1, 0, 1, 28}),
		testDefinition("F", []int32{2, 5, 6}, []int32{2, 0, 2, 28}),
	)
	status, rows := Layer(t.Context(), in)
	wantLayer(t, status, rows, []contract.Skipped{{File: filename, Code: "type-error"}}, []string{filename})
	want := "call [2 11 2 26]\n  call [2 19 2 25] callee=[2 19 2 23]\n"
	if got := renderOutline(outlineAt(t, rows, filename, 2, 5)); got != want {
		t.Fatalf("untyped call:\n%s", got)
	}
}

func TestOutlineQualifiedBuiltinKeepsArguments(t *testing.T) {
	const filename = "p.go"
	const body = "func F(p unsafe.Pointer) { _ = unsafe.Add(p, amount()); _ = (unsafe.Add)(p, amount()) }"
	in := tempModule(t, map[string]string{
		filename: "package p\nimport \"unsafe\"\nfunc amount() int { return 1 }\n" + body + "\n",
	}, "")
	in.Index = outlineIndex(filename,
		testDefinition("amount", []int32{2, 5, 11}, []int32{2, 0, 2, 30}),
		testDefinition("F", []int32{3, 5, 6}, []int32{3, 0, 3, int32(len(body))}),
	)
	status, rows := Layer(t.Context(), in)
	wantLayer(t, status, rows, nil, []string{filename})
	calls := outlineAt(t, rows, filename, 3, 5)
	if len(calls) != 2 {
		t.Fatalf("wanted only the two argument calls, got:\n%s", renderOutline(calls))
	}
	for _, call := range calls {
		if call.K != "call" || call.Callee == nil || len(call.Children) != 0 ||
			body[call.Callee[1]:call.Callee[3]] != "amount" {
			t.Fatalf("wanted a call to amount, got:\n%s", renderOutline(calls))
		}
	}
}

func TestDefinitionExtents(t *testing.T) {
	index := outlineIndex("p.go",
		testDefinition("F", []int32{2, 5, 6}, []int32{2, 0, 2, 12}),
		testDefinition("F", []int32{2, 5, 6}, []int32{2, 0, 2, 15}),
		testDefinition("G", []int32{4, 5, 6}, []int32{4, 0, 4, 12}),
		testDefinition("H", []int32{4, 5, 7}, []int32{4, 0, 4, 13}),
		testDefinition("NoRange", []int32{6, 5, 6}, []int32{6, 0, 6, -1}),
	)
	for _, list := range [][]*scip.Occurrence{
		index.Documents[0].Occurrences,
		{
			index.Documents[0].Occurrences[1], index.Documents[0].Occurrences[0],
			index.Documents[0].Occurrences[3], index.Documents[0].Occurrences[2],
			index.Documents[0].Occurrences[4],
		},
	} {
		index.Documents[0].Occurrences = list
		extents := definitionExtents(index)
		if len(extents) != 1 || extents[contract.Anchor{File: "p.go", Line: 2, Col: 5}] != (contract.Range{2, 0, 2, 15}) {
			t.Fatalf("extents after exact duplicate, ambiguous and negative spans: %+v", extents)
		}
	}
}

func outlineAt(t *testing.T, rows []contract.SyntaxFact, file string, line, col uint32) []contract.OutlineNode {
	t.Helper()
	for _, row := range rows {
		if row.Anchor == (contract.Anchor{File: file, Line: line, Col: col}) {
			return row.Outline
		}
	}
	t.Fatalf("missing definition at %s:%d:%d", file, line, col)
	return nil
}

func outlineIndex(file string, definitions ...*scip.Occurrence) *scipindex.Index {
	return &scipindex.Index{Documents: []*scip.Document{{
		RelativePath: file, PositionEncoding: scip.PositionEncoding_UTF8CodeUnitOffsetFromLineStart, Occurrences: definitions,
	}}}
}

func testDefinition(name string, token, extent []int32) *scip.Occurrence {
	return &scip.Occurrence{
		Symbol:      "scip-go gomod example.com/diagnostics v0.0.0 p/" + name + "().",
		SymbolRoles: int32(scip.SymbolRole_Definition),
		TypedRange: &scip.Occurrence_SingleLineRange{
			SingleLineRange: &scip.SingleLineRange{Line: token[0], StartCharacter: token[1], EndCharacter: token[2]},
		},
		TypedEnclosingRange: &scip.Occurrence_SingleLineEnclosingRange{
			SingleLineEnclosingRange: &scip.SingleLineRange{Line: extent[0], StartCharacter: extent[1], EndCharacter: extent[3]},
		},
	}
}

func renderOutline(nodes []contract.OutlineNode) string {
	var out strings.Builder
	var visit func([]contract.OutlineNode, string)
	visit = func(nodes []contract.OutlineNode, indent string) {
		for _, node := range nodes {
			fmt.Fprintf(&out, "%s%s", indent, node.K)
			if node.Detail != "" {
				fmt.Fprintf(&out, ":%s", node.Detail)
			}
			fmt.Fprintf(&out, " %v", node.Range)
			if node.Callee != nil {
				fmt.Fprintf(&out, " callee=%v", *node.Callee)
			}
			if node.Target != nil {
				fmt.Fprintf(&out, " target=%v", *node.Target)
			}
			if node.Name != nil {
				fmt.Fprintf(&out, " name=%v", *node.Name)
			}
			out.WriteByte('\n')
			visit(node.Children, indent+"  ")
		}
	}
	visit(nodes, "")
	return out.String()
}

func TestLocalClosureTargets(t *testing.T) {
	for _, test := range []struct {
		body    string
		targets int
	}{
		{"var f = func() {}; (f)()", 1},
		{"f := func() {}; { f := func() {}; f() }; f()", 2},
		{"f := func() {}; f(); f = func() {}", 0},
		{"f := func() {}; _ = &(f); f()", 0},
		{"var f callback = func() {}; f.reset(); f()", 0},
		{"f := func() {}; f, x := func(){}, 1; _ = x; f()", 0},
		{"f := func() {}; for _, f = range []func(){} {}; f()", 0},
		{"f := func() {}; g := func(){ f = func(){} }; g(); f()", 1},
	} {
		body := "func F() { " + test.body + " }"
		in := tempModule(t, map[string]string{"p.go": "package p\n" + body + "\ntype callback func()\nfunc (p *callback) reset() { *p = nil }\n"}, "")
		in.Index = outlineIndex("p.go", testDefinition("F", []int32{1, 5, 6}, []int32{1, 0, 1, int32(len(body))}))
		status, rows := Layer(t.Context(), in)
		wantLayer(t, status, rows, nil, []string{"p.go"})
		nodes := outlineAt(t, rows, "p.go", 1, 5)
		got := renderOutline(nodes)
		if strings.Count(got, " target=") != test.targets {
			t.Fatalf("%s: %s", body, got)
		}
		if test.targets == 2 && (*nodes[2].Target != *nodes[1].Name || *nodes[3].Target != *nodes[0].Name) {
			t.Errorf("shadowed target: %s", got)
		}
	}
}
