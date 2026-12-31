//! Joins adapter facts to definitions and derives calls backed by concrete observations.
use crate::{
    adapter::{AdapterError, Described, RunOptions},
    anchor::{Anchors, Column},
    graph::{self, LineIndex, Snapshot},
    token_sites::Tokens,
    write::{FsSource, Location, SourceReader},
};
use gosanja_schema::{
    contract::{
        Anchor, CallEvidence, IdentityFact, ImplFact, ImportFact, ItemTest, RenderFact, SyntaxFact,
        TestRow,
    },
    position::{PositionEncoding, Range, Site},
    snapshot::{
        AdapterInfo, EntityRow, Evidence, FailedDetail, GapKind, GapRow, Layer, LayerState,
        Mechanism, OutlineKind, OutlineNode, Rel, RelationRow, Resolution, SyntaxRow,
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    path::Path,
};

/// An adapter run failed, or its base index could not be decoded.
#[derive(Debug)]
pub enum IndexError {
    Adapter(AdapterError),
    Decode(graph::BuildError),
}

impl fmt::Display for IndexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Adapter(error) => error.fmt(f),
            Self::Decode(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for IndexError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Adapter(error) => Some(error),
            Self::Decode(error) => Some(error),
        }
    }
}

/// Runs an accepted adapter and joins its facts against the sources it was asked to index.
///
/// The same described invocation can index another root without running `describe` again.
/// The caller supplies the scratch parent and a checked persistent cache, if requested.
///
/// # Errors
///
/// Returns an adapter error if the run or its protocol fails, or a decode error if the
/// returned SCIP cannot be read.
pub fn index_scope(
    adapter: &Described,
    sources: &FsSource,
    scratch_parent: &Path,
    options: &RunOptions,
    project_name: &str,
) -> Result<Snapshot, IndexError> {
    let output = adapter
        .run_at(sources.root(), scratch_parent, options)
        .map_err(IndexError::Adapter)?;
    build(output, sources, project_name).map_err(IndexError::Decode)
}

fn unanchored(anchor: &Anchor, layer: Layer, src: &str) -> GapRow {
    let mut gap = GapRow::new(GapKind::Unanchored, src);
    gap.anchor = Some(anchor.clone());
    gap.layer = Some(layer);
    gap
}

fn position_gaps(
    counts: BTreeMap<String, u64>,
    layer: Layer,
    src: &str,
) -> impl Iterator<Item = GapRow> {
    counts.into_iter().map(move |(file, count)| {
        let mut gap = GapRow::new(GapKind::PositionOutOfRange, src);
        gap.file = Some(file);
        gap.count = Some(count);
        gap.layer = Some(layer);
        gap
    })
}

pub(crate) fn valid_ranges(fact: &SyntaxFact) -> bool {
    fn nodes_valid(nodes: &[OutlineNode], parent: Option<Range>) -> bool {
        nodes.iter().all(|n| {
            n.range.start() <= n.range.end()
                && parent.is_none_or(|p| p.contains(n.range))
                && n.callee
                    .is_none_or(|c| c.start() <= c.end() && n.range.contains(c))
                && n.children
                    .as_deref()
                    .is_none_or(|children| nodes_valid(children, Some(n.range)))
        })
    }
    fact.body.is_none_or(|r| r.start() <= r.end())
        && fact.outline.as_deref().is_none_or(|nodes| {
            nodes_valid(nodes, None)
                && valid_outline_names(nodes, None)
                && invalid_outline_target(nodes).is_none()
        })
}

pub(crate) fn valid_outline_names(nodes: &[OutlineNode], extent: Option<Range>) -> bool {
    nodes.iter().all(|node| {
        node.name.is_none_or(|name| {
            node.k == OutlineKind::Closure
                && name.start() < name.end()
                && extent.is_none_or(|body| body.contains(name))
        }) && node
            .children
            .as_deref()
            .is_none_or(|children| valid_outline_names(children, extent))
    })
}

