//! This module provides `StaticIndex` which is used for powering
//! read-only code browsers and emitting LSIF

use arrayvec::ArrayVec;
use either::Either;
use hir::{
    Crate, Function, HasSource, InFile, MacroKind, Module, ModuleDef, PathResolution, Semantics,
    db::HirDatabase,
};
use ide_db::{
    FileId, FileRange, FxHashMap, FxHashSet, RootDatabase,
    base_db::{SourceDatabase, VfsPath},
    defs::{Definition, IdentClass},
    documentation::Documentation,
    famous_defs::FamousDefs,
    ra_fixture::RaFixtureConfig,
};
use syntax::{
    AstNode, AstToken, NodeOrToken, SyntaxKind, SyntaxNode, SyntaxToken, TextRange,
    ast::{self, HasName},
};

use crate::navigation_target::UpmappingResult;
use crate::{
    Analysis, Fold, HoverConfig, HoverResult, TryToNav,
    hover::{SubstTyLen, hover_for_definition},
    moniker::{Moniker, MonikerResult, SymbolInformationKind, def_to_kind, def_to_moniker},
    parent_module::crates_for,
};

/// A static representation of fully analyzed source code.
///
/// The intended use-case is powering read-only code browsers and emitting LSIF/SCIP.
#[derive(Debug)]
pub struct StaticIndex<'a> {
    pub files: Vec<StaticIndexedFile>,
    pub tokens: TokenStore,
    analysis: &'a Analysis,
    db: &'a RootDatabase,
    include_hovers: bool,
    def_map: FxHashMap<Definition<'a>, TokenId>,
    krate: Option<Crate>,
}

#[derive(Debug)]
pub struct ReferenceData {
    pub range: FileRange,
    pub is_definition: bool,
}

#[derive(Debug)]
pub struct TokenStaticData {
    // FIXME: Make this have the lifetime of the database.
    pub documentation: Option<Documentation<'static>>,
    pub hover: Option<HoverResult>,
    /// The position of the token itself.
    ///
    /// For example, in `fn foo() {}` this is the position of `foo`.
    pub definition: Option<FileRange>,
    /// The position of the entire definition that this token points to.
    ///
    /// For example, if the token is `foo` in a call `foo(123)`, this is the
    /// full position from `fn` to the closing brace at the definition site.
    ///
    /// Note that SCIP and LSP differ on whether trivia (whitespace/comments)
    /// are included in enclosing ranges, although both include doc comments.
    ///
    /// SCIP:
    ///
    /// > source range of the nearest non-trivial enclosing AST node.
    ///
    /// <https://github.com/scip-code/scip/blob/20459645420419b3c2a10d6a9f57436abeeb273b/scip.proto#L747-L796>
    ///
    /// LSP:
    ///
    /// > range enclosing this symbol not including leading/trailing
    /// > whitespace but everything else like comments.
    ///
    /// <https://microsoft.github.io/language-server-protocol/specifications/lsp/3.18/specification/#locationLink>
    pub definition_body: Option<FileRange>,
    pub references: Vec<ReferenceData>,
    pub moniker: Option<MonikerResult>,
    /// For an item declared directly in a named body and what it owns, the proven owner.
    /// For a SCIP local inside such an item, that item's exact identity.
    pub lexical_parent: Option<(FileRange, Moniker)>,
    /// With an owner, the item that is declared in the body: a field's type, a method's impl.
    pub body_item: Option<FileRange>,
    pub display_name: Option<String>,
    pub signature: Option<String>,
    pub kind: SymbolInformationKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TokenId(usize);

impl TokenId {
    pub fn raw(self) -> usize {
        self.0
    }
}

#[derive(Default, Debug)]
pub struct TokenStore(Vec<TokenStaticData>);

impl TokenStore {
    pub fn insert(&mut self, data: TokenStaticData) -> TokenId {
        let id = TokenId(self.0.len());
        self.0.push(data);
        id
    }

    pub fn get_mut(&mut self, id: TokenId) -> Option<&mut TokenStaticData> {
        self.0.get_mut(id.0)
    }

    pub fn get(&self, id: TokenId) -> Option<&TokenStaticData> {
        self.0.get(id.0)
    }

