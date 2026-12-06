use std::collections::{BTreeMap, BTreeSet};

use gosanja_schema::snapshot::Layer;

use super::map::{DirectionSites, MapProjection};
use super::{
    ComparisonIssue, FilterTally, FilteredDependency, ItemCounts, MapGrouping, MapItem, MapItemId,
    MapQuery, ReferenceBasis, ReferenceFilter, SummaryView,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapChange {
    Added,
    Removed,
    Changed,
    Retained,
}

/// A measured value (including zero), a recorded absence, or unavailable evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MapObservation<T> {
    Value(T),
    Absent,
    Unavailable,
}

#[derive(Debug)]
pub struct PairedMapItem<'a> {
    pub id: MapItemId<'a>,
    pub previous: MapObservation<MapItem<'a>>,
    pub current: MapObservation<MapItem<'a>>,
    pub change: Option<MapChange>,
}

#[derive(Debug)]
pub struct PairedMapDirection<'a> {
    pub from: MapItemId<'a>,
    pub to: MapItemId<'a>,
    pub previous: MapObservation<FilteredDependency<'a>>,
    pub current: MapObservation<FilteredDependency<'a>>,
    pub change: Option<MapChange>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PairedMapCounts {
    pub previous: Option<usize>,
    pub current: Option<usize>,
    pub added: Option<usize>,
    pub removed: Option<usize>,
    pub changed: Option<usize>,
}

#[derive(Debug)]
pub struct PairedMap<'a> {
    pub items: Vec<PairedMapItem<'a>>,
    pub directions: Vec<PairedMapDirection<'a>>,
    pub item_issues: Vec<ComparisonIssue<'a>>,
    pub direction_issues: Vec<ComparisonIssue<'a>>,
    pub hidden: FilterTally,
    pub hidden_change_items: usize,
    pub hidden_change_directions: usize,
    pub item_counts: PairedMapCounts,
    pub direction_counts: PairedMapCounts,
    pub maximum_references: usize,
    pub test_files: [bool; 2],
}

impl SummaryView<'_, '_> {
    /// Pairs the same typed items and ordered directions from the two projections.
    #[must_use]
    pub fn compare_map<'a>(
        &'a self,
        current: &'a SummaryView<'_, '_>,
        query: MapQuery<'_>,
    ) -> PairedMap<'a> {
        self.compare_map_changes(current, query, &[])
    }

    /// Applies the requested change kinds after projection and reference filters.
    #[must_use]
    pub fn compare_map_changes<'a>(
        &'a self,
        current: &'a SummaryView<'_, '_>,
        query: MapQuery<'_>,
        changes: &[MapChange],
    ) -> PairedMap<'a> {
        let test_files = [
            self.summary.test_files_available(),
            current.summary.test_files_available(),
        ];
        let test_filter = [self.filter, current.filter];
        let available = std::array::from_fn(|i| {
            test_filter[i] != ReferenceFilter::ExcludeTests || test_files[i]
        });

        let mut item_issues = self.capture_issues(current, &[Layer::Base], false);
        if query.grouping == MapGrouping::PolicyModules
            && !self
                .summary
                .modules
                .iter()
                .map(|(name, m)| (name, &m.declaration))
                .eq(current
                    .summary
                    .modules
                    .iter()
                    .map(|(name, m)| (name, &m.declaration)))
        {
            item_issues.push(ComparisonIssue::PolicyModules);
        }
        if available != [true; 2] || self.basis() != current.basis() {
            item_issues.push(ComparisonIssue::ReferenceBasis);
        }
        let mut direction_issues = item_issues.clone();
        if [self.basis(), current.basis()].contains(&ReferenceBasis::SnapshotTestFiles) {
            direction_issues.extend(
                self.capture_issues(current, &[Layer::Build], false)
                    .into_iter()
                    .filter(|issue| matches!(issue, ComparisonIssue::Layer { .. })),
            );
        }

        let [before, after] = [self.map_projection(query), current.map_projection(query)];
        let mut hidden = FilterTally::default();
        let mut items = compare_items(
            self,
            current,
            &before,
            &after,
            available,
            item_issues.is_empty(),
            &mut hidden,
        );
        let (mut directions, maximum_references) = compare_directions(
            before.directions,
            after.directions,
            available,
            query.filter.minimum_references,
            direction_issues.is_empty(),
            &mut hidden,
        );
        let before_change_filter = [items.len(), directions.len()];
        if !changes.is_empty() {
            let wanted =
                |change: Option<MapChange>| change.is_some_and(|kind| changes.contains(&kind));
            items.retain(|item| wanted(item.change));
            directions.retain(|direction| wanted(direction.change));
        }
        let item_counts = counts(
            items.iter().map(|item| {
                (
                    [
                        matches!(item.previous, MapObservation::Value(map_item) if map_item.counts.files > 0),
                        matches!(item.current, MapObservation::Value(map_item) if map_item.counts.files > 0),
                    ],
                    item.change,
                )
            }),
            available,
            item_issues.is_empty(),
        );
        let direction_counts = counts(
            directions.iter().map(|direction| {
                (
                    [
                        matches!(&direction.previous, MapObservation::Value(edge) if edge.references() > 0),
                        matches!(&direction.current, MapObservation::Value(edge) if edge.references() > 0),
                    ],
                    direction.change,
                )
            }),
            available,
            direction_issues.is_empty(),
        );
        PairedMap {
            hidden_change_items: before_change_filter[0] - items.len(),
            hidden_change_directions: before_change_filter[1] - directions.len(),
            items,
            directions,
            item_issues,
            direction_issues,
            hidden,
            item_counts,
            direction_counts,
            maximum_references,
            test_files,
        }
    }
}

