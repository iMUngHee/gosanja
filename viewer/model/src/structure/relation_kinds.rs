use std::collections::{BTreeMap, BTreeSet};

use gosanja_schema::snapshot::{Layer, Package, Rel};
use gosanja_structure_graph::Counts;

use crate::coverage::CoverageSlice;
use crate::index::Relation;
use crate::snapshot_evidence::SnapshotEvidence;
use crate::{CoverageIssue, CoverageStatus, LayerEvidence, SnapshotModel};

use super::projection::add;
use super::tree::Tree;
use super::{NodeId, SelectionCount, StructureError, TestView};

/// Category of an existing reference based on its target's recorded kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReferenceKind {
    Type,
    Constant,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceKindCount<'a> {
    pub kind: ReferenceKind,
    pub counts: SelectionCount,
    pub recorded_kinds: Vec<&'a str>,
}

/// Coverage of call facts across the snapshot's manifest scopes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallFactsStatus {
    Complete,
    Partial,
    Absent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallFacts<'a> {
    pub status: CallFactsStatus,
    pub layers: Vec<LayerEvidence<'a>>,
    pub limitations: usize,
    /// At least one call row was observed, including rows from the syntax layer.
    pub observed_call_rows: bool,
}

#[derive(Debug)]
pub(super) struct CallCoverage {
    status: CallFactsStatus,
    limitations: usize,
    observed_call_rows: bool,
}

impl CallCoverage {
    fn from_snapshot(snapshot: &SnapshotModel) -> Self {
        let observed_call_rows = snapshot.relations.iter().any(|row| row.rel == Rel::Call);
        let coverage = snapshot.coverage(
            &snapshot.all_scopes(),
            &[Layer::Calls],
            CoverageSlice {
                // Syntax can record a call without a calls-layer result.
                observed: observed_call_rows,
                ..CoverageSlice::default()
            },
        );
        let status = match coverage.status {
            CoverageStatus::Recorded => CallFactsStatus::Complete,
            CoverageStatus::Partial => CallFactsStatus::Partial,
            CoverageStatus::Unavailable => CallFactsStatus::Absent,
        };
        let limitations = coverage
            .issues
            .iter()
            .filter(|issue| matches!(issue, CoverageIssue::Gap { .. }))
            .count();
        Self {
            status,
            limitations,
            observed_call_rows,
        }
    }

    pub fn facts<'a>(&self, snapshot: &'a SnapshotModel) -> CallFacts<'a> {
        let layers = snapshot
            .order
            .scopes
            .iter()
            .flat_map(|&index| {
                let scope = &snapshot.manifest.scopes[index];
                [
                    LayerEvidence {
                        scope: &scope.path,
                        layer: Layer::Syntax,
                        state: scope.layers.syntax,
                    },
                    LayerEvidence {
                        scope: &scope.path,
                        layer: Layer::Calls,
                        state: scope.layers.calls,
                    },
                ]
            })
            .collect();
        CallFacts {
            status: self.status,
            layers,
            limitations: self.limitations,
            observed_call_rows: self.observed_call_rows,
        }
    }
}

/// Number of independently recorded call and implementation rows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RelationFactCounts {
    pub calls: SelectionCount,
    pub implements: SelectionCount,
}

/// Placed directions whose reference edge is hidden or absent in this view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UnmappedRelationDirections {
    pub without_references: RelationDirectionCounts,
    pub reference_edge_hidden: RelationDirectionCounts,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RelationDirectionCounts {
    pub directions: SelectionCount,
    pub facts: RelationFactCounts,
}

/// Recorded facts attributed to a scope despite an unknown endpoint placement.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UnplacedRelationFacts {
    pub source: RelationFactCounts,
    pub target: RelationFactCounts,
    pub root: RelationFactCounts,
}

/// Recorded calls or implementations targeting one external definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExternalRelation<'a> {
    pub key: &'a str,
    pub symbol: &'a str,
    pub package: &'a Package,
    pub facts: RelationFactCounts,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ExternalRelationsPage<'a> {
    pub items: Vec<ExternalRelation<'a>>,
    pub facts: RelationFactCounts,
    pub next_offset: Option<usize>,
}

impl RelationDirectionCounts {
    pub(super) fn record(&mut self, facts: RelationFactCounts) {
        let shown = usize::from(facts.calls.shown > 0 || facts.implements.shown > 0);
        self.directions.add(SelectionCount {
            shown,
            hidden: 1 - shown,
        });
        self.facts.calls.add(facts.calls);
        self.facts.implements.add(facts.implements);
    }
}

pub(super) fn reference_counts<'a>(
    references: SelectionCount,
    types: SelectionCount,
    constants: SelectionCount,
    recorded_kinds: &BTreeSet<(ReferenceKind, &'a str)>,
) -> Result<[ReferenceKindCount<'a>; 3], StructureError> {
    let remainder = |total: usize, types, constants| {
        total
            .checked_sub(types)
            .and_then(|count| count.checked_sub(constants))
            .ok_or(StructureError::InvalidReferenceKindCounts)
    };
    let other = SelectionCount {
        shown: remainder(references.shown, types.shown, constants.shown)?,
        hidden: remainder(references.hidden, types.hidden, constants.hidden)?,
    };
    Ok([
        (ReferenceKind::Type, types),
        (ReferenceKind::Constant, constants),
        (ReferenceKind::Other, other),
    ]
    .map(|(kind, counts)| ReferenceKindCount {
        kind,
        counts,
        recorded_kinds: recorded_kinds
            .iter()
            .filter_map(|&(category, name)| (category == kind).then_some(name))
            .collect(),
    }))
}

