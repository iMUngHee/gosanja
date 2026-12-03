use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{self, Write};

use gosanja_schema::snapshot::{GapKind, LayerState, Manifest, Scope, Tool};
use gosanja_structure_graph::{Edge, LayoutEdge, order};
use serde::Serialize;

use super::policy::{AllowScope, Metric, Rule};
use super::projection::{Graph, Notice, Pair};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Status {
    #[default]
    NoObservedViolations,
    Indeterminate,
    Violation,
}

impl Status {
    pub fn code(self) -> u8 {
        match self {
            Self::NoObservedViolations => 0,
            Self::Indeterminate => 4,
            Self::Violation => 1,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::NoObservedViolations => "no violations in observed scope",
            Self::Indeterminate => "indeterminate",
            Self::Violation => "observed violation",
        }
    }
}

#[derive(Debug, Serialize)]
pub(super) struct Input<'a> {
    schema: &'a str,
    tool: &'a Tool,
    scopes: &'a [Scope],
}

impl<'a> From<&'a Manifest> for Input<'a> {
    fn from(manifest: &'a Manifest) -> Self {
        Self {
            schema: &manifest.schema,
            tool: &manifest.tool,
            scopes: &manifest.scopes,
        }
    }
}

#[derive(Debug, Serialize)]
pub(super) struct Inputs<'a> {
    pub current: Input<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<Input<'a>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct Report<'a> {
    pub format_version: u32,
    pub status: Status,
    pub inputs: Inputs<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<&'a str>,
    pub rules: Vec<RuleReport<'a>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct RuleReport<'a> {
    pub name: &'a str,
    pub status: Status,
    pub coverage: Coverage<'a>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed: Vec<Direction<'a>>,
    pub violations: Vec<Violation<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comparison: Option<Comparison<'a>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct Coverage<'a> {
    pub include: &'a [String],
    pub exclude: &'a [String],
    pub files: usize,
    pub groups: usize,
    pub excluded_files: usize,
    pub observed_pairs: usize,
    pub held_pairs: Vec<Direction<'a>>,
    pub gap_rows: BTreeMap<GapKind, usize>,
    pub notes: Vec<Notice<'a>>,
    pub previous: Vec<Notice<'a>>,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub(super) struct Direction<'a> {
    from: &'a str,
    to: &'a str,
    scope: &'static str,
}

impl Direction<'_> {
    fn includes(&self, names: &BTreeSet<&str>) -> bool {
        names.contains(self.from) || names.contains(self.to)
    }
}

#[derive(Debug, Serialize)]
pub(super) struct Violation<'a> {
    pub kind: &'static str,
    #[serde(flatten)]
    pub evidence: Evidence<'a>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cycle: Vec<Evidence<'a>>,
    #[serde(rename = "remaining-cycle-edges")]
    pub remaining_cycle_edges: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct Evidence<'a> {
    #[serde(flatten)]
    direction: Direction<'a>,
    sites: Vec<Location<'a>>,
    remaining_sites: usize,
}

#[derive(Debug, Serialize)]
pub(super) struct Location<'a> {
    file: &'a str,
    line: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
struct Totals {
    nodes_in_cycles: usize,
    edges_in_cycles: usize,
}

impl Totals {
    fn metric(self, metric: Metric) -> usize {
        match metric {
            Metric::NodesInCycles => self.nodes_in_cycles,
            Metric::EdgesInCycles => self.edges_in_cycles,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct Comparison<'a> {
    current: Totals,
    previous: Option<Totals>,
    added_components: Vec<Vec<&'a str>>,
    removed_components: Vec<Vec<&'a str>>,
    #[serde(rename = "observed-comparison")]
    observed: Option<Status>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
}

pub(super) fn allowed(rule: &Rule) -> Vec<Direction<'_>> {
    let mut result: Vec<_> = rule
        .allowed
        .iter()
        .flatten()
        .map(|allow| Direction {
            from: &allow.from,
            to: &allow.to,
            scope: if allow.scope == Some(AllowScope::Test) {
                "test"
            } else {
                "all"
            },
        })
        .collect();
    result.sort_unstable_by_key(|edge| (edge.from, edge.to, edge.scope));
    result
}

fn evidence<'a>(
    graph: &Graph<'a>,
    edge: &Edge<'a>,
    (from, to): Pair,
    scope: &'static str,
) -> Evidence<'a> {
    let sites: BTreeSet<_> = edge
        .sites
        .iter()
        .filter(|site| scope == "all" || (scope == "test") == site.test)
        .map(|site| site.site)
        .collect();
    let remaining_sites = sites.len().saturating_sub(3);
    let sites = sites
        .into_iter()
        .take(3)
        .map(|site| Location {
            file: site.file(),
            line: u64::from(site.range().start().0) + 1,
        })
        .collect();
    Evidence {
        direction: Direction {
            from: graph.nodes[from],
            to: graph.nodes[to],
            scope,
        },
        sites,
        remaining_sites,
    }
}