fn counts(
    rows: impl Iterator<Item = ([bool; 2], Option<MapChange>)>,
    available: [bool; 2],
    comparable: bool,
) -> PairedMapCounts {
    let mut values = [0; 2];
    let mut added = 0;
    let mut removed = 0;
    let mut changed = 0;
    for ([previous, current], change) in rows {
        values[0] += usize::from(previous);
        values[1] += usize::from(current);
        added += usize::from(change == Some(MapChange::Added));
        removed += usize::from(change == Some(MapChange::Removed));
        changed += usize::from(change == Some(MapChange::Changed));
    }
    PairedMapCounts {
        previous: available[0].then_some(values[0]),
        current: available[1].then_some(values[1]),
        added: comparable.then_some(added),
        removed: comparable.then_some(removed),
        changed: comparable.then_some(changed),
    }
}

type Contents<'a> = BTreeMap<MapItemId<'a>, BTreeSet<(&'a str, &'a str)>>;

fn item_contents<'a>(
    view: &'a SummaryView<'_, '_>,
    projection: &MapProjection<'a>,
) -> (Contents<'a>, BTreeSet<&'a str>) {
    let mut contents = Contents::new();
    let mut filtered = BTreeSet::new();
    let snapshot = view.summary.graph.snapshot;
    for (&node, keys) in &projection.paths {
        let path = view.summary.path(node);
        let file = snapshot
            .file_row(path)
            .expect("projection contains indexed files");
        if !view.includes(node) {
            filtered.insert(path);
        }
        for &id in keys {
            contents
                .entry(id)
                .or_default()
                .insert((path, file.sha256.as_str()));
        }
    }
    (contents, filtered)
}

fn compare_items<'a>(
    previous: &'a SummaryView<'_, '_>,
    current: &'a SummaryView<'_, '_>,
    before: &MapProjection<'a>,
    after: &MapProjection<'a>,
    available: [bool; 2],
    comparable: bool,
    hidden: &mut FilterTally,
) -> Vec<PairedMapItem<'a>> {
    let [(old_contents, old_hidden), (new_contents, new_hidden)] = [
        item_contents(previous, before),
        item_contents(current, after),
    ];
    let old_paths: BTreeSet<_> = old_contents
        .values()
        .flatten()
        .map(|&(path, _)| path)
        .collect();
    let new_paths: BTreeSet<_> = new_contents
        .values()
        .flatten()
        .map(|&(path, _)| path)
        .collect();
    hidden.tests.files = old_hidden.intersection(&new_hidden).count()
        + old_hidden.difference(&new_paths).count()
        + new_hidden.difference(&old_paths).count();

    let keys: BTreeSet<_> = old_contents
        .keys()
        .chain(new_contents.keys())
        .copied()
        .collect();
    keys.into_iter()
        .filter_map(|id| {
            let selected = [
                before.items.get(&id).copied(),
                after.items.get(&id).copied(),
            ];
            if !selected
                .iter()
                .zip(available)
                .any(|(item, available)| item.is_some() && available)
            {
                return None;
            }
            let recorded = [old_contents.get(&id), new_contents.get(&id)];
            let zero = |item: Option<MapItem<'a>>| {
                item.unwrap_or(MapItem {
                    id,
                    parent: None,
                    expanded: false,
                    counts: ItemCounts::default(),
                })
            };
            let [previous, current] = std::array::from_fn(|index| {
                observation(
                    available[index],
                    comparable,
                    recorded[index].is_some(),
                    || zero(selected[index]),
                )
            });
            let change = comparable.then(|| {
                compare_presence(
                    recorded[0].is_some(),
                    recorded[1].is_some(),
                    recorded[0] != recorded[1]
                        || selected[0].map(|item| item.counts)
                            != selected[1].map(|item| item.counts),
                )
            });
            Some(PairedMapItem {
                id,
                previous,
                current,
                change,
            })
        })
        .collect()
}

