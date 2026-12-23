//! Pair rows only when the snapshots establish one partner.
use crate::identity::{Parsed, Symbol, parse};
use crate::snapshot::{EntityRow, ExternalRow, FileRow, split_scoped_key};

type SymbolIndex<'a> = BTreeMap<&'a str, Symbol<'a>>;

/// Graph rows already confined to one paired producer's scope.
#[derive(Debug, Default)]
pub struct PairRows<'a> {
    pub files: Vec<&'a FileRow>,
    pub entities: Vec<&'a EntityRow>,
    pub externals: Vec<&'a ExternalRow>,
    pub scoped: bool,
}

impl<'a> PairRows<'a> {
    fn symbols(&self) -> SymbolIndex<'a> {
        let mut parsed = BTreeMap::new();
        let raws = self
            .entities
            .iter()
            .filter_map(|entity| entity.symbol.as_deref())
            .chain(
                self.externals
                    .iter()
                    .map(|external| external.symbol.as_str()),
            );
        for raw in raws {
            if !parsed.contains_key(raw)
                && let Ok(Parsed::Global(symbol)) = parse(raw)
            {
                parsed.insert(raw, symbol);
            }
        }
        parsed
    }

    fn local<'key>(&self, key: &'key str) -> Option<&'key str> {
        if self.scoped {
            split_scoped_key(key).map(|(_, local)| local)
        } else {
            Some(key)
        }
    }
}
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Variant {
    Definition,
    Virtual,
    Group,
    External,
}

type Rows<'a> = Vec<(&'a str, Variant)>;
type Identity = (String, String, Variant);

#[derive(Default)]
struct Symbols<'a> {
    exact: BTreeMap<&'a str, Rows<'a>>,
    versions: BTreeMap<(String, String), BTreeSet<String>>,
}

impl<'a> Symbols<'a> {
    fn of(snapshot: &PairRows<'a>, parsed: &SymbolIndex) -> Self {
        let mut index = Self::default();
        let entities = snapshot.entities.iter().filter_map(|entity| {
            Some((
                entity.symbol.as_deref()?,
                entity.key.as_str(),
                if entity.group {
                    Variant::Group
                } else if entity.r#virtual {
                    Variant::Virtual
                } else {
                    Variant::Definition
                },
                entity.member_of.is_some(),
            ))
        });
        for (raw, key, variant, member) in
            entities.chain(snapshot.externals.iter().map(|external| {
                (
                    external.symbol.as_str(),
                    external.key.as_str(),
                    Variant::External,
                    false,
                )
            }))
        {
            let Some(parts) = parsed.get(raw) else {
                continue;
            };
            index
                .versions
                .entry((parts.manager.clone(), parts.package.clone()))
                .or_default()
                .insert(parts.version.clone());
            if !member {
                index.exact.entry(raw).or_default().push((key, variant));
            }
        }
        index
    }

    fn moved(&self, other: &Self, parsed: &SymbolIndex) -> BTreeMap<Identity, Vec<&'a str>> {
        let mut buckets = BTreeMap::<_, Vec<_>>::new();
        for (&raw, rows) in &self.exact {
            if other.exact.contains_key(raw) {
                continue;
            }
            let Some(parts) = parsed.get(raw) else {
                continue;
            };
            if ![self, other].iter().all(|index| {
                index
                    .versions
                    .get(&(parts.manager.clone(), parts.package.clone()))
                    .is_some_and(|versions| versions.len() == 1)
            }) {
                continue;
            }
            for &(key, variant) in rows {
                buckets
                    .entry((parts.scheme.clone(), parts.base_key(), variant))
                    .or_default()
                    .push(key);
            }
        }
        buckets
    }
}

