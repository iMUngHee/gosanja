//! The SCIP index of a loaded project, written a few files at a time.
//!
//! The emission follows rust-analyzer's `crates/rust-analyzer/src/cli/scip.rs` (MIT OR
//! Apache-2.0). A compiler-proven declaration directly in a named function body may add
//! that function's descriptors. A few worker threads index parts of at most [`PART`] files
//! in separate database snapshots. The analyser collects its caches after every batch, so the
//! token data of the whole project is never held at once. One thread merges the results in
//! order and decides whether each symbol's information has been written, so the index does
//! not depend on the number of workers.
//!
//! Two things are not rust-analyzer's, because it decides them over the tokens of the whole
//! project at once. The symbols that are referred to and defined in no indexed file are
//! written in the order of their names, not of a hash. And a local symbol that a second file
//! names is numbered in that file's own count when the two files fall into different parts;
//! a local symbol means something in its own document only, so neither numbering says more.
//!
//! A process indexes one project at a time: two databases indexed at once in one process end
//! in a segmentation fault.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use ra_ap_hir::Crate;
use ra_ap_ide::{
    Analysis, AnalysisHost, FileId, FileRange, LineCol, LineIndex, Moniker, MonikerDescriptorKind,
    MonikerIdentifier, MonikerResult, RootDatabase, StaticIndex, StaticIndexedFile,
    SymbolInformationKind, TextRange, TokenId, TokenStaticData,
};
use ra_ap_ide_db::line_index;
use ra_ap_vfs::{AbsPath, Vfs};
use rustc_hash::{FxHashMap, FxHashSet};
use scip::types::{
    Descriptor, Document, Index, Metadata, Occurrence, Package, PositionEncoding, Signature,
    Symbol, SymbolInformation, SymbolRole, descriptor::Suffix, symbol_information::Kind,
};

/// The most files one part holds, and so the most a worker has in flight.
pub const PART: usize = 25;

/// The most worker threads, whatever the host offers: more gain little time and each adds its
/// part's token data to the peak.
pub const WORKERS: usize = 4;

/// The stack rust-analyzer gives its own threads (`stdx::thread::DEFAULT_STACK_SIZE`).
const STACK: usize = 16 * 1024 * 1024;

/// Some files to index together: as one crate sees them when `unit` names it, with the label
/// its documents and local symbols carry.
#[derive(Debug, Clone)]
pub struct Part {
    pub unit: Option<(Crate, String)>,
    pub files: Vec<FileId>,
}

/// What a finished batch looked like, for a caller that checks the bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Batch {
    /// The files of the batch's parts together.
    pub files: usize,
    /// Threads that indexed at least one part.
    pub workers: usize,
    /// The most files that were being indexed at one moment.
    pub in_flight: usize,
    /// Parts whose token data still existed when the caches were collected.
    pub alive: usize,
}

/// `files` cut into parts of at most [`PART`], in order.
#[must_use]
pub fn parts(unit: Option<&(Crate, String)>, files: &[FileId]) -> Vec<Part> {
    files
        .chunks(PART)
        .map(|files| Part {
            unit: unit.cloned(),
            files: files.to_vec(),
        })
        .collect()
}

/// The names and files that retain their identities when the split index is restored.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SplitScope {
    pub package_names: BTreeMap<String, String>,
    pub documents: BTreeMap<String, BTreeSet<PathBuf>>,
}

impl SplitScope {
    fn canonical<'a>(&self, raw: &'a str) -> Cow<'a, str> {
        let mut fields = raw.splitn(4, ' ');
        if let (Some("rust-analyzer"), Some("cargo"), Some(name), Some(tail)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
            && let Some(package) = self.package_names.get(name)
        {
            return Cow::Owned(format!("rust-analyzer cargo {package} {tail}"));
        }
        Cow::Borrowed(raw)
    }

    fn publishes(&self, root: &AbsPath, path: &str) -> bool {
        if self.documents.is_empty() {
            return true;
        }
        let Some((unit, written)) = path.split_once('/') else {
            return false;
        };
        let root = Path::new(root.as_str());
        self.documents.get(unit).is_some_and(|files| {
            root.join(written).canonicalize().is_ok_and(|path| {
                path.strip_prefix(root)
                    .is_ok_and(|path| files.contains(path))
            })
        })
    }
}

