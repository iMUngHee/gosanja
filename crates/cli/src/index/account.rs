//! What an index run wrote, and what its snapshot lacks, in words.
//!
//! A run succeeds when an adapter leaves out a file or fails at an optional layer. The snapshot
//! records that in `gaps.jsonl`, and whoever asked for the map has to hear of it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Display, Formatter};
use std::path::Path;

use gosanja_core::graph::{CompositeSnapshot, Snapshot};
use gosanja_core::write::enum_name;
use gosanja_schema::snapshot::{EntityRow, FileRow, GapKind, GapRow, Layer, LayerState, Scope};

use crate::command::Count;
use crate::discover::nested::{Nested, scopes};
use crate::discover::{one_line, path_line};

#[cfg(test)]
mod tests;

/// How many kinds of finer gaps are named.
const KINDS: usize = 3;

pub(super) struct Account<'a> {
    out: &'a Path,
    files: &'a [FileRow],
    indexed: BTreeSet<&'a str>,
    definitions: usize,
    relations: usize,
    scopes: &'a [Scope],
    gaps: &'a [GapRow],
    /// Projects under the root that no adapter of this run read.
    beside: &'a [Nested],
}

impl<'a> Account<'a> {
    pub(super) fn beside(mut self, projects: &'a [Nested]) -> Self {
        self.beside = projects;
        self
    }

    pub(super) fn of(out: &'a Path, snapshot: &'a Snapshot) -> Self {
        Self {
            out,
            files: &snapshot.files,
            indexed: indexed(&snapshot.files, &snapshot.entities),
            definitions: definitions(&snapshot.entities),
            relations: snapshot.relations.len(),
            scopes: std::slice::from_ref(&snapshot.scope),
            gaps: &snapshot.gaps,
            beside: &[],
        }
    }

    pub(super) fn of_scopes(out: &'a Path, snapshot: &'a CompositeSnapshot) -> Self {
        Self {
            out,
            files: snapshot.files(),
            indexed: indexed(snapshot.files(), snapshot.entities()),
            definitions: definitions(snapshot.entities()),
            relations: snapshot.relations().len(),
            scopes: snapshot.scopes(),
            gaps: snapshot.gaps(),
            beside: &[],
        }
    }
}

/// The files that the base index surely has. A call site alone can add a row, which then has
/// neither a language nor a definition.
fn indexed<'a>(files: &'a [FileRow], entities: &'a [EntityRow]) -> BTreeSet<&'a str> {
    let named = files.iter().filter(|file| file.language.is_some());
    let named = named.map(|file| file.path.as_str());
    let defined = entities.iter().flat_map(EntityRow::sites);
    named
        .chain(defined.map(|site| site.file.as_str()))
        .collect()
}

/// Containers without a definition of their own and groups of definitions are rows as well.
fn definitions(entities: &[EntityRow]) -> usize {
    let defined = |entity: &&EntityRow| entity.sites().next().is_some();
    entities.iter().filter(defined).count()
}

/// What a map can lack as a whole. The other gaps are told as a number.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Lack {
    Unreadable,
    Outside,
    Undecodable,
    /// Files of which the map has nothing, because the adapter did not give them.
    LeftOut,
    /// Facts of a layer in some files, or facts without a file.
    Facts(&'static str),
    Unaccounted,
    OtherBuilds,
    Imports,
}

impl Lack {
    fn of(gap: &GapRow) -> Option<Self> {
        Some(match gap.gap {
            _ if gap.unobserved_source() => Self::Unaccounted,
            // The code has this meaning in the base layer only.
            GapKind::SkippedFile
                if gap.layer == Some(Layer::Base)
                    && gap.code.as_deref() == Some("build-constraint") =>
            {
                Self::OtherBuilds
            }
            GapKind::SourceUnavailable => Self::Unreadable,
            GapKind::DocumentOutsideRoot => Self::Outside,
            GapKind::UndecodableDocument => Self::Undecodable,
            GapKind::SkippedFile
            | GapKind::PositionOutOfRange
            | GapKind::UnknownBuildContext
            | GapKind::UnknownFile
            | GapKind::UnknownValue => Self::Facts(gap.layer.map_or("base", name)),
            GapKind::UnresolvedModule => Self::Imports,
            _ => return None,
        })
    }