pub(crate) fn invalid_outline_target(nodes: &[OutlineNode]) -> Option<OutlineKind> {
    let mut names = BTreeMap::new();
    let mut targets = Vec::new();
    let mut stack: Vec<_> = nodes.iter().collect();
    while let Some(node) = stack.pop() {
        if let Some(name) = node.name {
            *names.entry(name).or_insert(0_usize) += 1;
        }
        if node.k == OutlineKind::Jsx || node.target.is_some() {
            let token = match node.k {
                OutlineKind::Call => node.callee,
                OutlineKind::Jsx => node.tag,
                _ => None,
            };
            match (node.target, token) {
                (Some(target), Some(token))
                    if crate::token_sites::is_token(token) && node.range.contains(token) =>
                {
                    targets.push((target, node.k));
                }
                _ => return Some(node.k),
            }
        }
        stack.extend(node.children.iter().flatten());
    }
    targets
        .into_iter()
        .find_map(|(target, kind)| (names.get(&target) != Some(&1)).then_some(kind))
}

fn convert(range: Range, file: &str, col: &Column<'_>) -> Option<Range> {
    let [sl, sc, el, ec] = range.0;
    let r = Range::new(sl, col(file, sl, sc)?, el, col(file, el, ec)?);
    (r.start() <= r.end()).then_some(r)
}

fn convert_outline(nodes: &mut [OutlineNode], file: &str, col: &Column<'_>) -> Option<()> {
    for node in nodes {
        node.range = convert(node.range, file, col)?;
        for token in [
            &mut node.callee,
            &mut node.tag,
            &mut node.name,
            &mut node.target,
        ]
        .into_iter()
        .flatten()
        {
            *token = convert(*token, file, col)?;
        }
        if let Some(children) = &mut node.children {
            convert_outline(children, file, col)?;
        }
    }
    Some(())
}

/// Attaches syntax and fills missing bodies before the graph assigns reference ownership.
pub fn apply_syntax(
    entities: &mut [EntityRow],
    facts: &[SyntaxFact],
    adapter: &str,
    column: &Column<'_>,
    gaps: &mut Vec<GapRow>,
) -> Vec<SyntaxRow> {
    apply_syntax_and_tests(entities, facts, &[], adapter, column, gaps).0
}

/// [`apply_syntax`], with the layer's test rows.
///
/// Test rows pass the same phases among themselves (shape, anchors, one row per definition)
/// and become the test evidence of their entities, keyed by entity key, never a syntax row.
pub fn apply_syntax_and_tests(
    entities: &mut [EntityRow],
    facts: &[SyntaxFact],
    tests: &[TestRow],
    adapter: &str,
    column: &Column<'_>,
    gaps: &mut Vec<GapRow>,
) -> (Vec<SyntaxRow>, BTreeMap<String, ItemTest>) {
    let applied = apply_syntax_facts(entities, facts, tests, &[], adapter, column, gaps);
    (applied.rows, applied.tests)
}

#[derive(Default)]
struct AppliedSyntax<'a> {
    rows: Vec<SyntaxRow>,
    tests: BTreeMap<String, ItemTest>,
    identities: BTreeMap<String, &'a IdentityFact>,
}

