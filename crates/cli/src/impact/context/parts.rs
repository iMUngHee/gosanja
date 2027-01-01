//! Group a selection's neighbours by responsibility before listing individual uses.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};

use super::{Context, Link};
use crate::structure::Modules;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Part<'a> {
    Module(&'a str),
    Folder(&'a str),
    File(&'a str),
}

impl<'a> Part<'a> {
    fn of(file: &'a str, groups: &'a Modules) -> Self {
        groups.owners.get(file).map_or_else(
            || Self::Folder(file.rsplit_once('/').map_or(".", |(dir, _)| dir)),
            |name| Self::Module(name),
        )
    }

    fn label(self) -> String {
        match self {
            Self::Module(name) => format!("module {name}"),
            Self::File(name) => format!("file {name}"),
            Self::Folder(name) => format!("folder {name}/"),
        }
    }
}

#[derive(Default)]
struct Counts<'a> {
    definitions: BTreeSet<&'a str>,
    lines: usize,
}

pub(super) fn write(
    out: &mut impl Write,
    view: &Context<'_>,
    groups: &Modules,
    all: bool,
) -> io::Result<()> {
    writeln!(
        out,
        "Related parts · {}",
        groups.rule.as_deref().unwrap_or("folders")
    )?;
    let mut described = BTreeSet::new();
    for (name, links) in [
        ("In", &view.incoming),
        ("Within", &view.internal),
        ("Out", &view.outgoing),
    ] {
        let mut pairs = BTreeMap::new();
        for Link {
            site, file, target, ..
        } in links
        {
            let from = Part::of(site.file, groups);
            let to = Part::of(file, groups);
            let pair = if from == to {
                match name {
                    "In" => (Part::File(site.file), to),
                    "Out" => (from, Part::File(file)),
                    _ => (Part::File(site.file), Part::File(file)),
                }
            } else {
                (from, to)
            };
            let counts: &mut Counts<'_> = pairs.entry(pair).or_default();
            counts.definitions.insert(target);
            counts.lines += 1;
        }
        let mut rows: Vec<_> = pairs.into_iter().collect();
        rows.sort_by_key(|(_, counts)| Reverse((counts.definitions.len(), counts.lines)));
        let limit = if all { rows.len() } else { 5 };
        for ((from, to), counts) in rows.iter().take(limit) {
            writeln!(
                out,
                "  {name}  {} → {} · {} target definitions · {} use lines",
                from.label(),
                to.label(),
                counts.definitions.len(),
                counts.lines
            )?;
            described.extend([*from, *to]);
        }
        if rows.len() > limit {
            writeln!(
                out,
                "  {name}  {} more pairs with --all",
                rows.len() - limit
            )?;
        }
    }
    for part in described {
        if let Part::Module(name) = part
            && let Some(text) = groups.descriptions.get(name)
        {
            writeln!(out, "  {name} · {text}")?;
        }
    }
    Ok(())
}
