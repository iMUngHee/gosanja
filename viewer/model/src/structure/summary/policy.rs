use std::collections::BTreeSet;

use gosanja_schema::snapshot::Layer;

use crate::PageRequest;

use super::{ComparisonIssue, Selection, SetChange, SummaryError, SummaryPage, SummaryView};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionScope {
    All,
    Test,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EvidenceScope {
    Production,
    Test,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ObservationKind {
    Placed,
    UnresolvedExternal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PolicyRuleKind {
    AllowedDependencies,
    NoCycleRegression,
    NoCycles,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PolicyRelation {
    Ref,
    Implements,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PolicyReferenceSite {
    First,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PolicyTargetPlacement {
    UniqueGroup,
    DirectDefinition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PolicyGrouping {
    File,
    Module,
    WorkspacePackage,
}

/// The counting choices recorded by the policy evaluator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PolicyCountBasis<'a> {
    pub relations: &'a [PolicyRelation],
    pub reference_site: PolicyReferenceSite,
    pub target_placement: PolicyTargetPlacement,
    pub group_by: PolicyGrouping,
    pub exclude_tests: bool,
    pub test_entity_and_ancestors: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UndeclaredDirections {
    pub pairs: usize,
    pub observation_rows: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PolicyStatus {
    NoObservedViolations,
    Indeterminate,
    Violation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyScope<'a> {
    WholeRule,
    IncidentGroup(&'a str),
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeclaredDirection<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub permission: PermissionScope,
    pub references: u64,
    pub unresolved_references: u64,
    pub evidence_held: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObservedDirection<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub scope: EvidenceScope,
    pub kind: ObservationKind,
    pub references: u64,
    pub declared: bool,
    pub evidence_held: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PolicySite<'a> {
    pub file: &'a str,
    pub line: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViolationDirection<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub scope: EvidenceScope,
    pub sites: &'a [PolicySite<'a>],
    pub remaining_sites: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ViolationKind {
    ForbiddenDependency,
    CycleRegression,
    Cycle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PolicyViolation<'a> {
    pub kind: ViolationKind,
    /// The groups that all reach each other when a rule refuses cycles, otherwise empty.
    pub members: &'a [&'a str],
    pub direction: ViolationDirection<'a>,
    pub cycle: &'a [ViolationDirection<'a>],
    pub remaining_cycle_edges: usize,
}

/// Recorded group membership supplied by the policy evaluator.
#[derive(Debug, Clone, Copy)]
pub struct GroupMembership<'a> {
    pub name: &'a str,
    pub files: &'a [&'a str],
    pub complete: bool,
}

/// Directions and verdict from a single rule in the structure policy report.
#[derive(Debug, Clone, Copy)]
pub struct PolicyRule<'a> {
    pub policy_id: &'a str,
    pub name: &'a str,
    pub kind: PolicyRuleKind,
    pub status: PolicyStatus,
    pub held: bool,
    pub groups: &'a [GroupMembership<'a>],
    /// Files in the rule's scope that no group holds, so no reference of theirs was judged.
    /// A file outside every module path is absent when its compiler package places it in a group.
    pub unassigned_files: &'a [&'a str],
    pub declarations: &'a [DeclaredDirection<'a>],
    pub observations: &'a [ObservedDirection<'a>],
    pub violations: &'a [PolicyViolation<'a>],
}

/// The first row of each kind that asks for a look, independent of any listed page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PolicyFindings<'a> {
    pub violation: Option<PolicyViolation<'a>>,
    pub unassigned_file: Option<&'a str>,
    /// A direction whose evidence is held, taken from the declarations first.
    pub held: Option<(&'a str, &'a str)>,
    pub undeclared: Option<(&'a str, &'a str)>,
}

/// Report occurrence counts for both scopes of a forbidden direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ForbiddenDirectionCounts {
    pub references: Option<u64>,
    pub unresolved_references: Option<u64>,
    pub test_only_permission: bool,
}

