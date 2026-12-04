use crate::dto::{
    Location, LocationKind, PackageId, Problem, RelationshipLabel, Request, Route, Row, View, word,
};
use gosanja_schema::{
    position::Range,
    snapshot::{EntityRow, GapRow, Package},
};
use gosanja_viewer_model::{
    FileNode, FileScope, FileSelection, GapSelection, Page, PageRequest, QueryError, RelationId,
    RelationSite, Relationship, SnapshotModel, StructureCounts, TestVisibility, diff::TestView,
};

pub(crate) const PAGE_SIZE: usize = 50;

pub(crate) fn view(model: &SnapshotModel, request: &Request) -> Result<View, Problem> {
    let page = PageRequest {
        offset: request.offset,
        limit: PAGE_SIZE,
    };
    let selection = FileSelection {
        target: request.target.as_deref(),
        hide_tests: request.hide_tests,
        ..FileSelection::default()
    };
    let visibility = model.test_visibility(if request.hide_tests {
        TestView::HideTests
    } else {
        TestView::Include
    });
    let result = match &request.route {
        Route::Overview => overview(model, selection, &visibility, page),
        Route::Entity { key } => Ok(entity(model, key, &visibility)),
        Route::File { path } => Ok(file(model, path, &visibility, page)),
        Route::Entities { .. } | Route::FlatFiles => {
            navigation(model, &request.route, selection, &visibility, page)
        }
        Route::Files { directory } => {
            directory_view(model, directory, selection, &visibility, page)
        }
        Route::Search { text } => {
            model
                .visible_search(text, &visibility, page)
                .map(|(result, excluded)| {
                    let baseline = visibility.hides_tests().then_some(result.total + excluded);
                    project("Search", result, entity_row, baseline)
                })
        }
        Route::External { package } => model
            .visible_external_usages(
                &Package {
                    manager: package.manager.clone(),
                    name: package.name.clone(),
                    version: package.version.clone(),
                },
                None,
                None,
                &visibility,
                page,
            )
            .map(|(result, excluded)| {
                let baseline = visibility.hides_tests().then_some(result.total + excluded);
                project(
                    &package.name,
                    result,
                    |relation| relation_row(model, relation),
                    baseline,
                )
            }),
        route => listings(model, route, &visibility, page),
    };
    let mut result = result.map_err(|error| Problem::new("query", error.to_string()))?;
    result.previous = (request.offset > 0).then_some(request.offset.saturating_sub(PAGE_SIZE));
    if matches!(
        request.route,
        Route::Sites { .. } | Route::RelatedSites { .. }
    ) {
        for row in &mut result.rows {
            if let Some(location) = &row.location {
                let point = Range::new(
                    location.line,
                    location.column.unwrap_or(0),
                    location.line,
                    location.column.unwrap_or(0),
                );
                row.container = model
                    .definitions_in_file(&location.file)
                    .filter_map(|entity| {
                        let body = entity.def.as_ref()?.body?;
                        body.contains(point).then_some((body, &entity.name))
                    })
                    .max_by_key(|(body, _)| {
                        (
                            body.0[0],
                            body.0[1],
                            std::cmp::Reverse((body.0[2], body.0[3])),
                        )
                    })
                    .map(|(_, name)| name.clone());
            }
        }
    }
    Ok(result)
}

fn navigation(
    model: &SnapshotModel,
    route: &Route,
    selection: FileSelection<'_>,
    visibility: &TestVisibility<'_>,
    page: PageRequest,
) -> Result<View, QueryError> {
    let filtered = selection.target.is_some() || selection.hide_tests;
    let first = PageRequest {
        offset: 0,
        limit: 1,
    };
    let all = FileSelection::default();
    match route {
        Route::Entities { parent } => {
            let key = parent.as_deref();
            let baseline = filtered
                .then(|| model.children(key, all, first))
                .transpose()?
                .map(|page| page.total);
            let result = model.visible_children(key, selection, visibility, page)?;
            Ok(project("Entities", result, entity_row, baseline))
        }
        Route::FlatFiles => {
            let baseline = filtered
                .then(|| model.files(all, first))
                .transpose()?
                .map(|page| page.total);
            let result = model.visible_files(selection, visibility, page)?;
            Ok(project(
                "Indexed files",
                result,
                |row| file_node(model, FileNode::File(row), visibility, None),
                baseline,
            ))
        }
        _ => unreachable!("navigation routes are dispatched by view"),
    }
}

