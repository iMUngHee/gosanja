use std::collections::{BTreeMap, BTreeSet};

use crate::identity::{Parsed, Symbol, assign_keys, parse};

use super::{
    EntityBody, EntityRow, ExternalRow, FailedDetail, FileRow, GapKind, GapRow, Layer, LayerState,
    Manifest, RefRole, Rel, RelationRow, Scope, SyntaxRow, TargetRow, innermost_body,
    owning_bodies, scope_contains_file, scope_id, split_scoped_key,
};

/// Indexed table rows with positions in their containing documents.
#[derive(Debug)]
pub struct CompositeRows<'a> {
    pub manifest: &'a Manifest,
    pub files: SnapshotTable<'a, FileRow>,
    pub entities: SnapshotTable<'a, EntityRow>,
    pub externals: SnapshotTable<'a, ExternalRow>,
    pub relations: SnapshotTable<'a, RelationRow>,
    pub syntax: SnapshotTable<'a, SyntaxRow>,
    pub targets: SnapshotTable<'a, TargetRow>,
    pub gaps: SnapshotTable<'a, GapRow>,
}

/// A decoded table, optionally carrying its original JSONL line numbers.
#[derive(Debug)]
pub enum SnapshotTable<'a, T> {
    Numbered(&'a [(usize, T)]),
    Sequential(&'a [T]),
}

impl<'a, T> SnapshotTable<'a, T> {
    pub(crate) fn iter(&self) -> impl Iterator<Item = (usize, &'a T)> + '_ {
        let count = match self {
            Self::Numbered(rows) => rows.len(),
            Self::Sequential(rows) => rows.len(),
        };
        (0..count).map(|index| match self {
            Self::Numbered(rows) => (rows[index].0, &rows[index].1),
            Self::Sequential(rows) => (index + 1, &rows[index]),
        })
    }
}

/// A failed ownership or identity invariant in the composite snapshot profile.
#[derive(Debug, PartialEq, Eq)]
pub struct CompositeIssue {
    pub file: &'static str,
    pub line: Option<usize>,
    pub code: &'static str,
    pub detail: String,
}

/// Find exact global symbols that are candidates for resolving external references.
/// A group or several declarations makes the symbol ambiguous.
pub fn declaration_candidates<'a>(
    entities: impl IntoIterator<Item = &'a EntityRow>,
) -> BTreeMap<&'a str, Option<&'a str>> {
    let mut declarations = BTreeMap::new();
    for entity in entities {
        if entity.r#virtual || entity.member_of.is_some() {
            continue;
        }
        if let Some(symbol) = &entity.symbol
            && (entity.group || entity.def.is_some() || entity.decls.is_some())
        {
            declarations
                .entry(symbol.as_str())
                .and_modify(|previous| *previous = None)
                .or_insert((!entity.group).then_some(entity.key.as_str()));
        }
    }
    declarations
}

fn owner(key: &str) -> Option<&str> {
    split_scoped_key(key).map(|(scope, _)| scope)
}

fn layer_state(scope: &Scope, layer: Layer) -> LayerState {
    match layer {
        Layer::Base => scope.layers.base,
        Layer::Syntax => scope.layers.syntax,
        Layer::Calls => scope.layers.calls,
        Layer::Build => scope.layers.build,
        Layer::Unknown => LayerState::Unknown,
    }
}

fn source_adapter(src: &str, scope: &Scope) -> bool {
    src.strip_prefix("adapter:").is_none_or(|rest| {
        rest.split_once('/').is_some_and(|(name, _)| {
            scope
                .adapter
                .as_ref()
                .is_some_and(|adapter| adapter.name == name)
        })
    })
}

type Issues = Vec<CompositeIssue>;

fn issue(
    issues: &mut Issues,
    file: &'static str,
    line: Option<usize>,
    code: &'static str,
    detail: impl Into<String>,
) {
    issues.push(CompositeIssue {
        file,
        line,
        code,
        detail: detail.into(),
    });
}