fn apply_syntax_facts<'a>(
    entities: &mut [EntityRow],
    facts: &[SyntaxFact],
    tests: &[TestRow],
    identities: &'a [IdentityFact],
    adapter: &str,
    column: &Column<'_>,
    gaps: &mut Vec<GapRow>,
) -> AppliedSyntax<'a> {
    let src = format!("adapter:{adapter}/syntax");
    let index = Anchors::new(entities);
    let discard = |gaps: &mut Vec<GapRow>| {
        let mut gap = GapRow::new(GapKind::FailedLayer, &src);
        gap.detail = Some(FailedDetail::RowInvalid);
        gap.layer = Some(Layer::Syntax);
        gaps.push(gap);
        AppliedSyntax::default()
    };
    if !facts.iter().all(valid_ranges) {
        return discard(gaps);
    }
    let (Some(resolved), Some(tested), Some(identified)) = (
        index.resolve_unique(facts.iter().map(|fact| &fact.anchor), column),
        index.resolve_unique(tests.iter().map(|test| &test.anchor), column),
        index.resolve_unique(identities.iter().map(|fact| &fact.anchor), column),
    ) else {
        return discard(gaps);
    };
    let mut bodies = Vec::new();
    let mut unmatched = Vec::new();
    let mut rows = Vec::new();
    let mut bad = BTreeMap::new();
    for (fact, resolved) in facts.iter().zip(resolved) {
        let Some(i) = resolved else {
            unmatched.push(unanchored(&fact.anchor, Layer::Syntax, &src));
            continue;
        };
        let file = &fact.anchor.file;
        let body = fact.body.and_then(|r| convert(r, file, column));
        let mut outline = fact.outline.clone();
        if (fact.body.is_some() && body.is_none())
            || outline
                .as_mut()
                .is_some_and(|nodes| convert_outline(nodes, file, column).is_none())
        {
            *bad.entry(file.clone()).or_default() += 1;
            continue;
        }
        let entity = &entities[i];
        let base_body = entity.def.as_ref().and_then(|def| def.body);
        // Child ranges lie within their parents, but a closure's name may precede its range.
        if let (Some(extent), Some(nodes)) = (base_body.or(body), &outline)
            && (nodes.iter().any(|node| !extent.contains(node.range))
                || !valid_outline_names(nodes, Some(extent)))
        {
            return discard(gaps);
        }
        if let Some(body) = body
            && base_body.is_none()
        {
            bodies.push((i, body));
        }
        rows.push(SyntaxRow {
            key: entity.key.clone(),
            visibility: fact.visibility.clone(),
            qualifiers: fact.qualifiers.clone(),
            attributes: fact.attributes.clone(),
            directives: fact.directives.clone(),
            outline,
            src: src.clone(),
        });
    }
    for (i, body) in bodies {
        if let Some(def) = &mut entities[i].def {
            def.body = Some(body);
            def.body_src = Some(src.clone());
        }
    }
    let mut evidence = BTreeMap::new();
    for (test, resolved) in tests.iter().zip(tested) {
        match resolved {
            Some(i) => {
                evidence.insert(entities[i].key.clone(), test.test);
            }
            None => unmatched.push(unanchored(&test.anchor, Layer::Syntax, &src)),
        }
    }
    let mut identity_evidence = BTreeMap::new();
    for (fact, resolved) in identities.iter().zip(identified) {
        match resolved {
            Some(i) => {
                identity_evidence.insert(entities[i].key.clone(), fact);
            }
            None => unmatched.push(unanchored(&fact.anchor, Layer::Syntax, &src)),
        }
    }
    gaps.extend(unmatched);
    gaps.extend(position_gaps(bad, Layer::Syntax, &src));
    AppliedSyntax {
        rows,
        tests: evidence,
        identities: identity_evidence,
    }
}

fn convert_block(block: &ImplFact, column: &Column<'_>) -> Option<ImplFact> {
    let convert_range = |range| convert(range, &block.file, column);
    let extent = convert_range(block.extent)?;
    let members = block
        .members
        .iter()
        .copied()
        .map(convert_range)
        .collect::<Option<Vec<_>>>()?;
    let mut block = block.clone();
    block.extent = extent;
    block.members = members;
    for token in [&mut block.self_type, &mut block.trait_type]
        .into_iter()
        .flatten()
    {
        *token = convert(*token, &block.file, column)?;
    }
    Some(block)
}