fn directory_view(
    model: &SnapshotModel,
    directory: &str,
    selection: FileSelection<'_>,
    visibility: &TestVisibility<'_>,
    page: PageRequest,
) -> Result<View, QueryError> {
    let filtered = selection.target.is_some() || selection.hide_tests;
    let all = FileSelection::default();
    let first = PageRequest {
        offset: 0,
        limit: 1,
    };
    let baseline = filtered
        .then(|| model.file_children(directory, all, first))
        .transpose()?
        .map(|page| page.total);
    let result = model.visible_file_children(directory, selection, visibility, page)?;
    let mut paths = Vec::new();
    if selection.target.is_some() {
        let mut offset = 0;
        loop {
            let files =
                model.visible_files(selection, visibility, PageRequest { offset, limit: 200 })?;
            paths.extend(files.items.into_iter().map(|file| file.path.as_str()));
            let Some(next) = files.next_offset else { break };
            offset = next;
        }
    }
    let paths = selection.target.is_some().then_some(paths.as_slice());
    let (counts, children) = model.visible_directory_counts(directory, visibility, paths);
    let mut view = project(
        if directory.is_empty() {
            "Files"
        } else {
            directory
        },
        result,
        |node| {
            let counts = match node {
                FileNode::Directory(path) => children
                    .get(path.rsplit('/').next().unwrap_or(path))
                    .copied(),
                _ => None,
            };
            file_node(model, node, visibility, counts)
        },
        baseline,
    );
    view.fact("Recorded files", counts.files.to_string());
    view.fact("Recorded definitions", counts.definitions.to_string());
    view.fact("Recorded gaps", counts.gaps.to_string());
    if visibility.hides_tests() && selection.target.is_none() {
        let all = model.directory_structure(directory);
        view.fact(
            "Hidden files",
            all.files.saturating_sub(counts.files).to_string(),
        );
        view.fact(
            "Hidden definitions",
            all.definitions
                .saturating_sub(counts.definitions)
                .to_string(),
        );
        view.fact(
            "Hidden gaps",
            all.gaps.saturating_sub(counts.gaps).to_string(),
        );
    }
    if let Some(key) = selection.target {
        let mut offset = 0;
        loop {
            let targets = model.targets(PageRequest { offset, limit: 200 })?;
            if let Some(target) = targets.items.iter().find(|target| target.key == key) {
                view.target_label = Some(target.name.clone());
                break;
            }
            let Some(next) = targets.next_offset else {
                break;
            };
            offset = next;
        }
    }
    if directory.is_empty() {
        if selection.target.is_none() {
            view.unplaced_gaps = Some(model.visible_unplaced_gap_count(visibility));
        }
        view.links
            .push(Row::link("List all indexed files", Route::FlatFiles));
    } else {
        let parent = directory.rsplit_once('/').map_or("", |(parent, _)| parent);
        view.links.push(Row::link(
            "Parent folder",
            Route::Files {
                directory: parent.into(),
            },
        ));
    }
    Ok(view)
}