    pub fn iter(self) -> impl Iterator<Item = (TokenId, TokenStaticData)> {
        self.0.into_iter().enumerate().map(|(id, data)| (TokenId(id), data))
    }
}

#[derive(Debug)]
pub struct StaticIndexedFile {
    pub file_id: FileId,
    pub folds: Vec<Fold>,
    pub tokens: Vec<(TextRange, TokenId)>,
}

fn all_modules(db: &dyn HirDatabase) -> Vec<Module> {
    let mut worklist: Vec<_> =
        Crate::all(db).into_iter().map(|krate| krate.root_module(db)).collect();
    let mut modules = Vec::new();

    while let Some(module) = worklist.pop() {
        modules.push(module);
        worklist.extend(module.children(db));
    }

    modules
}

fn documentation_for_definition(
    sema: &Semantics<'_, RootDatabase>,
    def: Definition<'_>,
    scope_node: &SyntaxNode,
) -> Option<Documentation<'static>> {
    let famous_defs = match &def {
        Definition::BuiltinType(_) => Some(FamousDefs(sema, sema.scope(scope_node)?.krate())),
        _ => None,
    };

    def.docs(sema.db, famous_defs.as_ref(), def.krate(sema.db)?.to_display_target(sema.db))
        .map(Documentation::into_owned)
}

// FIXME: This is a weird function
fn get_definitions<'db>(
    sema: &Semantics<'db, RootDatabase>,
    token: SyntaxToken,
) -> Option<ArrayVec<(Definition<'db>, Option<hir::GenericSubstitution<'db>>), 2>> {
    for token in sema.descend_into_macros_exact(token) {
        let def = IdentClass::classify_token(sema, &token).map(IdentClass::definitions);
        if let Some(defs) = def
            && !defs.is_empty()
        {
            return Some(defs);
        }
    }
    None
}

/// The item declared in a block that a definition is or belongs to.
fn body_item<'db>(db: &'db RootDatabase, mut def: Definition<'db>) -> Option<Definition<'db>> {
    loop {
        match def.enclosing_definition(db)? {
            Definition::Module(module) => {
                return (module != module.nearest_non_block_module(db)).then_some(def);
            }
            outer => def = outer,
        }
    }
}

/// The written name of an item, or the self type of an impl, and the function whose body
/// directly contains it.
fn function_item<'db>(
    sema: &Semantics<'db, RootDatabase>,
    def: Definition<'db>,
) -> Option<(FileRange, FileRange, Function)> {
    let db = sema.db;
    let item = match def {
        Definition::Const(value) => value.source(db)?.map(ast::Item::Const),
        Definition::Function(value) => value
            .source_with_range(db)?
            .map(|(_, item)| item).transpose()?
            .map(ast::Item::Fn),
        Definition::Static(value) => value.source(db)?.map(ast::Item::Static),
        Definition::Adt(value) => value.source(db)?.map(|adt| match adt {
            ast::Adt::Enum(item) => ast::Item::Enum(item),
            ast::Adt::Struct(item) => ast::Item::Struct(item),
            ast::Adt::Union(item) => ast::Item::Union(item),
        }),
        Definition::Trait(value) => value.source(db)?.map(ast::Item::Trait),
        Definition::TypeAlias(value) => value.source(db)?.map(ast::Item::TypeAlias),
        Definition::SelfType(value) => value.source(db)?.map(ast::Item::Impl),
        _ => return None,
    };
    let name = item_name(&item.value)?;
    let function = direct_owner(item.value.syntax())?;
    if inside_block(&function) {
        return None;
    }
    let named = sema.to_def2(InFile::new(item.file_id, &function))?;
    let owner = named.source_with_range(db)?.map(|(_, function)| function).transpose()?;
    if owner.file_id != item.file_id || owner.value != function {
        return None;
    }
    if has_custom_test_attribute(sema, function.syntax())
        || has_custom_test_attribute(sema, item.value.syntax())
    {
        return None;
    }
    let owner_name = function.name()?;
    let (file, item_range, owner_range) = if let Some(call) = item.file_id.macro_file() {
        let parent = call.parent(db).file_id()?;
        // This is the name of the resolved built-in macro definition. The invocation's
        // spelling could refer to a procedure macro or come from a further expansion.
        if call.kind(db) != MacroKind::AttrBuiltIn
            || call.loc(db).def.ast_id().left()?.to_node(db).name()?.text() != "test"
        {
            return None;
        }
        let original = call.loc(db).to_node_item(db);
        let ast::Item::Fn(written) = original.value else {
            return None;
        };
        if original.file_id.file_id()? != parent
            || inside_block(&written)
            || has_custom_test_attribute(sema, written.syntax())
        {
            return None;
        }
        let written_name = written.name()?;
        let file = parent.file_id(db);
        let owner_range = original_name(sema, item.file_id, owner_name.syntax())?;
        let item_range = original_name(sema, item.file_id, &name)?;
        if owner_range
            != (FileRange {
                file_id: file,
                range: written_name.syntax().text_range(),
            })
            || owner_name.text() != written_name.text()
            || !written.body()?.stmt_list()?.statements().any(|stmt| {
                let ast::Stmt::Item(written_item) = stmt else {
                    return false;
                };
                written_item.syntax().kind() == item.value.syntax().kind()
                    && item_name(&written_item).is_some_and(|written_item_name| {
                        written_item_name.text_range() == item_range.range
                            && item_range.file_id == file
                            && without_trivia(&written_item_name) == without_trivia(&name)
                    })
            })
        {
            return None;
        }
        (file, item_range.range, owner_range.range)
    } else {
        (
            item.file_id.file_id()?.file_id(db),
            name.text_range(),
            owner_name.syntax().text_range(),
        )
    };
    Some((
        FileRange {
            file_id: file,
            range: item_range,
        },
        FileRange {
            file_id: file,
            range: owner_range,
        },
        named,
    ))
}