fn admit_tokens(
    snapshot: &mut Snapshot,
    imports: &[ImportFact],
    renders: &[RenderFact],
    blocks: &[ImplFact],
    adapter: &str,
    column: &Column<'_>,
) -> Tokens {
    if imports.is_empty() && renders.is_empty() && blocks.is_empty() {
        return Tokens::default();
    }
    let admitted: BTreeSet<_> = snapshot.files.iter().map(|row| row.path.as_str()).collect();
    let mut unknown = BTreeSet::new();
    let mut bad = BTreeMap::new();
    let mut tokens = Tokens {
        provenance: format!("adapter:{adapter}/syntax"),
        ..Tokens::default()
    };
    let reference_tokens = imports
        .iter()
        .map(|fact| (&fact.file, fact.sites.as_slice(), [].as_slice()))
        .chain(
            renders
                .iter()
                .map(|fact| (&fact.file, [].as_slice(), fact.sites.as_slice())),
        );
    for (file, import_sites, render_sites) in reference_tokens {
        if !admitted.contains(file.as_str()) {
            unknown.insert(file);
            continue;
        }
        let sites = import_sites
            .iter()
            .map(|&range| (range, None))
            .chain(
                render_sites
                    .iter()
                    .map(|site| (site.range, Some(&site.symbol))),
            )
            .map(|(range, symbol)| Some((Site::new(file, convert(range, file, column)?), symbol)))
            .collect::<Option<Vec<_>>>();
        if let Some(sites) = sites {
            for (site, symbol) in sites {
                if let Some(symbol) = symbol {
                    tokens
                        .renders
                        .entry(site)
                        .or_default()
                        .insert(symbol.clone());
                } else {
                    tokens.imports.insert(site);
                }
            }
        } else {
            *bad.entry(file.clone()).or_default() += 1;
        }
    }
    for block in blocks {
        if !admitted.contains(block.file.as_str()) {
            unknown.insert(&block.file);
        } else if let Some(block) = convert_block(block, column) {
            tokens.blocks.push(block);
        } else {
            *bad.entry(block.file.clone()).or_default() += 1;
        }
    }
    for file in unknown {
        let mut gap = GapRow::new(GapKind::UnknownFile, &tokens.provenance);
        gap.file = Some(file.clone());
        gap.layer = Some(Layer::Syntax);
        snapshot.gaps.push(gap);
    }
    for gap in &mut snapshot.gaps {
        if gap.gap == GapKind::PositionOutOfRange
            && gap.layer == Some(Layer::Syntax)
            && let Some(extra) = gap.file.as_ref().and_then(|file| bad.remove(file))
        {
            gap.count = Some(gap.count.unwrap_or_default() + extra);
        }
    }
    snapshot
        .gaps
        .extend(position_gaps(bad, Layer::Syntax, &tokens.provenance));
    tokens
}

type Calls = BTreeMap<(String, String, Mechanism, Resolution, String), Vec<Evidence>>;

/// Adds syntax- and compiler-supported calls after reference ownership is known.
/// The scope's build contexts come from the adapter result.
pub fn derive_calls(
    snapshot: &mut Snapshot,
    observations: &[CallEvidence],
    adapter: &str,
    column: &Column<'_>,
) {
    derive_with_sources(snapshot, observations, adapter, column, None);
}

fn derive_with_sources(
    snapshot: &mut Snapshot,
    observations: &[CallEvidence],
    adapter: &str,
    column: &Column<'_>,
    source: Option<(&dyn SourceReader, PositionEncoding)>,
) {
    let mut calls = Calls::new();
    syntax_calls(snapshot, adapter, &mut calls);
    compiler_calls(snapshot, observations, adapter, column, source, &mut calls);
    snapshot.relations.extend(calls.into_iter().map(
        |((from, to, mechanism, resolution, src), mut evidence)| {
            evidence.sort();
            RelationRow {
                observed_symbol: None,
                from,
                to,
                rel: Rel::Call,
                roles: None,
                mechanism: Some(mechanism),
                resolution: Some(resolution),
                sites: None,
                syntax_import_sites: None,
                evidence: Some(evidence),
                src,
            }
        },
    ));
}

