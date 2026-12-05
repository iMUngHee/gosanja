package main

import (
	"os"
	"path/filepath"
	"testing"
)

func TestEnvironmentVendor(t *testing.T) {
	w := newEmbeddedWorld(t)
	w.recordingGo()
	root := w.flow("go-flow")
	w.goIn(root, nil, "mod", "vendor")
	empty := filepath.Join(w.dir, "empty-cache")
	out, code, stderr := w.index(w.caller(map[string]string{"GOMODCACHE": empty}), root)
	if code != 0 || baseEntry(t, out).Status != "ok" {
		t.Fatalf("exit %d, base %+v: %s", code, baseEntry(t, out), stderr)
	}
	record := readRecord(t, w.gorec)
	if len(record) < 2 {
		t.Fatalf("record %+v", record)
	}
	checkGo(t, record[1:], root, out, true)
	// Through the engine: a snapshot is published, with the external row of the x/mod function
	// the fixture calls. The embedded loader must get its version from the vendor inventory.
	snap := filepath.Join(w.dir, "snapshot")
	if code, stderr := w.engineWith(map[string]string{"GOMODCACHE": empty}, "index", "--root", root, "--out", snap); code != 0 {
		t.Fatalf("gosanja index exit %d: %s", code, stderr)
	}
	found := false
	for _, e := range jsonl(t, filepath.Join(snap, "externals.jsonl")) {
		found = found || e["symbol"] == "scip-go gomod golang.org/x/mod v0.43.0 `golang.org/x/mod/semver`/IsValid()."
	}
	if !found {
		t.Errorf("no external row for semver.IsValid")
	}
}

// vendor/modules.txt turns vendor mode on only when it is a regular file.
func TestVendorMarkerNotAFile(t *testing.T) {
	w := newWorld(t)
	w.recordingGo()
	root := w.simple("m", nil)
	if err := os.MkdirAll(filepath.Join(root, "vendor", "modules.txt"), 0o755); err != nil {
		t.Fatal(err)
	}
	out, code, stderr := w.index(w.caller(nil), root)
	if code != 0 || baseEntry(t, out).Status != "ok" {
		t.Fatalf("exit %d, base %+v: %s", code, baseEntry(t, out), stderr)
	}
	record := readRecord(t, w.gorec)
	if len(record) < 2 {
		t.Fatalf("record %+v", record)
	}
	for _, inv := range record[1:] {
		if inv.vars["GOFLAGS"] != "-buildvcs=false -mod=readonly" {
			t.Errorf("%v: GOFLAGS=%q", inv.args, inv.vars["GOFLAGS"])
		}
	}
}
