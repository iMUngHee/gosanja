//! The control-flow outline of a body, as the syntax decision of the plan defines it.

use gosanja_schema::position::Range;
use gosanja_schema::snapshot::{OutlineKind, OutlineNode};
use proc_macro2::TokenStream;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Expr, Item, Pat, Stmt, Type};

use super::position::{between, range};
use super::std_macros::StdMacros;

/// The deepest outline the adapter sends: each level costs two levels of JSON nesting, and
/// the engine's reader accepts 128.
pub const MAX_DEPTH: usize = 32;

/// How many levels `nodes` has; 0 for none.
pub fn depth(nodes: &[OutlineNode]) -> usize {
    nodes
        .iter()
        .map(|n| 1 + n.children.as_deref().map_or(0, depth))
        .max()
        .unwrap_or(0)
}

/// A node for a macro invocation: from its path to its closing delimiter.
pub fn macro_node(mac: &syn::Macro) -> OutlineNode {
    let path = mac
        .path
        .span()
        .source_text()
        .unwrap_or_else(|| quote::ToTokens::to_token_stream(&mac.path).to_string());
    leaf(
        OutlineKind::Opaque,
        Some(format!("{path}!")),
        range(mac.span()),
    )
}

fn leaf(k: OutlineKind, detail: Option<String>, range: Range) -> OutlineNode {
    OutlineNode {
        k,
        detail,
        range,
        callee: None,
        tag: None,
        name: None,
        target: None,
        directives: None,
        children: None,
    }
}

fn verbatim(tokens: &TokenStream) -> Option<OutlineNode> {
    (!tokens.is_empty()).then(|| {
        leaf(
            OutlineKind::Opaque,
            Some("verbatim".into()),
            range(tokens.span()),
        )
    })
}

/// Takes the nodes of macro arguments out of an outline.
pub fn drop_arguments(nodes: &mut [OutlineNode]) {
    for node in nodes {
        if node.k == OutlineKind::Opaque {
            node.children = None;
        } else {
            drop_arguments(node.children.as_deref_mut().unwrap_or_default());
        }
    }
}

/// The outline of a block's statements, with the arguments of the macros `macros` can read.
pub fn of_block(block: &syn::Block, macros: &StdMacros) -> Vec<OutlineNode> {
    let mut outline = Outline::new(macros);
    outline.visit_block(block);
    outline.nodes
}

struct Outline<'m> {
    nodes: Vec<OutlineNode>,
    macros: &'m StdMacros,
}

impl<'m> Outline<'m> {
    const fn new(macros: &'m StdMacros) -> Self {
        Self {
            nodes: Vec::new(),
            macros,
        }
    }

    /// The nodes `f` gives an outline of their own.
    fn collect(&self, f: impl FnOnce(&mut Self)) -> Vec<OutlineNode> {
        let mut inner = Self::new(self.macros);
        f(&mut inner);
        inner.nodes
    }

    /// The macro stays opaque: what it does with its arguments is not in the source.
    fn invocation(&mut self, mac: &syn::Macro) {
        let mut node = macro_node(mac);
        let children = self.collect(|o| o.macros.visit_arguments(mac, o));
        node.children = (!children.is_empty()).then_some(children);
        self.nodes.push(node);
    }

    fn push(
        &mut self,
        k: OutlineKind,
        detail: Option<&str>,
        range: Range,
        callee: Option<Range>,
        children: Vec<OutlineNode>,
    ) {
        self.nodes.push(OutlineNode {
            k,
            detail: detail.map(str::to_owned),
            range,
            callee,
            tag: None,
            name: None,
            target: None,
            directives: None,
            children: (!children.is_empty()).then_some(children),
        });
    }

    fn closure(&mut self, expr: &syn::ExprClosure, extent: Range, name: Option<Range>) {
        let children = self.collect(|o| {
            expr.inputs.iter().for_each(|p| o.visit_pat(p));
            o.visit_return_type(&expr.output);
            o.visit_expr(&expr.body);
        });
        self.nodes.push(OutlineNode {
            k: OutlineKind::Closure,
            detail: Some("closure".into()),
            range: extent,
            callee: None,
            tag: None,
            name,
            target: None,
            directives: None,
            children: (!children.is_empty()).then_some(children),
        });
    }

