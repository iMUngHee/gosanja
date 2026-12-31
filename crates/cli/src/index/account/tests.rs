use std::path::Path;

use gosanja_core::graph::file_row;
use gosanja_schema::snapshot::{
    AdapterInfo, FileRow, GapKind, GapRow, Layer, LayerState, Layers, Scope,
};

use super::{Account, indexed};

fn scope() -> Scope {
    Scope {
        id: None,
        requested_adapter: None,
        path: ".".to_owned(),
        adapter: Some(AdapterInfo {
            name: "go".to_owned(),
            version: "1".to_owned(),
            contract: "0.9".to_owned(),
        }),
        context: None,
        indexers: Vec::new(),
        layers: Layers {
            base: LayerState::Present,
            syntax: LayerState::Present,
            calls: LayerState::Present,
            build: LayerState::Present,
        },
        builds: Vec::new(),
    }
}

fn gap(kind: GapKind, file: Option<&str>) -> GapRow {
    let mut gap = GapRow::new(kind, "core:test");
    gap.file = file.map(str::to_owned);
    gap
}

fn skipped(code: &str, file: &str) -> GapRow {
    let mut gap = gap(GapKind::SkippedFile, Some(file));
    gap.layer = Some(Layer::Base);
    gap.code = Some(code.to_owned());
    gap
}

fn told(gaps: &[GapRow]) -> String {
    told_of(&[scope()], gaps)
}

fn told_of(scopes: &[Scope], gaps: &[GapRow]) -> String {
    let file = file_row("in/every/map.go", None, b"");
    told_with(&[file], scopes, gaps)
}

fn told_with(files: &[FileRow], scopes: &[Scope], gaps: &[GapRow]) -> String {
    let (out, definitions, relations) = (Path::new("map"), 2, 3);
    Account {
        out,
        files,
        indexed: indexed(files, &[]),
        definitions,
        relations,
        scopes,
        gaps,
        beside: &[],
    }
    .to_string()
}

#[test]
fn files_left_out_for_different_reasons_are_told_apart() {
    let outside = |file, count| {
        let mut gap = gap(GapKind::DocumentOutsideRoot, file);
        gap.count = count;
        gap
    };
    assert_eq!(
        told(&[
            skipped("build-constraint", "a_windows.go"),
            skipped("build-constraint", "b_darwin.go"),
            skipped("unobserved-source", "tools/c.go"),
            gap(GapKind::SourceUnavailable, Some("gone.go")),
            gap(GapKind::UndecodableDocument, Some("odd.go")),
            outside(Some("link.go"), None),
            outside(None, Some(2)),
        ]),
        "map: 1 file, 2 definitions, 3 relations (go)\n\
         Not in it:\n  \
         1 file that could not be read, gone.go\n  \
         1 file outside the root, link.go\n  \
         2 documents of the index without a valid path\n  \
         1 file whose positions the index gives in no known encoding, odd.go\n  \
         1 source file that the adapter found and could not account for, tools/c.go\n  \
         code that this build leaves out, in 2 files, such as a_windows.go\n"
    );
}

#[test]
fn unresolved_imports_are_counted_and_not_listed() {
    let mut unresolved = gap(GapKind::UnresolvedModule, Some("a.ts"));
    unresolved.count = Some(3);
    let text = told(&[unresolved, gap(GapKind::UnresolvedModule, Some("b.ts"))]);
    assert!(
        text.contains("\n  the targets of 4 unresolved imports, such as a.ts\n"),
        "{text}"
    );
}

