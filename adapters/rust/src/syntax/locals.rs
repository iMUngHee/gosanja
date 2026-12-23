//! Calls of local closures: what the index says a callee's name is bound to.

use std::collections::{BTreeMap, BTreeSet};

use gosanja_schema::position::Range;
use gosanja_schema::snapshot::{OutlineKind, OutlineNode};
use scip::types::SymbolRole;
use syn::visit::{self, Visit};

use super::convert;
use super::position::{Lines, range};
use super::std_macros::StdMacros;

/// The local bindings the index gives the tokens of one file.
pub struct Locals {
    /// Token -> the name token of the binding it refers to; `None` when its occurrences do not
    /// agree on one.
    bindings: BTreeMap<Range, Option<Range>>,
}

impl Locals {
    pub fn of(index: &scip::types::Index, file: &str, lines: &Lines<'_>) -> Self {
        let mut bindings = BTreeMap::new();
        // A local symbol means something in its own document only.
        for document in index.documents.iter().filter(|d| d.relative_path == file) {
            let Ok(encoding) = document.position_encoding.enum_value() else {
                continue;
            };
            let tokens: Vec<_> = document
                .occurrences
                .iter()
                .filter_map(|o| Some((o, convert(o, |r| lines.scip_range(r, encoding))?.0)))
                .collect();
            let mut definitions: BTreeMap<&str, BTreeSet<Range>> = BTreeMap::new();
            for (occurrence, token) in &tokens {
                if occurrence.symbol.starts_with("local ")
                    && occurrence.symbol_roles & SymbolRole::Definition as i32 != 0
                {
                    definitions
                        .entry(&occurrence.symbol)
                        .or_default()
                        .insert(*token);
                }
            }
            for (occurrence, token) in &tokens {
                let binding = definitions
                    .get(occurrence.symbol.as_str())
                    .filter(|sites| sites.len() == 1)
                    .and_then(|sites| sites.first().copied());
                bindings
                    .entry(*token)
                    .and_modify(|known| {
                        if *known != binding {
                            *known = None;
                        }
                    })
                    .or_insert(binding);
            }
        }
        Self { bindings }
    }

    /// Gives each call of an outline whose callee is bound to one of its named closures that
    /// closure's name as `target`, except for the closures of `replaceable` bindings.
    pub fn link(&self, outline: &mut [OutlineNode], replaceable: &BTreeSet<Range>) {
        let mut names = BTreeSet::new();
        collect(outline, &mut names);
        names.retain(|name| !replaceable.contains(name));
        if !names.is_empty() {
            self.set(outline, &names);
        }
    }

    fn set(&self, nodes: &mut [OutlineNode], names: &BTreeSet<Range>) {
        for node in nodes {
            if node.k == OutlineKind::Call {
                node.target = node
                    .callee
                    .and_then(|callee| *self.bindings.get(&callee)?)
                    .filter(|binding| names.contains(binding));
            }
            self.set(node.children.as_deref_mut().unwrap_or_default(), names);
        }
    }
}

fn collect(nodes: &[OutlineNode], names: &mut BTreeSet<Range>) {
    for node in nodes {
        names.extend(node.name);
        collect(node.children.as_deref().unwrap_or_default(), names);
    }
}

/// The names of `let mut` bindings with a written type. Such a binding can be a function
/// pointer that is later given other code. Without a written type it has the type of its
/// closure, which no other closure has.
pub fn replaceable(file: &syn::File, macros: &StdMacros) -> BTreeSet<Range> {
    let mut found = Replaceable {
        names: BTreeSet::new(),
        macros,
    };
    found.visit_file(file);
    found.names
}

struct Replaceable<'m> {
    names: BTreeSet<Range>,
    macros: &'m StdMacros,
}

impl<'a> Visit<'a> for Replaceable<'_> {
    fn visit_macro(&mut self, i: &'a syn::Macro) {
        self.macros.visit_arguments(i, self);
    }

    fn visit_local(&mut self, i: &'a syn::Local) {
        if let syn::Pat::Type(typed) = &i.pat
            && let syn::Pat::Ident(binding) = &*typed.pat
            && binding.mutability.is_some()
        {
            self.names.insert(range(binding.ident.span()));
        }
        visit::visit_local(self, i);
    }
}
