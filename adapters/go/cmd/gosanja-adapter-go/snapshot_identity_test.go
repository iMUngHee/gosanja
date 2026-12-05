package main

import (
	"fmt"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/scip-code/scip/bindings/go/scip"
	"google.golang.org/protobuf/proto"
	"gosanja/adapters/go/internal/contract"
	"gosanja/adapters/go/internal/scipindex"
)

func TestMergedPackage(t *testing.T) {
	const module = "example.com/merge"
	const key = "gomod:" + module + ":`" + module + "`/"
	const constraint = "//go:build go1.21"
	for _, tc := range []struct {
		name, second string
		kept         []string
	}{
		{"one_kept_one_excluded", "", []string{"a.go"}},
		{"two_kept_one_excluded", "package m\n\nfunc B() {}\n", []string{"a.go", "b.go"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			w := newWorld(t)
			root := w.simple("merge", map[string]string{
				"a.go":        constraint + "\n\npackage m\n\nfunc A() {}\n",
				"b.go":        tc.second,
				"excluded.go": "//go:build gosanja_never\n\npackage m\n",
			})
			synthIndex(t, root, module, nil)
			produced, err := scipindex.Read(filepath.Join(root, "index.scip"))
			if err != nil {
				t.Fatal(err)
			}
			if want := append(slices.Clone(tc.kept), "excluded.go"); !slices.Equal(produced.Paths(), want) {
				t.Fatalf("produced paths %v, want %v", produced.Paths(), want)
			}
			baseOut, code, stderr := w.index(w.caller(nil), root, "--layers", "base")
			if code != 0 {
				t.Fatalf("adapter index exit %d: %s", code, stderr)
			}
			retained, err := scipindex.Read(filepath.Join(baseOut, "index.scip"))
			if err != nil {
				t.Fatal(err)
			}
			if !slices.Equal(retained.Paths(), tc.kept) {
				t.Fatalf("published paths %v, want %v", retained.Paths(), tc.kept)
			}
			var wantMerged []string
			if len(tc.kept) == 2 {
				wantMerged = []string{"scip-go gomod " + module + " v0.0.0 `" + module + "`/"}
			}
			if got := result(t, baseOut).Layers[contract.Base].Merged; !slices.Equal(got, wantMerged) {
				t.Errorf("base merged = %v, want %v", got, wantMerged)
			}
			out := filepath.Join(w.dir, "snapshot")
			if code, stderr := w.engine("index", "--root", root, "--out", out); code != 0 {
				t.Fatalf("gosanja index exit %d: %s", code, stderr)
			}
			if code, stderr := w.engine("validate", out, "--root", root); code != 0 {
				t.Fatalf("gosanja validate exit %d: %s", code, stderr)
			}
			if len(tc.kept) == 2 {
				assertMergedPackage(t, out, key, tc.kept)
				return
			}
			var def, tag bool
			for _, row := range jsonl(t, filepath.Join(out, "entities.jsonl")) {
				if row["key"] == key {
					site, _ := row["def"].(map[string]any)
					def = site["file"] == "a.go" && row["decls"] == nil
				}
			}
			for _, row := range jsonl(t, filepath.Join(out, "files.jsonl")) {
				if row["path"] == "a.go" {
					tag = row["constraint"] == constraint
				}
			}
			if !def || !tag {
				t.Errorf("%s: def in a.go = %t, file row with build constraint = %t", key, def, tag)
			}
		})
	}
}

func TestConflictingPackageNamesStayCollision(t *testing.T) {
	const module = "example.com/conflict"
	const key = "gomod:" + module + ":`" + module + "`/"
	w := newWorld(t)
	root := w.simple("conflict", map[string]string{
		"a.go": "package p\n",
		"b.go": "package p\n",
		"c.go": "package q\n",
	})
	// The index gives all three package clauses the same namespace symbol.
	synthIndex(t, root, module, nil)
	baseOut, code, stderr := w.index(w.caller(nil), root, "--layers", "base")
	if code != 0 {
		t.Fatalf("adapter index exit %d: %s", code, stderr)
	}
	if got := result(t, baseOut).Layers[contract.Base].Merged; len(got) != 0 {
		t.Errorf("base merged = %v, want no symbols for conflicting package names", got)
	}
	out := filepath.Join(w.dir, "snapshot")
	if code, stderr := w.engine("index", "--root", root, "--out", out, "--layers", "base"); code != 0 {
		t.Fatalf("gosanja index exit %d: %s", code, stderr)
	}
	assertPackageCollision(t, out, key, []string{"a.go", "b.go", "c.go"})
}

