//! Rank alternatives for each removed definition or collision group independently.
use super::{
    entities::lines,
    relations::EffectiveRelations,
    similarity::{multiset, sequence},
};
use crate::validate::ReadSnapshot;
use gosanja_schema::{
    diff::{CandidateRow, RelationKind, Weights, coverage::ScopedSide},
    snapshot::{EntityRow, Rel},
};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

type Neighbors<'a> = BTreeMap<(Rel, &'a str), u64>;

struct Candidate<'a> {
    key: &'a str,
    kind: &'a str,
    group: bool,
    name: Vec<char>,
    parents: Vec<&'a str>,
    file: Option<&'a str>,
    line: u32,
    body: Option<(&'a str, u128)>,
    outgoing: Neighbors<'a>,
    incoming: Neighbors<'a>,
}

fn collect_candidates<'a>(
    snapshot: &'a ReadSnapshot,
    mapped: &BTreeMap<&'a str, &'a str>,
    old_side: bool,
    effective: &EffectiveRelations<'a>,
) -> Vec<Candidate<'a>> {
    let entities: BTreeMap<_, _> = snapshot
        .entities
        .iter()
        .map(|(_, entity)| (entity.key.as_str(), entity))
        .collect();
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for &entity in entities.values() {
        if let Some(group) = entity.member_of.as_deref() {
            groups.entry(group).or_default().push(entity);
        }
    }
    let mut candidates = BTreeMap::new();
    let mut owner_by_member = BTreeMap::new();
    'candidates: for (&key, entity) in &entities {
        if mapped.contains_key(key) || entity.member_of.is_some() {
            continue;
        }
        let declarations = if entity.group {
            let Some(members) = groups.get(key) else {
                continue;
            };
            members.as_slice()
        } else {
            std::slice::from_ref(entity)
        };
        let (first, rest) = declarations.split_first().expect("nonempty declarations");
        let (Some(def), Some(kind)) = (&first.def, first.kind.as_deref()) else {
            continue;
        };
        let mut file = Some(def.file.as_str());
        let mut anchor = (def.file.as_str(), def.name.0[0]);
        let mut body = def.body_src.as_deref().zip(lines(def).map(u128::from));
        for member in rest {
            let Some(other) = &member.def else {
                continue 'candidates;
            };
            if member.kind.as_deref() != Some(kind) {
                continue 'candidates;
            }
            file = file.filter(|&path| path == other.file.as_str());
            anchor = anchor.min((other.file.as_str(), other.name.0[0]));
            body = body
                .filter(|&(source, _)| Some(source) == other.body_src.as_deref())
                .zip(lines(other))
                .map(|((source, total), length)| (source, total + u128::from(length)));
        }
        if entity.group {
            owner_by_member.extend(declarations.iter().map(|member| (member.key.as_str(), key)));
        }
        let mut parents = vec![];
        let mut current: &EntityRow = entity;
        while let Some(parent) = current.parent.as_deref().and_then(|key| entities.get(key)) {
            parents.push(parent.name.as_str());
            current = parent;
        }
        parents.reverse();
        candidates.insert(
            key,
            Candidate {
                key,
                kind,
                group: entity.group,
                name: entity.name.chars().collect(),
                parents,
                file,
                line: anchor.1,
                body,
                outgoing: BTreeMap::new(),
                incoming: BTreeMap::new(),
            },
        );
    }
    let canonical = |key: &'a str| {
        mapped
            .get(key)
            .map(|&partner| if old_side { partner } else { key })
    };
    let owner = |key| owner_by_member.get(key).copied().unwrap_or(key);
    for (&(from, to, ref kind), &count) in effective {
        let rel = match kind {
            RelationKind::Ref { .. } => Rel::Ref,
            RelationKind::Call { .. } => Rel::Call,
            RelationKind::Implements => Rel::Implements,
            RelationKind::ImplSelfType => Rel::ImplSelfType,
            RelationKind::ImplTrait => Rel::ImplTrait,
        };
        if let Some(target) = canonical(to)
            && let Some(from) = candidates.get_mut(owner(from))
        {
            *from.outgoing.entry((rel, target)).or_default() += count;
        }
        if let Some(source) = canonical(from)
            && let Some(to) = candidates.get_mut(owner(to))
        {
            *to.incoming.entry((rel, source)).or_default() += count;
        }
    }
    candidates.into_values().collect()
}