pub(super) fn directions<'a>(
    graph: &Graph<'a>,
    rule: &Rule,
) -> (Status, Vec<Direction<'a>>, Vec<Violation<'a>>) {
    let mut held = Vec::new();
    if graph.impact.scope_unavailable
        || !graph.impact.incident.is_empty()
        || !graph.impact.outgoing.is_empty()
        || !graph.impact.incoming.is_empty()
        || !graph.impact.pairs.is_empty()
    {
        for (from_id, &from) in graph.nodes.iter().enumerate() {
            for (to_id, &to) in graph.nodes.iter().enumerate() {
                if from_id != to_id
                    && graph.impact.contains((from_id, to_id))
                    && !rule.permits(from, to, false)
                {
                    held.push(Direction {
                        from,
                        to,
                        scope: if rule.permits(from, to, true) || rule.exclude_tests {
                            "production"
                        } else {
                            "all"
                        },
                    });
                }
            }
        }
    }
    let mut violations = Vec::new();
    for (&pair @ (from, to), edge) in &graph.edges {
        for (scope, count, test) in [
            ("production", edge.counts.production, false),
            ("test", edge.counts.recorded - edge.counts.production, true),
        ] {
            if count > 0 && !rule.permits(graph.nodes[from], graph.nodes[to], test) {
                violations.push(Violation {
                    kind: "forbidden-dependency",
                    evidence: evidence(graph, edge, pair, scope),
                    cycle: Vec::new(),
                    remaining_cycle_edges: 0,
                });
            }
        }
    }
    let status = if !violations.is_empty() {
        Status::Violation
    } else if !held.is_empty()
        || graph.impact.scope_unavailable && (graph.nodes.len() < 2 || graph.files.is_empty())
    {
        Status::Indeterminate
    } else {
        Status::NoObservedViolations
    };
    (status, held, violations)
}

#[derive(Debug)]
struct Cycles<'a> {
    totals: Totals,
    components: BTreeSet<Vec<&'a str>>,
}

fn cycles<'a>(nodes: &[&'a str], pairs: impl IntoIterator<Item = Pair>) -> Cycles<'a> {
    let edges: Vec<_> = pairs
        .into_iter()
        .map(|(from, to)| LayoutEdge {
            from,
            to,
            layer_constraint: true,
            weight: None,
        })
        .collect();
    let positions = order(nodes, &edges, false);
    let mut by_component: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (&name, position) in nodes.iter().zip(&positions) {
        by_component
            .entry(position.component)
            .or_default()
            .push(name);
    }
    let nodes_in_cycles = by_component
        .values()
        .filter(|members| members.len() > 1)
        .map(Vec::len)
        .sum();
    let edges_in_cycles = edges
        .iter()
        .filter(|edge| positions[edge.from].component == positions[edge.to].component)
        .count();
    Cycles {
        totals: Totals {
            nodes_in_cycles,
            edges_in_cycles,
        },
        components: by_component
            .into_values()
            .filter(|members| members.len() > 1)
            .collect(),
    }
}

