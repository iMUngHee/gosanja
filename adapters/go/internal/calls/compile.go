package calls

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os/exec"
	"slices"
)

// compile runs the go command and gives the listing of each package and the packages that
// compiled. Without optimization and inlining, a call stays where it is written. Test packages
// are left out: a package that a test depends on is compiled again for each such test.
func compile(ctx context.Context, in Input, project *project) ([]section, map[string]bool, error) {
	cmd := exec.CommandContext(ctx, in.Go, "list", "-e", "-export", "-json=ImportPath,Export", "-pgo=off",
		"-gcflags=./...=-S -N -l", "./...")
	cmd.Dir, cmd.Env = in.Root, slices.Clone(in.Outcome.Env)
	if in.Cache != "" {
		cmd.Env = append(cmd.Env, "GOCACHE="+in.Cache)
	}
	var stdout bytes.Buffer
	cmd.Stdout = &stdout
	stderr, err := cmd.StderrPipe()
	if err != nil {
		return nil, nil, err
	}
	if err := cmd.Start(); err != nil {
		return nil, nil, err
	}
	sections, err := readListing(stderr, func(importPath, symbol string) (declared, inProject bool) {
		function, inProject := project.function(project.packages[importPath], symbol)
		return function != nil, inProject
	})
	// The command and its compilers end only when somebody reads what they print.
	_, _ = io.Copy(io.Discard, stderr)
	if err := cmd.Wait(); err != nil {
		return nil, nil, fmt.Errorf("go list -export: %w", err)
	}
	if err != nil {
		return nil, nil, err
	}
	exported := map[string]bool{}
	for dec := json.NewDecoder(&stdout); ; {
		var listed struct{ ImportPath, Export string }
		if err := dec.Decode(&listed); errors.Is(err, io.EOF) {
			return sections, exported, nil
		} else if err != nil {
			return nil, nil, fmt.Errorf("go list -export output: %w", err)
		}
		exported[listed.ImportPath] = listed.Export != ""
	}
}
