use std::collections::BTreeSet;

use gosanja_schema::snapshot::{Scope, Tool};
use serde::Deserialize;

use crate::SnapshotModel;

use super::super::{
    DeclaredDirection, EvidenceScope, GroupMembership, ObservationKind, ObservedDirection,
    PermissionScope, PolicyGrouping, PolicyReferenceSite, PolicyRelation, PolicyRule,
    PolicyRuleKind, PolicySite, PolicyStatus, PolicyTargetPlacement, PolicyViolation,
    ViolationDirection, ViolationKind,
};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct Report {
    pub format_version: u32,
    pub schema: Option<String>,
    pub policy_id: String,
    pub inputs: Inputs,
    pub modules: Vec<Module>,
    pub rules: Vec<Rule>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Inputs {
    pub current: Input,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct Input {
    pub snapshot_id: String,
    pub schema: String,
    pub tool: Tool,
    pub scopes: Vec<Scope>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Module {
    pub name: String,
    pub description: Option<String>,
    paths: Vec<String>,
}

impl Module {
    pub(super) fn includes(&self, path: &str) -> bool {
        self.paths.iter().any(|selector| matches(path, selector))
    }

    pub(super) fn declaration(&self, coverage: &Coverage) -> String {
        format!("{:?}", (&self.paths, &coverage.include, &coverage.exclude))
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct Rule {
    pub name: String,
    pub coverage: Coverage,
    pub test_site_pattern: Option<String>,
    pub test_file_paths: Option<Vec<String>>,
    pub relations: Option<Vec<PolicyRelation>>,
    pub reference_site: Option<PolicyReferenceSite>,
    pub target_placement: Option<PolicyTargetPlacement>,
    pub group_by: Option<PolicyGrouping>,
    pub exclude_tests: Option<bool>,
    pub test_entity_and_ancestors: Option<bool>,
    kind: PolicyRuleKind,
    status: PolicyStatus,
    membership: Membership,
    directions: Directions,
    violations: Vec<Violation>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Coverage {
    include: Vec<String>,
    exclude: Vec<String>,
    held: Held,
    notes: Vec<Notice>,
}

impl Coverage {
    pub(super) fn includes(&self, path: &str) -> bool {
        self.include.iter().any(|selector| matches(path, selector))
            && !self.exclude.iter().any(|selector| matches(path, selector))
    }

    fn unassigned_files(&self) -> impl Iterator<Item = &str> {
        self.notes
            .iter()
            .filter(|notice| notice.reason == "unassigned-file")
            .filter_map(|notice| notice.path.as_deref())
    }
}

/// A coverage notice. Its reason is extensible text, so an unknown one is accepted.
#[derive(Debug, Deserialize)]
struct Notice {
    reason: String,
    path: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Held {
    count: usize,
    scope: bool,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum MembershipBasis {
    File,
    PathSelector,
    CompilerPackageWitnesses,
}

#[derive(Debug, Deserialize)]
struct Membership {
    basis: MembershipBasis,
    groups: Vec<Group>,
}

#[derive(Debug, Deserialize)]
struct Group {
    name: String,
    files: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Directions {
    declared: Vec<Declaration>,
    observed: Vec<Observation>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Declaration {
    from: String,
    to: String,
    scope: PermissionScope,
    count: u64,
    unresolved_count: u64,
    evidence_held: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Observation {
    from: String,
    to: String,
    scope: EvidenceScope,
    kind: ObservationKind,
    count: u64,
    declared: bool,
    evidence_held: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Violation {
    kind: ViolationKind,
    #[serde(default)]
    members: Vec<String>,
    remaining_cycle_edges: usize,
    #[serde(flatten)]
    direction: Location,
    #[serde(default)]
    cycle: Vec<Location>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Location {
    from: String,
    to: String,
    scope: EvidenceScope,
    sites: Vec<Site>,
    remaining_sites: usize,
}

#[derive(Debug, Deserialize)]
struct Site {
    file: String,
    line: u32,
}

impl Declaration {
    fn direction(&self) -> DeclaredDirection<'_> {
        DeclaredDirection {
            from: &self.from,
            to: &self.to,
            permission: self.scope,
            references: self.count,
            unresolved_references: self.unresolved_count,
            evidence_held: self.evidence_held,
        }
    }
}

impl Observation {
    fn direction(&self) -> ObservedDirection<'_> {
        ObservedDirection {
            from: &self.from,
            to: &self.to,
            scope: self.scope,
            kind: self.kind,
            references: self.count,
            declared: self.declared,
            evidence_held: self.evidence_held,
        }
    }
}

impl Location {
    fn sites(&self) -> Vec<PolicySite<'_>> {
        self.sites
            .iter()
            .map(|site| PolicySite {
                file: &site.file,
                line: site.line,
            })
            .collect()
    }

    fn direction<'a>(&'a self, sites: &'a [PolicySite<'a>]) -> ViolationDirection<'a> {
        ViolationDirection {
            from: &self.from,
            to: &self.to,
            scope: self.scope,
            sites,
            remaining_sites: self.remaining_sites,
        }
    }

    fn valid(&self) -> bool {
        !self.from.is_empty()
            && !self.to.is_empty()
            && self
                .sites
                .iter()
                .all(|site| crate::load::valid_path(&site.file) && site.line != 0)
    }
}

impl Report {
    pub(super) fn rule(&self, name: &str) -> Option<&Rule> {
        self.rules.iter().find(|rule| rule.name == name)
    }
}

impl Rule {
    pub(super) fn valid_membership(&self, snapshot: &SnapshotModel) -> bool {
        let valid_paths = |paths: &[String]| {
            paths.windows(2).all(|pair| pair[0] < pair[1])
                && paths.iter().all(|path| snapshot.file_index(path).is_some())
        };
        let test_paths = match (&self.test_site_pattern, &self.test_file_paths) {
            (Some(_), Some(paths)) => valid_paths(paths),
            (None, None) => true,
            _ => false,
        };
        let mut names = BTreeSet::new();
        test_paths
            && self
                .coverage
                .unassigned_files()
                .all(|path| snapshot.file_index(path).is_some())
            && self.membership.groups.iter().all(|group| {
                !group.name.is_empty()
                    && names.insert(group.name.as_str())
                    && valid_paths(&group.files)
            })
    }

    pub(super) fn valid_directions(&self) -> bool {
        self.directions
            .declared
            .iter()
            .all(|row| !row.from.is_empty() && !row.to.is_empty())
            && self.directions.observed.iter().all(|row| {
                row.count != 0
                    && row.scope != EvidenceScope::All
                    && !row.from.is_empty()
                    && !row.to.is_empty()
            })
            && self
                .violations
                .iter()
                .all(|row| row.direction.valid() && row.cycle.iter().all(Location::valid))
    }

    /// Whether the rule refuses cycles. Its violations, and no others, name their members.
    pub(super) fn refuses_cycles(&self) -> bool {
        self.kind == PolicyRuleKind::NoCycles
    }

    /// Whether each refused cycle has several members in order and a way around some of them.
    pub(super) fn valid_members(&self) -> bool {
        self.violations.iter().all(|row| {
            if self.refuses_cycles() {
                row.kind == ViolationKind::Cycle
                    && row.members.len() > 1
                    && row.members.iter().all(|name| !name.is_empty())
                    && row.members.windows(2).all(|pair| pair[0] < pair[1])
                    && row.cycle.len() > 1
            } else {
                row.kind != ViolationKind::Cycle && row.members.is_empty()
            }
        })
    }

    pub(super) fn visit<T>(&self, policy_id: &str, visit: impl FnOnce(PolicyRule<'_>) -> T) -> T {
        let files: Vec<Vec<_>> = self
            .membership
            .groups
            .iter()
            .map(|group| group.files.iter().map(String::as_str).collect())
            .collect();
        let groups: Vec<_> = self
            .membership
            .groups
            .iter()
            .zip(&files)
            .map(|(group, files)| GroupMembership {
                name: &group.name,
                files,
                complete: self.membership.basis != MembershipBasis::CompilerPackageWitnesses,
            })
            .collect();
        let grouped: BTreeSet<_> = files.iter().flatten().copied().collect();
        let unassigned_files: Vec<_> = self
            .coverage
            .unassigned_files()
            .filter(|path| !grouped.contains(path))
            .collect();
        let declared = self.directions.declared.iter();
        let declarations: Vec<_> = declared.map(Declaration::direction).collect();
        let observed = self.directions.observed.iter();
        let observations: Vec<_> = observed.map(Observation::direction).collect();
        let violation_sites: Vec<_> = self
            .violations
            .iter()
            .map(|row| row.direction.sites())
            .collect();
        let cycle_sites: Vec<Vec<_>> = self
            .violations
            .iter()
            .map(|row| row.cycle.iter().map(Location::sites).collect())
            .collect();
        let cycles: Vec<Vec<_>> = self
            .violations
            .iter()
            .zip(&cycle_sites)
            .map(|(row, sites)| {
                row.cycle
                    .iter()
                    .zip(sites)
                    .map(|(edge, sites)| edge.direction(sites))
                    .collect()
            })
            .collect();
        let members: Vec<Vec<_>> = self
            .violations
            .iter()
            .map(|row| row.members.iter().map(String::as_str).collect())
            .collect();
        let violations: Vec<_> = self
            .violations
            .iter()
            .zip(&violation_sites)
            .zip(&cycles)
            .zip(&members)
            .map(|(((row, sites), cycle), members)| PolicyViolation {
                kind: row.kind,
                members,
                direction: row.direction.direction(sites),
                cycle,
                remaining_cycle_edges: row.remaining_cycle_edges,
            })
            .collect();

        visit(PolicyRule {
            policy_id,
            name: &self.name,
            kind: self.kind,
            status: self.status,
            held: self.coverage.held.count != 0 || self.coverage.held.scope,
            groups: &groups,
            unassigned_files: &unassigned_files,
            declarations: &declarations,
            observations: &observations,
            violations: &violations,
        })
    }
}

fn matches(path: &str, selector: &str) -> bool {
    selector == "." || path == selector || selector.ends_with('/') && path.starts_with(selector)
}