    /// `gaps` all have a file or all have none.
    fn told(self, scope: Option<&Scope>, gaps: &[&GapRow]) -> String {
        let files: BTreeSet<_> = gaps.iter().filter_map(|gap| gap.file.as_deref()).collect();
        let codes: BTreeSet<_> = gaps
            .iter()
            .map(|gap| gap.code.clone().unwrap_or_else(|| enum_name(&gap.gap)))
            .collect();
        let codes = codes.into_iter().collect::<Vec<_>>().join(", ");
        let rows = gaps.iter().map(|gap| gap.count.unwrap_or(1)).sum::<u64>();
        let rows = usize::try_from(rows).unwrap_or(usize::MAX);
        let named = |noun| Count(if files.is_empty() { rows } else { files.len() }, noun);
        let of = scope.map_or_else(String::new, |scope| format!(" of {}", label(scope)));
        let what = match self {
            Self::Unreadable => format!("{}{of} that could not be read", named("file")),
            // The path of a document that has no file here is invalid. Where it leads is unknown.
            Self::Outside if files.is_empty() => {
                format!(
                    "{} of the index{of} without a valid path",
                    named("document")
                )
            }
            // An index of several scopes reads each one inside its own directory.
            Self::Outside => match scope {
                None => format!("{} outside the root", named("file")),
                Some(_) => format!("{} outside the directory{of}", named("file")),
            },
            Self::Undecodable => format!(
                "{}{of} whose positions the index gives in no known encoding",
                named("file")
            ),
            Self::LeftOut => {
                format!("{}{of} that the adapter left out ({codes})", named("file"))
            }
            Self::Facts(layer) => {
                let place = if files.is_empty() {
                    String::new()
                } else {
                    format!(" in {}", named("file"))
                };
                format!("some facts of the {layer} layer{of}{place} ({codes})")
            }
            Self::Unaccounted => format!(
                "{}{of} that the adapter found and could not account for",
                named("source file")
            ),
            Self::OtherBuilds => {
                let build = scope.map_or_else(
                    || "this build".to_owned(),
                    |scope| format!("the build of {}", label(scope)),
                );
                format!("code that {build} leaves out, in {}", named("file"))
            }
            Self::Imports => {
                format!("the targets of {}{of}", Count(rows, "unresolved import"))
            }
        };
        match (files.first(), files.len()) {
            (None, _) => what,
            (Some(file), 1) => format!("{what}, {file}"),
            (Some(file), _) => format!("{what}, such as {file}"),
        }
    }
}

fn name(layer: Layer) -> &'static str {
    match layer {
        Layer::Base => "base",
        Layer::Syntax => "syntax",
        Layer::Calls => "calls",
        Layer::Build => "build",
        Layer::Unknown => "unknown",
    }
}

/// The adapter that was to read a scope; none read an index given directly.
fn adapter(scope: &Scope) -> Option<&str> {
    scope
        .adapter
        .as_ref()
        .map(|adapter| adapter.name.as_str())
        .or(scope.requested_adapter.as_deref())
}

/// A scope as `--scope` names it.
fn label(scope: &Scope) -> String {
    match adapter(scope) {
        Some(adapter) => format!("{adapter}={}", scope.path),
        None => scope.path.clone(),
    }
}