#[derive(Debug)]
pub struct Options<'a> {
    pub metadata: Metadata,
    pub split: &'a SplitScope,
}

/// The index of `parts`, whose files lie under `root`. `observe` is told about each batch
/// after its caches were collected.
///
/// # Panics
/// When a worker thread cannot be started or panics.
pub fn index(
    host: &mut AnalysisHost,
    vfs: &Vfs,
    root: &AbsPath,
    parts: &[Part],
    workers: usize,
    options: Options<'_>,
    observe: &mut dyn FnMut(Batch),
) -> Index {
    let workers = workers.clamp(1, WORKERS);
    let mut merge = Merge::default();
    let mut next = 0;
    while next < parts.len() {
        let mut end = next + 1;
        let mut files = parts[next].files.len();
        while end < parts.len() && files + parts[end].files.len() <= PART * workers {
            files += parts[end].files.len();
            end += 1;
        }
        let batch = &parts[next..end];
        next = end;
        let gauge = Gauge::default();
        for output in run(host, vfs, root, batch, workers, &gauge) {
            merge.add(output);
        }
        host.trigger_garbage_collection();
        observe(Batch {
            files,
            workers: gauge.workers.load(Ordering::Relaxed),
            in_flight: gauge.most.load(Ordering::Relaxed),
            alive: gauge.alive.load(Ordering::Relaxed),
        });
    }
    merge.finish(host.raw_database(), vfs, root, options)
}

/// Counts what a batch has in flight.
#[derive(Default)]
struct Gauge {
    workers: AtomicUsize,
    files: AtomicUsize,
    most: AtomicUsize,
    alive: AtomicUsize,
}

/// One part's token data, counted for as long as it exists.
struct Held<'a> {
    gauge: &'a Gauge,
    files: usize,
}

