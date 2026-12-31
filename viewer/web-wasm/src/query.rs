use crate::dto::DisplayMessage as M;
use crate::dto::{
    DisplayText, Location, LocationKind, PackageId, Problem, RelationshipLabel, Request, Route,
    Row, View, word,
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
        Route::Entity { key } => Ok(entity(model, key, &visibility, page)),
        Route::File { path } => Ok(file(model, path, &visibility, page, false)),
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
                    project(M::Search, result, entity_row, baseline)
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
                    DisplayText::recorded(&package.name),
                    result,
                    |relation| relation_row(model, relation),
                    baseline,
                )
            }),
        route => listings(model, route, &visibility, page),
    };
    let mut result = result.map_err(Problem::from)?;
    result.previous = (request.offset > 0).then_some(request.offset.saturating_sub(PAGE_SIZE));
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
            Ok(project(M::Entities, result, entity_row, baseline))
        }
        Route::FlatFiles => {
            let baseline = filtered
                .then(|| model.files(all, first))
                .transpose()?
                .map(|page| page.total);
            let result = model.visible_files(selection, visibility, page)?;
            Ok(project(
                M::IndexedFiles,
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
            M::Files.into()
        } else {
            DisplayText::recorded(directory)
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
    view.representative_file = model
        .representative_file_in_directory(directory, selection, visibility)?
        .map(str::to_owned);
    view.fact(M::RecordedFiles, M::number(&counts.files));
    view.fact(M::RecordedDefinitions, M::number(&counts.definitions));
    view.fact(M::RecordedGaps, M::number(&counts.gaps));
    if visibility.hides_tests() && selection.target.is_none() {
        let all = model.directory_structure(directory);
        view.fact(
            M::HiddenFiles,
            M::number(&all.files.saturating_sub(counts.files)),
        );
        view.fact(
            M::HiddenDefinitions,
            M::number(&all.definitions.saturating_sub(counts.definitions)),
        );
        view.fact(
            M::HiddenGaps,
            M::number(&all.gaps.saturating_sub(counts.gaps)),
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
            .push(Row::link(M::ListIndexedFiles, Route::FlatFiles));
    } else {
        let parent = directory.rsplit_once('/').map_or("", |(parent, _)| parent);
        view.links.push(Row::link(
            M::ParentFolder,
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
            M::Targets,
            model.targets(page)?,
            |target| {
                Row::new(DisplayText::recorded(&target.name))
                    .with_badge(DisplayText::recorded(&target.kind))
                    .with_detail(DisplayText::recorded(format!(
                        "{} · {}",
                        target.scope, target.src
                    )))
                    .with_target(&target.key)
            },
            None,
        ),
        Route::Externals => project(
            M::ExternalPackages,
            model.external_packages(page)?,
            |entry| {
                let package = entry.package;
                Row::link(
                    DisplayText::recorded(&package.name),
                    Route::External {
                        package: PackageId {
                            manager: package.manager.clone(),
                            name: package.name.clone(),
                            version: package.version.clone(),
                        },
                    },
                )
                .with_detail(M::ExternalSummary {
                    manager: package.manager.clone(),
                    version: package.version.clone(),
                    symbols: entry.symbols,
                })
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
            project(M::Gaps, result, |gap| gap_row(model, gap), baseline)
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
            let from = model.relationship_source(RelationId(*id))?;
            let holder = crate::relation_view::holder(model, from);
            let row = |site| {
                let mut row = site_row(site);
                row.container = Some(holder.clone());
                row
            };
            project(M::RelationshipSites, result, row, baseline)
        }
        Route::Outline { key, path } => outline(model, key, path, page)?,
        Route::Declarations { key } => project(
            M::Declarations,
            model.declarations(key, page)?,
            |declaration| {
                located(
                    M::Declaration,
                    &declaration.file,
                    declaration.name,
                    LocationKind::Definition,
                )
            },
            None,
        ),
        Route::Collision { key } => project(
            M::CollisionMembers,
            model.collision_members(key, page)?,
            entity_row,
            None,
        ),
        _ => unreachable!("detail and navigation routes are dispatched by view"),
    };
    Ok(result)
}

fn project<T>(
    title: impl Into<DisplayText>,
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
    view.title = DisplayText::recorded(&manifest.project.name);
    view.links.push(Row::link(M::BrowseTargets, Route::Targets));
    view.fact(M::SnapshotSchema, DisplayText::recorded(&manifest.schema));
    view.fact(
        M::Producer,
        DisplayText::recorded(format!("{} {}", manifest.tool.name, manifest.tool.version)),
    );
    view.gap_kinds = Some(
        model
            .gap_kind_counts()
            .into_iter()
            .map(Into::into)
            .collect(),
    );
    let counts = manifest.counts;
    let relationships = visibility.relation_count();
    view.fact(M::Relationships, M::number(&relationships));
    if visibility.hides_tests() {
        let recorded = model.test_visibility(TestView::Include).relation_count();
        view.fact(
            M::HiddenRelationships,
            M::number(&recorded.saturating_sub(relationships)),
        );
    }
    for (label, number) in [
        (M::Files, counts.files),
        (M::Entities, counts.entities),
        (M::ExternalSymbols, counts.externals),
        (M::Targets, counts.targets),
        (M::SyntaxRows, counts.syntax),
        (M::Gaps, counts.gaps),
        (M::DroppedLocalReferences, counts.dropped_local_references),
    ] {
        view.fact(label, M::number(&number));
    }
    for scope in &manifest.scopes {
        let layers = scope.layers;
        view.scopes
            .push(
                Row::new(DisplayText::recorded(&scope.path)).with_detail(M::LayerSummary {
                    base: word(layers.base),
                    syntax: word(layers.syntax),
                    calls: word(layers.calls),
                    build: word(layers.build),
                }),
            );
    }
    Ok(view)
}

fn entity(
    model: &SnapshotModel,
    key: &str,
    visibility: &TestVisibility<'_>,
    page: PageRequest,
) -> View {
    let lookup = model.entity(key);
    let Some(detail) = lookup.detail else {
        let mut view = View::new(M::Entity);
        view.coverage = Some(lookup.coverage.into());
        return view;
    };
    let row = detail.row;
    let mut view = View::new(DisplayText::recorded(&row.name));
    entity_identity(&mut view, row, key);
    if let Some(syntax) = detail.syntax {
        if let Some(visibility) = &syntax.visibility {
            view.fact(M::Visibility, DisplayText::recorded(visibility));
        }
        for (label, values) in [
            (M::Qualifiers, &syntax.qualifiers),
            (M::Attributes, &syntax.attributes),
            (M::Directives, &syntax.directives),
        ] {
            if let Some(values) = values {
                view.fact(label, DisplayText::recorded(values.join(", ")));
            }
        }
        view.fact(M::SyntaxProvenance, DisplayText::recorded(&syntax.src));
    }
    view.breadcrumb = detail.breadcrumb.into_iter().map(entity_row).collect();
    view.coverage = Some(lookup.coverage.into());
    definition_locations(&mut view, row, visibility, page);
    let mut incoming = Row::link(
        M::IncomingRelationships,
        Route::Relationships {
            key: key.into(),
            incoming: true,
        },
    );
    let mut outgoing = Row::link(
        M::OutgoingRelationships,
        Route::Relationships {
            key: key.into(),
            incoming: false,
        },
    );
    incoming.count = crate::relation_view::peer_count(model, key, true, visibility).ok();
    outgoing.count = crate::relation_view::peer_count(model, key, false, visibility).ok();
    view.links.extend([
        Row::link(
            M::ContainedEntities,
            Route::Entities {
                parent: Some(key.into()),
            },
        ),
        Row::link(M::Declarations, Route::Declarations { key: key.into() }),
        incoming,
        outgoing,
        Row::link(
            M::SyntaxOutline,
            Route::Outline {
                key: key.into(),
                path: Vec::new(),
            },
        ),
        Row::link(
            M::RelatedGaps,
            Route::Gaps {
                file: None,
                entity: Some(key.into()),
            },
        ),
    ]);
    if row.group || row.member_of.is_some() {
        view.links.push(Row::link(
            M::CollisionMembers,
            Route::Collision { key: key.into() },
        ));
    }
    view
}

fn definition_locations(
    view: &mut View,
    row: &EntityRow,
    visibility: &TestVisibility<'_>,
    page: PageRequest,
) {
    if let Some(declarations) = &row.decls {
        let visible = declarations
            .iter()
            .filter(|decl| visibility.includes_position(&decl.file, Some(decl.name.start().0)));
        let total = visible.clone().count();
        view.rows = visible
            .skip(page.offset)
            .take(page.limit)
            .map(|decl| {
                located(
                    DisplayText::recorded(format!("{}:{}", decl.file, decl.name.start().0 + 1)),
                    &decl.file,
                    decl.name,
                    LocationKind::Definition,
                )
                .with_provenance(&row.src)
            })
            .collect();
        view.total = Some(total);
        view.excluded = visibility
            .hides_tests()
            .then_some(declarations.len() - total);
        let end = page.offset.saturating_add(view.rows.len());
        view.next = (end < total).then_some(end);
        view.previous = (page.offset > 0).then_some(page.offset.saturating_sub(page.limit));
    } else if let Some(def) = &row.def {
        view.rows.push(
            located(
                M::DefinitionName,
                &def.file,
                def.name,
                LocationKind::Definition,
            )
            .with_provenance(&row.src),
        );
        if let Some(body) = def.body {
            view.rows.push(
                located(M::DefinitionBody, &def.file, body, LocationKind::Definition)
                    .with_provenance(def.body_src.as_deref().unwrap_or(&row.src)),
            );
        } else {
            view.fact(M::DefinitionBody, M::NoBodyRange);
        }
    }
}

fn entity_identity(view: &mut View, row: &EntityRow, key: &str) {
    if let Some(definition) = &row.def {
        view.fact(M::File, DisplayText::recorded(&definition.file));
    }
    view.fact(M::Key, DisplayText::recorded(key));
    view.fact(M::Provenance, DisplayText::recorded(&row.src));
    if let Some(symbol) = &row.symbol {
        view.fact(M::Symbol, DisplayText::recorded(symbol));
    }
    if let Some(kind) = &row.kind {
        view.fact(
            M::Kind,
            DisplayText::recorded(kind.rsplit(':').next().unwrap_or(kind)),
        );
    }
    if let Some(test) = row.test {
        view.fact(M::TestClassification, DisplayText::recorded(word(test)));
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
        M::SyntaxOutline,
        outline.nodes,
        |node| {
            let mut child = path.to_vec();
            child.push(index);
            index += 1;
            let mut row = Row::new(DisplayText::recorded(word(node.k)));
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
            row.detail = node.detail.as_ref().map(DisplayText::recorded);
            row
        },
        None,
    );
    if !outline.recorded {
        view.fact(M::Outline, M::NoOutline);
    }
    if let Some((_, parent)) = path.split_last() {
        view.links.push(Row::link(
            M::ParentOutline,
            Route::Outline {
                key: key.into(),
                path: parent.to_vec(),
            },
        ));
    }
    Ok(view)
}

pub(crate) fn file(
    model: &SnapshotModel,
    path: &str,
    visibility: &TestVisibility<'_>,
    page: PageRequest,
    hidden_file: bool,
) -> View {
    let mut view = View::new(DisplayText::recorded(path));
    match model.scope_of_file(path) {
        Some(FileScope::Recorded(scope)) => view.fact(M::Scope, DisplayText::recorded(scope)),
        Some(FileScope::OutsideScopes) => view.fact(M::Scope, M::OutsideScopes),
        None => view.fact(M::Scope, M::FileNotRecorded),
    }
    if let Some(row) = model.file_row(path) {
        if let Some(language) = &row.language {
            view.fact(M::Language, DisplayText::recorded(language));
        }
        view.fact(M::RecordedLines, M::number(&row.lines));
    }
    if hidden_file {
        view.total = Some(0);
        view.excluded = Some(model.file_structure(path).definitions);
        return view;
    }
    let counts = model.visible_file_structure(path, visibility);
    view.fact(M::RecordedDefinitions, M::number(&counts.definitions));
    view.fact(M::RecordedGaps, M::number(&counts.gaps));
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
    view.previous = (page.offset > 0).then_some(page.offset.saturating_sub(page.limit));
    view.links.push(Row::link(
        M::FileGaps,
        Route::Gaps {
            file: Some(path.into()),
            entity: None,
        },
    ));
    view
}

fn entity_row(row: &EntityRow) -> Row {
    let mut entry = Row::link(
        DisplayText::recorded(&row.name),
        Route::Entity {
            key: row.key.clone(),
        },
    );
    entry.badge = row
        .kind
        .as_ref()
        .map(|kind| DisplayText::recorded(kind.rsplit(':').next().unwrap_or(kind)));
    if let Some(def) = &row.def {
        entry.detail = Some(DisplayText::recorded(&def.file));
        entry.location =
            Some(Location::range(&def.file, def.name).with_kind(LocationKind::Definition));
    }
    entry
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
            let mut row = Row::link(
                DisplayText::recorded(path),
                Route::Files {
                    directory: path.into(),
                },
            );
            let scope_gaps: Vec<_> = model
                .unavailable_scopes()
                .into_iter()
                .filter(|scope| {
                    scope.path == path
                        || gosanja_schema::snapshot::scope_contains_file(path, scope.path)
                })
                .map(crate::dto::ScopeGap::from)
                .collect();
            if scope_gaps.is_empty() || counts.files > 0 {
                row = row.with_detail(M::DirectorySummary {
                    files: counts.files,
                    definitions: counts.definitions,
                    gaps: counts.gaps,
                });
            }
            row.scope_gaps = (!scope_gaps.is_empty()).then_some(scope_gaps);
            row
        }
        FileNode::GapOnly(path) => {
            let counts = model.visible_file_structure(path, visibility);
            Row::link(
                DisplayText::recorded(path),
                Route::File { path: path.into() },
            )
            .with_detail(M::GapOnly { gaps: counts.gaps })
        }
        FileNode::File(row) => {
            let counts = model.visible_file_structure(&row.path, visibility);
            let mut file = Row::link(
                DisplayText::recorded(&row.path),
                Route::File {
                    path: row.path.clone(),
                },
            )
            .with_detail(M::FileSummary {
                language: row.language.clone(),
                definitions: counts.definitions,
                gaps: counts.gaps,
            });
            if model.file_adapter(&row.path).is_some() {
                file.recorded_language.clone_from(&row.language);
            }
            file
        }
    }
}

fn located(label: impl Into<DisplayText>, file: &str, range: Range, kind: LocationKind) -> Row {
    let mut row = Row::new(label);
    row.location = Some(Location::range(file, range).with_kind(kind));
    row
}

fn relation_row(model: &SnapshotModel, relation: Relationship<'_>) -> Row {
    let (source, source_file) = crate::relation_view::display(model, relation.from);
    let (target, target_file) = crate::relation_view::display(model, relation.to);
    let mut row = Row::link(
        DisplayText::recorded(format!("{source} → {target}")),
        Route::Sites { id: relation.id.0 },
    )
    .with_badge(M::RelationKinds {
        kinds: vec![word(relation.kind)],
    });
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
                M::SyntaxImport
            } else {
                M::RecordedRange
            },
            site.file(),
            site.range(),
            LocationKind::Reference,
        )
        .with_badge(M::RelationKinds {
            kinds: vec![if syntax_import { "import" } else { "ref" }.into()],
        }),
        RelationSite::Evidence(evidence) => {
            let label = match (evidence.end, evidence.col, evidence.line) {
                (Some(_), _, _) => M::CallRange,
                (None, Some(_), _) => M::CallPoint,
                (None, None, Some(_)) => M::CallLine,
                _ => M::CallObservation,
            };
            let mut row = Row::new(label).with_badge(M::RelationKinds {
                kinds: vec!["call".into()],
            });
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
        DisplayText::from(M::GapTitle { code: kind.clone() })
    } else {
        DisplayText::recorded(names.into_iter().collect::<Vec<_>>().join(", "))
    };
    let mut row = Row::new(label).with_provenance(&gap.src);
    row.gap_kind = Some(kind);
    row.gap_info = Some(gap.into());
    if gap.gap == gosanja_schema::snapshot::GapKind::UnattributedReferences {
        row.gap_count = gap.count.map(|count| count.to_string());
    }
    let definition = entities
        .iter()
        .filter_map(|entity| entity.def.as_ref())
        .find(|def| gap.file.as_ref().is_none_or(|file| *file == def.file));
    row.location = Location::gap(gap);
    if let Some(file) = row
        .location
        .as_ref()
        .map(|location| &location.file)
        .or(gap.file.as_ref())
        .or_else(|| definition.map(|def| &def.file))
    {
        row.route = Some(Route::File { path: file.clone() });
        if row.location.is_none() {
            row.detail = Some(DisplayText::recorded(file));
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

    fn count(view: &View, label: &M) -> usize {
        let value = &view
            .facts
            .iter()
            .find(|fact| &fact.label == label)
            .unwrap()
            .value;
        let DisplayText::Message(message) = value else {
            panic!("expected numeric fact: {value:?}");
        };
        let M::Number { decimal } = message.as_ref() else {
            panic!("expected numeric fact: {value:?}");
        };
        decimal.parse().unwrap()
    }

    #[test]
    fn unlocated_collision_links_to_a_file_without_claiming_a_gap_position() {
        let model = fixture("ts-flow", &[]);
        let mut gap = GapRow::new(gosanja_schema::snapshot::GapKind::SymbolCollision, "test");
        gap.keys = Some(vec!["npm:ts-flow:src/`shapes.ts`/Shape#~1".into()]);
        let row = gap_row(&model, &gap);
        assert_eq!(row.label, DisplayText::recorded("Shape"));
        assert_eq!(row.gap_kind.as_deref(), Some("symbol-collision"));
        assert_eq!(row.detail, Some(DisplayText::recorded("src/shapes.ts")));
        assert!(matches!(row.route, Some(Route::File { path }) if path == "src/shapes.ts"));
        assert!(row.location.is_none());
    }

    #[test]
    fn gap_locations_keep_only_normalized_anchor_precision() {
        let mut gap = GapRow::new(GapKind::Unanchored, "adapter:rust/build");
        gap.anchor = Some(Anchor {
            file: "src/lib.rs".into(),
            line: 1,
            col: None,
            name: Some("start".into()),
        });
        assert!(Location::gap(&gap).is_none());
        assert_eq!(crate::dto::GapInfo::from(&gap).anchor, gap.anchor);
        gap.gap = GapKind::UnresolvedRoot;
        let line = Location::gap(&gap).unwrap();
        assert_eq!(line.line, 1);
        assert!(line.column.is_none());
        assert!(line.end.is_none());
        assert!(crate::dto::GapInfo::from(&gap).anchor.is_none());
        gap.anchor.as_mut().unwrap().col = Some(5);
        let point = Location::gap(&gap).unwrap();
        assert_eq!(point.column, Some(5));
        assert!(point.end.is_none());
    }

    #[test]
    fn failed_layer_detail_does_not_require_a_diagnostic_code() {
        let mut gap = GapRow::new(GapKind::FailedLayer, "adapter:rust/syntax");
        gap.detail = Some(gosanja_schema::snapshot::FailedDetail::NoStatus);
        let info = crate::dto::GapInfo::from(&gap);
        assert_eq!(info.detail.as_deref(), Some("no-status"));
        assert!(info.code.is_none());
    }

    #[test]
    fn visible_directory_counts_agree_with_files_and_gaps_queries() {
        let model = fixture("ts-flow", &[]);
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
        let gaps = query(
            Route::Gaps {
                file: None,
                entity: None,
            },
            true,
        );
        let files = query(Route::FlatFiles, true);
        assert_eq!(
            count(&all, &M::RecordedGaps),
            usize::try_from(model.manifest().counts.gaps).unwrap()
        );
        assert_eq!(gaps.total, Some(count(&visible, &M::RecordedGaps)));
        assert_eq!(gaps.excluded, Some(count(&visible, &M::HiddenGaps)));
        assert!(count(&visible, &M::HiddenGaps) > 0);
        assert_eq!(
            count(&visible, &M::RecordedGaps) + count(&visible, &M::HiddenGaps),
            count(&all, &M::RecordedGaps)
        );
        assert_eq!(files.excluded, Some(count(&visible, &M::HiddenFiles)));
        assert_eq!(files.total, Some(count(&visible, &M::RecordedFiles)));
        assert_eq!(
            count(&visible, &M::RecordedDefinitions) + count(&visible, &M::HiddenDefinitions),
            count(&all, &M::RecordedDefinitions)
        );
    }

    #[test]
    fn a_reference_site_names_the_definition_that_the_snapshot_gives_it_to() {
        let model = fixture("go-flow", &[]);
        let query = |route| {
            view(
                &model,
                &Request {
                    route,
                    offset: 0,
                    target: None,
                    hide_tests: false,
                },
            )
            .unwrap()
        };
        let package = "gomod:example.com/goflow:`example.com/goflow`/";
        let sites = query(Route::RelatedSites {
            key: package.into(),
            incoming: false,
        });
        // An import, and the values of two variables declared together.
        for line in [3, 12] {
            let row = sites
                .rows
                .iter()
                .find(|row| {
                    row.location
                        .as_ref()
                        .is_some_and(|location| location.file == "flow.go" && location.line == line)
                })
                .unwrap_or_else(|| panic!("no site at flow.go:{line}"));
            assert_eq!(row.container.as_deref(), Some("example.com/goflow"));
        }
        let mut relations = 0;
        while let Ok(from) = model.relationship_source(RelationId(relations)) {
            let name = crate::relation_view::holder(&model, from);
            for row in query(Route::Sites { id: relations }).rows {
                assert_eq!(row.container.as_deref(), Some(name.as_str()));
            }
            relations += 1;
        }
        assert!(relations > 100);
    }

    #[test]
    fn the_header_of_an_impl_block_is_named_by_the_module_around_it() {
        let model = fixture("rust-calls", &[]);
        let sites = view(
            &model,
            &Request {
                route: Route::RelatedSites {
                    key: "cargo:core:lib/ops/drop/Drop#".into(),
                    incoming: true,
                },
                offset: 0,
                target: None,
                hide_tests: false,
            },
        )
        .unwrap();
        let mut holders: Vec<_> = sites
            .rows
            .iter()
            .map(|row| row.container.as_deref())
            .collect();
        holders.dedup();
        assert_eq!(
            holders,
            [Some("drops"), Some("drop_shadowed"), Some("drops")]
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
            assert_eq!(Some(count(&summary, &M::RecordedGaps)), listing.total);
            assert_eq!(Some(count(&summary, &M::HiddenGaps)), listing.excluded);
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
            "cargo:calls-lib:lib/only_in_test().".into(),
            "cargo:calls-lib:lib/call_only_in_test().".into(),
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
