use std::collections::BTreeSet;

use gosanja_core::validate::ReadSnapshot;
use gosanja_schema::snapshot::{EntityRow, GapKind, GapRow, Layer, RelationRow, Scope};
use regex::Regex;

use super::coverage::scope_for;
use super::entities::{Entities, definition_paths};
use super::layer_present;
use crate::structure::policy::Rule;

/// What a rule takes as test code: the files and definitions its patterns match, or without a
/// pattern those the snapshot marks.
#[derive(Debug)]
pub(super) struct TestCode<'a> {
    pattern: Option<Regex>,
    marked: BTreeSet<&'a str>,
    entities: BTreeSet<&'a str>,
    /// Files and definitions without a mark that may lack one, for a rule that reads marks and
    /// treats tests apart.
    unsure_files: BTreeSet<&'a str>,
    unsure_entities: BTreeSet<&'a str>,
}

impl<'a> TestCode<'a> {
    pub fn new(snapshot: &'a ReadSnapshot, rule: &Rule, entities: &Entities<'a>) -> Self {
        let mut tests = Self {
            pattern: rule.test_site_pattern.clone(),
            marked: BTreeSet::new(),
            entities: BTreeSet::new(),
            unsure_files: BTreeSet::new(),
            unsure_entities: BTreeSet::new(),
        };
        if !rule.reads_test_marks() {
            tests.entities = matched_entities(snapshot, rule, entities, &tests);
            return tests;
        }
        tests.marked = snapshot
            .files
            .iter()
            .filter(|(_, file)| file.test.is_some())
            .map(|(_, file)| file.path.as_str())
            .collect();
        // A definition in several test files has no mark when theirs differ.
        tests.entities = with_ancestors(entities, true, |entity| {
            entity.test.is_some() || is_in(entity, |path| tests.marked.contains(path))
        });
        if rule.separates_tests() {
            tests.unsure_files = unsure_files(snapshot, rule.test_layers());
        }
        if !tests.unsure_files.is_empty() {
            tests.unsure_entities = entities
                .iter()
                .filter(|(key, entity)| {
                    !tests.entities.contains(**key)
                        && definition_paths(entity).any(|path| tests.unsure_files.contains(path))
                })
                .map(|(&key, _)| key)
                .collect();
        }
        tests
    }

    pub fn file(&self, path: &str) -> bool {
        self.marked.contains(path)
            || self
                .pattern
                .as_ref()
                .is_some_and(|pattern| pattern.is_match(path))
    }

    pub fn entity(&self, key: &str) -> bool {
        self.entities.contains(key)
    }

    pub fn entities(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.entities.iter().copied()
    }

    /// Whether a reference that nothing here calls a test may still be one. A gate in another
    /// file that covers the whole of this one shows in this file's own mark.
    pub fn unsure(&self, relation: &RelationRow, file: &str) -> bool {
        self.unsure_files.contains(file)
            || [&relation.from, &relation.to]
                .into_iter()
                .any(|key| self.unsure_entities.contains(key.as_str()))
    }
}

fn matched_entities<'a>(
    snapshot: &'a ReadSnapshot,
    rule: &Rule,
    entities: &Entities<'a>,
    tests: &TestCode<'a>,
) -> BTreeSet<&'a str> {
    let attributes: BTreeSet<_> = snapshot
        .syntax
        .iter()
        .filter(|(_, row)| {
            rule.test_attribute_pattern.as_ref().is_some_and(|pattern| {
                row.attributes.iter().flatten().any(|attribute| {
                    let normalized: String =
                        attribute.chars().filter(|c| !c.is_whitespace()).collect();
                    pattern.is_match(&normalized)
                })
            })
        })
        .map(|(_, row)| row.key.as_str())
        .collect();
    with_ancestors(entities, rule.test_entity_and_ancestors(), |entity| {
        attributes.contains(entity.key.as_str())
            || rule.test_entity_and_ancestors() && is_in(entity, |path| tests.file(path))
    })
}

/// Whether every file that an entity is declared in is a test file.
fn is_in(entity: &EntityRow, test: impl Fn(&str) -> bool) -> bool {
    let mut paths = definition_paths(entity).peekable();
    paths.peek().is_some() && paths.all(test)
}

fn with_ancestors<'a>(
    entities: &Entities<'a>,
    climb: bool,
    test: impl Fn(&EntityRow) -> bool,
) -> BTreeSet<&'a str> {
    entities
        .iter()
        .filter_map(|(&key, &entity)| {
            std::iter::successors(Some(entity), |row| {
                climb
                    .then(|| {
                        row.parent
                            .as_deref()
                            .and_then(|parent| entities.get(parent).copied())
                    })
                    .flatten()
            })
            .any(&test)
            .then_some(key)
        })
        .collect()
}

/// Whether the row says that a file, or one of its definitions, may be test code without a mark.
/// A layer that is absent or failed has no such row: the scope's layer states say it.
fn loses_marks(gap: &GapRow) -> bool {
    match gap.gap {
        GapKind::SkippedFile => {
            gap.layer == Some(Layer::Syntax)
                || gap.layer == Some(Layer::Build)
                    && gap.code.as_deref() != Some("targets-incomplete")
        }
        GapKind::PositionOutOfRange => gap.layer == Some(Layer::Syntax),
        GapKind::UnknownValue => matches!(gap.layer, Some(Layer::Syntax | Layer::Build)),
        _ => false,
    }
}

fn unsure_files<'a>(snapshot: &'a ReadSnapshot, layers: &[Layer]) -> BTreeSet<&'a str> {
    let manifest = snapshot
        .manifest
        .as_ref()
        .expect("checked snapshot has a manifest");
    let scopes: Vec<_> = manifest.scopes.iter().collect();
    let mut whole_scopes: BTreeSet<_> = scopes
        .iter()
        .filter(|scope| layers.iter().any(|&layer| !layer_present(scope, layer)))
        .map(|scope| scope.identity())
        .collect();
    let mut files = BTreeSet::new();
    for (_, gap) in snapshot.gaps.iter().filter(|(_, gap)| loses_marks(gap)) {
        match (gap.file.as_deref(), gap.scope.as_deref()) {
            (Some(file), _) => {
                files.insert(file);
            }
            (None, Some(scope)) => {
                whole_scopes.insert(scope);
            }
            (None, None) => whole_scopes.extend(scopes.iter().map(|scope| scope.identity())),
        }
    }
    snapshot
        .files
        .iter()
        .filter(|(_, file)| {
            let scope = file
                .scope
                .as_deref()
                .or_else(|| scope_for(&scopes, &file.path).map(Scope::identity));
            file.test.is_none()
                && (files.contains(file.path.as_str())
                    || scope.is_some_and(|scope| whole_scopes.contains(scope)))
        })
        .map(|(_, file)| file.path.as_str())
        .collect()
}
