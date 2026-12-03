package scipgo

import (
	"net/url"
	"os"
	"path/filepath"
	"slices"
	"testing"

	"github.com/scip-code/scip/bindings/go/scip"
	"google.golang.org/protobuf/proto"
)

func TestConcurrentIndex(t *testing.T) {
	t.Setenv("GOPACKAGESDRIVER", filepath.Join(t.TempDir(), "missing-driver"))

	for _, name := range []string{"alpha", "beta"} {
		t.Run(name, func(t *testing.T) {
			t.Parallel()
			root, home := t.TempDir(), t.TempDir()
			module := "example.com/" + name
			source := name + ".go"
			if err := os.WriteFile(filepath.Join(root, "go.mod"), []byte("module "+module+"\n\ngo 1.26\n"), 0o600); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(filepath.Join(root, source), []byte("package "+name+"\n\nfunc Mark() {}\n"), 0o600); err != nil {
				t.Fatal(err)
			}
			output := filepath.Join(home, "index.scip")
			child := []string{
				"PATH=" + os.Getenv("PATH"), "HOME=" + home, "GOCACHE=" + filepath.Join(home, "cache"),
				"CGO_ENABLED=0", "GOPACKAGESDRIVER=off", "GOPROXY=off", "GOSUMDB=off",
				"GOENV=off", "GOTOOLCHAIN=local", "GOWORK=off", "GOTELEMETRY=off",
			}
			if err := Write(t.Context(), Request{Root: root, Output: output, ModulePath: module, GoVersion: "1.26", ChildEnv: child}); err != nil {
				t.Fatal(err)
			}
			wire, err := os.ReadFile(output)
			if err != nil {
				t.Fatal(err)
			}
			var idx scip.Index
			if err := proto.Unmarshal(wire, &idx); err != nil {
				t.Fatal(err)
			}
			wantRoot := (&url.URL{Scheme: "file", Path: root}).String()
			if got := idx.GetMetadata().GetProjectRoot(); got != wantRoot {
				t.Fatalf("project root = %q, want %q", got, wantRoot)
			}
			if tool := idx.GetMetadata().GetToolInfo(); tool.GetName() != "scip-go" || tool.GetVersion() != Version() || len(tool.GetArguments()) != 0 {
				t.Errorf("index metadata tool = %v", tool)
			}
			if len(idx.Documents) != 1 || idx.Documents[0].RelativePath != source {
				t.Fatalf("documents = %v, want one document for %s", idx.Documents, source)
			}
			wantSymbol := "scip-go gomod " + module + " v0.0.0 " + "`" + module + "`/Mark()."
			if !slices.ContainsFunc(idx.Documents[0].Symbols, func(symbol *scip.SymbolInformation) bool {
				return symbol.Symbol == wantSymbol
			}) {
				t.Errorf("missing symbol %s in %v", wantSymbol, idx.Documents[0].Symbols)
			}
		})
	}
}