#[test]
fn finer_gaps_are_counted_apart_and_leave_the_map_complete() {
    let gaps: Vec<_> = [
        GapKind::OpenCall,
        GapKind::OpenCall,
        GapKind::OverlappingBodies,
        GapKind::OpenCall,
    ]
    .into_iter()
    .map(|kind| gap(kind, Some("a.go")))
    .collect();
    assert_eq!(
        told(&gaps),
        "map: 1 file, 2 definitions, 3 relations (go)\n\
         No file, build or layer is reported missing.\n\
         It also records 4 finer gaps: open-call, overlapping-bodies.\n"
    );
    let kinds = [
        GapKind::OpenCall,
        GapKind::OpaqueRegion,
        GapKind::Unanchored,
        GapKind::AmbiguousImpl,
        GapKind::SymbolCollision,
    ];
    let text = told(&kinds.map(|kind| gap(kind, None)));
    assert!(text.ends_with(" and 2 more kinds.\n"), "{text}");
}

#[test]
fn notes_of_an_adapter_are_no_loss() {
    let mut note = gap(GapKind::LayerDiagnostic, None);
    note.layer = Some(Layer::Base);
    note.scope = Some(".".to_owned());
    note.code = Some("toolchain-untested".to_owned());
    assert_eq!(
        told(&[note]),
        "map: 1 file, 2 definitions, 3 relations (go)\n\
         No file, build or layer is reported missing.\n\
         Noted by the adapter for the base layer: toolchain-untested.\n"
    );
}

#[test]
fn facts_dropped_for_an_unreported_build_are_a_loss() {
    let mut dropped = gap(GapKind::UnknownBuildContext, None);
    dropped.layer = Some(Layer::Calls);
    dropped.count = Some(1);
    assert_eq!(
        told(&[dropped]),
        "map: 1 file, 2 definitions, 3 relations (go)\n\
         Not in it:\n  \
         some facts of the calls layer (unknown-build-context)\n"
    );
}

#[test]
fn only_the_base_layer_leaves_code_to_another_build() {
    let mut rows = skipped("build-constraint", "a.go");
    rows.layer = Some(Layer::Syntax);
    let text = told(&[rows]);
    assert!(
        text.contains("\n  some facts of the syntax layer in 1 file (build-constraint), a.go\n"),
        "{text}"
    );
}

fn two_scopes() -> [Scope; 2] {
    let mut one = scope();
    one.id = Some("go:one".to_owned());
    one.path = "one".to_owned();
    let mut two = one.clone();
    two.id = Some("go:two".to_owned());
    two.path = "two".to_owned();
    [one, two]
}

#[test]
fn a_file_that_another_scope_accounts_for_is_not_reported_missing() {
    let of = |id: &str, code, file| {
        let mut gap = skipped(code, file);
        gap.scope = Some(id.to_owned());
        gap
    };
    let row = |path, language: Option<&str>| {
        let mut row = file_row(path, language.map(str::to_owned), b"");
        row.scope = Some("go:two".to_owned());
        row
    };
    let gaps = [
        of("go:one", "unobserved-source", "two/a.go"),
        of("go:one", "unobserved-source", "two/b_windows.go"),
        of("go:two", "build-constraint", "two/b_windows.go"),
        // Neither scope can tell.
        of("go:one", "unobserved-source", "two/c.go"),
        of("go:two", "unobserved-source", "two/c.go"),
        // A call site names it, and no index has it.
        of("go:one", "unobserved-source", "two/d.go"),
        // The other scope has the rows that this one lacks.
        of("go:one", "unreadable", "two/a.go"),
    ];
    assert_eq!(
        told_with(
            &[row("two/a.go", Some("go")), row("two/d.go", None)],
            &two_scopes(),
            &gaps
        ),
        "map: 2 files, 2 definitions, 3 relations (go)\n\
         Not in it:\n  \
         some facts of the base layer of go=one in 1 file (unreadable), two/a.go\n  \
         2 source files of go=one that the adapter found and could not account for, such as two/c.go\n  \
         1 source file of go=two that the adapter found and could not account for, two/c.go\n  \
         code that the build of go=two leaves out, in 1 file, two/b_windows.go\n"
    );
}

