package main

import (
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"runtime"
	"slices"
	"strings"
	"testing"

	"gosanja/adapters/go/internal/contract"
	"gosanja/adapters/go/internal/scipindex"
)

// platforms is a module that has another file for each platform, and packages that only one
// platform, a build tag or the lack of it includes.
func platforms(w *world) string {
	return w.module("platforms", map[string]string{
		"go.mod":          "module example.com/platforms\n\ngo 1.26\n",
		"open.go":         "package platforms\n\nfunc Open() string { return name() }\n",
		"name_linux.go":   "package platforms\n\nfunc name() string { return \"linux\" }\n",
		"name_windows.go": "package platforms\n\nfunc name() string { return \"windows\" }\n",
		"name_other.go":   "//go:build !linux && !windows\n\npackage platforms\n\nfunc name() string { return \"other\" }\n",
		"trace/trace.go":  "//go:build debug\n\npackage trace\n\nfunc On() {}\n",
		"quiet/quiet.go":  "//go:build !debug\n\npackage quiet\n\nfunc On() {}\n",
		"proc/p_linux.go": "package proc\n\nfunc Mounts() {}\n",
	})
}

// shown checks that every layer of a run shows exactly the module's files in want, and that the
// base layer reports the others as left out by the build.
func shown(t *testing.T, out string, want ...string) {
	t.Helper()
	all := []string{"name_linux.go", "name_other.go", "name_windows.go", "open.go", "proc/p_linux.go", "quiet/quiet.go", "trace/trace.go"}
	r := result(t, out)
	var left []contract.Skipped
	for _, file := range all {
		if !slices.Contains(want, file) {
			left = append(left, contract.Skipped{File: file, Code: "build-constraint"})
		}
	}
	if base := r.Layers["base"]; base.Status != "ok" || !reflect.DeepEqual(base.Skipped, left) {
		t.Errorf("base %+v, want to skip %v", base, left)
	}
	idx, err := scipindex.Read(filepath.Join(out, "index.scip"))
	if err != nil {
		t.Fatal(err)
	}
	if documents := idx.Paths(); !reflect.DeepEqual(slices.Sorted(slices.Values(documents)), want) {
		t.Errorf("the index has %v, want %v", documents, want)
	}
	syntax, err := os.ReadFile(filepath.Join(out, "syntax.jsonl"))
	if err != nil {
		t.Fatal(err)
	}
	build, err := os.ReadFile(filepath.Join(out, "build.jsonl"))
	if err != nil {
		t.Fatal(err)
	}
	for _, file := range all {
		name, _ := json.Marshal(file)
		for layer, rows := range map[string]string{"syntax": string(syntax), "build": string(build)} {
			if strings.Contains(rows, string(name)) != slices.Contains(want, file) {
				t.Errorf("%s in the %s layer: %t", file, layer, !slices.Contains(want, file))
			}
		}
	}
}

func TestTheSelectedBuildDecidesTheFilesOfEveryLayer(t *testing.T) {
	w := newEmbeddedWorld(t)
	root := platforms(w)
	// The caller's shell decides nothing, neither for a selected build nor without one.
	caller := w.caller(map[string]string{"GOOS": "plan9", "GOARCH": "386", "GOFLAGS": "-tags=debug"})
	native := func(more ...string) []string {
		if runtime.GOOS == "linux" {
			return append([]string{"name_linux.go", "open.go", "proc/p_linux.go"}, more...)
		}
		return append([]string{"name_other.go", "open.go"}, more...)
	}
	for _, c := range []struct {
		name    string
		options []string
		context contract.Context
		files   []string
	}{
		{"none selected", nil, contract.Context{Target: runtime.GOOS + "-" + runtime.GOARCH}, native("quiet/quiet.go")},
		{"linux", []string{"--target", "linux-arm64"}, contract.Context{Target: "linux-arm64"},
			[]string{"name_linux.go", "open.go", "proc/p_linux.go", "quiet/quiet.go"}},
		{"windows and a tag", []string{"--target", "windows-amd64", "--features", "debug,more"},
			contract.Context{Target: "windows-amd64", Features: []string{"debug", "more"}},
			[]string{"name_windows.go", "open.go", "trace/trace.go"}},
		{"another platform", []string{"--target", "aix-ppc64"}, contract.Context{Target: "aix-ppc64"},
			[]string{"name_other.go", "open.go", "quiet/quiet.go"}},
		{"a tag alone", []string{"--features", "debug"},
			contract.Context{Target: runtime.GOOS + "-" + runtime.GOARCH, Features: []string{"debug"}},
			native("trace/trace.go")},
	} {
		t.Run(c.name, func(t *testing.T) {
			out, code, stderr := w.index(caller, root, c.options...)
			if code != 0 {
				t.Fatalf("exit %d: %s", code, stderr)
			}
			if got := result(t, out).Context; got == nil || !reflect.DeepEqual(*got, c.context) {
				t.Errorf("context %+v, want %+v", got, c.context)
			}
			shown(t, out, c.files...)
		})
	}
}