impl PolicyRule<'_> {
    /// Returns the report counts if this pair has a forbidden-dependency verdict.
    ///
    /// A placed total needs an uncovered observation matching a forbidden scope.
    /// The total then includes all scopes of the direction, including allowed tests.
    /// A count that exceeds the report's numeric range is unavailable.
    #[must_use]
    pub fn forbidden_direction_counts(
        &self,
        from: &str,
        to: &str,
    ) -> Option<ForbiddenDirectionCounts> {
        let scopes: BTreeSet<_> = self
            .violations
            .iter()
            .filter(|row| {
                row.kind == ViolationKind::ForbiddenDependency
                    && (row.direction.from, row.direction.to) == (from, to)
            })
            .map(|row| row.direction.scope)
            .collect();
        if scopes.is_empty() {
            return None;
        }

        let mut confirmed = false;
        let mut references = Some(0_u64);
        let mut unresolved_references = Some(0_u64);
        for row in self
            .observations
            .iter()
            .filter(|row| (row.from, row.to) == (from, to))
        {
            let count = match row.kind {
                ObservationKind::Placed => {
                    confirmed |= !row.declared && scopes.contains(&row.scope);
                    &mut references
                }
                ObservationKind::UnresolvedExternal => &mut unresolved_references,
            };
            *count = count.and_then(|count| count.checked_add(row.references));
        }
        Some(ForbiddenDirectionCounts {
            references: confirmed.then_some(references).flatten(),
            unresolved_references,
            test_only_permission: self.declarations.iter().any(|row| {
                (row.from, row.to) == (from, to) && row.permission == PermissionScope::Test
            }),
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PolicyView<'a> {
    pub scope: PolicyScope<'a>,
    pub name: &'a str,
    pub kind: PolicyRuleKind,
    pub status: PolicyStatus,
    pub held: bool,
    rule: PolicyRule<'a>,
}

#[derive(Debug)]
pub struct PolicyComparison<'a> {
    pub previous: PolicyView<'a>,
    pub current: PolicyView<'a>,
    pub issues: Vec<ComparisonIssue<'a>>,
    pub reported_violations: Option<SetChange<PolicyViolation<'a>>>,
}

impl SummaryView<'_, '_> {
    /// Compares two reports using their existing judgments on compatible captures.
    #[must_use]
    pub fn compare_policy<'a>(
        &'a self,
        current: &'a SummaryView<'_, '_>,
        previous_rule: PolicyRule<'a>,
        current_rule: PolicyRule<'a>,
    ) -> PolicyComparison<'a> {
        let previous = self.policy(previous_rule);
        let current_view = current.policy(current_rule);
        let mut issues = self.capture_issues(
            current,
            &[Layer::Base, Layer::Syntax, Layer::Calls, Layer::Build],
            true,
        );
        if previous_rule.policy_id != current_rule.policy_id
            || previous_rule.name != current_rule.name
            || previous_rule.kind != current_rule.kind
        {
            issues.push(ComparisonIssue::PolicyRule);
        }
        if previous.scope != current_view.scope
            || previous.scope == PolicyScope::Unavailable
            || previous.held
            || current_view.held
        {
            issues.push(ComparisonIssue::PolicyCoverage);
        }

        let reported_violations = issues.is_empty().then(|| {
            let previous = previous.reported_violations();
            let current = current_view.reported_violations();
            let before: BTreeSet<_> = previous.iter().map(violation_identity).collect();
            let after: BTreeSet<_> = current.iter().map(violation_identity).collect();
            SetChange {
                added: current
                    .iter()
                    .filter(|row| !before.contains(&violation_identity(row)))
                    .copied()
                    .collect(),
                removed: previous
                    .iter()
                    .filter(|row| !after.contains(&violation_identity(row)))
                    .copied()
                    .collect(),
            }
        });
        PolicyComparison {
            previous,
            current: current_view,
            issues,
            reported_violations,
        }
    }

    /// Filters existing report rows by a matching report group, without evaluating the policy.
    #[must_use]
    pub fn policy<'a>(&self, rule: PolicyRule<'a>) -> PolicyView<'a> {
        let scope = match &self.selection {
            Selection::Snapshot => PolicyScope::WholeRule,
            Selection::PolicyModule(name) => rule
                .groups
                .iter()
                .find(|group| {
                    group.name == name
                        && group.complete
                        && group.files.len() == self.members.len()
                        && group.files.windows(2).all(|pair| pair[0] < pair[1])
                        && group.files.iter().all(|file| self.contains(file))
                })
                .map_or(PolicyScope::Unavailable, |group| {
                    PolicyScope::IncidentGroup(group.name)
                }),
            Selection::Directory(_) | Selection::Cycle => PolicyScope::Unavailable,
        };
        PolicyView {
            scope,
            name: rule.name,
            kind: rule.kind,
            status: rule.status,
            held: rule.held,
            rule,
        }
    }
}

