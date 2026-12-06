//! Wire differences derived from the admitted facts of a pair of snapshots.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::identity::escape_component;
use crate::snapshot::{self, CompositeRows, Layer, RefRole, Rel, RelationRow as GraphRelation};

use super::coverage::{
    CoverageProjection, ScopeDecision, ScopeIdentity, ScopedSide, declaration_files,
};
use super::pairing::{self, PairRows};
use super::properties::{describe, properties};
use super::{
    Change, Endpoint, EntityRow, Excluded, ExternalRow, Properties, RelationKind, RelationRow,
    Sides,
};

/// The exact entity, external and relation deltas for a scoped comparison.
#[derive(Debug)]
pub struct ScopedFacts<'a> {
    pub pairs: BTreeMap<&'a str, &'a str>,
    pub eligible: [BTreeSet<&'a str>; 2],
    pub coverage: Vec<ScopeDecision>,
    pub not_compared: Vec<Excluded>,
    pub entities: Vec<EntityRow>,
    pub externals: Vec<ExternalRow>,
    pub relations: Vec<RelationRow>,
    pub packages_added: Vec<String>,
    pub packages_removed: Vec<String>,
    pub effective: [EffectiveRelations<'a>; 2],
}

/// Evidence projected to the same relation identities used by ranking.
pub type EffectiveRelations<'a> = BTreeMap<(&'a str, &'a str, RelationKind), u64>;

type Key<'a> = (usize, &'a str);
type Keys<'a> = BTreeSet<Key<'a>>;

/// Derives the complete scoped deltas from graph rows; supplied diff bytes play no part.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "derive every diff table from the same closed set of eligible facts"
)]
pub fn scoped_facts<'a>(old: &CompositeRows<'a>, new: &CompositeRows<'a>) -> ScopedFacts<'a> {
    let coverage = CoverageProjection::new(old, new);
    let rows = [old, new];
    let sides = [&coverage.old, &coverage.new];
    let owners = [paired_inputs(old, sides[0]), paired_inputs(new, sides[1])];
    let initial: BTreeMap<_, _> = owners[0]
        .iter()
        .flat_map(|(owner, old)| {
            owners[1]
                .get(owner)
                .into_iter()
                .flat_map(|new| pairing::pairs(old, new))
        })
        .collect();
    let reverse: BTreeMap<_, _> = initial.iter().map(|(&a, &b)| (b, a)).collect();
    let partners = [&initial, &reverse];
    let mut held = base_hold(rows, sides, partners, &coverage);
    let syntax = paired_layer_hold(rows, sides, partners, &coverage, Layer::Syntax);
    let outgoing = outgoing_hold(&owners, sides, partners, &coverage);
    let external_symbols: BTreeSet<_> = [0, 1]
        .into_iter()
        .flat_map(|i| {
            let held = &held;
            rows[i].relations.iter().filter_map(move |(_, row)| {
                let raw = row.observed_symbol.as_deref()?;
                held.contains(&(i, row.to.as_str()))
                    .then_some((sides[i].key_owner(&row.from)?, raw))
            })
        })
        .collect();
    for i in [0, 1] {
        for (_, external) in rows[i].externals.iter() {
            let key = external.key.as_str();
            if sides[i]
                .key_owner(key)
                .is_some_and(|owner| external_symbols.contains(&(owner, external.symbol.as_str())))
            {
                hold_pair(&mut held, partners, i, key);
            }
        }
    }
    let effective = [0, 1]
        .map(|i| effective_relations(rows[i], sides[i], i, &coverage, &held, &syntax, &outgoing));
    for i in [0, 1] {
        let used: BTreeSet<_> = effective[i].keys().map(|(_, to, _)| *to).collect();
        for (_, external) in rows[i].externals.iter() {
            let key = external.key.as_str();
            let other = partners[i].get(key).copied();
            if !used.contains(key)
                && sides[i]
                    .key_owner(key)
                    .is_some_and(|owner| coverage.has_file_loss(owner))
                && other.is_none_or(|other| {
                    !effective[1 - i]
                        .keys()
                        .any(|(_, target, _)| *target == other)
                })
            {
                hold_pair(&mut held, partners, i, key);
            }
        }
    }
    let pairs: BTreeMap<_, _> = initial
        .iter()
        .filter(|&(key, _)| !held.contains(&(0, *key)))
        .map(|(&key, &value)| (key, value))
        .collect();
    let reverse: BTreeMap<_, _> = pairs.iter().map(|(&a, &b)| (b, a)).collect();
    let entities = entity_deltas(rows, &pairs, &held, &syntax);
    let externals = external_deltas(rows, &pairs, &held);
    let relations = relation_deltas(&effective, [&pairs, &reverse]);
    let packages = [0, 1].map(|i| used_packages(rows[i], sides[i], &effective[i]));
    let eligible = [0, 1].map(|i| {
        rows[i]
            .entities
            .iter()
            .map(|(_, row)| row.key.as_str())
            .chain(rows[i].externals.iter().map(|(_, row)| row.key.as_str()))
            .filter(|key| !held.contains(&(i, *key)))
            .collect()
    });
    let mut not_compared = Vec::new();
    if rows.iter().any(|rows| {
        rows.manifest
            .scopes
            .iter()
            .any(|scope| scope.layers.build == snapshot::LayerState::Present)
    }) {
        not_compared.push(Excluded::Build);
    }
    if rows.iter().any(|rows| {
        rows.files.iter().any(|(_, row)| row.test.is_some())
            || rows.entities.iter().any(|(_, row)| row.test.is_some())
    }) {
        not_compared.push(Excluded::Test);
    }
    ScopedFacts {
        pairs,
        eligible,
        coverage: coverage.decisions(),
        not_compared,
        entities,
        externals,
        relations,
        packages_added: packages[1].difference(&packages[0]).cloned().collect(),
        packages_removed: packages[0].difference(&packages[1]).cloned().collect(),
        effective,
    }
}

