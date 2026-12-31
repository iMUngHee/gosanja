package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"maps"
	"os"
	"path/filepath"
	"reflect"
	"regexp"
	"slices"
	"sort"
	"strings"
	"testing"
)

// flowSnapshot indexes a copy of go-flow, named go-flow, through the engine, which finds the
// adapter by itself, and validates the snapshot.
func flowSnapshot(t *testing.T, w *world, extra ...string) (root, out string) {
	t.Helper()
	root = w.flow("go-flow")
	out = filepath.Join(w.dir, "snapshot-"+strings.Join(extra, "-"))
	args := append([]string{"index", "--without-sources", "--root", root, "--out", out}, extra...)
	if code, stderr := w.engine(args...); code != 0 {
		t.Fatalf("gosanja index exit %d: %s", code, stderr)
	}
	if code, stderr := w.engine("validate", out, "--root", root); code != 0 {
		t.Fatalf("gosanja validate exit %d: %s", code, stderr)
	}
	return root, out
}

// sameTree reports the files that differ between two directories, byte for byte.
func sameTree(t *testing.T, got, want string) []string {
	t.Helper()
	read := func(dir string) map[string][]byte {
		files := map[string][]byte{}
		err := filepath.WalkDir(dir, func(p string, d os.DirEntry, err error) error {
			if err != nil || d.IsDir() {
				return err
			}
			rel, _ := filepath.Rel(dir, p)
			files[rel], err = os.ReadFile(p)
			return err
		})
		if err != nil {
			t.Fatal(err)
		}
		return files
	}
	g, w := read(got), read(want)
	var differ []string
	for name := range g {
		if !bytes.Equal(g[name], w[name]) {
			differ = append(differ, name)
		}
	}
	for name := range w {
		if _, ok := g[name]; !ok {
			differ = append(differ, name)
		}
	}
	sort.Strings(differ)
	return differ
}

// goVersion is the version word in the build of a manifest.
var goVersion = regexp.MustCompile(`"toolchain":"[^"]*"`)

// goldenDiffers gives the files in which a snapshot of go-flow differs from the checked-in one,
// whatever version of Go the host has.
func goldenDiffers(t *testing.T, snapshot string) []string {
	t.Helper()
	golden := filepath.Join(t.TempDir(), "expected")
	copyTree(t, filepath.Join(repo(t), "fixtures", "go-flow", "expected"), golden)
	own, err := os.ReadFile(filepath.Join(snapshot, "manifest.json"))
	if err != nil {
		t.Fatal(err)
	}
	manifest := filepath.Join(golden, "manifest.json")
	checkedIn, err := os.ReadFile(manifest)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(manifest, goVersion.ReplaceAllLiteral(checkedIn, goVersion.Find(own)), 0o644); err != nil {
		t.Fatal(err)
	}
	return sameTree(t, snapshot, golden)
}

func TestEndToEnd(t *testing.T) {
	w := newWorld(t)
	_, out := flowSnapshot(t, w, "--target", "linux-amd64")
	if differ := goldenDiffers(t, out); len(differ) != 0 {
		t.Errorf("the snapshot differs from fixtures/go-flow/expected in %v", differ)
	}
	var manifest struct {
		Scopes []struct {
			Adapter struct{ Name, Contract string } `json:"adapter"`
			Layers  map[string]string               `json:"layers"`
		} `json:"scopes"`
	}
	data, _ := os.ReadFile(filepath.Join(out, "manifest.json"))
	if err := json.Unmarshal(data, &manifest); err != nil || len(manifest.Scopes) != 1 {
		t.Fatalf("manifest %s: %v", data, err)
	}
	scope := manifest.Scopes[0]
	if scope.Adapter.Name != "go" || scope.Adapter.Contract != "0.9" ||
		!reflect.DeepEqual(scope.Layers, map[string]string{"base": "present", "syntax": "present", "calls": "present", "build": "present"}) {
		t.Errorf("scope %+v", scope)
	}

	_, requested := flowSnapshot(t, w, "--layers", "base,syntax")
	s := readSnapshot(t, requested)
	if s.layers["calls"] != "not-requested" || countGaps(s, "missing-layer", "calls") != 0 {
		t.Errorf("--layers base,syntax: layers %v, gaps %v", s.layers, s.gaps)
	}

	code, stderr := w.engine("adapter", "list")
	if code != 0 {
		t.Fatalf("gosanja adapter list exit %d", code)
	}
	listed := false
	for _, line := range strings.Split(stderr, "\n") {
		listed = listed || strings.HasPrefix(line, "go ")
	}
	if !listed || !strings.Contains(stderr, "requires go: found ") || strings.Contains(stderr, "requires scip-go") {
		t.Errorf("gosanja adapter list:\n%s", stderr)
	}
}

