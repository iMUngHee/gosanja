//! The analyser can resolve a name in code the compiler has disabled. Keep those tokens
//! out of this build's facts and report the part another platform may compile.

use std::collections::BTreeSet;
use std::path::Path;

use gosanja_schema::position::Site;
use ra_ap_cfg::{CfgAtom, CfgExpr, CfgOptions};
use ra_ap_hir::Crate;
use ra_ap_ide::{Analysis, FileId, RootDatabase, TextRange};
use ra_ap_ide_db::line_index::{LineIndex, WideEncoding};
use ra_ap_syntax::{AstNode, ast, ast::HasAttrs};
use ra_ap_vfs::AbsPath;
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Excluded {
    pub files: BTreeSet<String>,
    pub regions: BTreeSet<Site>,
    /// Files of this build that `include!` takes in and that are not indexed for each call.
    #[serde(default)]
    pub unread: BTreeSet<String>,
}

// Hold all non-platform atoms fixed. For example, changing the target cannot enable
// all(test, unix) in a crate compiled without test.
fn possible(expr: &CfgExpr, cfg: &CfgOptions, desired: bool) -> bool {
    match expr {
        CfgExpr::Atom(atom) => {
            let platform = match atom {
                CfgAtom::Flag(key) => matches!(key.as_str(), "windows" | "unix"),
                CfgAtom::KeyValue { key, .. } => key.as_str().starts_with("target_"),
            };
            platform || cfg.check_atom(atom) == desired
        }
        CfgExpr::All(items) if desired => items.iter().all(|item| possible(item, cfg, true)),
        CfgExpr::Any(items) if !desired => items.iter().all(|item| possible(item, cfg, false)),
        CfgExpr::Any(items) | CfgExpr::All(items) => {
            items.iter().any(|item| possible(item, cfg, desired))
        }
        CfgExpr::Not(inner) => possible(inner, cfg, !desired),
        CfgExpr::Invalid => false,
    }
}

fn disabled(meta: ast::Meta, cfg: &CfgOptions, conditional: bool) -> bool {
    match meta {
        ast::Meta::CfgMeta(attr) => attr.cfg_predicate().is_some_and(|predicate| {
            let expr = CfgExpr::parse_from_ast(predicate);
            cfg.check(&expr) == Some(false) && (conditional || possible(&expr, cfg, true))
        }),
        ast::Meta::CfgAttrMeta(attr) => attr.cfg_predicate().is_some_and(|predicate| {
            let expr = CfgExpr::parse_from_ast(predicate);
            cfg.check(&expr) == Some(true)
                && attr
                    .metas()
                    .any(|nested| disabled(nested, cfg, conditional || possible(&expr, cfg, false)))
        }),
        _ => false,
    }
}

mod branches;
mod files;

struct Document<'a> {
    pub analysis: &'a Analysis,
    pub db: &'a RootDatabase,
    pub unit: Option<Crate>,
    pub root: &'a AbsPath,
    pub file: FileId,
    pub path: &'a str,
    pub lines: &'a LineIndex,
    pub indexed: &'a BTreeSet<String>,
}

impl Excluded {
    pub(super) fn roots(
        analysis: &Analysis,
        db: &RootDatabase,
        vfs: &ra_ap_vfs::Vfs,
        root: &AbsPath,
    ) -> Self {
        let mut excluded = Self::default();
        // A crate with an inner cfg can disappear before the analyser lists
        // its files. Cargo still supplied the crate root to the database.
        for krate in Crate::all(db) {
            let file = krate.root_file(db);
            let Some(path) = super::source::relative_path(vfs, root, file) else {
                continue;
            };
            let tree = analysis.parse(file).expect("the index is not cancelled");
            let cfg = krate.cfg(db);
            if tree
                .attrs()
                .filter_map(|attr| attr.meta())
                .any(|meta| disabled(meta, cfg, false))
            {
                excluded.files.insert(path.clone());
                let modules = files::Modules {
                    root: Path::new(root.as_str()),
                    indexed: &BTreeSet::new(),
                    cfg,
                };
                modules.follow_tree(&path, true, tree, &mut excluded.files);
            }
        }
        excluded
    }

    pub(super) fn extend(&mut self, other: Self) {
        self.files.extend(other.files);
        self.regions.extend(other.regions);
        self.unread.extend(other.unread);
    }

