package load

import (
	"go/types"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"golang.org/x/tools/go/packages"
)

// wanted is what the embedded indexer asks for.
const wanted = packages.NeedExportFile | packages.NeedImports | packages.NeedSyntax |
	packages.NeedTypes | packages.NeedTypesInfo | packages.NeedModule | packages.NeedName

// module writes the files of a module example.com/m, whose dependency example.com/dep is the
// directory dep beside it, and returns the configuration to load it with. The go command
// touches the returned file when it compiles a package.
func module(t *testing.T, files map[string]string) (*packages.Config, string) {
	t.Helper()
	dir := t.TempDir()
	compiled := filepath.Join(dir, "compiled")
	files["tool"] = "#!/bin/sh\ncase \"$*\" in *-V=full*) ;; *) : >'" + compiled + "' ;; esac\nexec \"$@\"\n"
	files["m/go.mod"] = "module example.com/m\n\ngo 1.26\n\nrequire example.com/dep v0.0.0\n\nreplace example.com/dep => ../dep\n"
	files["dep/go.mod"] = "module example.com/dep\n\ngo 1.26\n"
	for name, text := range files {
		path := filepath.Join(dir, name)
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte(text), 0o755); err != nil {
			t.Fatal(err)
		}
	}
	return &packages.Config{
		Context: t.Context(), Dir: filepath.Join(dir, "m"), Tests: true, Mode: wanted,
		Env: []string{
			"PATH=" + os.Getenv("PATH"), "HOME=" + dir, "GOCACHE=" + filepath.Join(dir, "cache"),
			"CGO_ENABLED=0", "GOENV=off", "GOPROXY=off", "GOSUMDB=off", "GOTOOLCHAIN=local",
			"GOWORK=off", "GOTELEMETRY=off", "GOPACKAGESDRIVER=off",
			"GOFLAGS=-mod=mod -toolexec=" + filepath.Join(dir, "tool"),
		},
	}, compiled
}

func exists(t *testing.T, path string) bool {
	t.Helper()
	_, err := os.Stat(path)
	if err != nil && !os.IsNotExist(err) {
		t.Fatal(err)
	}
	return err == nil
}

func find(t *testing.T, pkgs []*packages.Package, id string) *packages.Package {
	t.Helper()
	i := slices.IndexFunc(pkgs, func(pkg *packages.Package) bool { return pkg.ID == id })
	if i < 0 {
		t.Fatalf("no package %s in %v", id, pkgs)
	}
	return pkgs[i]
}

var library = map[string]string{
	"dep/api/api.go": "package api\n\nimport \"example.com/dep/shown\"\nimport \"example.com/dep/used\"\n\n" +
		"func Open() *shown.File { used.Touch(used.Inner{}); return nil }\n",
	"dep/shown/shown.go": "package shown\n\ntype File struct{ Mode Mode }\n\ntype Mode int\n\ntype Unseen struct{}\n",
	"dep/used/used.go":   "package used\n\ntype Inner struct{}\n\nfunc Touch(Inner) {}\n",
	"m/m.go": "package m\n\nimport \"net/http\"\nimport \"example.com/dep/api\"\n\n" +
		"type T struct{}\n\nfunc (T) ServeHTTP(http.ResponseWriter, *http.Request) {}\n\nvar Mode = api.Open().Mode\n",
	"m/m_test.go": "package m\n\nvar again = T{}\n",
}

func TestPackagesTypesDependenciesWithoutCompiling(t *testing.T) {
	cfg, compiled := module(t, library)
	pkgs, err := Packages(cfg, "./...")
	if err != nil {
		t.Fatal(err)
	}
	if exists(t, compiled) {
		t.Error("the go command compiled a package")
	}
	m := find(t, pkgs, "example.com/m")
	if len(m.Errors) != 0 || m.IllTyped || len(m.Syntax) != 1 {
		t.Errorf("errors %v, ill typed %t, %d files", m.Errors, m.IllTyped, len(m.Syntax))
	}
	if got := m.Types.Scope().Lookup("Mode").Type().String(); got != "example.com/dep/shown.Mode" {
		t.Errorf("Mode has type %s", got)
	}
	handler := m.Imports["net/http"].Types.Scope().Lookup("Handler").Type().Underlying().(*types.Interface)
	if !types.Implements(m.Types.Scope().Lookup("T").Type(), handler) {
		t.Error("T does not implement http.Handler")
	}
	if dep := m.Imports["net/http"]; dep.Syntax != nil || dep.TypesInfo != nil {
		t.Error("a dependency kept its syntax")
	}
}

func TestPackagesGivesADefinitionOnePositionInEveryVariant(t *testing.T) {
	cfg, _ := module(t, library)
	pkgs, err := Packages(cfg, "./...")
	if err != nil {
		t.Fatal(err)
	}
	plain := find(t, pkgs, "example.com/m").Types.Scope().Lookup("T")
	tested := find(t, pkgs, "example.com/m [example.com/m.test]").Types.Scope().Lookup("T")
	if plain == tested || plain.Pos() != tested.Pos() {
		t.Errorf("positions %v and %v", plain.Pos(), tested.Pos())
	}
}