impl<'a> Held<'a> {
    fn new(gauge: &'a Gauge, files: usize) -> Self {
        let now = gauge.files.fetch_add(files, Ordering::Relaxed) + files;
        gauge.most.fetch_max(now, Ordering::Relaxed);
        gauge.alive.fetch_add(1, Ordering::Relaxed);
        Self { gauge, files }
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.gauge.files.fetch_sub(self.files, Ordering::Relaxed);
        self.gauge.alive.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Indexes the parts of one batch; the outputs are in the parts' order. Every snapshot of the
/// database is gone when this returns.
fn run(
    host: &AnalysisHost,
    vfs: &Vfs,
    root: &AbsPath,
    batch: &[Part],
    workers: usize,
    gauge: &Gauge,
) -> Vec<Output> {
    let cursor = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<Output>>> = batch.iter().map(|_| Mutex::new(None)).collect();
    let work = |analysis: &Analysis, db: &RootDatabase| {
        let mut ran = false;
        while let Some((slot, part)) = slots
            .iter()
            .zip(batch)
            .nth(cursor.fetch_add(1, Ordering::Relaxed))
        {
            if !std::mem::replace(&mut ran, true) {
                gauge.workers.fetch_add(1, Ordering::Relaxed);
            }
            let output = index_part(analysis, db, vfs, root, part, gauge);
            *slot.lock().expect("no worker panicked holding a slot") = Some(output);
        }
    };
    let snapshots: Vec<(Analysis, RootDatabase)> = (0..workers.min(batch.len()))
        .map(|_| (host.analysis(), host.raw_database().clone()))
        .collect();
    std::thread::scope(|scope| {
        for (analysis, db) in snapshots {
            let work = &work;
            std::thread::Builder::new()
                .stack_size(STACK)
                .spawn_scoped(scope, move || work(&analysis, &db))
                .expect("a worker thread starts");
        }
    });
    slots
        .into_iter()
        .map(|slot| {
            slot.into_inner()
                .expect("no worker panicked holding a slot")
                .expect("every part of the batch was indexed")
        })
        .collect()
}

/// Symbol information that the merge has yet to admit: the information, whether it is an
/// inherent impl's, and where it was found.
struct Pending {
    information: SymbolInformation,
    inherent_impl: bool,
    location: String,
    definition: Option<FileRange>,
    enclosing_definition: Option<FileRange>,
}

#[derive(Clone, PartialEq, Eq)]
struct ScopeProposal {
    owner: FileRange,
    owner_symbol: String,
    symbol: String,
}

struct ItemOccurrence {
    occurrence: usize,
    definition: FileRange,
    proposal: Option<ScopeProposal>,
}

struct IndexedDocument {
    file: FileId,
    document: Document,
    pending: Vec<Pending>,
    items: Vec<ItemOccurrence>,
}

/// What one part gives: its documents, each with the symbol information still to pass the
/// duplicate check, and the symbols its files refer to and do not define.
struct Output {
    unit: bool,
    documents: Vec<IndexedDocument>,
    externals: Vec<(FileId, SymbolInformation, TextRange)>,
}

#[expect(
    clippy::too_many_lines,
    reason = "one pass keeps occurrence offsets and symbol information aligned"
)]
fn index_part(
    analysis: &Analysis,
    db: &RootDatabase,
    vfs: &Vfs,
    root: &AbsPath,
    part: &Part,
    gauge: &Gauge,
) -> Output {
    let _held = Held::new(gauge, part.files.len());
    let mut si = match &part.unit {
        Some((krate, _)) => StaticIndex::compute_files_in_crate(analysis, *krate, &part.files),
        None => StaticIndex::compute_files(analysis, &part.files, false),
    };
    let mut output = Output {
        unit: part.unit.is_some(),
        documents: Vec::new(),
        externals: Vec::new(),
    };
    // Tokens that an occurrence refers to, and tokens whose information is with a document.
    let mut referenced: FxHashSet<TokenId> = FxHashSet::default();
    let mut emitted: FxHashSet<TokenId> = FxHashSet::default();
    let mut symbols = SymbolGenerator::default();

    for StaticIndexedFile {
        file_id, tokens, ..
    } in std::mem::take(&mut si.files)
    {
        symbols.local_count = 0;
        let Some(path) = relative_path(vfs, root, file_id) else {
            continue;
        };
        let path = match &part.unit {
            Some((_, unit)) => format!("{unit}/{path}"),
            None => path,
        };
        let lines = line_index(db, file_id);
        let mut occurrences = Vec::new();
        let mut pending = Vec::new();
        let mut items = Vec::new();

        for (range, id) in tokens {
            let token = si.tokens.get(id).expect("a token of this index");
            // A token without a moniker has no symbol to give an occurrence.
            let Some(TokenSymbols {
                symbol,
                enclosing_symbol,
                inherent_impl,
                proposal,
                enclosing_definition,
            }) = symbols.of(id, token)
            else {
                continue;
            };
            let defined_here = token.definition.is_some_and(|def| def.file_id == file_id);
            if defined_here {
                if emitted.insert(id) {
                    pending.push(Pending {
                        information: information(symbol.clone(), enclosing_symbol, token),
                        inherent_impl,
                        location: location(&path, lines, range),
                        definition: token.definition,
                        enclosing_definition,
                    });
                }
            } else {
                referenced.insert(id);
            }
            let definition = token.definition == Some(FileRange { file_id, range });
            if let Some(site) = token.definition
                && !symbol.starts_with("local ")
                && (definition
                    || matches!(
                        token.kind,
                        SymbolInformationKind::Constant
                            | SymbolInformationKind::Function
                            | SymbolInformationKind::StaticVariable
                            | SymbolInformationKind::Method
                            | SymbolInformationKind::StaticMethod
                            | SymbolInformationKind::TraitMethod
                    ))
            {
                items.push(ItemOccurrence {
                    occurrence: occurrences.len(),
                    definition: site,
                    proposal,
                });
            }
            let enclosing_range = match token.definition_body {
                Some(body) if body.file_id == file_id => scip_range(lines, body.range),
                _ => Vec::new(),
            };
            occurrences.push(Occurrence {
                range: scip_range(lines, range),
                symbol,
                symbol_roles: if definition {
                    SymbolRole::Definition as i32
                } else {
                    0
                },
                enclosing_range,
                ..Occurrence::default()
            });
        }
        if occurrences.is_empty() {
            continue;
        }
        output.documents.push(IndexedDocument {
            file: file_id,
            document: Document {
                relative_path: path,
                language: "rust".to_owned(),
                occurrences,
                position_encoding: PositionEncoding::UTF8CodeUnitOffsetFromLineStart.into(),
                ..Document::default()
            },
            pending,
            items,
        });
    }

    output.externals = undefined(&si, &mut symbols, &referenced, &emitted);
    output
}

