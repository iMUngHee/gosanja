//! Observed reference and coverage figures for the Summary and selected scopes.

mod compare_map;
mod comparison;
mod definitions;
mod dependencies;
mod map;
mod parts;
mod policy;
mod references;
mod report;

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write};
use std::sync::{Arc, OnceLock};

use sha2::{Digest, Sha256};

use gosanja_schema::snapshot::{GapKind, GapRow, LayerState};

use crate::coverage::{gap_file, relative_to};
use crate::query::page_window;
use crate::{PageRequest, QueryError, SnapshotModel};

use super::{NodeId, SiteBasis, StructureData, StructureError, StructureModel, StructureOptions};

pub use compare_map::{
    MapChange, MapObservation, PairedMap, PairedMapCounts, PairedMapDirection, PairedMapItem,
};
pub use comparison::{
    ChangeRows, Comparison, ComparisonIssue, CycleGroupChange, CycleSide, DirectionChange,
    DirectionName, FanInGrowth, Figure, InventoryChanges, InventoryGroup, InventoryItem,
    InventoryModule, SetChange,
};
pub use definitions::{
    DefinitionDirection, DefinitionEndpoint, DefinitionExpansion, DefinitionFilterImpact,
    DefinitionMap, DefinitionMapItem, DefinitionMapQuery, DefinitionMapView, DefinitionReference,
    DefinitionTestImpact, definition_identity,
};
pub use dependencies::{
    Dependencies, DependencyGroup, DependencyGrouping, DependencyItem, DependencyRoleCount,
    DependencySelection, DependencySite,
};
pub use map::{
    FilterHidden, FilterTally, FilteredDependency, FilteredMap, MapCardDetails, MapFilter,
    MapGrouping, MapItem, MapItemId, MapQuery,
};
pub use parts::PartRelation;
pub use policy::{
    DeclaredDirection, EvidenceScope, ForbiddenDirectionCounts, GroupMembership, ObservationKind,
    ObservedDirection, PermissionScope, PolicyComparison, PolicyCountBasis, PolicyFindings,
    PolicyGrouping, PolicyReferenceSite, PolicyRelation, PolicyRule, PolicyRuleKind, PolicyScope,
    PolicySite, PolicyStatus, PolicyTargetPlacement, PolicyView, PolicyViolation,
    UndeclaredDirections, ViolationDirection, ViolationKind,
};
pub use references::{Cycle, CycleCounts, CycleSplit, FanIn, FileDependency};
pub use report::{
    PolicyAttachment, PolicyAvailability, PolicyReportError, ReportedSnapshot,
    ReportedSnapshotBuilder,
};

/// The effective file members of a declared policy module.
#[derive(Debug, Clone, Copy)]
pub struct PolicyModule<'a> {
    pub name: &'a str,
    /// Canonical identity of the selectors and policy scope used for this membership.
    pub declaration: &'a str,
    pub files: &'a [&'a str],
}

/// Complete set of paths matched by a policy's test path pattern for one rule.
#[derive(Debug, Clone, Copy)]
pub struct PolicyTestFiles<'a> {
    pub rule: &'a str,
    pub pattern: &'a str,
    pub files: &'a [&'a str],
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SummaryOptions<'a> {
    pub modules: &'a [PolicyModule<'a>],
    pub test_files: Option<PolicyTestFiles<'a>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope<'a> {
    Snapshot,
    Directory(&'a str),
    PolicyModule(&'a str),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ReferenceFilter {
    #[default]
    All,
    ExcludeTests,
}

/// Evidence used to exclude endpoints of reference observations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReferenceBasis<'a> {
    All,
    SnapshotTestFiles,
    PolicyTestPaths { rule: &'a str, pattern: &'a str },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummaryError {
    AmbiguousDefinition,
    InvalidPolicyFiles,
    UnknownScope,
    UnknownPolicyRule,
    Query(QueryError),
    Projection(StructureError),
}

impl fmt::Display for SummaryError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AmbiguousDefinition => out.write_str("definition identity matches multiple keys"),
            Self::InvalidPolicyFiles => {
                out.write_str("policy membership contains invalid or duplicate entries")
            }
            Self::UnknownScope => out.write_str("summary scope is not recorded in this snapshot"),
            Self::UnknownPolicyRule => out.write_str("structure report has no such rule"),
            Self::Query(error) => error.fmt(out),
            Self::Projection(error) => error.fmt(out),
        }
    }
}

impl std::error::Error for SummaryError {}

