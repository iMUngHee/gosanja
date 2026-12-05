//! Scoped directory, group and file graphs for one loaded snapshot.

mod neighbors;
mod pagination;
mod projection;
mod relation_kinds;
mod suggestions;
pub mod summary;
mod tree;
mod view;

use std::fmt;
use std::sync::{Arc, OnceLock};

use gosanja_schema::position::{Range, Site};
use gosanja_schema::snapshot::Def;
use gosanja_structure_graph::Placement;

use crate::SnapshotModel;
use crate::load::valid_path;
use crate::snapshot_evidence::{SnapshotEvidence, placement_files};

use projection::FileProjection;
use relation_kinds::{RelationProjection, reference_kind};
use tree::Tree;

pub use gosanja_structure_graph::{ModuleRule, NodeOrder, SiteBasis};

pub use crate::snapshot_evidence::{TestPath, TestView};

pub use neighbors::{
    DefinitionNeighbor, DefinitionNeighborPage, DefinitionNeighbors, NeighborEvidence,
    NeighborEvidencePage,
};
pub use relation_kinds::{
    CallFacts, CallFactsStatus, ExternalRelation, ExternalRelationsPage, ReferenceKind,
    ReferenceKindCount, RelationDirectionCounts, RelationFactCounts, UnmappedRelationDirections,
    UnplacedRelationFacts,
};
pub use suggestions::{GroupingAnchor, GroupingSuggestion, GroupingSuggestionPage};
pub use view::{
    Edge, EdgePage, EdgeReferencePage, EdgeReferenceSite, Endpoint, Node, ProvenanceCount,
    RoleCount, ScopeDependency, ScopeDependencyPage, SelectionCount, StructureCoverage, Totals,
    View,
};

/// Input policies used to build the file-level reference projection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructureOptions {
    pub modules: Vec<ModuleRule>,
    pub sites: SiteBasis,
    pub test_paths: Vec<TestPath>,
}

impl Default for StructureOptions {
    fn default() -> Self {
        Self {
            modules: Vec::new(),
            sites: SiteBasis::First,
            test_paths: Vec::new(),
        }
    }
}

/// A stable handle to a node within one structure model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct NodeId(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NodeKind {
    Directory,
    Group,
    File,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeInfo<'a> {
    pub id: NodeId,
    pub kind: NodeKind,
    /// A canonical path for a file or directory, or the caller's name for a group.
    pub path: &'a str,
    pub name: &'a str,
    /// The caller's cluster name for a group. Empty for physical directories and files.
    pub cluster: &'a str,
    pub parent: Option<NodeId>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Root,
    /// Any directory or caller-supplied group in the tree.
    Node(NodeId),
}

/// With the default selection, the root includes files and references marked as tests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StructureQuery {
    pub scope: Scope,
    pub tests: TestView,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct DefinitionLocation<'a> {
    pub file: &'a str,
    /// The recorded name range of the target definition.
    pub range: Range,
}

impl<'a> From<&'a Def> for DefinitionLocation<'a> {
    fn from(definition: &'a Def) -> Self {
        Self {
            file: &definition.file,
            range: definition.name,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ReferenceSite<'a> {
    pub site: &'a Site,
    /// Absent when the target has no recorded definition, including declaration-only targets.
    pub target: Option<DefinitionLocation<'a>>,
    pub test: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StructureError {
    InvalidModuleRule,
    UnknownDefinition,
    UnknownNeighbor,
    UnknownScope,
    UnknownEdge,
    InvalidLimit,
    InvalidReferenceKindCounts,
}

impl fmt::Display for StructureError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str(match self {
            Self::InvalidModuleRule => "invalid or duplicate module rule",
            Self::UnknownDefinition => "definition is not recorded in this snapshot",
            Self::UnknownNeighbor => "key is not recorded in this definition neighborhood",
            Self::UnknownScope => "scope is not a directory or group in this structure model",
            Self::UnknownEdge => "edge is not recorded in this structure view",
            Self::InvalidLimit => "limit must be between 1 and 200",
            Self::InvalidReferenceKindCounts => "reference kind counts exceed the edge total",
        })
    }
}

