package main

import (
	"bytes"
	"os"
	"path/filepath"
	"slices"
	"testing"

	"github.com/scip-code/scip/bindings/go/scip"
)

// reversed is the fixture's index with its documents, and each document's symbols, in reverse
// order.
func reversed(t *testing.T) []byte {
	t.Helper()
	idx := flowIndex(t)
	slices.Reverse(idx.Documents)
	for _, d := range idx.Documents {
		slices.Reverse(d.Symbols)
	}
	return marshal(t, &scip.Index{Metadata: idx.Metadata, Documents: idx.Documents, ExternalSymbols: idx.ExternalSymbols})
}

func TestDeterminism(t *testing.T) {
	w := newWorld(t)
	root := w.flow("go-flow")
	var outs []string
	for range 2 {
		out, code, stderr := w.index(w.caller(nil), root)
		if code != 0 {
			t.Fatalf("exit %d: %s", code, stderr)
		}
		outs = append(outs, out)
	}
	for _, name := range []string{"result.json", "syntax.jsonl", "build.jsonl"} {
		a, _ := os.ReadFile(filepath.Join(outs[0], name))
		b, _ := os.ReadFile(filepath.Join(outs[1], name))
		if len(a) == 0 || !bytes.Equal(a, b) {
			t.Errorf("two runs give different %s", name)
		}
	}

	served := filepath.Join(w.dir, "reversed.scip")
	if err := os.WriteFile(served, reversed(t), 0o644); err != nil {
		t.Fatal(err)
	}
	w.stub(served)
	out, code, stderr := w.index(w.caller(nil), root)
	if code != 0 {
		t.Fatalf("exit %d: %s", code, stderr)
	}
	for _, name := range []string{"result.json", "syntax.jsonl", "build.jsonl"} {
		a, _ := os.ReadFile(filepath.Join(outs[0], name))
		b, _ := os.ReadFile(filepath.Join(out, name))
		if !bytes.Equal(a, b) {
			t.Errorf("the reversed index gives a different %s", name)
		}
	}
	snap := filepath.Join(w.dir, "reversed-snapshot")
	if code, stderr := w.engine("index", "--without-sources", "--root", root, "--out", snap); code != 0 {
		t.Fatalf("gosanja index exit %d: %s", code, stderr)
	}
	if differ := sameTree(t, snap, filepath.Join(repo(t), "fixtures", "go-flow", "expected")); len(differ) != 0 {
		t.Errorf("the reversed index gives a snapshot that differs in %v", differ)
	}
}
