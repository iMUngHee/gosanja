//! What a target written on the command line means in a snapshot.

use std::collections::BTreeSet;

use gosanja_core::validate::ReadSnapshot;
use gosanja_schema::position::Range;
use gosanja_schema::snapshot::{Def, EntityRow, GapKind};

use super::graph::{Graph, number};

/// What was asked about.
#[derive(Default)]
pub(super) struct Targets<'a> {
    /// The definitions that the targets name, in the order of the targets and of the source.
    pub(super) named: Vec<&'a EntityRow>,
    /// The files that were asked about as a whole, with their code outside every definition.
    pub(super) files: BTreeSet<&'a str>,
    /// The named definitions, the definitions written inside them, such as the fields of a type,
    /// and the modules of the files.
    pub(super) keys: BTreeSet<&'a str>,
}

/// Finds the definitions that each text names: a file, a line of one, or a definition by its name
/// or key.
pub(super) fn find<'a>(
    snapshot: &'a ReadSnapshot,
    graph: &Graph<'a>,
    texts: &[&str],
) -> Result<Targets<'a>, String> {
    let mut targets = Targets::default();
    for text in texts {
        add(snapshot, graph, text, &mut targets)?;
    }
    let named = std::mem::take(&mut targets.named);
    for entity in named {
        if targets.keys.insert(&entity.key) {
            targets.named.push(entity);
        }
    }
    let inside = |entity: &EntityRow| {
        entity.sites().any(|site| {
            targets
                .named
                .iter()
                .flat_map(|named| named.sites())
                .any(|outer| holds(outer, &site.file, site.name))
        })
    };
    let inner: Vec<_> = definitions(snapshot, graph)
        .filter(|entity| inside(entity))
        .map(|entity| entity.key.as_str())
        .collect();
    targets.keys.extend(inner);
    Ok(targets)
}

fn add<'a>(
    snapshot: &'a ReadSnapshot,
    graph: &Graph<'a>,
    text: &str,
    targets: &mut Targets<'a>,
) -> Result<(), String> {
    let file = |path: &str| {
        let mut files = snapshot.files.iter().map(|(_, file)| file.path.as_str());
        files.find(|file| *file == path)
    };
    let path = text.strip_prefix("./").unwrap_or(text);
    let numbered = |text: &str| {
        let (path, number) = text.rsplit_once(':')?;
        Some((file(path)?, number.parse::<u32>().ok()?))
    };
    // Compilers and search tools write a column after the line.
    let at_line = numbered(path).or_else(|| {
        let (path, column) = path.rsplit_once(':')?;
        column.parse::<u32>().ok().and_then(|_| numbered(path))
    });
    if let Some((file, line)) = at_line {
        let line = line
            .checked_sub(1)
            .ok_or("the first line of a file is line 1")?;
        let named = at(snapshot, graph, file, line);
        if named.is_empty() {
            return Err(format!(
                "no definition of the snapshot is at {file}:{}",
                number(line)
            ));
        }
        targets.named.extend(named);
    } else if let Some(file) = file(path) {
        let mut named: Vec<_> = definitions(snapshot, graph)
            .filter(|entity| entity.sites().any(|site| site.file == file))
            .collect();
        named.sort_by_key(|entity| {
            let mut sites = entity.sites().filter(|site| site.file == file);
            sites.next().map(|site| site.name)
        });
        let modules = snapshot.entities.iter().map(|(_, entity)| entity);
        let modules = modules.filter(|entity| {
            let mut sites = entity.sites().peekable();
            graph.is_container(&entity.key)
                && sites.peek().is_some()
                && sites.all(|site| site.file == file)
        });
        targets.named.extend(named);
        targets
            .keys
            .extend(modules.map(|entity| entity.key.as_str()));
        targets.files.insert(file);
    } else {
        targets.named.push(by_name(snapshot, graph, text)?);
    }
    Ok(())
}

fn definitions<'a, 'g>(
    snapshot: &'a ReadSnapshot,
    graph: &'g Graph<'a>,
) -> impl Iterator<Item = &'a EntityRow> + use<'a, 'g> {
    snapshot
        .entities
        .iter()
        .map(|(_, entity)| entity)
        .filter(|entity| entity.sites().next().is_some() && !graph.is_container(&entity.key))
}

fn holds(outer: &Def, file: &str, range: Range) -> bool {
    outer.file == file && outer.body.is_some_and(|body| body.contains(range))
}

