// Package calls reports which functions the compiler calls directly. It compiles the module's
// packages, reads the listing of the generated code, and keeps a call when the source has one on
// the same line of the same function, whose name the index binds to the function that is called.
package calls

import (
	"cmp"
	"context"
	"errors"
	"fmt"
	"io"
	"slices"
	"strings"

	"gosanja/adapters/go/internal/base"
	"gosanja/adapters/go/internal/contract"
)

// Codes of what the layer leaves out, for the file of the call.
const (
	indirectCall     = "indirect-call"
	calleeNotIndexed = "callee-not-indexed"
	uncorroborated   = "uncorroborated"
	initializer      = "package-initializer"
	notCompiled      = "build-failed"
)

// unreadable is the code of a layer whose listing does not say what a listing should.
const unreadable = "listing-unreadable"

// Input is what the layer reads and runs.
type Input struct {
	Root    string
	Go      string // the go command
	Outcome base.Outcome
	// Cache is a directory for the go command's build cache that outlives the run, if there is one.
	Cache  string
	Stderr io.Writer
}

// Layer compiles the packages without their tests and gives the calls in the order of the
// source, with the build that they were seen in.
func Layer(ctx context.Context, in Input) (contract.Entry, []contract.CallEvidence, []contract.BuildContext) {
	project, err := readProject(in.Root, in.Outcome)
	if err != nil {
		return failed(in, "sources-changed", err)
	}
	if len(project.packages) == 0 {
		return contract.OK(nil), nil, nil
	}
	sections, exported, err := compile(ctx, in, project)
	switch {
	case errors.Is(err, errListing):
		return failed(in, unreadable, err)
	case err != nil:
		return failed(in, notCompiled, err)
	}
	found := evidence{project: project, build: buildContext(in.Outcome), skipped: map[contract.Skipped]bool{}}
	if err := found.read(sections, exported); err != nil {
		return failed(in, unreadable, err)
	}
	skipped := make([]contract.Skipped, 0, len(found.skipped))
	for skip := range found.skipped {
		skipped = append(skipped, skip)
	}
	slices.SortFunc(skipped, func(a, b contract.Skipped) int {
		return cmp.Or(cmp.Compare(a.File, b.File), cmp.Compare(a.Code, b.Code))
	})
	return contract.OK(skipped), found.rows, []contract.BuildContext{found.build}
}

func failed(in Input, code string, err error) (contract.Entry, []contract.CallEvidence, []contract.BuildContext) {
	if in.Stderr != nil {
		fmt.Fprintf(in.Stderr, "calls layer: %s: %v\n", code, err)
	}
	return contract.Failed(code), nil, nil
}

func buildContext(outcome base.Outcome) contract.BuildContext {
	build := contract.BuildContext{
		ID: "packages", Target: outcome.Context.Target, Profile: "unoptimized", Features: outcome.Context.Features,
	}
	for _, tool := range outcome.Tools {
		if tool.Name == "go" {
			build.Toolchain = tool.Version
		}
	}
	return build
}

// function finds the function of the project that a symbol names in the code of a package.
// inProject also holds for a symbol of the project that no declaration has, such as that of a
// function literal.
func (p *project) function(in *pkg, symbol string) (declared *declaration, inProject bool) {
	path, name, ok := splitSymbol(symbol)
	if !ok {
		return nil, false
	}
	owner := p.paths[path]
	if path == "main" && in != nil && in.command {
		owner = in
	}
	if owner == nil {
		return nil, false
	}
	return owner.functions[withoutTypeArguments(name)], true
}

type evidence struct {
	project *project
	build   contract.BuildContext
	rows    []contract.CallEvidence
	skipped map[contract.Skipped]bool
}

func (e *evidence) skip(file, code string) {
	e.skipped[contract.Skipped{File: file, Code: code}] = true
}

// observed is a function that one instance of another one calls on a line. A package can hold the
// code of an instance that another package has too.
type observed struct {
	in       *pkg
	instance string
	at       place
	callee   *declaration
}

// read compares the listing of every package that compiled with the project.
func (e *evidence) read(sections []section, exported map[string]bool) error {
	listed := map[string]bool{}
	seenSites := map[*callSite]bool{}
	counts := map[observed]int{}
	written := map[observed][]*callSite{}
	for _, section := range sections {
		own := e.project.packages[section.importPath]
		if own == nil || !exported[own.importPath] {
			continue
		}
		switch {
		case section.text != "":
			return fmt.Errorf("%s: %.80q", own.importPath, section.text)
		case !section.complete:
			return fmt.Errorf("the listing of %s is cut off", own.importPath)
		case listed[own.importPath]:
			return fmt.Errorf("two listings of %s", own.importPath)
		}
		listed[own.importPath] = true
		if name := own.missing(section.functions); name != "" {
			return fmt.Errorf("%s has no code for %s", own.importPath, name)
		}
		for _, function := range section.functions {
			for _, call := range function.calls {
				if seen, sites := e.locate(own, function.symbol, call); len(sites) > 0 {
					counts[seen]++
					written[seen] = sites
					for _, site := range sites {
						seenSites[site] = true
					}
				}
			}
		}
	}
	for path, own := range e.project.packages {
		if !exported[path] {
			for _, file := range own.files {
				e.skip(file, notCompiled)
			}
		} else if !listed[path] {
			return fmt.Errorf("no listing of %s", path)
		}
	}
	e.record(counts, written)
	for at, sites := range e.project.calls {
		for _, site := range sites {
			// The runtime gets the function itself when there is nothing to pass to it.
			if site.started && !seenSites[site] && exported[site.caller.pkg.importPath] && e.project.declares(site.symbols) {
				e.skip(at.file, indirectCall)
			}
		}
	}
	return nil
}

