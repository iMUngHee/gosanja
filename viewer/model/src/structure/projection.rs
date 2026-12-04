use std::collections::BTreeMap;
use std::ptr;

use gosanja_schema::{position::Site, snapshot::Rel};
use gosanja_structure_graph::{Counts, Reference, SiteBasis, project};

use crate::SnapshotModel;
use crate::index::Relation;
use crate::snapshot_evidence::{SnapshotEvidence, placement_files};

use super::tree::Tree;
use super::{DefinitionLocation, NodeId, ReferenceSite};

#[derive(Debug)]
pub(super) struct FileProjection<'a> {
    pub edges: Vec<FileEdge<'a>>,
    pub limits: Vec<PlacementLimits>,
}

#[derive(Debug)]
pub(super) struct FileEdge<'a> {
    pub from: NodeId,
    pub to: NodeId,
    pub counts: Counts,
    pub sites: Vec<ProjectedSite<'a>>,
}

#[derive(Debug)]
pub(super) struct ProjectedSite<'a> {
    pub relation: &'a Relation,
    pub evidence: ReferenceSite<'a>,
}

#[derive(Debug, Default, Clone, Copy)]
pub(super) struct PlacementLimits {
    pub unassigned: Counts,
    pub external: Counts,
}

impl<'a> FileProjection<'a> {
    pub fn new(
        snapshot: &'a SnapshotModel,
        tree: &Tree<'_>,
        evidence: &SnapshotEvidence<'_>,
        basis: SiteBasis,
    ) -> Self {
        let file_id = |path: &str| snapshot.file_index(path).map(|index| tree.files[index]);
        let target_files: Vec<_> = placement_files(snapshot)
            .into_iter()
            .map(|path| path.and_then(file_id))
            .collect();
        // Reserve vertices for counted references with unavailable or external target files.
        let external = tree.nodes.len();
        let unplaced = external + 1;
        let mut limits = vec![PlacementLimits::default(); tree.nodes.len()];
        let mut attributed_without_site = Counts::default();
        let mut origins =
            BTreeMap::<*const Site, (&Relation, Option<DefinitionLocation<'a>>)>::new();
        let rows = snapshot.relations.iter().filter(|row| row.rel == Rel::Ref);
        let references = rows.map(|row| {
            let target = row.to as usize;
            let file = target_files.get(target).copied().flatten();
            let endpoint_is_test = evidence.relation_endpoints_are_test(row)
                || file.is_some_and(|node| tree.nodes[node.0].files.production == 0);
            let sites = row.sites.as_deref().unwrap_or_default();
            if file.is_some() {
                let location = snapshot.tables.entities[target]
                    .def
                    .as_ref()
                    .map(DefinitionLocation::from);
                // Projection returns the borrowed site. Its identity distinguishes two rows
                // that record identical coordinates for different target definitions.
                let entries = sites
                    .iter()
                    .map(|site| (ptr::from_ref(site), (row, location)));
                origins.extend(entries);
            }
            if let Some(node) = file.filter(|_| sites.is_empty()) {
                let count = Counts {
                    recorded: 1,
                    production: usize::from(!endpoint_is_test),
                };
                add(&mut limits[node.0].unassigned, count);
                add(&mut attributed_without_site, count);
            }
            let fallback = if target < target_files.len() {
                unplaced
            } else {
                external
            };
            Reference {
                target_module: Some(file.map_or(fallback, |node| node.0)),
                target_kind: None,
                sites,
                endpoint_is_test,
            }
        });
        let projected = project(references, basis, &[], true, |site| {
            (
                file_id(site.file()).map(|id| id.0),
                evidence.site_is_test(site.file(), Some(site.range().start().0)),
            )
        });

        let mut edges = Vec::new();
        for ((from, to), edge) in projected.edges {
            if to == external {
                add(&mut limits[from].external, edge.counts);
            } else if to == unplaced {
                add(&mut limits[from].unassigned, edge.counts);
            } else {
                let sites = edge
                    .sites
                    .into_iter()
                    .map(|site| {
                        // Each placed site came from the borrowed slice recorded in origins.
                        let (relation, target) = origins[&ptr::from_ref(site.site)];
                        ProjectedSite {
                            relation,
                            evidence: ReferenceSite {
                                site: site.site,
                                target,
                                test: site.test,
                            },
                        }
                    })
                    .collect();
                edges.push(FileEdge {
                    from: NodeId(from),
                    to: NodeId(to),
                    counts: edge.counts,
                    sites,
                });
            }
        }
        for index in (1..limits.len()).rev() {
            let counts = limits[index];
            // This traversal skips the root, and Tree::push assigns every other parent.
            let parent = tree.nodes[index]
                .parent
                .expect("non-root nodes have a parent");
            add(&mut limits[parent.0].unassigned, counts.unassigned);
            add(&mut limits[parent.0].external, counts.external);
        }
        add(
            &mut limits[0].unassigned,
            Counts {
                recorded: projected.unassigned.recorded - attributed_without_site.recorded,
                production: projected.unassigned.production - attributed_without_site.production,
            },
        );
        Self { edges, limits }
    }
}

fn add(total: &mut Counts, part: Counts) {
    total.recorded += part.recorded;
    total.production += part.production;
}