// When cfg(test) is set, name collection can retain these built-ins in the real
// file without recording an expansion. The spelling can veto a proposal, but
// only the resolved macro can prove the allowed expansion.
fn has_custom_test_attribute(sema: &Semantics<'_, RootDatabase>, node: &SyntaxNode) -> bool {
    node.children()
        .filter_map(ast::Attr::cast)
        .filter_map(|attr| attr.meta())
        .flat_map(ast::Meta::skip_cfg_attrs)
        .filter_map(|meta| meta.path())
        .any(|path| {
            if let Some(PathResolution::Def(ModuleDef::Macro(mac))) = sema.resolve_path(&path)
                && mac.kind(sema.db) == MacroKind::AttrBuiltIn
            {
                return matches!(mac.name(sema.db).as_str(), "bench" | "test_case");
            }
            path.segment().and_then(|part| part.name_ref()).is_some_and(|name| {
                matches!(name.text(), "bench" | "test_case")
            })
        })
}

fn item_name(item: &ast::Item) -> Option<SyntaxNode> {
    let name = match item {
        ast::Item::Const(item) => item.name(),
        ast::Item::Enum(item) => item.name(),
        ast::Item::Fn(item) => item.name(),
        ast::Item::Impl(item) => return Some(item.self_ty()?.syntax().clone()),
        ast::Item::Static(item) => item.name(),
        ast::Item::Struct(item) => item.name(),
        ast::Item::Trait(item) => item.name(),
        ast::Item::TypeAlias(item) => item.name(),
        ast::Item::Union(item) => item.name(),
        _ => None,
    };
    Some(name?.syntax().clone())
}

/// The text of a node's tokens. An expansion has other whitespace than the source.
fn without_trivia(node: &SyntaxNode) -> Vec<String> {
    node.descendants_with_tokens()
        .filter_map(NodeOrToken::into_token)
        .filter(|token| !token.kind().is_trivia())
        .map(|token| token.text().to_owned())
        .collect()
}

fn direct_owner(item: &SyntaxNode) -> Option<ast::Fn> {
    let list = ast::StmtList::cast(item.parent()?)?;
    let body = ast::BlockExpr::cast(list.syntax().parent()?)?;
    let function = ast::Fn::cast(body.syntax().parent()?)?;
    (function.body()? == body).then_some(function)
}

fn inside_block(function: &ast::Fn) -> bool {
    function.syntax().ancestors().any(|node| ast::BlockExpr::can_cast(node.kind()))
}

fn original_name(
    sema: &Semantics<'_, RootDatabase>,
    file: hir::HirFileId,
    name: &SyntaxNode,
) -> Option<FileRange> {
    let (range, context) = InFile::new(file, name).original_file_range_opt(sema.db)?;
    context.is_root().then(|| FileRange {
        file_id: range.file_id.file_id(sema.db),
        range: range.range,
    })
}

/// The body item a definition is or belongs to and that item's proven owner.
fn proven_owner<'db>(
    sema: &Semantics<'db, RootDatabase>,
    def: Definition<'db>,
    site: Option<FileRange>,
) -> Option<(FileRange, FileRange, Function)> {
    let declared = body_item(sema.db, def)?;
    let (item, owner_site, owner) = function_item(sema, declared)?;
    (declared != def || site == Some(item)).then_some((item, owner_site, owner))
}