/// The symbols that a part's files refer to and do not define, with where each is defined.
fn undefined(
    si: &StaticIndex<'_>,
    symbols: &mut SymbolGenerator,
    referenced: &FxHashSet<TokenId>,
    emitted: &FxHashSet<TokenId>,
) -> Vec<(FileId, SymbolInformation, TextRange)> {
    let mut externals = Vec::new();
    for id in referenced.difference(emitted) {
        let token = si.tokens.get(*id).expect("a token of this index");
        let Some(definition) = token.definition else {
            continue;
        };
        let TokenSymbols {
            symbol,
            enclosing_symbol,
            ..
        } = symbols
            .of(*id, token)
            .expect("a referenced token has a symbol");
        if symbol.starts_with("local ") {
            continue;
        }
        externals.push((
            definition.file_id,
            information(symbol, enclosing_symbol, token),
            definition.range,
        ));
    }
    externals
}

/// The parts' results put together in order.
#[derive(Default)]
struct Merge {
    documents: Vec<IndexedDocument>,
    files: HashSet<FileId>,
    /// Symbols that are not local and whose information was written.
    written: HashSet<String>,
    /// Symbols some file refers to without defining.
    externals: Vec<(FileId, SymbolInformation, TextRange)>,
    sighted: HashSet<String>,
    duplicates: Vec<(String, String)>,
    /// Whether any part was a crate's view of its files.
    units: bool,
}

impl Merge {
    fn add(&mut self, output: Output) {
        self.units |= output.unit;
        for document in output.documents {
            assert!(
                self.files.insert(document.file) || self.units,
                "a file is indexed once unless several crates compile it"
            );
            self.documents.push(document);
        }
        for external in output.externals {
            if self.sighted.insert(external.1.symbol.clone()) {
                self.externals.push(external);
            }
        }
    }

