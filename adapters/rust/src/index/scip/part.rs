use ra_ap_hir::Crate;
use ra_ap_ide::{
    Analysis, FileId, FileRange, RootDatabase, StaticIndex, StaticIndexedFile, TextRange, TokenId,
};
use ra_ap_ide_db::line_index;
use ra_ap_vfs::{AbsPath, Vfs};
use rustc_hash::FxHashSet;
use scip::types::{Document, Occurrence, PositionEncoding, SymbolInformation, SymbolRole};

use super::included::{Included, Name};
use super::names::Names;
use super::source::{location, relative_path, scip_range};
use super::symbols::{ScopeProposal, SymbolGenerator, TokenSymbols, information};
use crate::index::files::Calls;

/// Whose view of its files an index part takes.
#[derive(Debug, Clone)]
pub enum View {
    /// For each file that of a crate with a module written in it.
    Any,
    /// The crate's.
    Of(Crate),
    /// The crate's, with the label that its documents and local symbols carry.
    Unit(Crate, String),
}

/// Some files to index together.
#[derive(Debug, Clone)]
pub struct Part {
    pub view: View,
    /// Whether an earlier part has each of `files`, as what another `include!` expands to or as
    /// a module's file.
    pub again: bool,
    /// The calls that the included ones among `files` are indexed for.
    pub calls: Calls,
    pub files: Vec<FileId>,
}

/// Symbol information that the merge has yet to admit: the information, whether it is an
/// inherent impl's, and where it was found.
pub(super) struct Pending {
    pub(super) information: SymbolInformation,
    pub(super) inherent_impl: bool,
    pub(super) location: String,
    pub(super) definition: Option<FileRange>,
    pub(super) enclosing_definition: Option<FileRange>,
}

pub(super) struct ItemOccurrence {
    pub(super) occurrence: usize,
    pub(super) definition: FileRange,
    pub(super) proposal: Option<ScopeProposal>,
}

pub(super) struct IndexedDocument {
    pub(super) file: FileId,
    /// The unit's label, which the document's path starts with.
    pub(super) label: Option<String>,
    /// Whether an earlier document is of the same file.
    pub(super) again: bool,
    pub(super) document: Document,
    pub(super) included: Option<Included>,
    pub(super) pending: Vec<Pending>,
    pub(super) items: Vec<ItemOccurrence>,
}

/// What one part gives: its documents, each with the symbol information still to pass the
/// duplicate check, and the symbols its files refer to and do not define.
pub(super) struct Output {
    pub excluded: super::Excluded,
    pub(super) unit: bool,
    pub(super) documents: Vec<IndexedDocument>,
    pub(super) externals: Vec<(FileId, SymbolInformation, TextRange)>,
}

pub(super) fn index_part(
    analysis: &Analysis,
    db: &RootDatabase,
    vfs: &Vfs,
    root: &AbsPath,
    part: &Part,
    names: &Names<'_>,
) -> Output {
    let (krate, label) = match &part.view {
        View::Any => (None, None),
        View::Of(krate) => (Some(*krate), None),
        View::Unit(krate, label) => (Some(*krate), Some(label)),
    };
    let mut si = match krate {
        Some(krate) => {
            let include = |file| part.calls.get(file).map(|call| call.id);
            let files = part.files.iter().map(|file| (*file, include(file)));
            StaticIndex::compute_files_in_crate(analysis, krate, files)
        }
        None => StaticIndex::compute_files(analysis, &part.files, false),
    };

    let excluded = super::Excluded::filter(analysis, db, vfs, root, krate, &mut si.files);
    let files = std::mem::take(&mut si.files);
    let mut reader = Reader {
        db,
        vfs,
        root,
        part,
        label,
        si: &si,
        symbols: SymbolGenerator::new(names),
        referenced: FxHashSet::default(),
        emitted: FxHashSet::default(),
    };
    let documents = files
        .into_iter()
        .filter_map(|file| reader.document(file))
        .collect();
    Output {
        excluded,
        unit: label.is_some(),
        documents,
        externals: reader.undefined(),
    }
}