/// The body item and the parent of [`TokenStaticData::lexical_parent`].
fn lexical_parent<'db>(
    sema: &Semantics<'db, RootDatabase>,
    def: Definition<'db>,
    site: Option<FileRange>,
    moniker: &MonikerResult,
    current_crate: Crate,
) -> Option<(FileRange, (FileRange, Moniker))> {
    let db = sema.db;
    match moniker {
        MonikerResult::Moniker(_) => {
            let (item, owner_site, owner) = proven_owner(sema, def, site)?;
            let MonikerResult::Moniker(owner) =
                def_to_moniker(db, Definition::Function(owner), current_crate)?
            else {
                return None;
            };
            Some((item, (owner_site, owner)))
        }
        MonikerResult::Local { enclosing_moniker } => {
            let parent = def.enclosing_definition(db)?;
            // Most locals are in no such item, and a navigation target is costly to build.
            body_item(db, parent)?;
            let parent_site =
                parent.try_to_nav(sema).map(UpmappingResult::call_site).map(|nav| FileRange {
                    file_id: nav.file_id,
                    range: nav.focus_or_full_range(),
                });
            let (item, _, _) = proven_owner(sema, parent, parent_site)?;
            let MonikerResult::Moniker(parent_moniker) = def_to_moniker(db, parent, current_crate)?
            else {
                return None;
            };
            let moniker = enclosing_moniker.as_ref()?;
            (moniker.identifier == parent_moniker.identifier
                && moniker.package_information == parent_moniker.package_information)
                .then_some((item, (parent_site?, parent_moniker)))
        }
    }
}

pub enum VendoredLibrariesConfig<'a> {
    Included { workspace_root: &'a VfsPath },
    Excluded,
}

impl<'a> StaticIndex<'a> {
    fn add_file(&mut self, file_id: FileId, include: Option<hir::MacroCallId>) {
        let folds = self.analysis.folding_ranges(file_id, true).unwrap();
        // hovers
        let sema = hir::Semantics::new(self.db);
        if let Some(krate) = self.krate {
            sema.set_preferred_crate(krate);
        }
        sema.set_include(file_id, include);
        let current_crate: Option<Crate> =
            self.krate.or_else(|| crates_for(self.db, file_id).pop().map(Into::into));
        let root = sema.parse_guess_edition(file_id).syntax().clone();
        let edition = sema.attach_first_edition(file_id).edition(sema.db);
        let display_target = match sema.first_crate(file_id) {
            Some(krate) => krate.to_display_target(sema.db),
            None => return,
        };
        let tokens = root.descendants_with_tokens().filter_map(|it| match it {
            syntax::NodeOrToken::Node(_) => None,
            syntax::NodeOrToken::Token(it) if it.kind().is_trivia() => None,
            syntax::NodeOrToken::Token(it) => Some(it),
        });
        let hover_config = if self.include_hovers {
            Some(HoverConfig {
                links_in_hover: true,
                memory_layout: None,
                documentation: true,
                keywords: true,
                format: crate::HoverDocFormat::Markdown,
                max_trait_assoc_items_count: None,
                max_fields_count: Some(5),
                max_enum_variants_count: Some(5),
                max_subst_ty_len: SubstTyLen::Unlimited,
                show_drop_glue: true,
                ra_fixture: RaFixtureConfig::default(),
            })
        } else {
            None
        };
        let mut result = StaticIndexedFile { file_id, folds, tokens: vec![] };

        let mut add_token = |def: Definition<'a>, range: TextRange, scope_node: &SyntaxNode| {
            // `extern crate` names a crate, which has no moniker. A path names its root module.
            let def = match def {
                Definition::Crate(krate) => Definition::Module(krate.root_module(self.db)),
                def => def,
            };
            let id = if let Some(it) = self.def_map.get(&def) {
                *it
            } else {
                let nav = def.try_to_nav(&sema).map(UpmappingResult::call_site);
                let definition = nav.as_ref().map(|it| FileRange {
                    file_id: it.file_id,
                    range: it.focus_or_full_range(),
                });
                let moniker = current_crate.and_then(|cc| def_to_moniker(self.db, def, cc));
                let (body_item, lexical_parent) = current_crate
                    .zip(moniker.as_ref())
                    .and_then(|(cc, moniker)| lexical_parent(&sema, def, definition, moniker, cc))
                    .unzip();
                let it = self.tokens.insert(TokenStaticData {
                    documentation: documentation_for_definition(&sema, def, scope_node),
                    hover: hover_config.as_ref().map(|hover_config| {
                        hover_for_definition(
                            &sema,
                            file_id,
                            def,
                            None,
                            scope_node,
                            None,
                            false,
                            hover_config,
                            edition,
                            display_target,
                        )
                    }),
                    definition,
                    definition_body: nav.as_ref().map(|it| FileRange {
                        file_id: it.file_id,
                        range: definition_range_excluding_trivia(&sema, it.file_id, it.full_range),
                    }),
                    references: vec![],
                    moniker,
                    lexical_parent,
                    body_item,
                    display_name: def
                        .name(self.db)
                        .map(|name| name.display(self.db, edition).to_string()),
                    signature: Some(def.label(self.db, display_target)),
                    kind: def_to_kind(self.db, def),
                });
                self.def_map.insert(def, it);
                it
            };
            let token = self.tokens.get_mut(id).unwrap();
            token.references.push(ReferenceData {
                range: FileRange { range, file_id },
                is_definition: match def.try_to_nav(&sema).map(UpmappingResult::call_site) {
                    Some(it) => it.file_id == file_id && it.focus_or_full_range() == range,
                    None => false,
                },
            });
            result.tokens.push((range, id));
        };

