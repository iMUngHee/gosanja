use std::collections::BTreeSet;
use std::sync::OnceLock;

use gosanja_schema::position::{Range, Site};
use gosanja_schema::snapshot::{
    EntityRow, EntityTest, Evidence, ExternalRow, FailedDetail, FileRow, FileTest, GapKind, GapRow,
    KeyStability, Layer, LayerState, Manifest, Mechanism, OutlineKind, OutlineNode, RefRole, Rel,
    RelationRow, Resolution, Role, Scope, SyntaxRow, TargetRow, scope_contains_file,
    split_scoped_key,
};

use crate::load::{LoadError, LoadErrorKind, Table, valid_path};
use crate::structure::{StructureError, summary::SummaryBasis};

#[derive(Debug, Default)]
pub(crate) struct Tables {
    pub files: Vec<FileRow>,
    pub entities: Vec<EntityRow>,
    pub externals: Vec<ExternalRow>,
    pub targets: Vec<TargetRow>,
    pub relations: Vec<RelationRow>,
    pub syntax: Vec<SyntaxRow>,
    pub gaps: Vec<GapRow>,
}

/// Published snapshot and its indexes. All row handles are local to this model.
#[derive(Debug)]
pub struct SnapshotModel {
    pub(crate) manifest: Manifest,
    pub(crate) tables: Tables,
    pub(crate) source_limit: usize,
    pub(crate) relations: Vec<Relation>,
    pub(crate) files: Vec<FileLinks>,
    pub(crate) entities: Vec<EntityLinks>,
    pub(crate) inbound_external: Vec<Vec<usize>>,
    pub(crate) root_entities: Vec<usize>,
    pub(crate) order: RowOrder,
    pub(crate) summary_basis: OnceLock<Result<SummaryBasis, StructureError>>,
}

#[derive(Debug, Default)]
pub(crate) struct FileLinks {
    pub entities: Vec<usize>,
    pub relations: Vec<usize>,
    pub gaps: Vec<usize>,
}

#[derive(Debug, Default)]
pub(crate) struct EntityLinks {
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub group: Option<usize>,
    pub members: Vec<usize>,
    pub syntax: Option<usize>,
    pub incoming: Vec<usize>,
    pub outgoing: Vec<usize>,
}

#[derive(Debug)]
pub(crate) struct RowOrder {
    pub files: Vec<usize>,
    pub entities: Vec<usize>,
    pub externals: Vec<usize>,
    pub targets: Vec<usize>,
    pub scopes: Vec<usize>,
}

#[derive(Debug)]
pub(crate) struct Relation {
    pub from: u32,
    pub to: u32,
    pub rel: Rel,
    pub roles: Option<Vec<RefRole>>,
    pub mechanism: Option<Mechanism>,
    pub resolution: Option<Resolution>,
    pub sites: Option<Vec<Site>>,
    pub syntax_import_sites: Option<Vec<Site>>,
    pub evidence: Option<Vec<Evidence>>,
    pub observed_symbol: Option<String>,
    pub src: String,
}

fn sorted_ids<T>(rows: &[T], name: impl Fn(&T) -> &str) -> Vec<usize> {
    let mut order: Vec<_> = (0..rows.len()).collect();
    order.sort_unstable_by(|&left, &right| {
        name(&rows[left])
            .cmp(name(&rows[right]))
            .then(left.cmp(&right))
    });
    order
}

fn unique<T>(table: Table, rows: &[T], name: impl Fn(&T) -> &str) -> Result<Vec<usize>, LoadError> {
    let order = sorted_ids(rows, &name);
    for pair in order.windows(2) {
        let [left, right] = [pair[0], pair[1]];
        if name(&rows[left]) == name(&rows[right]) {
            return Err(LoadError::row(
                table,
                right,
                LoadErrorKind::Duplicate,
                "duplicate row identity",
            ));
        }
    }
    Ok(order)
}

fn find<T>(order: &[usize], rows: &[T], name: impl Fn(&T) -> &str, sought: &str) -> Option<usize> {
    order
        .binary_search_by(|&index| name(&rows[index]).cmp(sought))
        .ok()
        .map(|index| order[index])
}

