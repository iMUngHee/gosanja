package calls

import (
	"bufio"
	"bytes"
	"errors"
	"fmt"
	"io"
	"slices"
	"strconv"
	"strings"
)

// section is what the compiler listed for one package.
type section struct {
	importPath string
	functions  []function
	// complete says that the listing goes on to the package's data, which stands behind all of
	// its functions. Every package has some.
	complete bool
	// text is the first line before the data that belongs to no listing, such as a compile error.
	text string
}

// function is one emitted function with its calls through a register and to the project.
type function struct {
	symbol string
	calls  []instruction
}

// instruction is a call as the compiler emitted it. Its target is empty for a call through a
// register, and its position is as the compiler wrote it.
type instruction struct {
	position string
	target   string
}

// errListing reports a text that is not the listing the reader knows.
var errListing = errors.New("the compiler's listing has an unknown form")

// readListing reads the output of the go command for packages compiled with -S. The format has
// no specification, so everything that decides about a call is checked: each line has a known
// form, and a function calls the declared functions for which the linker is to fill in an address.
func readListing(r io.Reader, names recognizer) ([]section, error) {
	lines := bufio.NewReaderSize(r, 1<<20)
	l := listing{names: names}
	for number := 1; ; number++ {
		line, err := readLine(lines)
		if err == io.EOF {
			break
		}
		if err != nil {
			return nil, err
		}
		if err := l.line(line); err != nil {
			return nil, fmt.Errorf("%w: line %d: %v", errListing, number, err)
		}
	}
	if err := l.endFunction(); err != nil {
		return nil, fmt.Errorf("%w: at its end: %v", errListing, err)
	}
	return l.sections, nil
}

// recognizer says whether a symbol in the code of a package is that of a function that the
// project declares, and whether it belongs to the project at all.
type recognizer func(importPath, symbol string) (declared, inProject bool)

// readLine gives the next line without its end. A last line that has none was cut off.
func readLine(r *bufio.Reader) ([]byte, error) {
	line, err := r.ReadSlice('\n')
	if err == nil {
		return line[:len(line)-1], nil
	}
	whole := bytes.Clone(line)
	for err == bufio.ErrBufferFull {
		line, err = r.ReadSlice('\n')
		whole = append(whole, line...)
	}
	switch {
	case err == nil:
		return whole[:len(whole)-1], nil
	case err == io.EOF && len(whole) > 0:
		return nil, fmt.Errorf("%w: its last line is cut off", errListing)
	}
	return nil, err
}

type listing struct {
	names    recognizer
	sections []section
	// inFunction says that the lines belong to the last function of the last section.
	inFunction bool
	// linked counts, for each declared function, the addresses that the linker fills in less
	// the instructions that take them.
	linked map[string]int
	// unnamed counts the jumps that take one of these addresses and do not name the function.
	unnamed int
}

func (l *listing) line(line []byte) error {
	if len(line) > 0 && line[0] == '\t' {
		switch last := len(l.sections) - 1; {
		case l.inFunction:
			return l.detail(line[1:])
		case last >= 0 && l.sections[last].complete:
			return nil
		}
	}
	if err := l.endFunction(); err != nil {
		return err
	}
	if path, ok := bytes.CutPrefix(line, []byte("# ")); ok {
		l.sections = append(l.sections, section{importPath: string(path)})
		return nil
	}
	name, isFunction, isSymbol := symbolHead(line)
	if len(l.sections) == 0 {
		if isSymbol {
			return errors.New("a symbol before the first package")
		}
		return nil // a message of the go command
	}
	s := &l.sections[len(l.sections)-1]
	switch {
	case s.complete:
		// The name of a data symbol can hold a struct tag as it is written, over several lines
		// and with any text, so nothing behind the first one counts as code.
		if isFunction {
			return fmt.Errorf("the function %.80q behind the data", name)
		}
	case isFunction:
		l.inFunction = true
		s.functions = append(s.functions, function{symbol: string(name)})
	case isSymbol:
		s.complete = true
	case s.text == "":
		s.text = string(line)
	}
	return nil
}

func (l *listing) endFunction() error {
	left := 0
	for symbol, count := range l.linked {
		if count < 0 {
			return fmt.Errorf("%d calls of %s without an address", -count, symbol)
		}
		left += count
	}
	if left > l.unnamed {
		return fmt.Errorf("%d addresses of functions without a call", left-l.unnamed)
	}
	l.linked, l.unnamed, l.inFunction = nil, 0, false
	return nil
}

// symbolHead reads `<name> STEXT … size=…`, or the head of a symbol with data. A name can hold
// text of any kind, as that of a function at a struct type with tags does, and what follows the
// kind of the symbol is in lower case.
func symbolHead(line []byte) (name []byte, function, ok bool) {
	size := bytes.LastIndex(line, []byte(" size="))
	if size < 0 {
		return nil, false, false
	}
	head := line[:size]
	for end := len(head); ; {
		start := bytes.LastIndexByte(head[:end], ' ')
		if start < 0 {
			return nil, false, false
		}
		if kind := head[start+1 : end]; len(kind) > 3 && kind[0] == 'S' && allUpper(kind) {
			return line[:start], bytes.HasPrefix(kind, []byte("STEXT")), true
		}
		end = start
	}
}