        if let Some(module) = sema.file_to_module_def(file_id) {
            let def = Definition::Module(module);
            let range = root.text_range();
            add_token(def, range, &root);
        }

        for token in tokens {
            let range = token.text_range();
            let node = token.parent().unwrap();
            if let Some(string) = ast::String::cast(token.clone()) {
                let parts = hir::attach_db(self.db, || sema.as_format_args_parts(&string));
                for (part, res) in parts.into_iter().flatten() {
                    let Some(def) = res.map(Definition::from) else { continue };
                    // Macros such as `thiserror` rewrite the template under its original span,
                    // so a part is kept only where the source still spells the name.
                    if let Some(written) = part
                        .checked_sub(range.start())
                        .and_then(|it| string.text().get(std::ops::Range::<usize>::from(it)))
                        && def.name(self.db).is_some_and(|name| name.as_str() == written)
                    {
                        add_token(def, part, &node);
                    }
                }
            }
            match hir::attach_db(self.db, || get_definitions(&sema, token.clone())) {
                Some(defs) => {
                    for (def, _) in defs {
                        add_token(def, range, &node);
                    }
                }
                None => continue,
            };
        }

        // No token names a tuple's field. Navigation leads to its type, which stands for it.
        for field in root.descendants().filter_map(ast::TupleField::cast) {
            let Some(range) = field.ty().map(|it| it.syntax().text_range()) else { continue };
            let Some(def) = hir::attach_db(self.db, || sema.to_def(&field)).map(Definition::from)
            else {
                continue;
            };
            let nav = def.try_to_nav(&sema).map(UpmappingResult::call_site);
            if nav.is_some_and(|it| it.file_id == file_id && it.focus_or_full_range() == range) {
                add_token(def, range, field.syntax());
            }
        }
        self.files.push(result);
    }

    /// The files `compute` indexes, in its order.
    pub fn files_to_index(
        analysis: &Analysis,
        vendored_libs_config: VendoredLibrariesConfig<'_>,
    ) -> Vec<FileId> {
        let db = &analysis.db;
        hir::attach_db(db, || {
            let mut visited_files = FxHashSet::default();
            let mut files = Vec::new();
            for module in all_modules(db) {
                let file_id = module.definition_source_file_id(db).original_file(db);
                let source_root =
                    db.file_source_root(file_id.file_id(&analysis.db)).source_root_id(db);
                let source_root = db.source_root(source_root).source_root(db);
                let is_vendored = match vendored_libs_config {
                    VendoredLibrariesConfig::Included { workspace_root } => source_root
                        .path_for_file(&file_id.file_id(&analysis.db))
                        .is_some_and(|module_path| module_path.starts_with(workspace_root)),
                    VendoredLibrariesConfig::Excluded => false,
                };
                if source_root.is_library && !is_vendored {
                    continue;
                }
                let file_id = file_id.file_id(&analysis.db);
                if visited_files.insert(file_id) {
                    files.push(file_id);
                }
            }
            files
        })
    }

    /// Index only `files`.
    pub fn compute_files(
        analysis: &'a Analysis,
        files: &[FileId],
        include_hovers: bool,
    ) -> StaticIndex<'a> {
        let db = &analysis.db;
        hir::attach_db(db, || {
            let mut this = StaticIndex {
                files: vec![],
                tokens: Default::default(),
                analysis,
                db,
                include_hovers,
                def_map: Default::default(),
                krate: None,
            };
            for file_id in files {
                this.add_file(*file_id, None);
            }
            this
        })
    }

    /// The local crates and the files each one's modules are defined in.
    pub fn crate_files(
        analysis: &Analysis,
        vendored_libs_config: VendoredLibrariesConfig<'_>,
    ) -> Vec<(Crate, Vec<FileId>)> {
        let db = &analysis.db;
        let wanted: FxHashSet<FileId> =
            Self::files_to_index(analysis, vendored_libs_config).into_iter().collect();
        hir::attach_db(db, || {
            let mut out = Vec::new();
            for krate in Crate::all(db) {
                let mut seen = FxHashSet::default();
                let mut files = Vec::new();
                let mut worklist = vec![krate.root_module(db)];
                while let Some(module) = worklist.pop() {
                    let file_id =
                        module.definition_source_file_id(db).original_file(db).file_id(&analysis.db);
                    if wanted.contains(&file_id) && seen.insert(file_id) {
                        files.push(file_id);
                    }
                    worklist.extend(module.children(db));
                }
                if !files.is_empty() {
                    out.push((krate, files));
                }
            }
            out
        })
    }

    /// Index `files` as `krate` sees them, each as what an `include!` call expands to or as the
    /// file of a module.
    pub fn compute_files_in_crate(
        analysis: &'a Analysis,
        krate: Crate,
        files: impl IntoIterator<Item = (FileId, Option<hir::MacroCallId>)>,
    ) -> StaticIndex<'a> {
        let db = &analysis.db;
        hir::attach_db(db, || {
            let mut this = StaticIndex {
                files: vec![],
                tokens: Default::default(),
                analysis,
                db,
                include_hovers: false,
                def_map: Default::default(),
                krate: Some(krate),
            };
            for (file_id, include) in files {
                this.add_file(file_id, include);
            }
            this
        })
    }

    pub fn compute(
        analysis: &'a Analysis,
        vendored_libs_config: VendoredLibrariesConfig<'_>,
        include_hovers: bool,
    ) -> StaticIndex<'a> {
        let files = Self::files_to_index(analysis, vendored_libs_config);
        Self::compute_files(analysis, &files, include_hovers)
    }
}