func countGaps(s snapshot, kind, layer string) int {
	n := 0
	for _, g := range s.gaps {
		if g["gap"] == kind && (layer == "" || g["layer"] == layer) {
			n++
		}
	}
	return n
}

const flowKey = "gomod:example.com/goflow:`example.com/goflow`/"
const meterKey = "gomod:example.com/goflow:`example.com/goflow/meter`/"
const testKey = "gomod:example.com/goflow:`example.com/goflow_test`/"

func TestSnapshotFacts(t *testing.T) {
	w := newWorld(t)
	_, out := flowSnapshot(t, w)
	_, control := flowSnapshot(t, w, "--layers", "base")
	s := readSnapshot(t, out)
	for _, dir := range []string{out, control} {
		assertMergedPackage(t, dir, flowKey, []string{"flow.go", "flow_test.go", "tagged.go", "zz_generated.go"})
		var meter map[string]any
		for _, row := range jsonl(t, filepath.Join(dir, "entities.jsonl")) {
			if row["key"] == meterKey {
				meter = row
			}
		}
		if def, _ := meter["def"].(map[string]any); def["file"] != "meter/meter.go" {
			t.Errorf("%s: single-file meter package missing def: %v", dir, meter)
		}
	}
	if len(s.gaps) != 9 {
		t.Errorf("got %d gaps, want 9", len(s.gaps))
	}

	// Each item, at the name position read off the source (zero-based line, byte column), has
	// a syntax row keyed to the entity defined there.
	entities := jsonl(t, filepath.Join(out, "entities.jsonl"))
	rows := map[string]map[string]any{}
	for _, r := range jsonl(t, filepath.Join(out, "syntax.jsonl")) {
		rows[r["key"].(string)] = r
	}
	at := func(file string, line, col int) (string, bool) {
		for _, e := range entities {
			def, _ := e["def"].(map[string]any)
			name, _ := def["name"].([]any)
			if def["file"] == file && len(name) == 4 && name[0] == float64(line) && name[1] == float64(col) {
				return e["key"].(string), true
			}
		}
		return "", false
	}
	for _, item := range []struct {
		file      string
		line, col int
		key       string
	}{
		{"flow.go", 8, 5, flowKey + "Count#"},
		{"flow.go", 10, 6, flowKey + "DefaultCount."},
		{"flow.go", 12, 4, flowKey + "A."},
		{"flow.go", 12, 7, flowKey + "B."},
		{"flow.go", 13, 4, flowKey + "F."},
		{"flow.go", 13, 7, flowKey + "G."},
		{"flow.go", 14, 7, flowKey + "Marker."},
		{"flow.go", 17, 5, flowKey + "Shape#"},
		{"flow.go", 18, 1, flowKey + "Shape#Score."},
		{"flow.go", 22, 5, flowKey + "Loader#"},
		{"flow.go", 23, 1, flowKey + "Loader#Load."},
		{"flow.go", 29, 5, flowKey + "EmbeddedValue#"},
		{"flow.go", 33, 5, flowKey + "EmbeddedPointer#"},
		{"flow.go", 38, 5, flowKey + "seed()."},
		{"flow.go", 40, 5, flowKey + "Max()."},
		{"flow.go", 42, 5, flowKey + "make2()."},
		{"flow.go", 46, 5, flowKey + "IsVersion()."},
		{"flow.go", 49, 5, flowKey + "Promoted()."},
		{"flow.go", 56, 5, flowKey + "signal()."},
		{"flow.go", 57, 5, flowKey + "awaitSignal()."},
		{"flow.go", 60, 5, flowKey + "Flow()."},
		{"meter/meter.go", 2, 5, meterKey + "Circle#"},
		{"meter/meter.go", 6, 16, meterKey + "Circle#Score()."},
		{"meter/meter.go", 8, 5, meterKey + "Gauge#"},
		{"meter/meter.go", 12, 16, meterKey + "Gauge#Load()."},
		{"meter/meter.go", 14, 5, meterKey + "Box#"},
		{"meter/meter.go", 18, 5, meterKey + "NewBox()."},
		{"meter/meter.go", 20, 16, meterKey + "Box#Get()."},
		{"meter/meter.go", 22, 5, meterKey + "Double()."},
		{"meter/meter.go", 24, 5, meterKey + "Max()."},
		{"tagged.go", 4, 5, flowKey + "Tagged()."},
		{"external_test.go", 9, 5, testKey + "TestPublicCalls()."},
	} {
		key, ok := at(item.file, item.line, item.col)
		switch {
		case !ok:
			t.Errorf("no entity defined at %s %d:%d", item.file, item.line, item.col)
		case key != item.key:
			t.Errorf("%s %d:%d: entity %s, want %s", item.file, item.line, item.col, key, item.key)
		case rows[key] == nil:
			t.Errorf("no syntax row for %s", key)
		}
	}
	for _, g := range s.gaps {
		if g["layer"] == "syntax" && (g["gap"] == "unanchored" || g["gap"] == "position-out-of-range" || g["gap"] == "failed-layer") {
			t.Errorf("gap %v", g)
		}
	}

	// Declared calls, each by its evidence site, none of them in the control.
	calls := callSites(t, out)
	controlCalls := callSites(t, control)
	for _, want := range []struct {
		what, from, to string
		line, col      int
	}{
		{"a static call after a non-ASCII identifier", flowKey + "Flow().", flowKey + "seed().", 65, 19},
		{"a method call", flowKey + "Promoted().", meterKey + "Circle#Score().", 53, 15},
		{"a promoted call through an embedded value", flowKey + "Promoted().", meterKey + "Circle#Score().", 53, 31},
		{"a promoted call through an embedded pointer", flowKey + "Promoted().", meterKey + "Gauge#Load().", 53, 49},
		{"an instantiated generic call in the package", flowKey + "Flow().", flowKey + "Max().", 63, 32},
		{"an instantiated generic call across packages", flowKey + "Flow().", meterKey + "Max().", 63, 54},
		{"an inferred generic call across packages", flowKey + "Flow().", meterKey + "Max().", 63, 76},
		{"a call from the external test", testKey + "TestPublicCalls().", flowKey + "Max().", 10, 16},
	} {
		site := fmt.Sprintf("%s -> %s at %d:%d", want.from, want.to, want.line, want.col)
		if !calls[site] {
			t.Errorf("%s: no declared call %s", want.what, site)
		}
		if controlCalls[site] {
			t.Errorf("%s: the control holds %s", want.what, site)
		}
	}

	// Only the two calls without a written callee remain open. The outline links bump.
	var open []string
	for _, g := range s.gaps {
		if g["gap"] == "open-call" {
			open = append(open, fmt.Sprintf("%s %v", g["file"], g["range"]))
		}
	}
	if want := []string{"flow.go [63 87 63 97]", "flow.go [63 99 63 106]"}; !reflect.DeepEqual(open, want) {
		t.Errorf("open-call gaps %v, want %v", open, want)
	}

	// Both forms of implements, as scip-go writes them; Circle implements Shape although only
	// its value has Score, and the control holds the same rows.
	implements := func(dir string) []string {
		var out []string
		for _, r := range jsonl(t, filepath.Join(dir, "relations.jsonl")) {
			if r["rel"] == "implements" {
				out = append(out, r["from"].(string)+" -> "+r["to"].(string))
			}
		}
		sort.Strings(out)
		return out
	}
	wantImplements := []string{
		flowKey + "EmbeddedPointer# -> " + flowKey + "Loader#",
		flowKey + "EmbeddedValue# -> " + flowKey + "Shape#",
		meterKey + "Circle# -> " + flowKey + "Shape#",
		meterKey + "Circle#Score(). -> " + flowKey + "Shape#Score.",
		meterKey + "Gauge# -> " + flowKey + "Loader#",
		meterKey + "Gauge#Load(). -> " + flowKey + "Loader#Load.",
	}
	sort.Strings(wantImplements)
	if got := implements(out); !reflect.DeepEqual(got, wantImplements) {
		t.Errorf("implements\n got %v\nwant %v", got, wantImplements)
	}
	if got := implements(control); !reflect.DeepEqual(got, wantImplements) {
		t.Errorf("control implements %v", got)
	}

	overlap := false
	for _, g := range s.gaps {
		overlap = overlap || g["gap"] == "overlapping-bodies" &&
			reflect.DeepEqual(g["keys"], []any{flowKey + "A.", flowKey + "B."})
	}
	if !overlap {
		t.Errorf("no overlapping-bodies gap for A and B")
	}
	if got, want := s.skippedGaps(), []string{
		"base cgo.go build-constraint", "base ignored.go build-constraint", "base ignored/ignored.go build-constraint",
		"calls flow.go indirect-call", "calls flow.go package-initializer",
	}; !reflect.DeepEqual(got, want) {
		t.Errorf("skipped-file gaps %v, want %v", got, want)
	}
}

