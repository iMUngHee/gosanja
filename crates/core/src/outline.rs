//! Checks the shape of syntax facts and their outlines.
use std::collections::BTreeMap;

use gosanja_schema::{
    contract::SyntaxFact,
    position::Range,
    snapshot::{OutlineKind, OutlineNode},
};

use crate::token_sites::is_token;

/// Whether the ranges, closure names and targets of a syntax fact fit together.
pub(crate) fn valid_ranges(fact: &SyntaxFact) -> bool {
    fn nodes_valid(nodes: &[OutlineNode], parent: Option<Range>) -> bool {
        nodes.iter().all(|n| {
            n.range.start() <= n.range.end()
                && parent.is_none_or(|p| p.contains(n.range))
                && n.callee
                    .is_none_or(|c| c.start() <= c.end() && n.range.contains(c))
                && n.children
                    .as_deref()
                    .is_none_or(|children| nodes_valid(children, Some(n.range)))
        })
    }
    fact.body.is_none_or(|r| r.start() <= r.end())
        && fact.outline.as_deref().is_none_or(|nodes| {
            nodes_valid(nodes, None) && valid_names(nodes, None) && invalid_target(nodes).is_none()
        })
}

/// Whether only closures carry a name, and each name lies inside `extent`.
pub(crate) fn valid_names(nodes: &[OutlineNode], extent: Option<Range>) -> bool {
    nodes.iter().all(|node| {
        node.name.is_none_or(|name| {
            node.k == OutlineKind::Closure
                && name.start() < name.end()
                && extent.is_none_or(|body| body.contains(name))
        }) && node
            .children
            .as_deref()
            .is_none_or(|children| valid_names(children, extent))
    })
}

/// The kind of a node whose target breaks a rule of the outline.
///
/// Only a call and a JSX element have a target, and a JSX element must have one. The callee or
/// tag that carries it is a token inside the node, and the target is the name of exactly one
/// node of the outline.
pub(crate) fn invalid_target(nodes: &[OutlineNode]) -> Option<OutlineKind> {
    let mut names = BTreeMap::new();
    let mut targets = Vec::new();
    let mut stack: Vec<_> = nodes.iter().collect();
    while let Some(node) = stack.pop() {
        if let Some(name) = node.name {
            *names.entry(name).or_insert(0_usize) += 1;
        }
        if node.k == OutlineKind::Jsx || node.target.is_some() {
            let token = match node.k {
                OutlineKind::Call => node.callee,
                OutlineKind::Jsx => node.tag,
                _ => None,
            };
            match (node.target, token) {
                (Some(target), Some(token)) if is_token(token) && node.range.contains(token) => {
                    targets.push((target, node.k));
                }
                _ => return Some(node.k),
            }
        }
        stack.extend(node.children.iter().flatten());
    }
    targets
        .into_iter()
        .find_map(|(target, kind)| (names.get(&target) != Some(&1)).then_some(kind))
}
