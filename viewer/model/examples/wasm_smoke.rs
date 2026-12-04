#[path = "../tests/support/diff.rs"]
mod diff_fixture;

use std::process::ExitCode;
use std::sync::Arc;

use gosanja_viewer_model::diff::{DiffFilter, ImpactKind, TestView};
use gosanja_viewer_model::structure::{OwnedStructure, StructureOptions, StructureQuery};
use gosanja_viewer_model::{Direction, Limits, PageRequest, SnapshotBuilder, SourceError, Table};

const TABLES: [&[u8]; 7] = [
    include_bytes!("../../../fixtures/go-flow/expected/files.jsonl"),
    include_bytes!("../../../fixtures/go-flow/expected/entities.jsonl"),
    include_bytes!("../../../fixtures/go-flow/expected/externals.jsonl"),
    include_bytes!("../../../fixtures/go-flow/expected/targets.jsonl"),
    include_bytes!("../../../fixtures/go-flow/expected/relations.jsonl"),
    include_bytes!("../../../fixtures/go-flow/expected/syntax.jsonl"),
    include_bytes!("../../../fixtures/go-flow/expected/gaps.jsonl"),
];
const PAGE: PageRequest = PageRequest {
    offset: 0,
    limit: 200,
};

fn main() -> ExitCode {
    let Ok(mut builder) = SnapshotBuilder::begin(
        include_bytes!("../../../fixtures/go-flow/expected/manifest.json"),
        Limits::default(),
    ) else {
        return ExitCode::from(1);
    };
    for (table, bytes) in Table::ALL.into_iter().zip(TABLES) {
        if builder.read_table(table, bytes).is_err() {
            return ExitCode::from(2);
        }
    }
    let Ok(model) = builder.finish() else {
        return ExitCode::from(3);
    };
    let model = Arc::new(model);
    if !model
        .search("Box", PageRequest::default())
        .is_ok_and(|page| page.items.first().is_some_and(|row| row.name == "Box"))
    {
        return ExitCode::from(4);
    }
    let bytes = include_bytes!("../../../fixtures/go-flow/flow.go");
    let Ok(source) = model.source("flow.go", bytes) else {
        return ExitCode::from(5);
    };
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
    let Ok(owned) = OwnedStructure::new(Arc::clone(&model), &StructureOptions::default()) else {
        return ExitCode::from(10);
    };
    let graph = owned.model();
    let Ok(root) = graph.view(StructureQuery::default()) else {
        return ExitCode::from(10);
    };
    let reference = root.edges().iter().find_map(|edge| {
        let page = root.edge_sites(edge.id, PAGE).ok()?;
        page.items.into_iter().find(|item| {
            item.site.file() == "flow.go"
                && item.site.range().start() == (30, 7)
                && item
                    .target
                    .is_some_and(|target| target.file == "meter/meter.go")
        })
    });
    let text = reference.and_then(|item| {
        let range = source.range(item.site.range()).ok()?;
        source.text().get(range.start.offset..range.end.offset)
    });
    if text != Some("Circle") {
        return ExitCode::from(11);
    }
    let circle = model
        .search("Circle", PAGE)
        .ok()
        .and_then(|page| page.items.into_iter().find(|item| item.name == "Circle"));
    let counted = circle.is_some_and(|circle| {
        graph
            .definition_neighbors(&circle.key, Direction::Incoming, TestView::Include)
            .and_then(|neighbors| neighbors.page(PAGE))
            .is_ok_and(|page| page.sites.shown > 0)
    });
    if !counted
        || graph
            .scope_dependencies(StructureQuery::default(), PAGE)
            .is_err()
    {
        return ExitCode::from(12);
    }
    ExitCode::SUCCESS
}
