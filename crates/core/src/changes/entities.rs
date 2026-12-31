//! Compare entity descriptions and properties across paired keys.
use crate::validate::ReadSnapshot;
use gosanja_schema::{
    diff::{
        EntityRow, Properties,
        properties::{describe, properties},
    },
    snapshot::SyntaxRow,
};
use std::collections::BTreeMap;

pub(super) use gosanja_schema::diff::properties::lines;

pub(super) fn changes(
    old_snapshot: &ReadSnapshot,
    new_snapshot: &ReadSnapshot,
    pairs: &BTreeMap<&str, &str>,
    syntax: bool,
) -> Vec<EntityRow> {
    fn syntax_map(snapshot: &ReadSnapshot) -> BTreeMap<&str, &SyntaxRow> {
        snapshot
            .syntax
            .iter()
            .map(|(_, syntax)| (syntax.key.as_str(), syntax))
            .collect()
    }
    let (old_syntax, new_syntax) = (syntax_map(old_snapshot), syntax_map(new_snapshot));
    let mut new: BTreeMap<_, _> = new_snapshot
        .entities
        .iter()
        .map(|(_, entity)| (entity.key.as_str(), entity))
        .collect();
    let old: BTreeMap<_, _> = old_snapshot
        .entities
        .iter()
        .map(|(_, entity)| (entity.key.as_str(), entity))
        .collect();
    let mut rows = Vec::new();
    for (key, entity) in old {
        let Some(other) = pairs.get(key).and_then(|new_key| new.remove(new_key)) else {
            rows.push(EntityRow::Removed {
                old: key.into(),
                description: describe(entity),
            });
            continue;
        };
        let new_key = other.key.as_str();
        let syntax_pair = syntax
            .then(|| {
                old_syntax
                    .get(key)
                    .copied()
                    .zip(new_syntax.get(new_key).copied())
            })
            .flatten();
        let changes = properties(entity, other, syntax_pair, pairs, true);
        if changes != Properties::default() {
            rows.push(EntityRow::Changed {
                old: key.into(),
                new: new_key.into(),
                properties: Box::new(changes),
            });
        } else if key != new_key {
            rows.push(EntityRow::Rekeyed {
                old: key.into(),
                new: new_key.into(),
            });
        }
    }
    rows.extend(new.into_iter().map(|(key, entity)| EntityRow::Added {
        new: key.into(),
        description: describe(entity),
    }));
    rows
}

pub(super) fn counts(rows: &[EntityRow]) -> gosanja_schema::diff::EntityCounts {
    let mut counts = gosanja_schema::diff::EntityCounts::default();
    for entity in rows {
        *match entity {
            EntityRow::Added { .. } => &mut counts.added,
            EntityRow::Removed { .. } => &mut counts.removed,
            EntityRow::Changed { .. } => &mut counts.changed,
            EntityRow::Rekeyed { .. } => &mut counts.rekeyed,
        } += 1;
    }
    counts
}