func TestUnverifiedPackageDefinitionStaysCollision(t *testing.T) {
	const module = "example.com/unverified"
	const key = "gomod:" + module + ":`" + module + "`/"
	for _, name := range []string{"utf16", "invalid_utf8", "outside_clause"} {
		t.Run(name, func(t *testing.T) {
			w := newWorld(t)
			root := w.simple("unverified", map[string]string{
				"a.go": "package p\n",
				"b.go": "package p\n",
				"c.go": "package q\n",
			})
			synthIndex(t, root, module, nil)
			if name == "invalid_utf8" {
				w.write(filepath.Join(root, "c.go"), "package q\n// \xff\n", 0o644)
			} else {
				indexFile := filepath.Join(root, "index.scip")
				data, err := os.ReadFile(indexFile)
				if err != nil {
					t.Fatal(err)
				}
				var index scip.Index
				if err := proto.Unmarshal(data, &index); err != nil {
					t.Fatal(err)
				}
				for _, doc := range index.Documents {
					if doc.RelativePath == "c.go" {
						if name == "utf16" {
							doc.PositionEncoding = scip.PositionEncoding_UTF16CodeUnitOffsetFromLineStart
						} else {
							doc.Occurrences[0].TypedRange = &scip.Occurrence_SingleLineRange{
								SingleLineRange: &scip.SingleLineRange{Line: 0, StartCharacter: 0, EndCharacter: 7},
							}
						}
					}
				}
				if err := os.WriteFile(indexFile, marshal(t, &index), 0o644); err != nil {
					t.Fatal(err)
				}
			}
			baseOut, code, stderr := w.index(w.caller(nil), root, "--layers", "base")
			if code != 0 {
				t.Fatalf("adapter index exit %d: %s", code, stderr)
			}
			retained, err := scipindex.Read(filepath.Join(baseOut, "index.scip"))
			if err != nil {
				t.Fatal(err)
			}
			want := []string{"a.go", "b.go", "c.go"}
			if !slices.Equal(retained.Paths(), want) {
				t.Fatalf("published paths = %v, want %v", retained.Paths(), want)
			}
			if got := result(t, baseOut).Layers[contract.Base].Merged; len(got) != 0 {
				t.Errorf("base merged = %v, want no symbol with an unverified definition", got)
			}
			out := filepath.Join(w.dir, "snapshot")
			if code, stderr := w.engine("index", "--root", root, "--out", out, "--layers", "base"); code != 0 {
				t.Fatalf("gosanja index exit %d: %s", code, stderr)
			}
			assertPackageCollision(t, out, key, want)
		})
	}
}

func assertPackageCollision(t *testing.T, out, key string, want []string) {
	t.Helper()
	var group bool
	var members []string
	for _, row := range jsonl(t, filepath.Join(out, "entities.jsonl")) {
		if row["key"] == key {
			group = row["group"] == true
		}
		if row["member_of"] == key {
			def, _ := row["def"].(map[string]any)
			members = append(members, fmt.Sprint(def["file"]))
		}
	}
	if !group || !slices.Equal(members, want) {
		t.Errorf("%s: group = %t, member files = %v, want %v", key, group, members, want)
	}
	if got := countGaps(readSnapshot(t, out), "symbol-collision", ""); got != 1 {
		t.Errorf("got %d symbol-collision gaps, want 1", got)
	}
}

func TestPackageClauseSurvivesLaterParseError(t *testing.T) {
	const module = "example.com/recovered"
	const key = "gomod:" + module + ":`" + module + "`/"
	w := newWorld(t)
	root := w.simple("recovered", map[string]string{
		"a.go": "package p\n\nfunc A() {}\n",
		"b.go": "package p\n",
	})
	// The indexer recovered the package clause. There is no SCIP body in b.go.
	synthIndex(t, root, module, nil)
	w.write(filepath.Join(root, "b.go"), "package p\n@\n", 0o644)
	baseOut, code, stderr := w.index(w.caller(nil), root, "--layers", "base")
	if code != 0 {
		t.Fatalf("adapter index exit %d: %s", code, stderr)
	}
	base := result(t, baseOut).Layers[contract.Base]
	want := []string{"scip-go gomod " + module + " v0.0.0 `" + module + "`/"}
	if !slices.Equal(base.Merged, want) {
		t.Errorf("base merged = %v, want %v", base.Merged, want)
	}
	if !slices.Contains(base.Skipped, contract.Skipped{File: "b.go", Code: "parse-failed"}) {
		t.Errorf("base skipped = %v, want b.go parse-failed", base.Skipped)
	}
	out := filepath.Join(w.dir, "snapshot")
	if code, stderr := w.engine("index", "--root", root, "--out", out); code != 0 {
		t.Fatalf("gosanja index exit %d: %s", code, stderr)
	}
	if code, stderr := w.engine("validate", out, "--root", root); code != 0 {
		t.Fatalf("gosanja validate exit %d: %s", code, stderr)
	}
	assertMergedPackage(t, out, key, []string{"a.go", "b.go"})
	if got := readSnapshot(t, out).skippedGaps(); !slices.Contains(got, "syntax b.go parse-failed") {
		t.Errorf("skipped-file gaps %v, want syntax b.go parse-failed", got)
	}
}