#[test]
fn a_file_that_an_adapter_leaves_out_whole_is_told_as_a_file() {
    // The index need not give a language or a definition.
    let present = file_row("in/every/map.go", None, b"");
    let gaps = [
        skipped("source-too-large", "big.go"),
        skipped("parse-error", "in/every/map.go"),
    ];
    let text = told_with(&[present], &[scope()], &gaps);
    assert!(
        text.ends_with(
            "Not in it:\n  \
             1 file that the adapter left out (source-too-large), big.go\n  \
             some facts of the base layer in 1 file (parse-error), in/every/map.go\n"
        ),
        "{text}"
    );
}

#[test]
fn a_loss_names_its_scope_when_there_are_several() {
    let of = |id: &str, kind| {
        let mut gap = gap(kind, None);
        gap.scope = Some(id.to_owned());
        gap.layer = Some(Layer::Syntax);
        gap
    };
    let mut note = of("go:two", GapKind::LayerDiagnostic);
    note.code = Some("odd".to_owned());
    let mut unread = skipped("unreadable", "one/a.go");
    unread.layer = Some(Layer::Syntax);
    unread.scope = Some("go:one".to_owned());
    let mut odd = of("go:two", GapKind::DocumentOutsideRoot);
    odd.count = Some(1);
    let mut whole = skipped("source-too-large", "two/big.go");
    whole.scope = Some("go:two".to_owned());
    let in_two = |kind, file: &str| {
        let mut gap = of("go:two", kind);
        gap.file = Some(file.to_owned());
        gap
    };
    assert_eq!(
        told_of(
            &two_scopes(),
            &[
                unread,
                of("go:one", GapKind::UnknownValue),
                of("go:two", GapKind::UnknownValue),
                odd,
                whole,
                in_two(GapKind::SourceUnavailable, "two/gone.go"),
                // Another scope can hold the file that the link leads to.
                in_two(GapKind::DocumentOutsideRoot, "two/link.go"),
                in_two(GapKind::UndecodableDocument, "two/odd.go"),
                in_two(GapKind::UnresolvedModule, "two/import.go"),
                note,
            ]
        ),
        "map: 1 file, 2 definitions, 3 relations (go)\n\
         Not in it:\n  \
         1 file of go=two that could not be read, two/gone.go\n  \
         1 file outside the directory of go=two, two/link.go\n  \
         1 document of the index of go=two without a valid path\n  \
         1 file of go=two whose positions the index gives in no known encoding, two/odd.go\n  \
         1 file of go=two that the adapter left out (source-too-large), two/big.go\n  \
         some facts of the syntax layer of go=one in 1 file (unreadable), one/a.go\n  \
         some facts of the syntax layer of go=one (unknown-value)\n  \
         some facts of the syntax layer of go=two (unknown-value)\n  \
         the targets of 1 unresolved import of go=two, two/import.go\n\
         Noted by the adapter for the syntax layer of go=two: odd.\n"
    );
}

#[test]
fn a_name_cannot_start_a_line_or_reach_the_terminal_raw() {
    let mut scope = scope();
    scope.path = "a\nNo file".to_owned();
    scope.layers.syntax = LayerState::Failed;
    let text = told_of(
        &[scope.clone(), scope],
        &[skipped("path-unsupported", "b\u{1b}[31m\nNot in it: c")],
    );
    assert!(!text.contains('\u{1b}'), "{text}");
    assert!(
        text.contains("of go=a\\u{a}No file, which failed"),
        "{text}"
    );
    assert!(
        text.contains(", b\\u{1b}[31m\\u{a}Not in it: c\n"),
        "{text}"
    );
}

#[test]
fn layers_that_nobody_asked_for_are_no_loss() {
    let mut scope = scope();
    scope.layers.calls = LayerState::NotRequested;
    scope.layers.build = LayerState::NotRequested;
    assert_eq!(
        told_of(&[scope], &[]),
        "map: 1 file, 2 definitions, 3 relations (go)\n\
         No file, build or layer is reported missing.\n\
         Layers not asked for: calls, build.\n"
    );
}
