//! Builds entities, containment and relations from decoded documents.
//!
//! [`build`] turns one SCIP index into the facts of a snapshot. Source text reaches it only
//! through the [`SourceReader`] it is given. The rules are in `spec/snapshot.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::Read;

use gosanja_schema::position::{PositionEncoding, Range, Site};
use gosanja_schema::snapshot::{
    Decl, Def, EntityRow, ExternalRow, FileRow, GapKind, GapRow, LayerState, Layers, Package,
    Project, RefRole, Rel, RelationRow, Scope, SyntaxRow, TargetRow, Tool,
};
use protobuf::EnumFull;
use scip::types::occurrence::{Typed_enclosing_range, Typed_range};
use scip::types::symbol_information::Kind;
use scip::types::{Document, Occurrence, PositionEncoding as ScipEncoding, SymbolRole};
use sha2::{Digest, Sha256};

use crate::identity::{self, Parsed, Suffix, Symbol};
use crate::scip_stream::{self, DecodeError, Item};
use crate::token_sites::Tokens;
use crate::write::{Location, SourceReader};

/// The facts of one snapshot, before they are sorted and written.
///
/// Rows may be in any order; [`crate::write`] sorts them and computes the counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// Display information about the project.
    pub project: Project,
    /// The one indexed scope.
    pub scope: Scope,
    /// Rows of `files.jsonl`.
    pub files: Vec<FileRow>,
    /// Rows of `entities.jsonl`.
    pub entities: Vec<EntityRow>,
    /// Rows of `externals.jsonl`.
    pub externals: Vec<ExternalRow>,
    /// Rows of `relations.jsonl`.
    pub relations: Vec<RelationRow>,
    /// Rows of `syntax.jsonl`.
    pub syntax: Vec<SyntaxRow>,
    /// Rows of `gaps.jsonl`.
    pub gaps: Vec<GapRow>,
    /// Rows of `targets.jsonl`.
    pub targets: Vec<TargetRow>,
    /// References to local symbols, which are not recorded.
    pub dropped_local_references: u64,
}

/// Why no snapshot could be built from an index.
#[derive(Debug)]
pub enum BuildError {
    /// The index is not valid SCIP.
    Decode(DecodeError),
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Decode(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for BuildError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Decode(e) => Some(e),
        }
    }
}

/// The `path` of the one scope the engine writes.
pub const SCOPE: &str = ".";

const CONTAINMENT: &str = "core:containment";
const IDENTITY: &str = "core:identity";
const REFERENCE_IN_BODY: &str = "core:reference-in-body";

/// Reads a SCIP index and the sources it names and builds the base layer of a snapshot.
///
/// The scope is recorded as `.`, with the indexers named in the index metadata, the base layer
/// present and the other layers absent; an adapter runner amends it.
///
/// # Errors
///
/// Returns [`BuildError::Decode`] when the index is not valid SCIP. Problems with single
/// documents or occurrences are recorded as gaps instead.
pub fn build(
    index: &mut dyn Read,
    sources: &dyn SourceReader,
    project_name: &str,
) -> Result<Snapshot, BuildError> {
    build_with(index, sources, project_name, &BTreeSet::new(), |_| {})
}

/// [`build`], with a step between building the entities and attributing references, and the
/// symbols an adapter declared at several sites (`merged`).
///
/// `before_references` sees the snapshot with its files, entities, externals and the gaps found
/// so far, and no relations. A body it sets on an entity's `def` takes part in ownership, which
/// is how a syntax layer supplies bodies the index lacks. After it, each symbol of `merged`
/// that is a collision group of sites without bodies and without syntax rows becomes one
/// entity with `decls` (`spec/snapshot.md`).
///
/// # Errors
///
/// As [`build`].
pub fn build_with(
    index: &mut dyn Read,
    sources: &dyn SourceReader,
    project_name: &str,
    merged: &BTreeSet<String>,
    before_references: impl FnOnce(&mut Snapshot),
) -> Result<Snapshot, BuildError> {
    build_with_tokens(index, sources, project_name, merged, |snapshot| {
        before_references(snapshot);
        Tokens::default()
    })
}

pub(crate) fn build_with_tokens(
    index: &mut dyn Read,
    sources: &dyn SourceReader,
    project_name: &str,
    merged: &BTreeSet<String>,
    before_references: impl FnOnce(&mut Snapshot) -> Tokens,
) -> Result<Snapshot, BuildError> {
    let mut input = Input::default();
    scip_stream::for_each_item(index, |item| match item {
        Item::Metadata(metadata) => {
            let info = metadata.tool_info.get_or_default();
            input.tools.insert(Tool {
                name: info.name.clone(),
                version: info.version.clone(),
            });
            let name = if info.name.is_empty() {
                "unknown"
            } else {
                info.name.as_str()
            };
            input.src = format!("scip:{name}");
        }
        Item::Document(document) => input.document(&document, sources),
        Item::ExternalSymbol(info) => {
            input.named.insert(info.symbol.clone());
        }
    })
    .map_err(BuildError::Decode)?;
    Ok(input.finish(project_name, merged, before_references))
}

/// An occurrence whose positions were converted to UTF-8 bytes.
#[derive(Debug)]
struct Occ {
    file: String,
    symbol: String,
    roles: i32,
    range: Range,
    /// Only on definitions; an enclosing range elsewhere is ignored.
    enclosing: Option<Range>,
    /// `scip:<tool>` of the metadata that preceded the document.
    src: String,
}

