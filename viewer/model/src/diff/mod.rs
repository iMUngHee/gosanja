//! Coverage-aware views of a diff and its two recorded snapshot sides.

mod impact;
mod load;
mod modules;

use std::collections::{BTreeMap, BTreeSet};

use crate::query::page_window;
use crate::snapshot_evidence::SnapshotEvidence;
use crate::{LoadError, PageRequest, SnapshotModel};
use gosanja_schema::diff::{
    CandidateRow, Counts, EntityCounts, EntityRow, Excluded, ExternalRow, Manifest, RelationRow,
};
use gosanja_schema::position::Range;
use gosanja_schema::snapshot::{LayerState, Layers, RefRole};

pub use crate::snapshot_evidence::{TestEvidence, TestPath, TestView};
pub use impact::{
    Anchor, CandidateEvidence, CandidateHold, CandidatePeer, EntityImpact, EntitySide, Observation,
    SurfaceClassification, VisibilityMatch, VisibilityRule,
};
pub use load::{DiffBuilder, DiffTable};
pub use modules::{
    ClusterDependency, EdgePolicy, ModuleEdge, ModuleId, ModuleNode, ModuleProfile,
    ModuleReference, ModuleRule, ModuleTotals, TreemapEntity,
};

/// Optional caller policies. The default applies no language-specific classification.
#[derive(Debug, Clone, Default)]
pub struct DiffOptions {
    pub modules: ModuleProfile,
    pub visibility: Vec<VisibilityRule>,
    pub test_paths: Vec<TestPath>,
}

/// One of the measured snapshot sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareSide {
    Old,
    New,
}

