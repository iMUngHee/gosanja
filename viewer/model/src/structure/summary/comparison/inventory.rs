use std::collections::{BTreeMap, BTreeSet};

use gosanja_schema::{position::Range, snapshot::EntityRow};

use crate::SnapshotModel;

use super::super::SummaryView;
use super::ChangeRows;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum InventoryModule<'a> {
    PolicyModule(&'a str),
    Unassigned,
    Ambiguous,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct InventoryItem<'a> {
    pub file: &'a str,
    pub key: &'a str,
}

#[derive(Debug, Clone)]
pub struct InventoryGroup<'a> {
    pub module: InventoryModule<'a>,
    pub files_added: ChangeRows<&'a str>,
    pub files_removed: ChangeRows<&'a str>,
    pub definitions_added: ChangeRows<InventoryItem<'a>>,
    pub definitions_removed: ChangeRows<InventoryItem<'a>>,
}

#[derive(Debug)]
pub struct InventoryChanges<'a> {
    pub files_added: usize,
    pub files_removed: usize,
    pub definitions_added: usize,
    pub definitions_removed: usize,
    pub groups: ChangeRows<InventoryGroup<'a>>,
}

#[derive(Default)]
struct Changes<'a> {
    files: Vec<&'a str>,
    definitions: Vec<InventoryItem<'a>>,
}

pub(super) fn compare<'a>(
    previous: &'a SummaryView<'_, '_>,
    current: &'a SummaryView<'_, '_>,
) -> InventoryChanges<'a> {
    let pairs = definition_pairs(
        previous.summary.graph.snapshot,
        current.summary.graph.snapshot,
    );
    let reverse = pairs
        .iter()
        .map(|(&before, &after)| (after, before))
        .collect();
    let mut added = changes(current, previous, &reverse);
    let mut removed = changes(previous, current, &pairs);
    let modules: BTreeSet<_> = added.keys().chain(removed.keys()).copied().collect();
    let mut result = InventoryChanges {
        files_added: 0,
        files_removed: 0,
        definitions_added: 0,
        definitions_removed: 0,
        groups: ChangeRows(Vec::new()),
    };
    for module in modules {
        let after = added.remove(&module).unwrap_or_default();
        let before = removed.remove(&module).unwrap_or_default();
        result.files_added += after.files.len();
        result.files_removed += before.files.len();
        result.definitions_added += after.definitions.len();
        result.definitions_removed += before.definitions.len();
        result.groups.0.push(InventoryGroup {
            module,
            files_added: ChangeRows(after.files),
            files_removed: ChangeRows(before.files),
            definitions_added: ChangeRows(after.definitions),
            definitions_removed: ChangeRows(before.definitions),
        });
    }
    result
}

fn changes<'a>(
    this: &'a SummaryView<'_, '_>,
    other: &SummaryView<'_, '_>,
    pairs: &BTreeMap<&str, &str>,
) -> BTreeMap<InventoryModule<'a>, Changes<'a>> {
    let snapshot = this.summary.graph.snapshot;
    let opposite = other.summary.graph.snapshot;
    let mut result = BTreeMap::<_, Changes<'_>>::new();
    for &node in &this.members {
        let file = this.summary.path(node);
        let mut names = this
            .summary
            .modules
            .iter()
            .filter(|(_, members)| members.files.contains(&node))
            .map(|(name, _)| name.as_str());
        let module = match (names.next(), names.next()) {
            (Some(name), None) => InventoryModule::PolicyModule(name),
            (None, _) => InventoryModule::Unassigned,
            _ => InventoryModule::Ambiguous,
        };
        if !other.contains(file) {
            result.entry(module).or_default().files.push(file);
        }
        for definition in snapshot.definitions_in_file(file) {
            let partner = pairs
                .get(definition.key.as_str())
                .and_then(|key| opposite.entity_index(key));
            if partner.is_some_and(|index| {
                opposite.tables.entities[index]
                    .def
                    .as_ref()
                    .is_some_and(|primary| other.contains(&primary.file))
            }) {
                continue;
            }
            result
                .entry(module)
                .or_default()
                .definitions
                .push(InventoryItem {
                    file,
                    key: &definition.key,
                });
        }
    }
    for side in result.values_mut() {
        side.files.sort_unstable();
        side.definitions.sort_unstable();
    }
    result
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Symbol<'a> {
    scheme: &'a str,
    manager: &'a str,
    package: &'a str,
    descriptors: &'a str,
}

/// Reads the four SCIP header fields and leaves the recorded descriptors opaque.
fn symbol_parts(mut raw: &str) -> Option<(Symbol<'_>, &str)> {
    fn token<'a>(raw: &mut &'a str) -> Option<&'a str> {
        let mut start = 0;
        while let Some(space) = raw[start..].find(' ') {
            let end = start + space;
            if raw.as_bytes().get(end + 1) == Some(&b' ') {
                start = end + 2;
            } else {
                let (token, rest) = raw.split_at(end);
                *raw = &rest[1..];
                return (!token.is_empty()).then_some(token);
            }
        }
        None
    }
    let scheme = token(&mut raw)?;
    let manager = token(&mut raw)?;
    let package = token(&mut raw)?;
    let version = token(&mut raw)?;
    (!scheme.starts_with("local") && !raw.is_empty()).then_some((
        Symbol {
            scheme,
            manager,
            package,
            descriptors: raw,
        },
        version,
    ))
}