/// `from` implements or overrides `to`, as a document's symbol information states it.
#[derive(Debug)]
struct Implementation {
    from: String,
    to: String,
    /// The path of the document whose symbol information states it.
    file: String,
    /// The name ranges at which that document itself defines `from`. Two documents may share
    /// a path, so the statement is tied to its own document's definitions, not to the path's.
    sites: BTreeSet<Range>,
    src: String,
}

#[derive(Debug)]
struct Input {
    tools: BTreeSet<Tool>,
    /// `scip:<tool>` of the most recent metadata.
    src: String,
    files: BTreeMap<String, FileRow>,
    occurrences: Vec<Occ>,
    implementations: Vec<Implementation>,
    /// Symbol to the `<language>:<kind>` strings any document gave it.
    kinds: BTreeMap<String, BTreeSet<String>>,
    /// Every symbol some input mentions.
    named: BTreeSet<String>,
    /// Documents with a path the convention forbids, by provenance.
    invalid_paths: BTreeMap<String, u64>,
    gaps: BTreeSet<(GapKind, String, String)>,
    out_of_range: BTreeMap<String, (u64, String)>,
}

impl Default for Input {
    fn default() -> Self {
        Self {
            tools: BTreeSet::new(),
            src: "scip:unknown".to_owned(),
            files: BTreeMap::new(),
            occurrences: Vec::new(),
            implementations: Vec::new(),
            kinds: BTreeMap::new(),
            named: BTreeSet::new(),
            invalid_paths: BTreeMap::new(),
            gaps: BTreeSet::new(),
            out_of_range: BTreeMap::new(),
        }
    }
}

impl Input {
    /// Checks location, availability and encoding, in that order, then converts positions.
    fn document(&mut self, document: &Document, sources: &dyn SourceReader) {
        let path = document.relative_path.as_str();
        if !is_valid_path(path) {
            *self.invalid_paths.entry(self.src.clone()).or_default() += 1;
            return;
        }
        let text = match sources.locate(path) {
            Location::Outside => {
                self.gaps.insert((
                    GapKind::DocumentOutsideRoot,
                    path.to_owned(),
                    self.src.clone(),
                ));
                return;
            }
            Location::Inside => match sources.read(path) {
                Ok(text) => text,
                Err(_unavailable) => {
                    self.gaps.insert((
                        GapKind::SourceUnavailable,
                        path.to_owned(),
                        self.src.clone(),
                    ));
                    return;
                }
            },
        };
        let unit = match document.position_encoding.enum_value() {
            Ok(ScipEncoding::UTF8CodeUnitOffsetFromLineStart) => PositionEncoding::Utf8,
            Ok(ScipEncoding::UTF16CodeUnitOffsetFromLineStart) => PositionEncoding::Utf16,
            Ok(ScipEncoding::UTF32CodeUnitOffsetFromLineStart) => PositionEncoding::Utf32,
            Ok(ScipEncoding::UnspecifiedPositionEncoding) | Err(_) => {
                self.gaps.insert((
                    GapKind::UndecodableDocument,
                    path.to_owned(),
                    self.src.clone(),
                ));
                return;
            }
        };
        let lines = LineIndex::new(&text);
        let language = document.language.to_lowercase();
        self.files.entry(path.to_owned()).or_insert_with(|| {
            file_row(
                path,
                (!language.is_empty()).then(|| language.clone()),
                &text,
            )
        });
        let (first_implementation, first_occurrence) =
            (self.implementations.len(), self.occurrences.len());
        for info in &document.symbols {
            self.named.insert(info.symbol.clone());
            for relationship in &info.relationships {
                if relationship.is_implementation {
                    self.named.insert(relationship.symbol.clone());
                    self.implementations.push(Implementation {
                        from: info.symbol.clone(),
                        to: relationship.symbol.clone(),
                        file: path.to_owned(),
                        sites: BTreeSet::new(),
                        src: self.src.clone(),
                    });
                }
            }
            if let Some(kind) = kind_name(&language, info.kind.enum_value()) {
                self.kinds
                    .entry(info.symbol.clone())
                    .or_default()
                    .insert(kind);
            }
        }
        for occurrence in &document.occurrences {
            if occurrence.symbol.is_empty() {
                continue;
            }
            self.named.insert(occurrence.symbol.clone());
            if let Some((range, enclosing)) = convert(occurrence, &lines, unit) {
                self.occurrences.push(Occ {
                    file: path.to_owned(),
                    symbol: occurrence.symbol.clone(),
                    roles: occurrence.symbol_roles,
                    range,
                    enclosing,
                    src: self.src.clone(),
                });
            } else {
                let (count, _) = self
                    .out_of_range
                    .entry(path.to_owned())
                    .or_insert_with(|| (0, self.src.clone()));
                *count += 1;
            }
        }
        self.tie_statements(first_implementation, first_occurrence);
    }

    /// Gives each statement the document made since `first_implementation` the name ranges at
    /// which that document itself, from `first_occurrence` on, defines its `from`.
    fn tie_statements(&mut self, first_implementation: usize, first_occurrence: usize) {
        let defined = &self.occurrences[first_occurrence..];
        for statement in &mut self.implementations[first_implementation..] {
            statement.sites = defined
                .iter()
                .filter(|o| is_definition(o.roles) && o.symbol == statement.from)
                .map(|o| o.range)
                .collect();
        }
    }