/// Turns the analyser's tokens of a part's files into documents.
struct Reader<'a, 'n> {
    db: &'a RootDatabase,
    vfs: &'a Vfs,
    root: &'a AbsPath,
    part: &'a Part,
    label: Option<&'a String>,
    si: &'a StaticIndex<'a>,
    symbols: SymbolGenerator<'n>,
    /// Tokens that an occurrence refers to.
    referenced: FxHashSet<TokenId>,
    /// Tokens whose information is with a document.
    emitted: FxHashSet<TokenId>,
}

impl Reader<'_, '_> {
    fn document(&mut self, file: StaticIndexedFile) -> Option<IndexedDocument> {
        let StaticIndexedFile {
            file_id, tokens, ..
        } = file;
        self.symbols.local_count = 0;
        let path = relative_path(self.vfs, self.root, file_id)?;
        let lines = line_index(self.db, file_id);
        let path = match self.label {
            Some(label) => format!("{label}/{path}"),
            None => path,
        };
        let mut occurrences = Vec::new();
        let mut pending = Vec::new();
        let mut items = Vec::new();
        let mut names = Vec::new();

        let whole = TextRange::up_to(lines.len());
        for (range, id) in tokens {
            let token = self.si.tokens.get(id).expect("a token of this index");
            let definition = token.definition == Some(FileRange { file_id, range });
            // The analyser names the module of a file over the whole of its text. The module of
            // an included file is written in another one.
            if range == whole && !definition {
                continue;
            }
            // A token without a moniker has no symbol to give an occurrence.
            let Some(TokenSymbols {
                symbol,
                enclosing_symbol,
                inherent_impl,
                proposal,
                enclosing_definition,
            }) = self.symbols.of(id, token)
            else {
                continue;
            };
            let defined_here = token.definition.is_some_and(|def| def.file_id == file_id);
            if defined_here {
                if self.emitted.insert(id) {
                    pending.push(Pending {
                        information: information(symbol.clone(), enclosing_symbol, token),
                        inherent_impl,
                        location: location(&path, lines, range),
                        definition: token.definition,
                        enclosing_definition,
                    });
                }
            } else {
                self.referenced.insert(id);
            }
            let body = token
                .definition_body
                .filter(|body| body.file_id == file_id)
                .map(|body| body.range);
            if !symbol.starts_with("local ") {
                if let Some(site) = token.definition {
                    items.push(ItemOccurrence {
                        occurrence: occurrences.len(),
                        definition: site,
                        proposal,
                    });
                }
                names.push(Name {
                    occurrence: occurrences.len(),
                    range,
                    definition,
                    body,
                });
            }
            occurrences.push(Occurrence {
                range: scip_range(lines, range),
                symbol,
                symbol_roles: if definition {
                    SymbolRole::Definition as i32
                } else {
                    0
                },
                enclosing_range: body.map_or_else(Vec::new, |body| scip_range(lines, body)),
                ..Occurrence::default()
            });
        }
        if occurrences.is_empty() {
            return None;
        }
        let call = self.part.calls.get(&file_id);
        Some(IndexedDocument {
            file: file_id,
            label: self.label.cloned(),
            again: self.part.again,
            included: call.map(|call| Included::new(*call, &names)),
            document: Document {
                relative_path: path,
                language: "rust".to_owned(),
                occurrences,
                position_encoding: PositionEncoding::UTF8CodeUnitOffsetFromLineStart.into(),
                ..Document::default()
            },
            pending,
            items,
        })
    }

    /// The symbols that the files refer to and do not define, with where each is defined.
    fn undefined(mut self) -> Vec<(FileId, SymbolInformation, TextRange)> {
        let mut externals = Vec::new();
        for id in self.referenced.difference(&self.emitted) {
            let token = self.si.tokens.get(*id).expect("a token of this index");
            let Some(definition) = token.definition else {
                continue;
            };
            let TokenSymbols {
                symbol,
                enclosing_symbol,
                ..
            } = self
                .symbols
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
}