#[derive(Default)]
struct SymbolIndex<'a> {
    exact: BTreeMap<&'a str, Option<&'a EntityRow>>,
    versions: BTreeMap<(&'a str, &'a str), Option<&'a str>>,
}

impl<'a> SymbolIndex<'a> {
    fn new(snapshot: &'a SnapshotModel) -> Self {
        let mut result = Self::default();
        for row in &snapshot.tables.entities {
            if let Some(raw) = row.symbol.as_deref() {
                result.record(raw, Some(row), row.member_of.is_some());
            }
        }
        for row in &snapshot.tables.externals {
            result.record(&row.symbol, None, false);
        }
        result
    }

    fn record(&mut self, raw: &'a str, row: Option<&'a EntityRow>, member: bool) {
        let Some((symbol, version)) = symbol_parts(raw) else {
            return;
        };
        self.versions
            .entry((symbol.manager, symbol.package))
            .and_modify(|seen| {
                if *seen != Some(version) {
                    *seen = None;
                }
            })
            .or_insert(Some(version));
        if !member {
            self.exact
                .entry(raw)
                .and_modify(|matched| *matched = None)
                .or_insert(row);
        }
    }

    fn version_advances(&self, opposite: &Self) -> BTreeMap<Symbol<'a>, Option<&'a EntityRow>> {
        let mut candidates = BTreeMap::new();
        for (&raw, &entity) in &self.exact {
            if opposite.exact.contains_key(raw) {
                continue;
            }
            let Some((symbol, _)) = symbol_parts(raw) else {
                continue;
            };
            let pkg = (symbol.manager, symbol.package);
            if self
                .versions
                .get(&pkg)
                .and_then(|version| *version)
                .is_some()
                && opposite
                    .versions
                    .get(&pkg)
                    .and_then(|version| *version)
                    .is_some()
            {
                candidates
                    .entry(symbol)
                    .and_modify(|candidate| *candidate = None)
                    .or_insert(entity);
            }
        }
        candidates
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Member<'a> {
    group: &'a str,
    file: &'a str,
    kind: Option<&'a str>,
    /// An edit moves ranges, so in a changed file they tell nothing.
    name: Option<Range>,
}

fn unchanged_file(previous: &SnapshotModel, current: &SnapshotModel, path: &str) -> bool {
    previous
        .file_row(path)
        .zip(current.file_row(path))
        .is_some_and(|(before, after)| before.sha256.eq_ignore_ascii_case(&after.sha256))
}

fn definition_pairs<'a>(
    previous: &'a SnapshotModel,
    current: &'a SnapshotModel,
) -> BTreeMap<&'a str, &'a str> {
    let left = SymbolIndex::new(previous);
    let right = SymbolIndex::new(current);
    let mut matched_groups = BTreeMap::new();
    let mut pairs = BTreeMap::new();
    let mut record = |before: &'a EntityRow, after: &'a EntityRow| {
        if before.group && after.group {
            matched_groups.insert(before.key.as_str(), after.key.as_str());
        } else if !before.group
            && !after.group
            && !before.r#virtual
            && !after.r#virtual
            && (before.key_stability.is_none() && after.key_stability.is_none()
                || before
                    .def
                    .as_ref()
                    .zip(after.def.as_ref())
                    .is_some_and(|(a, b)| {
                        a.file == b.file
                            && a.name == b.name
                            && unchanged_file(previous, current, &a.file)
                    }))
        {
            pairs.insert(before.key.as_str(), after.key.as_str());
        }
    };
    for (raw, before) in &left.exact {
        if let (Some(before), Some(Some(after))) = (before, right.exact.get(raw)) {
            record(before, after);
        }
    }
    let version_advances = right.version_advances(&left);
    for (symbol, before) in left.version_advances(&right) {
        if let (Some(before), Some(Some(after))) = (before, version_advances.get(&symbol)) {
            record(before, after);
        }
    }
    let members = |snapshot: &'a SnapshotModel, group_of: &dyn Fn(&'a str) -> Option<&'a str>| {
        let mut members = BTreeMap::new();
        for row in &snapshot.tables.entities {
            if let Some(group) = row.member_of.as_deref().and_then(group_of)
                && let Some(def) = &row.def
            {
                members
                    .entry(Member {
                        group,
                        file: &def.file,
                        kind: row.kind.as_deref(),
                        name: unchanged_file(previous, current, &def.file).then_some(def.name),
                    })
                    .and_modify(|key| *key = None)
                    .or_insert(Some(row.key.as_str()));
            }
        }
        members
    };
    let after = members(current, &Some);
    for (member, before) in members(previous, &|group| matched_groups.get(group).copied()) {
        if let (Some(before), Some(Some(after))) = (before, after.get(&member)) {
            pairs.insert(before, *after);
        }
    }
    pairs
}