fn paired_inputs<'a>(
    rows: &CompositeRows<'a>,
    side: &ScopedSide<'a>,
) -> BTreeMap<ScopeIdentity<'a>, PairRows<'a>> {
    let mut grouped: BTreeMap<_, PairRows<'_>> = BTreeMap::new();
    for (_, file) in rows.files.iter() {
        if let Some(owner) = side.owner(file.scope.as_deref()) {
            grouped.entry(owner).or_default().files.push(file);
        }
    }
    for (_, entity) in rows.entities.iter() {
        if let Some(owner) = side.key_owner(&entity.key) {
            grouped.entry(owner).or_default().entities.push(entity);
        }
    }
    for (_, external) in rows.externals.iter() {
        if let Some(owner) = side.key_owner(&external.key) {
            grouped.entry(owner).or_default().externals.push(external);
        }
    }
    for paired in grouped.values_mut() {
        paired.scoped = rows.manifest.is_composite();
    }
    grouped
}

fn hold_pair<'a>(
    held: &mut Keys<'a>,
    partners: [&BTreeMap<&'a str, &'a str>; 2],
    i: usize,
    key: &'a str,
) {
    held.insert((i, key));
    if let Some(&other) = partners[i].get(key) {
        held.insert((1 - i, other));
    }
}

