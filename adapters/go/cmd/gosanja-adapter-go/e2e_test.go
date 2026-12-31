package main

import (
	"bufio"
	"bytes"
	"encoding/json"
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"slices"
	"sort"
	"strings"
	"testing"

	"github.com/scip-code/scip/bindings/go/scip"
	"google.golang.org/protobuf/proto"
)

// The engine and the adapter, built once per test binary. A test that needs them fails, and
// is never skipped, when a build failed.
var (
	engineBin, adapterDir, installedAdapterDir string
	buildErr                                   error
)

func TestMain(m *testing.M) {
	if filepath.Base(os.Args[0]) == "gosanja-adapter-go" {
		launch(stubIndex)
	}
	scratch, err := os.MkdirTemp("", "gosanja-adapter-go-e2e-")
	if err == nil {
		err = isolate(scratch)
	}
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	adapterDir = filepath.Join(scratch, "test-adapters")
	engineBin, installedAdapterDir, buildErr = build(scratch)
	code := m.Run()
	_ = os.RemoveAll(scratch)
	os.Exit(code)
}

// build prepares the engine and the installed and test adapters.
func build(scratch string) (engine, adapters string, err error) {
	repoRoot, err := filepath.Abs("../../../..")
	if err != nil {
		return "", "", err
	}
	cargo := exec.Command("cargo", "build", "--locked", "-p", "gosanja", "--bin", "gosanja", "--message-format=json")
	cargo.Dir = repoRoot
	cargo.Stderr = os.Stderr
	out, err := cargo.Output()
	if err != nil {
		return "", "", fmt.Errorf("cargo build: %w", err)
	}
	for _, line := range bytes.Split(out, []byte("\n")) {
		var msg struct {
			Reason     string                `json:"reason"`
			Executable string                `json:"executable"`
			Target     struct{ Name string } `json:"target"`
		}
		if json.Unmarshal(line, &msg) == nil && msg.Reason == "compiler-artifact" && msg.Target.Name == "gosanja" && msg.Executable != "" {
			engine = msg.Executable
		}
	}
	if engine == "" {
		return "", "", fmt.Errorf("cargo build named no gosanja executable")
	}
	adapters = filepath.Join(scratch, "adapters")
	gobuild := exec.Command("go", "build", "-o", filepath.Join(adapters, "gosanja-adapter-go"), ".")
	gobuild.Env = isolated(append(os.Environ(), "CGO_ENABLED=0"))
	if out, err := gobuild.CombinedOutput(); err != nil {
		return "", "", fmt.Errorf("go build: %v\n%s", err, out)
	}
	// Discovery requires a regular executable in the search directory.
	testBinary, err := os.Executable()
	if err != nil {
		return "", "", err
	}
	data, err := os.ReadFile(testBinary)
	if err != nil {
		return "", "", err
	}
	if err := os.Mkdir(adapterDir, 0o755); err != nil {
		return "", "", err
	}
	if err := os.WriteFile(filepath.Join(adapterDir, "gosanja-adapter-go"), data, 0o755); err != nil {
		return "", "", err
	}
	return engine, adapters, nil
}

// engine runs gosanja with an environment of the world's alone (its tools first on PATH, its
// home, an offline proxy, the test's module cache and the built adapter) and gives its
// exit status and its standard output and error together.
func (w *world) engine(args ...string) (int, string) {
	w.t.Helper()
	return w.engineWith(nil, args...)
}

// engineWith is engine with the variables of extra set as well, replacing its own.
func (w *world) engineWith(extra map[string]string, args ...string) (int, string) {
	w.t.Helper()
	if buildErr != nil {
		w.t.Fatalf("the engine or the adapter did not build: %v", buildErr)
	}
	vars := map[string]string{"PATH": w.bin + ":/usr/bin:/bin", "HOME": w.home, "GOPROXY": "off",
		"GOMODCACHE": moduleCache(w.t), "GOSANJA_ADAPTER_PATH": w.adapters}
	for k, v := range extra {
		vars[k] = v
	}
	cmd := exec.Command(engineBin, args...)
	cmd.Dir = w.dir
	for k, v := range vars {
		cmd.Env = append(cmd.Env, k+"="+v)
	}
	var output bytes.Buffer
	cmd.Stdout, cmd.Stderr = &output, &output
	err := cmd.Run()
	if exit, ok := err.(*exec.ExitError); ok {
		return exit.ExitCode(), output.String()
	}
	if err != nil {
		w.t.Fatal(err)
	}
	return 0, output.String()
}