fn upper(graph: &Graph<'_>, observed: Totals) -> Totals {
    if graph.impact.scope_unavailable {
        return Totals {
            nodes_in_cycles: usize::MAX,
            edges_in_cycles: usize::MAX,
        };
    }
    if !graph.impact.incident.is_empty()
        || !graph.impact.outgoing.is_empty()
        || !graph.impact.incoming.is_empty()
    {
        let nodes = graph.nodes.len();
        return Totals {
            nodes_in_cycles: nodes,
            edges_in_cycles: nodes.saturating_mul(nodes.saturating_sub(1)),
        };
    }
    if graph.impact.pairs.is_empty() {
        return observed;
    }
    let pairs: BTreeSet<_> = graph
        .edges
        .keys()
        .chain(&graph.impact.pairs)
        .copied()
        .collect();
    cycles(&graph.nodes, pairs).totals
}

fn comparable(current: &Graph<'_>, previous: &Graph<'_>, rule: &Rule, tool_matches: bool) -> bool {
    tool_matches
        && !current.scopes.is_empty()
        && current.scopes.len() == previous.scopes.len()
        && current.scopes.iter().zip(&previous.scopes).all(|(a, b)| {
            a.path == b.path
                && a.adapter == b.adapter
                && a.indexers == b.indexers
                && a.layers.base == LayerState::Present
                && b.layers.base == LayerState::Present
                && (rule.test_attribute_pattern.is_none()
                    || a.layers.syntax == LayerState::Present
                        && b.layers.syntax == LayerState::Present)
        })
}

pub(super) fn compare<'a>(
    graph: &Graph<'a>,
    previous: Option<&Graph<'a>>,
    rule: &Rule,
    tool_matches: bool,
) -> (Status, Comparison<'a>, Vec<Violation<'a>>) {
    let new = cycles(&graph.nodes, graph.edges.keys().copied());
    let mut comparison = Comparison {
        current: new.totals,
        previous: None,
        added_components: Vec::new(),
        removed_components: Vec::new(),
        observed: None,
        reason: None,
    };
    let Some(previous) = previous else {
        comparison.reason = Some("previous snapshot required");
        return (Status::Indeterminate, comparison, Vec::new());
    };
    let old = cycles(&previous.nodes, previous.edges.keys().copied());
    comparison.previous = Some(old.totals);
    comparison.added_components = new
        .components
        .difference(&old.components)
        .cloned()
        .collect();
    comparison.removed_components = old
        .components
        .difference(&new.components)
        .cloned()
        .collect();
    let metrics = rule
        .non_increasing
        .as_deref()
        .expect("cycle rule has comparison metrics");
    let greater = |a: Totals, b: Totals| {
        metrics
            .iter()
            .map(|&metric| a.metric(metric))
            .gt(metrics.iter().map(|&metric| b.metric(metric)))
    };
    comparison.observed = Some(if greater(new.totals, old.totals) {
        Status::Violation
    } else {
        Status::NoObservedViolations
    });
    let status = if !comparable(graph, previous, rule, tool_matches) {
        comparison.reason = Some("snapshot scopes, required layers or tooling cannot be compared");
        Status::Indeterminate
    } else if greater(new.totals, upper(previous, old.totals)) {
        Status::Violation
    } else if !greater(upper(graph, new.totals), old.totals) {
        Status::NoObservedViolations
    } else {
        comparison.reason = Some("missing observations could change the cycle comparison");
        Status::Indeterminate
    };
    let violations = if status == Status::Violation {
        cycle_evidence(graph, previous, &new)
    } else {
        Vec::new()
    };
    (status, comparison, violations)
}