fn listings(
    model: &SnapshotModel,
    route: &Route,
    visibility: &TestVisibility<'_>,
    page: PageRequest,
) -> Result<View, QueryError> {
    let result = match route {
        Route::Targets => project(
            "Targets",
            model.targets(page)?,
            |target| {
                Row::new(&target.name)
                    .with_detail(format!(
                        "{} · {} · {}",
                        target.kind, target.scope, target.src
                    ))
                    .with_target(&target.key)
            },
            None,
        ),
        Route::Externals => project(
            "External packages",
            model.external_packages(page)?,
            |entry| {
                let package = entry.package;
                Row::link(
                    &package.name,
                    Route::External {
                        package: PackageId {
                            manager: package.manager.clone(),
                            name: package.name.clone(),
                            version: package.version.clone(),
                        },
                    },
                )
                .with_detail(format!(
                    "{} · {} · {} symbols",
                    package.manager, package.version, entry.symbols
                ))
            },
            None,
        ),
        Route::Gaps { file, entity } => {
            let (result, excluded) = model.visible_gaps(
                GapSelection {
                    file: file.as_deref(),
                    entity: entity.as_deref(),
                    ..GapSelection::default()
                },
                visibility,
                page,
            )?;
            let baseline = visibility.hides_tests().then_some(result.total + excluded);
            project("Gaps", result, |gap| gap_row(model, gap), baseline)
        }
        Route::Relationships { key, incoming } => {
            crate::relation_view::related(model, key, *incoming, visibility, page, false)?
        }
        Route::RelatedSites { key, incoming } => {
            crate::relation_view::related(model, key, *incoming, visibility, page, true)?
        }
        Route::Sites { id } => {
            let (result, excluded) =
                model.visible_relationship_sites(RelationId(*id), visibility, page)?;
            let baseline = visibility.hides_tests().then_some(result.total + excluded);
            project("Relationship sites", result, site_row, baseline)
        }
        Route::Outline { key, path } => outline(model, key, path, page)?,
        Route::Declarations { key } => project(
            "Declarations",
            model.declarations(key, page)?,
            |declaration| {
                located(
                    "Declaration",
                    &declaration.file,
                    declaration.name,
                    LocationKind::Definition,
                )
            },
            None,
        ),
        Route::Collision { key } => project(
            "Collision members",
            model.collision_members(key, page)?,
            entity_row,
            None,
        ),
        _ => unreachable!("detail and navigation routes are dispatched by view"),
    };
    Ok(result)
}

fn project<T>(
    title: impl Into<String>,
    page: Page<'_, T>,
    map: impl FnMut(T) -> Row,
    baseline: Option<usize>,
) -> View {
    let mut view = View::new(title);
    view.rows = page.items.into_iter().map(map).collect();
    view.coverage = Some(page.coverage.into());
    view.next = page.next_offset;
    view.total = Some(page.total);
    view.excluded = baseline.map(|total| total.saturating_sub(page.total));
    view
}

fn overview(
    model: &SnapshotModel,
    selection: FileSelection<'_>,
    visibility: &TestVisibility<'_>,
    page: PageRequest,
) -> Result<View, QueryError> {
    let manifest = model.manifest();
    let mut view = directory_view(model, "", selection, visibility, page)?;
    view.title.clone_from(&manifest.project.name);
    view.links.push(Row::link("Browse targets", Route::Targets));
    view.fact("Snapshot schema", &manifest.schema);
    view.fact(
        "Producer",
        format!("{} {}", manifest.tool.name, manifest.tool.version),
    );
    let counts = manifest.counts;
    let relationships = visibility.relation_count();
    view.fact("Relationships", relationships.to_string());
    if visibility.hides_tests() {
        let recorded = model.test_visibility(TestView::Include).relation_count();
        view.fact(
            "Hidden relationships",
            recorded.saturating_sub(relationships).to_string(),
        );
    }
    for (label, number) in [
        ("Files", counts.files),
        ("Entities", counts.entities),
        ("External symbols", counts.externals),
        ("Targets", counts.targets),
        ("Syntax rows", counts.syntax),
        ("Gaps", counts.gaps),
        ("Dropped local references", counts.dropped_local_references),
    ] {
        view.fact(label, number.to_string());
    }
    for scope in &manifest.scopes {
        let layers = scope.layers;
        view.scopes.push(Row::new(&scope.path).with_detail(format!(
            "Base {} · syntax {} · calls {} · build {}",
            word(layers.base),
            word(layers.syntax),
            word(layers.calls),
            word(layers.build),
        )));
    }
    Ok(view)
}

