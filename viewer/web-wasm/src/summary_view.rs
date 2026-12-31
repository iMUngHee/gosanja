use std::collections::{BTreeMap, BTreeSet};

use gosanja_schema::snapshot::LayerState;
use gosanja_viewer_model::structure::summary::{
    ComparisonIssue, Cycle, CycleGroupChange, CycleSide, DirectionName, EvidenceScope, Figure,
    InventoryItem, InventoryModule, MapGrouping, MapItem, MapItemId, MapQuery, ObservationKind,
    PermissionScope, PolicyAvailability, PolicyFindings, PolicyRule, PolicyRuleKind, PolicyStatus,
    ReferenceBasis, ReferenceFilter, ReportedSnapshot, Scope, Summary, SummaryError,
    SummaryOptions, SummaryPage, SummaryView, ViolationKind, definition_identity,
};
use gosanja_viewer_model::{PageRequest, SnapshotModel};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

use crate::dto::{GapKindSummary, ReportCountBasis, ScopeGap};
use crate::map_view::MapParentScope;

const FIRST: PageRequest = PageRequest {
    offset: 0,
    limit: 1,
};

#[derive(Debug, Deserialize, Tsify)]
#[serde(default)]
pub struct SummaryRequest {
    rule: Option<String>,
    offset: usize,
    limit: usize,
}