fn syntax_calls(snapshot: &mut Snapshot, adapter: &str, calls: &mut Calls) {
    let src = format!("adapter:{adapter}/syntax");
    let mut refs = BTreeMap::new();
    for row in snapshot.relations.iter().filter(|r| r.rel == Rel::Ref) {
        for site in row.sites.iter().flatten() {
            refs.entry((row.from.as_str(), site))
                .or_insert_with(BTreeSet::new)
                .insert(&row.to);
        }
    }
    let files: BTreeMap<_, _> = snapshot
        .entities
        .iter()
        .filter_map(|e| Some((&e.key, &e.def.as_ref()?.file)))
        .collect();
    for row in &snapshot.syntax {
        let Some(&file) = files.get(&row.key) else {
            continue;
        };
        let mut stack: Vec<_> = row.outline.iter().flatten().collect();
        while let Some(node) = stack.pop() {
            stack.extend(node.children.iter().flatten());
            if node.k == OutlineKind::Opaque {
                let mut gap = GapRow::new(GapKind::OpaqueRegion, &src);
                gap.keys = Some(vec![row.key.clone()]);
                gap.file = Some(file.clone());
                gap.range = Some(node.range);
                snapshot.gaps.push(gap);
            } else if node.k == OutlineKind::Call && node.target.is_none() {
                let token = node.callee.unwrap_or(node.range);
                let site = Site::new(file, token);
                if node.callee.is_some()
                    && let Some(targets) = refs.get(&(row.key.as_str(), &site))
                {
                    let [sl, sc, el, ec] = token.0;
                    for &target in targets {
                        calls
                            .entry((
                                row.key.clone(),
                                target.clone(),
                                Mechanism::Unknown,
                                Resolution::Declared,
                                src.clone(),
                            ))
                            .or_default()
                            .push(Evidence {
                                file: Some(file.clone()),
                                line: Some(sl),
                                col: Some(sc),
                                end: Some([el, ec]),
                                build: None,
                            });
                    }
                } else {
                    let mut gap = GapRow::new(GapKind::OpenCall, &src);
                    gap.file = Some(file.clone());
                    gap.range = Some(token);
                    snapshot.gaps.push(gap);
                }
            }
        }
    }
}

fn compiler_calls(
    snapshot: &mut Snapshot,
    observations: &[CallEvidence],
    adapter: &str,
    column: &Column<'_>,
    source: Option<(&dyn SourceReader, PositionEncoding)>,
    calls: &mut Calls,
) {
    let src = format!("adapter:{adapter}/calls");
    let index = Anchors::new(&snapshot.entities);
    let builds: BTreeSet<_> = snapshot.scope.builds.iter().map(|b| &b.id).collect();
    let mut unknown = 0;
    let mut sites = BTreeMap::new();
    for obs in observations {
        if !builds.contains(&obs.build) {
            unknown += 1;
            continue;
        }
        let Some(from) = index.resolve(&obs.caller, column) else {
            snapshot
                .gaps
                .push(unanchored(&obs.caller, Layer::Calls, &src));
            continue;
        };
        let Some(to) = index.resolve(&obs.callee, column) else {
            snapshot
                .gaps
                .push(unanchored(&obs.callee, Layer::Calls, &src));
            continue;
        };
        sites
            .entry(obs.site.as_ref().map(|s| s.file.as_str()))
            .or_insert_with(Vec::new)
            .push((from, to, obs));
    }
    let indexed: BTreeSet<_> = snapshot.files.iter().map(|f| f.path.clone()).collect();
    let mut bad = BTreeMap::new();
    for (file, observations) in sites {
        // Only read a site after its build and both endpoints have been accepted.
        let extra = if let Some((p, (reader, encoding))) =
            file.filter(|p| !indexed.contains(*p)).zip(source)
        {
            let bytes = (graph::is_valid_path(p) && reader.locate(p) == Location::Inside)
                .then(|| reader.read(p).ok())
                .flatten();
            let Some(bytes) = bytes else {
                *bad.entry(p.to_owned()).or_default() += observations.len() as u64;
                continue;
            };
            Some((p, bytes, encoding))
        } else {
            None
        };
        let lines = extra
            .as_ref()
            .map(|(_, bytes, encoding)| (LineIndex::new(bytes), *encoding));
        let mut used = false;
        for (from, to, obs) in observations {
            let mut evidence = Evidence {
                file: None,
                line: None,
                col: None,
                end: None,
                build: Some(obs.build.clone()),
            };
            if let Some(site) = &obs.site {
                let col = site.col.unwrap_or(0);
                let byte = match &lines {
                    Some((lines, encoding)) => lines.byte_column(site.line, col, *encoding),
                    None => column(&site.file, site.line, col),
                };
                let Some(byte) = byte else {
                    *bad.entry(site.file.clone()).or_default() += 1;
                    continue;
                };
                evidence.file = Some(site.file.clone());
                evidence.line = Some(site.line);
                evidence.col = site.col.map(|_| byte);
            }
            calls
                .entry((
                    snapshot.entities[from].key.clone(),
                    snapshot.entities[to].key.clone(),
                    obs.mechanism,
                    obs.resolution,
                    src.clone(),
                ))
                .or_default()
                .push(evidence);
            used = true;
        }
        if used && let Some((file, bytes, _)) = extra {
            snapshot.files.push(graph::file_row(file, None, &bytes));
        }
    }
    if unknown > 0 {
        let mut gap = GapRow::new(GapKind::UnknownBuildContext, &src);
        gap.count = Some(unknown);
        gap.layer = Some(Layer::Calls);
        snapshot.gaps.push(gap);
    }
    snapshot.gaps.extend(position_gaps(bad, Layer::Calls, &src));
}

