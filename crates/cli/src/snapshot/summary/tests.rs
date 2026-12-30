use std::path::Path;

use gosanja_core::diff::compare_snapshots;
use gosanja_core::validate::ReadSnapshot;
use gosanja_schema::snapshot::{EntityTest, FileTest, GapKind, GapRow, Layer, LayerState, Rel};

use super::*;

/// Two copies of the TypeScript fixture, for a case to change one of them.
fn copies() -> Compared {
    compared("ts-flow/expected", "ts-flow/expected")
}

fn compared(old: &str, new: &str) -> Compared {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    compare_snapshots(&fixtures.join(old), &fixtures.join(new)).expect("comparable")
}

/// Drops the references of one file to targets in another that `drop` picks.
fn forget(snapshot: &mut ReadSnapshot, from: &str, to: &str, drop: impl Fn(&str) -> bool) {
    let [from, to] = [from, to].map(|file| format!("/`{file}`/"));
    snapshot.relations.retain(|(_, row)| {
        row.rel != Rel::Ref || !row.from.contains(&from) || !row.to.contains(&to) || !drop(&row.to)
    });
}

/// The part of the summary that starts with the last `title`, without the count after it.
fn section(compared: &Compared, title: &str) -> String {
    let text = Summary(compared).to_string();
    let title = format!("\n{title}: ");
    let (_, rest) = text
        .rsplit_once(&title)
        .unwrap_or_else(|| panic!("no {title:?} in:\n{text}"));
    let section = rest.split("\n\n").next().expect("a section");
    section.trim_end().to_owned()
}

const OVERLOADED: &str = "`shapes.ts`/tally().";

#[test]
fn a_name_with_several_definitions_in_one_file_gives_a_dependency_on_it() {
    let mut compared = copies();
    forget(&mut compared.old, "flow.ts", "shapes.ts", |to| {
        !to.ends_with(OVERLOADED)
    });
    assert_eq!(section(&compared, "file dependencies added"), "0");
    forget(&mut compared.old, "flow.ts", "shapes.ts", |_| true);
    assert_eq!(
        section(&compared, "file dependencies added"),
        "1\n  src/shapes.ts\n    src/flow.ts:5"
    );
}

#[test]
fn a_name_with_definitions_in_several_files_settles_none_of_them() {
    let mut compared = copies();
    forget(&mut compared.old, "flow.ts", "shapes.ts", |to| {
        !to.ends_with(OVERLOADED)
    });
    let member = compared
        .old
        .entities
        .iter_mut()
        .map(|(_, entity)| entity)
        .find(|entity| entity.key.ends_with("tally().~3"))
        .expect("a member");
    member.def.as_mut().expect("a definition").file = "src/commonjs.cjs".to_owned();
    assert_eq!(section(&compared, "file dependencies added"), "0");
    assert_eq!(
        section(&compared, "file dependencies possibly added"),
        "1\n  src/shapes.ts\n    \
         src/flow.ts:5 (old snapshot has several definitions of the name)"
    );
}

#[test]
fn a_dependency_counts_as_tests_only_where_no_other_reference_is_missing() {
    let mut compared = copies();
    forget(&mut compared.old, "view.tsx", "flow.ts", |_| true);
    for (_, entity) in &mut compared.new.entities {
        if entity.key.contains("/`view.tsx`/") {
            entity.test = Some(EntityTest::Attribute);
        }
    }
    let listed = "1\n  src/flow.ts\n    src/view.tsx:1";
    assert_eq!(section(&compared, "file dependencies added"), "0");
    assert_eq!(
        section(&compared, "file dependencies added, tests only"),
        listed
    );
    let mut gap = GapRow::new(GapKind::UnattributedReferences, "core:reference-in-body");
    gap.file = Some("src/view.tsx".to_owned());
    compared.new.gaps.push((1, gap));
    assert_eq!(
        section(&compared, "file dependencies added"),
        format!("{listed} (seen in tests only)")
    );
}

#[test]
fn a_file_that_one_snapshot_could_not_read_is_not_a_new_file() {
    let mut compared = copies();
    forget(&mut compared.old, "view.tsx", "flow.ts", |_| true);
    let path = "src/view.tsx";
    compared.old.files.retain(|(_, file)| file.path != path);
    assert!(
        Summary(&compared)
            .to_string()
            .starts_with("files: 1 added, 0 removed\n")
    );
    let added = "2\n  src/flow.ts\n    src/view.tsx:1 (new file)\n  \
                 src/view.tsx (new file)\n    src/widget.jsx:1";
    assert_eq!(section(&compared, "file dependencies added"), added);
    // What another file lost cannot be a dependency on a file that was not there.
    let mut gap = GapRow::new(GapKind::SourceUnavailable, "scip:scip-typescript");
    gap.file = Some("src/widget.jsx".to_owned());
    compared.old.gaps.push((1, gap));
    assert_eq!(section(&compared, "file dependencies added"), added);
    compared.old.gaps.last_mut().expect("the gap").1.file = Some(path.to_owned());
    assert!(
        Summary(&compared)
            .to_string()
            .starts_with("files: 0 added, 0 removed, 1 possibly added, 0 possibly removed\n")
    );
    assert_eq!(
        section(&compared, "file dependencies possibly added"),
        "2\n  src/flow.ts\n    src/view.tsx:1 (old snapshot lacks facts of src/view.tsx)\n  \
         src/view.tsx\n    src/widget.jsx:1 (old snapshot lacks facts of src/view.tsx)"
    );
}