// callSites are a snapshot's declared calls, one per evidence site, as "from -> to at line:col".
func callSites(t *testing.T, dir string) map[string]bool {
	t.Helper()
	sites := map[string]bool{}
	for _, r := range jsonl(t, filepath.Join(dir, "relations.jsonl")) {
		if r["rel"] != "call" || r["resolution"] != "declared" {
			continue
		}
		evidence, _ := r["evidence"].([]any)
		for _, e := range evidence {
			ev := e.(map[string]any)
			sites[fmt.Sprintf("%s -> %s at %v:%v", r["from"], r["to"], ev["line"], ev["col"])] = true
		}
	}
	return sites
}

// What stands outside every declaration of a file belongs to the package: its imports, a
// declaration without a name, and the values of two names declared together.
func TestFileScopeReferencesBelongToThePackage(t *testing.T) {
	const module = "example.com/scope"
	w := newEmbeddedWorld(t)
	root := w.simple("scope", map[string]string{
		"a.go": "package m\n\nimport (\n\t_ \"" + module + "/blank\"\n\t\"" + module + "/plain\"\n)\n\n" +
			"var _ = plain.F\n\nvar x, y = plain.Pair()\n\nfunc Use() { plain.F() }\n",
		"b.go":           "package m\n\nvar Both = x + y\n",
		"blank/blank.go": "package blank\n",
		"plain/plain.go": "package plain\n\nfunc F() {}\n\nfunc Pair() (int, int) { return 1, 2 }\n",
		// One file, a byte order mark, and no line end after the last line.
		"solo/solo.go": "\ufeffpackage solo\n\nimport _ \"" + module + "/blank\"",
	})
	out := filepath.Join(w.dir, "snapshot")
	if code, stderr := w.engine("index", "--root", root, "--out", out); code != 0 {
		t.Fatalf("gosanja index exit %d: %s", code, stderr)
	}
	if code, stderr := w.engine("validate", out, "--root", root); code != 0 {
		t.Fatalf("gosanja validate exit %d: %s", code, stderr)
	}
	for _, row := range jsonl(t, filepath.Join(out, "gaps.jsonl")) {
		if row["gap"] == "unattributed-references" {
			t.Errorf("a reference has no owner: %v", row)
		}
	}
	got := map[string]bool{}
	for _, row := range jsonl(t, filepath.Join(out, "relations.jsonl")) {
		sites, _ := row["sites"].([]any)
		for _, site := range sites {
			at := site.([]any)
			got[fmt.Sprintf("%v -> %v at %v:%v", row["from"], row["to"], at[0], at[1].(float64)+1)] = true
		}
	}
	key := func(path, name string) string { return "gomod:" + module + ":`" + module + path + "`/" + name }
	for _, want := range []string{
		key("", "") + " -> " + key("/blank", "") + " at a.go:4",
		key("", "") + " -> " + key("/plain", "") + " at a.go:5",
		key("", "") + " -> " + key("/plain", "F().") + " at a.go:8",
		key("", "") + " -> " + key("/plain", "Pair().") + " at a.go:10",
		key("", "Use().") + " -> " + key("/plain", "F().") + " at a.go:12",
		key("", "Both.") + " -> " + key("", "x.") + " at b.go:3",
		key("/solo", "") + " -> " + key("/blank", "") + " at solo/solo.go:3",
	} {
		if !got[want] {
			t.Errorf("missing %s", want)
		}
	}
	if t.Failed() {
		t.Log(slices.Sorted(maps.Keys(got)))
	}
}

