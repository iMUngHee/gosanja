package base

import (
	"os"
	"path/filepath"
	"strings"

	"gosanja/adapters/go/internal/env"
	"gosanja/adapters/go/internal/paths"
)

// checkDestinations resolves GOPATH and GOMODCACHE, checks them and the directories the go
// command writes beneath them, and returns the values with the resolved paths, which the
// children then get. The go command joins these paths lexically, so a `link/..` in the value
// as written could otherwise name a directory other than the one that was checked.
func checkDestinations(cfg Config, v env.Values) (env.Values, error) {
	root, err := os.Stat(cfg.Root)
	if err != nil {
		return nil, err
	}
	check := func(path string) (string, error) {
		resolved, err := paths.Resolve(path, cfg.Caller.Cwd)
		if err != nil {
			return "", fail("tool-home-unresolvable", "%v", err)
		}
		inside, err := paths.Within(root, resolved)
		if err != nil {
			return "", fail("tool-home-unresolvable", "%v", err)
		}
		if inside {
			return "", fail("tool-home-inside-root", "%s lies in the root %s", path, cfg.Root)
		}
		return resolved, nil
	}
	resolved := env.Values{}
	for k, value := range v {
		resolved[k] = value
	}
	var entries []string
	for _, entry := range filepath.SplitList(v["GOPATH"]) {
		if entry == "" {
			continue
		}
		r, err := check(entry)
		if err != nil {
			return nil, err
		}
		// A link whose target holds the list separator would split into other entries when
		// the child reads the joined list.
		if strings.ContainsRune(r, filepath.ListSeparator) {
			return nil, fail("tool-home-unresolvable", "the GOPATH entry %s resolves to %s, which holds the list separator", entry, r)
		}
		entries = append(entries, r)
	}
	resolved["GOPATH"] = strings.Join(entries, string(filepath.ListSeparator))
	if len(entries) > 0 {
		if _, err := check(filepath.Join(entries[0], "pkg", "sumdb")); err != nil {
			return nil, err
		}
	}
	// The module cache the children use: the one named, or else the go command's default
	// under the first entry of the GOPATH they get, which is checked and passed explicitly.
	cache := v["GOMODCACHE"]
	if cache == "" && len(entries) > 0 {
		cache = filepath.Join(entries[0], "pkg", "mod")
	}
	if cache != "" {
		r, err := check(cache)
		if err != nil {
			return nil, err
		}
		for _, sub := range []string{"download", "vcs"} {
			if _, err := check(filepath.Join(r, "cache", sub)); err != nil {
				return nil, err
			}
		}
		resolved["GOMODCACHE"] = r
	}
	return resolved, nil
}
