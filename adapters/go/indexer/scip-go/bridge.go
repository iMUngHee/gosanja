// Package scipgo writes SCIP from a module using the caller's Go build environment.
package scipgo

import (
	"context"
	"errors"
	"fmt"
	"os"

	"github.com/scip-code/scip-go/internal/config"
	"github.com/scip-code/scip-go/internal/index"
	"github.com/scip-code/scip/bindings/go/scip"
	"golang.org/x/tools/go/packages"
	"google.golang.org/protobuf/proto"
)

// Request describes the module to index and the staged index file to create.
type Request struct {
	Root, Output, ModulePath, GoVersion string
	ChildEnv                            []string
	// Load replaces packages.Load, when set. It gives the named packages syntax and type
	// information, and their dependencies types without either.
	Load func(*packages.Config, ...string) ([]*packages.Package, error)
}

// Version reports the version of the embedded scip-go.
func Version() string {
	return index.ScipGoVersion
}

// Write creates an index from the Go packages at the request's root. The caller
// owns the output directory and decides whether to publish the staged file.
func Write(ctx context.Context, req Request) (err error) {
	file, err := os.Create(req.Output)
	if err != nil {
		return err
	}
	defer func() { err = errors.Join(err, file.Close()) }()

	return index.Index(func(msg proto.Message) error {
		record := &scip.Index{}
		switch value := msg.(type) {
		case *scip.Metadata:
			record.Metadata = value
		case *scip.Document:
			record.Documents = []*scip.Document{value}
		case *scip.SymbolInformation:
			record.ExternalSymbols = []*scip.SymbolInformation{value}
		default:
			return fmt.Errorf("unexpected SCIP record %T", value)
		}
		wire, err := proto.Marshal(record)
		if err != nil {
			return err
		}
		_, err = file.Write(wire)
		return err
	}, config.IndexOpts{
		Context:          ctx,
		ChildEnv:         req.ChildEnv,
		Load:             req.Load,
		ModuleRoot:       req.Root,
		ModulePath:       req.ModulePath,
		ModuleVersion:    "v0.0.0",
		GoStdlibVersion:  "go" + req.GoVersion,
		IsIndexingStdlib: req.ModulePath == "std",
		PackagePatterns:  []string{"./..."},
	})
}
