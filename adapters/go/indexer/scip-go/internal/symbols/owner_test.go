package symbols

import (
	"go/ast"
	"go/importer"
	"go/parser"
	"go/token"
	"go/types"
	"testing"
)

func TestAFieldBelongsToTheTypeThatWritesIt(t *testing.T) {
	const real = "package p\n\ntype Real struct{ Size int }\n"
	for name, sources := range map[string][]string{
		"alone":           {real},
		"copied after":    {real + "\ntype Alike Real\n"},
		"copied before":   {"package p\n\ntype Alike Real\n\ntype Real struct{ Size int }\n"},
		"in a later file": {real, "package p\n\ntype Alike Real\n"},
		"in an earlier file": {
			"package p\n\ntype Alike Real\n",
			real,
		},
	} {
		t.Run(name, func(t *testing.T) {
			fset := token.NewFileSet()
			var files []*ast.File
			for _, source := range sources {
				file, err := parser.ParseFile(fset, "p.go", source, 0)
				if err != nil {
					t.Fatal(err)
				}
				files = append(files, file)
			}
			conf := types.Config{Importer: importer.Default()}
			pkg, err := conf.Check("p", fset, files, nil)
			if err != nil {
				t.Fatal(err)
			}
			field := pkg.Scope().Lookup("Real").Type().Underlying().(*types.Struct).Field(0)
			if owner := new(Composer).locateOwner(field); owner == nil || owner.Name() != "Real" {
				t.Errorf("the field belongs to %v", owner)
			}
		})
	}
}