    fn else_arm(&mut self, else_branch: &Expr, children: Vec<OutlineNode>) {
        self.nodes.push(OutlineNode {
            k: OutlineKind::Arm,
            detail: Some("else".into()),
            range: range(else_branch.span()),
            callee: None,
            tag: None,
            name: None,
            target: None,
            directives: None,
            children: (!children.is_empty()).then_some(children),
        });
    }
}

impl<'a> Visit<'a> for Outline<'_> {
    // A nested item is a definition of its own. In a macro's argument it has no row, and the
    // macro's node covers it. `invocation` reads what is read of a macro.
    fn visit_item(&mut self, _: &'a Item) {}
    fn visit_macro(&mut self, _: &'a syn::Macro) {}

    fn visit_stmt(&mut self, i: &'a Stmt) {
        match i {
            Stmt::Macro(m) => self.invocation(&m.mac),
            Stmt::Item(Item::Verbatim(tokens)) => self.nodes.extend(verbatim(tokens)),
            Stmt::Local(local) => {
                let Some(init) = &local.init else {
                    return visit::visit_local(self, local);
                };
                let Some((_, diverge)) = &init.diverge else {
                    let pattern = match &local.pat {
                        Pat::Type(typed) => &*typed.pat,
                        pattern => pattern,
                    };
                    if let (Pat::Ident(binding), Expr::Closure(closure)) = (pattern, &*init.expr)
                        && binding.subpat.is_none()
                    {
                        local
                            .attrs
                            .iter()
                            .for_each(|attr| self.visit_attribute(attr));
                        self.visit_pat(&local.pat);
                        self.closure(
                            closure,
                            range(closure.span()),
                            Some(range(binding.ident.span())),
                        );
                        return;
                    }
                    return visit::visit_local(self, local);
                };
                let mut children = self.collect(|o| {
                    o.visit_pat(&local.pat);
                    o.visit_expr(&init.expr);
                });
                let mut arm = Outline::new(self.macros);
                arm.else_arm(diverge, self.collect(|o| o.visit_expr(diverge)));
                children.extend(arm.nodes);
                self.push(
                    OutlineKind::Branch,
                    Some("let-else"),
                    between(local.let_token.span, local.semi_token.span),
                    None,
                    children,
                );
            }
            _ => visit::visit_stmt(self, i),
        }
    }

    fn visit_pat(&mut self, i: &'a Pat) {
        match i {
            Pat::Macro(m) => self.invocation(&m.mac),
            Pat::Verbatim(tokens) => self.nodes.extend(verbatim(tokens)),
            _ => visit::visit_pat(self, i),
        }
    }

    fn visit_type(&mut self, i: &'a Type) {
        match i {
            Type::Macro(m) => self.invocation(&m.mac),
            Type::Verbatim(tokens) => self.nodes.extend(verbatim(tokens)),
            _ => visit::visit_type(self, i),
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one arm per row of the outline table reads better than helpers"
    )]
    fn visit_expr(&mut self, i: &'a Expr) {
        let whole = range(i.span());
        match i {
            Expr::If(e) => {
                let mut children = self.collect(|o| {
                    o.visit_expr(&e.cond);
                    o.visit_block(&e.then_branch);
                });
                if let Some((_, else_branch)) = &e.else_branch {
                    let inner = self.collect(|o| match &**else_branch {
                        Expr::Block(b) => o.visit_block(&b.block),
                        other => o.visit_expr(other),
                    });
                    let mut arm = Outline::new(self.macros);
                    arm.else_arm(else_branch, inner);
                    children.extend(arm.nodes);
                }
                self.push(OutlineKind::Branch, Some("if"), whole, None, children);
            }
            Expr::Binary(e) => {
                let operator = match e.op {
                    syn::BinOp::And(_) => "&&",
                    syn::BinOp::Or(_) => "||",
                    _ => return visit::visit_expr_binary(self, e),
                };
                let children = self.collect(|o| {
                    o.visit_expr(&e.left);
                    o.push(
                        OutlineKind::Arm,
                        None,
                        range(e.right.span()),
                        None,
                        o.collect(|o| o.visit_expr(&e.right)),
                    );
                });
                self.push(OutlineKind::Branch, Some(operator), whole, None, children);
            }
            Expr::Match(e) => {
                let mut children = self.collect(|o| o.visit_expr(&e.expr));
                for arm in &e.arms {
                    let end = arm
                        .comma
                        .as_ref()
                        .map_or_else(|| arm.body.span(), |c| c.span);
                    let inner = self.collect(|o| {
                        o.visit_pat(&arm.pat);
                        if let Some((_, guard)) = &arm.guard {
                            o.visit_expr(guard);
                        }
                        o.visit_expr(&arm.body);
                    });
                    children.push(OutlineNode {
                        k: OutlineKind::Arm,
                        detail: None,
                        range: between(arm.pat.span(), end),
                        callee: None,
                        tag: None,
                        name: None,
                        target: None,
                        directives: None,
                        children: (!inner.is_empty()).then_some(inner),
                    });
                }
                self.push(OutlineKind::Branch, Some("match"), whole, None, children);
            }
            Expr::Loop(e) => {
                let children = self.collect(|o| o.visit_block(&e.body));
                self.push(OutlineKind::Loop, Some("loop"), whole, None, children);
            }
            Expr::While(e) => {
                let children = self.collect(|o| {
                    o.visit_expr(&e.cond);
                    o.visit_block(&e.body);
                });
                self.push(OutlineKind::Loop, Some("while"), whole, None, children);
            }
            Expr::ForLoop(e) => {
                let children = self.collect(|o| {
                    o.visit_pat(&e.pat);
                    o.visit_expr(&e.expr);
                    o.visit_block(&e.body);
                });
                self.push(OutlineKind::Loop, Some("for"), whole, None, children);
            }
            Expr::Return(e) => {
                let children = self.collect(|o| e.expr.iter().for_each(|v| o.visit_expr(v)));
                self.push(OutlineKind::Exit, Some("return"), whole, None, children);
            }
            Expr::Break(e) => {
                let children = self.collect(|o| e.expr.iter().for_each(|v| o.visit_expr(v)));
                self.push(OutlineKind::Exit, Some("break"), whole, None, children);
            }
            Expr::Continue(_) => {
                self.push(OutlineKind::Exit, Some("continue"), whole, None, vec![]);
            }
            Expr::Try(e) => {
                let children = self.collect(|o| o.visit_expr(&e.expr));
                self.push(OutlineKind::Exit, Some("?"), whole, None, children);
            }
            Expr::Await(e) => {
                let children = self.collect(|o| o.visit_expr(&e.base));
                self.push(OutlineKind::Await, None, whole, None, children);
            }
            Expr::Closure(e) => self.closure(e, whole, None),
            Expr::Async(e) => {
                let children = self.collect(|o| o.visit_block(&e.block));
                self.push(OutlineKind::Closure, Some("async"), whole, None, children);
            }
            Expr::Call(e) => {
                let callee = match &*e.func {
                    Expr::Path(p) => p.path.segments.last().map(|s| range(s.ident.span())),
                    _ => None,
                };
                let children = self.collect(|o| {
                    o.visit_expr(&e.func);
                    e.args.iter().for_each(|a| o.visit_expr(a));
                });
                self.push(OutlineKind::Call, None, whole, callee, children);
            }
            Expr::MethodCall(e) => {
                let children = self.collect(|o| {
                    o.visit_expr(&e.receiver);
                    if let Some(turbofish) = &e.turbofish {
                        o.visit_angle_bracketed_generic_arguments(turbofish);
                    }
                    e.args.iter().for_each(|a| o.visit_expr(a));
                });
                self.push(
                    OutlineKind::Call,
                    None,
                    whole,
                    Some(range(e.method.span())),
                    children,
                );
            }
            Expr::Macro(m) => self.invocation(&m.mac),
            Expr::Verbatim(tokens) => self.nodes.extend(verbatim(tokens)),
            _ => visit::visit_expr(self, i),
        }
    }
}