    fn finish(
        mut self,
        db: &RootDatabase,
        vfs: &Vfs,
        root: &AbsPath,
        options: Options<'_>,
    ) -> Index {
        let published: Vec<bool> = self
            .documents
            .iter()
            .map(|doc| options.split.publishes(root, &doc.document.relative_path))
            .collect();
        let scoped = scoped_symbols(&self.documents, &published, options.split);
        let mut documents = Vec::with_capacity(self.documents.len());
        for (part, published) in self.documents.into_iter().zip(published) {
            let IndexedDocument {
                mut document,
                pending,
                items,
                ..
            } = part;
            if published {
                for item in items {
                    rewrite(
                        &scoped,
                        options.split,
                        &mut document.occurrences[item.occurrence].symbol,
                        Some(item.definition),
                    );
                }
            }
            for Pending {
                mut information,
                inherent_impl,
                location,
                definition,
                enclosing_definition,
            } in pending
            {
                let local = information.symbol.starts_with("local ");
                if published {
                    if local {
                        rewrite(
                            &scoped,
                            options.split,
                            &mut information.enclosing_symbol,
                            enclosing_definition,
                        );
                    } else {
                        rewrite(&scoped, options.split, &mut information.symbol, definition);
                    }
                }
                if !local && !self.written.insert(information.symbol.clone()) {
                    // Inherent impls of one type share a symbol; only the first one's
                    // information is written. Any other repeat is kept and reported.
                    if inherent_impl {
                        continue;
                    }
                    self.duplicates.push((location, information.symbol.clone()));
                }
                document.symbols.push(information);
            }
            documents.push(document);
        }
        self.externals
            .sort_by(|one, other| one.1.symbol.cmp(&other.1.symbol));
        let mut external_symbols = Vec::new();
        for (file, information, range) in self.externals {
            if self.files.contains(&file) {
                continue;
            }
            let Some(path) = relative_path(vfs, root, file) else {
                continue;
            };
            if !self.written.insert(information.symbol.clone()) {
                self.duplicates.push((
                    location(&path, line_index(db, file), range),
                    information.symbol.clone(),
                ));
            }
            external_symbols.push(information);
        }
        if !self.duplicates.is_empty() {
            eprintln!("symbols that more than one definition carries:");
            for (location, symbol) in &self.duplicates {
                eprintln!("{location}: {symbol}");
            }
        }
        Index {
            metadata: Some(options.metadata).into(),
            documents,
            external_symbols,
            ..Index::default()
        }
    }
}

type ItemIdentity = (String, FileRange);

fn scoped_symbols(
    documents: &[IndexedDocument],
    published: &[bool],
    split: &SplitScope,
) -> FxHashMap<ItemIdentity, String> {
    let mut definitions = FxHashMap::<String, Vec<FileRange>>::default();
    let mut observed = FxHashMap::<ItemIdentity, Option<ScopeProposal>>::default();
    for (doc, _) in documents.iter().zip(published).filter(|(_, keep)| **keep) {
        for item in &doc.items {
            let occurrence = &doc.document.occurrences[item.occurrence];
            let before = split.canonical(&occurrence.symbol).into_owned();
            if occurrence.symbol_roles == SymbolRole::Definition as i32 {
                let sites = definitions.entry(before.clone()).or_default();
                if !sites.contains(&item.definition) {
                    sites.push(item.definition);
                }
            }
            let proposal = item.proposal.as_ref().map(|proposal| ScopeProposal {
                owner: proposal.owner,
                owner_symbol: split.canonical(&proposal.owner_symbol).into_owned(),
                symbol: split.canonical(&proposal.symbol).into_owned(),
            });
            // A later observation cannot restore a proposal lost to disagreement.
            observed
                .entry((before, item.definition))
                .and_modify(|first| {
                    if *first != proposal {
                        *first = None;
                    }
                })
                .or_insert(proposal);
        }
    }
    let mut contenders = FxHashMap::<String, Option<ItemIdentity>>::default();
    for ((before, site), proposal) in observed {
        let Some(proposal) = proposal else { continue };
        if definitions.get(&proposal.owner_symbol).map(Vec::as_slice) != Some(&[proposal.owner])
            || !definitions
                .get(&before)
                .is_some_and(|sites| sites.contains(&site))
            || definitions.contains_key(&proposal.symbol)
        {
            continue;
        }
        contenders
            .entry(proposal.symbol)
            .and_modify(|first| *first = None)
            .or_insert(Some((before, site)));
    }
    contenders
        .into_iter()
        .filter_map(|(after, before)| Some((before?, after)))
        .collect()
}

fn rewrite(
    scoped: &FxHashMap<ItemIdentity, String>,
    split: &SplitScope,
    raw: &mut String,
    site: Option<FileRange>,
) {
    let Some(site) = site else { return };
    let before = split.canonical(raw);
    let Some(after) = scoped.get(&(before.into_owned(), site)) else {
        return;
    };
    // Keep the document's unit name until the parent process restores the published name.
    let old_descriptors = raw
        .splitn(5, ' ')
        .nth(4)
        .expect("a global SCIP symbol has descriptors");
    let new_descriptors = after
        .splitn(5, ' ')
        .nth(4)
        .expect("a qualified SCIP symbol has descriptors");
    raw.truncate(raw.len() - old_descriptors.len());
    raw.push_str(new_descriptors);
}

