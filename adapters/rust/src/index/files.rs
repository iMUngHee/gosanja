//! The files that an index covers: those that the project's modules are written in, and those
//! that the modules take in with `include!`, which the analyser's own lists leave out.

use std::collections::BTreeSet;
use std::fs;

use ra_ap_hir::{Crate, MacroCallId, Semantics, attach_db, included_path};
use ra_ap_ide::{
    AnalysisHost, FileId, FileRange, RootDatabase, StaticIndex, VendoredLibrariesConfig,
};
use ra_ap_ide_db::base_db::SourceDatabase as _;
use ra_ap_syntax::{AstNode, Edition, SourceFile, SyntaxKind, TextRange, ast};
use ra_ap_vfs::{AbsPathBuf, Vfs, VfsPath};
use rustc_hash::{FxHashMap, FxHashSet};

use super::scip::source::relative_path;
use crate::path::document;

/// An `include!` that takes a file in.
#[derive(Debug, Clone, Copy)]
pub struct Call {
    pub id: MacroCallId,
    /// Its argument, which names the file.
    pub at: FileRange,
    /// The call that takes in the file it is written in, unless that is a module's.
    pub within: Option<MacroCallId>,
}

/// The calls that included files are indexed for.
pub type Calls = FxHashMap<FileId, Call>;

/// Files of one crate, each once.
pub(super) struct Compiled {
    pub(super) krate: Crate,
    pub(super) files: Vec<FileId>,
    /// Those of the included ones among `files`.
    pub(super) calls: Calls,
    /// Whether each of `files` is indexed for another call or as a module's file too.
    pub(super) again: bool,
}

/// The files of the whole project.
pub(super) struct Files {
    /// Those that a module is written in, each to be indexed as one of its crates sees it.
    pub(super) modules: Vec<FileId>,
    /// What else the crates have: files that a module of another crate is written in too, and
    /// included ones.
    pub(super) others: Vec<Compiled>,
    /// Included files that name something and are not indexed for each call.
    pub(super) unread: BTreeSet<String>,
}

impl Files {
    pub(super) fn of(host: &AnalysisHost, vfs: &Vfs, root: &AbsPathBuf) -> Self {
        let analysis = host.analysis();
        let path = root.clone().into();
        let modules = StaticIndex::files_to_index(&analysis, local(&path));
        let crates = StaticIndex::crate_files(&analysis, local(&path));
        let mut includes = Includes::new(host.raw_database(), vfs, root);
        let mut listed = modules.iter().copied().collect();
        let others = attach_db(includes.db, || {
            let sema = Semantics::new(includes.db);
            crates
                .into_iter()
                .flat_map(|(krate, mut files)| {
                    files.retain(|file| sema.first_crate(*file) != Some(krate));
                    let modules = (!files.is_empty()).then(|| Compiled {
                        krate,
                        files,
                        calls: Calls::default(),
                        again: true,
                    });
                    modules.into_iter().chain(includes.of(krate, &mut listed))
                })
                .collect()
        });
        Self {
            modules,
            others,
            unread: includes.unread(),
        }
    }
}

/// The project's crates with all of their files, and the included files that name something
/// and are not indexed for each call.
pub(super) fn by_crate(
    host: &AnalysisHost,
    vfs: &Vfs,
    root: &AbsPathBuf,
) -> (Vec<Compiled>, BTreeSet<String>) {
    let crates = StaticIndex::crate_files(&host.analysis(), local(&root.clone().into()));
    let mut includes = Includes::new(host.raw_database(), vfs, root);
    let crates = attach_db(includes.db, || {
        crates
            .into_iter()
            .flat_map(|(krate, files)| {
                let mut listed = files.iter().copied().collect();
                let modules = Compiled {
                    krate,
                    files,
                    calls: Calls::default(),
                    again: false,
                };
                std::iter::once(modules).chain(includes.of(krate, &mut listed))
            })
            .collect()
    });
    (crates, includes.unread())
}

fn local(root: &VfsPath) -> VendoredLibrariesConfig<'_> {
    VendoredLibrariesConfig::Included {
        workspace_root: root,
    }
}

/// Finds the files under `root` that `include!` takes in. What a build script generates lies
/// elsewhere and has no document.
struct Includes<'a> {
    db: &'a RootDatabase,
    vfs: &'a Vfs,
    root: &'a AbsPathBuf,
    unread: FxHashSet<FileId>,
    /// Files that the analyser does not load, such as those with a name in `.in`.
    unloaded: BTreeSet<AbsPathBuf>,
}

impl<'a> Includes<'a> {
    fn new(db: &'a RootDatabase, vfs: &'a Vfs, root: &'a AbsPathBuf) -> Self {
        Self {
            db,
            vfs,
            root,
            unread: FxHashSet::default(),
            unloaded: BTreeSet::new(),
        }
    }