/// The scopes and the optional layers that gave nothing.
fn missing_layers(scope: &Scope, gaps: &[GapRow], several: bool) -> Vec<String> {
    let whole = if several {
        format!(" of {}", label(scope))
    } else {
        String::new()
    };
    let reason = |layer| {
        gaps.iter()
            .filter(|gap| {
                matches!(gap.gap, GapKind::FailedLayer | GapKind::ScopeUnavailable)
                    && gap.layer == Some(layer)
                    && (!several || gap.scope.as_deref() == Some(scope.identity()))
            })
            .find_map(|gap| {
                gap.code
                    .clone()
                    .or_else(|| gap.detail.as_ref().map(enum_name))
            })
            .map(|reason| format!(" ({reason})"))
            .unwrap_or_default()
    };
    if scope.layers.base != LayerState::Present {
        return vec![format!("everything{whole}{}", reason(Layer::Base))];
    }
    if adapter(scope).is_none() {
        return vec!["the syntax, calls and build layers, which no SCIP index holds".to_owned()];
    }
    optional(scope)
        .into_iter()
        .filter_map(|(layer, state)| {
            let layer_name = name(layer);
            match state {
                LayerState::Absent => Some(format!(
                    "the {layer_name} layer{whole}, which the adapter does not offer"
                )),
                LayerState::Failed => Some(format!(
                    "the {layer_name} layer{whole}, which failed{}",
                    reason(layer)
                )),
                _ => None,
            }
        })
        .collect()
}

fn optional(scope: &Scope) -> [(Layer, LayerState); 3] {
    [
        (Layer::Syntax, scope.layers.syntax),
        (Layer::Calls, scope.layers.calls),
        (Layer::Build, scope.layers.build),
    ]
}

impl Account<'_> {
    /// The scope that a row names, when there is a choice.
    fn scope_of(&self, gap: &GapRow) -> Option<&Scope> {
        let id = gap.scope.as_deref()?;
        self.scopes
            .iter()
            .find(|scope| self.scopes.len() > 1 && scope.identity() == id)
    }

    /// The scopes that have each file in their base index or record why they do not.
    fn accounted(&self) -> BTreeMap<&str, BTreeSet<Option<&str>>> {
        let files = self.files.iter();
        let files = files.map(|file| (file.path.as_str(), file.scope.as_deref()));
        let files = files.filter(|(file, _)| self.indexed.contains(file));
        let gaps = self.gaps.iter();
        let gaps = gaps.filter(|gap| gap.explains_missing_document());
        let gaps = gaps.filter_map(|gap| Some((gap.file.as_deref()?, gap.scope.as_deref())));
        let mut accounted: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
        for (file, scope) in files.chain(gaps) {
            accounted.entry(file).or_default().insert(scope);
        }
        accounted
    }

    fn lacks(&self) -> Vec<String> {
        let mut lines: Vec<_> = self
            .scopes
            .iter()
            .flat_map(|scope| missing_layers(scope, self.gaps, self.scopes.len() > 1))
            .collect();
        let accounted = self.accounted();
        let elsewhere = |gap: &GapRow| {
            let scopes = gap.file.as_deref().and_then(|file| accounted.get(file));
            scopes.is_some_and(|scopes| scopes.iter().any(|scope| *scope != gap.scope.as_deref()))
        };
        // Any row means that the map has something of the file.
        let present: BTreeSet<_> = self.files.iter().map(|file| file.path.as_str()).collect();
        let absent = |gap: &GapRow| {
            let file = gap.file.as_deref();
            file.is_some_and(|file| !present.contains(file))
        };
        let mut lacks: BTreeMap<_, Vec<&GapRow>> = BTreeMap::new();
        for gap in self.gaps {
            if let Some(mut lack) = Lack::of(gap)
                && !(lack == Lack::Unaccounted && elsewhere(gap))
            {
                if gap.gap == GapKind::SkippedFile && lack == Lack::Facts("base") && absent(gap) {
                    lack = Lack::LeftOut;
                }
                lacks
                    .entry((lack, gap.scope.as_deref(), gap.file.is_none()))
                    .or_default()
                    .push(gap);
            }
        }
        lines.extend(lacks.into_iter().map(|((lack, ..), gaps)| {
            let scope = gaps.first().and_then(|gap| self.scope_of(gap));
            lack.told(scope, &gaps)
        }));
        lines.extend(self.beside.iter().map(|one| {
            let projects = Count(one.folders.len(), "project");
            let such = if one.folders.len() > 1 {
                " such as"
            } else {
                ""
            };
            let first = &one.folders[0];
            format!(
                "{projects} that the {} adapter reads,{such} {first}",
                one.adapter
            )
        }));
        lines
    }

    /// The optional layers that the caller left out. The same are left out of every scope.
    fn not_requested(&self) -> Vec<&'static str> {
        let read = self.scopes.iter().find(|scope| read(scope));
        read.map(optional)
            .into_iter()
            .flatten()
            .filter(|&(_, state)| state == LayerState::NotRequested)
            .map(|(layer, _)| name(layer))
            .collect()
    }

    /// What the adapters say about layers that they completed. Not all of it is a loss.
    fn notes(&self) -> BTreeMap<String, Vec<&str>> {
        let mut notes: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for gap in self.gaps {
            if let (GapKind::LayerDiagnostic, Some(code)) = (gap.gap, gap.code.as_deref()) {
                let of = self
                    .scope_of(gap)
                    .map_or_else(String::new, |scope| format!(" of {}", label(scope)));
                let layer = gap.layer.map_or("base", name);
                notes
                    .entry(format!("{layer} layer{of}"))
                    .or_default()
                    .push(code);
            }
        }
        notes
    }

    /// How many gaps are not named, by kind and with the most frequent first.
    fn others(&self) -> Vec<(GapKind, usize)> {
        let mut kinds: BTreeMap<_, usize> = BTreeMap::new();
        for gap in self.gaps {
            let named = Lack::of(gap).is_some()
                || matches!(
                    gap.gap,
                    GapKind::MissingLayer
                        | GapKind::FailedLayer
                        | GapKind::ScopeUnavailable
                        | GapKind::LayerDiagnostic
                );
            if !named {
                *kinds.entry(gap.gap).or_default() += 1;
            }
        }
        let mut kinds: Vec<_> = kinds.into_iter().collect();
        kinds.sort_by_key(|&(_, count)| std::cmp::Reverse(count));
        kinds
    }
}

