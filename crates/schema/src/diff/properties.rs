//! Canonical wire descriptions and property changes.
use std::collections::BTreeMap;

use crate::snapshot::{self, Def, OutlineKind, OutlineNode, SyntaxRow};

use super::{Description, Properties, Sides};

/// The number of source lines occupied by a recorded body.
#[must_use]
pub fn lines(definition: &Def) -> Option<u64> {
    let [start_line, _, end_line, end_column] = definition.body?.0;
    u64::from(end_line)
        .checked_sub(u64::from(start_line))?
        .checked_add(1)?
        .checked_sub(u64::from(end_column == 0 && end_line > start_line))
}

#[derive(Default)]
struct OutlineSummary {
    counts: BTreeMap<String, u64>,
    closure_directives: Vec<Vec<String>>,
}

fn outline(nodes: &[OutlineNode]) -> OutlineSummary {
    let mut summary = OutlineSummary::default();
    let mut stack: Vec<_> = nodes.iter().rev().collect();
    while let Some(node) = stack.pop() {
        let name = serde_json::to_value(node.k).expect("outline kind is a string");
        *summary
            .counts
            .entry(
                name.as_str()
                    .expect("serialized outline kind is a JSON string")
                    .to_owned(),
            )
            .or_default() += 1;
        if node.k == OutlineKind::Closure {
            summary
                .closure_directives
                .push(node.directives.clone().unwrap_or_default());
        }
        stack.extend(node.children.iter().flatten().rev());
    }
    summary
}

fn difference<T: PartialEq>(old: Option<T>, new: Option<T>) -> Option<Sides<T>> {
    (old != new).then_some(Sides { old, new })
}

/// Derives the changed properties of two verified partners.
#[must_use]
pub fn properties(
    old: &snapshot::EntityRow,
    new: &snapshot::EntityRow,
    syntax: Option<(&SyntaxRow, &SyntaxRow)>,
    pairs: &BTreeMap<&str, &str>,
    compare_body: bool,
) -> Properties {
    let parents_equal = match (&old.parent, &new.parent) {
        (None, None) => true,
        (Some(old_key), Some(new_key)) => pairs.get(old_key.as_str()) == Some(&new_key.as_str()),
        _ => false,
    };
    let mut properties = Properties {
        parent: (!parents_equal).then(|| Sides {
            old: old.parent.clone(),
            new: new.parent.clone(),
        }),
        kind: difference(old.kind.clone(), new.kind.clone()),
        role: difference(old.role, new.role),
        ..Properties::default()
    };
    if let (Some(left), Some(right)) = (&old.def, &new.def) {
        properties.file = difference(Some(left.file.clone()), Some(right.file.clone()));
        if compare_body
            && left.body_src == right.body_src
            && let Some((old_lines, new_lines)) = lines(left).zip(lines(right))
        {
            properties.lines = difference(Some(old_lines), Some(new_lines));
        }
    }
    if let Some((left, right)) = syntax {
        properties.visibility = difference(left.visibility.clone(), right.visibility.clone());
        properties.qualifiers = difference(left.qualifiers.clone(), right.qualifiers.clone());
        properties.attributes = difference(left.attributes.clone(), right.attributes.clone());
        properties.directives = difference(left.directives.clone(), right.directives.clone());
        if let Some((old, new)) = left.outline.as_deref().zip(right.outline.as_deref()) {
            let old = outline(old);
            let new = outline(new);
            let with_directives = |slots: Vec<Vec<String>>| {
                slots.iter().any(|slot| !slot.is_empty()).then_some(slots)
            };
            properties.closure_directives = difference(
                with_directives(old.closure_directives),
                with_directives(new.closure_directives),
            );
            properties.outline = difference(Some(old.counts), Some(new.counts));
        }
    }
    properties
}

/// The canonical description for an unpaired entity.
#[must_use]
pub fn describe(entity: &snapshot::EntityRow) -> Description {
    Description {
        kind: entity.kind.clone(),
        role: entity.role,
        name: entity.name.clone(),
        key_stability: entity.key_stability,
        parent: entity.parent.clone(),
        r#virtual: entity.r#virtual.then_some(true),
        group: entity.group.then_some(true),
        member_of: entity.member_of.clone(),
        file: entity
            .def
            .as_ref()
            .map(|definition| definition.file.clone()),
    }
}
