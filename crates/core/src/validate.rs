//! Checks a snapshot on disk against the specification.
//!
//! [`read`] is the snapshot reader: it applies the compatibility rules of `spec/README.md`
//! ("What a reader must do") and returns the rows it understood. [`validate`] reads a snapshot
//! as its own schema version and reports every way it departs from `spec/snapshot.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use gosanja_schema::compat::{Refusal, Version};
use gosanja_schema::position::{Range, Site};
use gosanja_schema::snapshot::{
    COMPOSITE_SCHEMA_VERSION, CompositeRows, Def, EntityRow, ExternalRow, FileRow, GapKind, GapRow,
    Layer, LayerState, Manifest, OutlineKind, RelationRow, SnapshotTable, SyntaxRow, TargetRow,
    accept_version, check_composite,
};

use crate::source::SourceReader;
use crate::write::{self, SnapshotFiles};

mod admission;
mod build;
mod sources;
mod token_sites;

pub(crate) use admission::{read_manifest, read_tables};
use sources::FileLines;

/// One way a snapshot departs from the specification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// The snapshot file concerned.
    pub file: &'static str,
    /// One-based line in that file, when one row is concerned.
    pub line: Option<usize>,
    /// A short fixed name for the kind of problem.
    pub code: &'static str,
    /// What was found.
    pub detail: String,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "{}:{line}: {}: {}", self.file, self.code, self.detail),
            None => write!(f, "{}: {}: {}", self.file, self.code, self.detail),
        }
    }
}

/// The rows of a snapshot that a reader understood.
#[derive(Debug, Clone, Default)]
pub struct ReadSnapshot {
    /// `manifest.json`, when it parsed.
    pub manifest: Option<Manifest>,
    /// Rows of `files.jsonl`, with their one-based line numbers.
    pub files: Vec<(usize, FileRow)>,
    /// Rows of `entities.jsonl`.
    pub entities: Vec<(usize, EntityRow)>,
    /// Rows of `externals.jsonl`.
    pub externals: Vec<(usize, ExternalRow)>,
    /// Rows of `relations.jsonl`.
    pub relations: Vec<(usize, RelationRow)>,
    /// Rows of `syntax.jsonl`.
    pub syntax: Vec<(usize, SyntaxRow)>,
    /// Rows of `targets.jsonl`.
    pub targets: Vec<(usize, TargetRow)>,
    /// Rows of `gaps.jsonl`.
    pub gaps: Vec<(usize, GapRow)>,
    /// Rows skipped for a value from a newer minor, or for depending on such a row.
    pub skipped: u64,
    /// Problems found while reading.
    pub diagnostics: Vec<Diagnostic>,
    /// Keys of the rows skipped so far.
    skipped_keys: BTreeSet<String>,
}

impl ReadSnapshot {
    pub(crate) fn is_composite(&self) -> bool {
        self.manifest.as_ref().is_some_and(Manifest::is_composite)
    }

    pub(crate) fn rows(&self) -> Option<CompositeRows<'_>> {
        Some(CompositeRows {
            manifest: self.manifest.as_ref()?,
            files: SnapshotTable::Numbered(&self.files),
            entities: SnapshotTable::Numbered(&self.entities),
            externals: SnapshotTable::Numbered(&self.externals),
            relations: SnapshotTable::Numbered(&self.relations),
            syntax: SnapshotTable::Numbered(&self.syntax),
            targets: SnapshotTable::Numbered(&self.targets),
            gaps: SnapshotTable::Numbered(&self.gaps),
        })
    }
}

/// Refuses a snapshot whose schema version this crate may not read, from its manifest alone.
/// A manifest without a readable version passes here and is diagnosed by [`validate`].
///
/// # Errors
///
/// Returns the [`Refusal`] when the manifest states another schema version.
pub fn check_version(files: &SnapshotFiles) -> Result<(), Refusal> {
    let writer = files
        .manifest
        .as_deref()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(bytes).ok())
        .and_then(|value| value["schema"].as_str()?.parse::<Version>().ok());
    match writer {
        Some(writer) => accept_version(COMPOSITE_SCHEMA_VERSION, writer).map(|_| ()),
        None => Ok(()),
    }
}