impl CompareSide {
    const fn index(self) -> usize {
        match self {
            Self::Old => 0,
            Self::New => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImpactKind {
    PublicSurface,
    ModuleDependencies,
    RenameCandidates,
    Internal,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiffFilter {
    pub module: Option<ModuleId>,
    pub tests: TestView,
    pub exclude_lines_outline_only: bool,
    pub exclude_held_candidates: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityChange {
    Unchanged,
    Added,
    Removed,
    Changed,
    Rekeyed,
}

impl EntityChange {
    const fn of(row: &EntityRow) -> Self {
        match row {
            EntityRow::Added { .. } => Self::Added,
            EntityRow::Removed { .. } => Self::Removed,
            EntityRow::Changed { .. } => Self::Changed,
            EntityRow::Rekeyed { .. } => Self::Rekeyed,
        }
    }

    fn count(self, totals: &mut EntityCounts) {
        match self {
            Self::Unchanged => {}
            Self::Added => totals.added += 1,
            Self::Removed => totals.removed += 1,
            Self::Changed => totals.changed += 1,
            Self::Rekeyed => totals.rekeyed += 1,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VisibilityCounts {
    pub unfiltered: usize,
    pub matching: usize,
    pub excluded: usize,
    /// Predicate matches before intersecting filters. These can overlap.
    pub test_only: usize,
    pub lines_outline_only: usize,
    pub held_candidates: usize,
    /// Entity rows without a caller visibility classification, before filtering.
    pub unclassified: usize,
    /// Unclassified entity rows retained by the applied filters.
    pub matching_unclassified: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideCoverage {
    pub layers: Layers,
    pub gaps: BTreeMap<String, u64>,
    pub selected_gap_rows: usize,
    pub missing_test_build_evidence: bool,
}

/// Observation limits are independent of the presence and length of result rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffCoverage {
    pub old: SideCoverage,
    pub new: SideCoverage,
    pub not_compared: Vec<Excluded>,
    pub unassigned_reference_rows: [usize; 2],
    /// Visible entity pairs or unpaired rows with no module on either side.
    pub unassigned_entities: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageChanges {
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffOverview {
    pub raw_counts: Counts,
    pub entity_counts: EntityCounts,
    pub entity_visibility: VisibilityCounts,
    pub recorded_packages: PackageChanges,
    pub selected_packages: Option<PackageChanges>,
    pub candidate_rows: usize,
    pub candidate_groups: usize,
    pub held_candidates: usize,
    pub modules: VisibilityCounts,
    pub changed_edges: usize,
    pub edges: VisibilityCounts,
    pub reverse_edges: usize,
    pub coverage: DiffCoverage,
}

#[derive(Debug, PartialEq, Eq)]
pub struct DiffPage<'a, T> {
    pub items: Vec<T>,
    pub visibility: VisibilityCounts,
    pub coverage: &'a DiffCoverage,
    pub next_offset: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffQueryError {
    InvalidLimit,
    UnknownModule,
    UnknownCandidate,
}

impl std::fmt::Display for DiffQueryError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidLimit => "limit must be between 1 and 200",
            Self::UnknownModule => "module is not recorded in this diff",
            Self::UnknownCandidate => "candidate is not recorded in this diff",
        })
    }
}

impl std::error::Error for DiffQueryError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawDiffRow<'a> {
    Entity(&'a EntityRow),
    External(&'a ExternalRow),
    Relation(&'a RelationRow),
    Candidate(&'a CandidateRow),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImpactRow<'a> {
    Entity(&'a EntityImpact),
    Module(&'a ModuleEdge),
    Candidate(&'a CandidateEvidence),
}

#[derive(Clone, Copy, Default)]
struct Tags {
    test_only: bool,
    lines_outline_only: bool,
    held_candidate: bool,
    surface: Option<SurfaceClassification>,
}

impl Tags {
    const fn visible(self, filter: DiffFilter) -> bool {
        filter.tests.accepts(self.test_only)
            && !(filter.exclude_lines_outline_only && self.lines_outline_only)
            && !(filter.exclude_held_candidates && self.held_candidate)
    }
}

/// Owned release projections built from a diff packet and two snapshot models.
#[derive(Debug)]
pub struct DiffModel {
    manifest: Manifest,
    tables: load::Tables,
    impacts: Vec<EntityImpact>,
    candidates: Vec<CandidateEvidence>,
    graph: modules::Graph,
    coverage: [DiffCoverage; 2],
    languages: [Vec<String>; 2],
}

impl DiffModel {
    fn build(
        manifest: Manifest,
        tables: load::Tables,
        pairs: &[load::Pair],
        snapshots: [&SnapshotModel; 2],
        options: &DiffOptions,
    ) -> Result<Self, LoadError> {
        let sides = snapshots.map(|snapshot| SnapshotEvidence::new(snapshot, &options.test_paths));
        let mut graph = modules::Graph::build(&sides, &options.modules, pairs)?;
        let impacts = impact::entities(&tables, pairs, &sides, &mut graph, &options.visibility);
        let candidates = impact::candidates(&tables.candidates, &sides, &graph);
        let coverage = [TestView::Include, TestView::HideTests].map(|test_view| {
            let side = |i: usize| {
                let recorded = [&manifest.old, &manifest.new][i];
                let layers = recorded.layers.unwrap_or_else(|| {
                    let scopes = &snapshots[i].manifest.scopes;
                    let common = |state: fn(Layers) -> LayerState| {
                        let Some(first) = scopes.first().map(|scope| state(scope.layers)) else {
                            return LayerState::Unknown;
                        };
                        if scopes.iter().all(|scope| state(scope.layers) == first) {
                            first
                        } else {
                            LayerState::Unknown
                        }
                    };
                    Layers {
                        base: common(|layers| layers.base),
                        syntax: common(|layers| layers.syntax),
                        calls: common(|layers| layers.calls),
                        build: common(|layers| layers.build),
                    }
                });
                SideCoverage {
                    layers,
                    gaps: recorded.gaps.clone(),
                    selected_gap_rows: sides[i].gap_count(test_view),
                    missing_test_build_evidence: layers.build != LayerState::Present,
                }
            };
            DiffCoverage {
                old: side(0),
                new: side(1),
                not_compared: manifest.not_compared.clone(),
                unassigned_reference_rows: graph.unassigned(test_view),
                unassigned_entities: graph.unassigned_entities[test_view.index()],
            }
        });
        graph.filtered_packages = modules::filtered_packages(&sides, &manifest.not_compared);
        let languages = snapshots.map(|snapshot| {
            snapshot
                .tables
                .files
                .iter()
                .filter_map(|file| file.language.as_deref())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .map(str::to_owned)
                .collect()
        });
        Ok(Self {
            manifest,
            tables,
            impacts,
            candidates,
            graph,
            coverage,
            languages,
        })
    }

    #[must_use]
    pub const fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// The file languages recorded in the Old and New snapshot bundles.
    #[must_use]
    pub fn languages(&self) -> &[Vec<String>; 2] {
        &self.languages
    }

    #[must_use]
    pub const fn coverage(&self, view: TestView) -> &DiffCoverage {
        &self.coverage[view.index()]
    }

    #[must_use]
    pub fn overview(&self, view: TestView) -> DiffOverview {
        let mut entity_counts = EntityCounts::default();
        let mut entity_visibility = VisibilityCounts::default();
        for row in &self.impacts {
            let visible = view.accepts(row.test_only);
            record_count(&mut entity_visibility, row.tags(), visible);
            if visible {
                row.change.count(&mut entity_counts);
            }
        }
        let recorded_packages = PackageChanges {
            added: self.manifest.packages_added.clone(),
            removed: self.manifest.packages_removed.clone(),
        };
        let selected_packages = match view {
            TestView::Include => Some(recorded_packages.clone()),
            TestView::HideTests => self.graph.filtered_packages.clone(),
        };
        let candidates: Vec<_> = self
            .candidates
            .iter()
            .filter(|r| view.accepts(r.test_only))
            .collect();
        let groups = candidates
            .iter()
            .map(|r| r.old.canonical_key.as_str())
            .collect::<BTreeSet<_>>();
        DiffOverview {
            raw_counts: self.manifest.counts.clone(),
            entity_counts,
            entity_visibility,
            recorded_packages,
            selected_packages,
            candidate_rows: candidates.len(),
            candidate_groups: groups.len(),
            held_candidates: candidates.iter().filter(|r| !r.held.is_empty()).count(),
            modules: self.graph.module_counts(view),
            changed_edges: self
                .graph
                .edges
                .iter()
                .filter(|r| r.present(view) && r.delta(view) != 0)
                .count(),
            edges: self.graph.edge_counts(view),
            reverse_edges: self
                .graph
                .edges
                .iter()
                .filter(|r| r.present(view) && r.reverse)
                .count(),
            coverage: self.coverage(view).clone(),
        }
    }

    /// Reads any accepted wire row. No presentation filters are applied.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid page limit.
    pub fn raw_rows(
        &self,
        table: DiffTable,
        request: PageRequest,
    ) -> Result<DiffPage<'_, RawDiffRow<'_>>, DiffQueryError> {
        match table {
            DiffTable::Entities => {
                self.raw_page(self.tables.entities.iter().map(RawDiffRow::Entity), request)
            }
            DiffTable::Externals => self.raw_page(
                self.tables.externals.iter().map(RawDiffRow::External),
                request,
            ),
            DiffTable::Relations => self.raw_page(
                self.tables.relations.iter().map(RawDiffRow::Relation),
                request,
            ),
            DiffTable::Candidates => self.raw_page(
                self.tables.candidates.iter().map(RawDiffRow::Candidate),
                request,
            ),
        }
    }

    fn raw_page<'a>(
        &'a self,
        rows: impl Iterator<Item = RawDiffRow<'a>>,
        request: PageRequest,
    ) -> Result<DiffPage<'a, RawDiffRow<'a>>, DiffQueryError> {
        page(
            rows.map(|row| (row, Tags::default(), true)),
            request,
            self.coverage(TestView::Include),
        )
    }

    /// Pages one review group, retaining test, folded and held rows by default.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid limit or an unknown module.
    pub fn impact(
        &self,
        kind: ImpactKind,
        filter: DiffFilter,
        request: PageRequest,
    ) -> Result<DiffPage<'_, ImpactRow<'_>>, DiffQueryError> {
        self.graph.check_module(filter.module)?;
        let coverage = self.coverage(filter.tests);
        match kind {
            ImpactKind::PublicSurface | ImpactKind::Internal => {
                let public = kind == ImpactKind::PublicSurface;
                let rows = self
                    .impacts
                    .iter()
                    .filter(|r| r.is_public_row() == public && r.in_module(filter.module))
                    .map(|row| {
                        (
                            ImpactRow::Entity(row),
                            row.tags(),
                            row.tags().visible(filter),
                        )
                    });
                page(rows, request, coverage)
            }
            ImpactKind::RenameCandidates => {
                let rows = self
                    .candidates
                    .iter()
                    .filter(|row| row.in_module(filter.module))
                    .map(|row| {
                        (
                            ImpactRow::Candidate(row),
                            row.tags(),
                            row.tags().visible(filter),
                        )
                    });
                page(rows, request, coverage)
            }
            ImpactKind::ModuleDependencies => {
                let mut edges: Vec<_> = self
                    .graph
                    .edges
                    .iter()
                    .filter(|e| {
                        e.in_module(filter.module)
                            && (e.delta(TestView::Include) != 0 || e.delta(filter.tests) != 0)
                    })
                    .collect();
                edges.sort_unstable_by_key(|edge| {
                    (
                        std::cmp::Reverse(edge.delta(filter.tests).unsigned_abs()),
                        edge.from,
                        edge.to,
                    )
                });
                page(
                    edges
                        .into_iter()
                        .map(|r| (ImpactRow::Module(r), r.tags(), r.delta(filter.tests) != 0)),
                    request,
                    coverage,
                )
            }
        }
    }

    /// Lists other candidates sharing either endpoint, starting with the same old definition.
    /// The handle is the zero-based original candidate table row index.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown candidate or an invalid page limit.
    pub fn candidate_competitors(
        &self,
        candidate: usize,
        request: PageRequest,
    ) -> Result<DiffPage<'_, CandidatePeer<'_>>, DiffQueryError> {
        let sought = self
            .tables
            .candidates
            .get(candidate)
            .ok_or(DiffQueryError::UnknownCandidate)?;
        let mut rows: Vec<_> = self
            .candidates
            .iter()
            .filter(|row| {
                row.id != candidate && (row.row.new == sought.new || row.row.old == sought.old)
            })
            .collect();
        rows.sort_unstable_by_key(|row| {
            (
                row.row.old != sought.old,
                row.row.rank,
                row.row.old.as_str(),
                row.row.new.as_str(),
            )
        });
        page(
            rows.into_iter().map(|row| {
                (
                    CandidatePeer {
                        old_entity_key: &row.row.old,
                        new_entity_key: &row.row.new,
                        old_name: &row.old.name,
                        new_name: &row.new.name,
                        rank: row.row.rank,
                        score: row.row.score,
                    },
                    row.tags(),
                    true,
                )
            }),
            request,
            self.coverage(TestView::Include),
        )
    }

    /// # Errors
    ///
    /// Returns an error for an invalid page limit.
    pub fn modules(
        &self,
        view: TestView,
        request: PageRequest,
    ) -> Result<DiffPage<'_, &ModuleNode>, DiffQueryError> {
        page(
            self.graph
                .modules
                .iter()
                .map(|row| (row, row.tags(), row.present(view))),
            request,
            self.coverage(view),
        )
    }

    /// # Errors
    ///
    /// Returns an error for an invalid page limit.
    pub fn edges(
        &self,
        view: TestView,
        request: PageRequest,
    ) -> Result<DiffPage<'_, &ModuleEdge>, DiffQueryError> {
        page(
            self.graph
                .edges
                .iter()
                .map(|row| (row, row.tags(), row.present(view))),
            request,
            self.coverage(view),
        )
    }

    /// Page the recorded first sites that contribute to an inter-module direction.
    ///
    /// The same test predicate, placement and first-site projection supply both
    /// this page and the selected side's direction count. A row without usable
    /// placement is represented by comparison coverage.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid limit or either unknown module.
    pub fn edge_sites(
        &self,
        side: CompareSide,
        from: ModuleId,
        to: ModuleId,
        view: TestView,
        request: PageRequest,
    ) -> Result<DiffPage<'_, &ModuleReference>, DiffQueryError> {
        self.map_edge_sites(side, (from, to), view, request, |site| &site.reference)
    }

    /// The first-site page with each site's ordinal in the original side's reference data.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid limit or either unknown module.
    pub fn edge_sites_with_ordinals(
        &self,
        side: CompareSide,
        from: ModuleId,
        to: ModuleId,
        view: TestView,
        request: PageRequest,
    ) -> Result<DiffPage<'_, (&ModuleReference, usize)>, DiffQueryError> {
        self.map_edge_sites(side, (from, to), view, request, |site| {
            (&site.reference, site.ordinal)
        })
    }

    /// The number of raw reference sites on this side, before projection.
    #[must_use]
    pub fn reference_site_count(&self, side: CompareSide) -> usize {
        self.graph.reference_ordinals[side.index()].count
    }

    /// The side-local ordinal of an exact site. Supply the snapshot admitted for this side.
    #[must_use]
    pub fn reference_site_ordinal(
        &self,
        side: CompareSide,
        snapshot: &SnapshotModel,
        endpoints: (&str, &str),
        roles: &[RefRole],
        path: &str,
        range: Range,
    ) -> Option<usize> {
        let (relation_index, site_index) =
            snapshot.reference_site_position(endpoints.0, endpoints.1, roles, path, range)?;
        self.graph.reference_ordinals[side.index()].at(relation_index, site_index)
    }

    fn map_edge_sites<'a, T>(
        &'a self,
        side: CompareSide,
        direction: (ModuleId, ModuleId),
        view: TestView,
        request: PageRequest,
        map: impl Fn(&'a modules::DirectionSite) -> T,
    ) -> Result<DiffPage<'a, T>, DiffQueryError> {
        let (from, to) = direction;
        self.graph.check_module(Some(from))?;
        self.graph.check_module(Some(to))?;
        let sites = self.graph.sites[side.index()]
            .get(&direction)
            .into_iter()
            .flatten();
        page(
            sites.map(|item| {
                let tags = Tags {
                    test_only: item.reference.test,
                    ..Tags::default()
                };
                (map(item), tags, view.accepts(item.reference.test))
            }),
            request,
            self.coverage(view),
        )
    }

    /// Recorded paths for the selected direction and test view, per snapshot side.
    ///
    /// # Errors
    /// Returns an error for either unknown module.
    pub fn edge_paths(
        &self,
        from: ModuleId,
        to: ModuleId,
        view: TestView,
    ) -> Result<[Vec<&str>; 2], DiffQueryError> {
        self.graph.check_module(Some(from))?;
        self.graph.check_module(Some(to))?;
        Ok(self.graph.sites.each_ref().map(|edges| {
            let mut paths = Vec::new();
            for item in edges.get(&(from, to)).into_iter().flatten() {
                let item = &item.reference;
                if view.accepts(item.test) && paths.last().copied() != Some(item.path.as_ref()) {
                    paths.push(item.path.as_ref());
                }
            }
            paths
        }))
    }

    /// # Errors
    ///
    /// Returns an error for an invalid page limit or an unknown module.
    pub fn treemap_entities(
        &self,
        module: ModuleId,
        view: TestView,
        request: PageRequest,
    ) -> Result<DiffPage<'_, &TreemapEntity>, DiffQueryError> {
        self.graph.check_module(Some(module))?;
        let rows = self.graph.entities_in(module).iter();
        page(
            rows.map(|row| (row, row.tags(), view.accepts(row.test_only))),
            request,
            self.coverage(view),
        )
    }
}

fn record_count(counts: &mut VisibilityCounts, tags: Tags, visible: bool) {
    counts.unfiltered += 1;
    counts.matching += usize::from(visible);
    counts.excluded += usize::from(!visible);
    counts.test_only += usize::from(tags.test_only);
    counts.lines_outline_only += usize::from(tags.lines_outline_only);
    counts.held_candidates += usize::from(tags.held_candidate);
    let unclassified = tags.surface == Some(SurfaceClassification::Unclassified);
    counts.unclassified += usize::from(unclassified);
    counts.matching_unclassified += usize::from(unclassified && visible);
}

fn page<T>(
    iter: impl IntoIterator<Item = (T, Tags, bool)>,
    request: PageRequest,
    coverage: &DiffCoverage,
) -> Result<DiffPage<'_, T>, DiffQueryError> {
    page_window(0, request).map_err(|_| DiffQueryError::InvalidLimit)?;
    let mut visibility = VisibilityCounts::default();
    let mut items = Vec::new();
    for (item, tags, visible) in iter {
        if visible && visibility.matching >= request.offset && items.len() < request.limit {
            items.push(item);
        }
        record_count(&mut visibility, tags, visible);
    }
    let (_, next_offset) =
        page_window(visibility.matching, request).map_err(|_| DiffQueryError::InvalidLimit)?;
    Ok(DiffPage {
        items,
        visibility,
        coverage,
        next_offset,
    })
}
