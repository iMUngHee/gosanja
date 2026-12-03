package main

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io/fs"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"slices"
	"sort"
	"strings"
	"testing"

	"github.com/dlclark/regexp2"
	"github.com/santhosh-tekuri/jsonschema/v6"
	scipgo "github.com/scip-code/scip-go"
	"github.com/scip-code/scip/bindings/go/scip"
	"google.golang.org/protobuf/proto"

	"gosanja/adapters/go/internal/base"
	"gosanja/adapters/go/internal/contract"
	"gosanja/adapters/go/internal/env"
)

// repo is the repository root, two directories above the module root.
func repo(t *testing.T) string {
	t.Helper()
	dir, err := filepath.Abs("../../../..")
	if err != nil {
		t.Fatal(err)
	}
	return dir
}

// realGoPath is the go command on the test process's PATH as the process started. A run
// later puts a world's bin, which can hold a fake go, at the front of that PATH.
var realGoPath, realGoErr = exec.LookPath("go")

// realGo is the go command the tests run under.
func realGo(t *testing.T) string {
	t.Helper()
	if realGoErr != nil {
		t.Fatalf("the tests need the go command: %v", realGoErr)
	}
	return realGoPath
}

// The go commands a test runs itself, outside the adapter, see a home of their own with Go
// telemetry off (directHome), so that none writes into the caller's home, and none leaves a
// detached telemetry process writing in a directory a test is about to remove. They keep the
// caller's module cache, GOPATH and build cache (cache, gopath, buildCache), read once from
// the caller's own settings.
var directHome, cache, gopath, buildCache string

// telemetryOverrides are the variables with which Go telemetry leaves its configuration
// directory: TEST_TELEMETRY_DIR names another one, and GO_TELEMETRY_CHILD makes a go command
// act as telemetry's child. A go command a test starts never inherits them.
var telemetryOverrides = []string{"TEST_TELEMETRY_DIR", "GO_TELEMETRY_CHILD", "GO_TELEMETRY_CHILD_UPLOAD"}

// isolate prepares directHome under scratch and reads the caller's settings.
func isolate(scratch string) error {
	settings, err := isolateFrom(scratch, os.Environ(), runtime.GOOS)
	if err != nil {
		return err
	}
	directHome = settings.home
	cache, gopath, buildCache = settings.cache, settings.gopath, settings.buildCache
	return nil
}

type directSettings struct{ home, cache, gopath, buildCache string }

// isolateFrom makes a home under scratch with telemetry off in every configuration directory
// os.UserConfigDir gives on Linux and on Darwin, and reads the module cache, GOPATH and build
// cache of a caller with the environment caller on goos. The caller's env file is found as the
// go command finds it on goos, and the one go command that reads it runs in the new home, so
// it writes nothing into the caller's; defaults derived from that home are the caller's.
func isolateFrom(scratch string, caller []string, goos string) (directSettings, error) {
	home := filepath.Join(scratch, "direct-home")
	for _, config := range []string{filepath.Join(home, ".config"), filepath.Join(home, "Library", "Application Support")} {
		mode := filepath.Join(config, "go", "telemetry", "mode")
		if err := os.MkdirAll(filepath.Dir(mode), 0o755); err != nil {
			return directSettings{}, err
		}
		if err := os.WriteFile(mode, []byte("off\n"), 0o644); err != nil {
			return directSettings{}, err
		}
	}
	vars := map[string]string{}
	for _, kv := range caller {
		if k, v, ok := strings.Cut(kv, "="); ok {
			vars[k] = v
		}
	}
	callerHome := vars["HOME"]
	config, cacheRoot := filepath.Join(callerHome, ".config"), filepath.Join(callerHome, ".cache")
	if goos == "darwin" {
		config = filepath.Join(callerHome, "Library", "Application Support")
		cacheRoot = filepath.Join(callerHome, "Library", "Caches")
	} else {
		if x := vars["XDG_CONFIG_HOME"]; x != "" {
			config = x
		}
		if x := vars["XDG_CACHE_HOME"]; x != "" {
			cacheRoot = x
		}
	}
	envFile := vars["GOENV"]
	if envFile == "" {
		envFile = filepath.Join(config, "go", "env")
	}
	cmd := exec.Command("go", "env", "GOMODCACHE", "GOPATH", "GOCACHE")
	cmd.Env = append(withoutTelemetryOverrides(caller), "GOENV="+envFile, "HOME="+home,
		"XDG_CONFIG_HOME="+filepath.Join(home, ".config"))
	out, err := cmd.Output()
	if err != nil {
		return directSettings{}, fmt.Errorf("go env GOMODCACHE GOPATH GOCACHE: %w", err)
	}
	lines := strings.Split(strings.TrimSpace(string(out)), "\n")
	if len(lines) != 3 {
		return directSettings{}, fmt.Errorf("go env GOMODCACHE GOPATH GOCACHE printed %q", out)
	}
	s := directSettings{home: home, cache: lines[0], gopath: lines[1], buildCache: lines[2]}
	if s.gopath == filepath.Join(home, "go") {
		s.gopath = filepath.Join(callerHome, "go")
	}
	if s.cache == filepath.Join(home, "go", "pkg", "mod") || s.cache == "" {
		s.cache = filepath.Join(filepath.SplitList(s.gopath)[0], "pkg", "mod")
	}
	if strings.HasPrefix(s.buildCache, home+string(filepath.Separator)) {
		s.buildCache = filepath.Join(cacheRoot, "go-build")
	}
	return s, nil
}