/// Reads a snapshot as a reader implementing schema version `reader`.
///
/// # Errors
///
/// Returns the [`Refusal`] when the snapshot's schema version may not be read at all; nothing
/// else is read then.
pub fn read(files: &SnapshotFiles, reader: Version) -> Result<ReadSnapshot, Refusal> {
    let (rows, acceptance) = read_manifest(files, reader)?;
    Ok(read_tables(rows, files, acceptance))
}

#[derive(Debug)]
pub(crate) struct SymbolParts {
    pub package: (String, String),
    pub version: String,
}

pub(crate) type SymbolIndex = BTreeMap<String, SymbolParts>;

pub(crate) fn symbol_parts(snap: &ReadSnapshot, diagnostics: &mut Vec<Diagnostic>) -> SymbolIndex {
    use crate::identity::{Parsed, parse};
    let symbols = snap
        .entities
        .iter()
        .filter_map(|(line, e)| Some(("entities.jsonl", *line, e.symbol.as_deref()?)))
        .chain(
            snap.externals
                .iter()
                .map(|(line, e)| ("externals.jsonl", *line, e.symbol.as_str())),
        );
    let mut index = SymbolIndex::new();
    for (file, line, symbol) in symbols {
        if index.contains_key(symbol) {
            continue;
        }
        if let Ok(Parsed::Global(parsed)) = parse(symbol) {
            index.insert(
                symbol.to_owned(),
                SymbolParts {
                    package: (parsed.manager, parsed.package),
                    version: parsed.version,
                },
            );
        } else {
            diagnostics.push(Diagnostic {
                file,
                line: Some(line),
                code: "invalid-symbol",
                detail: format!("expected a global SCIP symbol: {symbol}"),
            });
        }
    }
    // Per row, not per symbol: two rows may carry one symbol, and each states its own package.
    for (line, external) in &snap.externals {
        let Some(parts) = index.get(&external.symbol) else {
            continue;
        };
        let package = &external.package;
        let (manager, name) = &parts.package;
        if (&package.manager, &package.name, &package.version) != (manager, name, &parts.version) {
            diagnostics.push(Diagnostic {
                file: "externals.jsonl",
                line: Some(*line),
                code: "package-mismatch",
                detail: format!(
                    "`package` {}:{}:{} is not the symbol's {manager}:{name}:{}",
                    package.manager, package.name, package.version, parts.version
                ),
            });
        }
    }
    index
}

/// Validates a snapshot written with this crate's schema version. With `sources`, the files it
/// records are compared with the source tree as well.
///
/// # Errors
///
/// Returns the [`Refusal`] when the snapshot has another schema version.
pub fn validate(
    files: &SnapshotFiles,
    sources: Option<&dyn SourceReader>,
) -> Result<Vec<Diagnostic>, Refusal> {
    Ok(read_checked(files, sources)?.diagnostics)
}

/// Reads and checks one set of snapshot bytes, returning the rows and any diagnostics.
/// Consumers must check the diagnostics before using the rows.
///
/// # Errors
///
/// Returns the [`Refusal`] when the snapshot has another schema version.
pub fn read_checked(
    files: &SnapshotFiles,
    sources: Option<&dyn SourceReader>,
) -> Result<ReadSnapshot, Refusal> {
    let snapshot = read(files, COMPOSITE_SCHEMA_VERSION)?;
    Ok(checked(snapshot, files, sources).0)
}

