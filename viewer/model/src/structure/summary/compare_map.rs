use std::collections::{BTreeMap, BTreeSet};

use gosanja_schema::{
    diff::coverage::{ScopeIdentity, ScopedSide},
    position::Range,
    snapshot::{Layer, RefRole, scope_contains_file},
};

use super::map::{DirectionSites, MapProjection};
use super::{
    ComparisonIssue, FilterTally, FilteredDependency, ItemCounts, MapGrouping, MapItem, MapItemId,
    MapQuery, ReferenceFilter, SummaryView,
};
use crate::index::SnapshotModel;
use crate::structure::EdgeReferenceSite;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapChange {
    Added,
    Removed,
    Changed,
    SitesMoved,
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
    /// First visible path added, removed or edited within this item, in path order.
    pub first_changed_file: Option<&'a str>,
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
    pub sites_moved: Option<usize>,
}

#[derive(Debug)]
pub struct PairedMap<'a> {
    pub items: Vec<PairedMapItem<'a>>,
    pub directions: Vec<PairedMapDirection<'a>>,
    pub item_issues: Vec<ComparisonIssue<'a>>,
    pub direction_issues: Vec<ComparisonIssue<'a>>,
    pub cycle_issues: Vec<ComparisonIssue<'a>>,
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
    #[expect(
        clippy::too_many_lines,
        reason = "item, direction and cycle coverage share one map request"
    )]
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

        let item_layers: &[_] = if self.uses_snapshot_test_files(current) {
            &[Layer::Base, Layer::Build]
        } else {
            &[Layer::Base]
        };
        let mut item_issues = self.capture_issues(current, item_layers, false);
        let mut direction_issues = self.reference_issues(current, false, true);
        let mut cycle_issues = self.reference_issues(current, false, false);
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
            direction_issues.push(ComparisonIssue::PolicyModules);
        }
        if available != [true; 2] || self.basis() != current.basis() {
            item_issues.push(ComparisonIssue::ReferenceBasis);
        }
        if available != [true; 2] && self.basis() == current.basis() {
            direction_issues.push(ComparisonIssue::ReferenceBasis);
            cycle_issues.push(ComparisonIssue::ReferenceBasis);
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
        let snapshots = [self.summary.graph.snapshot, current.summary.graph.snapshot];
        let scoped = snapshots
            .iter()
            .any(|snapshot| snapshot.manifest().is_composite())
            .then_some(snapshots);
        let (mut directions, maximum_references) = compare_directions(
            before.directions,
            after.directions,
            available,
            query.filter.minimum_references,
            &DirectionBasis {
                issues: &direction_issues,
                scoped,
            },
            &mut hidden,
        );
        let before_change_filter = [items.len(), directions.len()];
        if !changes.is_empty() {
            let wanted =
                |change: Option<MapChange>| change.is_some_and(|kind| changes.contains(&kind));
            if item_issues.is_empty() {
                items.retain(|item| wanted(item.change));
            }
            directions.retain(|direction| direction.change.is_none() || wanted(direction.change));
        }
        let item_counts = counts(
            items
                .iter()
                .map(|item| ([&item.previous, &item.current], item.change)),
            |item| item.counts.files > 0,
            available,
            item_issues.is_empty(),
        );
        let direction_counts = counts(
            directions
                .iter()
                .map(|edge| ([&edge.previous, &edge.current], edge.change)),
            |edge| edge.references() > 0,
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
            cycle_issues,
            hidden,
            item_counts,
            direction_counts,
            maximum_references,
            test_files,
        }
    }
}