fn read(scope: &Scope) -> bool {
    scope.layers.base == LayerState::Present
}

impl Display for Account<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {}, {}, {}",
            path_line(self.out),
            Count(self.files.len(), "file"),
            Count(self.definitions, "definition"),
            Count(self.relations, "relation"),
        )?;
        let of = self.scopes.iter().filter(|scope| read(scope));
        let mut origin: Vec<_> = of.filter_map(adapter).map(str::to_owned).collect();
        origin.sort_unstable();
        origin.dedup();
        if let [scope] = self.scopes
            && let Some(context) = &scope.context
        {
            origin.push(context.to_string());
        }
        if !origin.is_empty() {
            write!(f, " ({})", one_line(&origin.join(", ")))?;
        }
        writeln!(f)?;
        // Adapters give the names of files, and any character can be in one.
        let lacks = self.lacks();
        if lacks.is_empty() {
            writeln!(f, "No file, build or layer is reported missing.")?;
        } else {
            writeln!(f, "Not in it:")?;
            for lack in lacks {
                writeln!(f, "  {}", one_line(&lack))?;
            }
        }
        if !self.beside.is_empty() {
            let chosen = self.scopes.iter().find_map(adapter);
            match scopes(chosen, self.beside) {
                // On a line of its own, so that it can be copied whole.
                Some(scopes) => {
                    writeln!(f, "Map them together with these options:\n  {scopes}")?;
                }
                None => writeln!(
                    f,
                    "Map them together with --scope <adapter>=<folder> for each."
                )?,
            }
        }
        let left_out = self.not_requested();
        if !left_out.is_empty() {
            writeln!(f, "Layers not asked for: {}.", left_out.join(", "))?;
        }
        for (layer, codes) in self.notes() {
            let note = format!(
                "Noted by the adapter for the {layer}: {}.",
                codes.join(", ")
            );
            writeln!(f, "{}", one_line(&note))?;
        }
        let others = self.others();
        if !others.is_empty() {
            let total = others.iter().map(|(_, count)| count).sum();
            let kinds: Vec<_> = others
                .iter()
                .take(KINDS)
                .map(|(kind, _)| enum_name(kind))
                .collect();
            let more = match others.len().saturating_sub(KINDS) {
                0 => String::new(),
                n => format!(" and {}", Count(n, "more kind")),
            };
            writeln!(
                f,
                "It also records {}: {}{more}.",
                Count(total, "finer gap"),
                kinds.join(", ")
            )?;
        }
        Ok(())
    }
}