fn base_hold<'a>(
    rows: [&CompositeRows<'a>; 2],
    sides: [&ScopedSide<'a>; 2],
    partners: [&BTreeMap<&'a str, &'a str>; 2],
    coverage: &CoverageProjection<'a>,
) -> Keys<'a> {
    let mut held = BTreeSet::new();
    let mut dependents: BTreeMap<Key<'_>, Vec<Key<'_>>> = BTreeMap::new();
    for i in [0, 1] {
        for (_, entity) in rows[i].entities.iter() {
            let key = entity.key.as_str();
            if !coverage.entity(sides[i], entity, Layer::Base) {
                held.insert((i, key));
            }
            if let Some(parent) = entity.parent.as_deref() {
                dependents.entry((i, parent)).or_default().push((i, key));
            }
            if let Some(group) = entity.member_of.as_deref() {
                dependents.entry((i, group)).or_default().push((i, key));
                dependents.entry((i, key)).or_default().push((i, group));
            }
        }
        for (_, external) in rows[i].externals.iter() {
            if !sides[i]
                .key_owner(&external.key)
                .is_some_and(|owner| coverage.layer(owner, Layer::Base, std::iter::empty::<&str>()))
            {
                held.insert((i, external.key.as_str()));
            }
        }
    }
    let mut pending: VecDeque<_> = held.iter().copied().collect();
    while let Some((i, key)) = pending.pop_front() {
        let paired = partners[i].get(key).map(|&other| (1 - i, other));
        for entry in dependents
            .get(&(i, key))
            .into_iter()
            .flatten()
            .copied()
            .chain(paired)
        {
            if held.insert(entry) {
                pending.push_back(entry);
            }
        }
    }
    held
}

fn paired_layer_hold<'a>(
    rows: [&CompositeRows<'a>; 2],
    sides: [&ScopedSide<'a>; 2],
    partners: [&BTreeMap<&'a str, &'a str>; 2],
    coverage: &CoverageProjection<'a>,
    layer: Layer,
) -> Keys<'a> {
    let mut held = BTreeSet::new();
    for i in [0, 1] {
        for (_, entity) in rows[i].entities.iter() {
            if !coverage.entity(sides[i], entity, layer) {
                hold_pair(&mut held, partners, i, &entity.key);
            }
        }
    }
    held
}

fn outgoing_hold<'a>(
    scopes: &[BTreeMap<ScopeIdentity<'a>, PairRows<'a>>; 2],
    sides: [&ScopedSide<'a>; 2],
    partners: [&BTreeMap<&'a str, &'a str>; 2],
    coverage: &CoverageProjection<'a>,
) -> Keys<'a> {
    let mut held = BTreeSet::new();
    for i in [0, 1] {
        for (&owner, rows) in &scopes[i] {
            let paired = scopes[1 - i].get(&owner);
            let unlocalised = coverage.unlocalised_outgoing(owner, |file| {
                (rows.files.iter().any(|row| row.path == file)
                    && paired.is_some_and(|other| other.files.iter().any(|row| row.path == file)))
                    || rows.entities.iter().any(|entity| {
                        partners[i].contains_key(entity.key.as_str())
                            && declaration_files(entity).any(|path| path == file)
                    })
                    || paired.is_some_and(|other| {
                        other.entities.iter().any(|entity| {
                            partners[1 - i].contains_key(entity.key.as_str())
                                && declaration_files(entity).any(|path| path == file)
                        })
                    })
            });
            for entity in &rows.entities {
                if unlocalised || coverage.outgoing(sides[i], entity) {
                    hold_pair(&mut held, partners, i, &entity.key);
                    if let Some(group) = entity.member_of.as_deref() {
                        hold_pair(&mut held, partners, i, group);
                    }
                }
            }
        }
    }
    held
}

fn effective_relations<'a>(
    rows: &CompositeRows<'a>,
    side: &ScopedSide<'a>,
    i: usize,
    coverage: &CoverageProjection<'a>,
    held: &Keys<'a>,
    syntax: &Keys<'a>,
    outgoing: &Keys<'a>,
) -> EffectiveRelations<'a> {
    let mut observed = BTreeMap::new();
    for (_, row) in rows.relations.iter() {
        let from = (i, row.from.as_str());
        let to = (i, row.to.as_str());
        if held.contains(&from)
            || held.contains(&to)
            || !coverage.relation(side, row)
            || row.rel == Rel::Ref && outgoing.contains(&from)
        {
            continue;
        }
        for kind in relation_kinds(row, syntax.contains(&from)) {
            let identity = (from.1, to.1, kind);
            if matches!(row.rel, Rel::Ref | Rel::ImplSelfType | Rel::ImplTrait) {
                observed.insert(identity, 1);
            } else {
                *observed.entry(identity).or_default() += 1;
            }
        }
    }
    observed
}