pub(super) fn reference_kind(kind: Option<&str>) -> ReferenceKind {
    match kind.and_then(|kind| kind.split_once(':').map(|(_, name)| name)) {
        Some(
            "associated-type" | "class" | "enum" | "interface" | "struct" | "trait" | "type"
            | "type-alias" | "type-parameter" | "union",
        ) => ReferenceKind::Type,
        Some("constant") => ReferenceKind::Constant,
        _ => ReferenceKind::Other,
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub(super) struct RecordedRelationFacts {
    pub calls: Counts,
    pub implements: Counts,
}

impl RecordedRelationFacts {
    fn record(&mut self, relation: Rel, test: bool) {
        let bucket = match relation {
            Rel::Call => &mut self.calls,
            Rel::Implements => &mut self.implements,
            _ => unreachable!("only call and implementation rows have independent counts"),
        };
        bucket.recorded += 1;
        bucket.production += usize::from(!test);
    }

    pub fn add(&mut self, other: Self) {
        add(&mut self.calls, other.calls);
        add(&mut self.implements, other.implements);
    }

    pub fn select(self, tests: TestView) -> RelationFactCounts {
        RelationFactCounts {
            calls: SelectionCount::from_counts(self.calls, tests),
            implements: SelectionCount::from_counts(self.implements, tests),
        }
    }
}

#[derive(Debug)]
pub(super) struct RelationProjection {
    pub pairs: BTreeMap<(NodeId, NodeId), RecordedRelationFacts>,
    pub external: BTreeMap<(NodeId, usize), RecordedRelationFacts>,
    pub external_totals: Vec<RecordedRelationFacts>,
    pub unplaced: Vec<UnplacedFacts>,
    pub call_coverage: CallCoverage,
}

#[derive(Debug, Default, Clone, Copy)]
pub(super) struct UnplacedFacts {
    source: RecordedRelationFacts,
    target: RecordedRelationFacts,
    root: RecordedRelationFacts,
}

impl UnplacedFacts {
    pub fn select(self, tests: TestView) -> UnplacedRelationFacts {
        UnplacedRelationFacts {
            source: self.source.select(tests),
            target: self.target.select(tests),
            root: self.root.select(tests),
        }
    }
}

impl RelationProjection {
    pub fn new(
        snapshot: &SnapshotModel,
        tree: &Tree,
        evidence: &SnapshotEvidence<'_>,
        placements: &[Option<NodeId>],
    ) -> Self {
        let mut projection = Self {
            pairs: BTreeMap::new(),
            external: BTreeMap::new(),
            external_totals: vec![RecordedRelationFacts::default(); tree.nodes.len()],
            unplaced: vec![UnplacedFacts::default(); tree.nodes.len()],
            call_coverage: CallCoverage::from_snapshot(snapshot),
        };
        for row in snapshot
            .relations
            .iter()
            .filter(|row| matches!(row.rel, Rel::Call | Rel::Implements))
        {
            let spot = recorded_origin(row);
            let from = if let Some((path, _)) = spot {
                snapshot.file_index(path).map(|index| tree.files[index])
            } else {
                placements[row.from as usize]
            };
            let to = placements.get(row.to as usize).copied().flatten();
            let test = evidence.relation_endpoints_are_test(row)
                || from.is_some_and(|id| tree.nodes[id.0].files.production == 0)
                || to.is_some_and(|id| tree.nodes[id.0].files.production == 0)
                || spot.is_some_and(|(path, line)| evidence.site_is_test(path, line));
            match (from, to) {
                (Some(from), Some(to)) => {
                    projection
                        .pairs
                        .entry((from, to))
                        .or_default()
                        .record(row.rel, test);
                }
                (Some(from), None) => {
                    if let Some(external) = (row.to as usize).checked_sub(placements.len()) {
                        projection
                            .external
                            .entry((from, external))
                            .or_default()
                            .record(row.rel, test);
                        projection.external_totals[from.0].record(row.rel, test);
                    } else {
                        projection.unplaced[from.0].source.record(row.rel, test);
                    }
                }
                (None, Some(to)) => projection.unplaced[to.0].target.record(row.rel, test),
                (None, None) => projection.unplaced[0].root.record(row.rel, test),
            }
        }
        for id in (1..tree.nodes.len()).rev() {
            let parent = tree.nodes[id].parent.expect("non-root nodes have a parent");
            let external = projection.external_totals[id];
            projection.external_totals[parent.0].add(external);
            let unmapped = projection.unplaced[id];
            projection.unplaced[parent.0].source.add(unmapped.source);
            projection.unplaced[parent.0].target.add(unmapped.target);
        }
        projection
    }
}

fn recorded_origin(row: &Relation) -> Option<(&str, Option<u32>)> {
    row.sites
        .as_deref()
        .and_then(|sites| sites.first())
        .map(|site| (site.file(), Some(site.range().start().0)))
        .or_else(|| {
            row.evidence.iter().flatten().find_map(|observation| {
                Some((observation.file.as_deref()?, Some(observation.line?)))
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_reference_breakdown_reports_a_count_error() {
        let counts = reference_counts(
            SelectionCount {
                shown: 1,
                hidden: 0,
            },
            SelectionCount {
                shown: 1,
                hidden: 0,
            },
            SelectionCount {
                shown: 1,
                hidden: 0,
            },
            &BTreeSet::new(),
        );
        assert_eq!(counts, Err(StructureError::InvalidReferenceKindCounts));
    }
}