fn information(
    symbol: String,
    enclosing_symbol: Option<String>,
    token: &TokenStaticData,
) -> SymbolInformation {
    let signature_documentation = token.signature.clone().map(|text| {
        let mut signature = Signature {
            language: "rust".to_owned(),
            text,
            ..Signature::default()
        };
        // rust-analyzer writes a signature as a document and gives it the position encoding,
        // a field a signature does not declare. It is written all the same, so that the
        // bytes are those of the stock analyser's index.
        signature.special_fields.mut_unknown_fields().add_varint(
            POSITION_ENCODING_FIELD,
            PositionEncoding::UTF8CodeUnitOffsetFromLineStart as u64,
        );
        signature
    });
    SymbolInformation {
        symbol,
        documentation: token
            .documentation
            .iter()
            .map(|doc| doc.as_str().to_owned())
            .collect(),
        kind: kind(token.kind).into(),
        display_name: token.display_name.clone().unwrap_or_default(),
        signature_documentation: signature_documentation.into(),
        enclosing_symbol: enclosing_symbol.unwrap_or_default(),
        ..SymbolInformation::default()
    }
}

/// `Document.position_encoding`'s field number in the SCIP schema.
const POSITION_ENCODING_FIELD: u32 = 6;

fn relative_path(vfs: &Vfs, root: &AbsPath, file: FileId) -> Option<String> {
    Some(
        vfs.file_path(file)
            .as_path()?
            .strip_prefix(root)?
            .as_str()
            .to_owned(),
    )
}

/// A range as SCIP writes it: three numbers when it stays on one line, four otherwise.
fn scip_range(lines: &LineIndex, range: TextRange) -> Vec<i32> {
    let LineCol { line, col } = lines.line_col(range.start());
    let end = lines.line_col(range.end());
    let number = |value: u32| i32::try_from(value).expect("a position that fits SCIP's range");
    if line == end.line {
        vec![number(line), number(col), number(end.col)]
    } else {
        vec![number(line), number(col), number(end.line), number(end.col)]
    }
}

fn location(path: &str, lines: &LineIndex, range: TextRange) -> String {
    let start = lines.line_col(range.start());
    let end = lines.line_col(range.end());
    format!(
        "{path}:{}:{}-{}:{}",
        start.line, start.col, end.line, end.col
    )
}

fn kind(kind: SymbolInformationKind) -> Kind {
    match kind {
        SymbolInformationKind::AssociatedType => Kind::AssociatedType,
        SymbolInformationKind::Attribute => Kind::Attribute,
        SymbolInformationKind::Constant => Kind::Constant,
        SymbolInformationKind::Enum => Kind::Enum,
        SymbolInformationKind::EnumMember => Kind::EnumMember,
        SymbolInformationKind::Field => Kind::Field,
        SymbolInformationKind::Function => Kind::Function,
        SymbolInformationKind::Macro => Kind::Macro,
        SymbolInformationKind::Method => Kind::Method,
        SymbolInformationKind::Module => Kind::Module,
        SymbolInformationKind::Parameter => Kind::Parameter,
        SymbolInformationKind::SelfParameter => Kind::SelfParameter,
        SymbolInformationKind::StaticMethod => Kind::StaticMethod,
        SymbolInformationKind::StaticVariable => Kind::StaticVariable,
        SymbolInformationKind::Struct => Kind::Struct,
        SymbolInformationKind::Trait => Kind::Trait,
        SymbolInformationKind::TraitMethod => Kind::TraitMethod,
        SymbolInformationKind::Type => Kind::Type,
        SymbolInformationKind::TypeAlias => Kind::TypeAlias,
        SymbolInformationKind::TypeParameter => Kind::TypeParameter,
        SymbolInformationKind::Union => Kind::Union,
        SymbolInformationKind::Variable => Kind::Variable,
    }
}