    fn finish(
        self,
        project_name: &str,
        merged: &BTreeSet<String>,
        before_references: impl FnOnce(&mut Snapshot) -> Tokens,
    ) -> Snapshot {
        let mut out = Snapshot {
            project: Project {
                name: project_name.to_owned(),
            },
            scope: Scope {
                path: SCOPE.to_owned(),
                adapter: None,
                indexers: self.tools.iter().cloned().collect(),
                layers: Layers {
                    base: LayerState::Present,
                    syntax: LayerState::Absent,
                    calls: LayerState::Absent,
                    build: LayerState::Absent,
                },
                builds: Vec::new(),
            },
            files: self.files.values().cloned().collect(),
            entities: Vec::new(),
            externals: Vec::new(),
            relations: Vec::new(),
            syntax: Vec::new(),
            gaps: Vec::new(),
            targets: Vec::new(),
            dropped_local_references: 0,
        };
        self.document_gaps(&mut out.gaps);
        let graph = Graph::new(&self.occurrences, &self.implementations);
        graph.entities(&self, &mut out);
        let tokens = before_references(&mut out);
        let members = tokens.member_parents(&out.entities);
        let folded = graph.fold(&self, merged, &mut out);
        let token_refs = graph.token_references(&self, &tokens);
        graph.references(&self, &tokens, &token_refs, &mut out);
        graph.implements(&folded, &mut out);
        tokens.impl_relations(
            &members,
            &token_refs.headers,
            &mut out.relations,
            &mut out.gaps,
        );
        out
    }

    /// One row stands for every document whose path the convention forbids; it takes the
    /// first provenance in order.
    fn document_gaps(&self, gaps: &mut Vec<GapRow>) {
        if let Some(src) = self.invalid_paths.keys().next() {
            let mut gap = GapRow::new(GapKind::DocumentOutsideRoot, src.clone());
            gap.count = Some(self.invalid_paths.values().sum());
            gaps.push(gap);
        }
        for (kind, file, src) in &self.gaps {
            let mut gap = GapRow::new(*kind, src.clone());
            gap.file = Some(file.clone());
            gaps.push(gap);
        }
        for (file, (count, src)) in &self.out_of_range {
            let mut gap = GapRow::new(GapKind::PositionOutOfRange, src.clone());
            gap.file = Some(file.clone());
            gap.count = Some(*count);
            gaps.push(gap);
        }
    }
}

/// The `files.jsonl` row of a source file with the given text.
#[must_use]
pub fn file_row(path: &str, language: Option<String>, text: &[u8]) -> FileRow {
    FileRow {
        path: path.to_owned(),
        language,
        bytes: text.len() as u64,
        lines: LineIndex::new(text).count(),
        sha256: hex(&Sha256::digest(text)),
        targets: None,
        test: None,
        constraint: None,
    }
}

/// Whether `path` is a path as `spec/README.md` and `file.schema.json` allow it.
///
/// That is: relative, `/`-separated, no backslash, no empty, `.` or `..` segment, and not
/// starting with a drive letter and a slash. A valid path may still lead outside the root
/// through a link; [`SourceReader::locate`] decides that.
#[must_use]
pub fn is_valid_path(path: &str) -> bool {
    let drive = matches!(path.as_bytes(), [letter, b':', b'/', ..] if letter.is_ascii_alphabetic());
    !drive && !path.contains('\\') && path.split('/').all(|seg| !matches!(seg, "" | "." | ".."))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    use fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(2 * bytes.len()), |mut out, b| {
            // Writing to a String cannot fail.
            let _ = write!(out, "{b:02x}");
            out
        })
}

/// `<language>:<kind>` in lower case, as `kind` in `entities.jsonl` wants it.
fn kind_name(language: &str, kind: Result<Kind, i32>) -> Option<String> {
    let kind = kind.ok().filter(|k| *k != Kind::UnspecifiedKind)?;
    if language.is_empty() || language.contains(':') {
        return None;
    }
    let mut out = format!("{language}:");
    for (i, c) in kind.descriptor().name().chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('-');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    Some(out)
}

/// The lines of a source file, split at `\n`, for converting columns to UTF-8 bytes.
#[derive(Debug)]
pub struct LineIndex<'a> {
    text: &'a [u8],
    lines: Vec<&'a [u8]>,
}

impl<'a> LineIndex<'a> {
    /// Indexes the lines of `text`.
    #[must_use]
    pub fn new(text: &'a [u8]) -> Self {
        Self {
            text,
            lines: text.split(|&b| b == b'\n').collect(),
        }
    }

    /// Lines as `files.jsonl` counts them: a final line without `\n` counts, an empty tail
    /// does not.
    #[must_use]
    pub fn count(&self) -> u64 {
        // `lines` has one more piece than the text has newlines.
        let newlines = self.lines.len() as u64 - 1;
        newlines + u64::from(!self.text.is_empty() && !self.text.ends_with(b"\n"))
    }