impl<'a> PolicyView<'a> {
    /// Counts distinct placed directions with an uncovered observation.
    ///
    /// Production and test rows for one pair count once. Unresolved external
    /// observations stay in their own evidence class.
    #[must_use]
    pub fn undeclared_directions(&self) -> Option<UndeclaredDirections> {
        if self.scope == PolicyScope::Unavailable {
            return None;
        }
        let mut pairs = BTreeSet::new();
        let mut observation_rows = 0;
        for row in self.rule.observations {
            if !row.declared
                && row.kind == ObservationKind::Placed
                && self.includes(row.from, row.to)
            {
                pairs.insert((row.from, row.to));
                observation_rows += 1;
            }
        }
        Some(UndeclaredDirections {
            pairs: pairs.len(),
            observation_rows,
        })
    }

    /// Lists declared permissions and the reported counts for their evidence scope.
    ///
    /// # Errors
    /// Returns an error for an invalid page size.
    pub fn declarations(
        &self,
        request: PageRequest,
    ) -> Result<Option<SummaryPage<DeclaredDirection<'a>>>, SummaryError> {
        self.page(
            self.rule.declarations,
            |row| self.includes(row.from, row.to),
            request,
        )
    }

    /// Lists observed directions. Restrict to uncovered observations with `undeclared_only`.
    ///
    /// # Errors
    /// Returns an error for an invalid page size.
    pub fn observations(
        &self,
        undeclared_only: bool,
        request: PageRequest,
    ) -> Result<Option<SummaryPage<ObservedDirection<'a>>>, SummaryError> {
        self.page(
            self.rule.observations,
            |row| self.includes(row.from, row.to) && (!undeclared_only || !row.declared),
            request,
        )
    }

    /// Names the first violation, unassigned file, held direction and undeclared direction.
    #[must_use]
    pub fn first_findings(&self) -> PolicyFindings<'a> {
        let available = self.scope != PolicyScope::Unavailable;
        let declarations = self.rule.declarations.iter();
        let observations = self.rule.observations.iter();
        PolicyFindings {
            violation: self
                .rule
                .violations
                .iter()
                .find(|row| self.includes_violation(row))
                .copied(),
            unassigned_file: self
                .rule
                .unassigned_files
                .first()
                .copied()
                .filter(|_| available),
            held: declarations
                .filter(|row| row.evidence_held)
                .map(|row| (row.from, row.to))
                .chain(
                    observations
                        .clone()
                        .filter(|row| row.evidence_held)
                        .map(|row| (row.from, row.to)),
                )
                .find(|(from, to)| self.includes(from, to)),
            undeclared: observations
                .filter(|row| !row.declared && row.kind == ObservationKind::Placed)
                .map(|row| (row.from, row.to))
                .find(|(from, to)| self.includes(from, to)),
        }
    }

    /// Lists the files of the rule's scope that belong to none of its groups.
    ///
    /// The list describes the whole rule, also when the view shows one group: such a file can
    /// carry a dependency between any two groups without a verdict.
    ///
    /// # Errors
    /// Returns an error for an invalid page size.
    pub fn unassigned_files(
        &self,
        request: PageRequest,
    ) -> Result<Option<SummaryPage<&'a str>>, SummaryError> {
        self.page(self.rule.unassigned_files, |_| true, request)
    }

    /// Lists the report's violations and their existing site witnesses.
    ///
    /// # Errors
    /// Returns an error for an invalid page size.
    pub fn violations(
        &self,
        request: PageRequest,
    ) -> Result<Option<SummaryPage<PolicyViolation<'a>>>, SummaryError> {
        self.page(
            self.rule.violations,
            |row| self.includes_violation(row),
            request,
        )
    }

    fn reported_violations(&self) -> Vec<PolicyViolation<'a>> {
        self.rule
            .violations
            .iter()
            .copied()
            .filter(|row| self.includes_violation(row))
            .collect()
    }

    fn includes_violation(&self, row: &PolicyViolation<'_>) -> bool {
        self.includes(row.direction.from, row.direction.to)
            || row.members.iter().any(|name| self.includes(name, name))
            || row
                .cycle
                .iter()
                .any(|edge| self.includes(edge.from, edge.to))
    }

    fn includes(&self, from: &str, to: &str) -> bool {
        match self.scope {
            PolicyScope::WholeRule => true,
            PolicyScope::IncidentGroup(group) => from == group || to == group,
            PolicyScope::Unavailable => false,
        }
    }

    fn page<T: Copy>(
        &self,
        rows: &[T],
        includes: impl Fn(&T) -> bool,
        request: PageRequest,
    ) -> Result<Option<SummaryPage<T>>, SummaryError> {
        if self.scope == PolicyScope::Unavailable {
            return Ok(None);
        }
        SummaryPage::new(
            rows.iter().filter(|row| includes(row)).copied().collect(),
            request,
        )
        .map(Some)
    }
}