/// A page of rows in canonical query order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryPage<T> {
    pub items: Vec<T>,
    pub total: usize,
    pub next_offset: Option<usize>,
}

impl<T> SummaryPage<T> {
    fn new(items: Vec<T>, request: PageRequest) -> Result<Self, SummaryError> {
        let total = items.len();
        let (range, next_offset) = page_window(total, request).map_err(SummaryError::Query)?;
        let items = items
            .into_iter()
            .skip(range.start)
            .take(range.len())
            .collect();
        Ok(Self {
            items,
            total,
            next_offset,
        })
    }

    fn from_slice(items: &[T], request: PageRequest) -> Result<Self, SummaryError>
    where
        T: Clone,
    {
        let total = items.len();
        let (range, next_offset) = page_window(total, request).map_err(SummaryError::Query)?;
        Ok(Self {
            items: items[range].to_vec(),
            total,
            next_offset,
        })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ItemCounts {
    pub files: usize,
    pub definitions: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GapPlace<'a> {
    pub file: Option<&'a str>,
    pub kind: GapKind,
    pub rows: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GapKindCount {
    pub kind: GapKind,
    pub rows: usize,
    pub codes: Vec<String>,
}

fn count_gap_kinds<'a>(rows: impl Iterator<Item = &'a GapRow>) -> Vec<GapKindCount> {
    let mut counts = BTreeMap::new();
    for row in rows {
        let (count, codes): &mut (usize, BTreeSet<&str>) = counts.entry(row.gap).or_default();
        *count += 1;
        codes.extend(row.code.as_deref());
    }
    let mut kinds: Vec<_> = counts
        .into_iter()
        .map(|(kind, (rows, codes))| GapKindCount {
            kind,
            rows,
            codes: codes.into_iter().map(str::to_owned).collect(),
        })
        .collect();
    kinds.sort_unstable_by_key(|row| (Reverse(row.rows), row.kind));
    kinds
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GapObservation<'a> {
    pub file: Option<&'a str>,
    pub row: &'a GapRow,
}

#[derive(Debug)]
struct ModuleFiles {
    declaration: String,
    files: BTreeSet<NodeId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Selection {
    Snapshot,
    Directory(String),
    PolicyModule(String),
    Cycle,
}

#[derive(Debug)]
struct TestFiles {
    rule: String,
    pattern: String,
    files: BTreeSet<NodeId>,
}

#[derive(Debug)]
pub(crate) struct SummaryBasis {
    data: Arc<StructureData>,
    pairs: Vec<references::ReferencePair>,
    snapshot_tests: BTreeSet<NodeId>,
    has_test_sites: bool,
}

/// Reusable projection of a loaded snapshot on the Summary reference basis.
#[derive(Debug)]
pub struct Summary<'a> {
    graph: StructureModel<'a>,
    pairs: &'a [references::ReferencePair],
    modules: BTreeMap<String, ModuleFiles>,
    policy_tests: Option<TestFiles>,
    snapshot_tests: &'a BTreeSet<NodeId>,
    has_test_sites: bool,
}

/// A query scope and selected test reference basis, tied to its originating model.
#[derive(Debug)]
pub struct SummaryView<'a, 'snapshot> {
    summary: &'a Summary<'snapshot>,
    members: BTreeSet<NodeId>,
    selection: Selection,
    filter: ReferenceFilter,
    capture_filter: Option<BTreeSet<usize>>,
}

impl SnapshotModel {
    /// Groups all recorded gap rows by kind and retains their distinct diagnostic codes.
    #[must_use]
    pub fn gap_kind_counts(&self) -> Vec<GapKindCount> {
        count_gap_kinds(self.tables.gaps.iter())
    }

    /// Builds the complete-site reference projection used by summary queries.
    ///
    /// # Errors
    /// Returns an error for invalid policy module or test-file membership.
    pub fn summary(&self, options: SummaryOptions<'_>) -> Result<Summary<'_>, SummaryError> {
        let basis = self
            .summary_basis
            .get_or_init(|| {
                let graph = self.structure(&StructureOptions {
                    sites: SiteBasis::All,
                    ..StructureOptions::default()
                })?;
                let pairs = references::reference_pairs(&graph);
                let snapshot_tests = graph
                    .data
                    .tree
                    .files
                    .iter()
                    .copied()
                    .filter(|node| graph.data.tree.nodes[node.0].files.production == 0)
                    .collect();
                Ok(SummaryBasis {
                    data: graph.data,
                    has_test_sites: graph.snapshot.manifest().scopes.iter().all(|scope| {
                        scope.layers.base != LayerState::Present
                            || (scope.layers.syntax == LayerState::Present
                                && scope.layers.build == LayerState::Present)
                    }) && pairs
                        .iter()
                        .any(references::ReferencePair::has_test_sites),
                    pairs,
                    snapshot_tests,
                })
            })
            .as_ref()
            .map_err(|error| SummaryError::Projection(*error))?;
        let graph = StructureModel {
            snapshot: self,
            data: Arc::clone(&basis.data),
            evidence: OnceLock::new(),
        };
        let files = |paths: &[&str]| -> Result<BTreeSet<NodeId>, SummaryError> {
            let mut members = BTreeSet::new();
            for path in paths {
                let index = self
                    .file_index(path)
                    .ok_or(SummaryError::InvalidPolicyFiles)?;
                if !members.insert(graph.data.tree.files[index]) {
                    return Err(SummaryError::InvalidPolicyFiles);
                }
            }
            Ok(members)
        };
        let mut modules = BTreeMap::new();
        for module in options.modules {
            if module.name.is_empty()
                || modules
                    .insert(
                        module.name.to_owned(),
                        ModuleFiles {
                            declaration: module.declaration.to_owned(),
                            files: files(module.files)?,
                        },
                    )
                    .is_some()
            {
                return Err(SummaryError::InvalidPolicyFiles);
            }
        }
        let policy_tests = if let Some(test) = options.test_files {
            if test.rule.is_empty() {
                return Err(SummaryError::InvalidPolicyFiles);
            }
            Some(TestFiles {
                rule: test.rule.to_owned(),
                pattern: test.pattern.to_owned(),
                files: files(test.files)?,
            })
        } else {
            None
        };
        Ok(Summary {
            graph,
            pairs: &basis.pairs,
            modules,
            policy_tests,
            snapshot_tests: &basis.snapshot_tests,
            has_test_sites: basis.has_test_sites,
        })
    }
}

impl<'snapshot> Summary<'snapshot> {
    /// A policy list is usable even when empty. Without one, filtering requires
    /// marked files or test references with syntax and build coverage.
    #[must_use]
    pub fn test_files_available(&self) -> bool {
        self.policy_tests.is_some() || !self.snapshot_tests.is_empty() || self.has_test_sites
    }

    /// Selects a whole snapshot, a directory or an explicitly placed policy module.
    ///
    /// # Errors
    /// Returns an error for an unknown directory or policy module.
    pub fn view(
        &self,
        scope: Scope<'_>,
        filter: ReferenceFilter,
    ) -> Result<SummaryView<'_, 'snapshot>, SummaryError> {
        self.select(scope, filter, false)
    }

    /// Selects a directory for a paired query even if its recorded file set is empty.
    /// Capture compatibility still determines whether an absence can be compared.
    /// # Errors
    /// Returns an error for a malformed directory or an unknown policy module.
    pub fn comparison_view(
        &self,
        scope: Scope<'_>,
        filter: ReferenceFilter,
    ) -> Result<SummaryView<'_, 'snapshot>, SummaryError> {
        self.select(scope, filter, true)
    }

    fn select(
        &self,
        scope: Scope<'_>,
        filter: ReferenceFilter,
        allow_empty_directory: bool,
    ) -> Result<SummaryView<'_, 'snapshot>, SummaryError> {
        let files = &self.graph.data.tree.files;
        let (members, selection) = match scope {
            Scope::Snapshot => (files.iter().copied().collect(), Selection::Snapshot),
            Scope::Directory(".") => (
                files.iter().copied().collect(),
                Selection::Directory(".".into()),
            ),
            Scope::Directory(directory) => {
                if !crate::load::valid_path(directory) {
                    return Err(SummaryError::UnknownScope);
                }
                let members: BTreeSet<_> = self
                    .graph
                    .snapshot
                    .tables
                    .files
                    .iter()
                    .zip(files)
                    .filter(|(file, _)| relative_to(&file.path, directory).is_some())
                    .map(|(_, &node)| node)
                    .collect();
                if members.is_empty()
                    && !allow_empty_directory
                    && !self
                        .graph
                        .snapshot
                        .unavailable_scopes()
                        .iter()
                        .any(|scope| {
                            scope.path == directory || relative_to(scope.path, directory).is_some()
                        })
                {
                    return Err(SummaryError::UnknownScope);
                }
                (members, Selection::Directory(directory.to_owned()))
            }
            Scope::PolicyModule(module) => (
                self.modules
                    .get(module)
                    .ok_or(SummaryError::UnknownScope)?
                    .files
                    .clone(),
                Selection::PolicyModule(module.to_owned()),
            ),
        };
        Ok(SummaryView {
            summary: self,
            members,
            selection,
            filter,
            capture_filter: None,
        })
    }

    fn path(&self, node: NodeId) -> &str {
        self.graph
            .data
            .tree
            .info(node)
            .expect("summary nodes are indexed files")
            .path
    }

    fn node(&self, path: &str) -> Option<NodeId> {
        self.graph
            .snapshot
            .file_index(path)
            .map(|index| self.graph.data.tree.files[index])
    }
}

impl<'a> SummaryView<'a, '_> {
    /// Identifies the file evidence actually used by reference queries.
    #[must_use]
    pub fn basis(&self) -> ReferenceBasis<'_> {
        match (self.filter, &self.summary.policy_tests) {
            (ReferenceFilter::All, _) => ReferenceBasis::All,
            (ReferenceFilter::ExcludeTests, Some(test)) => ReferenceBasis::PolicyTestPaths {
                rule: &test.rule,
                pattern: &test.pattern,
            },
            (ReferenceFilter::ExcludeTests, None) => ReferenceBasis::SnapshotTestFiles,
        }
    }

    /// Counts all recorded files and placed primary definitions in this scope.
    #[must_use]
    pub fn counts(&self) -> ItemCounts {
        let snapshot = self.summary.graph.snapshot;
        let definitions = self
            .members
            .iter()
            .map(|&node| {
                snapshot
                    .definitions_in_file(self.summary.path(node))
                    .count()
            })
            .sum();
        ItemCounts {
            files: self.members.len(),
            definitions,
        }
    }

    /// Whether this view's test-file filter excludes a recorded file, regardless of scope.
    #[must_use]
    pub fn hides_file(&self, path: &str) -> bool {
        self.summary
            .node(path)
            .is_some_and(|node| !self.includes(node))
    }

    /// Counts members excluded by this view's test-file filter.
    #[must_use]
    pub fn hidden_test_files(&self) -> usize {
        self.members
            .iter()
            .filter(|&&node| !self.includes(node))
            .count()
    }

    /// Counts recorded gap rows by kind in the current scope.
    #[must_use]
    pub fn gap_kinds(&self) -> Vec<GapKindCount> {
        count_gap_kinds(self.gaps().map(|gap| gap.row))
    }

    /// Counts gap rows by their recorded kind and place, folding unlocated rows into one bucket per kind.
    ///
    /// # Errors
    /// Returns an error for an invalid page size.
    pub fn gap_places(
        &self,
        request: PageRequest,
    ) -> Result<SummaryPage<GapPlace<'a>>, SummaryError> {
        SummaryPage::new(self.count_gap_places(None), request)
    }