pub(super) fn rank<'a>(
    old: &'a ReadSnapshot,
    new: &'a ReadSnapshot,
    pairs: &BTreeMap<&'a str, &'a str>,
    reverse: &BTreeMap<&'a str, &'a str>,
    effective: (&EffectiveRelations<'a>, &EffectiveRelations<'a>),
    weights: Weights,
) -> Vec<CandidateRow> {
    rank_in_scopes(old, new, pairs, reverse, effective, weights, None)
}

pub(super) struct CandidateScope<'scope, 'a> {
    pub sides: [ScopedSide<'a>; 2],
    pub eligible: &'scope [BTreeSet<&'a str>; 2],
}

pub(super) fn rank_in_scopes<'a>(
    old: &'a ReadSnapshot,
    new: &'a ReadSnapshot,
    pairs: &BTreeMap<&'a str, &'a str>,
    reverse: &BTreeMap<&'a str, &'a str>,
    effective: (&EffectiveRelations<'a>, &EffectiveRelations<'a>),
    weights: Weights,
    scopes: Option<&CandidateScope<'_, 'a>>,
) -> Vec<CandidateRow> {
    let eligible = |i: usize, key: &str| {
        scopes
            .as_ref()
            .is_none_or(|scopes| scopes.eligible[i].contains(key))
    };
    let owner = |i: usize, key| {
        scopes
            .as_ref()
            .and_then(|scopes| scopes.sides[i].key_owner(key))
    };
    let mut by_kind = BTreeMap::<_, Vec<_>>::new();
    for row in collect_candidates(new, reverse, false, effective.1) {
        if eligible(1, row.key) {
            by_kind
                .entry((row.kind, row.group, owner(1, row.key)))
                .or_default()
                .push(row);
        }
    }
    let mut output = Vec::new();
    for left in collect_candidates(old, pairs, true, effective.0) {
        if !eligible(0, left.key) {
            continue;
        }
        let Some(added) = by_kind.get(&(left.kind, left.group, owner(0, left.key))) else {
            continue;
        };
        let mut best = Vec::with_capacity(3);
        for right in added {
            let name = sequence(&left.name, &right.name);
            let file = u32::from(left.file.is_some() && left.file == right.file) * 1_000_000;
            let parents = sequence(&left.parents, &right.parents);
            let size = match (left.body, right.body) {
                (Some((old_source, old_lines)), Some((new_source, new_lines)))
                    if old_source == new_source =>
                {
                    u32::try_from(old_lines.min(new_lines) * 1_000_000 / old_lines.max(new_lines))
                        .expect("ratio at most one million")
                }
                _ => 0,
            };
            let outgoing = multiset(&left.outgoing, &right.outgoing);
            let incoming = multiset(&left.incoming, &right.incoming);
            let score = (weights.name * name
                + weights.file * file
                + weights.parents * parents
                + weights.size * size
                + weights.outgoing * outgoing
                + weights.incoming * incoming)
                / 100;
            if score < weights.threshold {
                continue;
            }
            let order = (Reverse(score), left.line.abs_diff(right.line), right.key);
            let at = best.partition_point(|(priority, _)| *priority < order);
            if at < 3 {
                if best.len() == 3 {
                    best.pop();
                }
                best.insert(
                    at,
                    (
                        order,
                        CandidateRow {
                            old: left.key.into(),
                            new: right.key.into(),
                            rank: 0,
                            score,
                            name,
                            file,
                            parents,
                            size,
                            outgoing,
                            incoming,
                        },
                    ),
                );
            }
        }
        for (rank, (_, mut row)) in (1..).zip(best) {
            row.rank = rank;
            output.push(row);
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::tests::{empty, entity};
    use gosanja_schema::position::Range;

    fn group(snapshot: &mut ReadSnapshot, key: &str, members: &[(&str, &str, u32, u32)]) {
        let symbol = format!("ra m p 1 {key}().");
        let mut row = entity(key, &symbol);
        row.group = true;
        row.kind = None;
        row.role = None;
        row.def = None;
        row.src = "core:identity".into();
        snapshot.entities.push((snapshot.entities.len() + 1, row));
        for (index, &(kind, file, line, length)) in members.iter().enumerate() {
            let mut row = entity(&format!("{key}~{}", index + 1), &symbol);
            row.member_of = Some(key.into());
            row.kind = Some(kind.into());
            let def = row.def.as_mut().unwrap();
            def.file = file.into();
            def.name = Range([line, 0, line, 1]);
            def.body = Some(Range([line, 0, line + length, 0]));
            snapshot.entities.push((snapshot.entities.len() + 1, row));
        }
    }

    #[test]
    fn collision_group_candidates_pool_member_evidence() {
        let (mut old, mut new) = (empty(), empty());
        let kind = "rust:function";
        let source = [(kind, "src/old.rs", 12, 2), (kind, "src/old.rs", 4, 3)];
        let dest = [(kind, "src/new.rs", 20, 4), (kind, "src/new.rs", 4, 6)];
        group(&mut old, "gone", &source);
        group(&mut new, "arrived", &dest);
        group(
            &mut new,
            "mixed",
            &[dest[0], ("rust:method", "src/new.rs", 4, 6)],
        );
        new.entities
            .push((new.entities.len() + 1, entity("plain", "ra m p 1 plain().")));
        for snapshot in [&mut old, &mut new] {
            group(snapshot, "kept", &source);
            for endpoint in ["caller", "callee"] {
                let row = entity(endpoint, &format!("ra m p 1 {endpoint}()."));
                snapshot.entities.push((snapshot.entities.len() + 1, row));
            }
        }
        let pairs = BTreeMap::from([("caller", "caller"), ("callee", "callee"), ("kept", "kept")]);
        let evidence = |links: &[(&'static str, &'static str)]| {
            links
                .iter()
                .map(|&(from, to)| ((from, to, RelationKind::Ref { roles: vec![] }), 1))
                .collect::<EffectiveRelations<'static>>()
        };
        let old_edges = evidence(&[
            ("gone~1", "callee"),
            ("gone~2", "callee"),
            ("caller", "gone"),
            ("caller", "gone~1"),
            ("gone~1", "gone~2"),
        ]);
        let new_edges = evidence(&[
            ("arrived", "callee"),
            ("arrived~1", "callee"),
            ("caller", "arrived~2"),
        ]);
        let rank = |new: &ReadSnapshot| {
            rank(
                &old,
                new,
                &pairs,
                &pairs,
                (&old_edges, &new_edges),
                gosanja_schema::diff::WEIGHTS,
            )
        };
        let rows = rank(&new);
        let [row] = rows.as_slice() else {
            panic!("expected one group candidate, got {rows:?}");
        };
        assert_eq!(
            serde_json::to_string(row).unwrap() + "\n",
            include_str!("../../../../spec/examples/diff-group-candidates.jsonl")
        );
        for (_, member) in &mut new.entities {
            if member.member_of.as_deref() == Some("arrived") {
                member.def.as_mut().unwrap().file = "src/old.rs".into();
            }
        }
        let rows = rank(&new);
        assert_eq!((rows[0].file, rows[0].score), (1_000_000, 895_000));
    }

    #[test]
    fn collision_group_position_uses_the_first_file_and_earliest_line() {
        let (mut old, mut new) = (empty(), empty());
        let kind = "rust:function";
        let members = |other, first, second| {
            [
                (kind, "src/z.rs", other, 2),
                (kind, "src/a.rs", first, 3),
                (kind, "src/a.rs", second, 4),
            ]
        };
        group(&mut old, "gone", &members(4, 40, 30));
        old.entities[1].1.def.as_mut().unwrap().body_src = Some("adapter:rust/syntax".into());
        group(&mut new, "a_far", &members(4, 49, 35));
        group(&mut new, "b_near", &members(10, 50, 30));
        let pairs = BTreeMap::new();
        let evidence = EffectiveRelations::new();
        let rows = rank(
            &old,
            &new,
            &pairs,
            &pairs,
            (&evidence, &evidence),
            gosanja_schema::diff::WEIGHTS,
        );
        let order: Vec<_> = rows
            .iter()
            .map(|row| (row.new.as_str(), row.file, row.size))
            .collect();
        assert_eq!(order, [("b_near", 0, 0), ("a_far", 0, 0)]);
    }

    #[test]
    fn equal_scores_prefer_the_closest_name_line_before_key_order() {
        let definition = |key: &str, file: &str, line: u32| {
            let mut row = entity(key, &format!("ra m p 1 {key}."));
            let def = row.def.as_mut().unwrap();
            def.file = file.into();
            def.name = Range([line, 0, line, 1]);
            def.body = Some(Range([line, 0, line + 1, 0]));
            row
        };
        let mut old = empty();
        old.entities.push((1, definition("old", "src/old.rs", 20)));
        let mut new = empty();
        new.entities = [
            ("a_left", 17),
            ("b_right", 23),
            ("c_near", 21),
            ("d_same", 20),
            ("e_far", 0),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (key, line))| (i + 1, definition(key, "src/new.rs", line)))
        .collect();
        let no_pairs = BTreeMap::new();
        let effective = EffectiveRelations::new();
        let rank = |new: &ReadSnapshot| {
            rank(
                &old,
                new,
                &no_pairs,
                &no_pairs,
                (&effective, &effective),
                gosanja_schema::diff::WEIGHTS,
            )
        };
        let rows = rank(&new);
        let golden = rows
            .iter()
            .map(|row| serde_json::to_string(row).unwrap() + "\n")
            .collect::<String>();
        assert_eq!(
            golden,
            include_str!("../../../../spec/examples/diff-candidate-ties.jsonl")
        );

        new.entities
            .push((6, definition("z_high", "src/old.rs", 100)));
        let rows = rank(&new);
        let order: Vec<_> = rows
            .iter()
            .map(|row| (row.new.as_str(), row.score))
            .collect();
        assert_eq!(
            order,
            [
                ("z_high", 780_000),
                ("d_same", 600_000),
                ("c_near", 600_000)
            ]
        );
    }

    #[test]
    fn candidate_features_use_the_outermost_parent_first_and_unicode_scalars() {
        let mut old = empty();
        let mut outer = entity("outer", "ra m p 1 outer/");
        outer.name = "library".into();
        let mut inner = entity("inner", "ra m p 1 inner/");
        inner.name = "reader".into();
        inner.parent = Some("outer".into());
        let mut leaf = entity("leaf", "ra m p 1 leaf.");
        leaf.name = "café".into();
        leaf.parent = Some("inner".into());
        old.entities = vec![(1, outer), (2, inner), (3, leaf)];
        let mut new = old.clone();
        new.entities[0].1.name = "application".into();
        new.entities[2].1.key = "renamed".into();
        new.entities[2].1.symbol = Some("ra m p 1 renamed.".into());
        new.entities[2].1.name = "cafè".into();
        let paired = BTreeMap::from([("outer", "outer"), ("inner", "inner")]);
        let effective = EffectiveRelations::new();
        let removed = collect_candidates(&old, &paired, true, &effective);
        assert_eq!(removed[0].parents, ["library", "reader"]);
        let rows = rank(
            &old,
            &new,
            &paired,
            &paired,
            (&effective, &effective),
            gosanja_schema::diff::WEIGHTS,
        );
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].parents, rows[0].name), (500_000, 750_000));
    }
}