fn counts<'a, T: 'a>(
    rows: impl Iterator<Item = ([&'a MapObservation<T>; 2], Option<MapChange>)>,
    nonempty: impl Fn(&T) -> bool,
    available: [bool; 2],
    comparable: bool,
) -> PairedMapCounts {
    let mut values = [0; 2];
    let mut added = 0;
    let mut removed = 0;
    let mut changed = 0;
    let mut sites_moved = 0;
    for (observations, change) in rows {
        for (count, observation) in values.iter_mut().zip(observations) {
            *count +=
                usize::from(matches!(observation, MapObservation::Value(value) if nonempty(value)));
        }
        added += usize::from(change == Some(MapChange::Added));
        removed += usize::from(change == Some(MapChange::Removed));
        changed += usize::from(change == Some(MapChange::Changed));
        sites_moved += usize::from(change == Some(MapChange::SitesMoved));
    }
    PairedMapCounts {
        previous: available[0].then_some(values[0]),
        current: available[1].then_some(values[1]),
        added: comparable.then_some(added),
        removed: comparable.then_some(removed),
        changed: comparable.then_some(changed),
        sites_moved: comparable.then_some(sites_moved),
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
        .chain(before.items.keys())
        .chain(after.items.keys())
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
                    scope_gap: None,
                })
            };
            let [previous, current] = std::array::from_fn(|index| {
                observation(
                    available[index],
                    comparable,
                    recorded[index].is_some()
                        || selected[index].is_some_and(|item| item.scope_gap.is_some()),
                    || zero(selected[index]),
                )
            });
            let change = (comparable
                && !selected
                    .iter()
                    .flatten()
                    .any(|item| item.scope_gap.is_some()))
            .then(|| {
                compare_presence(
                    recorded[0].is_some(),
                    recorded[1].is_some(),
                    recorded[0] != recorded[1]
                        || selected[0].map(|item| item.counts)
                            != selected[1].map(|item| item.counts),
                )
            });
            let first_changed_file =
                change
                    .filter(|kind| *kind != MapChange::Retained)
                    .and_then(|_| {
                        let empty = BTreeSet::new();
                        recorded[0]
                            .unwrap_or(&empty)
                            .symmetric_difference(recorded[1].unwrap_or(&empty))
                            .map(|&(path, _)| path)
                            .find(|path| !old_hidden.contains(path) && !new_hidden.contains(path))
                    });
            Some(PairedMapItem {
                id,
                previous,
                current,
                change,
                first_changed_file,
            })
        })
        .collect()
}

type Directions<'a> = BTreeMap<(MapItemId<'a>, MapItemId<'a>), DirectionSites<'a>>;

struct DirectionBasis<'a, 'issues> {
    issues: &'issues [ComparisonIssue<'a>],
    scoped: Option<[&'a SnapshotModel; 2]>,
}

impl DirectionBasis<'_, '_> {
    fn comparable(&self, endpoints: [MapItemId<'_>; 2]) -> bool {
        let Some(snapshots) = self.scoped else {
            return self.issues.is_empty();
        };
        self.issues.iter().all(|issue| {
            let (ComparisonIssue::CaptureScope { path, adapter }
            | ComparisonIssue::Adapter { path, adapter }
            | ComparisonIssue::Indexer { path, adapter }
            | ComparisonIssue::Layer { path, adapter, .. }) = issue
            else {
                return false;
            };
            let path = *path;
            let adapter = *adapter;
            endpoints.iter().all(|endpoint| match endpoint {
                MapItemId::File(file) => snapshots.iter().all(|snapshot| {
                    snapshot.file_scope(file).is_none_or(|owner| {
                        ScopeIdentity::from(&snapshot.manifest().scopes[owner])
                            != ScopeIdentity { path, adapter }
                    })
                }),
                MapItemId::Directory(directory) => {
                    !scope_contains_file(path, directory)
                        && !scope_contains_file(directory, path)
                        && path != *directory
                }
                MapItemId::PolicyModule(_) | MapItemId::ModuleDirectory { .. } => false,
            })
        })
    }
}

fn compare_directions<'a>(
    mut before: Directions<'a>,
    mut after: Directions<'a>,
    available: [bool; 2],
    minimum: usize,
    basis: &DirectionBasis<'a, '_>,
    hidden: &mut FilterTally,
) -> (Vec<PairedMapDirection<'a>>, usize) {
    let keys: BTreeSet<_> = before.keys().chain(after.keys()).copied().collect();
    let scoped = basis
        .scoped
        .map(|snapshots| snapshots.map(|snapshot| ScopedSide::new(snapshot.manifest())));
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
            let comparable = basis.comparable([from, to]);
            let change = comparable.then(|| match (&old, &new) {
                (Some(old), Some(new)) if old.sites != new.sites => {
                    if let Some([before, after]) = &scoped {
                        let same_facts = |positions| {
                            scoped_reference_facts(&old.sites, before, positions)
                                .zip(scoped_reference_facts(&new.sites, after, positions))
                                .is_some_and(|(before, after)| before == after)
                        };
                        if same_facts(true) {
                            MapChange::Retained
                        } else if same_facts(false) {
                            MapChange::SitesMoved
                        } else {
                            MapChange::Changed
                        }
                    } else if same_reference_facts(&old.sites, &new.sites) {
                        MapChange::SitesMoved
                    } else {
                        MapChange::Changed
                    }
                }
                _ => compare_presence(old.is_some(), new.is_some(), false),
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

type EndpointIdentity<'a> = (ScopeIdentity<'a>, &'a str);
type ScopedReferenceFacts<'a> = (
    EndpointIdentity<'a>,
    EndpointIdentity<'a>,
    &'a str,
    Option<&'a str>,
    Option<&'a [RefRole]>,
    &'a str,
    bool,
    Option<(Range, Option<Range>)>,
);

fn scoped_reference_facts<'a>(
    sites: &[EdgeReferenceSite<'a>],
    side: &ScopedSide<'a>,
    positions: bool,
) -> Option<Vec<ScopedReferenceFacts<'a>>> {
    let endpoint = |key| Some((side.key_owner(key)?, side.local_key(key)?));
    let mut rows: Vec<_> = sites
        .iter()
        .map(|row| {
            Some((
                endpoint(row.from)?,
                endpoint(row.to)?,
                row.site.site.file(),
                row.site.target.map(|target| target.file),
                row.roles,
                row.provenance,
                row.site.test,
                positions.then(|| {
                    (
                        row.site.site.range(),
                        row.site.target.map(|target| target.range),
                    )
                }),
            ))
        })
        .collect::<Option<_>>()?;
    rows.sort_unstable();
    Some(rows)
}

type ReferenceFacts<'a> = (
    &'a str,
    &'a str,
    &'a str,
    Option<&'a str>,
    Option<&'a [RefRole]>,
    &'a str,
    bool,
);

