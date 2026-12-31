package base

import (
	"bytes"
	"context"
	"encoding/json"
	"go/version"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"runtime"
	"strings"

	scipgo "github.com/scip-code/scip-go"
	"gosanja/adapters/go/internal/contract"
	"gosanja/adapters/go/internal/env"
	"gosanja/adapters/go/internal/load"
)

var requiresGo = regexp.MustCompile(`go\.mod requires go >= \S+`)

func run(ctx context.Context, cfg Config, out *Outcome, writeIndex Indexer) error {
	if cfg.GOOS == "windows" {
		return fail("platform-unsupported", "the Go adapter does not run on Windows")
	}
	if info, err := os.Stat(filepath.Join(cfg.Root, "go.mod")); err != nil || !info.Mode().IsRegular() {
		return fail("manifest-missing", "no go.mod in %s", cfg.Root)
	}
	work := env.Work{Dir: filepath.Join(cfg.Out, "work")}
	if err := work.Create(); err != nil {
		return err
	}
	values, err := env.Bootstrap(ctx, cfg.Caller, work)
	if err != nil {
		return fail("toolchain-missing", "%v", err)
	}
	values, err = checkDestinations(cfg, values)
	if err != nil {
		return err
	}
	marker, err := os.Stat(filepath.Join(cfg.Root, "vendor", "modules.txt"))
	vendor := err == nil && marker.Mode().IsRegular()
	native := env.Child(cfg.Caller, values, work, vendor, env.Build{})
	goTool := env.Go(cfg.Caller)

	stdout, stderr, err := runIn(ctx, cfg.Root, native, goTool, "version")
	if err != nil {
		return fail("toolchain-missing", "go version: %v: %s", err, strings.TrimSpace(string(stderr)))
	}
	goVersion := versionWord(string(stdout))
	if goVersion == "" {
		return fail("toolchain-missing", "go version: it printed no version")
	}
	out.Tools = []contract.Tool{{Name: "go", Version: goVersion}, {Name: "scip-go", Version: scipgo.Version()}}
	// The standard library of a later language version can use syntax that the adapter's own
	// parser refuses. Every type and reference that leads through it would be missing.
	if own := versionWord(runtime.Version()); version.Compare(version.Lang(goVersion), version.Lang(own)) > 0 {
		return fail("toolchain-too-new", "%s on PATH is newer than %s, which the Go adapter was built with; build the adapter again with it",
			goVersion, own)
	}
	selected, err := selectBuild(ctx, cfg, goTool, native)
	if err != nil {
		return err
	}
	out.Context = &contract.Context{Target: selected.GOOS + "-" + selected.GOARCH, Features: selected.Tags}
	out.Env = env.Child(cfg.Caller, values, work, vendor, selected)

	var module struct{ Path, GoVersion string }
	if stdout, stderr, err := runIn(ctx, cfg.Root, out.Env, goTool, "list", "-m", "-json"); err != nil ||
		env.DecodeObject(stdout, &module) != nil || module.Path == "" {
		switch {
		case requiresGo.Match(stderr):
			return fail("toolchain-too-old", "%s", strings.TrimSpace(string(stderr)))
		case bytes.HasPrefix(stderr, []byte("go: inconsistent vendoring")):
			return fail("vendor-inconsistent", "%s", strings.TrimSpace(string(stderr)))
		default:
			return fail("manifest-invalid", "go list -m -json: %v: %s", err, strings.TrimSpace(string(stderr)))
		}
	}
	stdout, stderr, err = runIn(ctx, cfg.Root, out.Env, goTool, "mod", "edit", "-json")
	var modfile struct {
		Replace []struct{ New struct{ Path string } }
		Ignore  []struct{ Path string }
	}
	if err != nil || !oneObject(stdout) || json.Unmarshal(stdout, &modfile) != nil {
		return fail("manifest-invalid", "go mod edit -json: %v: %s", err, strings.TrimSpace(string(stderr)))
	}
	for _, r := range modfile.Replace {
		if filepath.IsAbs(r.New.Path) {
			return fail("replace-absolute", "go.mod replaces a module with the absolute directory %s", r.New.Path)
		}
	}
	stdout, stderr, err = runIn(ctx, cfg.Root, out.Env, goTool, "list", "-e", "-test", "-deps",
		"-json="+inventoryFields, "./...")
	if err != nil {
		return fail("dependencies-unreadable", "go list: %v: %s", err, strings.TrimSpace(string(stderr)))
	}
	inv, err := decodeInventory(stdout)
	if err != nil {
		return fail("dependencies-unreadable", "go list output: %v", err)
	}
	if detail, ok := inv.linkError(); ok {
		return fail("target-unsupported", "%s", detail)
	}
	if detail, ok := inv.dependencyError(); ok {
		return fail("dependencies-missing", "%s", detail)
	}
	out.Inventory = inv
	req := scipgo.Request{
		Root: cfg.Root, Output: filepath.Join(work.Dir, "index.scip"),
		ModulePath: module.Path, GoVersion: module.GoVersion, ChildEnv: out.Env, Load: load.Packages,
	}
	return index(ctx, cfg, out, inv, modfile.Ignore, goTool, req, writeIndex)
}

// versionWord takes the version of `go version go1.27.3 linux/amd64`, or go1.28-1234abcd of a
// development Go, which writes `devel go1.28-1234abcd` and a date. It is empty when there is none.
func versionWord(text string) string {
	for word := range strings.FieldsSeq(text) {
		if version.IsValid(word) {
			return word
		}
	}
	return ""
}

func runIn(ctx context.Context, dir string, vars []string, tool string, args ...string) (stdout, stderr []byte, err error) {
	cmd := exec.CommandContext(ctx, tool, args...)
	cmd.Dir, cmd.Env = dir, vars
	var o, e bytes.Buffer
	cmd.Stdout, cmd.Stderr = &o, &e
	err = cmd.Run()
	return o.Bytes(), e.Bytes(), err
}

func oneObject(b []byte) bool {
	var v map[string]any
	return env.DecodeObject(b, &v) == nil
}
