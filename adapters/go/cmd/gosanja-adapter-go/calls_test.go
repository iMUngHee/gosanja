package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"testing"
	"unicode"

	"gosanja/adapters/go/internal/contract"
)

// callModule has the forms of a call that the compiler treats in different ways.
var callModule = map[string]string{
	"go.mod": "module example.com/calls\n\ngo 1.26\n",
	"main.go": `package main

import "example.com/calls/shapes.v2"

func main() {
	println(shapes.Twice(), shapes.Show(shapes.Square{Side: 2}))
	helper()
}

func helper() {}
`,
	"shapes.v2/forms.go": `package shapes

func nothing() {}

func Started() {
	defer nothing()
	defer leaf()
}

func Wrapped[X any](x X) { if false { Wrapped[X](x) } }

var kept = Wrapped[string]

type Alias = Circle

func (a *Alias) Scale() { a.Area() }

func Scaled(c *Circle) { c.Scale() }

func _() { leaf() }

type Tagged struct {
	Circle
	Name string ` + "`json:\"name\"\n\tyaml:\"name\"`" + `
}

func Promoted(t *Tagged) Shape { return t }
`,
	"shapes.v2/linked.go": `package shapes

import _ "unsafe"

//go:linkname pushed example.com/calls/other.pulled
func pushed() { leaf() }
`,
	"shapes.v2/lines.go": `package shapes

func Lines() int {
	return Max(3, 4) + Max[
		int,
	](1, 2)
}
`,
	"shapes.v2/shapes.go": `package shapes

import "strings"

type Shape interface{ Area() int }

type Square struct{ Side int }

func (s Square) Area() int { return s.Side * leaf() }

type Circle struct{ Radius int }

func (c *Circle) Area() int { return c.Radius }

func leaf() int { return 1 }

func Twice() int { return leaf() + leaf() }

func Show(s Shape) int { return s.Area() }

func Known() int { return Square{1}.Area() + (&Circle{2}).Area() }

func Upper() string { return strings.ToUpper("a") }

func Dead() bool { return false && leaf() == 1 || leaf() == 2 }
`,
	"shapes.v2/generic.go": `package shapes

type Stack[T any] struct{ items []T }

func (s *Stack[T]) Push(item T) { s.items = append(s.items, item) }

func Max[T int | float64](a, b T) T {
	if a > b {
		return a
	}
	return b
}

func Largest[T int | float64](items ...T) (largest T) {
	for _, item := range items {
		largest = Max(largest, item)
	}
	return largest
}

func Instances() {
	s := &Stack[struct{ A int }]{}
	s.
		Push(struct{ A int }{leaf()})
	Largest(1, 2)
	Largest(1.5, 2)
	function := Max[int]
	function(1, 2)
}

func Unused[T any](item T) int { return leaf() }
`,
	"shapes.v2/nested.go": `package shapes

func Later(c *Circle) {
	defer c.Area()
	go leaf()
	func() { leaf() }()
	for range Each {
		leaf()
	}
	method := c.Area
	method()
}

func Each(yield func() bool) { yield() }
`,
	"shapes.v2/package.go": `package shapes

var table = leaf()

func init() { leaf() }

func init() { Twice() }
`,
	"shapes.v2/lined.go": `package shapes

func Lined() int {
//line grammar.y:10
	return leaf()
}
`,
	"shapes.v2/shapes_test.go": `package shapes

import "testing"

func TestTwice(t *testing.T) { Twice() }
`,
}

