package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"maps"
	"os"
	"path/filepath"
	"reflect"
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

func TestEndToEnd(t *testing.T) {
	w := newWorld(t)
	_, out := flowSnapshot(t, w, "--target", "linux-amd64")
	if differ := sameTree(t, out, filepath.Join(repo(t), "fixtures", "go-flow", "expected")); len(differ) != 0 {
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
		!reflect.DeepEqual(scope.Layers, map[string]string{"base": "present", "syntax": "present", "calls": "absent", "build": "present"}) {
		t.Errorf("scope %+v", scope)
	}
	if n := countGaps(readSnapshot(t, out), "missing-layer", "calls"); n != 1 {
		t.Errorf("%d missing-layer gaps for calls", n)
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
	if len(s.gaps) != 8 {
		t.Errorf("got %d gaps, want 8", len(s.gaps))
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