func TestInstalledAdapterEmbedsScipGo(t *testing.T) {
	w := newEmbeddedWorld(t)
	root := w.flow("go-flow")
	if err := os.Remove(filepath.Join(root, "index.scip")); err != nil {
		t.Fatal(err)
	}
	if code, output := w.engineWith(map[string]string{"PATH": w.bin}, "adapter", "list"); code != 0 ||
		!strings.Contains(output, "requires go: found ") || strings.Contains(output, "requires scip-go") {
		t.Fatalf("adapter list exited %d: %s", code, output)
	}
	// Restrict PATH to this world for both cases. The poison command would fail
	// any remaining version probe or indexing subprocess.
	w.recordingGo()
	for _, scenario := range []string{"absent", "poisoned"} {
		t.Run(scenario, func(t *testing.T) {
			if scenario == "poisoned" {
				if err := os.WriteFile(filepath.Join(w.bin, "scip-go"), []byte("#!/bin/sh\nexit 79\n"), 0o755); err != nil {
					t.Fatal(err)
				}
			}
			out := t.TempDir()
			caller := w.caller(map[string]string{
				"PATH": w.bin, "GOFLAGS": "-unsupported", "GOPACKAGESDRIVER": filepath.Join(root, "missing-driver"),
			})
			if buildErr != nil {
				t.Fatal(buildErr)
			}
			program := filepath.Join(installedAdapterDir, "gosanja-adapter-go")
			cmd := exec.Command(program, "index", "--root", root, "--out", out, "--layers", "base")
			cmd.Dir = w.dir
			for name, value := range caller.Vars {
				cmd.Env = append(cmd.Env, name+"="+value)
			}
			var diagnostics bytes.Buffer
			cmd.Stderr = &diagnostics
			stdout, err := cmd.Output()
			if err != nil || len(stdout) != 0 {
				t.Fatalf("adapter error = %v, stdout = %q, stderr = %q", err, stdout, diagnostics.String())
			}
			result := result(t, out)
			if entry := result.Layers["base"]; entry.Status != "ok" {
				t.Fatalf("base = %+v: %s", entry, diagnostics.String())
			}
			if tools := result.Tools; len(tools) != 2 || tools[1].Name != "scip-go" || tools[1].Version != "0.2.10+gosanja.2" {
				t.Fatalf("tools = %+v", tools)
			}
			record := readRecord(t, w.gorec)
			if len(record) < 2 {
				t.Fatalf("unexpected Go invocations: %+v", record)
			}
			checkGo(t, record[1:], root, out, false)
			if err := os.Remove(w.gorec); err != nil {
				t.Fatal(err)
			}
		})
	}
	out := filepath.Join(w.dir, "snapshot")
	if code, output := w.engineWith(map[string]string{"PATH": w.bin}, "index", "--root", root, "--out", out); code != 0 {
		t.Fatalf("gosanja index exited %d: %s", code, output)
	}
	for _, inv := range readRecord(t, w.gorec) {
		if slices.Contains(inv.args, "-export=true") || inv.args[0] == "build" {
			t.Errorf("go %v compiles packages", inv.args)
		}
	}
	if code, output := w.engineWith(map[string]string{"PATH": w.bin}, "validate", out, "--root", root); code != 0 {
		t.Fatalf("gosanja validate exited %d: %s", code, output)
	}
	if got := readSnapshot(t, out).layers; got["base"] != "present" || got["syntax"] != "present" || got["build"] != "present" {
		t.Errorf("snapshot layers = %+v", got)
	}
	for _, relation := range jsonl(t, filepath.Join(out, "relations.jsonl")) {
		if relation["rel"] == "implements" && relation["from"] == "gomod:example.com/goflow:`example.com/goflow/meter`/Circle#" &&
			relation["to"] == "gomod:example.com/goflow:`example.com/goflow`/Shape#" {
			return
		}
	}
	t.Error("the snapshot lacks Circle's implementation of Shape")
}

// snapshot is what a test reads of a published snapshot.
type snapshot struct {
	layers map[string]string
	gaps   []map[string]any
	rows   map[string]bool // files of the entities that have a syntax row
}

func readSnapshot(t *testing.T, dir string) snapshot {
	t.Helper()
	var manifest struct {
		Scopes []struct{ Layers map[string]string } `json:"scopes"`
	}
	data, err := os.ReadFile(filepath.Join(dir, "manifest.json"))
	if err != nil {
		t.Fatal(err)
	}
	if err := json.Unmarshal(data, &manifest); err != nil || len(manifest.Scopes) != 1 {
		t.Fatalf("manifest %s: %v", data, err)
	}
	s := snapshot{layers: manifest.Scopes[0].Layers, rows: map[string]bool{}}
	for _, g := range jsonl(t, filepath.Join(dir, "gaps.jsonl")) {
		s.gaps = append(s.gaps, g)
	}
	fileOf := map[string]string{}
	for _, e := range jsonl(t, filepath.Join(dir, "entities.jsonl")) {
		if def, ok := e["def"].(map[string]any); ok {
			fileOf[e["key"].(string)] = def["file"].(string)
		}
	}
	for _, r := range jsonl(t, filepath.Join(dir, "syntax.jsonl")) {
		s.rows[fileOf[r["key"].(string)]] = true
	}
	return s
}

func jsonl(t *testing.T, file string) []map[string]any {
	t.Helper()
	f, err := os.Open(file)
	if os.IsNotExist(err) {
		return nil
	}
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	var rows []map[string]any
	scanner := bufio.NewScanner(f)
	scanner.Buffer(nil, 1<<24)
	for scanner.Scan() {
		var row map[string]any
		if err := json.Unmarshal(scanner.Bytes(), &row); err != nil {
			t.Fatalf("%s: %v", file, err)
		}
		rows = append(rows, row)
	}
	return rows
}