// callRows reads calls.jsonl, with each row as "caller -> callee: text of the call to the end of
// its line". The names and the text are those at the row's positions.
func callRows(t *testing.T, root, out string) []string {
	t.Helper()
	data, err := os.ReadFile(filepath.Join(out, "calls.jsonl"))
	if err != nil {
		t.Fatal(err)
	}
	line := func(file string, number uint32) string {
		text, err := os.ReadFile(filepath.Join(root, file))
		if err != nil {
			t.Fatal(err)
		}
		return strings.Split(string(text), "\n")[number]
	}
	name := func(at contract.Anchor) string {
		rest := line(at.File, at.Line)[at.Col:]
		end := strings.IndexFunc(rest, func(r rune) bool { return !unicode.IsLetter(r) && !unicode.IsDigit(r) })
		return rest[:end]
	}
	rows := []string{}
	for row := range bytes.Lines(data) {
		validate(t, "call-evidence.schema.json", row)
		var call contract.CallEvidence
		if err := json.Unmarshal(row, &call); err != nil {
			t.Fatal(err)
		}
		if call.Mechanism != "static" || call.Resolution != "direct" || call.Build != "packages" {
			t.Errorf("row %s", row)
		}
		site := "line " + strings.TrimSpace(line(call.Site.File, call.Site.Line))
		if call.Site.Col != nil {
			site = line(call.Site.File, call.Site.Line)[*call.Site.Col:]
		}
		rows = append(rows, fmt.Sprintf("%s -> %s: %s", name(call.Caller), name(call.Callee), site))
	}
	return rows
}

