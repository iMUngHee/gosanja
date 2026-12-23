use super::graph::Graph;
use crate::index::scip::Published;
use protobuf::Message;
use scip::types::{Document, Index, SymbolInformation};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

fn symbol(value: &mut String, graph: &Graph, unit: Option<&str>) {
    if let (Some(local), Some(unit)) = (value.strip_prefix("local "), unit) {
        *value = format!("local {unit}_{local}");
        return;
    }
    let mut fields = value.splitn(4, ' ');
    if let (Some("rust-analyzer"), Some("cargo"), Some(name), Some(tail)) =
        (fields.next(), fields.next(), fields.next(), fields.next())
        && let Some(Published { package, .. }) = graph.units.get(name)
    {
        *value = format!("rust-analyzer cargo {package} {tail}");
    }
}

fn info(value: &mut SymbolInformation, graph: &Graph, unit: Option<&str>) {
    symbol(&mut value.symbol, graph, unit);
    symbol(&mut value.enclosing_symbol, graph, unit);
    for relationship in &mut value.relationships {
        symbol(&mut relationship.symbol, graph, unit);
    }
    if let Some(signature) = value.signature_documentation.as_mut() {
        for occurrence in &mut signature.occurrences {
            symbol(&mut occurrence.symbol, graph, unit);
        }
    }
}

fn deduplicate<T: Message>(values: &mut Vec<T>) -> io::Result<()> {
    let mut seen = BTreeSet::new();
    let mut unique = Vec::with_capacity(values.len());
    for value in std::mem::take(values) {
        if seen.insert(value.write_to_bytes().map_err(io::Error::other)?) {
            unique.push(value);
        }
    }
    *values = unique;
    Ok(())
}

/// Turns the analyser's index of the graph's units into the project's: a document that
/// carries a unit's label becomes the document of its file, by the file's real path from
/// `root`, when the compiler read that file for the unit, and is dropped otherwise; the
/// documents of one file are merged in the order of their labels. Returns the files for which
/// a unit of a workspace member, build scripts apart, gave a document that was kept.
pub(super) fn restore(
    index: &mut Index,
    root: &Path,
    graph: &Graph,
) -> io::Result<BTreeSet<String>> {
    let mut labelled = Vec::new();
    for document in std::mem::take(&mut index.documents) {
        let Some((unit, written)) = document.relative_path.split_once('/') else {
            return Err(io::Error::other(
                "missing unit in rust-analyzer document path",
            ));
        };
        let Some(compiled) = graph.documents.get(unit) else {
            return Err(io::Error::other("unmapped rust-analyzer document"));
        };
        let file = root
            .join(written)
            .canonicalize()
            .ok()
            .and_then(|path| Some(path.strip_prefix(root).ok()?.to_owned()));
        if let Some(file) = file.filter(|file| compiled.contains(file))
            && let Some(original) = file.to_str()
        {
            labelled.push((unit.to_owned(), original.to_owned(), document));
        }
    }
    labelled.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    let members = labelled
        .iter()
        .filter(|(unit, _, _)| graph.members.contains(unit))
        .map(|(_, original, _)| original.clone())
        .collect();
    let mut documents = BTreeMap::<String, Document>::new();
    for (unit, original, mut document) in labelled {
        let unit = unit.as_str();
        for occurrence in &mut document.occurrences {
            symbol(&mut occurrence.symbol, graph, Some(unit));
        }
        for entry in &mut document.symbols {
            info(entry, graph, Some(unit));
        }
        document.relative_path.clone_from(&original);
        match documents.entry(original) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(document);
            }
            std::collections::btree_map::Entry::Occupied(mut slot) => {
                let existing = slot.get_mut();
                if existing.position_encoding != document.position_encoding {
                    return Err(io::Error::other(
                        "one source file has multiple SCIP encodings",
                    ));
                }
                existing.occurrences.extend(document.occurrences);
                existing.symbols.extend(document.symbols);
            }
        }
    }
    for document in documents.values_mut() {
        deduplicate(&mut document.occurrences)?;
        deduplicate(&mut document.symbols)?;
    }
    index.documents = documents.into_values().collect();
    for entry in &mut index.external_symbols {
        info(entry, graph, None);
    }
    deduplicate(&mut index.external_symbols)?;
    if let Some(metadata) = index.metadata.as_mut() {
        metadata.project_root = format!("file://{}", root.display());
    }
    Ok(members)
}