fn entity(model: &SnapshotModel, key: &str, visibility: &TestVisibility<'_>) -> View {
    let lookup = model.entity(key);
    let Some(detail) = lookup.detail else {
        let mut view = View::new("Entity");
        view.coverage = Some(lookup.coverage.into());
        return view;
    };
    let row = detail.row;
    let mut view = View::new(&row.name);
    entity_identity(&mut view, row, key);
    if let Some(syntax) = detail.syntax {
        if let Some(visibility) = &syntax.visibility {
            view.fact("Visibility", visibility);
        }
        for (label, values) in [
            ("Qualifiers", &syntax.qualifiers),
            ("Attributes", &syntax.attributes),
            ("Directives", &syntax.directives),
        ] {
            if let Some(values) = values {
                view.fact(label, values.join(", "));
            }
        }
        view.fact("Syntax provenance", &syntax.src);
    }
    view.breadcrumb = detail.breadcrumb.into_iter().map(entity_row).collect();
    view.coverage = Some(lookup.coverage.into());
    if let Some(def) = &row.def {
        view.rows.push(
            located(
                "Definition name",
                &def.file,
                def.name,
                LocationKind::Definition,
            )
            .with_provenance(&row.src),
        );
        if let Some(body) = def.body {
            view.rows.push(
                located("Definition body", &def.file, body, LocationKind::Definition)
                    .with_provenance(def.body_src.as_deref().unwrap_or(&row.src)),
            );
        } else {
            view.fact("Definition body", "No body range recorded");
        }
    }
    let mut incoming = Row::link(
        "Incoming relationships",
        Route::Relationships {
            key: key.into(),
            incoming: true,
        },
    );
    let mut outgoing = Row::link(
        "Outgoing relationships",
        Route::Relationships {
            key: key.into(),
            incoming: false,
        },
    );
    incoming.count = crate::relation_view::peer_count(model, key, true, visibility).ok();
    outgoing.count = crate::relation_view::peer_count(model, key, false, visibility).ok();
    view.links.extend([
        Row::link(
            "Contained entities",
            Route::Entities {
                parent: Some(key.into()),
            },
        ),
        Row::link("Declarations", Route::Declarations { key: key.into() }),
        incoming,
        outgoing,
        Row::link(
            "Syntax outline",
            Route::Outline {
                key: key.into(),
                path: Vec::new(),
            },
        ),
        Row::link(
            "Related gaps",
            Route::Gaps {
                file: None,
                entity: Some(key.into()),
            },
        ),
    ]);
    if row.group || row.member_of.is_some() {
        view.links.push(Row::link(
            "Collision members",
            Route::Collision { key: key.into() },
        ));
    }
    view
}

fn entity_identity(view: &mut View, row: &EntityRow, key: &str) {
    if let Some(definition) = &row.def {
        view.fact("File", &definition.file);
    }
    view.fact("Key", key);
    view.fact("Provenance", &row.src);
    if let Some(symbol) = &row.symbol {
        view.fact("Symbol", symbol);
    }
    if let Some(kind) = &row.kind {
        view.fact("Kind", kind.rsplit(':').next().unwrap_or(kind));
    }
    if let Some(test) = row.test {
        view.fact("Test classification", word(test));
    }
}

fn outline(
    model: &SnapshotModel,
    key: &str,
    path: &[usize],
    page: PageRequest,
) -> Result<View, QueryError> {
    let outline = model.outline(key, path, page)?;
    let file = model
        .entity(key)
        .detail
        .and_then(|detail| detail.row.def.as_ref())
        .map(|def| def.file.as_str());
    let mut index = page.offset;
    let mut view = project(
        "Syntax outline",
        outline.nodes,
        |node| {
            let mut child = path.to_vec();
            child.push(index);
            index += 1;
            let mut row = Row::new(word(node.k));
            if let Some(file) = file {
                row.location = Some(Location::range(file, node.range));
            }
            if node
                .children
                .as_ref()
                .is_some_and(|items| !items.is_empty())
            {
                row.route = Some(Route::Outline {
                    key: key.into(),
                    path: child,
                });
            }
            row.detail.clone_from(&node.detail);
            row
        },
        None,
    );
    if !outline.recorded {
        view.fact("Outline", "No outline was recorded for this entity.");
    }
    if let Some((_, parent)) = path.split_last() {
        view.links.push(Row::link(
            "Parent outline",
            Route::Outline {
                key: key.into(),
                path: parent.to_vec(),
            },
        ));
    }
    Ok(view)
}