// A file that ends in the middle of a declaration has no position for the end of it. The
// package still has a definition there, whose body ends with the text.
func TestAnUnfinishedFileKeepsItsPackage(t *testing.T) {
	const module = "example.com/broken"
	type body = []any
	cases := map[string]struct {
		text string
		body body
	}{
		"type":     {"type T struct {\n\tA int\n", body{0.0, 0.0, 5.0, 6.0}},
		"value":    {"var (\n\tA = lib.F()\n", body{0.0, 0.0, 5.0, 12.0}},
		"import":   {"import (\n\t\"" + module + "/lib\"\n", body{0.0, 0.0, 5.0, 25.0}},
		"function": {"func G() {\n\tlib.F()\n\n\n", body{0.0, 0.0, 5.0, 8.0}},
		"raw":      {"var S = `open\nend\n", body{0.0, 0.0, 5.0, 3.0}},
		"rest":     {"func G() {}\n}} rest\r\n", body{0.0, 0.0, 5.0, 7.0}},
		"assign":   {"var a = 1\nvar b =\n\n", body{0.0, 0.0, 5.0, 7.0}},
		"bracket":  {"var A = (lib.F()）\n", body{0.0, 0.0, 4.0, 19.0}},
		"brace":    {"type T struct {\n\tA int\n｝\n", body{0.0, 0.0, 6.0, 3.0}},
	}
	files := map[string]string{
		"lib/lib.go": "package lib\n\nfunc F() int { return 1 }\n",
		"two/a.go":   "package two\n\nfunc A() {}\n",
		"two/x.go":   "package two\n\ntype T struct {\n\tA int\n",
	}
	for name, c := range cases {
		files["p"+name+"/x.go"] = "package p" + name + "\n\nimport \"" + module + "/lib\"\n\n" + c.text
	}
	w := newEmbeddedWorld(t)
	root := w.simple("broken", files)
	out := filepath.Join(w.dir, "snapshot")
	if code, stderr := w.engine("index", "--root", root, "--out", out); code != 0 {
		t.Fatalf("gosanja index exit %d: %s", code, stderr)
	}
	if code, stderr := w.engine("validate", out, "--root", root); code != 0 {
		t.Fatalf("gosanja validate exit %d: %s", code, stderr)
	}
	entities := map[any]map[string]any{}
	for _, row := range jsonl(t, filepath.Join(out, "entities.jsonl")) {
		entities[row["name"]] = row
	}
	for name, c := range cases {
		def, _ := entities[module+"/p"+name]["def"].(map[string]any)
		if !reflect.DeepEqual(def["body"], any(c.body)) {
			t.Errorf("%s: body %v, want %v", name, def["body"], c.body)
		}
	}
	decls, _ := entities[module+"/two"]["decls"].([]any)
	if len(decls) != 2 || !reflect.DeepEqual(decls[1].(map[string]any)["body"], any(body{0.0, 0.0, 3.0, 6.0})) {
		t.Errorf("two: %v", entities[module+"/two"])
	}
	for _, row := range jsonl(t, filepath.Join(out, "gaps.jsonl")) {
		if row["gap"] == "unresolved-root" || row["gap"] == "unattributed-references" {
			t.Errorf("unexpected gap %v", row)
		}
	}
}