/// Reduces admitted relation evidence to the identities used on the diff wire.
#[must_use]
pub fn relation_kinds(row: &GraphRelation, without_syntax: bool) -> Vec<RelationKind> {
    match row.rel {
        Rel::Ref => {
            let mut roles = row.roles.clone().unwrap_or_default();
            if !without_syntax {
                return vec![RelationKind::Ref { roles }];
            }
            roles.retain(|role| *role != RefRole::Render);
            if let Some(imports) = &row.syntax_import_sites {
                let base = RelationKind::Ref {
                    roles: roles
                        .iter()
                        .copied()
                        .filter(|role| *role != RefRole::Import)
                        .collect(),
                };
                if row
                    .sites
                    .as_ref()
                    .is_some_and(|sites| sites.len() == imports.len())
                {
                    return vec![base];
                }
                return vec![base, RelationKind::Ref { roles }];
            }
            vec![RelationKind::Ref { roles }]
        }
        Rel::Call => row
            .mechanism
            .zip(row.resolution)
            .into_iter()
            .map(|(mechanism, resolution)| RelationKind::Call {
                mechanism,
                resolution,
                src: row.src.clone(),
            })
            .collect(),
        Rel::Implements => vec![RelationKind::Implements],
        Rel::ImplSelfType => vec![RelationKind::ImplSelfType],
        Rel::ImplTrait => vec![RelationKind::ImplTrait],
        Rel::Unknown => Vec::new(),
    }
}