func allUpper(word []byte) bool {
	for _, c := range word {
		if (c < 'A' || c > 'Z') && (c < '0' || c > '9') {
			return false
		}
	}
	return true
}

// detail reads a line of a function: an instruction, bytes of its code or an address that the
// linker fills in.
func (l *listing) detail(line []byte) error {
	if reloc, ok := bytes.CutPrefix(line, []byte("rel ")); ok {
		return l.relocation(reloc)
	}
	offset, rest, ok := bytes.Cut(line, []byte(" "))
	if !ok || !bytes.HasPrefix(offset, []byte("0x")) {
		return fmt.Errorf("%.80q in a function", line)
	}
	count, rest, _ := bytes.Cut(rest, []byte(" "))
	if len(count) < 5 {
		return nil // two digits for each byte of the code
	}
	position, rest, ok := bytes.Cut(rest, []byte(")\t"))
	if !ok || !bytes.HasPrefix(position, []byte("(")) {
		return fmt.Errorf("%.80q has no position", line)
	}
	operation, operand, _ := bytes.Cut(rest, []byte("\t"))
	kind, target := branch(string(operation), operand)
	switch kind {
	case none:
		return nil
	case unnamedJump:
		l.unnamed++
		return nil
	}
	symbol := string(target)
	s := &l.sections[len(l.sections)-1]
	declared, inProject := false, false
	if symbol != "" {
		declared, inProject = l.names(s.importPath, symbol)
	}
	if declared {
		l.count(symbol, -1)
	}
	if kind == call && (inProject || symbol == "") {
		f := &s.functions[len(s.functions)-1]
		f.calls = append(f.calls, instruction{position: string(position[1:]), target: symbol})
	}
	return nil
}

type branchKind int

const (
	none branchKind = iota
	call
	jump // to another function, as a wrapper can end with
	unnamedJump
)

// branch reads an instruction that passes control. The names are those of Go's assembler for the
// platforms that Go supports. The target is empty when a register holds it.
func branch(operation string, operand []byte) (branchKind, []byte) {
	kind := call
	switch operation {
	case "CALL", "Call", "CALLNORESUME":
	case "CallIndirect", "BCL": // WebAssembly, and a call through the link register on ppc64
		return call, nil
	case "JMP":
		kind = jump
	case "JAL", "JALR": // RISC-V names the register for the return address, X0 for none
		link, target, _ := bytes.Cut(operand, []byte(", "))
		if string(operand) == "X0" {
			return unnamedJump, nil
		}
		operand = target
		if string(link) == "X0" {
			kind = jump
		}
	default:
		return none, nil
	}
	target, direct := bytes.CutSuffix(operand, []byte("(SB)"))
	if !direct {
		target = nil
	}
	return kind, target
}

func (l *listing) count(symbol string, by int) {
	if l.linked == nil {
		l.linked = map[string]int{}
	}
	l.linked[symbol] += by
}

// relocation reads `<offset>+<size> t=<type> <symbol>+<addend>`.
func (l *listing) relocation(line []byte) error {
	_, rest, ok := bytes.Cut(line, []byte(" t="))
	kind, symbol, ok2 := bytes.Cut(rest, []byte(" "))
	if !ok || !ok2 {
		return fmt.Errorf("%.80q is no address to fill in", line)
	}
	if !slices.ContainsFunc([]string{"CALL", "JAL", "JMP"}, func(word string) bool {
		return bytes.Contains(kind, []byte(word))
	}) {
		return nil
	}
	plus := bytes.LastIndexByte(symbol, '+')
	if plus < 0 {
		return fmt.Errorf("%.80q names no symbol", line)
	}
	name := string(symbol[:plus])
	if declared, _ := l.names(l.sections[len(l.sections)-1].importPath, name); declared {
		l.count(name, 1)
	}
	return nil
}

// place is a line of a file, from 1.
type place struct {
	file string
	line int
}

// places gives what a position can mean, the most likely first. The position is `<file>:<line>`,
// or `<file>:<line>[<file>:<line>]` below a //line directive, where the second is the real one.
func places(position string) []place {
	inner, mapped := strings.CutSuffix(position, "]")
	if !mapped {
		return appendPlace(nil, position)
	}
	var found []place
	for at := 0; at < len(inner); at++ {
		if inner[at] == '[' {
			found = appendPlace(found, inner[at+1:])
		}
	}
	return found
}

func appendPlace(found []place, text string) []place {
	colon := strings.LastIndexByte(text, ':')
	if colon < 0 {
		return found
	}
	line, err := strconv.Atoi(text[colon+1:])
	if err != nil || line < 1 {
		return found
	}
	return append(found, place{text[:colon], line})
}