/// Derives unique endpoint partners from the two admitted inputs of one scope.
pub fn pairs<'snapshot>(
    old_snapshot: &PairRows<'snapshot>,
    new_snapshot: &PairRows<'snapshot>,
) -> BTreeMap<&'snapshot str, &'snapshot str> {
    let (old_index, new_index) = (old_snapshot.symbols(), new_snapshot.symbols());
    let (old_symbols, new_symbols) = (
        Symbols::of(old_snapshot, &old_index),
        Symbols::of(new_snapshot, &new_index),
    );
    let mut pairs = BTreeMap::new();
    for (raw, left) in &old_symbols.exact {
        if let ([(old_key, variant)], Some([(new_key, other_variant)])) = (
            left.as_slice(),
            new_symbols.exact.get(raw).map(Vec::as_slice),
        ) && variant == other_variant
        {
            pairs.insert(*old_key, *new_key);
        }
    }
    let right = new_symbols.moved(&old_symbols, &new_index);
    for (identity, left) in old_symbols.moved(&new_symbols, &old_index) {
        if let ([old_key], Some([new_key])) =
            (left.as_slice(), right.get(&identity).map(Vec::as_slice))
        {
            pairs.insert(*old_key, *new_key);
        }
    }
    let files = |snapshot: &PairRows<'snapshot>| {
        snapshot
            .files
            .iter()
            .map(|file| (file.path.as_str(), file.sha256.as_str()))
            .collect::<BTreeMap<_, _>>()
    };
    let (old_files, new_files) = (files(old_snapshot), files(new_snapshot));
    let unchanged: BTreeSet<_> = old_files
        .iter()
        .filter(|(path, sha)| {
            new_files
                .get(**path)
                .is_some_and(|digest| sha.eq_ignore_ascii_case(digest))
        })
        .map(|(&path, _)| path)
        .collect();
    let member_buckets = |snapshot: &PairRows<'snapshot>, old_side: bool| {
        let mut buckets = BTreeMap::<_, Vec<_>>::new();
        for entity in &snapshot.entities {
            if let (Some(group), Some(def)) = (entity.member_of.as_deref(), entity.def.as_ref()) {
                let paired_group = if old_side {
                    pairs.get(group).copied()
                } else {
                    Some(group)
                };
                if let Some(paired_group) = paired_group {
                    buckets
                        .entry((
                            paired_group,
                            def.file.as_str(),
                            entity.kind.as_deref(),
                            // An edit moves ranges, so in a changed file they tell nothing.
                            unchanged.contains(def.file.as_str()).then_some(def.name.0),
                        ))
                        .or_default()
                        .push(entity.key.as_str());
                }
            }
        }
        buckets
    };
    let right = member_buckets(new_snapshot, false);
    for (id, left) in member_buckets(old_snapshot, true) {
        if let ([old_key], Some([new_key])) = (left.as_slice(), right.get(&id).map(Vec::as_slice)) {
            pairs.insert(*old_key, *new_key);
        }
    }
    let entities = |snapshot: &PairRows<'snapshot>| {
        snapshot
            .entities
            .iter()
            .copied()
            .map(|entity| (entity.key.as_str(), entity))
            .collect::<BTreeMap<_, _>>()
    };
    let (old, new) = (entities(old_snapshot), entities(new_snapshot));
    let mut work: Vec<_> = pairs
        .iter()
        .map(|(&old_key, &new_key)| (old_key, new_key))
        .collect();
    while let Some((old_key, new_key)) = work.pop() {
        if let (Some(parent), Some(other)) = (
            old.get(old_key).and_then(|entity| entity.parent.as_deref()),
            new.get(new_key).and_then(|entity| entity.parent.as_deref()),
        ) && old_snapshot.local(parent) == new_snapshot.local(other)
            && !pairs.contains_key(parent)
            && [old.get(parent), new.get(other)]
                .iter()
                .all(|row| row.is_some_and(|entity| entity.r#virtual && entity.symbol.is_none()))
        {
            pairs.insert(parent, other);
            work.push((parent, other));
        }
    }
    pairs
}