/// Check facts that depend on explicit producer ownership, for native and WASM readers alike.
#[must_use]
pub fn check_composite(rows: &CompositeRows<'_>) -> Vec<CompositeIssue> {
    let mut issues = Vec::new();
    let scopes = scopes(rows.manifest, &mut issues);
    let mut files = BTreeMap::new();
    for (line, row) in rows.files.iter() {
        let valid = row
            .scope
            .as_deref()
            .and_then(|id| scopes.get(id))
            .is_some_and(|scope| {
                scope.layers.base == LayerState::Present
                    && scope_contains_file(&scope.path, &row.path)
            });
        if !valid {
            issue(
                &mut issues,
                "files.jsonl",
                Some(line),
                "file-owner",
                &row.path,
            );
        }
        if let Some(id) = row.scope.as_deref() {
            files.insert(row.path.as_str(), id);
        }
        if row
            .targets
            .iter()
            .flatten()
            .any(|key| owner(key) != row.scope.as_deref())
        {
            issue(
                &mut issues,
                "files.jsonl",
                Some(line),
                "target-owner",
                &row.path,
            );
        }
    }
    let entities: BTreeMap<_, _> = rows
        .entities
        .iter()
        .map(|(_, row)| (row.key.as_str(), row))
        .collect();
    let externals: BTreeMap<_, _> = rows
        .externals
        .iter()
        .map(|(_, row)| (row.key.as_str(), row))
        .collect();
    let view = Ownership {
        scopes,
        files,
        entities,
        externals,
    };
    check_rows(rows, &view, &mut issues);
    let local = check_identities(rows, &view, &mut issues);
    check_relations(rows, &view, &local, &mut issues);
    check_gaps(rows, &view, &mut issues);
    issues
}

fn scopes<'a>(manifest: &'a Manifest, issues: &mut Issues) -> BTreeMap<&'a str, &'a Scope> {
    let mut scopes = BTreeMap::new();
    let mut previous = None;
    if manifest.scopes.len() < 2 {
        issue(
            issues,
            "manifest.json",
            None,
            "scope-count",
            "composition requires at least two declared scopes",
        );
    }
    for scope in &manifest.scopes {
        let (Some(id), Some(name)) = (scope.id.as_deref(), scope.requested_adapter.as_deref())
        else {
            issue(issues, "manifest.json", None, "scope-identity", &scope.path);
            continue;
        };
        let order = (scope.path.as_str(), name);
        let other_layers = [scope.layers.syntax, scope.layers.calls, scope.layers.build];
        let base_present = scope.layers.base == LayerState::Present;
        if id != scope_id(&scope.path, name)
            || name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            || previous.is_some_and(|prior| prior >= order)
            || scopes.insert(id, scope).is_some()
        {
            issue(issues, "manifest.json", None, "scope-identity", id);
        }
        if scope.adapter.as_ref().is_some_and(|a| a.name != name)
            || base_present && scope.adapter.is_none()
            || !matches!(
                scope.layers.base,
                LayerState::Absent | LayerState::Failed | LayerState::Present
            )
            || !base_present
                && (!scope.builds.is_empty()
                    || !scope.indexers.is_empty()
                    || other_layers.contains(&LayerState::Present))
            || scope.adapter.is_none() && other_layers.contains(&LayerState::Failed)
            || other_layers.contains(&LayerState::Unknown)
            || !scope.builds.windows(2).all(|pair| pair[0].id < pair[1].id)
        {
            issue(issues, "manifest.json", None, "scope-coverage", id);
        }
        previous = Some(order);
    }
    if !manifest
        .scopes
        .iter()
        .any(|scope| scope.layers.base == LayerState::Present)
    {
        issue(
            issues,
            "manifest.json",
            None,
            "no-admitted-base",
            "no scope has an admitted base",
        );
    }
    scopes
}

struct Ownership<'a> {
    scopes: BTreeMap<&'a str, &'a Scope>,
    files: BTreeMap<&'a str, &'a str>,
    entities: BTreeMap<&'a str, &'a EntityRow>,
    externals: BTreeMap<&'a str, &'a ExternalRow>,
}

impl<'a> Ownership<'a> {
    fn base(&self, id: Option<&str>) -> Option<&'a Scope> {
        id.and_then(|id| self.scopes.get(id).copied())
            .filter(|scope| scope.layers.base == LayerState::Present)
    }

    fn owns_file(&self, id: Option<&str>, file: &str) -> bool {
        id.is_some() && self.files.get(file).copied() == id
    }
}

