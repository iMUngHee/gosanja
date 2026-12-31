package main

import (
	"os"
	"path/filepath"
	"reflect"
	"runtime"
	"slices"
	"strings"
	"testing"

	"gosanja/adapters/go/internal/env"
)

// stubAdded are the variables the stub's shell sets by itself, with any value.
var stubAdded = map[string]string{"PWD": "", "SHLVL": "", "_": ""}

// releaseTagProbe is the one go command go/packages runs with GO111MODULE=off.
var releaseTagProbe = []string{"list", "-e", "-f", "{{context.ReleaseTags}}", "--", "unsafe"}

// buildQueries are the commands that run before the build is chosen.
var buildQueries = []string{"version", "env GOOS GOARCH", "tool dist list"}

// own reports whether a logged go invocation is one the adapter starts itself rather than one
// go/packages starts for the syntax layer.
func own(args []string) bool {
	line := strings.Join(args, " ")
	return slices.Contains(buildQueries, line) || line == "list -m -json" || line == "mod edit -json" ||
		strings.HasPrefix(line, "list -e -test -deps -json=ImportPath,")
}

// goAdded are the variables a logged go invocation may carry beyond the child environment:
// none for the adapter's own, PWD set to the working directory for go/packages', and
// GO111MODULE=off as well for its release-tag probe.
func goAdded(inv invocation, root string) map[string]string {
	switch {
	case own(inv.args):
		return nil
	case reflect.DeepEqual(inv.args, releaseTagProbe):
		return map[string]string{"PWD": root, "GO111MODULE": "off"}
	default:
		return map[string]string{"PWD": root}
	}
}

// checkGo checks every logged go invocation after the first, and that go/packages ran, with its
// release-tag probe among its commands.
func checkGo(t *testing.T, record []invocation, root, out string, vendor bool) {
	t.Helper()
	loader, probe := 0, false
	for _, inv := range record {
		checkChild(t, inv, root, out, vendor, goAdded(inv, root))
		if !own(inv.args) {
			loader++
			probe = probe || reflect.DeepEqual(inv.args, releaseTagProbe)
		}
	}
	if loader == 0 || !probe {
		t.Errorf("go/packages ran %d go commands, the release-tag probe among them: %v; logged %d", loader, probe, len(record))
	}
}

// passedNames are the caller variables a child may carry unchanged.
var passedNames = map[string]bool{"PATH": true, "HTTP_PROXY": true, "HTTPS_PROXY": true, "ALL_PROXY": true, "NO_PROXY": true,
	"http_proxy": true, "https_proxy": true, "all_proxy": true, "no_proxy": true, "SSL_CERT_FILE": true, "SSL_CERT_DIR": true}

func settingName(k string) bool {
	for _, s := range env.Settings {
		if s == k {
			return true
		}
	}
	return false
}

// checkBootstrap checks the first logged invocation: the query for the eight names, in
// <out>/work, with the env file, every write destination under <out>/work and nothing else
// but the caller's PATH, network variables and exported settings.
func checkBootstrap(t *testing.T, inv invocation, out, envFile string) {
	t.Helper()
	work := filepath.Join(out, "work")
	if want := append([]string{"env", "-json"}, env.Settings...); !reflect.DeepEqual(inv.args, want) {
		t.Errorf("first invocation %v", inv.args)
	}
	if inv.cwd != work {
		t.Errorf("first invocation in %s", inv.cwd)
	}
	want := map[string]string{
		"GOENV": envFile, "HOME": filepath.Join(work, "home"), "XDG_CONFIG_HOME": filepath.Join(work, "config"),
		"GOCACHE": filepath.Join(work, "cache"), "TMPDIR": filepath.Join(work, "tmp"), "GOTMPDIR": filepath.Join(work, "tmp"),
		"GOTOOLCHAIN": "local", "GOWORK": "off", "GOPACKAGESDRIVER": "off",
	}
	for k, v := range want {
		if inv.vars[k] != v {
			t.Errorf("bootstrap %s=%q, want %q", k, inv.vars[k], v)
		}
	}
	for k := range inv.vars {
		if _, ok := want[k]; !ok && !passedNames[k] && !settingName(k) {
			t.Errorf("bootstrap carries %s", k)
		}
	}
}

// checkChild checks a later invocation: the root as working directory and the child
// environment, with nothing else but the added variables (an empty value admits any).
func checkChild(t *testing.T, inv invocation, root, out string, vendor bool, added map[string]string) {
	t.Helper()
	work := filepath.Join(out, "work")
	if inv.cwd != root {
		t.Errorf("%v in %s", inv.args, inv.cwd)
	}
	mod := "-mod=readonly"
	if vendor {
		mod = "-mod=vendor"
	}
	want := map[string]string{
		"GOENV": "off", "HOME": filepath.Join(work, "home"), "XDG_CONFIG_HOME": filepath.Join(work, "config"),
		"GOCACHE": filepath.Join(work, "cache"), "TMPDIR": filepath.Join(work, "tmp"), "GOTMPDIR": filepath.Join(work, "tmp"),
		"GOTOOLCHAIN": "local", "GOWORK": "off", "GOPACKAGESDRIVER": "off", "CGO_ENABLED": "0",
		"GOFLAGS": "-buildvcs=false " + mod,
	}
	if !slices.Contains(buildQueries, strings.Join(inv.args, " ")) {
		want["GOOS"], want["GOARCH"] = runtime.GOOS, runtime.GOARCH
	}
	for k, v := range want {
		if inv.vars[k] != v {
			t.Errorf("%v: %s=%q, want %q", inv.args, k, inv.vars[k], v)
		}
	}
	for k, v := range inv.vars {
		extra, ok := added[k]
		switch {
		case ok && extra != "" && v != extra:
			t.Errorf("%v: %s=%q, want %q", inv.args, k, v, extra)
		case ok:
		case want[k] == "" && !passedNames[k] && !settingName(k):
			t.Errorf("%v carries %s", inv.args, k)
		}
	}
}

