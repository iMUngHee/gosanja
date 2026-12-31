//! Composes graphs from independently checked adapter scopes.

use std::collections::{BTreeMap, BTreeSet};
use std::io;

use gosanja_schema::snapshot::{
    GapKind, GapRow, Layer, LayerState, Project, Rel, Scope, scope_id, scoped_key, split_scoped_key,
};

use crate::graph::{CompositeSnapshot, Snapshot, is_valid_path};
use crate::source::SourceReader;
use crate::validate;
use crate::write;

/// A run whose graph and recorded source bytes passed the single-root snapshot checks.
#[derive(Debug)]
pub struct IndexedScope {
    path: String,
    graph: Snapshot,
}

impl IndexedScope {
    /// Checks an adapter's graph before it enters the project-wide composition.
    ///
    /// # Errors
    /// Returns invalid data for an invalid scope path, a non-adapter graph, or a
    /// snapshot rejected by the single-root validator.
    pub fn admit(path: String, graph: Snapshot, source: &dyn SourceReader) -> io::Result<Self> {
        if !valid_scope_path(&path)
            || graph.scope.adapter.is_none()
            || graph.scope.layers.base != LayerState::Present
        {
            return Err(invalid(
                "expected one admitted adapter graph and a portable scope path",
            ));
        }
        let files = write::serialise(&graph);
        let diagnostics = validate::validate(&files, Some(source)).map_err(invalid)?;
        if let Some(diagnostic) = diagnostics.first() {
            return Err(invalid(diagnostic));
        }
        Ok(Self { path, graph })
    }
}

/// The outcome of one requested adapter scope.
#[derive(Debug)]
pub enum ScopeInput {
    /// A successfully indexed scope and its recorded facts.
    Indexed(Box<IndexedScope>),
    /// A declared scope with an unavailable base.
    Unavailable {
        /// Scope metadata, including the requested adapter name.
        scope: Box<Scope>,
        /// The scope's base diagnostic and optional layer outcomes.
        gaps: Vec<GapRow>,
    },
}

fn invalid(detail: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, detail.to_string())
}

fn valid_scope_path(path: &str) -> bool {
    path == "." || !path.contains('\0') && is_valid_path(path)
}

/// Translates each admitted graph into project coordinates and combines the facts.
///
/// # Errors
/// Refuses duplicate declared scopes or file ownership, missing producer metadata,
/// or a composition without an admitted base.
///
/// # Panics
/// Panics if an internally constructed `IndexedScope` lacks its admitted producer.
pub fn compose(project: Project, inputs: Vec<ScopeInput>) -> io::Result<CompositeSnapshot> {
    if inputs.len() < 2 {
        return Err(invalid("composition requires at least two declared scopes"));
    }
    let mut merged = CompositeSnapshot {
        project,
        scopes: Vec::new(),
        files: Vec::new(),
        entities: Vec::new(),
        externals: Vec::new(),
        relations: Vec::new(),
        syntax: Vec::new(),
        targets: Vec::new(),
        gaps: Vec::new(),
        dropped_local_references: 0,
    };
    let mut ids = BTreeSet::new();
    let mut owners = BTreeMap::new();
    for input in inputs {
        match input {
            ScopeInput::Indexed(indexed) => {
                let IndexedScope { path, mut graph } = *indexed;
                let adapter = graph
                    .scope
                    .adapter
                    .as_ref()
                    .expect("an admitted adapter graph records its producer");
                let id = scope_id(&path, &adapter.name);
                claim_scope(&mut ids, &id)?;
                graph.scope.path.clone_from(&path);
                graph.scope.requested_adapter = Some(adapter.name.clone());
                graph.scope.id = Some(id.clone());
                Frame {
                    path: &path,
                    id: &id,
                }
                .apply(&mut graph);
                for file in &graph.files {
                    if let Some(previous) = owners.insert(file.path.clone(), id.clone()) {
                        let mut claimants = [previous.as_str(), id.as_str()];
                        claimants.sort_unstable();
                        return Err(invalid(format!(
                            "file {} was indexed by both {} and {}",
                            file.path, claimants[0], claimants[1]
                        )));
                    }
                }
                merged.scopes.push(graph.scope);
                merged.files.extend(graph.files);
                merged.entities.extend(graph.entities);
                merged.externals.extend(graph.externals);
                merged.relations.extend(graph.relations);
                merged.syntax.extend(graph.syntax);
                merged.targets.extend(graph.targets);
                merged.gaps.extend(graph.gaps);
                merged.dropped_local_references += graph.dropped_local_references;
            }
            ScopeInput::Unavailable {
                mut scope,
                mut gaps,
            } => {
                let name = scope.requested_adapter.as_deref().ok_or_else(|| {
                    invalid("an unavailable scope must identify the requested adapter")
                })?;
                if !valid_scope_path(&scope.path) || scope.layers.base == LayerState::Present {
                    return Err(invalid("invalid unavailable scope"));
                }
                let id = scope_id(&scope.path, name);
                claim_scope(&mut ids, &id)?;
                for gap in &mut gaps {
                    gap.scope = Some(id.clone());
                }
                scope.id = Some(id);
                merged.scopes.push(*scope);
                merged.gaps.extend(gaps);
            }
        }
    }
    if !merged
        .scopes
        .iter()
        .any(|scope| scope.layers.base == LayerState::Present)
    {
        return Err(invalid("none of the declared scopes supplied a base index"));
    }
    merged.scopes.sort_by(|left, right| {
        (&left.path, &left.requested_adapter).cmp(&(&right.path, &right.requested_adapter))
    });
    resolve_external_refs(&mut merged);
    Ok(merged)
}

