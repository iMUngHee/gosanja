#[path = "../tests/support/diff.rs"]
mod diff_fixture;

use std::process::ExitCode;

use gosanja_viewer_model::diff::{DiffFilter, ImpactKind, TestView};
use gosanja_viewer_model::{Limits, PageRequest, SnapshotBuilder, SourceError, Table};

fn main() -> ExitCode {
    let Ok(mut builder) = SnapshotBuilder::begin(
        include_bytes!("../../../fixtures/go-flow/expected/manifest.json"),
        Limits::default(),
    ) else {
        return ExitCode::from(1);
    };
    let tables: [(Table, &[u8]); 7] = [
        (
            Table::Files,
            include_bytes!("../../../fixtures/go-flow/expected/files.jsonl"),
        ),
        (
            Table::Entities,
            include_bytes!("../../../fixtures/go-flow/expected/entities.jsonl"),
        ),
        (
            Table::Externals,
            include_bytes!("../../../fixtures/go-flow/expected/externals.jsonl"),
        ),
        (
            Table::Targets,
            include_bytes!("../../../fixtures/go-flow/expected/targets.jsonl"),
        ),
        (
            Table::Relations,
            include_bytes!("../../../fixtures/go-flow/expected/relations.jsonl"),
        ),
        (
            Table::Syntax,
            include_bytes!("../../../fixtures/go-flow/expected/syntax.jsonl"),
        ),
        (
            Table::Gaps,
            include_bytes!("../../../fixtures/go-flow/expected/gaps.jsonl"),
        ),
    ];
    for (table, bytes) in tables {
        if builder.read_table(table, bytes).is_err() {
            return ExitCode::from(2);
        }
    }
    let Ok(model) = builder.finish() else {
        return ExitCode::from(3);
    };
    if !model
        .search("Box", PageRequest::default())
        .is_ok_and(|page| page.items.first().is_some_and(|row| row.name == "Box"))
    {
        return ExitCode::from(4);
    }
    let bytes = include_bytes!("../../../fixtures/go-flow/flow.go");
    if model.source("flow.go", bytes).is_err() {
        return ExitCode::from(5);
    }
    let mut altered = *bytes;
    altered[0] ^= 1;
    if !matches!(
        model.source("flow.go", &altered),
        Err(SourceError::DigestMismatch)
    ) {
        return ExitCode::from(6);
    }
    let (old, new, diff) = diff_fixture::example();
    let old = diff_fixture::snapshot(&old);
    let new = diff_fixture::snapshot(&new);
    let diff = diff_fixture::load(&diff, [&old, &new], &diff_fixture::options());
    drop((old, new));
    if diff.overview(TestView::Include).entity_counts.added != 4
        || diff
            .overview(TestView::HideTests)
            .entity_visibility
            .excluded
            != 1
    {
        return ExitCode::from(7);
    }
    let Ok(impact) = diff.impact(
        ImpactKind::PublicSurface,
        DiffFilter::default(),
        PageRequest::default(),
    ) else {
        return ExitCode::from(8);
    };
    if impact.visibility.matching != 1 || impact.coverage.new.selected_gap_rows != 1 {
        return ExitCode::from(9);
    }
    ExitCode::SUCCESS
}