impl SnapshotModel {
    pub(crate) fn new(
        manifest: Manifest,
        tables: Tables,
        source_limit: usize,
    ) -> Result<Self, LoadError> {
        let order = RowOrder {
            files: unique(Table::Files, &tables.files, |row| &row.path)?,
            entities: unique(Table::Entities, &tables.entities, |row| &row.key)?,
            externals: unique(Table::Externals, &tables.externals, |row| &row.key)?,
            targets: unique(Table::Targets, &tables.targets, |row| &row.key)?,
            scopes: if manifest.is_composite() {
                sorted_ids(&manifest.scopes, Scope::identity)
            } else {
                sorted_ids(&manifest.scopes, |row| &row.path)
            },
        };
        let mut model = Self {
            files: (0..tables.files.len())
                .map(|_| FileLinks::default())
                .collect(),
            entities: (0..tables.entities.len())
                .map(|_| EntityLinks::default())
                .collect(),
            inbound_external: vec![Vec::new(); tables.externals.len()],
            relations: Vec::new(),
            root_entities: Vec::new(),
            manifest,
            tables,
            source_limit,
            order,
            summary_basis: OnceLock::new(),
        };
        model.check_files()?;
        model.link_entities()?;
        model.link_targets()?;
        model.link_relations()?;
        model.link_syntax()?;
        model.link_gaps()?;
        Ok(model)
    }

    pub(crate) fn entity_index(&self, key: &str) -> Option<usize> {
        find(
            &self.order.entities,
            &self.tables.entities,
            |row| &row.key,
            key,
        )
    }

    pub(crate) fn external_index(&self, key: &str) -> Option<usize> {
        find(
            &self.order.externals,
            &self.tables.externals,
            |row| &row.key,
            key,
        )
    }

    pub(crate) fn file_index(&self, path: &str) -> Option<usize> {
        find(&self.order.files, &self.tables.files, |row| &row.path, path)
    }

    pub(crate) fn target_index(&self, key: &str) -> Option<usize> {
        find(
            &self.order.targets,
            &self.tables.targets,
            |row| &row.key,
            key,
        )
    }

    pub(crate) fn scope_index(&self, identity: &str) -> Option<usize> {
        let name: fn(&Scope) -> &str = if self.manifest.is_composite() {
            Scope::identity
        } else {
            |scope| &scope.path
        };
        find(&self.order.scopes, &self.manifest.scopes, name, identity)
    }

    pub(crate) fn file_scope(&self, mut path: &str) -> Option<usize> {
        if self.manifest.is_composite() {
            if let Some(file) = self.file_index(path) {
                return self.scope_index(self.tables.files[file].scope.as_deref()?);
            }
            let mut candidates = self
                .manifest
                .scopes
                .iter()
                .enumerate()
                .rev()
                .filter(|(_, scope)| scope_contains_file(&scope.path, path));
            let (index, first) = candidates.next()?;
            return candidates
                .next()
                .is_none_or(|(_, second)| second.path != first.path)
                .then_some(index);
        }
        while let Some((parent, _)) = path.rsplit_once('/') {
            if let Some(scope) = self.scope_index(parent) {
                return Some(scope);
            }
            path = parent;
        }
        self.scope_index(".")
    }

    pub(crate) fn node_key(&self, id: u32) -> &str {
        let index = id as usize;
        match index.checked_sub(self.entities.len()) {
            Some(external) => &self.tables.externals[external].key,
            None => &self.tables.entities[index].key,
        }
    }