/// A cycle is the same one while its members are, whichever way around the report shows.
fn violation_identity<'a>(
    row: &PolicyViolation<'a>,
) -> (
    ViolationKind,
    Option<(&'a str, &'a str)>,
    EvidenceScope,
    &'a [&'a str],
) {
    let direction = (row.direction.from, row.direction.to);
    (
        row.kind,
        row.members.is_empty().then_some(direction),
        row.direction.scope,
        row.members,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRODUCTION: ObservedDirection<'static> = ObservedDirection {
        from: "entry",
        to: "views",
        scope: EvidenceScope::Production,
        kind: ObservationKind::Placed,
        references: 2,
        declared: false,
        evidence_held: false,
    };
    const TEST: ObservedDirection<'static> = ObservedDirection {
        scope: EvidenceScope::Test,
        references: 3,
        declared: true,
        ..PRODUCTION
    };
    const VIOLATION: PolicyViolation<'static> = PolicyViolation {
        kind: ViolationKind::ForbiddenDependency,
        members: &[],
        direction: ViolationDirection {
            from: "entry",
            to: "views",
            scope: EvidenceScope::Production,
            sites: &[PolicySite {
                file: "src/lib.rs",
                line: 3,
            }],
            remaining_sites: 0,
        },
        cycle: &[],
        remaining_cycle_edges: 0,
    };
    const RULE: PolicyRule<'static> = PolicyRule {
        policy_id: "fixture",
        name: "rendering",
        kind: PolicyRuleKind::AllowedDependencies,
        status: PolicyStatus::Violation,
        held: false,
        groups: &[],
        unassigned_files: &[],
        declarations: &[DeclaredDirection {
            from: "entry",
            to: "views",
            permission: PermissionScope::Test,
            references: 3,
            unresolved_references: 0,
            evidence_held: false,
        }],
        observations: &[
            PRODUCTION,
            TEST,
            ObservedDirection {
                kind: ObservationKind::UnresolvedExternal,
                references: 7,
                ..PRODUCTION
            },
            ObservedDirection {
                from: "views",
                to: "entry",
                references: 13,
                ..PRODUCTION
            },
        ],
        violations: &[VIOLATION],
    };

    #[test]
    fn forbidden_count_covers_the_pair_and_keeps_uncertain_targets_separate() {
        assert_eq!(
            RULE.forbidden_direction_counts("entry", "views"),
            Some(ForbiddenDirectionCounts {
                references: Some(5),
                unresolved_references: Some(7),
                test_only_permission: true,
            })
        );
        assert_eq!(RULE.forbidden_direction_counts("views", "entry"), None);
        let other_permissions = PolicyRule {
            declarations: &[
                DeclaredDirection {
                    permission: PermissionScope::All,
                    ..RULE.declarations[0]
                },
                DeclaredDirection {
                    from: "views",
                    to: "entry",
                    ..RULE.declarations[0]
                },
            ],
            ..RULE
        };
        assert!(
            !other_permissions
                .forbidden_direction_counts("entry", "views")
                .unwrap()
                .test_only_permission
        );
        let cycle_rule = PolicyRule {
            violations: &[PolicyViolation {
                kind: ViolationKind::CycleRegression,
                ..VIOLATION
            }],
            ..RULE
        };
        assert_eq!(
            cycle_rule.forbidden_direction_counts("entry", "views"),
            None
        );
    }

    #[test]
    fn forbidden_count_requires_a_matching_placed_observation_and_a_safe_sum() {
        let declared_only = PolicyRule {
            observations: &[ObservedDirection {
                declared: true,
                ..PRODUCTION
            }],
            ..RULE
        };
        let other_scope = PolicyRule {
            observations: &[ObservedDirection {
                declared: false,
                ..TEST
            }],
            ..RULE
        };
        let overflow = PolicyRule {
            observations: &[
                ObservedDirection {
                    references: u64::MAX,
                    ..PRODUCTION
                },
                TEST,
            ],
            ..RULE
        };
        for rule in [declared_only, other_scope, overflow] {
            assert_eq!(
                rule.forbidden_direction_counts("entry", "views"),
                Some(ForbiddenDirectionCounts {
                    references: None,
                    unresolved_references: Some(0),
                    test_only_permission: true,
                })
            );
        }
    }
}