    /// The UTF-8 byte column of `col`, counted in `unit`, on `line`; `None` when the position
    /// is past the end of the line or inside a character.
    #[must_use]
    pub fn byte_column(&self, line: u32, col: u32, unit: PositionEncoding) -> Option<u32> {
        let text = *self.lines.get(line as usize)?;
        let col = col as usize;
        if unit == PositionEncoding::Utf8 {
            let on_boundary = text.get(col).is_none_or(|&b| (b & 0xC0) != 0x80);
            return if col <= text.len() && on_boundary {
                u32::try_from(col).ok()
            } else {
                None
            };
        }
        let text = std::str::from_utf8(text).ok()?;
        let mut units = 0;
        for (byte, c) in text.char_indices() {
            if units == col {
                return u32::try_from(byte).ok();
            }
            units += if unit == PositionEncoding::Utf16 {
                c.len_utf16()
            } else {
                1
            };
            if units > col {
                return None;
            }
        }
        if units == col {
            u32::try_from(text.len()).ok()
        } else {
            None
        }
    }

    /// Converts a range counted in `unit` to UTF-8 bytes; `None` when either end is not a
    /// position in the text or the range ends before it starts.
    #[must_use]
    pub fn range(&self, range: Range, unit: PositionEncoding) -> Option<Range> {
        let [sl, sc, el, ec] = range.0;
        let range = Range::new(
            sl,
            self.byte_column(sl, sc, unit)?,
            el,
            self.byte_column(el, ec, unit)?,
        );
        (range.start() <= range.end()).then_some(range)
    }
}

fn legacy(raw: &[i32]) -> Option<[i32; 4]> {
    match *raw {
        [line, start, end] => Some([line, start, line, end]),
        [sl, sc, el, ec] => Some([sl, sc, el, ec]),
        _ => None,
    }
}

fn unsigned(raw: [i32; 4]) -> Option<Range> {
    let [sl, sc, el, ec] = raw.map(|v| u32::try_from(v).ok());
    Some(Range::new(sl?, sc?, el?, ec?))
}

/// Typed ranges first, as `scip.proto` requires, then the deprecated integer arrays.
fn convert(
    o: &Occurrence,
    lines: &LineIndex<'_>,
    unit: PositionEncoding,
) -> Option<(Range, Option<Range>)> {
    let range = match &o.typed_range {
        Some(Typed_range::SingleLineRange(r)) => {
            [r.line, r.start_character, r.line, r.end_character]
        }
        Some(Typed_range::MultiLineRange(r)) => {
            [r.start_line, r.start_character, r.end_line, r.end_character]
        }
        _ => legacy(&o.range)?,
    };
    if !is_definition(o.symbol_roles) {
        return Some((lines.range(unsigned(range)?, unit)?, None));
    }
    let enclosing = match &o.typed_enclosing_range {
        Some(Typed_enclosing_range::SingleLineEnclosingRange(r)) => {
            Some([r.line, r.start_character, r.line, r.end_character])
        }
        Some(Typed_enclosing_range::MultiLineEnclosingRange(r)) => {
            Some([r.start_line, r.start_character, r.end_line, r.end_character])
        }
        _ if o.enclosing_range.is_empty() => None,
        _ => Some(legacy(&o.enclosing_range)?),
    };
    let range = lines.range(unsigned(range)?, unit)?;
    let enclosing = match enclosing {
        Some(raw) => Some(lines.range(unsigned(raw)?, unit)?),
        None => None,
    };
    Some((range, enclosing))
}

const fn is_definition(roles: i32) -> bool {
    roles & SymbolRole::Definition as i32 != 0
}

/// The role bits of a reference, sorted by their names.
fn ref_roles(bits: i32) -> Vec<RefRole> {
    const BITS: [(SymbolRole, RefRole); 6] = [
        (SymbolRole::Import, RefRole::Import),
        (SymbolRole::WriteAccess, RefRole::Write),
        (SymbolRole::ReadAccess, RefRole::Read),
        (SymbolRole::Generated, RefRole::Generated),
        (SymbolRole::Test, RefRole::Test),
        (SymbolRole::ForwardDefinition, RefRole::ForwardDefinition),
    ];
    let mut roles: Vec<RefRole> = BITS
        .iter()
        .filter(|(bit, _)| bits & *bit as i32 != 0)
        .map(|&(_, role)| role)
        .collect();
    roles.sort_by_cached_key(crate::write::enum_name);
    roles
}

/// The definition sites of one symbol, by file and name range, with the body if any and the
/// provenance of the document.
type Observations = BTreeMap<(String, Range), (Option<Range>, String)>;

const IMPORT: i32 = SymbolRole::Import as i32;

#[derive(Default)]
struct TokenReferences<'a> {
    native_imports: BTreeSet<(Site, &'a str, Vec<RefRole>)>,
    headers: BTreeMap<Site, BTreeSet<&'a str>>,
}

#[derive(Default)]
struct RefSites {
    sites: BTreeSet<Site>,
    syntax_imports: BTreeSet<Site>,
}

/// Symbols of the index, sorted into rows.
#[derive(Debug)]
struct Graph<'a> {
    parsed: BTreeMap<&'a str, Symbol<'a>>,
    /// Definitions of symbols that are rows.
    defs: BTreeMap<&'a str, Observations>,
    /// Symbols that are entity rows: definitions and their containers.
    rows: BTreeMap<&'a str, Symbol<'a>>,
    /// Referenced symbols that are not rows, with the first provenance in order.
    externals: BTreeMap<&'a str, (Symbol<'a>, &'a str)>,
    keys: BTreeMap<&'a str, String>,
    implementations: &'a [Implementation],
}