type Directions<'a> = BTreeMap<(MapItemId<'a>, MapItemId<'a>), DirectionSites<'a>>;

fn compare_directions<'a>(
    mut before: Directions<'a>,
    mut after: Directions<'a>,
    available: [bool; 2],
    minimum: usize,
    comparable: bool,
    hidden: &mut FilterTally,
) -> (Vec<PairedMapDirection<'a>>, usize) {
    let keys: BTreeSet<_> = before.keys().chain(after.keys()).copied().collect();
    let mut maximum = 0;
    let directions = keys
        .into_iter()
        .filter_map(|(from, to)| {
            let mut sides = [before.remove(&(from, to)), after.remove(&(from, to))];
            let observed = |matches: fn(&DirectionSites<'a>) -> bool| {
                sides
                    .iter()
                    .zip(available)
                    .any(|(side, available)| available && side.as_ref().is_some_and(matches))
            };
            if !observed(|side| side.after_tests > 0) {
                if !sides
                    .iter()
                    .zip(available)
                    .any(|(side, available)| !available && side.is_some())
                {
                    hidden.tests.dependencies += 1;
                }
                return None;
            }
            if !observed(|side| !side.sites.is_empty()) {
                hidden.roles.dependencies += 1;
                return None;
            }
            let references = sides
                .iter()
                .zip(available)
                .filter_map(|(side, available)| available.then_some(side.as_ref()).flatten())
                .map(|side| side.sites.len())
                .max()
                .unwrap_or(0);
            maximum = maximum.max(references);
            if references < minimum {
                hidden.minimum_references.dependencies += 1;
                return None;
            }
            for side in sides.iter_mut().flatten() {
                side.sites.sort();
            }
            let [old, new] = sides;
            let change = comparable.then(|| {
                compare_presence(
                    old.is_some(),
                    new.is_some(),
                    old.as_ref()
                        .zip(new.as_ref())
                        .is_some_and(|(old, new)| old.sites != new.sites),
                )
            });
            let side_observation = |side: Option<DirectionSites<'a>>, available: bool| {
                observation(available, comparable, side.is_some(), || {
                    FilteredDependency {
                        from,
                        to,
                        sites: side.map_or_else(Vec::new, |side| side.sites),
                    }
                })
            };
            let previous = side_observation(old, available[0]);
            let current = side_observation(new, available[1]);
            Some(PairedMapDirection {
                from,
                to,
                previous,
                current,
                change,
            })
        })
        .collect();
    (directions, maximum)
}

fn observation<T>(
    available: bool,
    comparable: bool,
    recorded: bool,
    observed: impl FnOnce() -> T,
) -> MapObservation<T> {
    if !available {
        MapObservation::Unavailable
    } else if recorded {
        MapObservation::Value(observed())
    } else if comparable {
        MapObservation::Absent
    } else {
        MapObservation::Unavailable
    }
}

fn compare_presence(previous: bool, current: bool, different: bool) -> MapChange {
    match (previous, current, different) {
        (false, true, _) => MapChange::Added,
        (true, false, _) => MapChange::Removed,
        (_, _, true) => MapChange::Changed,
        _ => MapChange::Retained,
    }
}
