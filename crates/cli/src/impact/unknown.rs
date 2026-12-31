//! Where a snapshot can lack a use of a definition.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use gosanja_core::validate::ReadSnapshot;
use gosanja_schema::snapshot::{GapKind, GapRow, Layer, LayerState, Scope};

use crate::input::Sources;

/// A file and a line of it, counted from zero.
pub(super) type Place<'a> = (&'a str, u32);

/// Places with the name of a definition that no recorded definition or use explains.
#[derive(Default)]
pub(super) struct Words<'a> {
    /// In text that the adapter could not read, such as the arguments of a macro.
    pub(super) unread: BTreeSet<Place<'a>>,
    /// Elsewhere: comments, strings and local names, which a snapshot does not record.
    pub(super) other: BTreeSet<Place<'a>>,
}

impl<'a> Words<'a> {
    pub(super) fn new(
        snapshot: &'a ReadSnapshot,
        sources: &Sources,
        names: &BTreeSet<&str>,
    ) -> Self {
        let mut words: HashMap<&str, HashSet<(u32, u32)>> = HashMap::new();
        for (_, file) in &snapshot.files {
            let text = sources.get(&file.path).map(Vec::as_slice);
            let text = String::from_utf8_lossy(text.unwrap_or_default());
            let places: HashSet<_> = names
                .iter()
                .flat_map(|name| occurrences(&text, name))
                .collect();
            if !places.is_empty() {
                words.insert(&file.path, places);
            }
        }
        // A recorded range can start at the quote before a name.
        let mut explained = |file: &str, line, column| {
            if let Some(places) = words.get_mut(file) {
                places.remove(&(line, column));
                places.remove(&(line, column.saturating_add(1)));
            }
        };
        for (_, entity) in &snapshot.entities {
            for site in entity.sites() {
                let (line, column) = site.name.start();
                explained(&site.file, line, column);
            }
        }
        for (_, relation) in &snapshot.relations {
            for site in relation.sites.iter().flatten() {
                let (line, column) = site.range().start();
                explained(site.file(), line, column);
            }
        }
        let mut unread: HashMap<&str, Vec<_>> = HashMap::new();
        for (_, gap) in &snapshot.gaps {
            if let (GapKind::OpaqueRegion, Some(file), Some(range)) =
                (gap.gap, gap.file.as_deref(), gap.range)
            {
                unread.entry(file).or_default().push(range);
            }
        }
        let mut found = Self::default();
        for (file, places) in words {
            let regions = unread.get(file).map(Vec::as_slice).unwrap_or_default();
            for place in places {
                let inside = regions
                    .iter()
                    .any(|range| range.start() <= place && place < range.end());
                let kind = if inside {
                    &mut found.unread
                } else {
                    &mut found.other
                };
                kind.insert((file, place.0));
            }
        }
        // A line is named once, by the stronger reason.
        found.other.retain(|place| !found.unread.contains(place));
        found
    }
}

/// The lines and byte columns where `name` stands as a whole word.
fn occurrences(text: &str, name: &str) -> Vec<(u32, u32)> {
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    if name.is_empty() || name.contains(char::is_whitespace) {
        return Vec::new();
    }
    let mut found = Vec::new();
    for (line, text) in (0..).zip(text.split('\n')) {
        for (column, _) in text.match_indices(name) {
            let before = text[..column].chars().next_back();
            let after = text[column + name.len()..].chars().next();
            if !before.is_some_and(word) && !after.is_some_and(word) {
                found.push((line, u32::try_from(column).unwrap_or(u32::MAX)));
            }
        }
    }
    found
}

