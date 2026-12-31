use std::collections::HashSet;

use ra_ap_ide::{FileId, RootDatabase, TextRange};
use ra_ap_ide_db::line_index;
use ra_ap_vfs::{AbsPath, Vfs};
use scip::types::{Index, SymbolInformation};

use super::included::{self, Placed};
use super::part::{IndexedDocument, Output, Pending};
use super::scope::Options;
use super::scoped::{rewrite, scoped_symbols};
use super::source::{location, relative_path};

/// The parts' results put together in order.
#[derive(Default)]
pub(super) struct Merge {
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
    pub(super) fn add(&mut self, output: Output) {
        self.units |= output.unit;
        for document in output.documents {
            assert!(
                self.files.insert(document.file) || self.units || document.again,
                "a file is indexed once unless several crates or calls take it in"
            );
            self.documents.push(document);
        }
        for external in output.externals {
            if self.sighted.insert(external.1.symbol.clone()) {
                self.externals.push(external);
            }
        }
    }

    pub(super) fn finish(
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
                file,
                label,
                again,
                mut document,
                included,
                pending,
                items,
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
                if again && (local || self.written.contains(&information.symbol)) {
                    continue;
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
            documents.push(Placed {
                document,
                file,
                label,
                included,
            });
        }
        included::place(db, &mut documents);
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
            documents: included::unite(documents),
            external_symbols,
            ..Index::default()
        }
    }
}