// withoutTelemetryOverrides is env without telemetryOverrides.
func withoutTelemetryOverrides(env []string) []string {
	var out []string
	for _, kv := range env {
		k, _, _ := strings.Cut(kv, "=")
		if !slices.Contains(telemetryOverrides, k) {
			out = append(out, kv)
		}
	}
	return out
}

// isolated is env without telemetryOverrides, with the isolated home and the caller's module
// cache and GOPATH, which replace any earlier value (exec keeps the last of a duplicated
// name), and the caller's build cache unless env names one.
func isolated(env []string) []string {
	return append(append([]string{"GOCACHE=" + buildCache}, withoutTelemetryOverrides(env)...), "HOME="+directHome,
		"XDG_CONFIG_HOME="+filepath.Join(directHome, ".config"), "GOMODCACHE="+cache, "GOPATH="+gopath)
}

// moduleCache is the caller's module cache, which holds the adapter's build list and so
// golang.org/x/mod, which the fixture requires.
func moduleCache(t *testing.T) string {
	t.Helper()
	if cache == "" {
		t.Fatal("TestMain did not read the module cache")
	}
	return cache
}

// world is one test's temporary directories: a bin directory first on PATH, a caller home, and
// the tools the adapter finds there.
type world struct {
	t        *testing.T
	dir      string
	bin      string
	home     string
	record   string // the stub scip-go's record
	gorec    string // the recording go's record, when installed
	writer   base.Indexer
	adapters string
}