fn entity_deltas(
    snapshots: [&CompositeRows<'_>; 2],
    pairs: &BTreeMap<&str, &str>,
    held: &Keys<'_>,
    syntax_held: &Keys<'_>,
) -> Vec<EntityRow> {
    let [old, mut new] = [0, 1].map(|i| {
        snapshots[i]
            .entities
            .iter()
            .filter(|(_, row)| !held.contains(&(i, row.key.as_str())))
            .map(|(_, row)| (row.key.as_str(), row))
            .collect::<BTreeMap<_, _>>()
    });
    let [old_syntax, new_syntax] = snapshots.map(|snapshot| {
        snapshot
            .syntax
            .iter()
            .map(|(_, row)| (row.key.as_str(), row))
            .collect::<BTreeMap<_, _>>()
    });
    let mut deltas = Vec::new();
    for (key, entity) in old {
        let Some(other) = pairs.get(key).and_then(|new_key| new.remove(new_key)) else {
            deltas.push(EntityRow::Removed {
                old: key.to_owned(),
                description: describe(entity),
            });
            continue;
        };
        let new_key = other.key.as_str();
        let compare_syntax = !syntax_held.contains(&(0, key));
        let syntax = compare_syntax
            .then(|| {
                old_syntax
                    .get(key)
                    .copied()
                    .zip(new_syntax.get(new_key).copied())
            })
            .flatten();
        let adapter_body = [&entity.def, &other.def].into_iter().any(|def| {
            def.as_ref()
                .and_then(|def| def.body_src.as_deref())
                .is_some_and(|src| src.starts_with("adapter:"))
        });
        let changes = properties(
            entity,
            other,
            syntax,
            pairs,
            compare_syntax || !adapter_body,
        );
        if changes != Properties::default() {
            deltas.push(EntityRow::Changed {
                old: key.to_owned(),
                new: new_key.to_owned(),
                properties: Box::new(changes),
            });
        } else if key != new_key {
            deltas.push(EntityRow::Rekeyed {
                old: key.to_owned(),
                new: new_key.to_owned(),
            });
        }
    }
    deltas.extend(new.into_iter().map(|(key, row)| EntityRow::Added {
        new: key.to_owned(),
        description: describe(row),
    }));
    deltas
}

fn external_package(external: &snapshot::ExternalRow) -> String {
    format!(
        "{}:{}",
        escape_component(&external.package.manager),
        escape_component(&external.package.name)
    )
}

fn external_deltas(
    snapshots: [&CompositeRows<'_>; 2],
    pairs: &BTreeMap<&str, &str>,
    held: &Keys<'_>,
) -> Vec<ExternalRow> {
    let [old, mut new] = [0, 1].map(|i| {
        snapshots[i]
            .externals
            .iter()
            .filter(|(_, row)| !held.contains(&(i, row.key.as_str())))
            .map(|(_, row)| (row.key.as_str(), row))
            .collect::<BTreeMap<_, _>>()
    });
    let mut deltas = Vec::new();
    for (key, external) in old {
        match pairs.get(key).and_then(|new_key| new.remove(new_key)) {
            None => deltas.push(ExternalRow::Removed {
                old: key.to_owned(),
                package: external_package(external),
            }),
            Some(other) if other.key != key => deltas.push(ExternalRow::Rekeyed {
                old: key.to_owned(),
                new: other.key.clone(),
            }),
            Some(_) => {}
        }
    }
    deltas.extend(new.into_iter().map(|(key, row)| ExternalRow::Added {
        new: key.to_owned(),
        package: external_package(row),
    }));
    deltas
}

fn used_packages(
    rows: &CompositeRows<'_>,
    side: &ScopedSide<'_>,
    effective: &EffectiveRelations<'_>,
) -> BTreeSet<String> {
    let externals: BTreeMap<_, _> = rows
        .externals
        .iter()
        .map(|(_, row)| (row.key.as_str(), row))
        .collect();
    effective
        .keys()
        .filter_map(|(_, to, _)| {
            let external = externals.get(to)?;
            let owner = side.key_owner(to)?;
            let scope = snapshot::scope_id(owner.path, owner.adapter.unwrap_or("$scip"));
            Some(snapshot::scoped_key(&scope, &external_package(external)))
        })
        .collect()
}

/// Returns the complete canonical relation delta of two observed identity tables.
#[must_use]
pub fn relation_deltas(
    effective: &[EffectiveRelations<'_>; 2],
    pairs: [&BTreeMap<&str, &str>; 2],
) -> Vec<RelationRow> {
    let observed = [0, 1].map(|i| {
        let endpoint = |key: &str| {
            let partner = pairs[i].get(key).copied().map(str::to_owned);
            let actual = Some(key.to_owned());
            if i == 0 {
                Sides {
                    old: actual,
                    new: partner,
                }
            } else {
                Sides {
                    old: partner,
                    new: actual,
                }
            }
        };
        effective[i]
            .keys()
            .map(|(from, to, kind)| (endpoint(from), endpoint(to), kind.clone()))
            .collect::<BTreeSet<_>>()
    });
    let mut deltas = Vec::new();
    for (i, change) in [(0, Change::Removed), (1, Change::Added)] {
        deltas.extend(
            observed[i]
                .difference(&observed[1 - i])
                .map(|(from, to, kind)| {
                    let unpaired =
                        |sides: &Sides<String>| sides.old.is_none() || sides.new.is_none();
                    let endpoint = match (unpaired(from), unpaired(to)) {
                        (true, true) => Some(Endpoint::Both),
                        (true, false) => Some(Endpoint::From),
                        (false, true) => Some(Endpoint::To),
                        (false, false) => None,
                    };
                    RelationRow {
                        change,
                        from: from.clone(),
                        to: to.clone(),
                        kind: kind.clone(),
                        endpoint,
                    }
                }),
        );
    }
    deltas
}