func TestCalls(t *testing.T) {
	w := newEmbeddedWorld(t)
	root := w.module("calls", callModule)
	out, code, stderr := w.index(w.caller(nil), root, "--layers", "base,calls", "--target", "linux-amd64")
	if code != 0 {
		t.Fatalf("exit %d: %s", code, stderr)
	}
	want := []string{
		"main -> Twice: Twice(), shapes.Show(shapes.Square{Side: 2}))",
		"main -> Show: Show(shapes.Square{Side: 2}))",
		"main -> helper: helper()",
		"Started -> leaf: leaf()",
		"Scale -> Area: Area() }",
		"Scaled -> Scale: Scale() }",
		"Largest -> Max: Max(largest, item)",
		"Instances -> Push: Push(struct{ A int }{leaf()})",
		"Instances -> leaf: leaf()})",
		"Instances -> Largest: Largest(1, 2)",
		"Instances -> Largest: Largest(1.5, 2)",
		"Lined -> leaf: leaf()",
		"Lines -> Max: Max(3, 4) + Max[",
		"Later -> Area: Area()",
		"Later -> leaf: leaf()",
		"Later -> leaf: leaf() }()",
		"Later -> leaf: leaf()",
		"init -> leaf: leaf() }",
		"init -> Twice: Twice() }",
		"Area -> leaf: leaf() }",
		"Twice -> leaf: leaf() + leaf() }",
		"Twice -> leaf: leaf() }",
		"Known -> Area: Area() + (&Circle{2}).Area() }",
		"Known -> Area: Area() }",
		// One of the two calls has no code, and the listing does not say which.
		"Dead -> leaf: line func Dead() bool { return false && leaf() == 1 || leaf() == 2 }",
	}
	if got := callRows(t, root, out); !reflect.DeepEqual(got, want) {
		t.Errorf("rows\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
	r := result(t, out)
	skipped := []contract.Skipped{
		{File: "shapes.v2/forms.go", Code: "indirect-call"},
		{File: "shapes.v2/generic.go", Code: "indirect-call"},
		{File: "shapes.v2/lines.go", Code: "uncorroborated"},
		{File: "shapes.v2/linked.go", Code: "uncorroborated"},
		{File: "shapes.v2/nested.go", Code: "callee-not-indexed"},
		{File: "shapes.v2/nested.go", Code: "indirect-call"},
		{File: "shapes.v2/nested.go", Code: "uncorroborated"},
		{File: "shapes.v2/package.go", Code: "package-initializer"},
		{File: "shapes.v2/shapes.go", Code: "indirect-call"},
	}
	if entry := r.Layers["calls"]; entry.Status != "ok" || !reflect.DeepEqual(entry.Skipped, skipped) {
		t.Errorf("calls %+v, want %+v; %s", entry, skipped, stderr)
	}
	build := contract.BuildContext{ID: "packages", Toolchain: r.Tools[0].Version, Target: "linux-amd64", Profile: "unoptimized"}
	if !reflect.DeepEqual(r.Builds, []contract.BuildContext{build}) {
		t.Errorf("builds %+v, want %+v", r.Builds, build)
	}

	again, code, stderr := w.index(w.caller(nil), root, "--layers", "base,calls", "--target", "linux-amd64")
	if code != 0 {
		t.Fatalf("exit %d: %s", code, stderr)
	}
	for _, name := range []string{"calls.jsonl", "result.json"} {
		first, _ := os.ReadFile(filepath.Join(out, name))
		if second, err := os.ReadFile(filepath.Join(again, name)); err != nil || !bytes.Equal(first, second) {
			t.Errorf("another run gives another %s: %v", name, err)
		}
	}
}

// The listing reads the same on platforms whose assemblers name instructions in other ways.
func TestCallsOnOtherTargets(t *testing.T) {
	w := newEmbeddedWorld(t)
	root := w.module("calls", callModule)
	var want []string
	for _, target := range []string{"linux-amd64", "linux-riscv64", "linux-ppc64le", "js-wasm"} {
		out, code, stderr := w.index(w.caller(nil), root, "--layers", "base,calls", "--target", target)
		if code != 0 {
			t.Fatalf("%s: exit %d: %s", target, code, stderr)
		}
		got := callRows(t, root, out)
		if want == nil {
			want = got
		}
		if !reflect.DeepEqual(got, want) {
			t.Errorf("%s: rows\n%s\nwant\n%s", target, strings.Join(got, "\n"), strings.Join(want, "\n"))
		}
		if builds := result(t, out).Builds; len(builds) != 1 || builds[0].Target != target {
			t.Errorf("%s: builds %+v", target, builds)
		}
	}
}

func TestCallsSnapshot(t *testing.T) {
	const module = "gomod:example.com/calls:"
	const shapes = module + "`example.com/calls/shapes.v2`/"
	w := newEmbeddedWorld(t)
	root := w.module("calls", callModule)
	out := filepath.Join(w.dir, "snapshot")
	if code, stderr := w.engine("index", "--root", root, "--out", out); code != 0 {
		t.Fatalf("gosanja index exit %d: %s", code, stderr)
	}
	if code, stderr := w.engine("validate", out, "--root", root); code != 0 {
		t.Fatalf("gosanja validate exit %d: %s", code, stderr)
	}
	if layers := readSnapshot(t, out).layers; layers["calls"] != "present" {
		t.Errorf("layers %v", layers)
	}
	direct := map[string]int{}
	for _, relation := range jsonl(t, filepath.Join(out, "relations.jsonl")) {
		if relation["rel"] == "call" && relation["resolution"] == "direct" {
			evidence, _ := relation["evidence"].([]any)
			for _, site := range evidence {
				if relation["src"] != "adapter:go/calls" || site.(map[string]any)["build"] != "packages" {
					t.Errorf("relation %v", relation)
				}
			}
			direct[fmt.Sprintf("%s -> %s", relation["from"], relation["to"])] = len(evidence)
		}
	}
	for call, sites := range map[string]int{
		module + "`example.com/calls`/main(). -> " + shapes + "Twice().": 1,
		shapes + "Twice(). -> " + shapes + "leaf().":                     2,
		shapes + "Largest(). -> " + shapes + "Max().":                    1,
		shapes + "Known(). -> " + shapes + "Circle#Area().":              1,
	} {
		if direct[call] != sites {
			t.Errorf("%s at %d places, want %d; have %v", call, direct[call], sites, direct)
		}
	}
	for call := range direct {
		if strings.HasPrefix(call, shapes+"Show(). ") || strings.HasPrefix(call, shapes+"Unused(). ") {
			t.Errorf("the snapshot has %s", call)
		}
	}
}

// compiles reports whether the go command is asked for compiled packages.
func compiles(args []string) bool {
	return args[0] == "build" || slices.ContainsFunc(args, func(arg string) bool {
		return arg == "-export" || arg == "-export=true" || strings.HasPrefix(arg, "-gcflags=")
	})
}

func TestCallsCompileOnce(t *testing.T) {
	w := newEmbeddedWorld(t)
	root := w.module("calls", callModule)
	w.recordingGo()
	cases := []struct {
		name  string
		extra map[string]string
		args  []string
		cache string // below the output directory, or absolute
		runs  int
	}{
		{name: "without the layer", args: []string{"--layers", "base,syntax,build"}},
		{name: "with the layer", args: []string{"--layers", "base,calls"}, cache: "work/cache", runs: 1},
		{name: "by default", cache: "work/cache", runs: 1},
		{name: "with a cache that stays", args: []string{"--layers", "base,calls"}, runs: 1,
			extra: map[string]string{"GOSANJA_CACHE_DIR": filepath.Join(w.dir, "kept")}, cache: filepath.Join(w.dir, "kept", "go-build")},
	}
	before := listing(t, root)
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			_ = os.Remove(w.gorec)
			out, code, stderr := w.index(w.caller(c.extra), root, c.args...)
			if code != 0 {
				t.Fatalf("exit %d: %s", code, stderr)
			}
			runs := 0
			for _, inv := range readRecord(t, w.gorec) {
				if !compiles(inv.args) {
					continue
				}
				runs++
				cache := c.cache
				if !filepath.IsAbs(cache) {
					cache = filepath.Join(out, cache)
				}
				if inv.cwd != root || inv.vars["GOCACHE"] != cache || inv.vars["GOPROXY"] != "off" || inv.vars["CGO_ENABLED"] != "0" {
					t.Errorf("%v in %s with the variables %v", inv.args, inv.cwd, inv.vars)
				}
			}
			if runs != c.runs {
				t.Errorf("the go command compiled %d times, want %d", runs, c.runs)
			}
			_, err := os.Stat(filepath.Join(out, "calls.jsonl"))
			if _, listed := result(t, out).Layers["calls"]; listed != (c.runs == 1) || (err == nil) != listed {
				t.Errorf("the calls layer is in the result: %v, calls.jsonl: %v", listed, err)
			}
		})
	}
	if after := listing(t, root); !reflect.DeepEqual(before, after) {
		t.Errorf("the module changed: %v", after)
	}
	kept, err := os.ReadDir(filepath.Join(w.dir, "kept", "go-build"))
	if err != nil || len(kept) == 0 {
		t.Errorf("the cache that stays holds %d entries: %v", len(kept), err)
	}
}

