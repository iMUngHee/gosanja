use std::collections::{BTreeMap, BTreeSet};

use crate::SnapshotModel;
use crate::snapshot_evidence::{SnapshotEvidence, TestEvidence};
use gosanja_schema::diff::{CandidateRow, EntityRow, Properties, Sides};
use gosanja_schema::position::Range;
use gosanja_schema::snapshot::{EntityRow as SnapshotEntity, GapKind, Layer};

use super::load::{Pair, Tables};
use super::{EntityChange, ModuleId, Tags, modules::Graph};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VisibilityRule {
    Written {
        token: String,
        kind: Option<String>,
        public: bool,
    },
    Inherited {
        child_kind: String,
        parent_kind: String,
        parent_token: String,
        public: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VisibilityMatch {
    pub public: bool,
    pub inherited: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anchor {
    pub definition_key: String,
    pub is_definition: bool,
    pub path: String,
    pub name: Range,
    pub body: Option<Range>,
    pub file_bytes: u64,
    pub file_sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Observation {
    /// A recorded gap within two lines of the definition anchor.
    NearbyGap {
        kind: GapKind,
        range: Range,
    },
    FileFailure {
        kind: GapKind,
        layer: Option<Layer>,
    },
    LayerFailure {
        layer: Option<Layer>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntitySide {
    pub canonical_key: String,
    pub name: String,
    pub parent_name: Option<String>,
    pub module: Option<ModuleId>,
    pub anchors: Vec<Anchor>,
    pub test: Option<TestEvidence>,
    pub visibility: Option<String>,
    /// Optional host heuristic. The raw visibility is preserved separately.
    pub heuristic_visibility: Option<VisibilityMatch>,
    pub observations: Vec<Observation>,
}

/// Classification from the caller's heuristic rules across the recorded sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceClassification {
    Public,
    NonPublic,
    Unclassified,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityImpact {
    pub old: Option<EntitySide>,
    pub new: Option<EntitySide>,
    pub change: EntityChange,
    pub properties: Option<Box<Properties>>,
    pub test_only: bool,
    pub lines_outline_only: bool,
    pub surface: SurfaceClassification,
}

impl EntityImpact {
    pub(super) const fn tags(&self) -> Tags {
        Tags {
            test_only: self.test_only,
            lines_outline_only: self.lines_outline_only,
            held_candidate: false,
            surface: Some(self.surface),
        }
    }

    /// Only visibility transitions reported by the diff producer.
    #[must_use]
    pub fn visibility_change(&self) -> Option<&Sides<String>> {
        self.properties.as_ref()?.visibility.as_ref()
    }

    pub(super) fn is_public_row(&self) -> bool {
        self.surface == SurfaceClassification::Public
            && (matches!(self.change, EntityChange::Added | EntityChange::Removed)
                || self.visibility_change().is_some())
    }

    pub(super) fn in_module(&self, module: Option<ModuleId>) -> bool {
        module.is_none_or(|id| {
            [self.old.as_ref(), self.new.as_ref()]
                .into_iter()
                .flatten()
                .any(|side| side.module == Some(id))
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateHold {
    TiedScore,
    CompetingOld,
    NoRecordedRunnerUp,
    CandidateListAtLimit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateEvidence {
    pub id: usize,
    pub row: CandidateRow,
    pub old: EntitySide,
    pub new: EntitySide,
    pub next_margin: Option<u32>,
    pub competing_old_count: usize,
    pub held: Vec<CandidateHold>,
    pub test_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CandidatePeer<'a> {
    pub old_entity_key: &'a str,
    pub new_entity_key: &'a str,
    pub old_name: &'a str,
    pub new_name: &'a str,
    pub rank: u32,
    pub score: u32,
}

impl CandidateEvidence {
    pub(super) fn tags(&self) -> Tags {
        Tags {
            test_only: self.test_only,
            held_candidate: !self.held.is_empty(),
            ..Tags::default()
        }
    }

    pub(super) fn in_module(&self, module: Option<ModuleId>) -> bool {
        module.is_none_or(|id| self.old.module == Some(id) || self.new.module == Some(id))
    }
}

fn anchors(snapshot: &SnapshotModel, id: usize) -> Vec<Anchor> {
    let mut anchors = Vec::new();
    let mut append = |path: &str, name: Range, body: Option<Range>, key: &str, is_definition| {
        if let Some(file) = snapshot.file_index(path) {
            let file = &snapshot.tables.files[file];
            anchors.push(Anchor {
                definition_key: key.to_owned(),
                is_definition,
                path: path.to_owned(),
                name,
                body,
                file_bytes: file.bytes,
                file_sha256: file.sha256.clone(),
            });
        }
    };
    let entity = &snapshot.tables.entities[id];
    let SnapshotEntity { key, .. } = entity;
    if let Some(def) = &entity.def {
        append(&def.file, def.name, def.body, key, true);
    } else if let Some(decls) = &entity.decls {
        for decl in decls {
            append(&decl.file, decl.name, decl.body, key, false);
        }
    } else {
        for &index in &snapshot.entities[id].members {
            let SnapshotEntity { key, def, .. } = &snapshot.tables.entities[index];
            if let Some(def) = def {
                append(&def.file, def.name, def.body, key, true);
            }
        }
    }
    anchors
}

fn visibility(snapshot: &SnapshotModel, id: usize) -> Option<&str> {
    snapshot.entities[id]
        .syntax
        .and_then(|index| snapshot.tables.syntax[index].visibility.as_deref())
}

fn heuristic(
    snapshot: &SnapshotModel,
    id: usize,
    rules: &[VisibilityRule],
) -> Option<VisibilityMatch> {
    let kind = snapshot.tables.entities[id].kind.as_deref();
    rules.iter().find_map(|rule| match rule {
        VisibilityRule::Written {
            token,
            kind: required,
            public,
        } if required
            .as_deref()
            .is_none_or(|required| kind == Some(required))
            && visibility(snapshot, id) == Some(token) =>
        {
            Some(VisibilityMatch {
                public: *public,
                inherited: false,
            })
        }
        VisibilityRule::Inherited {
            child_kind,
            parent_kind,
            parent_token,
            public,
        } if kind == Some(child_kind) => {
            let parent = snapshot.entities[id].parent?;
            (snapshot.tables.entities[parent].kind.as_deref() == Some(parent_kind)
                && visibility(snapshot, parent) == Some(parent_token))
            .then_some(VisibilityMatch {
                public: *public,
                inherited: true,
            })
        }
        _ => None,
    })
}

fn observations(snapshot: &SnapshotModel, anchors: &[Anchor]) -> Vec<Observation> {
    let mut evidence = Vec::new();
    for anchor in anchors {
        let Some(file) = snapshot.file_index(&anchor.path) else {
            continue;
        };
        let line = anchor.name.start().0;
        for &id in &snapshot.files[file].gaps {
            let gap = &snapshot.tables.gaps[id];
            let observation = match gap.gap {
                GapKind::SkippedFile if !gap.unobserved_source() => {
                    Some(Observation::FileFailure {
                        kind: gap.gap,
                        layer: gap.layer,
                    })
                }
                GapKind::FailedLayer => Some(Observation::LayerFailure { layer: gap.layer }),
                _ => gap
                    .range
                    .filter(|r| {
                        r.start().0 <= line.saturating_add(2) && r.end().0 >= line.saturating_sub(2)
                    })
                    .map(|range| Observation::NearbyGap {
                        kind: gap.gap,
                        range,
                    }),
            };
            if let Some(observation) = observation.filter(|o| !evidence.contains(o)) {
                evidence.push(observation);
            }
        }
    }
    evidence
}

fn entity_side(
    side: &SnapshotEvidence<'_>,
    graph: &Graph,
    i: usize,
    id: usize,
    rules: &[VisibilityRule],
) -> EntitySide {
    let snapshot = side.snapshot;
    let SnapshotEntity { key, name, .. } = &snapshot.tables.entities[id];
    let parent_name = snapshot.entities[id]
        .parent
        .map(|parent| snapshot.tables.entities[parent].name.clone());
    let anchors = anchors(snapshot, id);
    EntitySide {
        canonical_key: key.clone(),
        name: name.clone(),
        parent_name,
        module: graph.assign_entity(i, id),
        test: side.entities[id],
        visibility: visibility(snapshot, id).map(str::to_owned),
        heuristic_visibility: heuristic(snapshot, id, rules),
        observations: observations(snapshot, &anchors),
        anchors,
    }
}

fn foldable(p: &Properties) -> bool {
    (p.lines.is_some() || p.outline.is_some())
        && p.parent.is_none()
        && p.kind.is_none()
        && p.role.is_none()
        && p.file.is_none()
        && p.visibility.is_none()
        && p.qualifiers.is_none()
        && p.attributes.is_none()
        && p.directives.is_none()
        && p.closure_directives.is_none()
}

pub(super) fn entities(
    tables: &Tables,
    pairs: &[Pair],
    sides: &[SnapshotEvidence<'_>; 2],
    graph: &mut Graph,
    rules: &[VisibilityRule],
) -> Vec<EntityImpact> {
    fn key(side: Option<&EntitySide>) -> Option<&str> {
        side.map(|side| side.canonical_key.as_str())
    }
    let mut result = Vec::with_capacity(tables.entities.len());
    for pair in pairs {
        let row = pair.change.map(|id| &tables.entities[id]);
        let change = row.map_or(EntityChange::Unchanged, EntityChange::of);
        let test_only = pair
            .indexes
            .iter()
            .enumerate()
            .all(|(i, id)| id.is_none_or(|id| sides[i].entities[id].is_some()));
        graph.add_entity(*pair, change, test_only, sides);
        if row.is_some() {
            let [old, new] = [0, 1]
                .map(|i| pair.indexes[i].map(|id| entity_side(&sides[i], graph, i, id, rules)));
            let properties = match row {
                Some(EntityRow::Changed { properties, .. }) => Some(properties.clone()),
                _ => None,
            };
            let mut visibility = [old.as_ref(), new.as_ref()]
                .map(|side| side.map(|side| side.heuristic_visibility))
                .into_iter()
                .flatten();
            let surface = if visibility
                .clone()
                .any(|rule| rule.is_some_and(|rule| rule.public))
            {
                SurfaceClassification::Public
            } else if visibility.all(|rule| rule.is_some_and(|rule| !rule.public)) {
                SurfaceClassification::NonPublic
            } else {
                SurfaceClassification::Unclassified
            };
            result.push(EntityImpact {
                old,
                new,
                surface,
                change,
                test_only,
                lines_outline_only: properties.as_deref().is_some_and(foldable),
                properties,
            });
        }
    }
    graph.sort_treemap();
    result.sort_unstable_by(|a, b| {
        (a.test_only, key(a.old.as_ref()), key(a.new.as_ref())).cmp(&(
            b.test_only,
            key(b.old.as_ref()),
            key(b.new.as_ref()),
        ))
    });
    result
}

pub(super) fn candidates(
    rows: &[CandidateRow],
    sides: &[SnapshotEvidence<'_>; 2],
    graph: &Graph,
) -> Vec<CandidateEvidence> {
    let mut by_old = BTreeMap::new();
    let mut by_new: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for row in rows {
        by_old
            .entry(row.old.as_str())
            .or_insert_with(BTreeMap::new)
            .insert(row.rank, row.score);
        by_new.entry(&row.new).or_default().insert(&row.old);
    }
    let mut result: Vec<_> = rows
        .iter()
        .enumerate()
        .filter_map(|(id, row)| {
            let old = entity_side(
                &sides[0],
                graph,
                0,
                sides[0].snapshot.entity_index(&row.old)?,
                &[],
            );
            let new = entity_side(
                &sides[1],
                graph,
                1,
                sides[1].snapshot.entity_index(&row.new)?,
                &[],
            );
            let test_only = old.test.is_some() && new.test.is_some();
            let rankings = &by_old[row.old.as_str()];
            let next_margin = rankings
                .get(&(row.rank + 1))
                .and_then(|next| row.score.checked_sub(*next));
            let competing_old_count = by_new[row.new.as_str()].len() - 1;
            let mut held = Vec::new();
            if next_margin == Some(0)
                || rankings.get(&row.rank.saturating_sub(1)) == Some(&row.score)
            {
                held.push(CandidateHold::TiedScore);
            }
            if competing_old_count > 0 {
                held.push(CandidateHold::CompetingOld);
            }
            if next_margin.is_none() {
                held.push(CandidateHold::NoRecordedRunnerUp);
            }
            if rankings.len() == 3 {
                held.push(CandidateHold::CandidateListAtLimit);
            }
            Some(CandidateEvidence {
                id,
                row: row.clone(),
                old,
                new,
                next_margin,
                competing_old_count,
                held,
                test_only,
            })
        })
        .collect();
    result.sort_unstable_by(|a, b| {
        (a.test_only, &a.row.old, a.row.rank).cmp(&(b.test_only, &b.row.old, b.row.rank))
    });
    result
}