func TestABuildThatGoDoesNotHaveIsAFailedBaseLayer(t *testing.T) {
	w := newWorld(t)
	root := platforms(w)
	for _, c := range []struct {
		option, value, code string
	}{
		{"--target", "windows-ppc64", "target-unsupported"}, // both names exist, the pair does not
		{"--target", "gosanja-amd64", "target-unsupported"},
		{"--target", "linux", "target-unsupported"},
		{"--features", "debug,with-dash", "features-unsupported"},
	} {
		out, code, stderr := w.index(w.caller(nil), root, c.option, c.value)
		if code != 0 {
			t.Fatalf("%s %s: exit %d: %s", c.option, c.value, code, stderr)
		}
		if base := baseEntry(t, out); base.Status != "failed" || len(base.Diagnostics) != 1 || base.Diagnostics[0].Code != c.code {
			t.Errorf("%s %s: base %+v, want %s", c.option, c.value, base, c.code)
		}
	}
	if indexRuns(t, w) != 0 {
		t.Error("the indexer ran for a build that does not exist")
	}
}

// Go links the programs of some platforms with cgo alone, and the adapter leaves cgo out.
func TestAProgramThatNeedsCgoToLinkHasNoSuchBuild(t *testing.T) {
	w := newEmbeddedWorld(t)
	files := map[string]string{"go.mod": "module example.com/m\n\ngo 1.26\n", "m.go": "package m\n"}
	library := w.module("library", files)
	files["cmd/m/main.go"] = "package main\n\nfunc main() {}\n"
	program := w.module("program", files)
	out, code, stderr := w.index(w.caller(nil), library, "--target", "android-amd64")
	if base := baseEntry(t, out); code != 0 || base.Status != "ok" {
		t.Errorf("exit %d, base %+v: %s", code, base, stderr)
	}
	out, code, stderr = w.index(w.caller(nil), program, "--target", "android-amd64")
	if base := baseEntry(t, out); code != 0 || base.Status != "failed" || base.Diagnostics[0].Code != "target-unsupported" {
		t.Errorf("exit %d, base %+v: %s", code, base, stderr)
	}
}

func TestTheEngineRecordsTheSelectedBuild(t *testing.T) {
	w := newEmbeddedWorld(t)
	root := platforms(w)
	snapshot := filepath.Join(w.dir, "snapshot")
	code, output := w.engine("index", "--root", root, "--out", snapshot, "--features", "more,debug", "--target", "windows-amd64")
	if code != 0 {
		t.Fatalf("index: exit %d: %s", code, output)
	}
	var manifest struct {
		Scopes []struct{ Context contract.Context }
	}
	data, err := os.ReadFile(filepath.Join(snapshot, "manifest.json"))
	if err != nil {
		t.Fatal(err)
	}
	if err := json.Unmarshal(data, &manifest); err != nil {
		t.Fatal(err)
	}
	want := contract.Context{Target: "windows-amd64", Features: []string{"debug", "more"}}
	if len(manifest.Scopes) != 1 || !reflect.DeepEqual(manifest.Scopes[0].Context, want) {
		t.Errorf("the manifest is %s", data)
	}
	if code, output := w.engine("validate", snapshot, "--root", root); code != 0 {
		t.Errorf("validate: exit %d: %s", code, output)
	}
}