/// Builds the base and both optional layers using the producer's position encoding.
///
/// # Errors
/// Returns the graph decoder's error if the base index cannot be read.
#[expect(
    clippy::too_many_lines,
    reason = "the ordered layer joins and final publication belong together"
)]
pub fn build(
    output: crate::adapter::AdapterOutput,
    sources: &dyn crate::write::SourceReader,
    project_name: &str,
) -> Result<Snapshot, crate::graph::BuildError> {
    let crate::adapter::AdapterOutput {
        mut index,
        manifest,
        context,
        builds,
        mut layers,
        syntax,
        tests,
        identities,
        imports,
        renders,
        impls,
        calls,
        build,
        build_skipped,
        merged,
        inactive,
        unresolved_modules,
        mut gaps,
        ..
    } = output;
    let mut needed: BTreeSet<&str> = syntax
        .iter()
        .map(|fact| fact.anchor.file.as_str())
        .chain(tests.iter().map(|test| test.anchor.file.as_str()))
        .chain(identities.iter().map(|fact| fact.anchor.file.as_str()))
        .chain(imports.iter().map(|fact| fact.file.as_str()))
        .chain(renders.iter().map(|fact| fact.file.as_str()))
        .chain(impls.iter().map(|fact| fact.file.as_str()))
        .chain(
            unresolved_modules
                .iter()
                .chain(&inactive)
                .map(gosanja_schema::position::Site::file),
        )
        .collect();
    let root_files: Vec<String> = build
        .iter()
        .filter_map(|row| match row {
            gosanja_schema::contract::BuildRow::Target(target) => {
                Some(target.root.as_ref()?.anchor.as_ref()?.file.clone())
            }
            gosanja_schema::contract::BuildRow::File(_) => None,
        })
        .collect();
    needed.extend(root_files.iter().map(String::as_str));
    for row in &calls {
        needed.insert(row.caller.file.as_str());
        needed.insert(row.callee.file.as_str());
        if let Some(site) = &row.site {
            needed.insert(&site.file);
        }
    }
    let reader = IndexedSources {
        sources,
        needed,
        bytes: std::cell::RefCell::default(),
    };
    let merged: BTreeSet<String> = merged.into_iter().collect();
    let mut evidence = BTreeMap::new();
    let mut identity_evidence = BTreeMap::new();
    let mut snapshot =
        crate::graph::build_with_tokens(&mut index, &reader, project_name, &merged, |snapshot| {
            let mut tokens = Tokens::default();
            reader.with_columns(manifest.position_encoding, |column| {
                if !unresolved_modules.is_empty() || !inactive.is_empty() {
                    let src = format!("adapter:{}/base", manifest.name);
                    let mut bad = BTreeMap::new();
                    let sites = unresolved_modules
                        .iter()
                        .map(|site| (site, GapKind::UnresolvedModule))
                        .chain(inactive.iter().map(|site| (site, GapKind::SkippedFile)));
                    for (site, kind) in sites {
                        if snapshot
                            .files
                            .binary_search_by(|row| row.path.as_str().cmp(site.file()))
                            .is_err()
                        {
                            if kind == GapKind::SkippedFile {
                                *bad.entry(site.file().to_owned()).or_default() += 1;
                            }
                            continue;
                        }
                        if let Some(range) = convert(site.range(), site.file(), column) {
                            let mut gap = GapRow::new(kind, &src);
                            if kind == GapKind::SkippedFile {
                                gap.code = Some("build-constraint".into());
                            }
                            gap.file = Some(site.file().into());
                            gap.range = Some(range);
                            gap.layer = Some(Layer::Base);
                            snapshot.gaps.push(gap);
                        } else {
                            *bad.entry(site.file().to_owned()).or_default() += 1;
                        }
                    }
                    snapshot.gaps.extend(position_gaps(bad, Layer::Base, &src));
                }
                let applied = apply_syntax_facts(
                    &mut snapshot.entities,
                    &syntax,
                    &tests,
                    &identities,
                    &manifest.name,
                    column,
                    &mut snapshot.gaps,
                );
                snapshot.syntax = applied.rows;
                evidence = applied.tests;
                identity_evidence = applied.identities;
                if !syntax_discarded(snapshot) {
                    tokens =
                        admit_tokens(snapshot, &imports, &renders, &impls, &manifest.name, column);
                }
            });
            tokens
        })?;
    if syntax_discarded(&snapshot) {
        layers.syntax = LayerState::Failed;
        gaps.retain(|g| g.layer != Some(Layer::Syntax));
    }
    snapshot.scope.context = context;
    snapshot.scope.builds = builds;
    snapshot.gaps.extend(gaps);
    reader.with_columns(manifest.position_encoding, |column| {
        crate::build::apply(
            &mut snapshot,
            &mut layers.build,
            crate::build::BuildInput {
                rows: build,
                skipped: build_skipped,
            },
            &evidence,
            &manifest.name,
            column,
        );
    });
    snapshot.scope.layers = layers;
    reader.with_columns(manifest.position_encoding, |column| {
        derive_with_sources(
            &mut snapshot,
            &calls,
            &manifest.name,
            column,
            Some((sources, manifest.position_encoding)),
        );
    });
    if !identity_evidence.is_empty() {
        let src = format!("adapter:{}/syntax", manifest.name);
        // Lookups above still see descriptor names, and folding can remove a member's key.
        for entity in &mut snapshot.entities {
            if let Some(fact) = identity_evidence.get(&entity.key) {
                if let Some(name) = &fact.name {
                    entity.name.clone_from(name);
                    entity.name_src = Some(src.clone());
                }
                entity.key_stability = fact.key_stability;
            }
        }
    }
    snapshot.scope.adapter = Some(AdapterInfo {
        name: manifest.name,
        version: manifest.version,
        contract: manifest.contract,
    });
    Ok(snapshot)
}

