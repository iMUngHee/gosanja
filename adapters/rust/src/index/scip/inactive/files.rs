//! Follow written module declarations beyond the files loaded for this target.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ra_ap_cfg::{CfgExpr, CfgOptions};
use ra_ap_syntax::{
    AstNode, AstToken, Edition, SourceFile,
    ast::{self, HasAttrs, HasName},
};

use super::{branches, disabled, possible};

fn alternatives(meta: &ast::Meta, cfg: &CfgOptions, paths: &mut Vec<PathBuf>) -> bool {
    if let ast::Meta::CfgAttrMeta(attr) = &meta {
        let Some(predicate) = attr.cfg_predicate() else {
            return false;
        };
        let expr = CfgExpr::parse_from_ast(predicate);
        let mut required = false;
        if possible(&expr, cfg, true) {
            for nested in attr.metas() {
                required |= alternatives(&nested, cfg, paths);
            }
        }
        return required && !possible(&expr, cfg, false);
    }
    if meta.simple_name().as_deref() == Some("path")
        && let Some(literal) = meta
            .syntax()
            .descendants_with_tokens()
            .filter_map(ra_ap_syntax::NodeOrToken::into_token)
            .find_map(ast::String::cast)
        && let Ok(path) = literal.value()
    {
        paths.push(PathBuf::from(path.as_ref()));
        return true;
    }
    false
}

pub(super) struct Modules<'a> {
    pub root: &'a Path,
    pub indexed: &'a BTreeSet<String>,
    pub cfg: &'a CfgOptions,
}

impl Modules<'_> {
    fn paths(&self, file: &str, is_root: bool, module: &ast::Module) -> Vec<(String, bool)> {
        let source = Path::new(file);
        let mut dir = source.parent().expect("relative document").to_owned();
        let parents: Vec<_> = module
            .syntax()
            .ancestors()
            .skip(1)
            .filter_map(ast::Module::cast)
            .collect();
        let mut paths = vec![];
        let mut required = false;
        for meta in module.attrs().filter_map(|a| a.meta()) {
            if let ast::Meta::CfgMeta(attr) = &meta
                && let Some(predicate) = attr.cfg_predicate()
                && !possible(&CfgExpr::parse_from_ast(predicate), self.cfg, true)
            {
                return vec![];
            }
            required |= alternatives(&meta, self.cfg, &mut paths);
        }
        let direct = dir.clone();
        if !is_root && source.file_name() != Some("mod.rs".as_ref()) {
            dir.push(source.file_stem().expect("module file"));
        }
        for parent in parents.iter().rev() {
            let Some(name) = parent.name() else {
                return vec![];
            };
            dir.push(name.text().trim_start_matches("r#"));
        }
        let base = if parents.is_empty() { &direct } else { &dir };
        let mut candidates: Vec<_> = paths.iter().map(|path| (base.join(path), true)).collect();
        if !required && let Some(name) = module.name() {
            let dir = dir.join(name.text().trim_start_matches("r#"));
            let file = dir.with_extension("rs");
            candidates.push((
                if self.root.join(&file).is_file() {
                    file
                } else {
                    dir.join("mod.rs")
                },
                false,
            ));
        }
        candidates
            .into_iter()
            .filter_map(|(path, explicit)| {
                let path = crate::path::canonical(self.root.join(path)).ok()?;
                let relative = crate::path::document(path.strip_prefix(self.root).ok()?)?;
                path.is_file().then_some((relative, explicit))
            })
            .collect()
    }

    // Inside a disabled file, even the arm selected by the current
    // configuration is absent. Inspect all reachable arms and nested calls.
    fn children(&self, tree: SourceFile) -> Vec<ast::Module> {
        let mut pending = vec![tree];
        let mut modules = vec![];
        while let Some(tree) = pending.pop() {
            for node in tree.syntax().descendants() {
                if let Some(module) = ast::Module::cast(node.clone())
                    && module.semicolon_token().is_some()
                {
                    modules.push(module);
                } else if let Some(call) = ast::MacroCall::cast(node)
                    && let Some(arms) = branches::arms(&call, self.cfg, true)
                {
                    pending.extend(arms.iter().filter_map(branches::items));
                }
            }
        }
        modules
    }

    pub(super) fn follow_tree(
        &self,
        file: &str,
        is_root: bool,
        tree: SourceFile,
        files: &mut BTreeSet<String>,
    ) {
        for module in self.children(tree) {
            self.follow(file, is_root, &module, true, files);
        }
    }

    pub(super) fn follow(
        &self,
        file: &str,
        is_root: bool,
        module: &ast::Module,
        gated: bool,
        files: &mut BTreeSet<String>,
    ) -> bool {
        let paths = self.paths(file, is_root, module);
        let found = !paths.is_empty();
        let alternative = paths.len() > 1;
        let mut pending: Vec<_> = paths
            .into_iter()
            .map(|(path, explicit)| (path, explicit, gated || alternative))
            .collect();
        // A path attribute can lead back to an ancestor, even in an unopened subtree.
        while let Some((path, explicit, excluded)) = pending.pop() {
            if self.indexed.contains(&path) || files.contains(&path) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(self.root.join(&path)) else {
                continue;
            };
            let tree = SourceFile::parse(&text, Edition::CURRENT).tree();
            if !excluded
                && !tree
                    .attrs()
                    .filter_map(|attr| attr.meta())
                    .any(|meta| disabled(meta, self.cfg, false))
            {
                continue;
            }
            files.insert(path.clone());
            for child in self.children(tree) {
                pending.extend(
                    self.paths(&path, explicit, &child)
                        .into_iter()
                        .map(|(child, explicit)| (child, explicit, true)),
                );
            }
        }
        found
    }
}