/// Facts that the snapshot as a whole says it lacks and that could be uses or test code.
pub(super) fn lost(snapshot: &ReadSnapshot) -> Vec<String> {
    let mut lines = Vec::new();
    let mut builds = BTreeSet::new();
    let mut regions = BTreeSet::new();
    let mut unread = BTreeSet::new();
    let mut partial = BTreeSet::new();
    let mut reported: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut counts: BTreeMap<&str, u128> = BTreeMap::new();
    for (_, gap) in &snapshot.gaps {
        let file = gap.file.as_deref();
        if of_another_build(gap) {
            let files = if gap.range.is_some() {
                &mut regions
            } else {
                &mut builds
            };
            files.extend(file);
        } else if gap.loses_base_facts() {
            unread.insert(file.unwrap_or("a file that it does not name"));
        } else {
            let what = match gap.gap {
                GapKind::SkippedFile if matches!(gap.layer, Some(Layer::Syntax | Layer::Build)) => {
                    partial.extend(file);
                    continue;
                }
                GapKind::LayerDiagnostic => {
                    let codes = reported.entry(gap.scope.as_deref().unwrap_or("."));
                    codes.or_default().extend(gap.code.as_deref());
                    continue;
                }
                GapKind::UnresolvedModule => "Imports whose module was not found",
                GapKind::UnattributedReferences => "References that belong to no definition",
                GapKind::AmbiguousScopeReference => "References to a name of several scopes",
                _ => continue,
            };
            *counts.entry(what).or_default() += u128::from(gap.count.unwrap_or(1));
        }
    }
    if !builds.is_empty() {
        lines.push(format!(
            "The snapshot leaves out {}, for another build.",
            some(&builds)
        ));
    }
    if !regions.is_empty() {
        lines.push(format!(
            "The snapshot leaves out parts of {}, for another build.",
            some(&regions)
        ));
    }
    if !unread.is_empty() {
        lines.push(format!(
            "The snapshot could not read {} in full.",
            some(&unread)
        ));
    }
    if !partial.is_empty() {
        lines.push(format!(
            "Syntax or build facts are incomplete in {}. Uses and test code there can be missing.",
            some(&partial)
        ));
    }
    let scopes = snapshot
        .manifest
        .as_ref()
        .map_or(&[][..], |manifest| &manifest.scopes);
    for (scope, codes) in reported {
        let codes = codes.into_iter().collect::<Vec<_>>().join(", ");
        lines.push(if scopes.len() > 1 {
            format!("The adapter reported for the scope {scope}: {codes}")
        } else {
            format!("The adapter reported: {codes}")
        });
    }
    lines.extend(
        counts
            .iter()
            .map(|(what, count)| format!("{what}: {count}")),
    );
    if snapshot.skipped > 0 {
        lines.push(format!(
            "Rows of a newer version, which were skipped: {}",
            snapshot.skipped
        ));
    }
    lines.extend(scopes.iter().filter_map(|scope| lacks(scope, scopes.len())));
    lines
}

/// What the state of a scope's layers leaves unknown, in a snapshot of `scopes` scopes.
fn lacks(scope: &Scope, scopes: usize) -> Option<String> {
    let (identity, layers) = (scope.identity(), scope.layers);
    if layers.base != LayerState::Present {
        return Some(format!("The scope {identity} was not indexed."));
    }
    // Both layers here mark test code.
    let absent: Vec<_> = [("build", layers.build), ("syntax", layers.syntax)]
        .into_iter()
        .filter(|(_, state)| *state != LayerState::Present)
        .map(|(name, _)| name)
        .collect();
    let absent = match absent[..] {
        [] => return None,
        ref absent => absent.join(" and no "),
    };
    Some(if scopes > 1 {
        format!("The scope {identity} has no {absent} layer, so not all of its test code is known.")
    } else {
        format!("The snapshot has no {absent} layer, so not all test code is known.")
    })
}

/// The only file, or how many there are and the first.
fn some(files: &BTreeSet<&str>) -> String {
    match files.len() {
        1 => files.iter().copied().collect(),
        count => format!("{count} files, such as {}", files.first().unwrap_or(&"")),
    }
}

fn of_another_build(gap: &GapRow) -> bool {
    gap.gap == GapKind::SkippedFile
        && gap.layer == Some(Layer::Base)
        && gap.code.as_deref() == Some("build-constraint")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope(id: &str, base: &str, syntax: &str, build: &str) -> Scope {
        serde_json::from_value(serde_json::json!({
            "id": id, "path": ".", "indexers": [], "builds": [],
            "layers": {"base": base, "syntax": syntax, "calls": "absent", "build": build},
        }))
        .expect("a scope")
    }

    #[test]
    fn a_name_is_found_as_a_whole_word_with_any_character_in_it() {
        let found = |name| occurrences("a[\"to-do\"] = todo; to-dos\n$to-do to-do", name);
        assert_eq!(found("to-do"), [(0, 3), (1, 7)]);
        assert_eq!(found("todo"), [(0, 13)]);
        assert_eq!(found(""), []);
    }

    #[test]
    fn only_the_scope_that_lacks_a_layer_is_said_to_lack_it() {
        let said = |scope: &Scope| lacks(scope, 2).unwrap_or_default();
        assert_eq!(said(&scope("rust@.", "present", "present", "present")), "");
        assert_eq!(
            said(&scope("go@api", "present", "present", "failed")),
            "The scope go@api has no build layer, so not all of its test code is known."
        );
        assert_eq!(
            said(&scope("go@api", "present", "not-requested", "absent")),
            "The scope go@api has no build and no syntax layer, so not all of its test code is known."
        );
        assert_eq!(
            said(&scope("typescript@web", "failed", "failed", "failed")),
            "The scope typescript@web was not indexed."
        );
    }
}
