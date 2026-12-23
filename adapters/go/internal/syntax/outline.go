package syntax

import (
	"go/ast"
	"go/token"
	"go/types"

	"gosanja/adapters/go/internal/contract"
)

const maxOutlineDepth = 32

type outline struct {
	fset    *token.FileSet
	info    *types.Info
	targets map[types.Object]*contract.Range
	tooDeep bool
	invalid bool
}

// Writes anywhere in the body, including in nested closures, rule out a
// unique target even for calls visited before the write.
func (w *outline) excludeWrites(body *ast.BlockStmt) {
	w.targets = make(map[types.Object]*contract.Range)
	exclude := func(expr ast.Expr) {
		if id, ok := ast.Unparen(expr).(*ast.Ident); ok {
			if obj := w.info.Uses[id]; obj != nil {
				w.targets[obj] = nil
			}
		}
	}
	for n := range ast.Preorder(body) {
		switch n := n.(type) {
		case *ast.AssignStmt:
			for _, lhs := range n.Lhs {
				exclude(lhs)
			}
		case *ast.RangeStmt:
			exclude(n.Key)
			exclude(n.Value)
		case *ast.SelectorExpr:
			// A pointer receiver can replace a named function value through &f.
			if sel := w.info.Selections[n]; sel != nil && sel.Kind() == types.MethodVal {
				if _, pointer := sel.Obj().Type().(*types.Signature).Recv().Type().(*types.Pointer); pointer {
					exclude(n.X)
				}
			}
		case *ast.UnaryExpr:
			if n.Op == token.AND {
				exclude(n.X)
			}
		}
	}
}

// Walk transparent AST nodes until an outline node takes ownership of its
// descendants. For example, a conversion contributes no node, but calls in its
// arguments remain visible.
func (w *outline) walk(root ast.Node, depth int) []contract.OutlineNode {
	var nodes []contract.OutlineNode
	ast.PreorderStack(root, nil, func(n ast.Node, parents []ast.Node) bool {
		if w.tooDeep || w.invalid {
			return false
		}
		var parent ast.Node
		if len(parents) > 0 {
			parent = parents[len(parents)-1]
		}
		row := w.describe(n, parent)
		if row.K == "" {
			return true
		}
		if depth > maxOutlineDepth {
			w.tooDeep = true
			return false
		}
		row.Range = w.span(n)
		row.Children = w.children(n, depth+1)
		if !rootsInside(row.Range, row.Children) || row.Callee != nil && !contains(row.Range, *row.Callee) {
			w.invalid = true
		}
		nodes = append(nodes, row)
		return false
	})
	return nodes
}

func (w *outline) children(root ast.Node, depth int) []contract.OutlineNode {
	var nodes []contract.OutlineNode
	if branch, ok := root.(*ast.IfStmt); ok && branch.Else != nil {
		if branch.Init != nil {
			nodes = append(nodes, w.walk(branch.Init, depth)...)
		}
		nodes = append(nodes, w.walk(branch.Cond, depth)...)
		nodes = append(nodes, w.walk(branch.Body, depth)...)
		return w.appendArm(nodes, branch.Else, "else", depth)
	}
	if branch, ok := root.(*ast.BinaryExpr); ok {
		return w.appendArm(w.walk(branch.X, depth), branch.Y, "", depth)
	}
	ast.Inspect(root, func(n ast.Node) bool {
		if n == root {
			return true
		}
		if n != nil {
			nodes = append(nodes, w.walk(n, depth)...)
		}
		return false
	})
	return nodes
}

func (w *outline) appendArm(nodes []contract.OutlineNode, root ast.Node, detail string, depth int) []contract.OutlineNode {
	if depth > maxOutlineDepth {
		w.tooDeep = true
		return nodes
	}
	arm := contract.OutlineNode{K: "arm", Detail: detail, Range: w.span(root)}
	arm.Children = w.walk(root, depth+1)
	if !rootsInside(arm.Range, arm.Children) {
		w.invalid = true
	}
	return append(nodes, arm)
}