    /// The file that the call `id` takes in, when the analyser has it.
    fn file(&mut self, id: MacroCallId) -> Option<FileId> {
        if let Some(file) = id.loc(self.db).include_file_id(self.db, id) {
            return Some(file.file_id(self.db));
        }
        let (from, path) = included_path(self.db, id)?;
        let from = self.vfs.file_path(from.file_id(self.db)).as_path()?;
        self.unloaded.insert(from.parent()?.absolutize(path));
        None
    }

    /// What the modules of `krate` that are written in `listed` files take in. The first call
    /// that takes in a file which is not listed adds it to them.
    fn of(&mut self, krate: Crate, listed: &mut FxHashSet<FileId>) -> Vec<Compiled> {
        let db = self.db;
        let mut open: Vec<(FileId, Option<MacroCallId>)> = Vec::new();
        let mut written: FxHashMap<_, Vec<(FileId, Call)>> = FxHashMap::default();
        let mut seen = FxHashSet::default();
        for module in krate.modules(db) {
            let source = module.definition_source_file_id(db).original_file(db);
            let source = source.file_id(db);
            if !listed.contains(&source) {
                continue;
            }
            if seen.insert(source) {
                open.push((source, None));
            }
            for id in module.include_calls(db) {
                let Some(taken) = self.file(id) else {
                    continue;
                };
                if let Some(call) = place(db, id) {
                    let within = (call.at.file_id, call.within);
                    written.entry(within).or_default().push((taken, call));
                } else {
                    self.unread.insert(taken);
                }
            }
        }
        let mut sets: Vec<Compiled> = Vec::new();
        let mut next = 0;
        while let Some(&within) = open.get(next) {
            next += 1;
            let mut calls = written.remove(&within).unwrap_or_default();
            calls.retain(|(taken, _)| relative_path(self.vfs, self.root, *taken).is_some());
            calls.sort_by_key(|(_, call)| call.at.range.start());
            for (taken, call) in calls {
                let first = usize::from(!listed.insert(taken));
                let at = (first..sets.len())
                    .find(|at| !sets[*at].calls.contains_key(&taken))
                    .unwrap_or(sets.len().max(first));
                while sets.len() <= at {
                    sets.push(Compiled {
                        krate,
                        files: Vec::new(),
                        calls: Calls::default(),
                        again: !sets.is_empty(),
                    });
                }
                sets[at].files.push(taken);
                sets[at].calls.insert(taken, call);
                open.push((taken, Some(call.id)));
            }
        }
        // What is left stands in a file that is not read itself.
        self.unread
            .extend(written.into_values().flatten().map(|(taken, _)| taken));
        for id in krate.include_calls_in_items(db) {
            let taken = self.file(id);
            self.unread.extend(taken);
        }
        sets.retain(|set| !set.files.is_empty());
        sets
    }

    fn unread(self) -> BTreeSet<String> {
        let unloaded = self.unloaded.into_iter().filter_map(|file| {
            let path = document(file.strip_prefix(self.root)?.as_str().as_ref())?;
            names_something(&fs::read_to_string(&file).ok()?).then_some(path)
        });
        self.unread
            .into_iter()
            .filter(|file| names_something(self.db.file_text(*file).text(self.db)))
            .filter_map(|file| relative_path(self.vfs, self.root, file))
            .chain(unloaded)
            .collect()
    }
}

/// Where the call `id` is written, unless a macro of the project writes it.
fn place(db: &RootDatabase, id: MacroCallId) -> Option<Call> {
    let node = id.loc(db).to_node(db);
    let within = node.file_id.macro_file();
    if within.is_some_and(|outer| !outer.is_include_macro(db)) {
        return None;
    }
    let argument = ast::MacroCall::cast(node.value.clone())?.token_tree()?;
    let ends = [
        argument.left_delimiter_token()?,
        argument.right_delimiter_token()?,
    ];
    let range = argument
        .syntax()
        .children_with_tokens()
        .filter(|part| !part.kind().is_trivia())
        .filter(|part| part.as_token().is_none_or(|token| !ends.contains(token)))
        .map(|part| part.text_range())
        .reduce(TextRange::cover)?;
    let (at, _) = node.with_value(range).original_node_file_range_opt(db)?;
    Some(Call {
        id,
        at: FileRange {
            file_id: at.file_id.file_id(db),
            range: at.range,
        },
        within,
    })
}

/// Whether `text` holds a name, and not only the numbers and strings of a table.
fn names_something(text: &str) -> bool {
    SourceFile::parse(text, Edition::CURRENT)
        .syntax_node()
        .descendants_with_tokens()
        .any(|element| element.kind() == SyntaxKind::IDENT)
}

#[cfg(test)]
mod tests;