/// The innermost definitions at a line: several when one declaration has several names.
fn at<'a>(
    snapshot: &'a ReadSnapshot,
    graph: &Graph<'a>,
    file: &str,
    line: u32,
) -> Vec<&'a EntityRow> {
    let extent = |entity: &EntityRow| {
        entity
            .sites()
            .filter(|site| site.file == file)
            .map(|site| site.body.unwrap_or(site.name))
            .find(|range| (range.start().0..=range.end().0).contains(&line))
    };
    let mut found: Vec<_> = definitions(snapshot, graph)
        .filter_map(|entity| Some((extent(entity)?, entity)))
        .collect();
    let lines = |range: Range| range.end().0 - range.start().0;
    let nearest = found.iter().map(|(range, _)| lines(*range)).min();
    found.retain(|(range, _)| Some(lines(*range)) == nearest);
    // On one line the outermost of the shortest is meant, not each of its parameters or fields.
    let nested = |inner: Range, outer: Range| inner != outer && outer.contains(inner);
    let all: Vec<_> = found.iter().map(|(range, _)| *range).collect();
    found.retain(|(range, _)| !all.iter().any(|outer| nested(*range, *outer)));
    found.sort_by_key(|(range, _)| *range);
    found.into_iter().map(|(_, entity)| entity).collect()
}

fn by_name<'a>(
    snapshot: &'a ReadSnapshot,
    graph: &Graph<'a>,
    text: &str,
) -> Result<&'a EntityRow, String> {
    if let Some(entity) = definitions(snapshot, graph).find(|entity| entity.key == text) {
        return Ok(entity);
    }
    let mut parts: Vec<_> = text
        .split(['.', ':', '#', '/'])
        .map(|part| part.trim_end_matches("()"))
        .filter(|part| !part.is_empty())
        .collect();
    let last = parts.pop().unwrap_or(text);
    let mut found: Vec<_> = definitions(snapshot, graph)
        .filter(|entity| {
            let around = graph
                .parents(&entity.key)
                .map(|around| around.name.as_str());
            entity.name == text || unquoted(&entity.name) == last && is_in(around, &parts)
        })
        .collect();
    found.sort_by_key(|entity| graph.place(&entity.key));
    // With names around it, the one that has exactly these is meant.
    if !parts.is_empty() {
        let whole = [parts.as_slice(), &[last]].concat().join(".");
        let mut exact = found
            .iter()
            .filter(|entity| graph.name(&entity.key) == whole);
        if let (Some(entity), None) = (exact.next(), exact.next()) {
            return Ok(entity);
        }
    }
    match found.as_slice() {
        [entity] => Ok(entity),
        [] => Err(not_found(snapshot, graph, text)),
        _ => {
            let several = found
                .iter()
                .map(|entity| {
                    let (file, line) = graph.place(&entity.key).unwrap_or_default();
                    format!("  {file}:{}  {}", number(line), graph.name(&entity.key))
                })
                .collect::<Vec<_>>()
                .join("\n");
            Err(format!(
                "{} definitions are called {text}. Name one by its file and line:\n{several}",
                found.len()
            ))
        }
    }
}

/// A name without the quotes that it has in the source, such as that of a property.
pub(super) fn unquoted(name: &str) -> &str {
    name.trim_matches(['"', '\''])
}

/// Whether the names before the last one occur in this order among those around a definition.
fn is_in<'a>(mut around: impl Iterator<Item = &'a str>, parts: &[&str]) -> bool {
    parts.iter().rev().all(|part| {
        around.any(|name| {
            let name = unquoted(name).rsplit('/').next();
            name.is_some_and(|name| name == *part)
        })
    })
}

fn not_found(snapshot: &ReadSnapshot, graph: &Graph<'_>, text: &str) -> String {
    let file = text.rsplit_once(':').map_or(text, |(file, _)| file);
    let left_out = snapshot
        .gaps
        .iter()
        .any(|(_, gap)| gap.gap == GapKind::SkippedFile && gap.file.as_deref() == Some(file));
    let mut files = snapshot.files.iter().map(|(_, file)| file.path.as_str());
    let directory = text.trim_start_matches("./").trim_end_matches('/');
    let mut modules = snapshot.entities.iter().map(|(_, entity)| entity);
    let module = modules.find(|entity| {
        let named = entity.key == text || entity.name == text;
        named && graph.is_container(&entity.key) && entity.sites().next().is_some()
    });
    if left_out {
        format!("the snapshot leaves out {file}, which belongs to another build")
    } else if files.any(|file| {
        let inside = file.strip_prefix(directory);
        inside.is_some_and(|inside| inside.starts_with('/'))
    }) {
        format!("{directory} is a directory. Name files or definitions of it")
    } else if let Some(module) = module {
        let files: BTreeSet<_> = module.sites().map(|site| site.file.as_str()).collect();
        let files: Vec<_> = files.into_iter().take(5).collect();
        format!(
            "{text} is a module or package. Name its files, such as {}",
            files.join(", ")
        )
    } else {
        format!("the snapshot has no definition or file called {text}")
    }
}