func (w *outline) describe(n, parent ast.Node) contract.OutlineNode {
	var node contract.OutlineNode
	switch n := n.(type) {
	case *ast.IfStmt:
		node.K, node.Detail = "branch", "if"
	case *ast.BinaryExpr:
		if n.Op == token.LAND || n.Op == token.LOR {
			node.K, node.Detail = "branch", n.Op.String()
		}
	case *ast.SwitchStmt:
		node.K, node.Detail = "branch", "switch"
	case *ast.TypeSwitchStmt:
		node.K, node.Detail = "branch", "type-switch"
	case *ast.SelectStmt:
		node.K, node.Detail = "branch", "select"
	case *ast.CaseClause, *ast.CommClause:
		node.K = "arm"
	case *ast.ForStmt:
		node.K, node.Detail = "loop", "for"
	case *ast.RangeStmt:
		node.K, node.Detail = "loop", "range"
	case *ast.ReturnStmt:
		node.K, node.Detail = "exit", "return"
	case *ast.BranchStmt:
		node.K, node.Detail = "exit", n.Tok.String()
	case *ast.GoStmt:
		node.K, node.Detail = "spawn", "go"
	case *ast.DeferStmt:
		node.K, node.Detail = "spawn", "defer"
	case *ast.FuncLit:
		node.K = "closure"
		var name *ast.Ident
		switch bind := parent.(type) {
		case *ast.AssignStmt:
			if bind.Tok == token.DEFINE && len(bind.Lhs) == 1 && len(bind.Rhs) == 1 {
				name, _ = bind.Lhs[0].(*ast.Ident)
			}
		case *ast.ValueSpec:
			if len(bind.Names) == 1 && len(bind.Values) == 1 {
				name = bind.Names[0]
			}
		}
		if name != nil && name.Name != "_" {
			span := w.span(name)
			node.Name = &span
			if w.targets != nil {
				obj := w.info.Defs[name]
				if _, blocked := w.targets[obj]; obj != nil && !blocked {
					w.targets[obj] = node.Name
				}
			}
		}
	case *ast.CallExpr:
		node.K = "call"
		if w.info == nil {
			return node
		}
		typed := w.info.Types[n.Fun]
		if typed.IsType() {
			return contract.OutlineNode{}
		}
		if _, builtin := w.info.Uses[writtenName(ast.Unparen(n.Fun))].(*types.Builtin); builtin {
			return contract.OutlineNode{}
		}
		callee := calleeName(n.Fun, w.info)
		if callee == nil {
			return node
		}
		if typed.Type != nil {
			_, signature := typed.Type.Underlying().(*types.Signature)
			// The checker can also accept a call through a type parameter
			// with a function constraint, whose underlying type is an interface.
			_, callTyped := w.info.Types[n]
			if signature || callTyped {
				span := w.span(callee)
				node.Callee = &span
				node.Target = w.targets[w.info.Uses[callee]]
			}
		}
	}
	return node
}

func calleeName(expr ast.Expr, info *types.Info) *ast.Ident {
	switch n := expr.(type) {
	case *ast.ParenExpr:
		name, _ := ast.Unparen(n).(*ast.Ident)
		return name
	case *ast.IndexExpr:
		if name := writtenName(n.X); name != nil {
			if _, instantiated := info.Instances[name]; instantiated {
				return name
			}
		}
	case *ast.IndexListExpr:
		if name := writtenName(n.X); name != nil {
			if _, instantiated := info.Instances[name]; instantiated {
				return name
			}
		}
	default:
		return writtenName(expr)
	}
	return nil
}

func writtenName(expr ast.Expr) *ast.Ident {
	switch n := expr.(type) {
	case *ast.Ident:
		return n
	case *ast.SelectorExpr:
		return n.Sel
	}
	return nil
}

func (w *outline) span(n ast.Node) contract.Range {
	start := w.fset.PositionFor(n.Pos(), false)
	end := w.fset.PositionFor(n.End(), false)
	sl, sc, startOK := zeroBased(start)
	el, ec, endOK := zeroBased(end)
	r := contract.Range{sl, sc, el, ec}
	if !startOK || !endOK || start.Filename != end.Filename || !ordered(sl, sc, el, ec) {
		w.invalid = true
	}
	return r
}

func rootsInside(extent contract.Range, nodes []contract.OutlineNode) bool {
	for _, node := range nodes {
		if !contains(extent, node.Range) || node.Name != nil && !contains(extent, *node.Name) {
			return false
		}
	}
	return true
}

func contains(outer, inner contract.Range) bool {
	return ordered(outer[0], outer[1], inner[0], inner[1]) &&
		ordered(inner[2], inner[3], outer[2], outer[3])
}

func ordered(al, ac, bl, bc uint32) bool {
	return al < bl || al == bl && ac <= bc
}