// skippedGaps are the snapshot's skipped-file gaps as "layer file code".
func (s snapshot) skippedGaps() []string {
	var out []string
	for _, g := range s.gaps {
		if g["gap"] == "skipped-file" {
			out = append(out, fmt.Sprintf("%s %s %s", g["layer"], g["file"], g["code"]))
		}
	}
	sort.Strings(out)
	return out
}

// synthIndex writes root/index.scip as scip-go would for the module's files that parse, except
// those in leave: one document per file, a definition for each package clause,
// function, method, type and package-level variable or constant, with the declaration as the
// enclosing range of functions, methods and types. narrow names functions
// whose enclosing range is cut to their first line.
func synthIndex(t *testing.T, root, module string, leave []string, narrow ...string) {
	t.Helper()
	synthIndexWithExternalTests(t, root, module, leave, nil, narrow...)
}

func synthIndexWithExternalTests(t *testing.T, root, module string, leave, external []string, narrow ...string) {
	t.Helper()
	var files []string
	err := filepath.WalkDir(root, func(p string, d os.DirEntry, err error) error {
		if err == nil && !d.IsDir() && strings.HasSuffix(p, ".go") {
			rel, _ := filepath.Rel(root, p)
			files = append(files, filepath.ToSlash(rel))
		}
		return err
	})
	if err != nil {
		t.Fatal(err)
	}
	sort.Strings(files)
	idx := &scip.Index{Metadata: &scip.Metadata{ToolInfo: &scip.ToolInfo{Name: "scip-go", Version: "0.2.10"},
		ProjectRoot: "file:///synthetic", TextDocumentEncoding: scip.TextEncoding_UTF8}}
	for _, rel := range files {
		if slices.Contains(leave, rel) {
			continue
		}
		fset := token.NewFileSet()
		f, err := parser.ParseFile(fset, filepath.Join(root, rel), nil, parser.SkipObjectResolution)
		if err != nil {
			continue
		}
		dir := path.Dir(rel)
		pkg := module
		if dir != "." {
			pkg = module + "/" + dir
		}
		if slices.Contains(external, rel) {
			pkg += "_test"
		}
		prefix := "scip-go gomod " + module + " v0.0.0 `" + pkg + "`/"
		doc := &scip.Document{RelativePath: rel, Language: "go", PositionEncoding: scip.PositionEncoding_UTF8CodeUnitOffsetFromLineStart}
		define := func(symbol string, kind scip.SymbolInformation_Kind, name *ast.Ident, decl ast.Node) {
			start, end := fset.PositionFor(name.Pos(), false), fset.PositionFor(name.End(), false)
			occ := &scip.Occurrence{Symbol: symbol, SymbolRoles: int32(scip.SymbolRole_Definition),
				Range: []int32{int32(start.Line - 1), int32(start.Column - 1), int32(end.Column - 1)}}
			if decl != nil {
				from, to := fset.PositionFor(decl.Pos(), false), fset.PositionFor(decl.End(), false)
				occ.EnclosingRange = []int32{int32(from.Line - 1), int32(from.Column - 1), int32(to.Line - 1), int32(to.Column - 1)}
				for _, n := range narrow {
					if n == name.Name {
						occ.EnclosingRange = []int32{int32(from.Line - 1), int32(from.Column - 1), int32(from.Line - 1), int32(from.Column)}
					}
				}
			}
			doc.Occurrences = append(doc.Occurrences, occ)
			doc.Symbols = append(doc.Symbols, &scip.SymbolInformation{Symbol: symbol, Kind: kind, DisplayName: name.Name})
		}
		define(prefix, scip.SymbolInformation_Package, f.Name, nil)
		for _, decl := range f.Decls {
			switch d := decl.(type) {
			case *ast.FuncDecl:
				symbol := prefix + d.Name.Name + "()."
				if d.Recv != nil && len(d.Recv.List) == 1 {
					typ := d.Recv.List[0].Type
					if star, ok := typ.(*ast.StarExpr); ok {
						typ = star.X
					}
					if id, ok := typ.(*ast.Ident); ok {
						symbol = prefix + id.Name + "#" + d.Name.Name + "()."
					}
				}
				define(symbol, scip.SymbolInformation_Function, d.Name, d)
			case *ast.GenDecl:
				for _, spec := range d.Specs {
					switch sp := spec.(type) {
					case *ast.TypeSpec:
						define(prefix+sp.Name.Name+"#", scip.SymbolInformation_Type, sp.Name, sp)
					case *ast.ValueSpec:
						for _, name := range sp.Names {
							define(prefix+name.Name+".", scip.SymbolInformation_Variable, name, nil)
						}
					}
				}
			}
		}
		idx.Documents = append(idx.Documents, doc)
	}
	data, err := proto.Marshal(idx)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(root, "index.scip"), data, 0o644); err != nil {
		t.Fatal(err)
	}
}
