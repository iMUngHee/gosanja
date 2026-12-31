//! The analyser can resolve a name in code the compiler has disabled. Keep those tokens
//! out of this build's facts and report the part another platform may compile.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use gosanja_schema::position::Site;
use ra_ap_cfg::{CfgAtom, CfgExpr, CfgOptions};
use ra_ap_hir::Crate;
use ra_ap_ide::{Analysis, FileId, RootDatabase, TextRange};
use ra_ap_ide_db::line_index::{LineIndex, WideEncoding};
use ra_ap_syntax::{
    AstNode, AstToken,
    ast::{self, HasAttrs, HasName},
};
use ra_ap_vfs::AbsPath;
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Excluded {
    pub files: BTreeSet<String>,
    pub regions: BTreeSet<Site>,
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

fn module_file(root: &Path, file: &str, is_root: bool, module: &ast::Module) -> Option<String> {
    let source = Path::new(file);
    let mut dir = source.parent()?.to_owned();
    let parents: Vec<_> = module
        .syntax()
        .ancestors()
        .skip(1)
        .filter_map(ast::Module::cast)
        .collect();
    let explicit = module
        .attrs()
        .find(|attr| attr.simple_name().as_deref() == Some("path"));
    if !is_root && source.file_name()? != "mod.rs" && (explicit.is_none() || !parents.is_empty()) {
        dir.push(source.file_stem()?);
    }
    for parent in parents.iter().rev() {
        dir.push(parent.name()?.text().trim_start_matches("r#"));
    }
    let path = if let Some(attr) = explicit {
        let literal = attr
            .syntax()
            .descendants_with_tokens()
            .filter_map(ra_ap_syntax::NodeOrToken::into_token)
            .find_map(ast::String::cast)?;
        dir.join(PathBuf::from(literal.value().ok()?.as_ref()))
    } else {
        let name = module.name()?;
        let dir = dir.join(name.text().trim_start_matches("r#"));
        let direct = dir.with_extension("rs");
        if root.join(&direct).is_file() {
            direct
        } else {
            dir.join("mod.rs")
        }
    };
    let path = crate::path::canonical(root.join(path)).ok()?;
    if !path.is_file() {
        return None;
    }
    crate::path::document(path.strip_prefix(root).ok()?)
}

struct Document<'a> {
    pub analysis: &'a Analysis,
    pub db: &'a RootDatabase,
    pub unit: Option<Crate>,
    pub root: &'a AbsPath,
    pub file: FileId,
    pub path: &'a str,
    pub lines: &'a LineIndex,
}

impl Excluded {
    pub(super) fn extend(&mut self, other: Self) {
        self.files.extend(other.files);
        self.regions.extend(other.regions);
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
            root,
            file,
            path,
            lines,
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
                        .collect()
                },
                |krate| vec![krate],
            )
        });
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
            if let Some(module) = ast::Module::cast(owner)
                && module.semicolon_token().is_some()
                && let Some(other) = module_file(
                    Path::new(root.as_str()),
                    path,
                    crates.iter().any(|krate| krate.root_file(db) == file),
                    &module,
                )
            {
                self.files.insert(other);
            } else {
                let position = |offset| {
                    lines
                        .to_wide(WideEncoding::Utf32, lines.line_col(offset))
                        .expect("syntax nodes end at character boundaries")
                };
                let start = position(range.start());
                let end = position(range.end());
                self.regions.insert(Site(
                    path.to_owned(),
                    start.line,
                    start.col,
                    end.line,
                    end.col,
                ));
            }
        }
        ranges
    }
}