// compileThrough is a go command that sends the compiler's listing through a filter.
func compileThrough(filter string) string {
	return `case "$*" in *-gcflags=*)
	{ REALGO "$@" 2>&1 1>&3 | ` + filter + ` 1>&2; } 3>&1
	exit;; esac
exec REALGO "$@"`
}

func TestCallsListingThatCannotBeRead(t *testing.T) {
	cases := []struct{ name, script, code string }{
		{"cut off in a line", compileThrough("head -c 20000"), "listing-unreadable"},
		{"cut off behind a line", compileThrough("sed '/Twice STEXT/,$d'"), "listing-unreadable"},
		{"cut off in front of the data", compileThrough("sed '/^# example.com.calls$/,$ {/^go:cuinfo/,$d}'"), "listing-unreadable"},
		{"without the last package", compileThrough("sed '/^# example.com.calls$/,$d'"), "listing-unreadable"},
		{"printed twice", compileThrough("sed -n 'H;1h;${g;p;p}'"), "listing-unreadable"},
		{"with other names of instructions", compileThrough(`sed 's/\tCALL\t/\tINVOKE\t/'`), "listing-unreadable"},
		{"without addresses", compileThrough("sed '/t=R_CALL/d'"), "listing-unreadable"},
		{"in another form", compileThrough(`sed 's/ (\([^)]*\))\t/ \1 /'`), "listing-unreadable"},
		{"with lines of something else", compileThrough("sed '/leaf STEXT/i compile: warning'"), "listing-unreadable"},
		{"empty", compileThrough("cat >/dev/null; true"), "listing-unreadable"},
		{"of a command that fails", `case "$*" in *-gcflags=*) echo 'go: no such tool' >&2; exit 1;; esac` + "\nexec REALGO \"$@\"", "build-failed"},
	}
	// The go command prints the listing again when it takes a package from its cache.
	cache := map[string]string{"GOSANJA_CACHE_DIR": t.TempDir()}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			w := newEmbeddedWorld(t)
			root := w.module("calls", callModule)
			w.fakeGo(c.script)
			out, code, stderr := w.index(w.caller(cache), root, "--target", "linux-amd64")
			if code != 0 {
				t.Fatalf("exit %d: %s", code, stderr)
			}
			r := result(t, out)
			if entry := r.Layers["calls"]; entry.Status != "failed" || len(entry.Diagnostics) != 1 || entry.Diagnostics[0].Code != c.code {
				t.Errorf("calls %+v, want %s; %s", entry, c.code, stderr)
			}
			if _, err := os.Stat(filepath.Join(out, "calls.jsonl")); !os.IsNotExist(err) || len(r.Builds) != 0 {
				t.Errorf("calls.jsonl: %v, builds %+v", err, r.Builds)
			}
			for _, layer := range []string{"base", "syntax", "build"} {
				if r.Layers[layer].Status != "ok" {
					t.Errorf("%s %+v", layer, r.Layers[layer])
				}
			}
		})
	}
}