fn check_rows(rows: &CompositeRows<'_>, view: &Ownership<'_>, issues: &mut Issues) {
    for (line, row) in rows.entities.iter() {
        let id = owner(&row.key);
        let related = row.parent.iter().chain(&row.member_of);
        let sites = row
            .def
            .iter()
            .map(|def| &def.file)
            .chain(row.decls.iter().flatten().map(|decl| &decl.file));
        if view.base(id).is_none_or(|scope| {
            !source_adapter(&row.src, scope)
                || row
                    .name_src
                    .as_deref()
                    .is_some_and(|src| !source_adapter(src, scope))
                || row
                    .def
                    .as_ref()
                    .and_then(|def| def.body_src.as_deref())
                    .is_some_and(|src| !source_adapter(src, scope))
        }) || related
            .into_iter()
            .any(|key| owner(key) != id || !view.entities.contains_key(key.as_str()))
            || sites.into_iter().any(|file| !view.owns_file(id, file))
        {
            issue(
                issues,
                "entities.jsonl",
                Some(line),
                "entity-owner",
                &row.key,
            );
        }
    }
    for (line, row) in rows.externals.iter() {
        if view
            .base(owner(&row.key))
            .is_none_or(|scope| !source_adapter(&row.src, scope))
        {
            issue(
                issues,
                "externals.jsonl",
                Some(line),
                "external-owner",
                &row.key,
            );
        }
    }
    for (line, row) in rows.syntax.iter() {
        if !view.entities.contains_key(row.key.as_str())
            || view.base(owner(&row.key)).is_none_or(|scope| {
                scope.layers.syntax != LayerState::Present || !source_adapter(&row.src, scope)
            })
        {
            issue(issues, "syntax.jsonl", Some(line), "syntax-owner", &row.key);
        }
    }
    for (line, row) in rows.targets.iter() {
        let id = Some(row.scope.as_str());
        if owner(&row.key) != id
            || view.base(id).is_none_or(|scope| {
                scope.layers.build != LayerState::Present || !source_adapter(&row.src, scope)
            })
            || row
                .entity
                .as_deref()
                .is_some_and(|key| owner(key) != id || !view.entities.contains_key(key))
            || row
                .root
                .as_ref()
                .and_then(|root| root.anchor.as_ref())
                .is_some_and(|anchor| !view.owns_file(id, &anchor.file))
        {
            issue(
                issues,
                "targets.jsonl",
                Some(line),
                "target-owner",
                &row.key,
            );
        }
    }
}

fn global(raw: &str) -> Option<Symbol<'_>> {
    match parse(raw).ok()? {
        Parsed::Global(symbol) => Some(symbol),
        Parsed::Local => None,
    }
}

type LocalSymbols<'a> = BTreeMap<&'a str, BTreeSet<&'a str>>;