fn definition_range_excluding_trivia(
    sema: &Semantics<'_, RootDatabase>,
    file_id: FileId,
    range: TextRange,
) -> TextRange {
    let root = sema.parse_guess_edition(file_id).syntax().clone();
    if range == root.text_range() {
        return range;
    }
    if !root.text_range().contains_range(range) {
        return range;
    }

    let element = root.covering_element(range);
    let tokens = match element {
        NodeOrToken::Node(node) => Either::Left(node.descendants_with_tokens().filter_map(|it| {
            let token = it.into_token()?;
            range.contains_range(token.text_range()).then_some(token)
        })),
        NodeOrToken::Token(token) => Either::Right(std::iter::once(token)),
    };

    let mut first = None;
    let mut last = None;
    for token in tokens {
        if first.is_none() && !is_leading_trivia_excluding_docs(&token) {
            first = Some(token.clone());
        }
        if !is_trailing_trivia(&token) {
            last = Some(token);
        }
    }

    match (first, last) {
        (Some(first), Some(last)) => {
            TextRange::new(first.text_range().start(), last.text_range().end())
        }
        _ => range,
    }
}

fn is_leading_trivia_excluding_docs(token: &SyntaxToken) -> bool {
    matches!(
        token.kind(),
        SyntaxKind::WHITESPACE | SyntaxKind::COMMENT | SyntaxKind::INNER_DOC_COMMENT
    )
}

fn is_trailing_trivia(token: &SyntaxToken) -> bool {
    matches!(
        token.kind(),
        SyntaxKind::WHITESPACE
            | SyntaxKind::COMMENT
            | SyntaxKind::INNER_DOC_COMMENT
            | SyntaxKind::OUTER_DOC_COMMENT
    )
}

#[cfg(test)]
mod tests {
    use crate::{StaticIndex, fixture};
    use ide_db::{FileRange, FxHashMap, FxHashSet, base_db::VfsPath};
    use syntax::TextSize;