fn syntax_discarded(snapshot: &Snapshot) -> bool {
    snapshot
        .gaps
        .iter()
        .any(|g| g.gap == GapKind::FailedLayer && g.layer == Some(Layer::Syntax))
}

// Use exactly the bytes the graph indexed. Only retain files named by adapter positions.
struct IndexedSources<'a> {
    sources: &'a dyn crate::write::SourceReader,
    needed: BTreeSet<&'a str>,
    bytes: std::cell::RefCell<BTreeMap<String, Vec<u8>>>,
}
impl crate::write::SourceReader for IndexedSources<'_> {
    fn locate(&self, path: &str) -> crate::write::Location {
        self.sources.locate(path)
    }
    fn read(&self, path: &str) -> std::io::Result<Vec<u8>> {
        let bytes = self.sources.read(path)?;
        if self.needed.contains(path) {
            self.bytes.borrow_mut().insert(path.into(), bytes.clone());
        }
        Ok(bytes)
    }
}
impl IndexedSources<'_> {
    fn with_columns(
        &self,
        encoding: gosanja_schema::position::PositionEncoding,
        apply: impl FnOnce(&Column<'_>),
    ) {
        let bytes = self.bytes.borrow();
        let indexes: BTreeMap<_, _> = bytes
            .iter()
            .map(|(file, bytes)| (file.as_str(), crate::graph::LineIndex::new(bytes)))
            .collect();
        apply(&|file, line, col| indexes.get(file)?.byte_column(line, col, encoding));
    }
}