#[expect(
    clippy::too_many_lines,
    reason = "virtual ancestry and the assigned local keys use one symbol table"
)]
fn check_identities<'a>(
    rows: &CompositeRows<'a>,
    view: &Ownership<'a>,
    issues: &mut Issues,
) -> LocalSymbols<'a> {
    let mut symbols: BTreeMap<&str, &str> = rows
        .entities
        .iter()
        .filter_map(|(_, e)| Some((e.key.as_str(), e.symbol.as_deref()?)))
        .collect();
    for (line, row) in rows.entities.iter() {
        let Some(symbol) = row.symbol.as_deref().and_then(global) else {
            continue;
        };
        let mut ancestors: Vec<_> = symbol.containers().collect();
        let mut current = row;
        loop {
            match (current.parent.as_deref(), ancestors.pop()) {
                (None, None) => break,
                (Some(parent), Some(raw)) if owner(parent) == owner(&row.key) => {
                    let Some(parent_row) = view.entities.get(parent) else {
                        break;
                    };
                    if let Some(existing) = symbols.get(parent) {
                        if *existing != raw || parent_row.member_of.is_some() {
                            issue(
                                issues,
                                "entities.jsonl",
                                Some(line),
                                "symbol-lineage",
                                &row.key,
                            );
                        }
                        break;
                    }
                    if parent_row.r#virtual && !parent_row.group {
                        symbols.insert(parent, raw);
                        current = parent_row;
                        continue;
                    }
                }
                _ => {}
            }
            issue(
                issues,
                "entities.jsonl",
                Some(line),
                "symbol-lineage",
                &row.key,
            );
            break;
        }
    }
    let mut parsed: BTreeMap<&str, BTreeMap<&str, Symbol<'_>>> = BTreeMap::new();
    let mut local = LocalSymbols::new();
    let named = rows
        .entities
        .iter()
        .map(|(n, e)| {
            (
                "entities.jsonl",
                n,
                e.key.as_str(),
                symbols.get(e.key.as_str()).copied(),
            )
        })
        .chain(rows.externals.iter().map(|(n, e)| {
            (
                "externals.jsonl",
                n,
                e.key.as_str(),
                Some(e.symbol.as_str()),
            )
        }));
    for (table, line, key, raw) in named {
        let (Some((id, _)), Some(raw)) = (split_scoped_key(key), raw) else {
            issue(issues, table, Some(line), "symbol-identity", key);
            continue;
        };
        let Some(symbol) = global(raw) else {
            issue(issues, table, Some(line), "symbol-identity", key);
            continue;
        };
        if view.entities.contains_key(key) {
            local.entry(id).or_default().insert(raw);
        }
        parsed.entry(id).or_default().insert(raw, symbol);
    }
    for (_, row) in rows.relations.iter() {
        if let (Some(id), Some(raw)) = (owner(&row.from), row.observed_symbol.as_deref())
            && let Some(symbol) = global(raw)
        {
            parsed.entry(id).or_default().insert(raw, symbol);
        }
    }
    let assigned: BTreeMap<_, _> = parsed
        .iter()
        .map(|(&id, symbols)| (id, assign_keys(symbols)))
        .collect();
    let rows = rows
        .entities
        .iter()
        .filter_map(|(n, e)| {
            Some((
                "entities.jsonl",
                n,
                e.key.as_str(),
                *symbols.get(e.key.as_str())?,
                e.member_of.as_deref(),
            ))
        })
        .chain(rows.externals.iter().map(|(n, e)| {
            (
                "externals.jsonl",
                n,
                e.key.as_str(),
                e.symbol.as_str(),
                None,
            )
        }));
    for (table, line, key, raw, group) in rows {
        let Some((id, key_part)) = split_scoped_key(key) else {
            continue;
        };
        let Some(expected) = assigned.get(id).and_then(|keys| keys.get(raw)) else {
            continue;
        };
        let matches = if let Some(group) = group {
            owner(group) == Some(id)
                && symbols.get(group) == Some(&raw)
                && view.entities.get(group).is_some_and(|group| group.group)
                && key_part
                    .strip_prefix(expected)
                    .and_then(|suffix| suffix.strip_prefix('~'))
                    .is_some_and(|n| {
                        !n.starts_with('0')
                            && n.parse::<u64>().is_ok_and(|number| number > 0)
                            && n.bytes().all(|b| b.is_ascii_digit())
                    })
        } else {
            key_part == expected
        };
        if !matches {
            issue(issues, table, Some(line), "symbol-key", key);
        }
    }
    local
}