#[test]
fn a_reference_to_a_name_of_several_scopes_settles_nothing() {
    let mut compared = copies();
    forget(&mut compared.old, "view.tsx", "flow.ts", |_| true);
    let mut gap = GapRow::new(GapKind::AmbiguousScopeReference, "core:scope");
    gap.file = Some("src/view.tsx".to_owned());
    compared.old.gaps.push((1, gap));
    let text = Summary(&compared).to_string();
    assert!(
        text.contains("one definition file, not listed: 1 -> 0\n"),
        "{text}"
    );
    assert_eq!(
        section(&compared, "file dependencies possibly added"),
        "1\n  src/flow.ts\n    \
         src/view.tsx:1 (old snapshot has a reference to a name of several scopes here)"
    );
}

#[test]
fn lost_rows_that_name_only_a_scope_hold_every_file_of_it() {
    let mut compared = copies();
    forget(&mut compared.old, "flow.ts", "legacy.js", |_| true);
    let mut gap = GapRow::new(GapKind::UnknownValue, "adapter:typescript/build");
    gap.layer = Some(Layer::Unknown);
    for scope in [None, Some(".".to_owned())] {
        gap.scope = scope;
        compared.old.gaps.push((1, gap.clone()));
        assert_eq!(section(&compared, "file dependencies added"), "0");
        assert_eq!(
            section(&compared, "file dependencies possibly added"),
            "1\n  src/legacy.js\n    \
             src/flow.ts:4 (old snapshot lacks facts of src/flow.ts, src/legacy.js)"
        );
        compared.old.gaps.pop();
    }
}

#[test]
fn a_file_that_both_read_is_compared_under_another_adapter_name() {
    let mut compared = copies();
    forget(&mut compared.old, "view.tsx", "flow.ts", |_| true);
    let manifest = compared.old.manifest.as_mut().expect("a manifest");
    manifest.scopes[0].adapter = None;
    let added = "1\n  src/flow.ts\n    src/view.tsx:1";
    assert_eq!(section(&compared, "file dependencies added"), added);

    // A file that only the new one has may be missing from a scope that the old one never read.
    let path = "src/view.tsx";
    compared.old.files.retain(|(_, file)| file.path != path);
    assert!(
        section(&compared, "file dependencies possibly added")
            .contains("(old snapshot lacks facts of src/view.tsx)")
    );
}

#[test]
fn tests_are_told_apart_only_where_both_snapshots_can_mark_the_shared_files() {
    let mut compared = copies();
    let title = "tests are not told apart";
    assert!(!Summary(&compared).to_string().contains(title));
    let manifest = compared.old.manifest.as_mut().expect("a manifest");
    manifest.scopes[0].layers.build = LayerState::Absent;
    manifest.scopes[0].adapter = None;
    for (_, file) in &mut compared.old.files {
        file.test = None;
    }
    let text = Summary(&compared).to_string();
    assert!(text.contains(title), "{text}");
    assert!(!text.contains("tests only"), "{text}");
    compared.old.files.clear();
    assert!(!Summary(&compared).to_string().contains(title));
}

#[test]
fn a_withheld_test_mark_is_compared_by_its_code() {
    let mut compared = copies();
    let path = "src/view.tsx";
    for (_, file) in &mut compared.old.files {
        if file.path == path {
            file.test = Some(FileTest::File);
        }
    }
    let mut gap = GapRow::new(GapKind::SkippedFile, "adapter:typescript/build");
    gap.file = Some(path.to_owned());
    gap.layer = Some(Layer::Build);
    for (snapshot, code) in [
        (&mut compared.old, "targets-incomplete"),
        (&mut compared.new, "test-unknown"),
    ] {
        gap.code = Some(code.to_owned());
        snapshot.gaps.push((1, gap.clone()));
    }
    assert_eq!(section(&compared, "file dependencies added"), "0");
    assert_eq!(
        section(&compared, "file dependencies possibly added"),
        "1\n  src/flow.ts\n    src/view.tsx:1 (old snapshot: tests only) \
         (new snapshot lacks test marks of src/view.tsx)"
    );
}

#[test]
fn counts_beyond_one_row_are_added_without_overflow() {
    let mut compared = copies();
    forget(&mut compared.old, "view.tsx", "flow.ts", |_| true);
    let mut gap = GapRow::new(GapKind::UnattributedReferences, "core:reference-in-body");
    gap.file = Some("src/view.tsx".to_owned());
    gap.count = Some(u64::MAX);
    compared.new.gaps.push((1, gap.clone()));
    compared.old.gaps.extend([(1, gap.clone()), (2, gap)]);
    let text = Summary(&compared).to_string();
    // Each side also has the fixture's one import without a module.
    assert!(
        text.contains("not listed: 36893488147419103231 -> 18446744073709551616\n"),
        "{text}"
    );
    assert_eq!(
        section(&compared, "file dependencies possibly added"),
        "1\n  src/flow.ts\n    \
         src/view.tsx:1 (old snapshot has more references without an owner here)"
    );
}
