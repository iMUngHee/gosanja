package main

import (
	"bytes"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
)

func TestEnvironmentTelemetry(t *testing.T) {
	for _, which := range []string{"config directory", "telemetry directory"} {
		t.Run(which, func(t *testing.T) {
			w := newWorld(t)
			root := w.flow("go-flow")
			into := filepath.Join(root, "inside")
			if err := os.Mkdir(into, 0o755); err != nil {
				t.Fatal(err)
			}
			config := filepath.Join(w.dir, "config")
			if which == "config directory" {
				link(t, into, config)
			} else {
				link(t, into, filepath.Join(config, "go", "telemetry", "local"))
			}
			out, code, stderr := w.index(w.caller(map[string]string{"XDG_CONFIG_HOME": config}), root)
			if code != 0 || baseEntry(t, out).Status != "ok" {
				t.Fatalf("exit %d: %s", code, stderr)
			}
			if entries, _ := os.ReadDir(into); len(entries) != 0 {
				t.Errorf("%d files appeared in the root", len(entries))
			}
			checkTelemetryOff(t, out)
		})
	}
}

// checkTelemetryOff checks that the adapter's Go processes kept telemetry off: the mode file
// it wrote, no counters or upload directory in the configuration directory they see, and, on
// Linux, no process left that runs with it. That directory is os.UserConfigDir's for the
// children's environment: XDG_CONFIG_HOME, or on Darwin the home's Library.
func checkTelemetryOff(t *testing.T, out string) {
	t.Helper()
	config := filepath.Join(out, "work", "config")
	if runtime.GOOS == "darwin" {
		config = filepath.Join(out, "work", "home", "Library", "Application Support")
	}
	telemetry := filepath.Join(config, "go", "telemetry")
	if mode, err := os.ReadFile(filepath.Join(telemetry, "mode")); err != nil || strings.TrimSpace(string(mode)) != "off" {
		t.Errorf("telemetry mode %q: %v", mode, err)
	}
	for _, dir := range []string{"local", "upload"} {
		if _, err := os.Lstat(filepath.Join(telemetry, dir)); err == nil {
			t.Errorf("telemetry wrote %s under %s", dir, config)
		}
	}
	if runtime.GOOS != "linux" {
		return
	}
	if pids := lingering(t, "XDG_CONFIG_HOME="+filepath.Join(out, "work", "config")); len(pids) != 0 {
		t.Errorf("processes still run with the adapter's configuration directory: %v", pids)
	}
}

// lingering lists the processes of this user whose environment holds the variable, as /proc
// shows them; it is called on Linux only.
func lingering(t *testing.T, variable string) []string {
	t.Helper()
	entries, err := os.ReadDir("/proc")
	if err != nil {
		t.Fatalf("this check reads /proc: %v", err)
	}
	var pids []string
	for _, e := range entries {
		environ, err := os.ReadFile(filepath.Join("/proc", e.Name(), "environ"))
		if err != nil {
			continue
		}
		for _, v := range bytes.Split(environ, []byte{0}) {
			if string(v) == variable {
				pids = append(pids, e.Name())
			}
		}
	}
	return pids
}