fn file(
    model: &SnapshotModel,
    path: &str,
    visibility: &TestVisibility<'_>,
    page: PageRequest,
) -> View {
    let mut view = View::new(path);
    match model.scope_of_file(path) {
        Some(FileScope::Recorded(scope)) => view.fact("Scope", scope),
        Some(FileScope::OutsideScopes) => view.fact("Scope", "Outside recorded scopes"),
        None => view.fact("Scope", "File was not recorded"),
    }
    let counts = model.visible_file_structure(path, visibility);
    if let Some(row) = model.file_row(path) {
        if let Some(language) = &row.language {
            view.fact("Language", language);
        }
        view.fact("Recorded lines", row.lines.to_string());
    }
    view.fact("Recorded definitions", counts.definitions.to_string());
    view.fact("Recorded gaps", counts.gaps.to_string());
    let mut definitions: Vec<_> = model
        .definitions_in_file(path)
        .filter(|row| visibility.includes_entity(&row.key))
        .collect();
    definitions.sort_by_key(|row| row.def.as_ref().map(|def| def.name));
    view.rows = definitions
        .into_iter()
        .skip(page.offset)
        .take(page.limit)
        .map(entity_row)
        .collect();
    view.total = Some(counts.definitions);
    view.excluded = visibility
        .hides_tests()
        .then(|| model.file_structure(path).definitions - counts.definitions);
    let end = page.offset.saturating_add(view.rows.len());
    view.next = (end < counts.definitions).then_some(end);
    view.links.push(Row::link(
        "File gaps",
        Route::Gaps {
            file: Some(path.into()),
            entity: None,
        },
    ));
    view
}

fn entity_row(row: &EntityRow) -> Row {
    let mut entry = Row::link(
        &row.name,
        Route::Entity {
            key: row.key.clone(),
        },
    );
    entry.badge = row
        .kind
        .as_ref()
        .map(|kind| kind.rsplit(':').next().unwrap_or(kind).into());
    if let Some(def) = &row.def {
        entry.detail = Some(def.file.clone());
        entry.location =
            Some(Location::range(&def.file, def.name).with_kind(LocationKind::Definition));
    }
    entry
}

fn counted(count: usize, noun: &str) -> String {
    let suffix = if count == 1 { "" } else { "s" };
    format!("{count} {noun}{suffix}")
}

fn file_node(
    model: &SnapshotModel,
    node: FileNode<'_>,
    visibility: &TestVisibility<'_>,
    counts: Option<StructureCounts>,
) -> Row {
    match node {
        FileNode::Directory(path) => {
            let counts = counts.unwrap_or_default();
            Row::link(
                path,
                Route::Files {
                    directory: path.into(),
                },
            )
            .with_detail(format!(
                "{} · {} · {}",
                counted(counts.files, "file"),
                counted(counts.definitions, "definition"),
                counted(counts.gaps, "gap")
            ))
        }
        FileNode::GapOnly(path) => {
            let counts = model.visible_file_structure(path, visibility);
            Row::link(path, Route::File { path: path.into() })
                .with_detail(format!("{} · no indexed file", counted(counts.gaps, "gap")))
        }
        FileNode::File(row) => {
            let counts = model.visible_file_structure(&row.path, visibility);
            Row::link(
                &row.path,
                Route::File {
                    path: row.path.clone(),
                },
            )
            .with_detail(format!(
                "{} · {} · {}",
                row.language.as_deref().unwrap_or("Unknown language"),
                counted(counts.definitions, "definition"),
                counted(counts.gaps, "gap")
            ))
        }
    }
}