fn claim_scope(ids: &mut BTreeSet<String>, id: &str) -> io::Result<()> {
    if !ids.insert(id.to_owned()) {
        return Err(invalid(format!("scope {id} was declared more than once")));
    }
    Ok(())
}

struct Frame<'a> {
    path: &'a str,
    id: &'a str,
}

impl Frame<'_> {
    fn qualify(&self, key: &mut String) {
        *key = scoped_key(self.id, key);
    }

    fn file(&self, file: &mut String) {
        if self.path != "." && is_valid_path(file) {
            *file = format!("{}/{file}", self.path);
        }
    }

    fn apply(&self, graph: &mut Snapshot) {
        for row in &mut graph.files {
            self.file(&mut row.path);
            row.scope = Some(self.id.to_owned());
            for target in row.targets.iter_mut().flatten() {
                self.qualify(target);
            }
        }
        for row in &mut graph.entities {
            self.qualify(&mut row.key);
            for key in row.parent.iter_mut().chain(&mut row.member_of) {
                self.qualify(key);
            }
            if let Some(def) = &mut row.def {
                self.file(&mut def.file);
            }
            for site in row.decls.iter_mut().flatten() {
                self.file(&mut site.file);
            }
        }
        for row in &mut graph.externals {
            self.qualify(&mut row.key);
        }
        for row in &mut graph.relations {
            self.qualify(&mut row.from);
            self.qualify(&mut row.to);
            for site in row
                .sites
                .iter_mut()
                .chain(&mut row.syntax_import_sites)
                .flatten()
            {
                self.file(&mut site.0);
            }
            for file in row
                .evidence
                .iter_mut()
                .flatten()
                .filter_map(|site| site.file.as_mut())
            {
                self.file(file);
            }
        }
        for row in &mut graph.syntax {
            self.qualify(&mut row.key);
        }
        for row in &mut graph.targets {
            self.id.clone_into(&mut row.scope);
            self.qualify(&mut row.key);
            if let Some(entity) = &mut row.entity {
                self.qualify(entity);
            }
            if let Some(anchor) = row.root.as_mut().and_then(|root| root.anchor.as_mut()) {
                self.file(&mut anchor.file);
            }
        }
        for row in &mut graph.gaps {
            row.scope = Some(self.id.to_owned());
            for key in row.keys.iter_mut().flatten().chain(&mut row.target) {
                self.qualify(key);
            }
            if let Some(file) = &mut row.file {
                self.file(file);
            }
            if let Some(anchor) = &mut row.anchor {
                self.file(&mut anchor.file);
            }
        }
    }
}

