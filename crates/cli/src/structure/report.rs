use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{self, Write};

use gosanja_schema::position::Site;
use gosanja_schema::snapshot::{GapKind, LayerState, Manifest, Scope, Tool};
use gosanja_structure_graph::{Edge, LayoutEdge, order};
use serde::Serialize;

use super::policy::{AllowScope, GroupBy, Metric, Module, PathScope, Policy, Rule, Sites};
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
    #[serde(rename = "snapshot-id", skip_serializing_if = "Option::is_none")]
    pub snapshot_id: Option<&'a str>,
}

impl<'a> From<&'a Manifest> for Input<'a> {
    fn from(manifest: &'a Manifest) -> Self {
        Self {
            schema: &manifest.schema,
            tool: &manifest.tool,
            scopes: &manifest.scopes,
            snapshot_id: None,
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
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub modules: Vec<ModuleView<'a>>,
    pub rules: Vec<RuleReport<'a>>,
}

#[derive(Debug, Serialize)]
pub(super) struct ModuleView<'a> {
    pub name: &'a str,
    pub paths: &'a [String],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<&'a str>,
    pub files: Vec<&'a str>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace: Option<super::workspace::Report<'a>>,
    #[serde(flatten)]
    pub guidance: Option<RuleGuidance<'a>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct RuleGuidance<'a> {
    group_by: GroupBy,
    reference_site: Sites,
    incoming: Vec<IncomingDirection<'a>>,
    remaining_incoming: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct ConfigReport<'a> {
    format_version: u32,
    mode: &'static str,
    subject: &'a str,
    policy_scope: PathScope,
    modules: Vec<&'a Module>,
    rules: Vec<ConfigRule<'a>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
struct ConfigRule<'a> {
    name: &'a str,
    group_by: GroupBy,
    #[serde(skip_serializing_if = "Option::is_none")]
    membership: Option<BTreeSet<&'a str>>,
    allowed: Vec<Direction<'a>>,
}

impl<'a> ConfigReport<'a> {
    pub fn new(policy: &'a Policy, subject: &'a str) -> Self {
        let policy_scope = policy.scope.classify(subject);
        let mut modules: Vec<_> = policy
            .modules
            .iter()
            .filter(|module| module.contains(subject))
            .collect();
        modules.sort_unstable_by_key(|module| module.name.as_str());
        let mut rules: Vec<_> = policy
            .rules
            .iter()
            .map(|rule| {
                let mut names = BTreeSet::new();
                if policy_scope == PathScope::Included {
                    if rule.group_by == GroupBy::File {
                        names.insert(subject);
                    } else {
                        names.extend(modules.iter().map(|module| module.name.as_str()));
                    }
                }
                let mut allowed = allowed(rule);
                allowed.retain(|direction| direction.includes(&names));
                ConfigRule {
                    name: &rule.name,
                    group_by: rule.group_by,
                    membership: (rule.group_by != GroupBy::WorkspacePackage).then_some(names),
                    allowed,
                }
            })
            .collect();
        rules.sort_unstable_by_key(|rule| rule.name);
        Self {
            format_version: 1,
            mode: "config-only",
            subject,
            policy_scope,
            modules,
            rules,
        }
    }

    pub fn write_text(&self, mut out: impl Write) -> io::Result<()> {
        writeln!(
            out,
            "declared guidance for {} ({})",
            self.subject,
            enum_name(self.policy_scope)
        )?;
        for module in &self.modules {
            writeln!(out, "\nmodule {}", module.name)?;
            if let Some(description) = &module.description {
                writeln!(out, "{description}")?;
            }
            writeln!(out, "  declared paths: {}", module.paths.join(", "))?;
        }
        for rule in &self.rules {
            writeln!(out, "\n{} · {}", rule.name, enum_name(rule.group_by))?;
            match &rule.membership {
                None => writeln!(out, "  package membership requires a snapshot")?,
                Some(names) if names.is_empty() => writeln!(out, "  no declared membership")?,
                Some(names) => {
                    writeln!(
                        out,
                        "  membership: {}",
                        names.iter().copied().collect::<Vec<_>>().join(", ")
                    )?;
                }
            }
            write_allowed(&mut out, &rule.allowed)?;
        }
        Ok(())
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct Coverage<'a> {
    pub include: &'a [String],
    pub exclude: &'a [String],
    pub files: usize,
    pub groups: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub excluded_files: Option<usize>,
    pub observed_pairs: usize,
    pub held: Held<'a>,
    pub gap_rows: BTreeMap<GapKind, usize>,
    pub notes: Vec<Notice<'a>>,
    pub previous: Vec<Notice<'a>>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct Held<'a> {
    pub count: u64,
    scope: bool,
    only_production: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    incident: Vec<&'a str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    outgoing: Vec<&'a str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pairs: Vec<Direction<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    touching: Vec<&'a str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    except: Vec<Direction<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    test_permitted: Vec<Direction<'a>>,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub(super) struct Direction<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub scope: &'static str,
}

impl Direction<'_> {
    pub fn includes(&self, names: &BTreeSet<&str>) -> bool {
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
    #[serde(flatten)]
    locations: SiteEvidence<'a>,
}

#[derive(Debug, Serialize)]
struct IncomingDirection<'a> {
    from: &'a str,
    to: &'a str,
    #[serde(flatten)]
    locations: SiteEvidence<'a>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
struct SiteEvidence<'a> {
    sites: Vec<Location<'a>>,
    remaining_sites: usize,
}

impl<'a> SiteEvidence<'a> {
    fn new(sites: impl Iterator<Item = &'a Site>) -> Self {
        let sites: BTreeSet<_> = sites.collect();
        Self {
            remaining_sites: sites.len().saturating_sub(3),
            sites: sites.into_iter().take(3).map(Location::from).collect(),
        }
    }

    fn write_text(&self, out: &mut impl Write) -> io::Result<()> {
        for site in &self.sites {
            writeln!(out, "      {}:{}", site.file, site.line)?;
        }
        if self.remaining_sites > 0 {
            writeln!(out, "      {} more sites", self.remaining_sites)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub(super) struct Location<'a> {
    pub file: &'a str,
    pub line: u64,
}

impl<'a> From<&'a Site> for Location<'a> {
    fn from(site: &'a Site) -> Self {
        Self::source(site.file(), site.range().start().0)
    }
}

impl<'a> Location<'a> {
    pub fn source(file: &'a str, zero_based_line: u32) -> Self {
        Self {
            file,
            line: u64::from(zero_based_line) + 1,
        }
    }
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
    let sites = edge
        .sites
        .iter()
        .filter(|site| scope == "all" || (scope == "test") == site.test)
        .map(|site| site.site);
    Evidence {
        direction: Direction {
            from: graph.nodes[from],
            to: graph.nodes[to],
            scope,
        },
        locations: SiteEvidence::new(sites),
    }
}

pub(super) fn incoming<'a>(
    graph: &Graph<'a>,
    rule: &Rule,
    chosen: &BTreeSet<&str>,
) -> RuleGuidance<'a> {
    const LIMIT: usize = 20;
    let mut incoming = Vec::new();
    let mut remaining_incoming = 0;
    for (&(from, to), edge) in &graph.edges {
        if chosen.contains(graph.nodes[to]) && !chosen.contains(graph.nodes[from]) {
            if incoming.len() < LIMIT {
                incoming.push(IncomingDirection {
                    from: graph.nodes[from],
                    to: graph.nodes[to],
                    locations: SiteEvidence::new(edge.sites.iter().map(|site| site.site)),
                });
            } else {
                remaining_incoming += 1;
            }
        }
    }
    RuleGuidance {
        group_by: rule.group_by,
        reference_site: rule.reference_site,
        incoming,
        remaining_incoming,
    }
}

pub(super) fn directions<'a>(
    graph: &Graph<'a>,
    rule: &Rule,
    chosen: Option<&BTreeSet<&str>>,
    allowed: &[Direction<'a>],
) -> (Status, Held<'a>, Vec<Violation<'a>>) {
    let held = held_directions(graph, rule, chosen, allowed);
    let mut violations = Vec::new();
    for (&pair @ (from, to), edge) in &graph.edges {
        if chosen.is_some_and(|names| {
            !names.contains(graph.nodes[from]) && !names.contains(graph.nodes[to])
        }) {
            continue;
        }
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
    } else if held.count != 0
        || graph.impact.scope_unavailable && (graph.nodes.len() < 2 || graph.files.is_empty())
    {
        Status::Indeterminate
    } else {
        Status::NoObservedViolations
    };
    (status, held, violations)
}

fn held_directions<'a>(
    graph: &Graph<'a>,
    rule: &Rule,
    chosen: Option<&BTreeSet<&str>>,
    allowed: &[Direction<'a>],
) -> Held<'a> {
    let impact = &graph.impact;
    let broad_count = |without: Option<&BTreeSet<&str>>| {
        let (mut nodes, mut from, mut to) = (0_u64, 0, 0);
        for (id, name) in graph.nodes.iter().enumerate() {
            if without.is_some_and(|names| names.contains(name)) {
                continue;
            }
            nodes += 1;
            let incident = impact.scope_unavailable || impact.incident.contains(&id);
            from += u64::from(incident || impact.outgoing.contains(&id));
            to += u64::from(incident);
        }
        // Every incident column already has its self-pair excluded in an affected row.
        from * nodes.saturating_sub(1) + (nodes - from) * to
    };
    let mut count = broad_count(None);
    if chosen.is_some() {
        count -= broad_count(chosen);
    }
    let mut except = Vec::new();
    let mut test_permitted = Vec::new();
    for &direction in allowed {
        let (Ok(from), Ok(to)) = (
            graph.nodes.binary_search(&direction.from),
            graph.nodes.binary_search(&direction.to),
        ) else {
            continue;
        };
        if from == to
            || chosen.is_some_and(|names| !direction.includes(names))
            || !impact.broad((from, to))
        {
            continue;
        }
        if direction.scope == "all" {
            except.push(direction);
            count -= 1;
        } else if !rule.exclude_tests && !rule.permits(direction.from, direction.to, false) {
            test_permitted.push(direction);
        }
    }
    let mut pairs = Vec::new();
    for &(from, to) in &impact.pairs {
        let (from_name, to_name) = (graph.nodes[from], graph.nodes[to]);
        if !impact.broad((from, to))
            && chosen.is_none_or(|names| names.contains(from_name) || names.contains(to_name))
            && !rule.permits(from_name, to_name, false)
        {
            pairs.push(Direction {
                from: from_name,
                to: to_name,
                scope: if rule.exclude_tests || rule.permits(from_name, to_name, true) {
                    "production"
                } else {
                    "all"
                },
            });
        }
    }
    let names = |ids: &BTreeSet<usize>| ids.iter().map(|&id| graph.nodes[id]).collect();
    Held {
        count: count + pairs.len() as u64,
        scope: impact.scope_unavailable,
        only_production: rule.exclude_tests,
        incident: names(&impact.incident),
        outgoing: names(&impact.outgoing),
        pairs,
        touching: graph
            .nodes
            .iter()
            .copied()
            .filter(|name| chosen.is_some_and(|names| names.contains(name)))
            .collect(),
        except,
        test_permitted,
    }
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
    if !graph.impact.incident.is_empty() || !graph.impact.outgoing.is_empty() {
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

impl Violation<'_> {
    pub fn includes(&self, names: &BTreeSet<&str>) -> bool {
        self.evidence.direction.includes(names)
            || self.cycle.iter().any(|edge| edge.direction.includes(names))
    }
}

pub(super) fn write_text(report: &Report<'_>, mut out: impl Write) -> io::Result<()> {
    if let Some(module) = report.module {
        writeln!(out, "# {module}")?;
        for module in &report.modules {
            writeln!(out, "\nmodule {}", module.name)?;
            if let Some(description) = module.description {
                writeln!(out, "{description}")?;
            }
            writeln!(out, "  declared paths: {}", module.paths.join(", "))?;
            writeln!(out, "  resolved files: {}", module.files.len())?;
            for file in &module.files {
                writeln!(out, "    {file}")?;
            }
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
        input.write_text(label, &mut out)?;
    }
    for rule in &report.rules {
        let c = &rule.coverage;
        writeln!(out, "\n{} · {}", rule.name, rule.status.label())?;
        write!(
            out,
            "  scope {} · {} files, {} groups, {} observed pairs",
            c.include.join(", "),
            c.files,
            c.groups,
            c.observed_pairs
        )?;
        if let Some(excluded) = c.excluded_files {
            write!(out, ", {excluded} files outside scope")?;
        }
        writeln!(out)?;
        if !c.exclude.is_empty() {
            writeln!(out, "  excluded paths: {}", c.exclude.join(", "))?;
        }
        writeln!(
            out,
            "  {} violations, {} held pairs, {} gap rows",
            rule.violations.len(),
            c.held.count,
            c.gap_rows.values().sum::<usize>()
        )?;
        write_allowed(&mut out, &rule.allowed)?;
        if let Some(guidance) = &rule.guidance {
            writeln!(
                out,
                "  incoming dependencies (group-by {}, reference-site {}):",
                enum_name(guidance.group_by),
                enum_name(guidance.reference_site)
            )?;
            if guidance.incoming.is_empty() {
                writeln!(out, "    none")?;
            }
            for direction in &guidance.incoming {
                writeln!(out, "    {} -> {}", direction.from, direction.to)?;
                direction.locations.write_text(&mut out)?;
            }
            if guidance.remaining_incoming > 0 {
                writeln!(
                    out,
                    "    {} more incoming directions",
                    guidance.remaining_incoming
                )?;
            }
        }
        write_holds(&mut out, &c.held)?;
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

impl Input<'_> {
    fn write_text(&self, label: &str, out: &mut impl Write) -> io::Result<()> {
        writeln!(
            out,
            "{label}: snapshot {} · {} {}",
            self.schema, self.tool.name, self.tool.version
        )?;
        if let Some(snapshot_id) = self.snapshot_id {
            writeln!(out, "  snapshot id: {snapshot_id}")?;
        }
        for scope in self.scopes {
            writeln!(
                out,
                "  scope {} · base {} · syntax {}",
                scope.path,
                enum_name(scope.layers.base),
                enum_name(scope.layers.syntax)
            )?;
            if self.snapshot_id.is_some() {
                if let Some(adapter) = &scope.adapter {
                    writeln!(out, "    adapter: {} {}", adapter.name, adapter.version)?;
                }
                for indexer in &scope.indexers {
                    writeln!(out, "    indexer: {} {}", indexer.name, indexer.version)?;
                }
                for build in &scope.builds {
                    if let Some(profile) = &build.profile {
                        writeln!(out, "    build {} · profile {profile}", build.id)?;
                    }
                }
            }
        }
        Ok(())
    }
}

fn write_allowed(out: &mut impl Write, directions: &[Direction<'_>]) -> io::Result<()> {
    for direction in directions {
        writeln!(
            out,
            "  allowed: {} -> {} ({})",
            direction.from, direction.to, direction.scope
        )?;
    }
    Ok(())
}

fn enum_name(value: impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        _ => unreachable!("a layer or gap name is a string"),
    }
}

fn write_holds(out: &mut impl Write, held: &Held<'_>) -> io::Result<()> {
    if held.count == 0 {
        return Ok(());
    }
    if held.scope {
        writeln!(out, "  held across scope")?;
    }
    for (label, names) in [
        ("held incident to", &held.incident),
        ("held outgoing from", &held.outgoing),
        ("holds shown for", &held.touching),
    ] {
        if !names.is_empty() {
            writeln!(out, "  {label}: {}", names.join(", "))?;
        }
    }
    if held.only_production {
        writeln!(out, "  holds apply to production references")?;
    }
    for (label, directions) in [
        ("held", &held.pairs),
        ("except", &held.except),
        ("held production only", &held.test_permitted),
    ] {
        for direction in directions {
            writeln!(out, "  {label}: {} -> {}", direction.from, direction.to)?;
        }
    }
    Ok(())
}

fn write_evidence(out: &mut impl Write, evidence: &Evidence<'_>) -> io::Result<()> {
    let d = evidence.direction;
    writeln!(out, "    {} -> {} ({})", d.from, d.to, d.scope)?;
    evidence.locations.write_text(out)
}

fn write_notices(out: &mut impl Write, side: &str, notes: &[Notice<'_>]) -> io::Result<()> {
    for notice in notes {
        write!(out, "  {side} {}", notice.reason)?;
        if let Some(gap) = notice.gap {
            write!(out, " ({})", enum_name(gap))?;
        }
        if let Some(layer) = notice.layer {
            write!(out, " {}", enum_name(layer))?;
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
