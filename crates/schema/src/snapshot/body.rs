use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use super::{EntityRow, Role};
use crate::position::Range;

/// The body of an entity and what decides whether it owns references.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntityBody<'a> {
    /// The body's extent.
    pub range: Range,
    /// The entity's key.
    pub key: &'a str,
    /// The key of the entity's parent.
    pub parent: Option<&'a str>,
    /// Whether the entity's role is [`Role::Container`].
    pub container: bool,
}

impl<'a> EntityBody<'a> {
    /// The bodies of an entity, one for each of its sites that has one, with their files.
    pub fn of(entity: &'a EntityRow) -> impl Iterator<Item = (&'a str, Self)> {
        entity.sites().filter_map(|site| {
            let body = Self {
                range: site.body?,
                key: &entity.key,
                parent: entity.parent.as_deref(),
                container: entity.role == Some(Role::Container),
            };
            Some((site.file.as_str(), body))
        })
    }

    fn is_container_of(&self, other: &Self) -> bool {
        self.container && other.parent == Some(self.key)
    }
}

/// The bodies of one file that own references, and each set of entities whose bodies overlap
/// without nesting and therefore own none.
///
/// A container and its direct child that alone share an extent count as nested when every other
/// body lies inside it, as in a file that is one declaration. The child owns what no inner body
/// does, so the container's body is not given. Inside a further body the two are reported: a
/// macro can give both the extent of its call, and that body owns the reference to the macro.
#[must_use]
pub fn owning_bodies<'a>(
    bodies: &[EntityBody<'a>],
) -> (Vec<(Range, &'a str)>, BTreeSet<BTreeSet<&'a str>>) {
    let mut sharing: BTreeMap<Range, BTreeMap<&str, &EntityBody<'_>>> = BTreeMap::new();
    let mut overlaps = BTreeSet::new();
    for (i, a) in bodies.iter().enumerate() {
        for b in &bodies[i + 1..] {
            if a.key == b.key {
                continue;
            }
            if a.range == b.range {
                let entities = sharing.entry(a.range).or_default();
                entities.extend([(a.key, a), (b.key, b)]);
            } else if a.range.overlaps_without_nesting(b.range) {
                overlaps.insert(BTreeSet::from([a.key, b.key]));
            }
        }
    }
    let mut left_out: BTreeSet<_> = overlaps.iter().flatten().copied().collect();
    for (extent, entities) in sharing {
        let container = match entities.values().collect::<Vec<_>>()[..] {
            _ if !bodies.iter().all(|body| extent.contains(body.range)) => None,
            [a, b] if a.is_container_of(b) => Some(a.key),
            [a, b] if b.is_container_of(a) => Some(b.key),
            _ => None,
        };
        if let Some(container) = container {
            left_out.insert(container);
        } else {
            let keys: BTreeSet<_> = entities.into_keys().collect();
            left_out.extend(&keys);
            overlaps.insert(keys);
        }
    }
    let owning = bodies
        .iter()
        .filter(|body| !left_out.contains(body.key))
        .map(|body| (body.range, body.key))
        .collect();
    (owning, overlaps)
}

/// Owner of an occurrence among the bodies in its file that [`owning_bodies`] gives.
#[must_use]
pub fn innermost_body<'a>(bodies: &[(Range, &'a str)], site: Range) -> Option<&'a str> {
    bodies
        .iter()
        .filter(|(body, _)| body.contains(site))
        .max_by_key(|(body, _)| (body.start(), Reverse(body.end())))
        .map(|&(_, key)| key)
}