func TestPackagesShowsTheTypesADirectImportLeadsTo(t *testing.T) {
	cfg, _ := module(t, library)
	pkgs, err := Packages(cfg, "./...")
	if err != nil {
		t.Fatal(err)
	}
	names := map[string][]string{}
	packages.Visit(pkgs, nil, func(pkg *packages.Package) {
		if pkg.Types != nil && strings.HasPrefix(pkg.PkgPath, "example.com/dep/") {
			names[pkg.Name] = pkg.Types.Scope().Names()
		}
	})
	for name, want := range map[string][]string{"api": {"Open"}, "shown": {"File", "Mode"}, "used": nil} {
		if !slices.Equal(names[name], want) {
			t.Errorf("%s shows %v, want %v", name, names[name], want)
		}
	}
}

func TestPackagesReportsTheErrorsOfTheProject(t *testing.T) {
	files := map[string]string{
		"m/typed.go":        "package m\n\nfunc f() { undefined() }\n",
		"m/broken/a.go":     "package broken\n\nfunc {\n",
		"m/embedded/a.go":   "package embedded\n\nimport _ \"embed\"\n\n//go:embed nothing.txt\nvar text string\n",
		"m/other/a.go":      "package other\n\nimport \"example.com/m/broken\"\n\nvar _ = broken.X\n",
		"m/above/a.go":      "package above\n\nimport \"example.com/m/embedded\"\n\nvar _ = embedded.X\n",
		"dep/unused/any.go": "package unused\n",
	}
	cfg, compiled := module(t, files)
	pkgs, err := Packages(cfg, "./...")
	if err != nil {
		t.Fatal(err)
	}
	if exists(t, compiled) {
		t.Error("an error of the project made the go command compile")
	}
	for id, want := range map[string]struct {
		kind packages.ErrorKind
		text string
	}{
		"example.com/m":          {packages.TypeError, "undefined: undefined"},
		"example.com/m/broken":   {packages.ParseError, "expected 'IDENT', found '{'"},
		"example.com/m/embedded": {packages.ListError, "pattern nothing.txt: no matching files found"},
		"example.com/m/other":    {packages.TypeError, "undefined: broken.X"},
		"example.com/m/above":    {packages.TypeError, "undefined: embedded.X"},
	} {
		pkg := find(t, pkgs, id)
		if len(pkg.Syntax) != 1 {
			t.Errorf("%s has %d files", id, len(pkg.Syntax))
		}
		if !slices.ContainsFunc(pkg.Errors, func(e packages.Error) bool {
			return e.Kind == want.kind && strings.Contains(e.Msg, want.text)
		}) {
			t.Errorf("%s has the errors %v, want %q", id, pkg.Errors, want.text)
		}
		if typed := len(pkg.TypeErrors) != 0; typed != (want.kind == packages.TypeError) {
			t.Errorf("%s has %d type errors", id, len(pkg.TypeErrors))
		}
	}
}

func TestPackagesLeavesADependencyItCannotReadToTheGoCommand(t *testing.T) {
	cfg, compiled := module(t, map[string]string{
		"dep/odd/odd.go":   "package odd\n\nvar Broken int = \"text\"\n",
		"dep/fine/fine.go": "package fine\n\ntype T struct{}\n",
		"m/m.go":           "package m\n\nimport \"example.com/dep/fine\"\nimport \"example.com/dep/odd\"\n\nvar T fine.T\nvar B = odd.Broken\n",
	})
	pkgs, err := Packages(cfg, "./...")
	if err != nil {
		t.Fatal(err)
	}
	if !exists(t, compiled) {
		t.Error("the go command compiled nothing")
	}
	m := find(t, pkgs, "example.com/m")
	if got := m.Types.Scope().Lookup("T").Type().String(); got != "example.com/dep/fine.T" || len(m.Syntax) != 1 || m.TypesInfo == nil {
		t.Errorf("T has type %s, %d files", got, len(m.Syntax))
	}
}

func TestPackagesLoadsAnImportCycleAsTheGoCommandDoes(t *testing.T) {
	cfg, _ := module(t, map[string]string{
		"m/a/a.go":         "package a\n\nimport \"example.com/m/b\"\n\nvar A = b.B\n",
		"m/b/b.go":         "package b\n\nimport \"example.com/m/a\"\n\nvar B = 1\n\nvar C = a.A\n",
		"m/apart/apart.go": "package apart\n\nvar D = 1\n",
	})
	pkgs, err := Packages(cfg, "./...")
	if err != nil {
		t.Fatal(err)
	}
	want, err := packages.Load(cfg, "./...")
	if err != nil {
		t.Fatal(err)
	}
	for _, id := range []string{"example.com/m/a", "example.com/m/b", "example.com/m/apart"} {
		got, want := find(t, pkgs, id), find(t, want, id)
		if len(want.Syntax) != 1 || len(got.Syntax) != 1 || got.TypesInfo == nil {
			t.Errorf("%s has %d files, want %d", id, len(got.Syntax), len(want.Syntax))
		}
		if !slices.EqualFunc(got.Errors, want.Errors, func(a, b packages.Error) bool {
			return a.Kind == b.Kind && a.Pos == b.Pos
		}) {
			t.Errorf("%s has the errors %v, want %v", id, got.Errors, want.Errors)
		}
	}
}