    use super::VendoredLibrariesConfig;

    fn check_all_ranges(
        #[rust_analyzer::rust_fixture] ra_fixture: &str,
        vendored_libs_config: VendoredLibrariesConfig<'_>,
    ) {
        let (analysis, ranges) = fixture::annotations_without_marker(ra_fixture);
        let s = StaticIndex::compute(&analysis, vendored_libs_config, true);
        let mut range_set: FxHashSet<_> = ranges.iter().map(|it| it.0).collect();
        for f in s.files {
            for (range, _) in f.tokens {
                if range.start() == TextSize::from(0) {
                    // ignore whole file range corresponding to module definition
                    continue;
                }
                let it = FileRange { file_id: f.file_id, range };
                if !range_set.contains(&it) {
                    panic!("additional range {it:?}");
                }
                range_set.remove(&it);
            }
        }
        if !range_set.is_empty() {
            panic!("unfound ranges {range_set:?}");
        }
    }

    #[track_caller]
    fn check_definitions(
        #[rust_analyzer::rust_fixture] ra_fixture: &str,
        vendored_libs_config: VendoredLibrariesConfig<'_>,
    ) {
        let (analysis, ranges) = fixture::annotations_without_marker(ra_fixture);
        let s = StaticIndex::compute(&analysis, vendored_libs_config, true);
        let mut range_set: FxHashSet<_> = ranges.iter().map(|it| it.0).collect();
        for (_, t) in s.tokens.iter() {
            if let Some(t) = t.definition {
                if t.range.start() == TextSize::from(0) {
                    // ignore definitions that are whole of file
                    continue;
                }
                if !range_set.contains(&t) {
                    panic!("additional definition {t:?}");
                }
                range_set.remove(&t);
            }
        }
        if !range_set.is_empty() {
            panic!("unfound definitions {range_set:?}");
        }
    }

    #[track_caller]
    fn check_references(
        #[rust_analyzer::rust_fixture] ra_fixture: &str,
        vendored_libs_config: VendoredLibrariesConfig<'_>,
    ) {
        let (analysis, ranges) = fixture::annotations_without_marker(ra_fixture);
        let s = StaticIndex::compute(&analysis, vendored_libs_config, true);
        let mut range_set: FxHashMap<_, i32> = ranges.iter().map(|it| (it.0, 0)).collect();

        // Make sure that all references have at least one range. We use a HashMap instead of a
        // a HashSet so that we can have more than one reference at the same range.
        for (_, t) in s.tokens.iter() {
            for r in &t.references {
                if r.is_definition {
                    continue;
                }
                if r.range.range.start() == TextSize::from(0) {
                    // ignore whole file range corresponding to module definition
                    continue;
                }
                match range_set.entry(r.range) {
                    std::collections::hash_map::Entry::Occupied(mut entry) => {
                        let count = entry.get_mut();
                        *count += 1;
                    }
                    std::collections::hash_map::Entry::Vacant(_) => {
                        panic!("additional reference {r:?}");
                    }
                }
            }
        }
        for (range, count) in range_set.iter() {
            if *count == 0 {
                panic!("unfound reference {range:?}");
            }
        }
    }

    #[test]
    fn format_args_template() {
        check_references(
            r#"
//- minicore: fmt
const NAME: &str = "a";
           //^^^
const OTHER: u32 = 1;
           //^^^
fn foo() {
    let local = 2;
    format_args!("{NAME} {} {OTHER:?} {local}", OTHER);
  //^^^^^^^^^^^    ^^^^      ^^^^^     ^^^^^    ^^^^^
}
"#,
            VendoredLibrariesConfig::Included {
                workspace_root: &VfsPath::new_virtual_path("/workspace".to_owned()),
            },
        );
    }

    #[test]
    fn format_args_template_without_references() {
        check_references(
            r#"
//- minicore: fmt
const NAME: &str = "a";
           //^^^
fn foo() {
    format_args!("{{NAME}} {MISSING} {NAME}");
  //^^^^^^^^^^^                       ^^^^
    format_args_nl!("{NAME}");
  //^^^^^^^^^^^^^^    ^^^^
}
"#,
            VendoredLibrariesConfig::Included {
                workspace_root: &VfsPath::new_virtual_path("/workspace".to_owned()),
            },
        );
    }