func TestEnvironment(t *testing.T) {
	type setup struct {
		extra   map[string]string
		prepare func(w *world, root string)
		envFile func(w *world) string // the GOENV the bootstrap must get
		proxy   func(w *world) string // the GOPROXY the later invocations must carry
	}
	// fileProxy serves the test's module cache, so that a GOPROXY from the env file works offline.
	fileProxy := func(w *world) string { return "file://" + filepath.Join(moduleCache(w.t), "cache", "download") }
	defaultFile := func(w *world) string { return filepath.Join(w.home, ".config", "go", "env") }
	cases := map[string]setup{
		"read-only": {prepare: func(w *world, root string) { readOnly(w.t, root) }},
		"a caller's environment that points into the root": {
			extra: map[string]string{"GOFLAGS": "-mod=mod", "GOWORK": "ROOT/go.work", "GOTOOLCHAIN": "auto",
				"GOCACHE": "ROOT/cache", "TMPDIR": "ROOT/tmp", "GOPACKAGESDRIVER": "ROOT/driver"},
		},
		"the user's env file sets GOFLAGS and GOPROXY": {
			extra: map[string]string{"GOPROXY": ""},
			prepare: func(w *world, root string) {
				w.write(defaultFile(w), "GOFLAGS=-mod=mod\nGOPROXY="+fileProxy(w)+"\n", 0o644)
			},
			proxy: fileProxy,
		},
		"a packages driver on PATH": {
			prepare: func(w *world, root string) {
				w.write(filepath.Join(w.bin, "gopackagesdriver"), "#!/bin/sh\necho called >> '"+filepath.Join(w.dir, "driver.record")+"'\nexit 1\n", 0o755)
			},
		},
		"a relative GOENV": {
			extra: map[string]string{"GOENV": "conf/env"},
			prepare: func(w *world, root string) {
				w.write(filepath.Join(w.dir, "conf", "env"), "GONOSUMDB=relative.example.invalid\n", 0o644)
			},
			envFile: func(w *world) string { return filepath.Join(w.dir, "conf", "env") },
		},
		"GOENV off": {
			extra:   map[string]string{"GOENV": "off"},
			envFile: func(*world) string { return "off" },
		},
	}
	for name, c := range cases {
		t.Run(name, func(t *testing.T) {
			w := newWorld(t)
			w.recordingGo()
			root := w.flow("go-flow")
			extra := map[string]string{}
			for k, v := range c.extra {
				extra[k] = strings.ReplaceAll(v, "ROOT", root)
			}
			if c.prepare != nil {
				c.prepare(w, root)
			}
			before := listing(t, root)
			configBefore := listing(t, w.home)
			out, code, stderr := w.index(w.caller(extra), root)
			if code != 0 || baseEntry(t, out).Status != "ok" {
				t.Fatalf("exit %d, base %+v: %s", code, baseEntry(t, out), stderr)
			}
			if after := listing(t, root); !reflect.DeepEqual(before, after) {
				t.Errorf("the root changed")
			}
			if after := listing(t, w.home); !reflect.DeepEqual(configBefore, after) {
				t.Errorf("the caller's home changed")
			}
			if _, err := os.Stat(filepath.Join(w.dir, "driver.record")); err == nil {
				t.Errorf("the packages driver ran")
			}
			envFile := defaultFile(w)
			if c.envFile != nil {
				envFile = c.envFile(w)
			}
			record := readRecord(t, w.gorec)
			if len(record) < 2 {
				t.Fatalf("record %+v", record)
			}
			checkBootstrap(t, record[0], out, envFile)
			proxy := "off"
			if c.proxy != nil {
				proxy = c.proxy(w)
			}
			checkTelemetryOff(t, out)
			checkGo(t, record[1:], root, out, false)
			for _, inv := range readRecord(t, w.record) {
				checkChild(t, inv, root, out, false, stubAdded)
			}
			for _, inv := range append(record[1:], readRecord(t, w.record)...) {
				if inv.vars["GOPROXY"] != proxy {
					t.Errorf("%v: GOPROXY=%q, want %q", inv.args, inv.vars["GOPROXY"], proxy)
				}
			}
		})
	}
}

func TestEnvironmentDefaults(t *testing.T) {
	w := newWorld(t)
	w.recordingGo()
	root := w.simple("m", nil)
	out, code, stderr := w.index(w.caller(map[string]string{"GOMODCACHE": "", "GOPATH": ""}), root)
	if code != 0 || baseEntry(t, out).Status != "ok" {
		t.Fatalf("exit %d, base %+v: %s", code, baseEntry(t, out), stderr)
	}
	for _, inv := range readRecord(t, w.gorec)[1:] {
		if inv.vars["GOPATH"] != filepath.Join(w.home, "go") || inv.vars["GOMODCACHE"] != filepath.Join(w.home, "go", "pkg", "mod") {
			t.Errorf("%v: GOPATH=%q GOMODCACHE=%q", inv.args, inv.vars["GOPATH"], inv.vars["GOMODCACHE"])
		}
	}
}
