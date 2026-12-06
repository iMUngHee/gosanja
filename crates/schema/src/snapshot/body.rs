use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use crate::position::Range;

/// Groups of entities whose bodies in one file overlap without strict nesting.
#[must_use]
pub fn overlapping_bodies<'a>(bodies: &[(Range, &'a str)]) -> BTreeSet<BTreeSet<&'a str>> {
    let mut sharing: BTreeMap<Range, BTreeSet<_>> = BTreeMap::new();
    let mut sets = BTreeSet::new();
    for (i, &(a, ka)) in bodies.iter().enumerate() {
        for &(b, kb) in &bodies[i + 1..] {
            if ka == kb {
                continue;
            }
            if a == b {
                sharing.entry(a).or_default().extend([ka, kb]);
            } else if a.overlaps_without_nesting(b) {
                sets.insert(BTreeSet::from([ka, kb]));
            }
        }
    }
    sets.extend(sharing.into_values());
    sets
}

/// Owner of an occurrence among the already eligible bodies in its file.
#[must_use]
pub fn innermost_body<'a>(bodies: &[(Range, &'a str)], site: Range) -> Option<&'a str> {
    bodies
        .iter()
        .filter(|(body, _)| body.contains(site))
        .max_by_key(|(body, _)| (body.start(), Reverse(body.end())))
        .map(|&(_, key)| key)
}
