use std::collections::BTreeMap;
use std::ptr;

use gosanja_schema::{
    position::Site,
    snapshot::{RefRole, Rel},
};
use gosanja_structure_graph::{Counts, Reference, SiteBasis, project};

use crate::SnapshotModel;
use crate::snapshot_evidence::SnapshotEvidence;

use super::tree::Tree;
use super::{DefinitionLocation, EdgeReferenceSite, NodeId, ReferenceKind, ReferenceSite};

#[derive(Debug)]
pub(super) struct FileProjection {
    pub edges: Vec<FileEdge>,
    pub limits: Vec<PlacementLimits>,
}

#[derive(Debug)]
pub(super) struct FileEdge {
    pub from: NodeId,
    pub to: NodeId,
    pub counts: Counts,
    pub sites: Vec<ProjectedSite>,
    pub roles: Vec<(Option<RefRole>, Counts)>,
    pub provenance: Vec<(usize, Counts)>,
    pub types: Counts,
    pub constants: Counts,
    pub recorded_kinds: Vec<(ReferenceKind, usize)>,
}

impl FileEdge {
    fn new(
        snapshot: &SnapshotModel,
        from: NodeId,
        to: NodeId,
        counts: Counts,
        mut sites: Vec<ProjectedSite>,
        kinds: &[ReferenceKind],
    ) -> Self {
        let mut roles = BTreeMap::<_, Counts>::new();
        let mut provenance = BTreeMap::<&str, (usize, Counts)>::new();
        let mut types = Counts::default();
        let mut constants = Counts::default();
        let mut recorded_kinds = BTreeMap::new();
        for site in &sites {
            let row = &snapshot.relations[site.row];
            let target = row.to as usize;
            let category = kinds[target];
            let count = Counts {
                recorded: 1,
                production: usize::from(!site.test),
            };
            match category {
                ReferenceKind::Type => add(&mut types, count),
                ReferenceKind::Constant => add(&mut constants, count),
                ReferenceKind::Other => {}
            }
            if let Some(kind) = snapshot.tables.entities[target].kind.as_deref() {
                recorded_kinds.entry((category, kind)).or_insert(target);
            }
            let (_, by_source) = provenance
                .entry(&row.src)
                .or_insert((site.row, Counts::default()));
            add(by_source, count);
            let recorded_roles = row.roles.as_deref().unwrap_or_default();
            if recorded_roles.is_empty() {
                add(roles.entry(None).or_default(), count);
            }
            for (index, &role) in recorded_roles.iter().enumerate() {
                if !recorded_roles[..index].contains(&role) {
                    add(roles.entry(Some(role)).or_default(), count);
                }
            }
        }
        sites.sort_unstable_by(|left, right| {
            left.reference(snapshot).cmp(&right.reference(snapshot))
        });
        Self {
            from,
            to,
            counts,
            sites,
            roles: roles.into_iter().collect(),
            provenance: provenance.into_values().collect(),
            types,
            constants,
            recorded_kinds: recorded_kinds
                .into_iter()
                .map(|((category, _), target)| (category, target))
                .collect(),
        }
    }
}

#[derive(Debug)]
pub(super) struct ProjectedSite {
    pub row: usize,
    pub index: usize,
    pub test: bool,
}

impl ProjectedSite {
    pub fn reference<'a>(&self, snapshot: &'a SnapshotModel) -> EdgeReferenceSite<'a> {
        let row = &snapshot.relations[self.row];
        // The index was captured while iterating this relation's recorded sites.
        let site = &row.sites.as_deref().unwrap_or_default()[self.index];
        EdgeReferenceSite {
            site: ReferenceSite {
                site,
                target: snapshot.tables.entities[row.to as usize]
                    .def
                    .as_ref()
                    .map(DefinitionLocation::from),
                test: self.test,
            },
            from: snapshot.node_key(row.from),
            to: snapshot.node_key(row.to),
            roles: row.roles.as_deref(),
            provenance: &row.src,
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub(super) struct PlacementLimits {
    pub unassigned: Counts,
    pub external: Counts,
}

impl FileProjection {
    pub fn new(
        snapshot: &SnapshotModel,
        tree: &Tree,
        evidence: &SnapshotEvidence<'_>,
        basis: SiteBasis,
        target_files: &[Option<NodeId>],
        kinds: &[ReferenceKind],
    ) -> Self {
        let file_id = |path: &str| snapshot.file_index(path).map(|index| tree.files[index]);
        // Reserve vertices for counted references with unavailable or external target files.
        let external = tree.nodes.len();
        let unplaced = external + 1;
        let mut limits = vec![PlacementLimits::default(); tree.nodes.len()];
        let mut attributed_without_site = Counts::default();
        let mut origins = BTreeMap::<*const Site, (usize, usize)>::new();
        let rows = snapshot
            .relations
            .iter()
            .enumerate()
            .filter(|(_, row)| row.rel == Rel::Ref);
        let references = rows.map(|(id, row)| {
            let target = row.to as usize;
            let file = target_files.get(target).copied().flatten();
            let endpoint_is_test = evidence.relation_endpoints_are_test(row)
                || file.is_some_and(|node| tree.nodes[node.0].files.production == 0);
            let sites = row.sites.as_deref().unwrap_or_default();
            if file.is_some() {
                // Projection returns the borrowed site. Its identity distinguishes two rows
                // that record identical coordinates for different target definitions.
                let entries = sites
                    .iter()
                    .enumerate()
                    .map(|(index, site)| (ptr::from_ref(site), (id, index)));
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

        // Tree assigns file IDs in path order. The projected pair map uses those IDs,
        // so each scope can append runs in the same source order as Site::cmp.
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
                        let (row, index) = origins[&ptr::from_ref(site.site)];
                        ProjectedSite {
                            row,
                            index,
                            test: site.test,
                        }
                    })
                    .collect();
                edges.push(FileEdge::new(
                    snapshot,
                    NodeId(from),
                    NodeId(to),
                    edge.counts,
                    sites,
                    kinds,
                ));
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

pub(super) fn add(total: &mut Counts, part: Counts) {
    total.recorded += part.recorded;
    total.production += part.production;
}
