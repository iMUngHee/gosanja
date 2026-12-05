package main

import (
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"testing"
)

// A module cache spelled through a link and `..` is the directory the link resolves to; the go
// command, which joins paths lexically, would read the same spelling as a directory in the
// root. Downloading into a cold cache must fill the resolved directory and leave the root as
// it was.
func TestEnvironmentLinkDotDot(t *testing.T) {
	w := newWorld(t)
	root := w.flow("go-flow")
	outside := filepath.Join(w.dir, "outside", "deep")
	if err := os.MkdirAll(outside, 0o755); err != nil {
		t.Fatal(err)
	}
	link(t, outside, filepath.Join(root, "sub", "link"))
	// Read lexically, the spelling names root/sub/cache, whose cache entry links out of the
	// root, so the cache/download and cache/vcs beneath that reading pass the check too.
	elsewhere := filepath.Join(w.dir, "elsewhere")
	if err := os.Mkdir(elsewhere, 0o755); err != nil {
		t.Fatal(err)
	}
	link(t, elsewhere, filepath.Join(root, "sub", "cache", "cache"))
	spelled := filepath.Join(root, "sub", "link") + "/../cache"
	resolved := filepath.Join(w.dir, "outside", "cache")
	t.Cleanup(func() {
		_ = filepath.WalkDir(resolved, func(path string, d fs.DirEntry, err error) error {
			if err == nil && d.IsDir() {
				_ = os.Chmod(path, 0o755)
			}
			return nil
		})
	})
	before := listing(t, root)
	proxy := "file://" + filepath.Join(moduleCache(t), "cache", "download")
	out, code, stderr := w.index(w.caller(map[string]string{"GOMODCACHE": spelled, "GOPROXY": proxy}), root)
	if code != 0 || baseEntry(t, out).Status != "ok" {
		t.Fatalf("exit %d, base %+v: %s", code, baseEntry(t, out), stderr)
	}
	if after := listing(t, root); !reflect.DeepEqual(before, after) {
		t.Errorf("the root changed:\n%v\n%v", before, after)
	}
	if _, err := os.Stat(filepath.Join(resolved, "golang.org", "x", "mod@v0.43.0")); err != nil {
		t.Errorf("the dependency is not in the resolved cache: %v", err)
	}
}

// TestEnvironmentGOPATHDefaultCache covers a module cache the children would derive from
// GOPATH themselves: with GOMODCACHE set nowhere and a leading empty GOPATH entry, the go
// command reports no module cache, and a child that gets the resolved GOPATH defaults to
// <first entry>/pkg/mod. A cold cache and a file proxy make a run download, so a cache the
// adapter did not check would show as a change in the root.
func TestEnvironmentGOPATHDefaultCache(t *testing.T) {
	for _, c := range []struct {
		name, code string
		gopath     func(w *world, root string) string
	}{
		{"an entry whose link target holds the list separator", "tool-home-unresolvable", func(w *world, root string) string {
			// root + ":" + outside reads, once joined into a list, as the root and outside.
			target := root + ":" + filepath.Join(w.dir, "outside")
			if err := os.MkdirAll(target, 0o755); err != nil {
				t.Fatal(err)
			}
			link(t, target, filepath.Join(w.dir, "gp"))
			return ":" + filepath.Join(w.dir, "gp")
		}},
		{"a default cache that links into the root", "tool-home-inside-root", func(w *world, root string) string {
			inside := filepath.Join(root, "inside")
			if err := os.Mkdir(inside, 0o755); err != nil {
				t.Fatal(err)
			}
			link(t, inside, filepath.Join(w.dir, "gp", "pkg", "mod"))
			return ":" + filepath.Join(w.dir, "gp")
		}},
	} {
		t.Run(c.name, func(t *testing.T) {
			w := newWorld(t)
			t.Cleanup(func() {
				_ = filepath.WalkDir(w.dir, func(path string, d fs.DirEntry, err error) error {
					if err == nil && d.IsDir() {
						_ = os.Chmod(path, 0o755)
					}
					return nil
				})
			})
			root := w.flow("go-flow")
			gopath := c.gopath(w, root)
			before := listing(t, root)
			proxy := "file://" + filepath.Join(moduleCache(t), "cache", "download")
			out, code, stderr := w.index(w.caller(map[string]string{"GOPATH": gopath, "GOMODCACHE": "", "GOPROXY": proxy}), root)
			if after := listing(t, root); !reflect.DeepEqual(before, after) {
				t.Errorf("the root changed")
			}
			if e := baseEntry(t, out); code != 0 || e.Status != "failed" || e.Diagnostics[0].Code != c.code {
				t.Errorf("exit %d, base %+v, want %s: %s", code, e, c.code, stderr)
			}
		})
	}
}