impl Default for SummaryRequest {
    fn default() -> Self {
        Self {
            rule: None,
            offset: 0,
            limit: 12,
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct SummaryRows<T> {
    items: Vec<T>,
    total: usize,
    next: Option<usize>,
}

impl<T> SummaryRows<T> {
    fn project<U>(page: SummaryPage<U>, map: impl FnMut(U) -> T) -> Self {
        Self {
            items: page.items.into_iter().map(map).collect(),
            total: page.total,
            next: page.next_offset,
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct SummaryCycle {
    id: String,
    directory: String,
    files: usize,
    first_files: Vec<String>,
    other_files: usize,
}

impl From<CycleSide<'_>> for SummaryCycle {
    fn from(side: CycleSide<'_>) -> Self {
        let ends = |parts| {
            side.first_files
                .map(|path| path.map(|path| last(path, parts)))
        };
        let whole = side.first_files.iter().flatten();
        let whole = whole.map(|path| path.split('/').count()).max().unwrap_or(1);
        let parts = (1..whole).find(|&parts| {
            let [first, second] = ends(parts);
            first != second
        });
        let first_files: Vec<_> = ends(parts.unwrap_or(whole))
            .into_iter()
            .flatten()
            .map(str::to_owned)
            .collect();
        Self {
            id: side.id,
            directory: side.directory.into(),
            files: side.files,
            other_files: side.files - first_files.len(),
            first_files,
        }
    }
}

/// The last `parts` names of a path, or all of it.
fn last(path: &str, parts: usize) -> &str {
    path.rmatch_indices('/')
        .nth(parts - 1)
        .map_or(path, |(at, _)| &path[at + 1..])
}

#[derive(Debug, Serialize, Tsify)]
pub struct SummaryRank {
    item: String,
    files: usize,
}

#[derive(Debug, Serialize, Tsify)]
pub struct SummaryGroupGaps {
    name: String,
    scope: MapParentScope,
    gaps: usize,
}

#[derive(Debug, Serialize, Tsify)]
pub struct SummaryPolicyRow {
    from: String,
    to: String,
    scope: &'static str,
    kind: &'static str,
    references: Option<String>,
    map_references: Option<usize>,
    unresolved: Option<String>,
    held: bool,
    declared: bool,
}

#[derive(Debug, Serialize, Tsify)]
pub struct SummaryViolation {
    from: String,
    to: String,
    kind: &'static str,
    scope: &'static str,
    /// Every group that a refused cycle joins, and none for another kind.
    members: Vec<String>,
}

fn cycle(row: &Cycle<'_, '_>) -> SummaryCycle {
    CycleSide::from(row).into()
}

fn evidence_scope(scope: EvidenceScope) -> &'static str {
    match scope {
        EvidenceScope::Production => "production",
        EvidenceScope::Test => "test",
        EvidenceScope::All => "all",
    }
}

fn violation(
    row: gosanja_viewer_model::structure::summary::PolicyViolation<'_>,
) -> SummaryViolation {
    SummaryViolation {
        from: row.direction.from.into(),
        to: row.direction.to.into(),
        kind: match row.kind {
            ViolationKind::ForbiddenDependency => "forbidden-dependency",
            ViolationKind::CycleRegression => "cycle-regression",
            ViolationKind::Cycle => "cycle",
        },
        scope: evidence_scope(row.direction.scope),
        members: row.members.iter().map(|&name| name.into()).collect(),
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct SummaryEdge {
    from: String,
    to: String,
}

impl From<(&str, &str)> for SummaryEdge {
    fn from((from, to): (&str, &str)) -> Self {
        Self {
            from: from.into(),
            to: to.into(),
        }
    }
}

/// The first row of each kind that asks for a look, whatever page the lists show.
#[derive(Debug, Serialize, Tsify)]
pub struct SummaryFindings {
    violation: Option<SummaryViolation>,
    unassigned: Option<String>,
    held: Option<SummaryEdge>,
    undeclared: Option<SummaryEdge>,
}

impl From<PolicyFindings<'_>> for SummaryFindings {
    fn from(first: PolicyFindings<'_>) -> Self {
        Self {
            violation: first.violation.map(violation),
            unassigned: first.unassigned_file.map(str::to_owned),
            held: first.held.map(SummaryEdge::from),
            undeclared: first.undeclared.map(SummaryEdge::from),
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct SummaryPolicy {
    rule: String,
    kind: &'static str,
    status: &'static str,
    held: bool,
    basis: Option<ReportCountBasis>,
    first: SummaryFindings,
    declarations: SummaryRows<SummaryPolicyRow>,
    forbidden: Vec<SummaryPolicyRow>,
    observations: SummaryRows<SummaryPolicyRow>,
    violations: SummaryRows<SummaryViolation>,
    undeclared_pairs: usize,
    undeclared_observation_rows: usize,
    /// Files in the rule's scope that no group holds.
    unassigned: SummaryRows<String>,
}

fn project_policy(
    report: &ReportedSnapshot,
    view: &SummaryView<'_, '_>,
    rule: PolicyRule<'_>,
    map_counts: &BTreeMap<(&str, &str), usize>,
    page: PageRequest,
) -> Result<Option<SummaryPolicy>, SummaryError> {
    let policy = view.policy(rule);
    let (
        Some(declarations),
        Some(observations),
        Some(violations),
        Some(undeclared),
        Some(unassigned),
    ) = (
        policy.declarations(page)?,
        policy.observations(false, page)?,
        policy.violations(page)?,
        policy.undeclared_directions(),
        policy.unassigned_files(page)?,
    )
    else {
        return Ok(None);
    };
    let forbidden = declarations
        .items
        .iter()
        .map(|row| (row.from, row.to))
        .chain(
            violations
                .items
                .iter()
                .filter(|row| row.kind == ViolationKind::ForbiddenDependency)
                .map(|row| (row.direction.from, row.direction.to)),
        )
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|(from, to)| {
            let counts = rule.forbidden_direction_counts(from, to)?;
            Some(SummaryPolicyRow {
                from: from.into(),
                to: to.into(),
                scope: if counts.test_only_permission {
                    "test"
                } else {
                    "all"
                },
                kind: "forbidden",
                references: counts.references.map(|count| count.to_string()),
                map_references: map_counts.get(&(from, to)).copied(),
                unresolved: counts.unresolved_references.map(|count| count.to_string()),
                held: false,
                declared: false,
            })
        })
        .collect();
    Ok(Some(SummaryPolicy {
        rule: rule.name.into(),
        kind: match rule.kind {
            PolicyRuleKind::AllowedDependencies => "allowed-dependencies",
            PolicyRuleKind::NoCycleRegression => "no-cycle-regression",
            PolicyRuleKind::NoCycles => "no-cycles",
        },
        status: match policy.status {
            PolicyStatus::NoObservedViolations => "no-observed-violations",
            PolicyStatus::Indeterminate => "indeterminate",
            PolicyStatus::Violation => "violation",
        },
        held: policy.held,
        basis: report
            .policy_count_basis(rule.name)
            .map(ReportCountBasis::from),
        first: policy.first_findings().into(),
        declarations: SummaryRows::project(declarations, |row| SummaryPolicyRow {
            from: row.from.into(),
            to: row.to.into(),
            scope: match row.permission {
                PermissionScope::All => "all",
                PermissionScope::Test => "test",
            },
            kind: "declaration",
            references: Some(row.references.to_string()),
            map_references: map_counts.get(&(row.from, row.to)).copied(),
            unresolved: Some(row.unresolved_references.to_string()),
            held: row.evidence_held,
            declared: true,
        }),
        forbidden,
        observations: SummaryRows::project(observations, |row| SummaryPolicyRow {
            from: row.from.into(),
            to: row.to.into(),
            scope: evidence_scope(row.scope),
            kind: match row.kind {
                ObservationKind::Placed => "placed",
                ObservationKind::UnresolvedExternal => "unresolved-external",
            },
            references: Some(row.references.to_string()),
            map_references: map_counts.get(&(row.from, row.to)).copied(),
            unresolved: None,
            held: row.evidence_held,
            declared: row.declared,
        }),
        violations: SummaryRows::project(violations, violation),
        undeclared_pairs: undeclared.pairs,
        undeclared_observation_rows: undeclared.observation_rows,
        unassigned: SummaryRows::project(unassigned, str::to_owned),
    }))
}

#[derive(Debug, Serialize, Tsify)]
pub struct SummarySnapshot {
    builds: Vec<String>,
    project: String,
    schema: String,
    tool: String,
    indexers: Vec<String>,
    layers: Vec<&'static str>,
    reference_basis: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    scope_gaps: Option<ScopeGaps>,
    files: usize,
    definitions: usize,
    cycle_files: usize,
    cycle_endpoints: usize,
    cycle_excluded_kinds: Vec<&'static str>,
    cycle_groups: usize,
    largest_cycle: usize,
    /// The largest cycle, whatever page `cycles` shows.
    first_cycle: Option<SummaryCycle>,
    cycles: SummaryRows<SummaryCycle>,
    gaps: usize,
    gap_kinds: Vec<GapKindSummary>,
    group_gaps: Vec<SummaryGroupGaps>,
    fan_in: SummaryRows<SummaryRank>,
    rules: Vec<String>,
    policy: Option<SummaryPolicy>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct ScopeGaps {
    count: usize,
    scopes: Vec<ScopeGap>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct SummaryIssue {
    kind: &'static str,
    path: Option<String>,
    layer: Option<String>,
    previous: Option<String>,
    current: Option<String>,
}

fn issue(issue: &ComparisonIssue<'_>) -> SummaryIssue {
    let mut result = SummaryIssue {
        kind: "",
        path: None,
        layer: None,
        previous: None,
        current: None,
    };
    result.kind = match issue {
        ComparisonIssue::SnapshotSchema => "snapshot-schema",
        ComparisonIssue::Tool => "tool",
        ComparisonIssue::Selection => "selection",
        ComparisonIssue::CaptureScope { path, .. } => {
            result.path = Some((*path).into());
            "capture-scope"
        }
        ComparisonIssue::Adapter { path, .. } => {
            result.path = Some((*path).into());
            "adapter"
        }
        ComparisonIssue::Indexer { path, .. } => {
            result.path = Some((*path).into());
            "indexer"
        }
        ComparisonIssue::Layer {
            path,
            layer,
            previous,
            current,
            ..
        } => {
            result.path = Some((*path).into());
            result.layer = Some(format!("{layer:?}").to_ascii_lowercase());
            result.previous = Some(format!("{previous:?}"));
            result.current = Some(format!("{current:?}"));
            "layer"
        }
        ComparisonIssue::ReferenceBasis => "reference-basis",
        ComparisonIssue::PolicyModules => "policy-modules",
        ComparisonIssue::PolicyRule => "policy-rule",
        ComparisonIssue::PolicyCoverage => "policy-coverage",
    };
    result
}

#[derive(Debug, Serialize, Tsify)]
pub struct SummaryFigure {
    previous: usize,
    current: usize,
    delta: Option<i64>,
    issues: Vec<SummaryIssue>,
}

fn figure<T>(figure: &Figure<'_, T>, count: impl Fn(&T) -> usize) -> SummaryFigure {
    let before = count(&figure.previous);
    let after = count(&figure.current);
    count_figure(before, after, &figure.issues)
}

fn count_figure(before: usize, after: usize, issues: &[ComparisonIssue<'_>]) -> SummaryFigure {
    SummaryFigure {
        previous: before,
        current: after,
        delta: issues.is_empty().then(|| {
            i64::try_from(after).unwrap_or(i64::MAX) - i64::try_from(before).unwrap_or(i64::MAX)
        }),
        issues: issues.iter().map(issue).collect(),
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct SummaryCycleChange {
    kind: &'static str,
    previous: Option<SummaryCycle>,
    current: Option<SummaryCycle>,
    files_delta: Option<i64>,
}

impl From<CycleGroupChange<'_>> for SummaryCycleChange {
    fn from(row: CycleGroupChange<'_>) -> Self {
        let (kind, previous, current) = match row {
            CycleGroupChange::Matched { previous, current } => {
                ("matched", Some(previous), Some(current))
            }
            CycleGroupChange::Added(current) => ("added", None, Some(current)),
            CycleGroupChange::Removed(previous) => ("removed", Some(previous), None),
            CycleGroupChange::AmbiguousPrevious(previous) => ("ambiguous", Some(previous), None),
            CycleGroupChange::AmbiguousCurrent(current) => ("ambiguous", None, Some(current)),
        };
        let files_delta = previous
            .as_ref()
            .zip(current.as_ref())
            .and_then(|(before, after)| {
                i64::try_from(after.files)
                    .ok()?
                    .checked_sub(i64::try_from(before.files).ok()?)
            });
        Self {
            kind,
            previous: previous.map(SummaryCycle::from),
            current: current.map(SummaryCycle::from),
            files_delta,
        }
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct SummaryDirection {
    from: String,
    to: String,
    scope: String,
}

fn ancestor(parent: &str, child: &str) -> bool {
    parent == "."
        || child
            .strip_prefix(parent)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn directory_directions(
    rows: Vec<DirectionName<'_>>,
    page: PageRequest,
) -> SummaryRows<SummaryDirection> {
    let mut rows = rows;
    rows.sort_unstable_by_key(|row| {
        (
            ancestor(row.from, row.to) || ancestor(row.to, row.from),
            row.from
                .split('/')
                .zip(row.to.split('/'))
                .take_while(|(from, to)| from == to)
                .count(),
            row.from,
            row.to,
        )
    });
    let total = rows.len();
    let items: Vec<_> = rows
        .into_iter()
        .skip(page.offset)
        .take(page.limit)
        .map(|row| {
            let scope = row
                .from
                .split('/')
                .zip(row.to.split('/'))
                .take_while(|(left, right)| left == right)
                .map(|(segment, _)| segment)
                .collect::<Vec<_>>()
                .join("/");
            SummaryDirection {
                from: row.from.into(),
                to: row.to.into(),
                scope: if scope.is_empty() { ".".into() } else { scope },
            }
        })
        .collect();
    let end = page.offset + items.len();
    SummaryRows {
        items,
        total,
        next: (end < total).then_some(end),
    }
}

#[derive(Debug, Serialize, Tsify)]
pub struct SummaryGrowth {
    file: String,
    previous: usize,
    current: usize,
    increase: usize,
}

#[derive(Debug, Serialize, Tsify)]
pub struct SummaryInventoryRow {
    file: String,
    definition: Option<String>,
    definition_token: Option<String>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct SummaryInventoryGroup {
    kind: &'static str,
    module: Option<String>,
    files_added: SummaryRows<SummaryInventoryRow>,
    files_removed: SummaryRows<SummaryInventoryRow>,
    definitions_added: SummaryRows<SummaryInventoryRow>,
    definitions_removed: SummaryRows<SummaryInventoryRow>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct SummaryInventory {
    files_added: usize,
    files_removed: usize,
    definitions_added: usize,
    definitions_removed: usize,
    groups: Vec<SummaryInventoryGroup>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct SummaryPolicyChange {
    violations: SummaryFigure,
    undeclared: SummaryFigure,
    unassigned: SummaryFigure,
    added: Vec<SummaryViolation>,
    removed: Vec<SummaryViolation>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct SummaryComparison {
    files: SummaryFigure,
    definitions: SummaryFigure,
    cycle_files: SummaryFigure,
    cycle_groups: SummaryFigure,
    gaps: SummaryFigure,
    directory_directions: SummaryFigure,
    module_directions: SummaryFigure,
    cycle_rows: Option<SummaryRows<SummaryCycleChange>>,
    cycle_files_added: Option<usize>,
    cycle_files_removed: Option<usize>,
    directories_added: Option<SummaryRows<SummaryDirection>>,
    directories_removed: Option<SummaryRows<SummaryDirection>>,
    fan_in_growth: Option<SummaryRows<SummaryGrowth>>,
    fan_in_issues: Vec<SummaryIssue>,
    inventory: Option<SummaryInventory>,
    policy: Option<SummaryPolicyChange>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct SummaryReply {
    build_changes: Vec<String>,
    current: SummarySnapshot,
    previous: Option<SummarySnapshot>,
    comparison: Option<SummaryComparison>,
}

fn rule_name<'a>(
    report: Option<&'a ReportedSnapshot>,
    requested: Option<&'a str>,
) -> Option<&'a str> {
    let report =
        report.filter(|report| report.policy_availability() == PolicyAvailability::Verified)?;
    let mut names = report.policy_rule_names();
    requested
        .filter(|name| report.policy_rule_names().any(|known| known == *name))
        .or_else(|| names.next())
}

fn summary<'a>(
    model: &'a SnapshotModel,
    report: Option<&'a ReportedSnapshot>,
    rule: Option<&str>,
) -> Result<Summary<'a>, SummaryError> {
    if let (Some(report), Some(rule)) = (report, rule) {
        report.summary(rule)
    } else {
        model.summary(SummaryOptions::default())
    }
}

fn group_gaps(
    summary: &Summary<'_>,
    items: &[MapItem<'_>],
    rule: Option<&str>,
) -> Result<Vec<SummaryGroupGaps>, SummaryError> {
    let mut rows = Vec::new();
    for item in items {
        let (name, native_scope, scope) = match (rule, item.id) {
            (Some(rule), MapItemId::PolicyModule(name)) => (
                name,
                Scope::PolicyModule(name),
                MapParentScope::PolicyModule {
                    rule: rule.into(),
                    name: name.into(),
                },
            ),
            (None, MapItemId::Directory(path)) => (
                path,
                Scope::Directory(path),
                MapParentScope::Directory { path: path.into() },
            ),
            _ => continue,
        };
        let gaps = summary
            .view(native_scope, ReferenceFilter::All)?
            .gap_rows(None, FIRST)?
            .total;
        rows.push(SummaryGroupGaps {
            name: name.into(),
            scope,
            gaps,
        });
    }
    rows.sort_unstable_by(|left, right| {
        right.gaps.cmp(&left.gaps).then(left.name.cmp(&right.name))
    });
    Ok(rows)
}

#[expect(
    clippy::too_many_lines,
    reason = "one projection assembles the displayed current observation"
)]
fn snapshot(
    model: &SnapshotModel,
    report: Option<&ReportedSnapshot>,
    rule: Option<&str>,
    summary: &Summary<'_>,
    view: &SummaryView<'_, '_>,
    page: PageRequest,
) -> Result<SummarySnapshot, SummaryError> {
    let manifest = model.manifest();
    let counts = view.counts();
    let cycles = view.cycle_counts();
    let all = summary.view(Scope::Snapshot, ReferenceFilter::All)?;
    let map = if rule.is_some() {
        view.filtered_map(MapQuery {
            grouping: MapGrouping::PolicyModules,
            ..MapQuery::default()
        })
    } else {
        all.filtered_map(MapQuery::default())
    };
    let mut policy = None;
    if let (Some(report), Some(rule)) = (report, rule) {
        let map_counts = map
            .dependencies
            .iter()
            .filter_map(|direction| {
                if let (MapItemId::PolicyModule(from), MapItemId::PolicyModule(to)) =
                    (direction.from, direction.to)
                {
                    Some(((from, to), direction.references()))
                } else {
                    None
                }
            })
            .collect();
        policy = report
            .with_policy_rule(rule, |evidence| {
                project_policy(report, view, evidence, &map_counts, page)
            })
            .transpose()?
            .flatten();
    }
    let missing = model.unavailable_scopes();
    let scope_gaps = (!missing.is_empty()).then(|| ScopeGaps {
        count: missing.len(),
        scopes: missing.into_iter().map(ScopeGap::from).collect(),
    });
    let gap_kinds = view.gap_kinds();
    Ok(SummarySnapshot {
        builds: crate::dto::builds(manifest),
        scope_gaps,
        project: manifest.project.name.clone(),
        schema: manifest.schema.clone(),
        tool: format!("{} {}", manifest.tool.name, manifest.tool.version),
        indexers: manifest
            .scopes
            .iter()
            .flat_map(|scope| {
                scope
                    .indexers
                    .iter()
                    .map(|tool| format!("{} {}", tool.name, tool.version))
            })
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect(),
        layers: [
            (
                "base",
                manifest
                    .scopes
                    .iter()
                    .any(|scope| scope.layers.base == LayerState::Present),
            ),
            (
                "syntax",
                manifest
                    .scopes
                    .iter()
                    .any(|scope| scope.layers.syntax == LayerState::Present),
            ),
            (
                "calls",
                manifest
                    .scopes
                    .iter()
                    .any(|scope| scope.layers.calls == LayerState::Present),
            ),
            (
                "build",
                manifest
                    .scopes
                    .iter()
                    .any(|scope| scope.layers.build == LayerState::Present),
            ),
        ]
        .into_iter()
        .filter_map(|(name, present)| present.then_some(name))
        .collect(),
        reference_basis: match view.basis() {
            ReferenceBasis::All => "all",
            ReferenceBasis::SnapshotTestFiles => "snapshot-tests",
            ReferenceBasis::PolicyTestPaths { .. } => "policy-tests",
        },
        files: counts.files,
        definitions: counts.definitions,
        cycle_files: cycles.files_in_cycles,
        cycle_endpoints: cycles.participating_files,
        cycle_excluded_kinds: view.cycle_excluded_kinds().to_vec(),
        cycle_groups: cycles.groups,
        largest_cycle: cycles.largest,
        first_cycle: view.cycles(FIRST)?.items.first().map(cycle),
        cycles: SummaryRows::project(view.cycles(page)?, |row| cycle(&row)),
        gaps: gap_kinds.iter().map(|kind| kind.rows).sum(),
        gap_kinds: gap_kinds.into_iter().map(Into::into).collect(),
        group_gaps: group_gaps(summary, &map.items, rule)?,
        fan_in: SummaryRows::project(view.file_fan_in(page)?, |row| SummaryRank {
            item: row.item.into(),
            files: row.depending_files,
        }),
        rules: report
            .into_iter()
            .flat_map(ReportedSnapshot::policy_rule_names)
            .map(str::to_owned)
            .collect(),
        policy,
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "one projection assembles the paired figures with their evidence"
)]
fn comparison(
    previous: &SummaryView<'_, '_>,
    current: &SummaryView<'_, '_>,
    rule: Option<(PolicyRule<'_>, PolicyRule<'_>)>,
    page: PageRequest,
) -> Result<SummaryComparison, SummaryError> {
    let change = previous.compare(current);
    let policy = rule
        .map(|(before, after)| {
            let policy = previous.compare_policy(current, before, after);
            let counts = |view: &gosanja_viewer_model::structure::summary::PolicyView<'_>| {
                let violations = view.violations(FIRST)?.map_or(0, |page| page.total);
                let undeclared = view
                    .undeclared_directions()
                    .map_or(0, |directions| directions.pairs);
                let unassigned = view.unassigned_files(FIRST)?.map_or(0, |page| page.total);
                Ok::<_, SummaryError>((violations, undeclared, unassigned))
            };
            let (before_violations, before_undeclared, before_unassigned) =
                counts(&policy.previous)?;
            let (after_violations, after_undeclared, after_unassigned) = counts(&policy.current)?;
            let (added, removed) = policy.reported_violations.map_or_else(
                || (Vec::new(), Vec::new()),
                |rows| {
                    (
                        rows.added.into_iter().map(violation).collect(),
                        rows.removed.into_iter().map(violation).collect(),
                    )
                },
            );
            Ok::<_, SummaryError>(SummaryPolicyChange {
                violations: count_figure(before_violations, after_violations, &policy.issues),
                undeclared: count_figure(before_undeclared, after_undeclared, &policy.issues),
                unassigned: count_figure(before_unassigned, after_unassigned, &policy.issues),
                added,
                removed,
            })
        })
        .transpose()?;
    let inventory = change
        .inventory
        .map(|inventory| {
            let mut groups = Vec::new();
            let mut offset = 0;
            loop {
                let batch = inventory.groups.page(PageRequest { offset, limit: 50 })?;
                for group in batch.items {
                    let (kind, module) = match group.module {
                        InventoryModule::PolicyModule(name) => ("policy-module", Some(name.into())),
                        InventoryModule::Unassigned => ("unassigned", None),
                        InventoryModule::Ambiguous => ("ambiguous", None),
                    };
                    let file = |file: &str| SummaryInventoryRow {
                        file: file.into(),
                        definition: None,
                        definition_token: None,
                    };
                    let def =
                        |InventoryItem { file, key }: InventoryItem<'_>| SummaryInventoryRow {
                            file: file.into(),
                            definition: Some(key.into()),
                            definition_token: Some(definition_identity(key)),
                        };
                    groups.push(SummaryInventoryGroup {
                        kind,
                        module,
                        files_added: SummaryRows::project(group.files_added.page(page)?, file),
                        files_removed: SummaryRows::project(group.files_removed.page(page)?, file),
                        definitions_added: SummaryRows::project(
                            group.definitions_added.page(page)?,
                            def,
                        ),
                        definitions_removed: SummaryRows::project(
                            group.definitions_removed.page(page)?,
                            def,
                        ),
                    });
                }
                let Some(next) = batch.next_offset else { break };
                offset = next;
            }
            Ok::<_, SummaryError>(SummaryInventory {
                files_added: inventory.files_added,
                files_removed: inventory.files_removed,
                definitions_added: inventory.definitions_added,
                definitions_removed: inventory.definitions_removed,
                groups,
            })
        })
        .transpose()?;
    let directory = change.directory_directions;
    let (directories_added, directories_removed) = directory.changes.map_or_else(
        || (None, None),
        |changes| {
            (
                Some(directory_directions(changes.added, page)),
                Some(directory_directions(changes.removed, page)),
            )
        },
    );
    Ok(SummaryComparison {
        files: figure(&change.files, |value| *value),
        definitions: figure(&change.definitions, |value| *value),
        cycle_files: figure(&change.cycles, |counts| counts.files_in_cycles),
        cycle_groups: figure(&change.cycles, |counts| counts.groups),
        gaps: figure(&change.gaps, |value| *value),
        directory_directions: figure(&directory.observed, |value| *value),
        module_directions: figure(&change.module_directions.observed, |value| *value),
        cycle_rows: change
            .cycle_groups
            .map(|rows| {
                rows.page(page)
                    .map(|page| SummaryRows::project(page, SummaryCycleChange::from))
            })
            .transpose()?,
        cycle_files_added: change.cycle_files.as_ref().map(|rows| rows.added.len()),
        cycle_files_removed: change.cycle_files.as_ref().map(|rows| rows.removed.len()),
        directories_added,
        directories_removed,
        fan_in_growth: change
            .file_fan_in_growth
            .map(|rows| {
                rows.page(page).map(|page| {
                    SummaryRows::project(page, |row| SummaryGrowth {
                        file: row.file.into(),
                        previous: row.previous,
                        current: row.current,
                        increase: row.increase,
                    })
                })
            })
            .transpose()?,
        fan_in_issues: change.file_fan_in.issues.iter().map(issue).collect(),
        inventory,
        policy,
    })
}

pub(super) fn project(
    model: &SnapshotModel,
    report: Option<&ReportedSnapshot>,
    previous: Option<(&SnapshotModel, Option<&ReportedSnapshot>)>,
    request: &SummaryRequest,
) -> Result<SummaryReply, SummaryError> {
    let page = PageRequest {
        offset: request.offset,
        limit: request.limit,
    };
    let rule = rule_name(report, request.rule.as_deref());
    let reference_filter = |summary: &Summary<'_>| {
        if summary.test_files_available() {
            ReferenceFilter::ExcludeTests
        } else {
            ReferenceFilter::All
        }
    };
    let current_summary = summary(model, report, rule)?;
    let current = current_summary.view(Scope::Snapshot, reference_filter(&current_summary))?;
    let current_result = snapshot(model, report, rule, &current_summary, &current, page)?;
    let build_changes = previous
        .map(|(old, _)| crate::dto::build_changes(old.manifest(), model.manifest()))
        .unwrap_or_default();
    let (previous, comparison) = if let Some((model, report_before)) = previous {
        let before_rule = rule_name(report_before, rule);
        let previous_summary = summary(model, report_before, before_rule)?;
        let previous =
            previous_summary.view(Scope::Snapshot, reference_filter(&previous_summary))?;
        let previous_result = snapshot(
            model,
            report_before,
            before_rule,
            &previous_summary,
            &previous,
            page,
        )?;
        let policy = match (report_before, before_rule, report, rule) {
            (Some(before), Some(before_rule), Some(after), Some(after_rule)) => before
                .with_policy_rule(before_rule, |before| {
                    after.with_policy_rule(after_rule, |after| {
                        comparison(&previous, &current, Some((before, after)), page)
                    })
                })
                .flatten()
                .transpose()?,
            _ => None,
        };
        let comparison = match policy {
            Some(result) => result,
            None => comparison(&previous, &current, None, page)?,
        };
        (Some(previous_result), Some(comparison))
    } else {
        (None, None)
    };
    Ok(SummaryReply {
        build_changes,
        current: current_result,
        previous,
        comparison,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_named_for_a_cycle_have_names_of_their_own() {
        for (first, second, names) in [
            ("src/a.ts", "src/b.ts", ["a.ts", "b.ts"]),
            ("src/a/x.ts", "src/b/y/x.ts", ["a/x.ts", "y/x.ts"]),
            ("a/y/x.ts", "b/y/x.ts", ["a/y/x.ts", "b/y/x.ts"]),
            ("a/x.ts", "x.ts", ["a/x.ts", "x.ts"]),
        ] {
            let cycle = SummaryCycle::from(CycleSide {
                id: String::new(),
                directory: ".",
                files: 3,
                first_files: [Some(first), Some(second)],
            });
            assert_eq!(cycle.first_files, names);
            assert_eq!(cycle.other_files, 1);
        }
    }
}