    fn check_files(&self) -> Result<(), LoadError> {
        for (index, file) in self.tables.files.iter().enumerate() {
            if !valid_path(&file.path)
                || file.test == Some(FileTest::Unknown)
                || file.sha256.len() != 64
                || !file.sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return Err(LoadError::row(
                    Table::Files,
                    index,
                    LoadErrorKind::Malformed,
                    "invalid file path, digest or test flag",
                ));
            }
        }
        Ok(())
    }

    fn link_targets(&self) -> Result<(), LoadError> {
        for (index, target) in self.tables.targets.iter().enumerate() {
            let error = |kind, message| LoadError::row(Table::Targets, index, kind, message);
            let scope = self
                .scope_index(&target.scope)
                .ok_or_else(|| error(LoadErrorKind::Dangling, "target scope is missing"))?;
            if self.manifest.scopes[scope].layers.build != LayerState::Present
                || target.key.is_empty()
            {
                return Err(error(
                    LoadErrorKind::Malformed,
                    "target requires a key and a present build layer",
                ));
            }
            if let Some(entity) = &target.entity {
                let entity = self
                    .entity_index(entity)
                    .ok_or_else(|| error(LoadErrorKind::Dangling, "target entity is missing"))?;
                if target.root.as_ref().is_none_or(|root| {
                    self.tables.entities[entity].symbol.as_deref() != Some(root.symbol.as_str())
                }) {
                    return Err(error(
                        LoadErrorKind::Malformed,
                        "target root and entity symbols differ",
                    ));
                }
            }
            if let Some(anchor) = target.root.as_ref().and_then(|root| root.anchor.as_ref())
                && !valid_path(&anchor.file)
            {
                return Err(error(
                    LoadErrorKind::Malformed,
                    "invalid target anchor path",
                ));
            }
        }
        for (index, file) in self.tables.files.iter().enumerate() {
            let error = |kind, message| LoadError::row(Table::Files, index, kind, message);
            let scope = self.file_scope(&file.path);
            if (file.targets.is_some() || file.test.is_some() || file.constraint.is_some())
                && !scope.is_some_and(|scope| {
                    self.manifest.scopes[scope].layers.build == LayerState::Present
                })
            {
                return Err(error(
                    LoadErrorKind::Malformed,
                    "file build facts lack a present build layer",
                ));
            }
            if let Some(targets) = &file.targets {
                if targets.is_empty() || targets.windows(2).any(|pair| pair[0] >= pair[1]) {
                    return Err(error(
                        LoadErrorKind::Malformed,
                        "file targets must be distinct and ordered",
                    ));
                }
                for key in targets {
                    let target = self
                        .target_index(key)
                        .ok_or_else(|| error(LoadErrorKind::Dangling, "file target is missing"))?;
                    if self.scope_index(&self.tables.targets[target].scope) != scope {
                        return Err(error(
                            LoadErrorKind::Malformed,
                            "file target belongs to a different scope",
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    fn link_entities(&mut self) -> Result<(), LoadError> {
        for &index in &self.order.entities {
            let row = &self.tables.entities[index];
            let error = |kind, message| LoadError::row(Table::Entities, index, kind, message);
            if row.key.is_empty()
                || row.role == Some(Role::Unknown)
                || row.key_stability == Some(KeyStability::Unknown)
                || row.test == Some(EntityTest::Unknown)
                || ((row.group || row.r#virtual)
                    && (row.def.is_some() || row.decls.is_some() || row.member_of.is_some()))
                || (row.group && row.r#virtual)
                || (row.decls.is_some() && (row.def.is_some() || row.member_of.is_some()))
                || (!row.group && !row.r#virtual && row.def.is_none() && row.decls.is_none())
                || (row.member_of.is_some() && row.def.is_none())
            {
                return Err(error(
                    LoadErrorKind::Malformed,
                    "invalid entity variant or enum",
                ));
            }
            if let Some(parent) = &row.parent {
                let parent = self
                    .entity_index(parent)
                    .ok_or_else(|| error(LoadErrorKind::Dangling, "entity parent is missing"))?;
                self.entities[index].parent = Some(parent);
                self.entities[parent].children.push(index);
            } else {
                self.root_entities.push(index);
            }
            if let Some(group) = &row.member_of {
                let group = self
                    .entity_index(group)
                    .filter(|&id| self.tables.entities[id].group)
                    .ok_or_else(|| error(LoadErrorKind::Dangling, "entity group is missing"))?;
                self.entities[index].group = Some(group);
                self.entities[group].members.push(index);
            }
            if let Some(def) = &row.def {
                let file = self.checked_site(Table::Entities, index, &def.file, def.name)?;
                if def.body.is_some_and(|range| !ordered(range)) {
                    return Err(error(LoadErrorKind::Malformed, "reversed definition body"));
                }
                self.files[file].entities.push(index);
            }
            if let Some(decls) = &row.decls {
                if decls.len() < 2
                    || decls
                        .windows(2)
                        .any(|pair| (&pair[0].file, pair[0].name) >= (&pair[1].file, pair[1].name))
                {
                    return Err(error(
                        LoadErrorKind::Malformed,
                        "declarations must be distinct and ordered",
                    ));
                }
                for decl in decls {
                    let file = self.checked_site(Table::Entities, index, &decl.file, decl.name)?;
                    if self.files[file].entities.last() != Some(&index) {
                        self.files[file].entities.push(index);
                    }
                }
            }
        }
        for (index, row) in self.tables.externals.iter().enumerate() {
            if self.entity_index(&row.key).is_some() {
                return Err(LoadError::row(
                    Table::Externals,
                    index,
                    LoadErrorKind::Duplicate,
                    "external and entity share a key",
                ));
            }
        }
        self.check_cycles()
    }

    fn check_cycles(&self) -> Result<(), LoadError> {
        let mut state = vec![0_u8; self.entities.len()];
        for index in 0..state.len() {
            let mut cursor = Some(index);
            while let Some(id) = cursor {
                match state[id] {
                    0 => state[id] = 1,
                    1 => {
                        return Err(LoadError::row(
                            Table::Entities,
                            id,
                            LoadErrorKind::Cycle,
                            "containment cycle",
                        ));
                    }
                    _ => break,
                }
                cursor = self.entities[id].parent;
            }
            cursor = Some(index);
            while let Some(id) = cursor.filter(|&id| state[id] == 1) {
                state[id] = 2;
                cursor = self.entities[id].parent;
            }
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "validate and index each relation in one pass while its original row number is known"
    )]
    fn link_relations(&mut self) -> Result<(), LoadError> {
        let rows = std::mem::take(&mut self.tables.relations);
        let mut compact = Vec::with_capacity(rows.len());
        for (index, row) in rows.into_iter().enumerate() {
            let RelationRow {
                from,
                to,
                rel,
                roles,
                mechanism,
                resolution,
                sites,
                mut syntax_import_sites,
                evidence,
                observed_symbol,
                src,
            } = row;
            let error = |kind, message| LoadError::row(Table::Relations, index, kind, message);
            let source = self
                .entity_index(&from)
                .ok_or_else(|| error(LoadErrorKind::Dangling, "relation source is missing"))?;
            let destination = self.entity_index(&to);
            let node = destination
                .or_else(|| self.external_index(&to).map(|id| self.entities.len() + id))
                .ok_or_else(|| error(LoadErrorKind::Dangling, "relation destination is missing"))?;
            if rel == Rel::Unknown
                || mechanism == Some(Mechanism::Unrecognised)
                || resolution == Some(Resolution::Unknown)
                || roles
                    .as_ref()
                    .is_some_and(|roles| roles.contains(&RefRole::Unknown))
                || (rel != Rel::Ref && (roles.is_some() || syntax_import_sites.is_some()))
                || (rel != Rel::Call
                    && (mechanism.is_some()
                        || resolution.is_some()
                        || evidence.is_some()
                        || sites.is_none()))
                || (rel == Rel::Call
                    && (mechanism.is_none() || resolution.is_none() || evidence.is_none()))
            {
                return Err(error(LoadErrorKind::Malformed, "invalid relation fields"));
            }
            for site in sites
                .iter()
                .flatten()
                .chain(syntax_import_sites.iter().flatten())
            {
                let file = self.checked_site(Table::Relations, index, site.file(), site.range())?;
                self.link_relation_file(file, index);
            }
            if let Some(imports) = &mut syntax_import_sites {
                imports.sort_unstable();
            }
            for observation in evidence.iter().flatten() {
                if let Some(path) = &observation.file {
                    let file = self.file_index(path).ok_or_else(|| {
                        error(LoadErrorKind::Dangling, "evidence file is missing")
                    })?;
                    if let (Some(line), Some(col), Some([end_line, end_col])) =
                        (observation.line, observation.col, observation.end)
                        && (line, col) > (end_line, end_col)
                    {
                        return Err(error(LoadErrorKind::Malformed, "reversed evidence range"));
                    }
                    if observation.line.is_none()
                        || (observation.end.is_some() && observation.col.is_none())
                    {
                        return Err(error(
                            LoadErrorKind::Malformed,
                            "evidence location is incomplete",
                        ));
                    }
                    self.link_relation_file(file, index);
                } else if observation.line.is_some()
                    || observation.col.is_some()
                    || observation.end.is_some()
                {
                    return Err(error(
                        LoadErrorKind::Malformed,
                        "evidence has a position without a file",
                    ));
                }
            }
            self.entities[source].outgoing.push(index);
            if let Some(destination) = destination {
                self.entities[destination].incoming.push(index);
            } else {
                self.inbound_external[node - self.entities.len()].push(index);
            }
            compact.push(Relation {
                from: u32::try_from(source).expect("entity count is bounded by the record limit"),
                to: u32::try_from(node).expect("node count is bounded by the record limit"),
                rel,
                roles,
                mechanism,
                resolution,
                sites,
                syntax_import_sites,
                evidence,
                observed_symbol,
                src,
            });
        }
        self.relations = compact;
        Ok(())
    }

    fn link_relation_file(&mut self, file: usize, relation: usize) {
        let links = &mut self.files[file].relations;
        if links.last() != Some(&relation) {
            links.push(relation);
        }
    }

    fn link_syntax(&mut self) -> Result<(), LoadError> {
        for (index, row) in self.tables.syntax.iter().enumerate() {
            let error = |kind, message| LoadError::row(Table::Syntax, index, kind, message);
            let entity = self
                .entity_index(&row.key)
                .ok_or_else(|| error(LoadErrorKind::Dangling, "syntax entity is missing"))?;
            if self.entities[entity].syntax.replace(index).is_some() {
                return Err(error(LoadErrorKind::Duplicate, "duplicate syntax entity"));
            }
            if let Some(outline) = &row.outline {
                if self.tables.entities[entity].def.is_none() {
                    return Err(error(
                        LoadErrorKind::Dangling,
                        "outline has no defining file",
                    ));
                }
                if !valid_outline(outline) {
                    return Err(error(
                        LoadErrorKind::Malformed,
                        "invalid outline kind or range",
                    ));
                }
            }
        }
        Ok(())
    }

    fn link_gaps(&mut self) -> Result<(), LoadError> {
        for (index, gap) in self.tables.gaps.iter().enumerate() {
            let error = |kind, message| LoadError::row(Table::Gaps, index, kind, message);
            if gap.gap == GapKind::Unrecognised
                || gap.layer == Some(Layer::Unknown)
                || gap.detail == Some(FailedDetail::Unknown)
                || gap.file.as_deref().is_some_and(|path| !valid_path(path))
                || gap
                    .anchor
                    .as_ref()
                    .is_some_and(|anchor| !valid_path(&anchor.file))
            {
                return Err(error(LoadErrorKind::Malformed, "invalid gap enum or path"));
            }
            if gap
                .scope
                .as_deref()
                .is_some_and(|path| self.scope_index(path).is_none())
                || gap
                    .target
                    .as_deref()
                    .is_some_and(|key| self.target_index(key).is_none())
                || gap
                    .keys
                    .iter()
                    .flatten()
                    .any(|key| self.entity_index(key).is_none())
            {
                return Err(error(
                    LoadErrorKind::Dangling,
                    "gap references a missing scope, target or entity",
                ));
            }
            if let Some(range) = gap.range {
                let file = gap
                    .file
                    .as_deref()
                    .ok_or_else(|| error(LoadErrorKind::Dangling, "ranged gap has no file"))?;
                self.checked_site(Table::Gaps, index, file, range)?;
            }
            let file = gap.file.as_deref().or_else(|| {
                (gap.gap == GapKind::UnresolvedRoot)
                    .then_some(gap.anchor.as_ref())
                    .flatten()
                    .map(|anchor| anchor.file.as_str())
            });
            if let Some(file) = file.and_then(|path| self.file_index(path)) {
                self.files[file].gaps.push(index);
            }
        }
        Ok(())
    }

    fn checked_site(
        &self,
        table: Table,
        index: usize,
        path: &str,
        range: Range,
    ) -> Result<usize, LoadError> {
        if !ordered(range) {
            return Err(LoadError::row(
                table,
                index,
                LoadErrorKind::Malformed,
                "reversed range",
            ));
        }
        self.file_index(path).ok_or_else(|| {
            LoadError::row(
                table,
                index,
                LoadErrorKind::Dangling,
                "range references a missing file",
            )
        })
    }

    pub(crate) fn entity_scopes(&self, entity: usize) -> BTreeSet<usize> {
        if self.manifest.is_composite() {
            return split_scoped_key(&self.tables.entities[entity].key)
                .and_then(|(scope, _)| self.scope_index(scope))
                .into_iter()
                .collect();
        }
        let mut scopes = BTreeSet::new();
        let mut pending = vec![entity];
        while let Some(index) = pending.pop() {
            let row = &self.tables.entities[index];
            let direct = row
                .def
                .iter()
                .map(|definition| definition.file.as_str())
                .chain(
                    row.decls
                        .iter()
                        .flatten()
                        .map(|declaration| declaration.file.as_str()),
                );
            scopes.extend(direct.filter_map(|path| self.file_scope(path)));
            if row.def.is_none() && row.decls.is_none() {
                pending.extend(self.entities[index].children.iter().copied());
            }
        }
        for &member in &self.entities[entity].members {
            if let Some(def) = &self.tables.entities[member].def {
                scopes.extend(self.file_scope(&def.file));
            }
        }
        scopes
    }
}

pub(crate) fn ordered(range: Range) -> bool {
    range.start() <= range.end()
}

fn valid_outline(outline: &[OutlineNode]) -> bool {
    let mut pending: Vec<_> = outline.iter().collect();
    while let Some(node) = pending.pop() {
        if node.k == OutlineKind::Unknown
            || !ordered(node.range)
            || [node.callee, node.tag, node.name, node.target]
                .into_iter()
                .flatten()
                .any(|range| !ordered(range))
        {
            return false;
        }
        pending.extend(node.children.iter().flatten());
    }
    true
}