    pub(super) fn filter(
        analysis: &Analysis,
        db: &RootDatabase,
        vfs: &ra_ap_vfs::Vfs,
        root: &AbsPath,
        unit: Option<Crate>,
        files: &mut [ra_ap_ide::StaticIndexedFile],
    ) -> Self {
        let mut excluded = Self::default();
        let paths = files
            .iter()
            .filter_map(|f| super::source::relative_path(vfs, root, f.file_id))
            .collect();
        for indexed in files {
            let file = indexed.file_id;
            let Some(path) = super::source::relative_path(vfs, root, file) else {
                continue;
            };
            let inactive = excluded.collect(&Document {
                analysis,
                db,
                root,
                unit,
                file,
                path: &path,
                indexed: &paths,
                lines: ra_ap_ide_db::line_index(db, file),
            });
            if !inactive.is_empty() {
                indexed.tokens.retain(|(range, _)| {
                    let next = inactive.partition_point(|region| region.end() <= range.start());
                    !inactive
                        .get(next)
                        .is_some_and(|region| region.contains_range(*range))
                });
            }
        }
        excluded
    }

    fn collect(&mut self, doc: &Document<'_>) -> Vec<TextRange> {
        let Document {
            analysis,
            db,
            unit,
            file,
            path,
            lines,
            ..
        } = *doc;
        let syntax = analysis.parse(file).expect("the index is not cancelled");
        let mut ranges: Vec<TextRange> = Vec::new();
        let crates = std::cell::LazyCell::new(|| {
            unit.map_or_else(
                || {
                    analysis
                        .crates_for(file)
                        .expect("the index is not cancelled")
                        .into_iter()
                        .map(Crate::from)
                        .collect::<Vec<_>>()
                },
                |krate| vec![krate],
            )
        });
        let handled = self.modules(doc, syntax.syntax(), &crates);
        let mut record = |range| {
            self.regions.insert(site(path, lines, range));
        };
        for attr in syntax.syntax().descendants().filter_map(ast::Attr::cast) {
            let Some(meta @ (ast::Meta::CfgMeta(_) | ast::Meta::CfgAttrMeta(_))) = attr.meta()
            else {
                continue;
            };
            let Some(owner) = attr.syntax().parent() else {
                continue;
            };
            let range = owner.text_range();
            if ranges
                .last()
                .is_some_and(|outer| outer.contains_range(range))
                || crates.is_empty()
                || !crates
                    .iter()
                    .all(|krate| disabled(meta.clone(), krate.cfg(db), false))
            {
                continue;
            }
            ranges.push(range);
            if !handled.contains(&range.start()) {
                record(range);
            }
        }
        for call in syntax
            .syntax()
            .descendants()
            .filter_map(ast::MacroCall::cast)
        {
            let mut arms = crates
                .iter()
                .map(|krate| branches::arms(&call, krate.cfg(db), false).unwrap_or_default());
            if let Some(mut common) = arms.next() {
                for other in arms {
                    common.retain(|arm| other.contains(arm));
                }
                for body in common {
                    let arm = body.syntax().text_range();
                    for krate in crates.iter() {
                        let modules = files::Modules {
                            root: Path::new(doc.root.as_str()),
                            indexed: doc.indexed,
                            cfg: krate.cfg(db),
                        };
                        if let Some(items) = branches::items(&body) {
                            modules.follow_tree(
                                path,
                                krate.root_file(db) == file,
                                items,
                                &mut self.files,
                            );
                        }
                    }
                    if !ranges.iter().any(|r| r.contains_range(arm)) {
                        record(arm);
                        ranges.push(arm);
                    }
                }
            }
        }
        ranges.sort_unstable_by_key(|range| range.start());
        ranges
    }

    fn modules(
        &mut self,
        doc: &Document<'_>,
        syntax: &ra_ap_syntax::SyntaxNode,
        crates: &[Crate],
    ) -> BTreeSet<ra_ap_syntax::TextSize> {
        let mut handled = BTreeSet::new();
        for module in syntax
            .descendants()
            .filter_map(ast::Module::cast)
            .filter(|module| module.semicolon_token().is_some())
        {
            for krate in crates {
                let cfg = krate.cfg(doc.db);
                let gated = module
                    .syntax()
                    .ancestors()
                    .flat_map(|node| node.children().filter_map(ast::Attr::cast))
                    .filter_map(|attr| attr.meta())
                    .any(|meta| disabled(meta, cfg, false));
                let modules = files::Modules {
                    root: Path::new(doc.root.as_str()),
                    indexed: doc.indexed,
                    cfg,
                };
                if modules.follow(
                    doc.path,
                    krate.root_file(doc.db) == doc.file,
                    &module,
                    gated,
                    &mut self.files,
                ) {
                    handled.insert(module.syntax().text_range().start());
                }
            }
        }
        handled
    }
}
fn site(path: &str, lines: &LineIndex, range: TextRange) -> Site {
    let position = |offset| {
        lines
            .to_wide(WideEncoding::Utf32, lines.line_col(offset))
            .expect("syntax nodes end at character boundaries")
    };
    let start = position(range.start());
    let end = position(range.end());
    Site(path.to_owned(), start.line, start.col, end.line, end.col)
}
