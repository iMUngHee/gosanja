use std::borrow::Cow;
use std::collections::BTreeMap;

use gosanja_structure_graph::{Counts, Placement};

use crate::SnapshotModel;
use crate::snapshot_evidence::SnapshotEvidence;

use super::{NodeId, NodeInfo, NodeKind, Scope};

#[derive(Debug)]
pub(super) struct Tree<'a> {
    pub nodes: Vec<Entry<'a>>,
    pub files: Vec<NodeId>,
}

#[derive(Debug)]
pub(super) struct Entry<'a> {
    kind: NodeKind,
    path: Cow<'a, str>,
    cluster: Cow<'a, str>,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub files: Counts,
}

impl<'a> Tree<'a> {
    pub fn new(
        snapshot: &'a SnapshotModel,
        placement: &Placement<'_>,
        evidence: &SnapshotEvidence<'_>,
    ) -> Self {
        let root = NodeId(0);
        let mut tree = Self {
            nodes: vec![Entry {
                kind: NodeKind::Directory,
                path: Cow::Borrowed("."),
                cluster: Cow::Borrowed(""),
                parent: None,
                children: Vec::new(),
                files: Counts::default(),
            }],
            files: vec![root; snapshot.tables.files.len()],
        };
        let mut directories = BTreeMap::new();
        let mut groups = BTreeMap::new();
        for &index in &snapshot.order.files {
            let file = &snapshot.tables.files[index];
            // An empty default cluster distinguishes ungrouped files from validated rules.
            let (cluster, module) = placement.module(&file.path, "");
            let mut parent = root;
            if cluster.is_empty() {
                for (separator, _) in file.path.match_indices('/') {
                    let path = &file.path[..separator];
                    parent = *directories.entry(path).or_insert_with(|| {
                        tree.push(
                            parent,
                            NodeKind::Directory,
                            Cow::Borrowed(path),
                            Cow::Borrowed(""),
                        )
                    });
                }
            } else {
                parent = *groups.entry((cluster, module)).or_insert_with(|| {
                    tree.push(
                        root,
                        NodeKind::Group,
                        Cow::Owned(module.to_owned()),
                        Cow::Owned(cluster.to_owned()),
                    )
                });
            }
            let node = tree.push(
                parent,
                NodeKind::File,
                Cow::Borrowed(&file.path),
                Cow::Borrowed(""),
            );
            tree.nodes[node.0].files = Counts {
                recorded: 1,
                production: usize::from(evidence.files[index].is_none()),
            };
            tree.files[index] = node;
        }
        for index in (1..tree.nodes.len()).rev() {
            let file_count = tree.nodes[index].files;
            // Only the synthetic root is built without a parent.
            let parent = tree.nodes[index]
                .parent
                .expect("non-root nodes have a parent");
            tree.nodes[parent.0].files.recorded += file_count.recorded;
            tree.nodes[parent.0].files.production += file_count.production;
        }
        let mut ordered: Vec<_> = (0..tree.nodes.len()).collect();
        ordered.sort_unstable_by_key(|&id| {
            let node = &tree.nodes[id];
            (node.kind, node.path.as_ref(), node.cluster.as_ref())
        });
        let mut ranks = vec![0; ordered.len()];
        for (rank, id) in ordered.into_iter().enumerate() {
            ranks[id] = rank;
        }
        for node in &mut tree.nodes {
            node.children.sort_unstable_by_key(|id| ranks[id.0]);
        }
        tree
    }

    fn push(
        &mut self,
        parent: NodeId,
        kind: NodeKind,
        path: Cow<'a, str>,
        cluster: Cow<'a, str>,
    ) -> NodeId {
        let id = NodeId(self.nodes.len());
        self.nodes.push(Entry {
            kind,
            path,
            cluster,
            parent: Some(parent),
            children: Vec::new(),
            files: Counts::default(),
        });
        self.nodes[parent.0].children.push(id);
        id
    }

    pub fn info(&self, id: NodeId) -> Option<NodeInfo<'_>> {
        let node = self.nodes.get(id.0)?;
        let name = match node.kind {
            NodeKind::Group => node.path.as_ref(),
            _ => node.path.rsplit('/').next().unwrap_or(&node.path),
        };
        Some(NodeInfo {
            id,
            kind: node.kind,
            path: &node.path,
            name,
            cluster: &node.cluster,
            parent: node.parent,
        })
    }

    pub fn scope(&self, scope: Scope) -> Option<NodeId> {
        let id = match scope {
            Scope::Root => NodeId(0),
            Scope::Node(id) => id,
        };
        self.nodes
            .get(id.0)
            .filter(|node| node.kind != NodeKind::File)?;
        Some(id)
    }
}