fn same_reference_facts(old: &[EdgeReferenceSite<'_>], new: &[EdgeReferenceSite<'_>]) -> bool {
    fn facts<'a>(sites: &[EdgeReferenceSite<'a>]) -> Vec<ReferenceFacts<'a>> {
        let mut rows: Vec<_> = sites
            .iter()
            .map(|row| {
                (
                    row.from,
                    row.to,
                    row.site.site.file(),
                    row.site.target.map(|target| target.file),
                    row.roles,
                    row.provenance,
                    row.site.test,
                )
            })
            .collect();
        rows.sort_unstable();
        rows
    }

    old.len() == new.len() && facts(old) == facts(new)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::{DefinitionLocation, ReferenceSite};
    use gosanja_schema::position::Site;

    #[test]
    fn moving_reference_ranges_does_not_change_a_direction() {
        let source = |line| Site::new("a.rs", Range::new(line, 0, line, 1));
        let [one, two, three, four] = [1, 2, 3, 4].map(source);
        let edge = |site, to, line| EdgeReferenceSite {
            site: ReferenceSite {
                site,
                target: Some(DefinitionLocation {
                    file: "b.rs",
                    range: Range::new(line, 0, line, 1),
                }),
                test: false,
            },
            from: "a",
            to,
            roles: Some(&[RefRole::Read]),
            provenance: "core:reference-in-body",
        };
        let before = [edge(&one, "b", 1), edge(&two, "b", 1), edge(&three, "c", 2)];
        let shifted = [
            edge(&two, "b", 2),
            edge(&three, "b", 2),
            edge(&four, "c", 3),
        ];
        let key = (MapItemId::File("a.rs"), MapItemId::File("b.rs"));
        let projection = |sites: &[_]| {
            BTreeMap::from([(
                key,
                DirectionSites {
                    after_tests: sites.len(),
                    sites: sites.to_vec(),
                },
            )])
        };
        let compare = |current: &[_]| {
            compare_directions(
                projection(&before),
                projection(current),
                [true; 2],
                0,
                &DirectionBasis {
                    issues: &[],
                    scoped: None,
                },
                &mut FilterTally::default(),
            )
            .0[0]
                .change
        };
        assert_eq!(compare(&before), Some(MapChange::Retained));
        assert_eq!(compare(&shifted), Some(MapChange::SitesMoved));
        let target_moved = [edge(&one, "b", 3), edge(&two, "b", 3), edge(&three, "c", 2)];
        assert_eq!(compare(&target_moved), Some(MapChange::SitesMoved));
        let mut replaced = shifted;
        replaced[1].to = "c";
        assert_eq!(compare(&replaced), Some(MapChange::Changed));
        let mut changed_role = shifted;
        changed_role[0].roles = Some(&[RefRole::Write]);
        assert_eq!(compare(&changed_role), Some(MapChange::Changed));
        let mut changed_origin = shifted;
        changed_origin[0].provenance = "fixture:other";
        assert_eq!(compare(&changed_origin), Some(MapChange::Changed));
        let mut changed_test = shifted;
        changed_test[0].site.test = true;
        assert_eq!(compare(&changed_test), Some(MapChange::Changed));
        assert_eq!(compare(&shifted[..2]), Some(MapChange::Changed));
    }
}