    /// Pages the files and unlocated bucket for one gap kind, largest count first.
    ///
    /// Equal counts are ordered by recorded path, with unlocated rows first.
    ///
    /// # Errors
    /// Returns an error for an invalid page size.
    pub fn gap_files(
        &self,
        kind: GapKind,
        request: PageRequest,
    ) -> Result<SummaryPage<GapPlace<'a>>, SummaryError> {
        let mut items = self.count_gap_places(Some(kind));
        items.sort_unstable_by_key(|row| (Reverse(row.rows), row.file));
        SummaryPage::new(items, request)
    }

    fn count_gap_places(&self, kind: Option<GapKind>) -> Vec<GapPlace<'a>> {
        let mut counts = BTreeMap::new();
        for gap in self
            .gaps()
            .filter(|gap| kind.is_none_or(|kind| gap.row.gap == kind))
        {
            *counts.entry((gap.file, gap.row.gap)).or_insert(0) += 1;
        }
        counts
            .into_iter()
            .map(|((file, kind), rows)| GapPlace { file, kind, rows })
            .collect()
    }

    /// Lists individual gap observations with optional kind filtering.
    ///
    /// # Errors
    /// Returns an error for an invalid page size.
    pub fn gap_rows(
        &self,
        kind: Option<GapKind>,
        request: PageRequest,
    ) -> Result<SummaryPage<GapObservation<'a>>, SummaryError> {
        self.page_gap_observations(request, |gap| kind.is_none_or(|kind| gap.row.gap == kind))
    }

    /// Pages the recorded locations for one kind and file within this view.
    ///
    /// Pass `None` for the unlocated bucket.
    ///
    /// # Errors
    /// Returns an error for an invalid page size.
    pub fn gap_file_rows(
        &self,
        kind: GapKind,
        file: Option<&str>,
        request: PageRequest,
    ) -> Result<SummaryPage<GapObservation<'a>>, SummaryError> {
        self.page_gap_observations(request, |gap| gap.row.gap == kind && gap.file == file)
    }

    fn page_gap_observations(
        &self,
        request: PageRequest,
        matches: impl FnMut(&GapObservation<'a>) -> bool,
    ) -> Result<SummaryPage<GapObservation<'a>>, SummaryError> {
        let mut items: Vec<_> = self.gaps().filter(matches).collect();
        items.sort_by_key(|gap| (gap.file, gap.row.gap, gap.row.range));
        SummaryPage::new(items, request)
    }

    fn gaps(&self) -> impl Iterator<Item = GapObservation<'a>> + '_ {
        self.summary
            .graph
            .snapshot
            .tables
            .gaps
            .iter()
            .filter_map(|row| {
                let file = gap_file(row);
                (self.selection == Selection::Snapshot
                    || file.is_some_and(|path| self.contains(path)))
                .then_some(GapObservation { file, row })
            })
    }

    fn contains(&self, path: &str) -> bool {
        self.summary
            .node(path)
            .is_some_and(|node| self.members.contains(&node))
    }

    fn includes(&self, node: NodeId) -> bool {
        if self.filter == ReferenceFilter::All {
            return true;
        }
        let tests = self
            .summary
            .policy_tests
            .as_ref()
            .map_or(self.summary.snapshot_tests, |test| &test.files);
        !tests.contains(&node)
    }
}

