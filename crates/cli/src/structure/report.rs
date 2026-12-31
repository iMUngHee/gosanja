use std::collections::{BTreeMap, BTreeSet};

use gosanja_schema::position::Site;
use gosanja_schema::snapshot::{Context, GapKind, Manifest, Scope, Tool};
use gosanja_structure_graph::Edge;
use serde::Serialize;

use super::evidence::{Direction, Location, Notice};
use super::policy::{GroupBy, Kind, Module, PathScope, Policy, Sites};
use super::projection::{Graph, Pair};

pub(super) mod check;
pub(super) mod comparison;
pub(super) mod cyclic;
pub(super) mod directions;
pub(super) mod review;
mod steps;
pub(super) mod text;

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
}

#[derive(Debug, Serialize)]
pub(super) struct Input<'a> {
    pub schema: &'a str,
    pub tool: &'a Tool,
    scopes: &'a [Scope],
    #[serde(rename = "snapshot-id")]
    snapshot_id: &'a str,
}

impl<'a> Input<'a> {
    pub fn identified(manifest: &'a Manifest, snapshot_id: &'a str) -> Self {
        Self {
            schema: &manifest.schema,
            tool: &manifest.tool,
            scopes: &manifest.scopes,
            snapshot_id,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schema: Option<&'static str>,
    pub status: Status,
    pub inputs: Inputs<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<&'a str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub modules: Vec<ModuleView<'a>>,
    #[serde(flatten)]
    pub check: Option<Check<'a>>,
    pub rules: Vec<RuleReport<'a>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct Check<'a> {
    pub policy_id: &'a str,
    pub modules: Vec<&'a Module>,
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
    pub workspace: Option<super::projection::workspace::Report<'a>>,
    #[serde(flatten)]
    pub guidance: Option<RuleGuidance<'a>>,
    #[serde(flatten)]
    pub check: Option<check::RuleCheck<'a>>,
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
    #[serde(skip)]
    kind: Kind,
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
                let mut allowed = directions::allowed(rule);
                allowed.retain(|direction| direction.includes(&names));
                ConfigRule {
                    name: &rule.name,
                    kind: rule.kind,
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
    pub scope: bool,
    only_production: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub incident: Vec<&'a str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub outgoing: Vec<&'a str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pairs: Vec<Direction<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    touching: Vec<&'a str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    except: Vec<Direction<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    test_permitted: Vec<Direction<'a>>,
}

impl Held<'_> {
    /// Whether the notice says what is missing about an end of one of the directions.
    pub fn has_end_in(&self, notice: &Notice<'_>) -> bool {
        let ends = || match notice.groups.as_slice() {
            [] => self.scope,
            groups => groups.iter().any(|group| self.has_end(group)),
        };
        self.count != 0 && notice.held && ends()
    }

    fn has_end(&self, group: &str) -> bool {
        if !self.touching.is_empty() {
            let mut others = self.touching.iter().filter(|&&other| other != group);
            return others.any(|other| self.holds(group, other) || self.holds(other, group));
        }
        // A group in doubt has a held direction with every other one.
        self.scope
            || !self.incident.is_empty()
            || !self.outgoing.is_empty()
            || self
                .pairs
                .iter()
                .any(|pair| [pair.from, pair.to].contains(&group))
    }

    /// Whether this direction, which touches the selected groups, is held.
    fn holds(&self, from: &str, to: &str) -> bool {
        let listed = |rows: &[Direction<'_>]| {
            rows.iter()
                .any(|direction| (direction.from, direction.to) == (from, to))
        };
        let in_doubt = self.scope
            || self.incident.contains(&from)
            || self.incident.contains(&to)
            || self.outgoing.contains(&from);
        in_doubt && !listed(&self.except) || listed(&self.pairs)
    }
}

#[derive(Debug, Serialize)]
pub(super) struct Violation<'a> {
    pub kind: &'static str,
    /// Every group that the refused cycle or knot of cycles joins.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<&'a str>,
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
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
struct Totals {
    nodes_in_cycles: usize,
    edges_in_cycles: usize,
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

impl RuleReport<'_> {
    /// Whether the snapshot was made without a layer that the rule needs.
    pub fn lacks_a_layer(&self) -> bool {
        let mut notes = self.coverage.notes.iter();
        notes.any(|note| note.reason == "required-layer-unavailable")
    }
}

impl Violation<'_> {
    pub fn includes(&self, names: &BTreeSet<&str>) -> bool {
        self.members.iter().any(|name| names.contains(name))
            || self.evidence.direction.includes(names)
            || self.cycle.iter().any(|edge| edge.direction.includes(names))
    }
}

pub(super) struct Unreported<'a> {
    pub previous: bool,
    pub context: &'a Context,
    pub path: &'a str,
}

pub(super) struct BuildReport<'a> {
    pub context: &'a Context,
    pub report: Report<'a>,
}

// A declaration is a candidate for removal only with complete evidence
// from every build. Keep unresolved package references out of this list.
pub(super) fn unused<'a>(builds: &[BuildReport<'a>]) -> Vec<(&'a str, Direction<'a>)> {
    let mut used = BTreeMap::new();
    for build in builds {
        for rule in &build.report.rules {
            let check = rule.check.as_ref().expect("whole-policy check");
            for row in &check.directions.declared {
                let d = row.direction;
                *used
                    .entry((rule.name, d.from, d.to, d.scope))
                    .or_insert(false) |=
                    row.evidence_held || row.count != 0 || row.unresolved_count != 0;
            }
        }
    }
    used.into_iter()
        .filter_map(|((name, from, to, scope), seen)| {
            (!seen).then_some((name, Direction { from, to, scope }))
        })
        .collect()
}