impl<'a> Graph<'a> {
    fn new(occurrences: &'a [Occ], implementations: &'a [Implementation]) -> Self {
        let mut parsed = BTreeMap::new();
        let mentioned = occurrences
            .iter()
            .map(|o| o.symbol.as_str())
            .chain(implementations.iter().map(|i| i.to.as_str()));
        for raw in mentioned {
            if let Ok(Parsed::Global(symbol)) = identity::parse(raw) {
                parsed.entry(raw).or_insert(symbol);
            }
        }
        let mut all_defs: BTreeMap<&str, Observations> = BTreeMap::new();
        for occ in occurrences.iter().filter(|o| is_definition(o.roles)) {
            if parsed.contains_key(occ.symbol.as_str()) {
                let (body, src) = all_defs
                    .entry(occ.symbol.as_str())
                    .or_default()
                    .entry((occ.file.clone(), occ.range))
                    .or_insert_with(|| (None, occ.src.clone()));
                // Repeated observations merge; the larger keeps a body over none, and the
                // smaller provenance is kept so that input order does not matter.
                *body = (*body).max(occ.enclosing);
                if occ.src < *src {
                    src.clone_from(&occ.src);
                }
            }
        }
        // A parameter is a row only as a container, so its own definition makes none.
        let mut rows = BTreeMap::new();
        for &raw in all_defs.keys() {
            let symbol = &parsed[raw];
            if symbol.last().suffix.is_parameter() {
                continue;
            }
            for container in symbol.container_symbols() {
                rows.entry(container.raw()).or_insert(container);
            }
            rows.insert(raw, symbol.clone());
        }
        let defs: BTreeMap<_, _> = all_defs
            .into_iter()
            .filter(|(raw, _)| rows.contains_key(raw))
            .collect();
        let mut externals: BTreeMap<&str, (Symbol<'_>, &str)> = BTreeMap::new();
        let references = occurrences
            .iter()
            .filter(|o| !is_definition(o.roles))
            .map(|o| (o.symbol.as_str(), o.src.as_str()))
            .chain(
                implementations
                    .iter()
                    .map(|i| (i.to.as_str(), i.src.as_str())),
            );
        for (raw, src) in references {
            if let Some(symbol) = parsed.get(raw)
                && !rows.contains_key(raw)
                && !symbol.last().suffix.is_parameter()
            {
                let entry = externals.entry(raw).or_insert((symbol.clone(), src));
                entry.1 = entry.1.min(src);
            }
        }
        let mut keyed = rows.clone();
        keyed.extend(externals.iter().map(|(raw, (s, _))| (*raw, s.clone())));
        let keys = identity::assign_keys(&keyed);
        Self {
            parsed,
            defs,
            rows,
            externals,
            keys,
            implementations,
        }
    }

    fn entities(&self, input: &Input, out: &mut Snapshot) {
        for (&raw, symbol) in &self.rows {
            let key = &self.keys[raw];
            let parent_symbol = symbol.parent();
            let parent_is_type =
                parent_symbol.is_some_and(|p| self.rows[p].last().suffix == Suffix::Type);
            let row = EntityRow {
                key: key.clone(),
                symbol: Some(raw.to_owned()),
                kind: input.kinds.get(raw).and_then(|k| k.first().cloned()),
                role: Some(identity::role(symbol.last().suffix, parent_is_type)),
                name: symbol.last().name.clone(),
                name_src: None,
                key_stability: None,
                parent: parent_symbol.map(|p| self.keys[p].clone()),
                r#virtual: false,
                group: false,
                member_of: None,
                def: None,
                decls: None,
                test: None,
                src: CONTAINMENT.to_owned(),
            };
            let Some(observations) = self.defs.get(raw) else {
                out.entities.push(EntityRow {
                    symbol: input.named.contains(raw).then(|| raw.to_owned()),
                    r#virtual: true,
                    ..row
                });
                continue;
            };
            let definition =
                |key: String,
                 member_of: Option<String>,
                 (file, name): &(String, Range),
                 (body, src): &(Option<Range>, String)| EntityRow {
                    key,
                    member_of,
                    def: Some(Def {
                        file: file.clone(),
                        name: *name,
                        body: *body,
                        body_src: body.map(|_| src.clone()),
                    }),
                    src: src.clone(),
                    ..row.clone()
                };
            if let [(site, body)] = observations.iter().collect::<Vec<_>>()[..] {
                out.entities.push(definition(key.clone(), None, site, body));
                continue;
            }
            let mut gap_keys = vec![key.clone()];
            for (n, (site, body)) in observations.iter().enumerate() {
                let member = format!("{key}~{}", n + 1);
                out.entities
                    .push(definition(member.clone(), Some(key.clone()), site, body));
                gap_keys.push(member);
            }
            out.entities.push(EntityRow {
                kind: None,
                group: true,
                src: IDENTITY.to_owned(),
                ..row
            });
            let mut gap = GapRow::new(GapKind::SymbolCollision, IDENTITY);
            gap.keys = Some(gap_keys);
            out.gaps.push(gap);
        }
        for (&raw, (symbol, src)) in &self.externals {
            out.externals.push(ExternalRow {
                key: self.keys[raw].clone(),
                symbol: raw.to_owned(),
                package: Package {
                    manager: symbol.manager.clone(),
                    name: symbol.package.clone(),
                    version: symbol.version.clone(),
                },
                src: (*src).to_owned(),
            });
        }
    }

    /// Folds each listed symbol that is a collision group into one entity with `decls`, when
    /// no site has a body (from the index or a syntax row) and no syntax row is keyed to a
    /// member. Returns the folded symbols.
    fn fold<'s>(
        &self,
        input: &Input,
        merged: &'s BTreeSet<String>,
        out: &mut Snapshot,
    ) -> BTreeSet<&'s str> {
        let mut folded = BTreeSet::new();
        for raw in merged {
            let Some(observations) = self.defs.get(raw.as_str()) else {
                continue;
            };
            if observations.len() < 2 {
                continue;
            }
            let key = &self.keys[raw.as_str()];
            let members: BTreeSet<String> = out
                .entities
                .iter()
                .filter(|e| e.member_of.as_ref() == Some(key))
                .map(|e| e.key.clone())
                .collect();
            let has_body = out
                .entities
                .iter()
                .filter(|e| members.contains(&e.key))
                .any(|e| e.def.as_ref().is_some_and(|d| d.body.is_some()));
            let has_row = out.syntax.iter().any(|r| members.contains(&r.key));
            if has_body || has_row {
                continue;
            }
            let Some(group) = out.entities.iter().position(|e| &e.key == key && e.group) else {
                continue;
            };
            let src = observations
                .values()
                .map(|(_, src)| src)
                .min()
                .cloned()
                .unwrap_or_default();
            let row = EntityRow {
                kind: input
                    .kinds
                    .get(raw.as_str())
                    .and_then(|k| k.first().cloned()),
                group: false,
                decls: Some(
                    observations
                        .keys()
                        .map(|(file, name)| Decl {
                            file: file.clone(),
                            name: *name,
                        })
                        .collect(),
                ),
                src,
                ..out.entities[group].clone()
            };
            out.entities
                .retain(|e| e.key != *key && !members.contains(&e.key));
            out.entities.push(row);
            out.gaps.retain(|g| {
                !(g.gap == GapKind::SymbolCollision
                    && g.keys.as_ref().and_then(|k| k.first()) == Some(key))
            });
            folded.insert(raw.as_str());
        }
        folded
    }

    /// `implements` rows from the index's relationships, for definitions only. `from` is the
    /// definition in the document that states the relationship and `sites` its name range.
    /// For a folded symbol it is the folded entity and the name ranges of its declarations in
    /// that document.
    fn implements(&self, folded: &BTreeSet<&str>, out: &mut Snapshot) {
        let mut rows: BTreeMap<(String, String, String), BTreeSet<Site>> = BTreeMap::new();
        for imp in self.implementations {
            let (Some(observations), Some(to)) =
                (self.defs.get(imp.from.as_str()), self.target(&imp.to))
            else {
                continue;
            };
            // `from` is the definition in the stating document. In a collision group it is
            // the member defined there, numbered as `entities` numbers members; when that
            // document defines the symbol more than once, the statement cannot be tied to one
            // member, so `from` is the group itself.
            let key = &self.keys[imp.from.as_str()];
            let here: Vec<(usize, &Range)> = observations
                .keys()
                .enumerate()
                .filter(|(_, (file, name))| *file == imp.file && imp.sites.contains(name))
                .map(|(n, (_, name))| (n, name))
                .collect();
            let from = match here[..] {
                [] => continue,
                [(n, _)] if observations.len() > 1 && !folded.contains(imp.from.as_str()) => {
                    format!("{key}~{}", n + 1)
                }
                _ => key.clone(),
            };
            let sites = rows.entry((from, to.clone(), imp.src.clone())).or_default();
            for (_, name) in here {
                sites.insert(Site::new(imp.file.clone(), *name));
            }
        }
        for ((from, to, src), sites) in rows {
            out.relations.push(RelationRow {
                from,
                to,
                rel: Rel::Implements,
                roles: None,
                mechanism: None,
                resolution: None,
                sites: Some(sites.into_iter().collect()),
                syntax_import_sites: None,
                evidence: None,
                src,
            });
        }
    }

    fn token_references<'g>(&'g self, input: &Input, tokens: &Tokens) -> TokenReferences<'g> {
        let headers = tokens.headers();
        let mut observed = TokenReferences::default();
        if tokens.imports.is_empty() && headers.is_empty() {
            return observed;
        }
        for occ in input
            .occurrences
            .iter()
            .filter(|occ| !is_definition(occ.roles))
        {
            let site = Site::new(&occ.file, occ.range);
            let native_import = occ.roles & IMPORT != 0 && tokens.imports.contains(&site);
            let is_header = headers.contains(&site);
            if (native_import || is_header)
                && let Some(target) = self.target(&occ.symbol)
            {
                if is_header {
                    observed
                        .headers
                        .entry(site.clone())
                        .or_default()
                        .insert(target);
                }
                if native_import {
                    observed
                        .native_imports
                        .insert((site, target, ref_roles(occ.roles & !IMPORT)));
                }
            }
        }
        observed
    }

    /// Attributes every reference to the innermost body containing it, using the bodies the
    /// entities hold now.
    fn references(
        &self,
        input: &Input,
        tokens: &Tokens,
        token_refs: &TokenReferences<'_>,
        out: &mut Snapshot,
    ) {
        let mut bodies: BTreeMap<String, Vec<(Range, String)>> = BTreeMap::new();
        for entity in &out.entities {
            if let Some(Def {
                file,
                body: Some(body),
                ..
            }) = &entity.def
            {
                bodies
                    .entry(file.clone())
                    .or_default()
                    .push((*body, entity.key.clone()));
            }
        }
        let owners: BTreeMap<String, Vec<(Range, String)>> = bodies
            .into_iter()
            .map(|(file, list)| {
                let remaining = remaining_bodies(&file, &list, &mut out.gaps);
                (file, remaining)
            })
            .collect();
        let mut refs: BTreeMap<(String, String, Vec<RefRole>), RefSites> = BTreeMap::new();
        let mut unattributed: BTreeMap<&str, u64> = BTreeMap::new();
        for occ in input.occurrences.iter().filter(|o| !is_definition(o.roles)) {
            let Some(target) = self.target(&occ.symbol) else {
                if self.is_local_like(&occ.symbol) {
                    out.dropped_local_references += 1;
                }
                continue;
            };
            // The remaining containing bodies nest strictly, so the innermost starts last
            // and, among equal starts, ends first.
            let owner = owners.get(&occ.file).and_then(|list| {
                list.iter()
                    .filter(|(body, _)| body.contains(occ.range))
                    .max_by_key(|(body, _)| (body.start(), std::cmp::Reverse(body.end())))
            });
            let Some((_, from)) = owner else {
                *unattributed.entry(occ.file.as_str()).or_default() += 1;
                continue;
            };
            let site = Site::new(&occ.file, occ.range);
            let base_roles = ref_roles(occ.roles);
            let mark = occ.roles & IMPORT == 0
                && tokens.imports.contains(&site)
                && !token_refs.native_imports.contains(&(
                    site.clone(),
                    target.as_str(),
                    base_roles.clone(),
                ));
            let mut roles = if mark {
                ref_roles(occ.roles | IMPORT)
            } else {
                base_roles
            };
            if tokens
                .renders
                .get(&site)
                .is_some_and(|symbols| symbols.contains(&occ.symbol))
            {
                roles.push(RefRole::Render);
                roles.sort_by_cached_key(crate::write::enum_name);
            }
            let bucket = refs
                .entry((from.clone(), target.clone(), roles))
                .or_default();
            if mark {
                bucket.syntax_imports.insert(site.clone());
            }
            bucket.sites.insert(site);
        }
        for ((from, to, roles), sites) in refs {
            out.relations.push(RelationRow {
                from,
                to,
                rel: Rel::Ref,
                roles: Some(roles),
                mechanism: None,
                resolution: None,
                sites: Some(sites.sites.into_iter().collect()),
                syntax_import_sites: (!sites.syntax_imports.is_empty())
                    .then(|| sites.syntax_imports.into_iter().collect()),
                evidence: None,
                src: REFERENCE_IN_BODY.to_owned(),
            });
        }
        for (file, count) in unattributed {
            let mut gap = GapRow::new(GapKind::UnattributedReferences, REFERENCE_IN_BODY);
            gap.file = Some(file.to_owned());
            gap.count = Some(count);
            out.gaps.push(gap);
        }
    }

    /// The key a reference to `symbol` points at, if it is a row or an external.
    fn target(&self, symbol: &str) -> Option<&String> {
        if self.rows.contains_key(symbol) || self.externals.contains_key(symbol) {
            self.keys.get(symbol)
        } else {
            None
        }
    }

    /// Locals, and parameters that are not containers, are not rows; references to them are
    /// counted instead.
    fn is_local_like(&self, symbol: &str) -> bool {
        match identity::parse(symbol) {
            Ok(Parsed::Local) => true,
            Ok(Parsed::Global(_)) => self
                .parsed
                .get(symbol)
                .is_some_and(|s| s.last().suffix.is_parameter()),
            Err(_) => false,
        }
    }
}

