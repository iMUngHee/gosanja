//! Scoped module and file graphs for one loaded snapshot.

mod view;

use std::collections::BTreeMap;
use std::fmt;

use gosanja_schema::snapshot::Rel;
use gosanja_structure_graph::{Counts, Placement, Projection, Reference, project};

use crate::SnapshotModel;
use crate::load::valid_path;
use crate::snapshot_evidence::{SnapshotEvidence, placement_files};

pub use gosanja_structure_graph::{ModuleRule, NodeOrder, ReferenceSite, SiteBasis};

pub use crate::snapshot_evidence::{TestPath, TestView};

pub use view::{
    Edge, EdgePage, Endpoint, Node, NodeId, SelectionCount, StructureCoverage, Totals, View,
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Root,
    /// The module handle of a root child.
    Module(usize),
}

/// With the default selection, the root includes files and references marked as tests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StructureQuery {
    pub scope: Scope,
    pub tests: TestView,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StructureError {
    InvalidModuleRule,
    UnknownModule,
    UnknownEdge,
    InvalidLimit,
}

impl fmt::Display for StructureError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str(match self {
            Self::InvalidModuleRule => "invalid or duplicate module rule",
            Self::UnknownModule => "module is not recorded in this structure model",
            Self::UnknownEdge => "edge is not recorded in this structure view",
            Self::InvalidLimit => "limit must be between 1 and 200",
        })
    }
}

impl std::error::Error for StructureError {}

/// File-pair counts and borrowed evidence reusable across scope and test selections.
#[derive(Debug)]
pub struct StructureModel<'a> {
    snapshot: &'a SnapshotModel,
    modules: Vec<Module>,
    files: Vec<File<'a>>,
    projection: Projection<'a>,
    external: Counts,
}

#[derive(Debug)]
struct Module {
    cluster: String,
    path: String,
    files: Vec<usize>,
}

#[derive(Debug)]
struct File<'a> {
    path: &'a str,
    module: usize,
    test: bool,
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
        let placement = Placement::new(&options.modules, valid_path)
            .map_err(|_| StructureError::InvalidModuleRule)?;
        let evidence = SnapshotEvidence::new(self, &options.test_paths);
        let mut groups = BTreeMap::<_, Vec<usize>>::new();
        for (id, &index) in self.order.files.iter().enumerate() {
            let path = &self.tables.files[index].path;
            let cluster = self
                .file_scope(path)
                .map_or("", |scope| self.manifest.scopes[scope].path.as_str());
            groups
                .entry(placement.module(path, cluster))
                .or_default()
                .push(id);
        }
        let mut file_modules = vec![0; self.tables.files.len()];
        let modules = groups
            .into_iter()
            .enumerate()
            .map(|(id, ((cluster, path), files))| {
                for &file in &files {
                    file_modules[file] = id;
                }
                Module {
                    cluster: cluster.to_owned(),
                    path: path.to_owned(),
                    files,
                }
            })
            .collect();
        let files: Vec<_> = self
            .order
            .files
            .iter()
            .zip(file_modules)
            .map(|(&index, module)| File {
                path: &self.tables.files[index].path,
                module,
                test: evidence.files[index].is_some(),
            })
            .collect();
        let file_id = |path: &str| files.binary_search_by(|file| file.path.cmp(path)).ok();
        let target_files: Vec<_> = placement_files(self)
            .into_iter()
            .map(|path| path.and_then(file_id))
            .collect();
        let outside = files.len();
        let references = self
            .relations
            .iter()
            .filter(|row| row.rel == Rel::Ref)
            .map(|row| {
                let target = row.to as usize;
                let target_file = target_files.get(target).copied();
                Reference {
                    target_module: target_file.unwrap_or(Some(outside)),
                    target_kind: None,
                    sites: row.sites.as_deref().unwrap_or_default(),
                    endpoint_is_test: evidence.relation_endpoints_are_test(row)
                        || target_file.flatten().is_some_and(|id| files[id].test),
                }
            });
        let mut projection = project(references, options.sites, &[], true, |site| {
            (
                file_id(site.file()),
                evidence.site_is_test(site.file(), Some(site.range().start().0)),
            )
        });
        let mut external = Counts::default();
        projection.edges.retain(|&(_, to), edge| {
            if to == outside {
                external.recorded += edge.counts.recorded;
                external.production += edge.counts.production;
                false
            } else {
                true
            }
        });
        Ok(StructureModel {
            snapshot: self,
            modules,
            files,
            projection,
            external,
        })
    }
}
