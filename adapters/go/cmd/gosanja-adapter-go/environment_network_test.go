package main

import (
	"bytes"
	"io/fs"
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"testing"
)

func TestEnvironmentGoSum(t *testing.T) {
	w := newWorld(t)
	root := w.flow("go-flow")
	sum := filepath.Join(root, "go.sum")
	text, err := os.ReadFile(sum)
	if err != nil {
		t.Fatal(err)
	}
	var kept []string
	removed := ""
	for _, line := range strings.SplitAfter(string(text), "\n") {
		if strings.Contains(line, "/go.mod h1:") {
			removed = line
		} else {
			kept = append(kept, line)
		}
	}
	cut := []byte(strings.Join(kept, ""))
	if bytes.Equal(cut, text) {
		t.Fatal("the fixture's go.sum has no go.mod line")
	}
	w.write(sum, string(cut), 0o644)
	out, code, stderr := w.index(w.caller(map[string]string{"GOFLAGS": "-mod=mod"}), root)
	if e := baseEntry(t, out); code != 0 || e.Status != "failed" || e.Diagnostics[0].Code != "dependencies-missing" {
		t.Fatalf("exit %d, base %+v: %s", code, e, stderr)
	}
	if after, _ := os.ReadFile(sum); !bytes.Equal(after, cut) {
		t.Errorf("go.sum was completed")
	}
	w.goIn(root, []string{"GOFLAGS=-mod=mod"}, "list", "-m", "all")
	if after, _ := os.ReadFile(sum); !strings.Contains(string(after), removed) {
		t.Errorf("control: go list -m all under -mod=mod did not restore %q:\n%s", removed, after)
	}
}

type listener struct {
	*httptest.Server
	mu   sync.Mutex
	hits []string
}

// newListener records each request; with a module cache it serves the cache's download
// directory, which has the layout of a module proxy, and otherwise answers 404.
func newListener(t *testing.T, cache string) *listener {
	l := &listener{}
	files := http.NotFoundHandler()
	if cache != "" {
		files = http.FileServer(http.Dir(filepath.Join(cache, "cache", "download")))
	}
	l.Server = httptest.NewServer(http.HandlerFunc(func(rw http.ResponseWriter, r *http.Request) {
		l.mu.Lock()
		l.hits = append(l.hits, r.URL.Path)
		l.mu.Unlock()
		files.ServeHTTP(rw, r)
	}))
	t.Cleanup(l.Close)
	return l
}

func (l *listener) count() int {
	l.mu.Lock()
	defer l.mu.Unlock()
	return len(l.hits)
}

func TestEnvironmentProxy(t *testing.T) {
	w := newWorld(t)
	w.recordingGo()
	exported, fromFile := newListener(t, moduleCache(t)), newListener(t, "")
	root := w.flow("go-flow")
	w.write(filepath.Join(w.home, ".config", "go", "env"), "GOPROXY="+fromFile.URL+"\n", 0o644)
	cold := filepath.Join(w.dir, "cold-cache")
	// The go command leaves the module cache read-only; the temporary directory's removal needs it writable.
	t.Cleanup(func() {
		_ = filepath.WalkDir(cold, func(path string, d fs.DirEntry, err error) error {
			if err == nil && d.IsDir() {
				_ = os.Chmod(path, 0o755)
			}
			return nil
		})
	})
	out, code, stderr := w.index(w.caller(map[string]string{"GOPROXY": exported.URL, "GOMODCACHE": cold}), root)
	if code != 0 || baseEntry(t, out).Status != "ok" {
		t.Fatalf("exit %d, base %+v: %s", code, baseEntry(t, out), stderr)
	}
	if exported.count() == 0 || fromFile.count() != 0 {
		t.Fatalf("requests: exported %d, env file %d", exported.count(), fromFile.count())
	}
	for _, inv := range readRecord(t, w.gorec)[1:] {
		if inv.vars["GOPROXY"] != exported.URL {
			t.Errorf("%v: GOPROXY=%q", inv.args, inv.vars["GOPROXY"])
		}
	}
}

func TestEnvironmentGit(t *testing.T) {
	if _, err := exec.LookPath("git"); err != nil {
		t.Fatal("this test needs git")
	}
	w := newWorld(t)
	root := w.flow("go-flow")
	gitRecord := filepath.Join(w.dir, "git.record")
	realGit, _ := exec.LookPath("git")
	w.write(filepath.Join(w.bin, "git"), "#!/bin/sh\necho \"$*\" >> '"+gitRecord+"'\nexec '"+realGit+"' \"$@\"\n", 0o755)
	gitIn := func(args ...string) {
		cmd := exec.Command(realGit, args...)
		cmd.Dir = root
		cmd.Env = []string{"PATH=/usr/bin:/bin", "HOME=" + w.home, "GIT_AUTHOR_NAME=p", "GIT_AUTHOR_EMAIL=p@example.invalid",
			"GIT_COMMITTER_NAME=p", "GIT_COMMITTER_EMAIL=p@example.invalid"}
		if out, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("git %v: %v\n%s", args, err, out)
		}
	}
	gitIn("init", "-q")
	gitIn("add", "-A")
	gitIn("commit", "-qm", "fixture")
	index := filepath.Join(root, ".git", "index")
	stale := func() []byte {
		later := filepath.Join(root, "flow.go")
		info, _ := os.Stat(later)
		if err := os.Chtimes(later, info.ModTime().Add(2e9), info.ModTime().Add(2e9)); err != nil {
			t.Fatal(err)
		}
		data, _ := os.ReadFile(index)
		return data
	}
	// Positive controls: default stamping runs git status, and git status rewrites a stale index.
	stale()
	cmd := exec.Command(realGo(t), "list", "-e", "-test", "-deps", "-json", "./...")
	cmd.Dir = root
	cmd.Env = isolated([]string{"PATH=" + w.bin + ":/usr/bin:/bin", "GOPROXY=off", "GOTOOLCHAIN=local", "GOWORK=off",
		"GOCACHE=" + filepath.Join(w.dir, "control-cache"), "CGO_ENABLED=0"})
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("control go list: %v\n%s", err, out)
	}
	if log, _ := os.ReadFile(gitRecord); !strings.Contains(string(log), "status --porcelain") {
		t.Fatalf("control: go list did not run git status; git ran %q", log)
	}
	before := stale()
	gitIn("status", "--porcelain")
	if after, _ := os.ReadFile(index); bytes.Equal(before, after) {
		t.Fatal("control: git status did not rewrite the stale index")
	}
	_ = os.Remove(gitRecord)
	before = stale()
	w.recordingGo()
	out, code, stderr := w.index(w.caller(nil), root)
	if code != 0 || baseEntry(t, out).Status != "ok" {
		t.Fatalf("exit %d, base %+v: %s", code, baseEntry(t, out), stderr)
	}
	if log, _ := os.ReadFile(gitRecord); strings.Contains(string(log), "status") {
		t.Errorf("the adapter's run ran git status: %q", log)
	}
	if after, _ := os.ReadFile(index); !bytes.Equal(before, after) {
		t.Errorf("the adapter's run rewrote .git/index")
	}
	for _, inv := range readRecord(t, w.gorec)[1:] {
		if !strings.Contains(inv.vars["GOFLAGS"], "-buildvcs=false") {
			t.Errorf("%v: GOFLAGS=%q", inv.args, inv.vars["GOFLAGS"])
		}
	}
}