#[derive(Clone)]
struct TokenSymbols {
    symbol: String,
    /// The definition around this one, when the symbol is local.
    enclosing_symbol: Option<String>,
    /// Inherent impls of one type are not told apart by their symbols.
    inherent_impl: bool,
    proposal: Option<ScopeProposal>,
    enclosing_definition: Option<FileRange>,
}

/// The symbol of each token of one part; local symbols are numbered within a document.
#[derive(Default)]
struct SymbolGenerator {
    known: FxHashMap<TokenId, Option<TokenSymbols>>,
    local_count: usize,
}

impl SymbolGenerator {
    fn of(&mut self, id: TokenId, token: &TokenStaticData) -> Option<TokenSymbols> {
        let local_count = &mut self.local_count;
        self.known
            .entry(id)
            .or_insert_with(|| {
                Some(match token.moniker.as_ref()? {
                    MonikerResult::Moniker(moniker) => TokenSymbols {
                        symbol: scip::symbol::format_symbol(symbol(moniker)),
                        enclosing_symbol: None,
                        proposal: scope_proposal(moniker, token),
                        enclosing_definition: None,
                        // An inherent impl is `impl#[SelfType]`.
                        inherent_impl: matches!(
                            &*moniker.identifier.description,
                            [.., descriptor, _]
                                if descriptor.desc == MonikerDescriptorKind::Type
                                    && descriptor.name == "impl"
                        ),
                    },
                    MonikerResult::Local { enclosing_moniker } => {
                        let local = Symbol::new_local(*local_count);
                        *local_count += 1;
                        TokenSymbols {
                            symbol: scip::symbol::format_symbol(local),
                            enclosing_symbol: enclosing_moniker
                                .as_ref()
                                .map(symbol)
                                .map(scip::symbol::format_symbol),
                            inherent_impl: false,
                            proposal: None,
                            enclosing_definition: token
                                .lexical_parent
                                .as_ref()
                                .map(|(site, _)| *site),
                        }
                    }
                })
            })
            .clone()
    }
}

fn scope_proposal(item: &Moniker, token: &TokenStaticData) -> Option<ScopeProposal> {
    let (owner_site, owner) = token.lexical_parent.as_ref()?;
    let item_symbol = symbol(item);
    let mut parent = symbol(owner);
    if parent.package != item_symbol.package {
        return None;
    }
    let owner_symbol = scip::symbol::format_symbol(parent.clone());
    parent
        .descriptors
        .push(item_symbol.descriptors.into_iter().last()?);
    Some(ScopeProposal {
        owner: *owner_site,
        owner_symbol,
        symbol: scip::symbol::format_symbol(parent),
    })
}

fn symbol(moniker: &Moniker) -> Symbol {
    Symbol {
        scheme: "rust-analyzer".into(),
        package: Some(Package {
            manager: "cargo".to_owned(),
            name: moniker.package_information.name.clone(),
            version: moniker
                .package_information
                .version
                .clone()
                .unwrap_or_else(|| ".".to_owned()),
            ..Package::default()
        })
        .into(),
        descriptors: descriptors(&moniker.identifier),
        ..Symbol::default()
    }
}

fn descriptors(identifier: &MonikerIdentifier) -> Vec<Descriptor> {
    identifier
        .description
        .iter()
        .map(|descriptor| Descriptor {
            name: descriptor.name.clone(),
            suffix: match descriptor.desc {
                MonikerDescriptorKind::Namespace => Suffix::Namespace,
                MonikerDescriptorKind::Type => Suffix::Type,
                MonikerDescriptorKind::Term => Suffix::Term,
                MonikerDescriptorKind::Method => Suffix::Method,
                MonikerDescriptorKind::TypeParameter => Suffix::TypeParameter,
                MonikerDescriptorKind::Parameter => Suffix::Parameter,
                MonikerDescriptorKind::Macro => Suffix::Macro,
                MonikerDescriptorKind::Meta => Suffix::Meta,
            }
            .into(),
            ..Descriptor::default()
        })
        .collect()
}

#[cfg(test)]
mod tests;
