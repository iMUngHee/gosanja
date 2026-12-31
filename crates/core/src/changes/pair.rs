//! Pair identities from the two ordinary single-scope inputs.

use std::collections::BTreeMap;

use gosanja_schema::diff::pairing::{self, PairRows};

use crate::validate::ReadSnapshot;

pub(super) fn pairs<'a>(
    old: &'a ReadSnapshot,
    new: &'a ReadSnapshot,
) -> BTreeMap<&'a str, &'a str> {
    let rows = |snapshot: &'a ReadSnapshot| PairRows {
        files: snapshot.files.iter().map(|(_, row)| row).collect(),
        entities: snapshot.entities.iter().map(|(_, row)| row).collect(),
        externals: snapshot.externals.iter().map(|(_, row)| row).collect(),
        scoped: false,
    };
    pairing::pairs(&rows(old), &rows(new))
}