func TestInitStaysCollision(t *testing.T) {
	const module = "example.com/inits"
	const key = "gomod:" + module + ":`" + module + "`/"
	const initKey = key + "init()."
	w := newWorld(t)
	root := w.simple("inits", map[string]string{
		"a.go": "package m\n\nfunc init() {}\n",
		"b.go": "package m\n\nfunc init() {}\n",
	})
	synthIndex(t, root, module, nil)
	baseOut, code, stderr := w.index(w.caller(nil), root, "--layers", "base")
	if code != 0 {
		t.Fatalf("adapter index exit %d: %s", code, stderr)
	}
	want := []string{"scip-go gomod " + module + " v0.0.0 `" + module + "`/"}
	if got := result(t, baseOut).Layers[contract.Base].Merged; !slices.Equal(got, want) {
		t.Errorf("base merged = %v, want only the package symbol %v", got, want)
	}
	out := filepath.Join(w.dir, "snapshot")
	if code, stderr := w.engine("index", "--root", root, "--out", out); code != 0 {
		t.Fatalf("gosanja index exit %d: %s", code, stderr)
	}
	assertMergedPackage(t, out, key, []string{"a.go", "b.go"})
	var group bool
	var members []string
	for _, row := range jsonl(t, filepath.Join(out, "entities.jsonl")) {
		if row["key"] == initKey {
			group = row["group"] == true
		}
		if row["member_of"] == initKey {
			def, _ := row["def"].(map[string]any)
			members = append(members, fmt.Sprint(def["file"]))
		}
	}
	if !group || !slices.Equal(members, []string{"a.go", "b.go"}) {
		t.Errorf("%s: group = %t, member files = %v", initKey, group, members)
	}
	var gaps []map[string]any
	for _, gap := range readSnapshot(t, out).gaps {
		if gap["gap"] == "symbol-collision" {
			gaps = append(gaps, gap)
		}
	}
	if len(gaps) != 1 || !reflect.DeepEqual(gaps[0]["keys"], []any{initKey, initKey + "~1", initKey + "~2"}) {
		t.Errorf("symbol-collision gaps %v, want one for %s and its two members", gaps, initKey)
	}
}

func assertMergedPackage(t *testing.T, out, key string, want []string) {
	t.Helper()
	var matches int
	for _, row := range jsonl(t, filepath.Join(out, "entities.jsonl")) {
		name := row["key"].(string)
		if strings.HasPrefix(name, key+"~") {
			t.Errorf("unexpected package collision member %s", name)
		}
		if name != key {
			continue
		}
		matches++
		var files []string
		decls, _ := row["decls"].([]any)
		for _, decl := range decls {
			files = append(files, decl.(map[string]any)["file"].(string))
		}
		if !slices.Equal(files, want) || row["def"] != nil || row["group"] != nil {
			t.Errorf("%s: expected package declarations at %v, got %v", key, want, row)
		}
	}
	if matches != 1 {
		t.Errorf("found %d rows for package %s", matches, key)
	}
	for _, row := range jsonl(t, filepath.Join(out, "syntax.jsonl")) {
		name := row["key"].(string)
		if name == key || strings.HasPrefix(name, key+"~") {
			t.Errorf("unexpected package-clause syntax row %v", row)
		}
	}
	for _, gap := range readSnapshot(t, out).gaps {
		if keys, _ := gap["keys"].([]any); gap["gap"] == "symbol-collision" && slices.Contains(keys, any(key)) {
			t.Errorf("unexpected package collision %v", gap)
		}
	}
}