// missing names a function that the compiler emits whatever the package does with it and that is
// not among those listed.
func (p *pkg) missing(functions []function) string {
	emitted := make(map[string]bool, len(functions))
	for _, function := range functions {
		if _, name, ok := splitSymbol(function.symbol); ok {
			emitted[name] = true
		}
	}
	first := ""
	for name, declared := range p.functions {
		if declared.listed && !emitted[name] && (first == "" || name < first) {
			first = name
		}
	}
	return first
}

// locate finds the written calls that an instruction can come from. Without one it records why.
func (e *evidence) locate(own *pkg, symbol string, call instruction) (observed, []*callSite) {
	at, ok := e.place(call.position)
	if !ok {
		return observed{}, nil // code that the compiler made, or that of another module
	}
	if call.target == "" {
		e.skip(at.file, indirectCall)
		return observed{}, nil
	}
	callee, _ := e.project.function(own, call.target)
	if callee == nil || callee.symbol == "" {
		e.skip(at.file, calleeNotIndexed)
		return observed{}, nil
	}
	path, name, _ := splitSymbol(symbol)
	if passesTypes(name) && withoutTypeArguments(name) == callee.name {
		return observed{}, nil
	}
	var sites []*callSite
	seen := observed{in: own, at: at, callee: callee}
	for _, site := range e.project.calls[at] {
		if site.caller.symbol == "" || !slices.Contains(site.symbols, callee.symbol) {
			continue
		}
		if instance, ok := site.caller.instance(own, path, name); ok {
			seen.instance = path + "." + instance
			sites = append(sites, site)
		}
	}
	switch {
	case len(sites) > 0:
	case initializes(name):
		e.skip(at.file, initializer)
	default:
		e.skip(at.file, uncorroborated)
	}
	return seen, sites
}

// instance gives the part of a listed function's name that is the declaration's, if the function
// is the declaration's or was taken out of it.
func (d *declaration) instance(own *pkg, path, name string) (string, bool) {
	if path != linkerPath(d.pkg.importPath) && (path != "main" || d.pkg != own || !own.command) {
		return "", false
	}
	if d.name != "init" {
		return instanceOf(name, d.name)
	}
	// A package can have several functions of this name, and the compiler numbers them.
	rest, ok := strings.CutPrefix(name, "init.")
	digits := len(rest) - len(strings.TrimLeft(rest, "0123456789"))
	if !ok || digits == 0 {
		return "", false
	}
	return instanceOf(name, "init."+rest[:digits])
}

func (e *evidence) place(position string) (place, bool) {
	for _, at := range places(position) {
		if file, ok := e.project.files[at.file]; ok {
			return place{file, at.line}, true
		}
	}
	return place{}, false
}

// record writes a row for each written call that the compiler kept. When it emitted fewer calls
// than the line has, it is not known which of them went, and the site has no column.
func (e *evidence) record(counts map[observed]int, written map[observed][]*callSite) {
	type call struct {
		caller, callee *declaration
		at             place
	}
	columns := map[call][]*callSite{}
	for seen, count := range counts {
		sites := written[seen]
		key := call{sites[0].caller, seen.callee, seen.at}
		switch {
		case count > len(sites):
			e.skip(seen.at.file, uncorroborated)
		case count == len(sites):
			columns[key] = sites
		case columns[key] == nil:
			columns[key] = nil
		}
	}
	for key, sites := range columns {
		row := func(col *uint32) {
			e.rows = append(e.rows, contract.CallEvidence{
				Caller: key.caller.anchor, Callee: key.callee.anchor, Mechanism: "static", Resolution: "direct",
				Site: contract.Site{File: key.at.file, Line: uint32(key.at.line - 1), Col: col}, Build: e.build.ID,
			})
		}
		if len(sites) == 0 {
			row(nil)
		}
		for _, site := range sites {
			row(&site.col)
		}
	}
	slices.SortFunc(e.rows, func(a, b contract.CallEvidence) int {
		return cmp.Or(cmp.Compare(a.Site.File, b.Site.File), cmp.Compare(a.Site.Line, b.Site.Line),
			compareColumn(a.Site.Col, b.Site.Col), compareAnchor(a.Caller, b.Caller), compareAnchor(a.Callee, b.Callee))
	})
}

func compareColumn(a, b *uint32) int {
	switch {
	case a == nil && b == nil:
		return 0
	case a == nil:
		return -1
	case b == nil:
		return 1
	}
	return cmp.Compare(*a, *b)
}

func compareAnchor(a, b contract.Anchor) int {
	return cmp.Or(cmp.Compare(a.File, b.File), cmp.Compare(a.Line, b.Line), cmp.Compare(a.Col, b.Col))
}