fn located(label: impl Into<String>, file: &str, range: Range, kind: LocationKind) -> Row {
    let mut row = Row::new(label);
    row.location = Some(Location::range(file, range).with_kind(kind));
    row
}

fn relation_row(model: &SnapshotModel, relation: Relationship<'_>) -> Row {
    let (source, source_file) = crate::relation_view::display(model, relation.from);
    let (target, target_file) = crate::relation_view::display(model, relation.to);
    let mut row = Row::link(
        format!("{source} → {target}"),
        Route::Sites { id: relation.id.0 },
    )
    .with_badge(word(relation.kind));
    row.relationship = Some(RelationshipLabel {
        source,
        target,
        source_file,
        target_file,
    });
    row.provenance.push(relation.provenance.into());
    row
}

pub(crate) fn site_row(site: RelationSite<'_>) -> Row {
    match site {
        RelationSite::Site {
            site,
            syntax_import,
        } => located(
            if syntax_import {
                "Syntax import"
            } else {
                "Recorded range"
            },
            site.file(),
            site.range(),
            LocationKind::Reference,
        )
        .with_badge(if syntax_import { "import" } else { "reference" }),
        RelationSite::Evidence(evidence) => {
            let label = match (evidence.end, evidence.col, evidence.line) {
                (Some(_), _, _) => "Call range",
                (None, Some(_), _) => "Call point",
                (None, None, Some(_)) => "Call line",
                _ => "Call observation",
            };
            let mut row = Row::new(label).with_badge("call");
            if let Some(build) = &evidence.build {
                row.provenance.push(build.clone());
            }
            if let (Some(file), Some(line)) = (&evidence.file, evidence.line) {
                row.location = Some(Location {
                    file: file.clone(),
                    line,
                    kind: Some(LocationKind::Reference),
                    column: evidence.col,
                    end: evidence.end,
                });
            }
            row
        }
    }
}