func newWorld(t *testing.T) *world {
	t.Helper()
	// The adapter reports real paths, and the tests compare them with paths under this
	// directory, so it is named by its real path: TMPDIR may lie behind a link, as on macOS.
	dir, err := filepath.EvalSymlinks(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	w := &world{t: t, dir: dir, bin: filepath.Join(dir, "bin"), home: filepath.Join(dir, "home"),
		record: filepath.Join(dir, "scip-go.record"), writer: stubIndex, adapters: adapterDir}
	for _, d := range []string{w.bin, w.home} {
		if err := os.MkdirAll(d, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	if err := os.Symlink(realGo(t), filepath.Join(w.bin, "go")); err != nil {
		t.Fatal(err)
	}
	w.stub("")
	return w
}

func newEmbeddedWorld(t *testing.T) *world {
	t.Helper()
	w := newWorld(t)
	if err := os.Remove(filepath.Join(w.bin, "scip-go")); err != nil {
		t.Fatal(err)
	}
	w.adapters = installedAdapterDir
	w.writer = scipgo.Write
	return w
}

// stub installs a copy of fixtures/stub-tools/scip-go that records into w.record and copies
// index, or the root's index.scip when index is empty.
func (w *world) stub(index string) {
	w.t.Helper()
	src, err := os.ReadFile(filepath.Join(repo(w.t), "fixtures", "stub-tools", "scip-go"))
	if err != nil {
		w.t.Fatal(err)
	}
	text := strings.Replace(string(src), "index_file=''", "index_file='"+index+"'", 1)
	text = strings.Replace(text, "record_file=''", "record_file='"+w.record+"'", 1)
	w.write(filepath.Join(w.bin, "scip-go"), text, 0o755)
}

func stubIndex(ctx context.Context, req scipgo.Request) error {
	cmd := exec.CommandContext(ctx, "scip-go", "index", "--module-version", "v0.0.0", "--output", req.Output)
	cmd.Dir, cmd.Env = req.Root, req.ChildEnv
	if out, err := cmd.CombinedOutput(); err != nil {
		return fmt.Errorf("%w: %s", err, strings.TrimSpace(string(out)))
	}
	return nil
}

// recorderSource is a program that logs its arguments, working directory and exact
// environment to the file named on the first line of <itself>.conf, then executes the program
// named on the second. A shell script cannot stand in for it: the shell adds PWD by itself.
const recorderSource = `package main

import (
	"os"
	"path/filepath"
	"sort"
	"strings"
	"syscall"
)

func main() {
	self, _ := os.Executable()
	conf, err := os.ReadFile(self + ".conf")
	if err != nil {
		os.Exit(125)
	}
	lines := strings.Split(strings.TrimSpace(string(conf)), "\n")
	cwd, _ := os.Getwd()
	cwd, _ = filepath.EvalSymlinks(cwd)
	var b strings.Builder
	b.WriteString("cwd=" + cwd + "\n")
	for _, a := range os.Args[1:] {
		b.WriteString("arg=" + a + "\n")
	}
	vars := os.Environ()
	sort.Strings(vars)
	for _, v := range vars {
		b.WriteString(v + "\n")
	}
	b.WriteString("\n")
	f, err := os.OpenFile(lines[0], os.O_APPEND|os.O_CREATE|os.O_WRONLY, 0o644)
	if err != nil {
		os.Exit(125)
	}
	f.WriteString(b.String())
	f.Close()
	os.Exit(func() int { syscall.Exec(lines[1], append([]string{lines[1]}, os.Args[1:]...), os.Environ()); return 126 }())
}
`

// recordingGo replaces go with a recorder that logs each invocation's arguments, working
// directory and exact environment, then runs the real go.
func (w *world) recordingGo() {
	w.t.Helper()
	w.gorec = filepath.Join(w.dir, "go.record")
	src := filepath.Join(w.dir, "recorder", "main.go")
	w.write(src, recorderSource, 0o644)
	path := filepath.Join(w.bin, "go")
	_ = os.Remove(path)
	cmd := exec.Command(realGo(w.t), "build", "-o", path, src)
	cmd.Dir = filepath.Dir(src)
	cmd.Env = isolated(append(os.Environ(), "GOTOOLCHAIN=local", "GOWORK=off", "GOFLAGS=", "CGO_ENABLED=0"))
	if out, err := cmd.CombinedOutput(); err != nil {
		w.t.Fatalf("build the recorder: %v\n%s", err, out)
	}
	w.write(path+".conf", w.gorec+"\n"+realGo(w.t)+"\n", 0o644)
}

// fakeGo replaces go with a script.
func (w *world) fakeGo(script string) {
	w.t.Helper()
	path := filepath.Join(w.bin, "go")
	_ = os.Remove(path)
	w.write(path, "#!/bin/sh\n"+strings.ReplaceAll(script, "REALGO", realGo(w.t))+"\n", 0o755)
}

func (w *world) write(path, text string, mode fs.FileMode) {
	w.t.Helper()
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		w.t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(text), mode); err != nil {
		w.t.Fatal(err)
	}
}

// caller is the environment the adapter is started in: PATH with the world's tools first, the
// caller's home, an offline proxy and the test's module cache.
func (w *world) caller(extra map[string]string) env.Caller {
	vars := map[string]string{
		"PATH":       w.bin + ":/usr/bin:/bin",
		"HOME":       w.home,
		"GOPROXY":    "off",
		"GOMODCACHE": moduleCache(w.t),
	}
	for k, v := range extra {
		if v == "" {
			delete(vars, k)
		} else {
			vars[k] = v
		}
	}
	home := vars["HOME"]
	return env.Caller{Vars: vars, Cwd: w.dir, ConfigDir: func() (string, error) {
		if x := vars["XDG_CONFIG_HOME"]; x != "" {
			return x, nil
		}
		return filepath.Join(home, ".config"), nil
	}}
}

// module writes a module under w.dir/name from file contents and returns its root.
func (w *world) module(name string, files map[string]string) string {
	w.t.Helper()
	root := filepath.Join(w.dir, name)
	for rel, text := range files {
		w.write(filepath.Join(root, rel), text, 0o644)
	}
	return root
}

// copyTree copies a directory, links as links.
func copyTree(t *testing.T, from, to string) {
	t.Helper()
	err := filepath.WalkDir(from, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		rel, _ := filepath.Rel(from, path)
		target := filepath.Join(to, rel)
		info, err := os.Lstat(path)
		if err != nil {
			return err
		}
		switch {
		case info.Mode()&fs.ModeSymlink != 0:
			link, err := os.Readlink(path)
			if err != nil {
				return err
			}
			return os.Symlink(link, target)
		case d.IsDir():
			return os.MkdirAll(target, 0o755)
		default:
			data, err := os.ReadFile(path)
			if err != nil {
				return err
			}
			return os.WriteFile(target, data, info.Mode().Perm())
		}
	})
	if err != nil {
		t.Fatal(err)
	}
}

// flow copies fixtures/go-flow into the world under name.
func (w *world) flow(name string) string {
	w.t.Helper()
	root := filepath.Join(w.dir, name)
	copyTree(w.t, filepath.Join(repo(w.t), "fixtures", "go-flow"), root)
	return root
}

// listing is every entry under dir, hidden ones included, with its mode and, for a file, the
// digest of its content.
func listing(t *testing.T, dir string) []string {
	t.Helper()
	var out []string
	err := filepath.WalkDir(dir, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		info, err := os.Lstat(path)
		if err != nil {
			return err
		}
		rel, _ := filepath.Rel(dir, path)
		entry := rel + " " + info.Mode().String()
		if info.Mode().IsRegular() {
			data, err := os.ReadFile(path)
			if err != nil {
				return err
			}
			sum := sha256.Sum256(data)
			entry += " " + hex.EncodeToString(sum[:])
		}
		out = append(out, entry)
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	sort.Strings(out)
	return out
}

// readOnly removes write permission from every entry under dir, and restores it at cleanup.
func readOnly(t *testing.T, dir string) {
	t.Helper()
	var dirs []string
	_ = filepath.WalkDir(dir, func(path string, d fs.DirEntry, err error) error {
		if err == nil && d.Type()&fs.ModeSymlink == 0 {
			info, _ := os.Lstat(path)
			_ = os.Chmod(path, info.Mode().Perm()&^0o222)
			if d.IsDir() {
				dirs = append(dirs, path)
			}
		}
		return nil
	})
	t.Cleanup(func() {
		for _, d := range dirs {
			_ = os.Chmod(d, 0o755)
		}
	})
}

// run runs the command in process. go/packages finds go through the process's own PATH, as
// it does when the caller starts the adapter, so the process takes the caller's PATH here.
func (w *world) run(caller env.Caller, goos string, args ...string) (int, string) {
	w.t.Setenv("PATH", caller.Vars["PATH"])
	var stdout, stderr bytes.Buffer
	code := run(args, caller, goos, &stdout, &stderr, w.writer)
	return code, stderr.String()
}

// index runs `index --root root --out <fresh dir>` and returns the output directory.
func (w *world) index(caller env.Caller, root string, extra ...string) (string, int, string) {
	w.t.Helper()
	out, err := os.MkdirTemp(w.dir, "out-")
	if err != nil {
		w.t.Fatal(err)
	}
	code, stderr := w.run(caller, runtime.GOOS, append([]string{"index", "--root", root, "--out", out}, extra...)...)
	return out, code, stderr
}

// result reads and schema-checks result.json.
func result(t *testing.T, out string) contract.Result {
	t.Helper()
	data, err := os.ReadFile(filepath.Join(out, "result.json"))
	if err != nil {
		t.Fatalf("result.json: %v", err)
	}
	validate(t, "adapter-result.schema.json", data)
	var r contract.Result
	if err := json.Unmarshal(data, &r); err != nil {
		t.Fatal(err)
	}
	return r
}

// validate checks a JSON document against a schema of spec/schema.
func validate(t *testing.T, schema string, data []byte) {
	t.Helper()
	dir := filepath.Join(repo(t), "spec", "schema")
	c := jsonschema.NewCompiler()
	// The schemas' patterns use lookahead, which Go's regexp does not have; JSON Schema's
	// patterns are ECMA-262 regular expressions.
	c.UseRegexpEngine(ecmaRegexp)
	entries, err := os.ReadDir(dir)
	if err != nil {
		t.Fatal(err)
	}
	for _, e := range entries {
		raw, err := os.ReadFile(filepath.Join(dir, e.Name()))
		if err != nil {
			t.Fatal(err)
		}
		doc, err := jsonschema.UnmarshalJSON(bytes.NewReader(raw))
		if err != nil {
			t.Fatal(err)
		}
		if err := c.AddResource(e.Name(), doc); err != nil {
			t.Fatal(err)
		}
	}
	s, err := c.Compile(schema)
	if err != nil {
		t.Fatal(err)
	}
	value, err := jsonschema.UnmarshalJSON(bytes.NewReader(data))
	if err != nil {
		t.Fatal(err)
	}
	if err := s.Validate(value); err != nil {
		t.Fatalf("%s does not pass %s: %v", data, schema, err)
	}
}

// writeIndex writes an index with one document per path.
func writeIndex(t *testing.T, path string, documents ...string) {
	t.Helper()
	var idx scip.Index
	idx.Metadata = &scip.Metadata{ToolInfo: &scip.ToolInfo{Name: "scip-go", Version: "0.2.10"}}
	for _, d := range documents {
		idx.Documents = append(idx.Documents, &scip.Document{RelativePath: d, Language: "go"})
	}
	data, err := proto.Marshal(&idx)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, data, 0o644); err != nil {
		t.Fatal(err)
	}
}

// invocations reads a record as one map of variables per invocation, with `cwd` and the
// arguments under `arg`.
type invocation struct {
	cwd  string
	args []string
	vars map[string]string
}

func readRecord(t *testing.T, path string) []invocation {
	t.Helper()
	data, err := os.ReadFile(path)
	if os.IsNotExist(err) {
		return nil
	}
	if err != nil {
		t.Fatal(err)
	}
	var out []invocation
	for _, block := range strings.Split(strings.TrimSpace(string(data)), "\n\n") {
		inv := invocation{vars: map[string]string{}}
		for _, line := range strings.Split(block, "\n") {
			k, v, _ := strings.Cut(line, "=")
			switch k {
			case "cwd":
				inv.cwd = v
			case "arg":
				inv.args = append(inv.args, v)
			default:
				inv.vars[k] = v
			}
		}
		out = append(out, inv)
	}
	return out
}

// indexRuns counts the stub's `index` invocations.
func indexRuns(t *testing.T, w *world) int {
	n := 0
	for _, inv := range readRecord(t, w.record) {
		if len(inv.args) > 0 && inv.args[0] == "index" {
			n++
		}
	}
	return n
}

// base returns the base layer's entry of a result.
func baseEntry(t *testing.T, out string) contract.Entry {
	t.Helper()
	r := result(t, out)
	entry, ok := r.Layers["base"]
	if !ok {
		t.Fatalf("no base entry in %+v", r)
	}
	return entry
}

type ecma regexp2.Regexp

func (re *ecma) MatchString(s string) bool {
	matched, err := (*regexp2.Regexp)(re).MatchString(s)
	return err == nil && matched
}

func (re *ecma) String() string { return (*regexp2.Regexp)(re).String() }

func ecmaRegexp(s string) (jsonschema.Regexp, error) {
	re, err := regexp2.Compile(s, regexp2.ECMAScript)
	if err != nil {
		return nil, err
	}
	return (*ecma)(re), nil
}
