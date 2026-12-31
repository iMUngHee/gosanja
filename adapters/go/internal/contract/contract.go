// Package contract holds the adapter contract's types (spec/adapter-contract.md, version 0.9)
// as this adapter writes them. Field order follows the specification, and the tests check every
// written file against spec/schema.
package contract

import (
	"fmt"
	"regexp"
	"strings"
)

// Version is the adapter contract version the adapter speaks.
const Version = "0.9"

// Layer names of the contract.
const (
	Base   = "base"
	Syntax = "syntax"
	Calls  = "calls"
	Build  = "build"
)

// Manifest is what `describe` prints.
type Manifest struct {
	Contract         string        `json:"contract"`
	Name             string        `json:"name"`
	Version          string        `json:"version"`
	Languages        []string      `json:"languages"`
	PositionEncoding string        `json:"position_encoding"`
	Layers           []string      `json:"layers"`
	Requires         []Requirement `json:"requires,omitempty"`
	Markers          []string      `json:"markers,omitempty"`
	Selects          []string      `json:"selects,omitempty"`
}

// Requirement is an external tool the adapter needs at run time.
type Requirement struct {
	Tool    string `json:"tool"`
	Version string `json:"version,omitempty"`
}

// Result is result.json. encoding/json writes the keys of Layers in sorted order.
type Result struct {
	Contract string           `json:"contract"`
	Layers   map[string]Entry `json:"layers"`
	Context  *Context         `json:"context,omitempty"`
	Builds   []BuildContext   `json:"builds,omitempty"`
	Tools    []Tool           `json:"tools,omitempty"`
}

// Context is the build whose files the layers show.
type Context struct {
	Target   string   `json:"target"`
	Features []string `json:"features,omitempty"` // sorted, each once
}

// BuildContext is a build in which calls were seen.
type BuildContext struct {
	ID        string   `json:"id"`
	Toolchain string   `json:"toolchain,omitempty"`
	Target    string   `json:"target,omitempty"`
	Profile   string   `json:"profile,omitempty"`
	Features  []string `json:"features,omitempty"`
}

var (
	targetName  = regexp.MustCompile(`^[A-Za-z0-9][A-Za-z0-9._-]*$`)
	featureName = regexp.MustCompile(`^_?[A-Za-z0-9][A-Za-z0-9_.+/-]*$`)
)

// ParseTarget reads the value of `--target`.
func ParseTarget(name string) (string, error) {
	if !targetName.MatchString(name) {
		return "", fmt.Errorf("invalid --target %q", name)
	}
	return name, nil
}

// ParseFeatures reads a `--features` list: names separated by commas, sorted, each once.
func ParseFeatures(list string) ([]string, error) {
	names := strings.Split(list, ",")
	for i, name := range names {
		if !featureName.MatchString(name) {
			return nil, fmt.Errorf("invalid feature %q in --features %q", name, list)
		}
		if i > 0 && names[i-1] >= name {
			return nil, fmt.Errorf("--features %q is not sorted with each name once", list)
		}
	}
	return names, nil
}

// Entry is the result of one layer.
type Entry struct {
	Status      string       `json:"status"`
	Diagnostics []Diagnostic `json:"diagnostics,omitempty"`
	Skipped     []Skipped    `json:"skipped,omitempty"`
	Merged      []string     `json:"merged,omitempty"` // global SCIP symbols, in a successful base entry only
}

// Diagnostic names a kind of problem. The adapter writes the code alone, so that a failed
// result is as repeatable as a successful one.
type Diagnostic struct {
	Code string `json:"code"`
}

// Skipped is a file a layer was meant to cover and could not process, in whole or in part.
type Skipped struct {
	File string `json:"file"`
	Code string `json:"code"`
}

// Tool is a tool that was run, with the version it reported.
type Tool struct {
	Name    string `json:"name"`
	Version string `json:"version"`
}

// OK is a successful entry with the files it skipped.
func OK(skipped []Skipped) Entry { return Entry{Status: "ok", Skipped: skipped} }

// Failed is a failed entry with one diagnostic code.
func Failed(code string) Entry {
	return Entry{Status: "failed", Diagnostics: []Diagnostic{{Code: code}}}
}

// Request is the set of layers a run is asked for; it always holds the base layer.
type Request struct {
	Syntax bool
	Calls  bool
	Build  bool
}

// ParseRequest reads a `--layers` list: layer names separated by commas, each at most once,
// with no space and no empty element, `base` among them, and only layers in offered.
func ParseRequest(list string, offered []string) (Request, error) {
	var request Request
	seen := map[string]bool{}
	for _, name := range strings.Split(list, ",") {
		known := false
		for _, o := range offered {
			known = known || o == name
		}
		if !known {
			return Request{}, fmt.Errorf("unknown layer %q in --layers %q", name, list)
		}
		if seen[name] {
			return Request{}, fmt.Errorf("duplicate layer %q in --layers %q", name, list)
		}
		seen[name] = true
		switch name {
		case Syntax:
			request.Syntax = true
		case Calls:
			request.Calls = true
		case Build:
			request.Build = true
		}
	}
	if !seen[Base] {
		return Request{}, fmt.Errorf("--layers %q must include %q", list, Base)
	}
	return request, nil
}

// SyntaxFact is one row of syntax.jsonl.
type SyntaxFact struct {
	Anchor     Anchor        `json:"anchor"`
	Attributes []string      `json:"attributes,omitempty"`
	Outline    []OutlineNode `json:"outline,omitempty"`
}

// CallEvidence is one row of calls.jsonl.
type CallEvidence struct {
	Caller     Anchor `json:"caller"`
	Callee     Anchor `json:"callee"`
	Mechanism  string `json:"mechanism"`
	Resolution string `json:"resolution"`
	Site       Site   `json:"site"`
	Build      string `json:"build"`
}

// Site is where a call was seen, zero-based, without a column when only the line is known.
type Site struct {
	File string  `json:"file"`
	Line uint32  `json:"line"`
	Col  *uint32 `json:"col,omitempty"`
}

// Anchor points at a definition by the position of its name token, zero-based, the column in
// UTF-8 bytes. The column is always written, 0 included.
type Anchor struct {
	File string `json:"file"`
	Line uint32 `json:"line"`
	Col  uint32 `json:"col"`
}

// Range is [startLine, startCol, endLine, endCol], zero-based, end exclusive.
type Range [4]uint32

// OutlineNode is one node of a control-flow outline.
type OutlineNode struct {
	K        string        `json:"k"`
	Detail   string        `json:"detail,omitempty"`
	Range    Range         `json:"range"`
	Target   *Range        `json:"target,omitempty"`
	Callee   *Range        `json:"callee,omitempty"`
	Name     *Range        `json:"name,omitempty"`
	Children []OutlineNode `json:"children,omitempty"`
}