/// Bodies of one file that take part in ownership. Two bodies of different entities that
/// overlap without one strictly containing the other, identical extents included, are left
/// out. They are reported as `overlapping-bodies`, one row for each distinct set of keys:
/// the keys that share an extent, and the two keys of a pair whose extents differ.
fn remaining_bodies(
    file: &str,
    bodies: &[(Range, String)],
    gaps: &mut Vec<GapRow>,
) -> Vec<(Range, String)> {
    let mut excluded = BTreeSet::new();
    let mut sharing: BTreeMap<Range, BTreeSet<&str>> = BTreeMap::new();
    let mut sets: BTreeSet<BTreeSet<&str>> = BTreeSet::new();
    for (i, (a, ka)) in bodies.iter().enumerate() {
        for (b, kb) in &bodies[i + 1..] {
            if ka == kb {
                continue;
            }
            let pair = [ka.as_str(), kb.as_str()];
            if a == b {
                sharing.entry(*a).or_default().extend(pair);
            } else if a.overlaps_without_nesting(*b) {
                sets.insert(BTreeSet::from(pair));
            } else {
                continue;
            }
            excluded.extend(pair);
        }
    }
    sets.extend(sharing.into_values());
    gaps.extend(sets.into_iter().map(|keys| {
        let mut gap = GapRow::new(GapKind::OverlappingBodies, REFERENCE_IN_BODY);
        gap.file = Some(file.to_owned());
        gap.keys = Some(keys.into_iter().map(str::to_owned).collect());
        gap
    }));
    bodies
        .iter()
        .filter(|(_, key)| !excluded.contains(key.as_str()))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_set_is_reported_once_and_every_body_of_a_left_out_key_is_filtered() {
        let (first, second) = (Range::new(2, 0, 4, 0), Range::new(3, 0, 6, 0));
        let entry = |range, key: &str| (range, key.to_owned());
        let bodies = [
            entry(first, "a"),
            entry(first, "b"),
            entry(second, "a"),
            entry(second, "b"),
            entry(Range::new(8, 0, 8, 5), "a"),
            entry(Range::new(9, 0, 9, 5), "c"),
        ];
        let mut gaps = Vec::new();
        let remaining = remaining_bodies("f", &bodies, &mut gaps);
        assert_eq!(remaining, [entry(Range::new(9, 0, 9, 5), "c")]);
        let keys: Vec<_> = gaps.iter().map(|gap| gap.keys.clone()).collect();
        assert_eq!(keys, [Some(vec!["a".to_owned(), "b".to_owned()])]);
    }

    #[test]
    fn an_undecodable_index_says_so_and_keeps_its_cause() {
        struct Nothing;
        impl SourceReader for Nothing {
            fn locate(&self, _: &str) -> Location {
                Location::Outside
            }
            fn read(&self, _: &str) -> std::io::Result<Vec<u8>> {
                Err(std::io::ErrorKind::NotFound.into())
            }
        }
        let error = build(&mut &[0x0a, 0xff][..], &Nothing, "p").expect_err("truncated");
        assert!(error.to_string().contains("cannot be decoded"), "{error}");
        assert!(std::error::Error::source(&error).is_some());
    }

    #[test]
    fn columns_convert_from_each_unit_to_utf8_bytes() {
        let text = "    [\"🦀\", &empty()]\n".as_bytes();
        let lines = LineIndex::new(text);
        assert_eq!(lines.byte_column(0, 14, PositionEncoding::Utf8), Some(14));
        assert_eq!(lines.byte_column(0, 12, PositionEncoding::Utf16), Some(14));
        assert_eq!(lines.byte_column(0, 11, PositionEncoding::Utf32), Some(14));
        assert_eq!(lines.byte_column(0, 7, PositionEncoding::Utf8), None);
        assert_eq!(lines.byte_column(0, 7, PositionEncoding::Utf16), None);
        assert_eq!(lines.byte_column(0, 99, PositionEncoding::Utf32), None);
        assert_eq!(lines.byte_column(0, 99, PositionEncoding::Utf8), None);
        assert_eq!(lines.byte_column(1, 0, PositionEncoding::Utf8), Some(0));
        assert_eq!(lines.byte_column(2, 0, PositionEncoding::Utf8), None);
        assert_eq!(lines.count(), 1);
        assert_eq!(LineIndex::new(b"a\nb").count(), 2);
        assert_eq!(LineIndex::new(b"").count(), 0);
    }

    #[test]
    fn line_end_is_a_position_in_every_unit() {
        let lines = LineIndex::new("aé\n".as_bytes());
        assert_eq!(lines.byte_column(0, 3, PositionEncoding::Utf8), Some(3));
        assert_eq!(lines.byte_column(0, 2, PositionEncoding::Utf16), Some(3));
        assert_eq!(lines.byte_column(0, 2, PositionEncoding::Utf32), Some(3));
        assert_eq!(lines.byte_column(0, 3, PositionEncoding::Utf16), None);
        assert_eq!(
            lines.range(Range::new(0, 2, 0, 1), PositionEncoding::Utf8),
            None
        );
    }

    #[test]
    fn paths_follow_the_convention() {
        for ok in ["src/a.rs", "a", "a.b/c", "..a"] {
            assert!(is_valid_path(ok), "{ok}");
        }
        for bad in [
            "", "/a", "a//b", "./a", "a/../b", "..", "a\\b", "C:/a", "a/",
        ] {
            assert!(!is_valid_path(bad), "{bad}");
        }
    }

    #[test]
    fn kinds_are_namespaced_kebab_case() {
        assert_eq!(
            kind_name("rust", Ok(Kind::StaticMethod)).as_deref(),
            Some("rust:static-method")
        );
        assert_eq!(
            kind_name("go", Ok(Kind::Function)).as_deref(),
            Some("go:function")
        );
        assert_eq!(kind_name("rust", Ok(Kind::UnspecifiedKind)), None);
        assert_eq!(kind_name("", Ok(Kind::Function)), None);
        assert_eq!(kind_name("go", Err(9999)), None);
    }

    #[test]
    fn roles_are_sorted_by_name() {
        let bits = SymbolRole::WriteAccess as i32
            | SymbolRole::Import as i32
            | SymbolRole::Definition as i32;
        assert_eq!(ref_roles(bits), [RefRole::Import, RefRole::Write]);
        let all = 0x7e;
        assert_eq!(
            ref_roles(all),
            [
                RefRole::ForwardDefinition,
                RefRole::Generated,
                RefRole::Import,
                RefRole::Read,
                RefRole::Test,
                RefRole::Write
            ]
        );
    }
}
