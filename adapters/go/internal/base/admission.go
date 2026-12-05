package base

import (
	"context"
	"fmt"
	"os"
	"path/filepath"
	"runtime/debug"
	"sort"
	"strings"

	scipgo "github.com/scip-code/scip-go"
	"gosanja/adapters/go/internal/contract"
	"gosanja/adapters/go/internal/scipindex"
)

func index(ctx context.Context, cfg Config, out *Outcome, inv *Inventory, ignore []struct{ Path string }, goTool string, req scipgo.Request, writeIndex Indexer) error {
	rootInfo, err := os.Stat(cfg.Root)
	if err != nil {
		return err
	}
	out.Reads = map[string]Read{}
	var skipped []contract.Skipped
	for _, f := range inv.moduleFiles(cfg.Root, sources) {
		read := readFile(rootInfo, f)
		out.Reads[f.rel] = read
		if read.Code != "" {
			skipped = append(skipped, contract.Skipped{File: f.rel, Code: read.Code})
		}
	}
	for _, f := range inv.moduleFiles(cfg.Root, excluded) {
		skipped = append(skipped, contract.Skipped{File: f.rel, Code: "build-constraint"})
	}
	var ignored []string
	for _, i := range ignore {
		ignored = append(ignored, i.Path)
	}
	constrained, missed, err := unnamed(ctx, cfg.Root, inv, ignored, goTool, out.Env)
	if err != nil {
		return err
	}
	if len(missed) > 0 {
		return fail("index-incomplete", "the package list names no package for %s, which the build context builds", strings.Join(missed, ", "))
	}
	for _, rel := range constrained {
		skipped = append(skipped, contract.Skipped{File: rel, Code: "build-constraint"})
	}

	indexErr := func() (err error) {
		defer func() {
			if value := recover(); value != nil {
				err = fmt.Errorf("indexer panic: %v\n%s", value, debug.Stack())
			}
		}()
		return writeIndex(ctx, req)
	}()
	if indexErr != nil {
		return fail("indexer-failed", "scip-go index: %v", indexErr)
	}
	output := req.Output
	if _, err := os.Stat(output); err != nil {
		return fail("indexer-failed", "scip-go wrote no index")
	}
	idx, err := scipindex.Read(output)
	if err != nil {
		return fail("index-unreadable", "%v", err)
	}
	// A document of a file outside the inventory's Go files, such as one the build context
	// excludes, is no fact of this build and is dropped before the index is published.
	var extra []string
	for _, p := range idx.Paths() {
		if _, ok := out.Reads[p]; !ok {
			extra = append(extra, p)
		}
	}
	if len(extra) > 0 {
		fmt.Fprintf(cfg.Stderr, "dropped from the index, not a Go file of the build context: %s\n", strings.Join(extra, ", "))
		admitted := func(p string) bool { _, ok := out.Reads[p]; return ok }
		if err := scipindex.Keep(output, admitted); err != nil {
			return err
		}
		if idx, err = scipindex.Read(output); err != nil {
			return err
		}
	}
	out.Index = idx
	out.Documents = map[string]bool{}
	for _, p := range idx.Paths() {
		out.Documents[p] = true
	}
	if len(out.Documents) == 0 {
		return fail("index-incomplete", "the index has no document")
	}
	var absent []string
	for rel, read := range out.Reads {
		if read.Code == "" && !out.Documents[rel] {
			absent = append(absent, rel)
		}
	}
	if len(absent) > 0 {
		sort.Strings(absent)
		return fail("index-incomplete", "the index has no document for %s", strings.Join(absent, ", "))
	}
	if err := os.Rename(output, filepath.Join(cfg.Out, "index.scip")); err != nil {
		return err
	}
	out.Entry = contract.OK(sortSkipped(skipped))
	out.Entry.Merged = mergedPackages(idx, out.Reads)
	return nil
}

func mergedPackages(idx *scipindex.Index, reads map[string]Read) []string {
	type packageSites struct {
		name     string
		paths    map[string]bool
		rejected bool
	}
	sites := map[string]*packageSites{}
	for _, doc := range idx.Documents {
		read := reads[doc.RelativePath]
		for _, occ := range doc.Occurrences {
			// Namespace descriptors end in '/'. Check the symbol before the site
			// so even a definition whose range cannot be verified can veto a merge.
			if _, ok := scipindex.NamespaceDefinition(occ); !ok {
				continue
			}
			pkg := sites[occ.Symbol]
			if pkg == nil {
				pkg = &packageSites{paths: map[string]bool{}}
				sites[occ.Symbol] = pkg
			}
			if pkg.rejected {
				continue
			}
			if !read.AtPackageClause(doc, occ) || (pkg.name != "" && pkg.name != read.PackageName) {
				pkg.rejected = true
				continue
			}
			pkg.name = read.PackageName
			pkg.paths[doc.RelativePath] = true
		}
	}
	var merged []string
	for symbol, pkg := range sites {
		if pkg.rejected || len(pkg.paths) < 2 {
			continue
		}
		merged = append(merged, symbol)
	}
	sort.Strings(merged)
	return merged
}

func sortSkipped(s []contract.Skipped) []contract.Skipped {
	sort.Slice(s, func(i, j int) bool {
		if s[i].File != s[j].File {
			return s[i].File < s[j].File
		}
		return s[i].Code < s[j].Code
	})
	var out []contract.Skipped
	for i, x := range s {
		if i == 0 || x != s[i-1] {
			out = append(out, x)
		}
	}
	return out
}