func TestCallsOfPackagesThatDoNotCompile(t *testing.T) {
	w := newEmbeddedWorld(t)
	root := w.module("partly", map[string]string{
		"go.mod":          "module example.com/partly\n\ngo 1.26\n",
		"sound/sound.go":  "package sound\n\nfunc leaf() {}\n\nfunc Calls() { leaf() }\n",
		"broken/a.go":     "package broken\n\nfunc leaf() {}\n\nfunc Calls() { leaf() }\n",
		"broken/b.go":     "package broken\n\nvar Wrong int = \"text\"\n",
		"above/above.go":  "package above\n\nimport \"example.com/partly/broken\"\n\nfunc Calls() { broken.Calls() }\n",
		"empty/x_test.go": "package empty\n",
	})
	out, code, stderr := w.index(w.caller(nil), root, "--layers", "base,calls")
	if code != 0 {
		t.Fatalf("exit %d: %s", code, stderr)
	}
	if got, want := callRows(t, root, out), []string{"Calls -> leaf: leaf() }"}; !reflect.DeepEqual(got, want) {
		t.Errorf("rows %q, want %q", got, want)
	}
	want := []contract.Skipped{
		{File: "above/above.go", Code: "build-failed"}, {File: "broken/a.go", Code: "build-failed"}, {File: "broken/b.go", Code: "build-failed"},
	}
	if entry := result(t, out).Layers["calls"]; entry.Status != "ok" || !reflect.DeepEqual(entry.Skipped, want) {
		t.Errorf("calls %+v, want %+v; %s", entry, want, stderr)
	}
}

func TestCallsWithABuildTag(t *testing.T) {
	w := newEmbeddedWorld(t)
	root := w.module("tagged", map[string]string{
		"go.mod":   "module example.com/tagged\n\ngo 1.26\n",
		"a.go":     "package tagged\n\nfunc leaf() {}\n",
		"debug.go": "//go:build debug\n\npackage tagged\n\nfunc Debug() { leaf() }\n",
	})
	out, code, stderr := w.index(w.caller(nil), root, "--layers", "base,calls", "--features", "debug")
	if code != 0 {
		t.Fatalf("exit %d: %s", code, stderr)
	}
	if got, want := callRows(t, root, out), []string{"Debug -> leaf: leaf() }"}; !reflect.DeepEqual(got, want) {
		t.Errorf("rows %q, want %q", got, want)
	}
	if builds := result(t, out).Builds; len(builds) != 1 || !reflect.DeepEqual(builds[0].Features, []string{"debug"}) {
		t.Errorf("builds %+v", builds)
	}
}

func TestCallsWithoutABaseLayer(t *testing.T) {
	w := newEmbeddedWorld(t)
	root := w.module("none", map[string]string{"a.go": "package a\n"})
	out, code, stderr := w.index(w.caller(nil), root)
	if code != 0 {
		t.Fatalf("exit %d: %s", code, stderr)
	}
	if entry := result(t, out).Layers["calls"]; entry.Status != "failed" || entry.Diagnostics[0].Code != "base-failed" {
		t.Errorf("calls %+v", entry)
	}
}