// Go checks a package once more for the tests inside it, so its importers and its own files see
// two types for each of its declarations.
func TestAnInterfaceKeepsItsImplementationsNextToTests(t *testing.T) {
	const module = "example.com/kept"
	repeated := func(format string, count int) string {
		var all strings.Builder
		for i := range count {
			fmt.Fprintf(&all, format, i, i+1)
		}
		return all.String()
	}
	files := map[string]string{
		"store/store.go": `package store

type Item struct{ N int }

type Store interface {
	Save(items ...Item) error
}

type Sealed interface {
	Open() Item
	sealed()
}

type Unimplemented struct{}

func (Unimplemented) Open() Item { return Item{} }
func (Unimplemented) sealed()    {}

type Wrapped struct{ Store }

type Cell[T any] interface {
	Get() T
	Put(value T)
}

type Visitor interface {
	Visit(named interface{ Name() Item })
}

type Getter interface{ Get() Item }

type typeparam struct{}

type User[T any] interface{ Use(typeparam, T) }

type Used struct{}

func (Used) Use(typeparam, int) {}

type Text interface{ ~string | Item }

type Reader[T Text] interface{ Read(T) }

type Made[T any, P interface {
	*T
	Reset()
}] interface{ Make() P }

type Word interface {
	~string
	Spell() Item
}

type Sorter[S ~[]E, E any] interface{ Sort(S) }

type Table[K comparable, V any] interface{ Find(K) V }

type Decoder[T any, P interface {
	*T
	Reset()
}] interface{ Decode() T }

type Converts interface{ Convert(int) }

type Uses[C Converts] interface{ Convert(C) }

type Counter interface{ Count(int) }

type Base struct{}

func (Base) Count(string) {}

type Counts struct{ Base }

type Prints interface{ Print() Item }

type Printer[P Prints] interface{ Out(P) }

type Bare struct{}

type Outs struct{}

func (Outs) Out(Bare) {}
`,
		"mem/mem.go": `package mem

import (
	"` + module + `/deep"
	"` + module + `/store"
)

var _ deep.Diver

type Item struct{ N int }

type Mem struct{}

func (*Mem) Save(items ...store.Item) error { return nil }

type Other struct{}

func (Other) Save(items ...Item) error { return nil }

type One struct{}

func (One) Save(items []store.Item) error { return nil }

type Served struct{ store.Unimplemented }

func (Served) Open() store.Item { return store.Item{} }

type Unsealed struct{}

func (Unsealed) Open() store.Item { return store.Item{} }
func (Unsealed) sealed()          {}

type Pair struct{}

func (Pair) Get() (item store.Item) { return }
func (Pair) Put(store.Item)         {}

type Mixed struct{}

func (Mixed) Get() (number int) { return }
func (Mixed) Put(store.Item)    {}

type Box[T any] struct{ value T }

func (box Box[T]) Get() T { return box.value }

type Twin[A, B any] struct{ value B }

func (twin Twin[A, B]) Get() B { return twin.value }
func (Twin[A, B]) Put(A)       {}

type Nested[T any] struct{ value T }

func (nested Nested[T]) Get() []T { return nil }
func (Nested[T]) Put(T)           {}

type Walk struct{}

func (Walk) Visit(interface{ Name() store.Item }) {}

type Stray struct{}

func (Stray) Visit(interface{ Size() store.Item }) {}

type Page string

type ReadsPage struct{}

func (ReadsPage) Read(Page) {}

type ReadsItem struct{}

func (ReadsItem) Read(store.Item) {}

type ReadsNumber struct{}

func (ReadsNumber) Read(int) {}

type Cleared struct{}

func (*Cleared) Reset() {}

type MakesCleared struct{}

func (MakesCleared) Make() *Cleared { return nil }

type MakesPage struct{}

func (MakesPage) Make() *Page { return nil }

func (Page) Spell() (item store.Item) { return }

func (ReadsNumber) Spell() (item store.Item) { return }

type Reads[T store.Text] struct{}

func (Reads[T]) Read(T) {}

type Makes[T any, P interface {
	*T
	Reset()
}] struct{}

func (Makes[T, P]) Make() P { return nil }

type Sorts[S ~[]E, E any] struct{}

func (Sorts[S, E]) Sort(S) {}

type Key[T any] struct{ value T }

type Finds[T any] struct{}

func (Finds[T]) Find(Key[T]) (value T) { return }

type DecodesCleared struct{}

func (DecodesCleared) Decode() (value Cleared) { return }

type DecodesNumber struct{}

func (DecodesNumber) Decode() (number int) { return }

type Generic struct{}

func (Generic) Convert[P any](P) {}

type UsesGeneric struct{}

func (UsesGeneric) Convert(Generic) {}
`,
		"deep/deep.go": `package deep

import "` + module + `/store"

type Diver interface{ Dive(store.Item) }

type diver struct{}

func (diver) Float(store.Item) {}
`,
		// The arguments of Grows would have 2 to the power of 18 parts.
		"grown/grown.go": `package grown

type Pair[A, B any] struct{}

type Same[` + repeated("P%[1]d, ", 18) + `Z any] interface {
	Grow(` + repeated("P%[1]d, ", 18) + `)
	Keep(` + repeated("P%[1]d, ", 18) + `)
}

type Grows[` + repeated("P%[1]d, ", 18) + `P18 any] struct{}

func (Grows[` + repeated("P%[1]d, ", 18) + `P18]) Grow(` + repeated("Pair[P%[2]d, P%[2]d], ", 18) + `) {}
func (Grows[` + repeated("P%[1]d, ", 18) + `P18]) Keep(` + repeated("P%[1]d, ", 18) + `) {}
`,
		// An editor can save code that does not compile.
		"broken/broken.go": `package broken

type Loop interface{ Turn(interface{ Loop }) }

type Turns struct{}

func (Turns) Turn(interface{ Loop }) {}

type Misses interface{ Miss(Missing) }

type Missed struct{}

func (Missed) Miss(Absent) {}
`,
	}
	want := []string{
		"broken.Turns -> broken.Loop",
		"broken.Turns.Turn -> broken.Loop.Turn",
		"mem.Box -> store.Getter",
		"mem.Box.Get -> store.Getter.Get",
		"mem.DecodesCleared -> store.Decoder",
		"mem.DecodesCleared.Decode -> store.Decoder.Decode",
		"mem.Finds -> store.Table",
		"mem.Finds.Find -> store.Table.Find",
		"mem.Makes -> store.Made",
		"mem.Makes.Make -> store.Made.Make",
		"mem.MakesCleared -> store.Made",
		"mem.MakesCleared.Make -> store.Made.Make",
		"mem.Mem -> store.Store",
		"mem.Mem.Save -> store.Store.Save",
		"mem.Page -> store.Word",
		"mem.Page.Spell -> store.Word.Spell",
		"mem.Pair -> store.Cell",
		"mem.Pair -> store.Getter",
		"mem.Pair.Get -> store.Cell.Get",
		"mem.Pair.Get -> store.Getter.Get",
		"mem.Pair.Put -> store.Cell.Put",
		"mem.Reads -> store.Reader",
		"mem.Reads.Read -> store.Reader.Read",
		"mem.ReadsItem -> store.Reader",
		"mem.ReadsItem.Read -> store.Reader.Read",
		"mem.ReadsPage -> store.Reader",
		"mem.ReadsPage.Read -> store.Reader.Read",
		"mem.Served -> store.Sealed",
		"mem.Served.Open -> store.Sealed.Open",
		"mem.Sorts -> store.Sorter",
		"mem.Sorts.Sort -> store.Sorter.Sort",
		"mem.Twin -> store.Cell",
		"mem.Twin -> store.Getter",
		"mem.Twin.Get -> store.Cell.Get",
		"mem.Twin.Get -> store.Getter.Get",
		"mem.Twin.Put -> store.Cell.Put",
		"mem.Walk -> store.Visitor",
		"mem.Walk.Visit -> store.Visitor.Visit",
		"store.Unimplemented -> store.Sealed",
		"store.Unimplemented.Open -> store.Sealed.Open",
		"store.Unimplemented.sealed -> store.Sealed.sealed",
		"store.Used -> store.User",
		"store.Used.Use -> store.User.Use",
		"store.Wrapped -> store.Store",
	}
	short := func(key any) string {
		name := strings.TrimPrefix(key.(string), "gomod:"+module+":`"+module+"/")
		return strings.TrimRight(strings.NewReplacer("`/", ".", "#", ".", "()", "").Replace(name), ".")
	}
	for _, tested := range []bool{false, true} {
		if tested {
			// The first test adds methods to types of its package. One hides the method of an embedded
			// type, and one makes a type an argument for another interface. The second test's package
			// sees them, and meets the types of a package that it does not import itself. The types of
			// the last one meet none of theirs.
			files["store/inside_test.go"] = `package store

type hidden interface{ hide() }

func (Item) hide() {}

func (Counts) Count(int) {}

func (Bare) Print() (item Item) { return }
`
			files["store/outside_test.go"] = `package store_test

import (
	"` + module + `/mem"
	"` + module + `/store"
)

type fake struct{}

func (fake) Save(...store.Item) error { return nil }
func (fake) Dive(store.Item)          {}

type floater interface{ Float(store.Item) }

type closer interface{ Close() }

type reader interface{ Read(store.Item) }

var _ reader = mem.ReadsItem{}
`
			files["mem/mem_test.go"] = `package mem

type closes struct{}

func (closes) Close() {}
`
			want = append(want,
				"deep.diver -> store_test.floater",
				"deep.diver.Float -> store_test.floater.Float",
				"mem.Reads -> store_test.reader",
				"mem.Reads.Read -> store_test.reader.Read",
				"mem.ReadsItem -> store_test.reader",
				"mem.ReadsItem.Read -> store_test.reader.Read",
				"store.Bare -> store.Prints",
				"store.Bare.Print -> store.Prints.Print",
				"store.Counts -> store.Counter",
				"store.Counts.Count -> store.Counter.Count",
				"store.Item -> store.hidden",
				"store.Item.hide -> store.hidden.hide",
				"store.Outs -> store.Printer",
				"store.Outs.Out -> store.Printer.Out",
				"store_test.fake -> deep.Diver",
				"store_test.fake -> store.Store",
				"store_test.fake.Dive -> deep.Diver.Dive",
				"store_test.fake.Save -> store.Store.Save")
			slices.Sort(want)
		}
		w := newEmbeddedWorld(t)
		root := w.simple("kept", files)
		out := filepath.Join(w.dir, "snapshot")
		if code, stderr := w.engine("index", "--root", root, "--out", out); code != 0 {
			t.Fatalf("gosanja index exit %d: %s", code, stderr)
		}
		var got []string
		for _, row := range jsonl(t, filepath.Join(out, "relations.jsonl")) {
			if row["rel"] == "implements" {
				got = append(got, short(row["from"])+" -> "+short(row["to"]))
			}
		}
		slices.Sort(got)
		if !slices.Equal(got, want) {
			t.Errorf("tests inside the package: %t\n got %q\nwant %q", tested, got, want)
		}
	}
}