pub(crate) fn checked(
    mut snap: ReadSnapshot,
    files: &SnapshotFiles,
    sources: Option<&dyn SourceReader>,
) -> (ReadSnapshot, SymbolIndex) {
    let mut v = Checks {
        diagnostics: std::mem::take(&mut snap.diagnostics),
    };
    v.manifest(&snap);
    v.order(files, &snap);
    let lines = v.files(&snap, sources);
    v.entities(&snap, &lines);
    let symbols = symbol_parts(&snap, &mut v.diagnostics);
    v.identities(&snap);
    v.relations(&snap, &lines);
    v.gaps(&snap, &lines);
    v.layer_diagnostics(&snap);
    token_sites::check(&mut v, &snap);
    v.build(&snap, files, &lines);
    if let Some(rows) = snap.rows().filter(|rows| rows.manifest.is_composite()) {
        v.diagnostics
            .extend(check_composite(&rows).into_iter().map(|issue| Diagnostic {
                file: issue.file,
                line: issue.line,
                code: issue.code,
                detail: issue.detail,
            }));
    }
    let entities: BTreeMap<_, _> = snap
        .entities
        .iter()
        .map(|(_, e)| (e.key.as_str(), e))
        .collect();
    for (line, row) in &snap.syntax {
        let Some(entity) = entities.get(row.key.as_str()) else {
            v.diag(
                "syntax.jsonl",
                *line,
                "dangling-key",
                format!("`key` {} names no entity", row.key),
            );
            continue;
        };
        if entity.decls.is_some() {
            v.diag(
                "syntax.jsonl",
                *line,
                "syntax-on-decls",
                format!(
                    "`key` {} names an entity declared at several sites",
                    row.key
                ),
            );
        } else if let Some(nodes) = &row.outline
            && !crate::outline::valid_names(nodes, entity.def.as_ref().and_then(|d| d.body))
        {
            v.diag(
                "syntax.jsonl",
                *line,
                "invalid-closure-name",
                format!("a closure name of {} has an invalid range", row.key),
            );
        } else if let Some(nodes) = &row.outline
            && let Some(kind) = crate::outline::invalid_target(nodes)
        {
            let key = &row.key;
            let (code, message) = if kind == OutlineKind::Jsx {
                (
                    "invalid-local-jsx-target",
                    format!("a JSX element in {key} has an invalid tag or closure target"),
                )
            } else {
                (
                    "invalid-local-call-target",
                    format!("a local call in {key} has an invalid closure target"),
                )
            };
            v.diag("syntax.jsonl", *line, code, message);
        }
    }
    snap.diagnostics = v.diagnostics;
    (snap, symbols)
}

