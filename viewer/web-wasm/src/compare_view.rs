//! Typed browser projections of the existing diff queries.

use gosanja_schema::diff::{EntityCounts, Excluded};
use gosanja_schema::snapshot::{LayerState, RefRole};
use gosanja_viewer_model::{
    PageRequest,
    diff::{
        Anchor, CandidateHold, CompareSide as ModelSide, DiffFilter, DiffModel, DiffPage,
        DiffQueryError, EdgePolicy, EntityChange, EntitySide, ImpactKind, ImpactRow, ModuleEdge,
        ModuleId, ModuleReference, TestView, VisibilityCounts,
    },
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

#[derive(Debug, Clone, Copy, Deserialize, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum CompareSide {
    Old,
    New,
}

impl CompareSide {
    pub(crate) const fn index(self) -> usize {
        match self {
            Self::Old => 0,
            Self::New => 1,
        }
    }
}

impl From<CompareSide> for ModelSide {
    fn from(side: CompareSide) -> Self {
        match side {
            CompareSide::Old => Self::Old,
            CompareSide::New => Self::New,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct CompareFilter {
    module: Option<u32>,
    #[serde(default)]
    hide_tests: bool,
    #[serde(default)]
    exclude_lines_outline_only: bool,
    #[serde(default)]
    exclude_held_candidates: bool,
}

impl From<CompareFilter> for DiffFilter {
    fn from(value: CompareFilter) -> Self {
        Self {
            module: value.module.map(ModuleId),
            tests: if value.hide_tests {
                TestView::HideTests
            } else {
                TestView::Include
            },
            exclude_lines_outline_only: value.exclude_lines_outline_only,
            exclude_held_candidates: value.exclude_held_candidates,
        }
    }
}

#[derive(Debug, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum CompareImpact {
    PublicSurface,
    ModuleDependencies,
    RenameCandidates,
    Internal,
}

#[derive(Debug, Deserialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CompareRoute {
    Overview,
    Impact {
        group: CompareImpact,
    },
    Modules,
    Edges,
    DirectionPaths {
        from: u32,
        to: u32,
    },
    Sites {
        side: CompareSide,
        from: u32,
        to: u32,
    },
    Treemap {
        module: u32,
    },
    Competitors {
        candidate: usize,
    },
}

#[derive(Debug, Deserialize, Tsify)]
pub struct CompareRequest {
    route: CompareRoute,
    #[tsify(
        type = "{ module?: number; hide_tests?: boolean; exclude_lines_outline_only?: boolean; exclude_held_candidates?: boolean }"
    )]
    #[serde(default)]
    filter: Option<CompareFilter>,
    #[serde(default)]
    offset: Option<usize>,
    limit: Option<usize>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct CompareCounts {
    added: usize,
    removed: usize,
    changed: usize,
    rekeyed: usize,
}