fn gap_row(model: &SnapshotModel, gap: &GapRow) -> Row {
    let kind = word(gap.gap);
    let entities: Vec<_> = gap
        .keys
        .iter()
        .flatten()
        .filter_map(|key| model.entity(key).detail.map(|detail| detail.row))
        .collect();
    let names: std::collections::BTreeSet<_> =
        entities.iter().map(|entity| entity.name.as_str()).collect();
    let label = if names.is_empty() {
        kind.replace('-', " ")
    } else {
        names.into_iter().collect::<Vec<_>>().join(", ")
    };
    let mut row = Row::new(label).with_badge(kind).with_provenance(&gap.src);
    if gap.gap == gosanja_schema::snapshot::GapKind::UnattributedReferences {
        row.gap_count = gap.count.map(|count| count.to_string());
    }
    let definition = entities
        .iter()
        .filter_map(|entity| entity.def.as_ref())
        .find(|def| gap.file.as_ref().is_none_or(|file| *file == def.file));
    row.location = gap
        .range
        .zip(gap.file.as_ref())
        .map(|(range, file)| Location::range(file, range).with_kind(LocationKind::Gap))
        .or_else(|| {
            gap.anchor.as_ref().map(|anchor| Location {
                file: anchor.file.clone(),
                line: anchor.line,
                column: anchor.col,
                end: None,
                kind: Some(LocationKind::Gap),
            })
        });
    if let Some(file) = row
        .location
        .as_ref()
        .map(|location| &location.file)
        .or(gap.file.as_ref())
        .or_else(|| definition.map(|def| &def.file))
    {
        row.route = Some(Route::File { path: file.clone() });
        if row.location.is_none() {
            row.detail = Some(file.clone());
        }
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use gosanja_schema::{contract::Anchor, snapshot::GapKind};
    use gosanja_viewer_model::{Limits, SnapshotBuilder, Table};

    fn fixture(name: &str, extra_gaps: &[GapRow]) -> SnapshotModel {
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(name)
            .join("expected");
        let read = |name| std::fs::read(fixture.join(name)).unwrap();
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&read("manifest.json")).unwrap();
        let recorded = manifest["counts"]["gaps"].as_u64().unwrap();
        manifest["counts"]["gaps"] = serde_json::json!(recorded + extra_gaps.len() as u64);
        let mut builder =
            SnapshotBuilder::begin(&serde_json::to_vec(&manifest).unwrap(), Limits::default())
                .unwrap();
        for table in Table::ALL {
            let mut bytes = read(table.file_name());
            if table == Table::Gaps {
                for gap in extra_gaps {
                    serde_json::to_writer(&mut bytes, gap).unwrap();
                    bytes.push(b'\n');
                }
            }
            builder.read_table(table, &bytes).unwrap();
        }
        builder.finish().unwrap()
    }

    #[test]
    fn unlocated_collision_links_to_a_file_without_claiming_a_gap_position() {
        let model = fixture("ts-flow", &[]);
        let mut gap = GapRow::new(gosanja_schema::snapshot::GapKind::SymbolCollision, "test");
        gap.keys = Some(vec!["npm:ts-flow:src/`shapes.ts`/Shape#~1".into()]);
        let row = gap_row(&model, &gap);
        assert_eq!(row.label, "Shape");
        assert_eq!(row.badge.as_deref(), Some("symbol-collision"));
        assert_eq!(row.detail.as_deref(), Some("src/shapes.ts"));
        assert!(matches!(row.route, Some(Route::File { path }) if path == "src/shapes.ts"));
        assert!(row.location.is_none());
    }

    #[test]
    fn visible_directory_counts_agree_with_files_and_gaps_queries() {
        let model = fixture("go-flow", &[]);
        let query = |route, hide_tests| {
            view(
                &model,
                &Request {
                    route,
                    offset: 0,
                    target: None,
                    hide_tests,
                },
            )
            .unwrap()
        };
        let directory = |hide_tests| {
            query(
                Route::Files {
                    directory: String::new(),
                },
                hide_tests,
            )
        };
        let all = directory(false);
        let visible = directory(true);
        let count = |view: &View, label| {
            view.facts
                .iter()
                .find(|fact| fact.label == label)
                .unwrap()
                .value
                .parse::<usize>()
                .unwrap()
        };
        let gaps = query(
            Route::Gaps {
                file: None,
                entity: None,
            },
            true,
        );
        let files = query(Route::FlatFiles, true);
        assert_eq!(count(&all, "Recorded gaps"), 12);
        assert_eq!(gaps.total, Some(count(&visible, "Recorded gaps")));
        assert_eq!(gaps.excluded, Some(count(&visible, "Hidden gaps")));
        assert!(count(&visible, "Hidden gaps") > 0);
        assert_eq!(
            count(&visible, "Recorded gaps") + count(&visible, "Hidden gaps"),
            count(&all, "Recorded gaps")
        );
        assert_eq!(files.excluded, Some(count(&visible, "Hidden files")));
        assert_eq!(files.total, Some(count(&visible, "Recorded files")));
        assert_eq!(
            count(&visible, "Recorded definitions") + count(&visible, "Hidden definitions"),
            count(&all, "Recorded definitions")
        );
    }

    #[test]
    fn collision_gaps_hidden_in_test_files_agree_across_views() {
        let gap = |other: &str| {
            let mut row = GapRow::new(GapKind::SymbolCollision, "test");
            row.keys = Some(
                [
                    "npm:ts-flow:src/`imports.test.ts`/loadShapes.",
                    "npm:ts-flow:src/`shapes.ts`/Shape#",
                    other,
                ]
                .map(str::to_owned)
                .to_vec(),
            );
            row
        };
        let test_only = gap("npm:ts-flow:src/`imports.test.ts`/samples.");
        let mixed = gap("npm:ts-flow:src/`shapes.ts`/Shape#~1");
        let mut anchored = mixed.clone();
        anchored.anchor = Some(Anchor {
            file: "src/imports.test.ts".into(),
            line: 0,
            col: None,
            name: None,
        });
        let unknown = gap("npm:ts-flow:src/`imports.test.ts`/unknown.");
        let control = fixture("ts-flow", &[]);
        let model = fixture("ts-flow", &[test_only, mixed, anchored]);
        assert!(
            model
                .test_visibility(TestView::HideTests)
                .includes_gap(&unknown)
        );
        let query = |model: &SnapshotModel, route, hide_tests| {
            view(
                model,
                &Request {
                    route,
                    offset: 0,
                    target: None,
                    hide_tests,
                },
            )
            .unwrap()
        };
        let gaps = Route::Gaps {
            file: None,
            entity: None,
        };
        let baseline = query(&control, gaps.clone(), true);
        let listing = query(&model, gaps.clone(), true);
        assert_eq!(listing.total, baseline.total.map(|count| count + 1));
        assert_eq!(listing.excluded, baseline.excluded.map(|count| count + 2));
        for route in [
            Route::Overview,
            Route::Files {
                directory: String::new(),
            },
        ] {
            let summary = query(&model, route, true);
            let count = |label| {
                summary
                    .facts
                    .iter()
                    .find(|fact| fact.label == label)
                    .unwrap()
                    .value
                    .parse::<usize>()
                    .ok()
            };
            assert_eq!(count("Recorded gaps"), listing.total);
            assert_eq!(count("Hidden gaps"), listing.excluded);
        }
        for (tests, hide_tests, extra_unplaced) in [
            (TestView::Include, false, 3),
            (TestView::HideTests, true, 1),
        ] {
            let visibility = model.test_visibility(tests);
            let unplaced = model.visible_unplaced_gap_count(&visibility);
            assert_eq!(
                unplaced,
                control.visible_unplaced_gap_count(&control.test_visibility(tests))
                    + extra_unplaced
            );
            let (_, children) = model.visible_directory_counts("", &visibility, None);
            let directory_gaps = children.values().map(|child| child.gaps).sum::<usize>();
            assert_eq!(
                query(&model, gaps.clone(), hide_tests).total,
                Some(directory_gaps + unplaced),
            );
            assert_eq!(
                query(&model, Route::Overview, hide_tests).unplaced_gaps,
                Some(unplaced),
            );
        }
    }

    #[test]
    fn collision_gap_retains_members_with_only_declarations() {
        let model = fixture("go-flow", &[]);
        let mut declared = GapRow::new(GapKind::SymbolCollision, "test");
        declared.keys = Some(vec![
            "gomod:example.com/goflow:`example.com/goflow`/TestFlow().".into(),
            "gomod:example.com/goflow:`example.com/goflow`/".into(),
        ]);
        assert!(
            model
                .test_visibility(TestView::HideTests)
                .includes_gap(&declared)
        );
    }

    #[test]
    fn collision_gap_hides_test_members_in_a_production_file() {
        let model = fixture("rust-calls", &[]);
        let visibility = model.test_visibility(TestView::HideTests);
        let mut inline_tests = GapRow::new(GapKind::SymbolCollision, "test");
        inline_tests.keys = Some(vec![
            "cargo:calls-lib:only_in_test().".into(),
            "cargo:calls-lib:call_only_in_test().".into(),
        ]);
        assert!(visibility.includes_position("calls-lib/src/lib.rs", None));
        assert!(!visibility.includes_gap(&inline_tests));
    }

    #[test]
    fn directory_target_label_comes_from_the_snapshot() {
        let model = fixture("go-flow", &[]);
        let directory = view(
            &model,
            &Request {
                route: Route::Files {
                    directory: "meter".into(),
                },
                offset: 0,
                target: Some("gomod:example.com/goflow:example.com/goflow/meter:package".into()),
                hide_tests: false,
            },
        )
        .unwrap();
        assert_eq!(
            directory.target_label.as_deref(),
            Some("example.com/goflow/meter")
        );
    }
}