fn cycle_evidence<'a>(
    graph: &Graph<'a>,
    previous: &Graph<'_>,
    cycles: &Cycles<'a>,
) -> Vec<Violation<'a>> {
    let mut violations = Vec::new();
    let old: BTreeSet<_> = previous
        .edges
        .keys()
        .map(|&(from, to)| (previous.nodes[from], previous.nodes[to]))
        .collect();
    for component in &cycles.components {
        let member = |id: usize| component.binary_search(&graph.nodes[id]).is_ok();
        let mut pairs = graph
            .edges
            .keys()
            .copied()
            .filter(|&(from, to)| member(from) && member(to));
        let Some(first) =
            pairs.find(|&(from, to)| !old.contains(&(graph.nodes[from], graph.nodes[to])))
        else {
            continue;
        };
        let mut path = vec![first];
        let mut visited = BTreeMap::from([(first.1, first.1)]);
        let mut pending = VecDeque::from([first.1]);
        while let Some(from) = pending.pop_front() {
            if from == first.0 {
                let mut vertex = from;
                let mut back = Vec::new();
                while vertex != first.1 {
                    let parent = visited[&vertex];
                    back.push((parent, vertex));
                    vertex = parent;
                }
                path.extend(back.into_iter().rev());
                break;
            }
            for (&(_, to), _) in graph.edges.range((from, 0)..=(from, usize::MAX)) {
                if member(to)
                    && let std::collections::btree_map::Entry::Vacant(entry) = visited.entry(to)
                {
                    entry.insert(from);
                    pending.push_back(to);
                }
            }
        }
        let cycle = path
            .iter()
            .take(12)
            .map(|&pair| evidence(graph, &graph.edges[&pair], pair, "all"))
            .collect();
        violations.push(Violation {
            kind: "cycle-regression",
            evidence: evidence(graph, &graph.edges[&first], first, "all"),
            cycle,
            remaining_cycle_edges: path.len().saturating_sub(12),
        });
    }
    violations
}

impl RuleReport<'_> {
    pub fn narrow(&mut self, names: &BTreeSet<&str>) {
        let scope_held =
            self.status == Status::Indeterminate && self.coverage.held_pairs.is_empty();
        self.allowed.retain(|direction| direction.includes(names));
        self.coverage
            .held_pairs
            .retain(|direction| direction.includes(names));
        self.coverage.notes.retain(|note| {
            note.groups.is_empty() || note.groups.iter().any(|group| names.contains(group))
        });
        self.violations.retain(|violation| {
            violation.evidence.direction.includes(names)
                || violation
                    .cycle
                    .iter()
                    .any(|edge| edge.direction.includes(names))
        });
        if self.comparison.is_none() {
            self.status = if !self.violations.is_empty() {
                Status::Violation
            } else if scope_held || !self.coverage.held_pairs.is_empty() {
                Status::Indeterminate
            } else {
                Status::NoObservedViolations
            };
        }
    }
}

