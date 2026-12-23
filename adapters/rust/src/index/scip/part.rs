use ra_ap_hir::Crate;
use ra_ap_ide::{
    Analysis, FileId, FileRange, LineCol, LineIndex, RootDatabase, StaticIndex, StaticIndexedFile,
    SymbolInformationKind, TextRange, TokenId,
};
use ra_ap_ide_db::line_index;
use ra_ap_vfs::{AbsPath, Vfs};
use rustc_hash::FxHashSet;
use scip::types::{Document, Occurrence, PositionEncoding, SymbolInformation, SymbolRole};

use super::names::Names;
use super::source::{location, relative_path};
use super::symbols::{ScopeProposal, SymbolGenerator, TokenSymbols, information};

/// Some files to index together: as one crate sees them when `unit` names it, with the label
/// its documents and local symbols carry.
#[derive(Debug, Clone)]
pub struct Part {
    pub unit: Option<(Crate, String)>,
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
    pub(super) document: Document,
    pub(super) pending: Vec<Pending>,
    pub(super) items: Vec<ItemOccurrence>,
}

/// What one part gives: its documents, each with the symbol information still to pass the
/// duplicate check, and the symbols its files refer to and do not define.
pub(super) struct Output {
    pub(super) unit: bool,
    pub(super) documents: Vec<IndexedDocument>,
    pub(super) externals: Vec<(FileId, SymbolInformation, TextRange)>,
}

#[expect(
    clippy::too_many_lines,
    reason = "one pass keeps occurrence offsets and symbol information aligned"
)]
pub(super) fn index_part(
    analysis: &Analysis,
    db: &RootDatabase,
    vfs: &Vfs,
    root: &AbsPath,
    part: &Part,
    names: &Names<'_>,
) -> Output {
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
    let mut symbols = SymbolGenerator::new(names);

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
    symbols: &mut SymbolGenerator<'_>,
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
