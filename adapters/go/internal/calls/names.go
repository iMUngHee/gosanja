package calls

import (
	"fmt"
	"strings"
)

// linkerPath writes an import path as symbol names do (cmd/internal/objabi.PathToPrefix), where
// the first period behind the last slash ends the package.
func linkerPath(importPath string) string {
	slash := strings.LastIndexByte(importPath, '/')
	var path strings.Builder
	for i := range len(importPath) {
		if c := importPath[i]; c <= ' ' || c == '.' && i > slash || c == '%' || c == '"' || c >= 0x7f {
			fmt.Fprintf(&path, "%%%02x", c)
		} else {
			path.WriteByte(c)
		}
	}
	return path.String()
}

// splitSymbol separates the package of a function's symbol from its name in the package, such as
// `example.com/shapes` and `(*Stack[go.shape.int]).Push`.
func splitSymbol(symbol string) (pkg, name string, ok bool) {
	path := symbol
	if end := strings.IndexAny(symbol, "[("); end >= 0 {
		path = symbol[:end]
	}
	slash := strings.LastIndexByte(path, '/') + 1
	period := strings.IndexByte(path[slash:], '.')
	if period < 0 {
		return "", "", false
	}
	return symbol[:slash+period], symbol[slash+period+1:], true
}

// withoutTypeArguments gives `(*Stack).Push` for `(*Stack[go.shape.int]).Push`.
func withoutTypeArguments(name string) string {
	if !strings.Contains(name, "[") {
		return name
	}
	var plain strings.Builder
	eachWritten(name, func(at int) bool {
		plain.WriteByte(name[at])
		return true
	})
	return plain.String()
}

// instanceOf gives the part of a function's name that is the declaration's, with its type
// arguments, when the function is the declaration's own or one that the compiler took out of
// it: a function literal, the body of a range over a function, or a deferred or started call.
func instanceOf(name, declared string) (string, bool) {
	matched, end := 0, len(name)
	same := true
	eachWritten(name, func(at int) bool {
		if matched == len(declared) {
			end = at
			same = name[at] == '.' || name[at] == '-'
			return false
		}
		same = name[at] == declared[matched]
		matched++
		return same
	})
	if !same || matched < len(declared) {
		return "", false
	}
	return name[:end], true
}

// passesTypes reports whether a function is one that the compiler makes for type arguments. It
// does nothing but call the code for their shape, which other types can share.
func passesTypes(name string) bool {
	_, arguments, generic := strings.Cut(name, "[")
	return generic && !strings.HasPrefix(arguments, "go.shape.")
}

// eachWritten calls visit with the offsets of a name outside type arguments until it returns
// false. A struct tag in a type argument can hold brackets.
func eachWritten(name string, visit func(at int) bool) {
	depth := 0
	for at := 0; at < len(name); at++ {
		switch c := name[at]; {
		case c == '[':
			depth++
		case depth == 0:
			if !visit(at) {
				return
			}
		case c == ']':
			depth--
		case c == '"':
			for at++; at < len(name) && name[at] != '"'; at++ {
				if name[at] == '\\' {
					at++
				}
			}
		}
	}
}

// initializes reports whether a function sets package variables, which no declared function does.
func initializes(name string) bool {
	return name == "init" || strings.HasPrefix(name, "init.func") || strings.HasPrefix(name, "map.init.") ||
		strings.HasPrefix(name, "glob..func")
}
