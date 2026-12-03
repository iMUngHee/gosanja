use std::process::ExitCode;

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
    ExitCode::SUCCESS
}