impl From<&EntityCounts> for CompareCounts {
    fn from(counts: &EntityCounts) -> Self {
        Self {
            added: counts.added,
            removed: counts.removed,
            changed: counts.changed,
            rekeyed: counts.rekeyed,
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct CompareVisibility {
    unfiltered: usize,
    matching: usize,
    excluded: usize,
    test_only: usize,
    lines_outline_only: usize,
    held_candidates: usize,
    unclassified: usize,
    matching_unclassified: usize,
}

impl From<VisibilityCounts> for CompareVisibility {
    fn from(value: VisibilityCounts) -> Self {
        Self {
            unfiltered: value.unfiltered,
            matching: value.matching,
            excluded: value.excluded,
            test_only: value.test_only,
            lines_outline_only: value.lines_outline_only,
            held_candidates: value.held_candidates,
            unclassified: value.unclassified,
            matching_unclassified: value.matching_unclassified,
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct CompareSideReport {
    project: String,
    adapter: Option<String>,
    layers: [&'static str; 4],
    gaps: Vec<(String, String)>,
    selected_gap_rows: usize,
    missing_test_build_evidence: bool,
}

#[derive(Debug, Serialize, Tsify)]
pub struct CompareOverview {
    sides: [CompareSideReport; 2],
    languages: [Vec<String>; 2],
    raw: CompareCounts,
    selected: CompareCounts,
    entities: CompareVisibility,
    modules: CompareVisibility,
    edges: CompareVisibility,
    changed_edges: usize,
    reverse_edges: usize,
    candidates: usize,
    candidate_groups: usize,
    held_candidates: usize,
    packages: Option<[Vec<String>; 2]>,
    recorded_packages: [Vec<String>; 2],
    not_compared: Vec<&'static str>,
    unassigned_references: [usize; 2],
    unassigned_entities: usize,
}

fn layer_state(state: LayerState) -> &'static str {
    match state {
        LayerState::Present => "present",
        LayerState::Absent => "absent",
        LayerState::Failed => "failed",
        LayerState::NotRequested => "not-requested",
        LayerState::Unknown => "unknown",
    }
}

fn overview(model: &DiffModel, tests: TestView) -> CompareOverview {
    let value = model.overview(tests);
    let manifest = model.manifest();
    let coverage = value.coverage;
    let sides = [(&manifest.old, coverage.old), (&manifest.new, coverage.new)].map(
        |(manifest, coverage)| {
            let layers = coverage.layers;
            CompareSideReport {
                project: manifest.project.name.clone(),
                adapter: manifest
                    .adapter
                    .as_ref()
                    .map(|adapter| adapter.name.clone()),
                layers: [layers.base, layers.syntax, layers.calls, layers.build].map(layer_state),
                gaps: coverage
                    .gaps
                    .into_iter()
                    .map(|(kind, count)| (kind, count.to_string()))
                    .collect(),
                selected_gap_rows: coverage.selected_gap_rows,
                missing_test_build_evidence: coverage.missing_test_build_evidence,
            }
        },
    );
    CompareOverview {
        sides,
        languages: model.languages().clone(),
        raw: (&value.raw_counts.entities).into(),
        selected: (&value.entity_counts).into(),
        entities: value.entity_visibility.into(),
        modules: value.modules.into(),
        edges: value.edges.into(),
        changed_edges: value.changed_edges,
        reverse_edges: value.reverse_edges,
        candidates: value.candidate_rows,
        candidate_groups: value.candidate_groups,
        held_candidates: value.held_candidates,
        packages: value
            .selected_packages
            .map(|packages| [packages.added, packages.removed]),
        recorded_packages: [
            value.recorded_packages.added,
            value.recorded_packages.removed,
        ],
        not_compared: coverage
            .not_compared
            .into_iter()
            .map(|layer| match layer {
                Excluded::Build => "build",
                Excluded::Calls => "calls",
                Excluded::Syntax => "syntax",
                Excluded::Test => "test",
            })
            .collect(),
        unassigned_references: coverage.unassigned_reference_rows,
        unassigned_entities: coverage.unassigned_entities,
    }
}

#[derive(Debug, Deserialize, Serialize, Tsify)]
pub struct CompareAnchor {
    pub definition_key: String,
    pub path: String,
    pub name: [u32; 4],
    pub body: Option<[u32; 4]>,
    #[tsify(type = "number")]
    pub file_bytes: u64,
    pub file_sha256: String,
}

impl From<&Anchor> for CompareAnchor {
    fn from(anchor: &Anchor) -> Self {
        Self {
            definition_key: anchor.definition_key.clone(),
            path: anchor.path.clone(),
            name: anchor.name.0,
            body: anchor.body.map(|body| body.0),
            file_bytes: anchor.file_bytes,
            file_sha256: anchor.file_sha256.clone(),
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct CompareEntity {
    key: String,
    name: String,
    parent: Option<String>,
    module: Option<u32>,
    anchors: Vec<CompareAnchor>,
    map_anchor: Option<CompareAnchor>,
    visibility: Option<String>,
}

impl From<&EntitySide> for CompareEntity {
    fn from(side: &EntitySide) -> Self {
        let mut definitions = side.anchors.iter().filter(|anchor| anchor.is_definition);
        let map_anchor = definitions
            .next()
            .filter(|_| definitions.next().is_none())
            .map(CompareAnchor::from);
        Self {
            key: side.canonical_key.clone(),
            name: side.name.clone(),
            parent: side.parent_name.clone(),
            module: side.module.map(|module| module.0),
            anchors: side.anchors.iter().map(CompareAnchor::from).collect(),
            map_anchor,
            visibility: side.visibility.clone(),
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum CompareChange {
    Unchanged,
    Added,
    Removed,
    Changed,
    Rekeyed,
}

impl From<EntityChange> for CompareChange {
    fn from(change: EntityChange) -> Self {
        match change {
            EntityChange::Unchanged => Self::Unchanged,
            EntityChange::Added => Self::Added,
            EntityChange::Removed => Self::Removed,
            EntityChange::Changed => Self::Changed,
            EntityChange::Rekeyed => Self::Rekeyed,
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct CompareEdge {
    from: u32,
    to: u32,
    counts: [u32; 2],
    reverse: bool,
    policy: &'static str,
}

fn edge(row: &ModuleEdge, tests: TestView) -> CompareEdge {
    CompareEdge {
        from: row.from.0,
        to: row.to.0,
        counts: row.counts(tests),
        reverse: row.reverse,
        policy: match row.policy {
            EdgePolicy::Unspecified => "unspecified",
            EdgePolicy::WithinCluster => "withinCluster",
            EdgePolicy::Allowed => "allowed",
            EdgePolicy::AllowedTestOnly => "allowedTestOnly",
            EdgePolicy::Violation => "violation",
        },
    }
}

#[derive(Debug, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CompareRow {
    Entity {
        old: Option<CompareEntity>,
        new: Option<CompareEntity>,
        change: CompareChange,
        test_only: bool,
        lines_outline_only: bool,
    },
    Candidate {
        id: usize,
        old: CompareEntity,
        new: CompareEntity,
        rank: u32,
        score: u32,
        margin: Option<u32>,
        factors: [u32; 6],
        held: Vec<&'static str>,
        test_only: bool,
    },
    Edge {
        edge: CompareEdge,
    },
}

fn row(value: ImpactRow<'_>, tests: TestView) -> CompareRow {
    match value {
        ImpactRow::Entity(value) => CompareRow::Entity {
            old: value.old.as_ref().map(Into::into),
            new: value.new.as_ref().map(Into::into),
            change: value.change.into(),
            test_only: value.test_only,
            lines_outline_only: value.lines_outline_only,
        },
        ImpactRow::Candidate(value) => {
            let candidate = &value.row;
            CompareRow::Candidate {
                id: value.id,
                old: (&value.old).into(),
                new: (&value.new).into(),
                rank: candidate.rank,
                score: candidate.score,
                margin: value.next_margin,
                factors: [
                    candidate.name,
                    candidate.file,
                    candidate.parents,
                    candidate.size,
                    candidate.outgoing,
                    candidate.incoming,
                ],
                held: value
                    .held
                    .iter()
                    .map(|reason| match reason {
                        CandidateHold::TiedScore => "tiedScore",
                        CandidateHold::CompetingOld => "competingOld",
                        CandidateHold::NoRecordedRunnerUp => "noRecordedRunnerUp",
                        CandidateHold::CandidateListAtLimit => "candidateListAtLimit",
                    })
                    .collect(),
                test_only: value.test_only,
            }
        }
        ImpactRow::Module(value) => CompareRow::Edge {
            edge: edge(value, tests),
        },
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct CompareReference {
    side: CompareSide,
    from: String,
    to: String,
    roles: Vec<&'static str>,
    path: String,
    range: [u32; 4],
    test: bool,
    counterpart_from: Option<String>,
    retained: Option<bool>,
    ordinal: usize,
}

impl CompareReference {
    fn from_site(reference: &ModuleReference, side: CompareSide, ordinal: usize) -> Self {
        let mut roles = reference
            .roles
            .iter()
            .map(|role| match role {
                RefRole::Import => "import",
                RefRole::Write => "write",
                RefRole::Read => "read",
                RefRole::Render => "render",
                RefRole::Generated => "generated",
                RefRole::Test => "test",
                RefRole::ForwardDefinition => "forward-definition",
                RefRole::Unknown => "unknown",
            })
            .collect::<Vec<_>>();
        roles.sort_unstable();
        roles.dedup();
        Self {
            side,
            from: reference.from.to_string(),
            to: reference.to.to_string(),
            roles,
            path: reference.path.to_string(),
            range: reference.range.0,
            test: reference.test,
            counterpart_from: reference.counterpart_from.as_ref().map(ToString::to_string),
            retained: reference.retained,
            ordinal,
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct CompareModule {
    id: u32,
    path: String,
    cluster: String,
    layer: usize,
    order: usize,
    lines: [String; 2],
    changes: CompareCounts,
}

#[derive(Debug, Serialize, Tsify)]
pub struct CompareTile {
    name: String,
    old: Option<String>,
    new: Option<String>,
    change: CompareChange,
    weight: Option<String>,
    test_only: bool,
    contains_children: bool,
}

#[derive(Debug, Serialize, Tsify)]
pub struct ComparePeer {
    old: String,
    new: String,
    old_name: String,
    new_name: String,
    rank: u32,
    score: u32,
}

#[derive(Debug, Serialize, Tsify)]
pub struct ComparePage<T> {
    items: Vec<T>,
    visibility: CompareVisibility,
    next_offset: Option<usize>,
}

fn page<T, U>(page: DiffPage<'_, T>, convert: impl FnMut(T) -> U) -> ComparePage<U> {
    ComparePage {
        items: page.items.into_iter().map(convert).collect(),
        visibility: page.visibility.into(),
        next_offset: page.next_offset,
    }
}

#[derive(Debug, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CompareView {
    Overview { overview: Box<CompareOverview> },
    Impact { page: ComparePage<CompareRow> },
    Modules { page: ComparePage<CompareModule> },
    Edges { page: ComparePage<CompareEdge> },
    DirectionPaths { paths: [Vec<String>; 2] },
    Sites { page: ComparePage<CompareReference> },
    Treemap { page: ComparePage<CompareTile> },
    Competitors { page: ComparePage<ComparePeer> },
}

pub(crate) fn view(
    model: &DiffModel,
    request: CompareRequest,
) -> Result<CompareView, DiffQueryError> {
    let filter = request.filter.map_or_else(DiffFilter::default, Into::into);
    let tests = filter.tests;
    let window = PageRequest {
        offset: request.offset.unwrap_or_default(),
        limit: request.limit.unwrap_or(50),
    };
    Ok(match request.route {
        CompareRoute::Overview => CompareView::Overview {
            overview: Box::new(overview(model, tests)),
        },
        CompareRoute::Impact { group } => {
            let kind = match group {
                CompareImpact::PublicSurface => ImpactKind::PublicSurface,
                CompareImpact::ModuleDependencies => ImpactKind::ModuleDependencies,
                CompareImpact::RenameCandidates => ImpactKind::RenameCandidates,
                CompareImpact::Internal => ImpactKind::Internal,
            };
            CompareView::Impact {
                page: page(model.impact(kind, filter, window)?, |item| row(item, tests)),
            }
        }
        CompareRoute::Modules => CompareView::Modules {
            page: page(model.modules(tests, window)?, |module| {
                let totals = module.totals(tests);
                CompareModule {
                    id: module.id.0,
                    path: module.path.clone(),
                    cluster: module.cluster.clone(),
                    layer: module.layer,
                    order: module.ordinal,
                    lines: totals.file_lines.map(|count| count.to_string()),
                    changes: (&totals.changes).into(),
                }
            }),
        },
        CompareRoute::Edges => CompareView::Edges {
            page: page(model.edges(tests, window)?, |item| edge(item, tests)),
        },
        CompareRoute::DirectionPaths { from, to } => CompareView::DirectionPaths {
            paths: model
                .edge_paths(ModuleId(from), ModuleId(to), tests)?
                .map(|paths| paths.into_iter().map(str::to_owned).collect()),
        },
        CompareRoute::Sites { side, from, to } => CompareView::Sites {
            page: page(
                model.edge_sites_with_ordinals(
                    side.into(),
                    ModuleId(from),
                    ModuleId(to),
                    tests,
                    window,
                )?,
                |(site, ordinal)| CompareReference::from_site(site, side, ordinal),
            ),
        },
        CompareRoute::Treemap { module } => CompareView::Treemap {
            page: page(
                model.treemap_entities(ModuleId(module), tests, window)?,
                |entity| CompareTile {
                    name: entity.name.clone(),
                    old: entity.old_entity_key.clone(),
                    new: entity.new_entity_key.clone(),
                    change: entity.change.into(),
                    weight: entity.weight(tests).map(|count| count.to_string()),
                    test_only: entity.test_only,
                    contains_children: entity.contains_children,
                },
            ),
        },
        CompareRoute::Competitors { candidate } => CompareView::Competitors {
            page: page(model.candidate_competitors(candidate, window)?, |peer| {
                ComparePeer {
                    old: peer.old_entity_key.to_owned(),
                    new: peer.new_entity_key.to_owned(),
                    old_name: peer.old_name.to_owned(),
                    new_name: peer.new_name.to_owned(),
                    rank: peer.rank,
                    score: peer.score,
                }
            }),
        },
    })
}