impl std::error::Error for StructureError {}

/// A tree, file-pair counts and borrowed evidence reusable across scope and test selections.
#[derive(Debug)]
pub struct StructureModel<'a> {
    snapshot: &'a SnapshotModel,
    data: Arc<StructureData>,
    evidence: OnceLock<SnapshotEvidence<'a>>,
}

#[derive(Debug)]
struct StructureData {
    tree: Tree,
    projection: FileProjection,
    relation_facts: RelationProjection,
    test_paths: Vec<TestPath>,
}

impl StructureData {
    fn build<'a>(
        snapshot: &'a SnapshotModel,
        options: &StructureOptions,
    ) -> Result<(Arc<Self>, SnapshotEvidence<'a>), StructureError> {
        let placement = Placement::new(&options.modules, valid_path)
            .map_err(|_| StructureError::InvalidModuleRule)?;
        let evidence = SnapshotEvidence::new(snapshot, &options.test_paths);
        let tree = Tree::new(snapshot, &placement, &evidence);
        let placements: Vec<_> = placement_files(snapshot)
            .into_iter()
            .map(|path| {
                path.and_then(|path| snapshot.file_index(path))
                    .map(|index| tree.files[index])
            })
            .collect();
        let kinds: Vec<_> = snapshot
            .tables
            .entities
            .iter()
            .map(|entity| reference_kind(entity.kind.as_deref()))
            .collect();
        let projection = FileProjection::new(
            snapshot,
            &tree,
            &evidence,
            options.sites,
            &placements,
            &kinds,
        );
        let relation_facts = RelationProjection::new(snapshot, &tree, &evidence, &placements);
        Ok((
            Arc::new(Self {
                tree,
                projection,
                relation_facts,
                test_paths: options.test_paths.clone(),
            }),
            evidence,
        ))
    }
}

/// File placement and reference indexes tied to an already loaded snapshot.
///
/// The projection owns its tree and indexes. Each model borrows the original snapshot
/// for source locations and relation provenance, and can apply either test selection.
#[derive(Debug)]
pub struct OwnedStructure {
    snapshot: Arc<SnapshotModel>,
    data: Arc<StructureData>,
}

impl OwnedStructure {
    /// Builds reusable file placement and reference indexes.
    ///
    /// # Errors
    ///
    /// Returns an error when a caller-supplied module rule is invalid.
    pub fn new(
        snapshot: Arc<SnapshotModel>,
        options: &StructureOptions,
    ) -> Result<Self, StructureError> {
        let (data, _) = StructureData::build(&snapshot, options)?;
        Ok(Self { snapshot, data })
    }

    /// Borrows the snapshot and shares the projection without rebuilding it.
    #[must_use]
    pub fn model(&self) -> StructureModel<'_> {
        StructureModel {
            snapshot: &self.snapshot,
            data: Arc::clone(&self.data),
            evidence: OnceLock::new(),
        }
    }
}

impl StructureModel<'_> {
    /// Looks up any node, including an outside endpoint or a selected scope's parent.
    #[must_use]
    pub fn node(&self, id: NodeId) -> Option<NodeInfo<'_>> {
        self.data.tree.info(id)
    }
}

impl SnapshotModel {
    /// Projects the snapshot's references onto its files before aggregating them by scope.
    ///
    /// # Errors
    ///
    /// Returns an error when a caller-supplied module rule is invalid.
    pub fn structure(
        &self,
        options: &StructureOptions,
    ) -> Result<StructureModel<'_>, StructureError> {
        let (data, evidence) = StructureData::build(self, options)?;
        Ok(StructureModel {
            snapshot: self,
            data,
            evidence: OnceLock::from(evidence),
        })
    }
}