/// Whether a key ends in a collision member's `~n` suffix.
fn identity_suffix(key: &str) -> bool {
    key.rsplit_once('~')
        .is_some_and(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

struct Checks {
    diagnostics: Vec<Diagnostic>,
}

impl Checks {
    fn diag(&mut self, file: &'static str, line: usize, code: &'static str, detail: String) {
        self.diagnostics.push(Diagnostic {
            file,
            line: Some(line),
            code,
            detail,
        });
    }

    fn entities(&mut self, snap: &ReadSnapshot, lines: &FileLines) {
        let groups: BTreeSet<&str> = snap
            .entities
            .iter()
            .filter(|(_, e)| e.group)
            .map(|(_, e)| e.key.as_str())
            .collect();
        let keys: BTreeSet<&str> = snap.entities.iter().map(|(_, e)| e.key.as_str()).collect();
        for (line, e) in &snap.entities {
            let line = *line;
            if let Some(parent) = &e.parent
                && !keys.contains(parent.as_str())
            {
                self.diag(
                    "entities.jsonl",
                    line,
                    "dangling-key",
                    format!("`parent` {parent} names no entity"),
                );
            }
            if let Some(group) = &e.member_of
                && !groups.contains(group.as_str())
            {
                self.diag(
                    "entities.jsonl",
                    line,
                    "member-of-no-group",
                    format!("`member_of` {group} names no group"),
                );
            }
            for site in e.sites() {
                self.position("entities.jsonl", line, lines, &site.file, site.name);
                if let Some(body) = site.body {
                    self.position("entities.jsonl", line, lines, &site.file, body);
                }
            }
            if let Some(decls) = &e.decls {
                self.decls(line, &e.key, decls);
            }
        }
    }

    /// An entity declared at several sites: two or more sites, sorted by file and name range,
    /// each once, under the symbol's own key. The schema already refuses `decls` beside `def`,
    /// `group`, `member_of` and `virtual`.
    fn decls(&mut self, line: usize, key: &str, decls: &[Def]) {
        if decls.len() < 2 {
            self.diag(
                "entities.jsonl",
                line,
                "decls-too-few",
                format!("`decls` of {key} has {} site, not two or more", decls.len()),
            );
        }
        for pair in decls.windows(2) {
            let [first, second] = [&pair[0], &pair[1]].map(|site| (&site.file, site.name));
            if first == second {
                self.diag(
                    "entities.jsonl",
                    line,
                    "decls-repeated",
                    format!("`decls` of {key} lists {} {:?} twice", first.0, first.1.0),
                );
            } else if first > second {
                self.diag(
                    "entities.jsonl",
                    line,
                    "decls-unsorted",
                    format!("`decls` of {key} is not sorted by file and name"),
                );
            }
        }
        if identity_suffix(key) {
            self.diag(
                "entities.jsonl",
                line,
                "decls-suffixed-key",
                format!("{key} has `decls` and a `~n` suffix"),
            );
        }
    }

    fn identities(&mut self, snap: &ReadSnapshot) {
        let entities: BTreeMap<_, _> = snap
            .entities
            .iter()
            .map(|(line, e)| (e.key.as_str(), (*line, e)))
            .collect();
        let mut finished = BTreeSet::new();
        let mut visiting = BTreeSet::new();
        for &root in entities.keys() {
            let mut stack = vec![(root, false)];
            while let Some((key, leaving)) = stack.pop() {
                if leaving {
                    visiting.remove(key);
                    finished.insert(key);
                } else if !finished.contains(key)
                    && let Some(&(line, e)) = entities.get(key)
                {
                    if visiting.insert(key) {
                        stack.push((key, true));
                        stack.extend(
                            e.parent
                                .iter()
                                .chain(&e.member_of)
                                .map(|next| (next.as_str(), false)),
                        );
                    } else {
                        self.diag(
                            "entities.jsonl",
                            line,
                            "parent-cycle",
                            format!("containment returns to {key}"),
                        );
                    }
                }
            }
        }
    }

    fn relations(&mut self, snap: &ReadSnapshot, lines: &FileLines) {
        let entities: BTreeSet<&str> = snap.entities.iter().map(|(_, e)| e.key.as_str()).collect();
        let externals: BTreeSet<&str> =
            snap.externals.iter().map(|(_, e)| e.key.as_str()).collect();
        for (line, r) in &snap.relations {
            let line = *line;
            if !entities.contains(r.from.as_str()) {
                self.diag(
                    "relations.jsonl",
                    line,
                    "dangling-key",
                    format!("`from` {} names no entity", r.from),
                );
            }
            if !entities.contains(r.to.as_str()) && !externals.contains(r.to.as_str()) {
                self.diag(
                    "relations.jsonl",
                    line,
                    "dangling-key",
                    format!("`to` {} names no entity or external", r.to),
                );
            }
            for Site(file, sl, sc, el, ec) in r.sites.iter().flatten() {
                self.position(
                    "relations.jsonl",
                    line,
                    lines,
                    file,
                    Range::new(*sl, *sc, *el, *ec),
                );
            }
        }
    }

    fn gaps(&mut self, snap: &ReadSnapshot, lines: &FileLines) {
        let keys: BTreeSet<&str> = snap
            .entities
            .iter()
            .map(|(_, e)| e.key.as_str())
            .chain(snap.externals.iter().map(|(_, e)| e.key.as_str()))
            .collect();
        // One `skipped-file` row per distinct file, range and code of a layer; its copies need not be
        // neighbours, since unknown fields take part in the byte order.
        let mut skipped = BTreeMap::new();
        let mut unresolved_modules = BTreeSet::new();
        for (line, g) in &snap.gaps {
            if g.gap == GapKind::SkippedFile {
                let owner = if snap.is_composite() {
                    g.scope.as_deref()
                } else {
                    None
                };
                let first = *skipped
                    .entry((g.layer, &g.file, &g.code, g.range, owner))
                    .or_insert(*line);
                if first != *line {
                    self.diag(
                        "gaps.jsonl",
                        *line,
                        "duplicate-row",
                        format!("the skipped file of line {first} again"),
                    );
                }
            }
            for key in g.keys.iter().flatten() {
                if !keys.contains(key.as_str()) {
                    self.diag(
                        "gaps.jsonl",
                        *line,
                        "dangling-key",
                        format!("`keys` names {key}, which is no row"),
                    );
                }
            }
            if let (Some(file), Some(range)) = (&g.file, g.range) {
                self.position("gaps.jsonl", *line, lines, file, range);
                if g.gap == GapKind::SkippedFile && range.start() == range.end() {
                    self.diag(
                        "gaps.jsonl",
                        *line,
                        "empty-range",
                        "an inactive region has an empty range".into(),
                    );
                }
                if g.gap == GapKind::UnresolvedModule {
                    if range.start() == range.end() {
                        self.diag(
                            "gaps.jsonl",
                            *line,
                            "empty-range",
                            "an unresolved module site has an empty range".into(),
                        );
                    }
                    let owner = if snap.is_composite() {
                        g.scope.as_deref()
                    } else {
                        None
                    };
                    if !unresolved_modules.insert((file, range, owner)) {
                        self.diag(
                            "gaps.jsonl",
                            *line,
                            "duplicate-row",
                            "the unresolved module site was already reported".into(),
                        );
                    }
                }
            }
        }
    }

    /// A `layer-diagnostic` gap against the one scope entry it names: made by the adapter in
    /// its `src`, with the layer present, and written once for a scope, layer and code.
    fn layer_diagnostics(&mut self, snap: &ReadSnapshot) {
        let Some(manifest) = &snap.manifest else {
            return;
        };
        let mut seen = BTreeMap::new();
        for (line, g) in &snap.gaps {
            let (GapKind::LayerDiagnostic, Some(layer), Some(path)) = (g.gap, g.layer, &g.scope)
            else {
                continue;
            };
            let first = *seen.entry((path, layer, &g.code)).or_insert(*line);
            if first != *line {
                self.diag(
                    "gaps.jsonl",
                    *line,
                    "duplicate-row",
                    format!("the layer diagnostic of line {first} again"),
                );
            }
            let mut named = manifest.scopes.iter().filter(|s| {
                if manifest.is_composite() {
                    s.id.as_ref() == Some(path)
                } else {
                    s.path == *path
                }
            });
            let scope = match (named.next(), named.next()) {
                (Some(scope), None) => scope,
                (found, _) => {
                    let (code, count) = match found {
                        None => ("unknown-scope", "no"),
                        Some(_) => ("ambiguous-scope", "more than one"),
                    };
                    self.diag(
                        "gaps.jsonl",
                        *line,
                        code,
                        format!("`scope` {path} names {count} scope of the manifest"),
                    );
                    continue;
                }
            };
            let adapter = scope.adapter.as_ref().map(|a| a.name.as_str());
            let reported_by = g
                .src
                .strip_prefix("adapter:")
                .and_then(|rest| rest.split_once('/'))
                .map(|(name, _)| name);
            if adapter.is_none() || adapter != reported_by {
                self.diag(
                    "gaps.jsonl",
                    *line,
                    "diagnostic-of-another-adapter",
                    format!("`src` {} is not the adapter of scope {path}", g.src),
                );
            }
            let state = match layer {
                Layer::Base => scope.layers.base,
                Layer::Syntax => scope.layers.syntax,
                Layer::Calls => scope.layers.calls,
                Layer::Build => scope.layers.build,
                Layer::Unknown => continue,
            };
            if state != LayerState::Present {
                self.diag(
                    "gaps.jsonl",
                    *line,
                    "diagnostic-outside-its-state",
                    format!(
                        "a diagnostic of layer `{}`, which is {} in scope {path}",
                        write::enum_name(&layer),
                        write::enum_name(&state)
                    ),
                );
            }
        }
    }
}