fn resolve_external_refs(merged: &mut CompositeSnapshot) {
    let declarations = gosanja_schema::snapshot::declaration_candidates(&merged.entities);
    let externals: BTreeMap<_, _> = merged
        .externals
        .iter()
        .map(|external| (external.key.as_str(), external.symbol.as_str()))
        .collect();
    let mut redirected = BTreeSet::new();
    for row in &mut merged.relations {
        if row.rel != Rel::Ref {
            continue;
        }
        let Some(symbol) = externals.get(row.to.as_str()) else {
            continue;
        };
        let (owner, _) = split_scoped_key(&row.from).expect("composed entities have scoped keys");
        match declarations.get(symbol) {
            Some(Some(target))
                if split_scoped_key(target).is_some_and(|(scope, _)| scope != owner) =>
            {
                redirected.insert(std::mem::replace(&mut row.to, (*target).to_owned()));
                row.observed_symbol = Some((*symbol).to_owned());
            }
            Some(None) => {
                for site in row.sites.iter().flatten() {
                    let mut gap = GapRow::new(GapKind::AmbiguousScopeReference, "core:scope");
                    gap.scope = Some(owner.to_owned());
                    gap.layer = Some(Layer::Base);
                    gap.file = Some(site.file().to_owned());
                    gap.range = Some(site.range());
                    merged.gaps.push(gap);
                }
            }
            _ => {}
        }
    }
    let used: BTreeSet<_> = merged.relations.iter().map(|row| row.to.as_str()).collect();
    merged
        .externals
        .retain(|row| !redirected.contains(&row.key) || used.contains(row.key.as_str()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph;
    use crate::source::FsSource;
    use gosanja_schema::snapshot::{AdapterInfo, Manifest};
    use std::path::Path;

    fn part(path: &str, adapter: &str) -> ScopeInput {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/rust-basic");
        let source = FsSource::new(&root).unwrap();
        let mut index = include_bytes!("../../../fixtures/rust-basic/index.scip").as_slice();
        let mut graph = graph::build(&mut index, &source, "fixture").unwrap();
        graph.scope.adapter = Some(AdapterInfo {
            name: adapter.to_owned(),
            version: "1.0.0".to_owned(),
            contract: "0.9".to_owned(),
        });
        graph.scope.layers.syntax = LayerState::NotRequested;
        graph.scope.layers.calls = LayerState::NotRequested;
        graph.scope.layers.build = LayerState::NotRequested;
        ScopeInput::Indexed(Box::new(
            IndexedScope::admit(path.to_owned(), graph, &source).unwrap(),
        ))
    }

    fn project() -> Project {
        Project {
            name: "fixture".to_owned(),
        }
    }

    #[test]
    fn writes_root_and_nested_rows_in_one_graph_independent_of_input_order() {
        let first = compose(
            project(),
            vec![part("nested", "second"), part(".", "first")],
        )
        .unwrap();
        let reversed = compose(
            project(),
            vec![part(".", "first"), part("nested", "second")],
        )
        .unwrap();
        let bytes = write::serialise_composite(&first);
        assert_eq!(bytes.named(), write::serialise_composite(&reversed).named());
        let diagnostics = crate::validate::validate(&bytes, None).unwrap();
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let manifest: Manifest =
            serde_json::from_slice(bytes.manifest.as_deref().unwrap()).unwrap();
        assert_eq!(manifest.schema, "0.12");
        assert_eq!(
            manifest
                .scopes
                .iter()
                .map(|scope| scope.id.as_deref())
                .collect::<Vec<_>>(),
            [Some("first@."), Some("second@nested")],
        );
        assert!(
            first
                .files()
                .iter()
                .any(|file| file.path == "src/lib.rs" && file.scope.as_deref() == Some("first@."))
        );
        assert!(
            first
                .files()
                .iter()
                .any(|file| file.path == "nested/src/lib.rs"
                    && file.scope.as_deref() == Some("second@nested"))
        );
        for edge in &first.relations {
            let (source_scope, _) = split_scoped_key(&edge.from).unwrap();
            assert_eq!(split_scoped_key(&edge.to).unwrap().0, source_scope);
            for site in edge.sites.iter().flatten() {
                assert_eq!(
                    site.file().starts_with("nested/"),
                    source_scope == "second@nested"
                );
            }
            assert!(edge.observed_symbol.is_none());
        }
    }

    #[test]
    fn an_unavailable_scope_does_not_own_files_under_its_root() {
        let mut unavailable = GapRow::new(GapKind::ScopeUnavailable, "core:scope");
        unavailable.layer = Some(Layer::Base);
        unavailable.code = Some("adapter-not-installed".into());
        let mixed = compose(
            project(),
            vec![
                ScopeInput::Unavailable {
                    scope: Box::new(Scope {
                        id: None,
                        requested_adapter: Some("missing".into()),
                        path: ".".into(),
                        adapter: None,
                        context: None,
                        indexers: Vec::new(),
                        layers: gosanja_schema::snapshot::Layers {
                            base: LayerState::Absent,
                            syntax: LayerState::Absent,
                            calls: LayerState::NotRequested,
                            build: LayerState::NotRequested,
                        },
                        builds: Vec::new(),
                    }),
                    gaps: vec![unavailable],
                },
                part(".", "first"),
            ],
        )
        .unwrap();
        let bytes = write::serialise_composite(&mixed);
        let diagnostics = crate::validate::validate(&bytes, None).unwrap();
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let mut forged = mixed;
        forged.files[0].scope = Some("missing@.".into());
        let diagnostics =
            crate::validate::validate(&write::serialise_composite(&forged), None).unwrap();
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "file-owner"),
            "{diagnostics:?}"
        );
    }

    #[test]
    fn a_second_admitted_producer_cannot_claim_the_same_file() {
        let error = compose(project(), vec![part(".", "second"), part(".", "first")]).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("was indexed by both first@. and second@.")
        );
    }
}