fn check_relations(
    rows: &CompositeRows<'_>,
    view: &Ownership<'_>,
    local: &LocalSymbols<'_>,
    issues: &mut Issues,
) {
    let declarations = declaration_candidates(view.entities.values().copied());
    let mut bodies: BTreeMap<&str, Vec<EntityBody<'_>>> = BTreeMap::new();
    for (file, body) in rows
        .entities
        .iter()
        .filter_map(|(_, row)| EntityBody::of(row))
    {
        bodies.entry(file).or_default().push(body);
    }
    let bodies: BTreeMap<_, _> = bodies
        .into_iter()
        .map(|(file, list)| (file, owning_bodies(&list).0))
        .collect();
    for (line, row) in rows.relations.iter() {
        let id = owner(&row.from);
        let other = owner(&row.to);
        let sites = row.sites.as_deref().unwrap_or_default();
        if !view.entities.contains_key(row.from.as_str())
            || !view.entities.contains_key(row.to.as_str())
                && !view.externals.contains_key(row.to.as_str())
            || view.base(id).is_none_or(|scope| {
                !source_adapter(&row.src, scope)
                    || row.evidence.iter().flatten().any(|site| {
                        site.file
                            .as_deref()
                            .is_some_and(|file| !view.owns_file(id, file))
                            || site.build.as_ref().is_some_and(|build| {
                                !scope.builds.iter().any(|context| &context.id == build)
                            })
                    })
            })
            || sites
                .iter()
                .chain(row.syntax_import_sites.iter().flatten())
                .any(|site| !view.owns_file(id, site.file()))
        {
            issue(
                issues,
                "relations.jsonl",
                Some(line),
                "relation-owner",
                &row.from,
            );
        }
        if id == other && row.observed_symbol.is_none() {
            continue;
        }
        let verified = id.is_some_and(|id| {
            id != other.unwrap_or_default()
                && row.rel == Rel::Ref
                && row.src == "core:reference-in-body"
                && !sites.is_empty()
                && sites.windows(2).all(|pair| pair[0] < pair[1])
                && row
                    .roles
                    .as_ref()
                    .is_some_and(|roles| !roles.contains(&RefRole::Unknown))
                && row.mechanism.is_none()
                && row.resolution.is_none()
                && row.evidence.is_none()
                && row.observed_symbol.as_deref().is_some_and(|raw| {
                    global(raw).is_some()
                        && declarations.get(raw) == Some(&Some(row.to.as_str()))
                        && !local.get(id).is_some_and(|symbols| symbols.contains(raw))
                })
                && sites.iter().all(|site| {
                    view.owns_file(Some(id), site.file())
                        && bodies
                            .get(site.file())
                            .and_then(|list| innermost_body(list, site.range()))
                            == Some(row.from.as_str())
                })
        });
        if !verified {
            issue(
                issues,
                "relations.jsonl",
                Some(line),
                "cross-scope-reference",
                format!("{} -> {}", row.from, row.to),
            );
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "gap shapes and their stated outcomes are checked together"
)]
fn check_gaps(rows: &CompositeRows<'_>, view: &Ownership<'_>, issues: &mut Issues) {
    let targets: BTreeSet<_> = rows
        .targets
        .iter()
        .map(|(_, row)| row.key.as_str())
        .collect();
    let mut missing: BTreeMap<&str, usize> = BTreeMap::new();
    let mut layer_outcomes = BTreeMap::new();
    for (line, row) in rows.gaps.iter() {
        let id = row.scope.as_deref();
        let Some(scope) = id.and_then(|id| view.scopes.get(id).copied()) else {
            issue(
                issues,
                "gaps.jsonl",
                Some(line),
                "gap-owner",
                "gap names no declared scope",
            );
            continue;
        };
        let id = id.unwrap_or_default();
        let layer = row.layer.unwrap_or(Layer::Base);
        let state = layer_state(scope, layer);
        let base = scope.layers.base;
        let valid = match row.gap {
            GapKind::ScopeUnavailable => {
                *missing.entry(id).or_default() += 1;
                let reason = match row.code.as_deref() {
                    Some("scope-root-missing" | "adapter-not-installed") => {
                        (LayerState::Absent, false)
                    }
                    Some("adapter-describe-failed") => (LayerState::Failed, false),
                    Some("adapter-index-failed" | "adapter-base-invalid") => {
                        (LayerState::Failed, true)
                    }
                    _ => (LayerState::Unknown, false),
                };
                layer == Layer::Base
                    && row.layer.is_some()
                    && reason == (base, scope.adapter.is_some())
                    && row.file.is_none()
                    && row.range.is_none()
                    && row.src == "core:scope"
                    && row.keys.is_none()
                    && row.count.is_none()
                    && row.target.is_none()
                    && row.anchor.is_none()
                    && row.detail.is_none()
            }
            GapKind::MissingLayer | GapKind::FailedLayer => {
                *layer_outcomes.entry((id, layer)).or_insert(0) += 1;
                let blocked = row.detail == Some(FailedDetail::BaseUnavailable);
                layer != Layer::Base
                    && scope.adapter.is_some()
                    && (match row.gap {
                        GapKind::MissingLayer => state == LayerState::Absent && !blocked,
                        _ => {
                            state == LayerState::Failed
                                && (base == LayerState::Present) != blocked
                                && (!blocked || row.code.as_deref() == Some("base-unavailable"))
                        }
                    })
            }
            GapKind::AmbiguousScopeReference => {
                layer == Layer::Base
                    && row.layer.is_some()
                    && state == LayerState::Present
                    && row.src == "core:scope"
                    && row
                        .file
                        .as_deref()
                        .is_some_and(|file| view.owns_file(Some(id), file))
                    && row.range.is_some()
                    && row.keys.is_none()
                    && row.count.is_none()
                    && row.target.is_none()
                    && row.anchor.is_none()
                    && row.code.is_none()
                    && row.detail.is_none()
            }
            _ => base == LayerState::Present && state == LayerState::Present,
        };
        if !valid
            || !source_adapter(&row.src, scope)
            || row.keys.iter().flatten().any(|key| {
                owner(key) != Some(id)
                    || !view.entities.contains_key(key.as_str())
                        && !view.externals.contains_key(key.as_str())
            })
            || row
                .target
                .as_deref()
                .is_some_and(|key| owner(key) != Some(id) || !targets.contains(key))
            || row
                .file
                .as_deref()
                .is_some_and(|file| !scope_contains_file(&scope.path, file))
            || row
                .anchor
                .as_ref()
                .is_some_and(|anchor| !scope_contains_file(&scope.path, &anchor.file))
        {
            issue(issues, "gaps.jsonl", Some(line), "gap-coverage", id);
        }
    }
    for (&id, &scope) in &view.scopes {
        if missing.get(id).copied().unwrap_or_default()
            != usize::from(scope.layers.base != LayerState::Present)
        {
            issue(issues, "manifest.json", None, "scope-outcome", id);
        }
        for layer in [Layer::Syntax, Layer::Calls, Layer::Build] {
            let expected = scope.adapter.is_some()
                && matches!(
                    layer_state(scope, layer),
                    LayerState::Absent | LayerState::Failed
                );
            if layer_outcomes
                .get(&(id, layer))
                .copied()
                .unwrap_or_default()
                != usize::from(expected)
            {
                issue(issues, "manifest.json", None, "layer-outcome", id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::scoped_key;
    use serde_json::json;

    fn resolve_reference(version: &str, source: &str) -> Issues {
        resolve_reference_from(version, source, |_| {})
    }

    fn resolve_reference_from(
        version: &str,
        source: &str,
        change: impl FnOnce(&mut Vec<EntityRow>),
    ) -> Issues {
        let caller_scope = "caller@.";
        let target_scope = "target@other";
        let caller = scoped_key(caller_scope, "npm:caller:run().");
        let nested = scoped_key(caller_scope, "npm:caller:nested().");
        let container = scoped_key(
            caller_scope,
            if version == "1" {
                "npm:lib:Prefix/"
            } else {
                "npm:lib:Prefix/@1"
            },
        );
        let child = scoped_key(caller_scope, "npm:lib:Prefix/local().");
        let target = scoped_key(target_scope, "npm:lib:Prefix/");
        let raw = format!("scip npm lib {version} Prefix/");
        let manifest: Manifest = serde_json::from_value(json!({
            "format": "gosanja-snapshot", "schema": "0.10",
            "project": {"name": "fixture"}, "tool": {"name": "gosanja", "version": "0.7.0"},
            "scopes": [
                {"id": caller_scope, "path": ".", "requested_adapter": "caller",
                 "adapter": {"name": "caller", "version": "1.0", "contract": "0.8"},
                 "builds": [], "indexers": [], "layers": {"base":"present", "syntax":"not-requested",
                 "calls":"not-requested", "build":"not-requested"}},
                {"id": target_scope, "path": "other", "requested_adapter": "target",
                 "adapter": {"name": "target", "version": "1.0", "contract": "0.8"},
                 "builds": [], "indexers": [], "layers": {"base":"present", "syntax":"not-requested",
                 "calls":"not-requested", "build":"not-requested"}}
            ],
            "counts": {"files":2,"entities":5,"externals":0,"relations":1,"syntax":0,
                       "targets":0,"gaps":0,"dropped_local_references":0}
        })).unwrap();
        let files: Vec<FileRow> = serde_json::from_value(json!([
            {"path": "input", "scope": caller_scope, "bytes": 1, "lines": 10, "sha256": "0".repeat(64)},
            {"path": "other/input", "scope": target_scope, "bytes": 1, "lines": 10, "sha256": "0".repeat(64)},
        ])).unwrap();
        let mut entities: Vec<EntityRow> = serde_json::from_value(json!([
            {"key":caller, "symbol":"scip npm caller 1 run().", "name":"run", "src":"scip:example",
             "def":{"file":"input", "name":[0,0,0,1], "body":[0,0,9,0]}},
            {"key":nested, "symbol":"scip npm caller 1 nested().", "name":"nested", "src":"scip:example",
             "def":{"file":"input", "name":[2,0,2,1], "body":[2,0,5,0]}},
            {"key":container, "name":"Prefix", "virtual":true, "src":"core:containment"},
            {"key":child, "symbol":"scip npm lib 1 Prefix/local().", "name":"local",
             "parent":container, "src":"scip:example", "def":{"file":"input", "name":[7,0,7,1]}},
            {"key":target, "symbol":raw, "name":"Prefix", "src":"scip:example",
             "def":{"file":"other/input", "name":[0,0,0,1]}}
        ])).unwrap();
        change(&mut entities);
        let relations: Vec<RelationRow> = serde_json::from_value(json!([{
            "from": if source == "outer" { caller } else { nested },
            "to":target, "rel":"ref", "roles":["read"], "sites":[["input",3,0,3,1]],
            "src":"core:reference-in-body", "observed_symbol":raw
        }]))
        .unwrap();
        check_composite(&CompositeRows {
            manifest: &manifest,
            files: SnapshotTable::Sequential(&files),
            entities: SnapshotTable::Sequential(&entities),
            externals: SnapshotTable::Sequential(&[]),
            relations: SnapshotTable::Sequential(&relations),
            syntax: SnapshotTable::Sequential(&[]),
            targets: SnapshotTable::Sequential(&[]),
            gaps: SnapshotTable::Sequential(&[]),
        })
    }

    #[test]
    fn a_local_virtual_shadows_the_exact_symbol_and_keeps_its_qualifier_when_it_differs() {
        let shadowed = resolve_reference("1", "inner");
        assert_eq!(
            shadowed.iter().map(|issue| issue.code).collect::<Vec<_>>(),
            ["cross-scope-reference"]
        );
        let linked = resolve_reference("2", "inner");
        assert!(linked.is_empty(), "{linked:?}");
    }

    #[test]
    fn the_child_of_a_module_with_the_same_extent_owns_a_reference_across_scopes() {
        // `run` becomes a module and `nested` its child, both with the extent of the file.
        let share = |parented: bool| {
            move |entities: &mut Vec<EntityRow>| {
                let module = entities[0].key.clone();
                entities[0].role = Some(super::super::Role::Container);
                entities[1].parent = parented.then_some(module);
                let extent = entities[0].def.as_ref().and_then(|def| def.body);
                entities[1].def.as_mut().expect("a definition").body = extent;
            }
        };
        let codes = |source, parented| {
            let issues = resolve_reference_from("2", source, share(parented));
            issues.iter().map(|issue| issue.code).collect::<Vec<_>>()
        };
        assert!(!codes("inner", true).contains(&"cross-scope-reference"));
        assert!(codes("outer", true).contains(&"cross-scope-reference"));
        assert!(codes("inner", false).contains(&"cross-scope-reference"));
    }

    #[test]
    fn sharing_a_scope_and_a_range_does_not_make_the_outer_body_the_owner() {
        let wrong_body = resolve_reference("2", "outer");
        assert_eq!(
            wrong_body
                .iter()
                .map(|issue| issue.code)
                .collect::<Vec<_>>(),
            ["cross-scope-reference"]
        );
    }
}