fn digest_label(prefix: &str, digest: Sha256) -> String {
    let mut label = String::from(prefix);
    for byte in digest.finalize() {
        write!(label, "{byte:02x}").expect("writing to a string succeeds");
    }
    label
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Limits, SnapshotBuilder, Table};
    use std::path::Path;

    #[test]
    fn gap_kind_counts_keep_distinct_codes_and_count_every_row() {
        let diagnostic = |kind, code: Option<&str>| {
            let mut row = GapRow::new(kind, "adapter:rust/syntax");
            row.code = code.map(str::to_owned);
            row
        };
        let rows = [
            diagnostic(GapKind::SkippedFile, Some("z-code")),
            diagnostic(GapKind::SkippedFile, Some("a-code")),
            diagnostic(GapKind::FailedLayer, None),
            diagnostic(GapKind::SkippedFile, Some("z-code")),
            diagnostic(GapKind::SymbolCollision, None),
        ];
        let counts = count_gap_kinds(rows.iter());
        assert_eq!(
            counts.iter().map(|row| row.kind).collect::<Vec<_>>(),
            [
                GapKind::SkippedFile,
                GapKind::SymbolCollision,
                GapKind::FailedLayer
            ],
        );
        let skipped = counts
            .iter()
            .find(|kind| kind.kind == GapKind::SkippedFile)
            .unwrap();
        assert_eq!(skipped.rows, 3);
        assert_eq!(skipped.codes, ["a-code", "z-code"]);
        let failed = counts
            .iter()
            .find(|kind| kind.kind == GapKind::FailedLayer)
            .unwrap();
        assert_eq!(failed.rows, 1);
        assert_eq!(failed.codes, Vec::<String>::new());
    }

    #[test]
    fn test_filter_distinguishes_missing_empty_and_recorded_lists() {
        let load = |fixture: &str| {
            let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures")
                .join(fixture)
                .join("expected");
            let read = |name| std::fs::read(root.join(name)).unwrap();
            let mut builder =
                SnapshotBuilder::begin(&read("manifest.json"), Limits::default()).unwrap();
            for table in Table::ALL {
                builder.read_table(table, &read(table.file_name())).unwrap();
            }
            builder.finish().unwrap()
        };
        let unmarked = load("rust-basic");
        assert!(
            !unmarked
                .summary(SummaryOptions::default())
                .unwrap()
                .test_files_available()
        );
        let declared_empty = unmarked
            .summary(SummaryOptions {
                modules: &[],
                test_files: Some(PolicyTestFiles {
                    rule: "structure",
                    pattern: "^tests/",
                    files: &[],
                }),
            })
            .unwrap();
        assert!(declared_empty.test_files_available());
        let view = declared_empty
            .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
            .unwrap();
        assert_eq!(view.filtered_map(MapQuery::default()).hidden.tests.files, 0);
        let marked = load("rust-targets");
        assert!(
            marked
                .summary(SummaryOptions::default())
                .unwrap()
                .test_files_available()
        );
    }
}
