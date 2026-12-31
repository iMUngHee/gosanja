// Package base makes the base layer: the preconditions in their order, the inventory of the
// build context, the scip-go run, and the checks that an exit status of 0 is not trusted for.
package base

import (
	"context"
	"errors"
	"fmt"
	"io"

	scipgo "github.com/scip-code/scip-go"
	"gosanja/adapters/go/internal/contract"
	"gosanja/adapters/go/internal/env"
	"gosanja/adapters/go/internal/scipindex"
)

// Config is what a run of the base layer is given.
type Config struct {
	Root   string // resolved
	Out    string // resolved
	GOOS   string // the adapter's own platform
	Target string // the platform to show, as <GOOS>-<GOARCH>; empty for the go command's own
	Tags   []string
	Caller env.Caller
	Stderr io.Writer
}

// Outcome is the base layer's result and what the later layers read.
type Outcome struct {
	Entry     contract.Entry
	Tools     []contract.Tool
	Context   *contract.Context // the build the layers show, once it is known
	Env       []string
	Inventory *Inventory
	Reads     map[string]Read // module files of project packages, by relative path
	Documents map[string]bool
	Index     *scipindex.Index // the decoded index, when the base layer read one
}

// Failed reports whether the base layer failed.
func (o Outcome) Failed() bool { return o.Entry.Status != "ok" }

type failure struct {
	code, detail string
}

func (f *failure) Error() string { return f.code + ": " + f.detail }

func fail(code, format string, args ...any) *failure {
	return &failure{code: code, detail: fmt.Sprintf(format, args...)}
}

// Indexer writes a SCIP index to the staged path.
type Indexer func(context.Context, scipgo.Request) error

// Run makes the base layer. A precondition that fails ends the run with its code; the tool's
// output goes to standard error after a line naming the code. An error is returned only when
// the adapter cannot do its own work, such as writing under its output directory.
func Run(ctx context.Context, cfg Config, writeIndex Indexer) (Outcome, error) {
	var out Outcome
	err := run(ctx, cfg, &out, writeIndex)
	var f *failure
	if errors.As(err, &f) {
		fmt.Fprintln(cfg.Stderr, f.code)
		if f.detail != "" {
			fmt.Fprintln(cfg.Stderr, f.detail)
		}
		out.Entry = contract.Failed(f.code)
		return out, nil
	}
	return out, err
}