pub(super) fn write_text(report: &Report<'_>, mut out: impl Write) -> io::Result<()> {
    if let Some(module) = report.module {
        writeln!(out, "# {module}")?;
        if let Some(description) = report.description {
            writeln!(out, "\n{description}\n")?;
        }
    }
    writeln!(out, "{}", report.status.label())?;
    for (label, input) in std::iter::once(("current", &report.inputs.current)).chain(
        report
            .inputs
            .previous
            .iter()
            .map(|previous| ("previous", previous)),
    ) {
        writeln!(
            out,
            "{label}: snapshot {} · {} {}",
            input.schema, input.tool.name, input.tool.version
        )?;
        for scope in input.scopes {
            writeln!(
                out,
                "  scope {} · base {:?} · syntax {:?}",
                scope.path, scope.layers.base, scope.layers.syntax
            )?;
        }
    }
    for rule in &report.rules {
        let c = &rule.coverage;
        writeln!(out, "\n{} · {}", rule.name, rule.status.label())?;
        writeln!(
            out,
            "  scope {} · {} files, {} groups, {} observed pairs, {} files outside scope",
            c.include.join(", "),
            c.files,
            c.groups,
            c.observed_pairs,
            c.excluded_files
        )?;
        if !c.exclude.is_empty() {
            writeln!(out, "  excluded paths: {}", c.exclude.join(", "))?;
        }
        writeln!(
            out,
            "  {} violations, {} held pairs, {} gap rows",
            rule.violations.len(),
            c.held_pairs.len(),
            c.gap_rows.values().sum::<usize>()
        )?;
        for direction in &rule.allowed {
            writeln!(
                out,
                "  allowed: {} -> {} ({})",
                direction.from, direction.to, direction.scope
            )?;
        }
        for direction in &c.held_pairs {
            writeln!(
                out,
                "  held: {} -> {} ({})",
                direction.from, direction.to, direction.scope
            )?;
        }
        write_notices(&mut out, "current", &c.notes)?;
        write_notices(&mut out, "previous", &c.previous)?;
        if let Some(comparison) = &rule.comparison {
            write_comparison(&mut out, comparison)?;
        }
        for violation in &rule.violations {
            writeln!(out, "  {}", violation.kind)?;
            if violation.cycle.is_empty() {
                write_evidence(&mut out, &violation.evidence)?;
            } else {
                for edge in &violation.cycle {
                    write_evidence(&mut out, edge)?;
                }
                if violation.remaining_cycle_edges > 0 {
                    writeln!(
                        out,
                        "      {} more cycle edges",
                        violation.remaining_cycle_edges
                    )?;
                }
            }
        }
    }
    Ok(())
}

fn write_evidence(out: &mut impl Write, evidence: &Evidence<'_>) -> io::Result<()> {
    let d = evidence.direction;
    writeln!(out, "    {} -> {} ({})", d.from, d.to, d.scope)?;
    for site in &evidence.sites {
        writeln!(out, "      {}:{}", site.file, site.line)?;
    }
    if evidence.remaining_sites > 0 {
        writeln!(out, "      {} more sites", evidence.remaining_sites)?;
    }
    Ok(())
}

fn write_notices(out: &mut impl Write, side: &str, notes: &[Notice<'_>]) -> io::Result<()> {
    for notice in notes {
        write!(out, "  {side} {}", notice.reason)?;
        if let Some(gap) = notice.gap {
            write!(out, " ({gap:?})")?;
        }
        if let Some(code) = notice.code {
            write!(out, " {code}")?;
        }
        if let Some(path) = notice.path {
            write!(out, " {path}")?;
        }
        if let Some(line) = notice.line {
            write!(out, ":{line}")?;
        }
        if !notice.groups.is_empty() {
            write!(out, " [{}]", notice.groups.join(", "))?;
        }
        if let Some(count) = notice.occurrences {
            write!(out, " · {count} occurrences")?;
        }
        writeln!(out)?;
    }
    Ok(())
}

fn write_comparison(out: &mut impl Write, comparison: &Comparison<'_>) -> io::Result<()> {
    let current = comparison.current;
    if let Some(old) = comparison.previous {
        writeln!(
            out,
            "  observed cyclic nodes {} -> {}, internal edges {} -> {}",
            old.nodes_in_cycles,
            current.nodes_in_cycles,
            old.edges_in_cycles,
            current.edges_in_cycles
        )?;
    } else {
        writeln!(
            out,
            "  observed cyclic nodes {}, internal edges {}",
            current.nodes_in_cycles, current.edges_in_cycles
        )?;
    }
    if let Some(reason) = comparison.reason {
        writeln!(out, "  {reason}")?;
    }
    for (label, components) in [
        ("added", &comparison.added_components),
        ("removed", &comparison.removed_components),
    ] {
        for members in components {
            writeln!(out, "  {label} observed component: {}", members.join(", "))?;
        }
    }
    Ok(())
}