    #[test]
    fn asm_template() {
        check_references(
            r#"
//- minicore: asm
fn foo() {
    let x = 0;
    core::arch::asm!("{0} {named}", in(reg) x, named = in(reg) x);
  //^^^^  ^^^^  ^^^        ^^^^^       ^^^  ^             ^^^  ^
}
"#,
            VendoredLibrariesConfig::Included {
                workspace_root: &VfsPath::new_virtual_path("/workspace".to_owned()),
            },
        );
    }

    #[test]
    fn field_initialization() {
        check_references(
            r#"
struct Point {
    x: f64,
     //^^^
    y: f64,
     //^^^
}
    fn foo() {
        let x = 5.;
        let y = 10.;
        let mut p = Point { x, y };
                  //^^^^^   ^  ^
        p.x = 9.;
      //^ ^
        p.y = 10.;
      //^ ^
    }
"#,
            VendoredLibrariesConfig::Included {
                workspace_root: &VfsPath::new_virtual_path("/workspace".to_owned()),
            },
        );
    }

    #[test]
    fn operator_trivia_is_not_a_reference() {
        check_all_ranges(
            r#"
//- minicore: add, builtin_impls
fn f(a: i32, b: i32) -> i32 {
// ^ ^  ^^^  ^  ^^^     ^^^
    a + b
  //^ ^ ^
}
"#,
            VendoredLibrariesConfig::Excluded,
        );
    }

    #[test]
    fn struct_and_enum() {
        check_all_ranges(
            r#"
struct Foo;
     //^^^
enum E { X(Foo) }
   //^   ^ ^^^
"#,
            VendoredLibrariesConfig::Included {
                workspace_root: &VfsPath::new_virtual_path("/workspace".to_owned()),
            },
        );
        check_definitions(
            r#"
struct Foo;
     //^^^
enum E { X(Foo) }
   //^   ^
"#,
            VendoredLibrariesConfig::Included {
                workspace_root: &VfsPath::new_virtual_path("/workspace".to_owned()),
            },
        );

        check_references(
            r#"
struct Foo;
enum E { X(Foo) }
   //      ^^^
"#,
            VendoredLibrariesConfig::Included {
                workspace_root: &VfsPath::new_virtual_path("/workspace".to_owned()),
            },
        );
    }

    #[test]
    fn multi_crate() {
        check_definitions(
            r#"
//- /workspace/main.rs crate:main deps:foo


use foo::func;

fn main() {
 //^^^^
    func();
}
//- /workspace/foo/lib.rs crate:foo

pub func() {

}
"#,
            VendoredLibrariesConfig::Included {
                workspace_root: &VfsPath::new_virtual_path("/workspace".to_owned()),
            },
        );
    }

    #[test]
    fn vendored_crate() {
        check_all_ranges(
            r#"
//- /workspace/main.rs crate:main deps:external,vendored
struct Main(i32);
     //^^^^ ^^^

//- /external/lib.rs new_source_root:library crate:external@0.1.0,https://a.b/foo.git library
struct ExternalLibrary(i32);

//- /workspace/vendored/lib.rs new_source_root:library crate:vendored@0.1.0,https://a.b/bar.git library
struct VendoredLibrary(i32);
     //^^^^^^^^^^^^^^^ ^^^
"#,
            VendoredLibrariesConfig::Included {
                workspace_root: &VfsPath::new_virtual_path("/workspace".to_owned()),
            },
        );
    }

    #[test]
    fn vendored_crate_excluded() {
        check_all_ranges(
            r#"
//- /workspace/main.rs crate:main deps:external,vendored
struct Main(i32);
     //^^^^ ^^^

//- /external/lib.rs new_source_root:library crate:external@0.1.0,https://a.b/foo.git library
struct ExternalLibrary(i32);

//- /workspace/vendored/lib.rs new_source_root:library crate:vendored@0.1.0,https://a.b/bar.git library
struct VendoredLibrary(i32);
"#,
            VendoredLibrariesConfig::Excluded,
        )
    }

    #[test]
    fn derives() {
        check_all_ranges(
            r#"
//- minicore:derive
#[rustc_builtin_macro]
//^^^^^^^^^^^^^^^^^^^
pub macro Copy {}
        //^^^^
#[derive(Copy)]
//^^^^^^ ^^^^
struct Hello(i32);
     //^^^^^ ^^^
"#,
            VendoredLibrariesConfig::Included {
                workspace_root: &VfsPath::new_virtual_path("/workspace".to_owned()),
            },
        );
    }
}
