//! A reading order around a selection, from its users through its own work to its dependencies.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};

use gosanja_core::validate::ReadSnapshot;
use gosanja_schema::snapshot::Role;

use super::graph::{Graph, Kind, Use, number};
use super::target::{self, Targets};
use super::unknown;
use crate::command::{Failure, Options, REFUSED, fail, usage, written};
use crate::input::checked_with_optional_policy;

mod parts;

pub(crate) fn context(options: &Options) -> Result<(), Failure> {
    let [path, texts @ ..] = options.positional.as_slice() else {
        return Err(usage("context takes a snapshot"));
    };
    if texts.is_empty() {
        return Err(usage(
            "context takes a definition or file after the snapshot",
        ));
    }
    let texts = texts
        .iter()
        .map(|text| text.to_str())
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| usage("a definition or file must be UTF-8"))?;
    let (input, bytes) = checked_with_optional_policy(path)?;
    let modules = crate::structure::modules(path, &input, bytes)?;
    let graph = Graph::new(&input.snapshot);
    let selection =
        target::find(&input.snapshot, &graph, &texts).map_err(|why| fail(REFUSED, why))?;
    let view = Context::new(&input.snapshot, &graph, &selection);
    let mut out = io::stdout().lock();
    written(
        parts::write(&mut out, &view, &modules, options.has("--all"))
            .and_then(|()| view.write(&mut out, &graph, options.has("--all")))
            .and_then(|()| writeln!(out, "\nRead from snapshot {}", input.snapshot_id))
            .and_then(|()| out.flush()),
    )
}

#[derive(Clone, Copy)]
struct Link<'a> {
    site: Use<'a>,
    target: &'a str,
    file: &'a str,
    line: u32,
    callable: bool,
}

#[derive(Default)]
struct Context<'a> {
    incoming: Vec<Link<'a>>,
    internal: Vec<Link<'a>>,
    outgoing: Vec<Link<'a>>,
    tests: Vec<Link<'a>>,
    limits: Vec<String>,
}

impl<'a> Context<'a> {
    fn new(snapshot: &'a ReadSnapshot, graph: &Graph<'a>, selection: &Targets<'a>) -> Self {
        let mut view = Self {
            limits: unknown::lost(snapshot),
            ..Self::default()
        };
        for (_, entity) in &snapshot.entities {
            let target = entity.key.as_str();
            let inside = selection.keys.contains(target);
            if graph.is_container(target) {
                continue;
            }
            for &site in graph.uses(target) {
                let from =
                    selection.files.contains(site.file) || selection.keys.contains(site.from);
                if (!from && !inside) || site.kind == Kind::Import {
                    continue;
                }
                if let Some(definition) = entity.sites().next() {
                    let link = Link {
                        site,
                        target,
                        file: &definition.file,
                        line: definition.name.start().0,
                        callable: entity.role == Some(Role::Callable),
                    };
                    if graph.in_tests(site.from, site.file) {
                        view.tests.push(link);
                    } else if !from {
                        view.incoming.push(link);
                    } else if inside {
                        view.internal.push(link);
                    } else {
                        view.outgoing.push(link);
                    }
                }
            }
        }
        // An entry used by another part of the program gives a starting point for
        // reading a file. Calls and references to functions come before its data types.
        let entries: BTreeSet<_> = view.incoming.iter().map(|link| link.target).collect();
        for section in [
            &mut view.incoming,
            &mut view.internal,
            &mut view.outgoing,
            &mut view.tests,
        ] {
            section.sort_unstable_by_key(|link| {
                (
                    link.site.kind != Kind::Call,
                    !link.callable,
                    !entries.contains(link.site.from),
                    link.site,
                    link.file,
                    link.line,
                    link.target,
                )
            });
        }
        view
    }

    // Join by definition key, never by name. Keep one way in and one way out
    // per function so a popular helper cannot multiply the number of paths.
    fn paths(&self, out: &mut impl Write, graph: &Graph<'a>) -> io::Result<()> {
        let mut entries = BTreeMap::new();
        for link in &self.incoming {
            if link.callable && link.site.carries {
                entries.entry(link.target).or_insert(link);
            }
        }
        let mut exits = BTreeMap::new();
        for link in &self.outgoing {
            if link.callable && link.site.carries {
                exits.entry(link.site.from).or_insert(link);
            }
        }
        let mut shown = BTreeSet::new();
        // Give each entry a turn before filling the remaining slots.
        let mut used = BTreeSet::new();
        let steps = self.internal.iter().chain(&self.outgoing);
        let valid = steps.filter(|link| {
            link.callable
                && link.site.carries
                && link.site.from != link.target
                && entries
                    .get(link.site.from)
                    .is_some_and(|first| first.site.from != link.target)
        });
        for step in valid
            .clone()
            .filter(|step| used.insert(step.site.from))
            .chain(valid)
        {
            let from = step.site.from;
            let first = entries[from];
            if !shown.insert((from, step.target)) {
                continue;
            }
            if shown.len() == 1 {
                writeln!(out, "\nPaths to read · arrows include references")?;
            }
            write!(
                out,
                "  {} → {} → {}",
                graph.name(first.site.from),
                graph.name(from),
                graph.name(step.target)
            )?;
            let mut sites = vec![first.site, step.site];
            if let Some(last) = exits.get(step.target)
                && last.target != first.site.from
                && last.target != from
            {
                write!(out, " → {}", graph.name(last.target))?;
                sites.push(last.site);
            }
            writeln!(out)?;
            let places = sites
                .iter()
                .map(|site| format!("{}:{}", site.file, number(site.line)))
                .collect::<Vec<_>>();
            writeln!(out, "    {}", places.join(" · "))?;
            if shown.len() == 6 {
                break;
            }
        }
        Ok(())
    }

    fn write(&self, out: &mut impl Write, graph: &Graph<'a>, all: bool) -> io::Result<()> {
        writeln!(
            out,
            "\nRecorded links between definitions, not execution order."
        )?;
        self.paths(out, graph)?;
        for (name, links) in [
            ("Into the selection", &self.incoming),
            ("Within the selection", &self.internal),
            ("Out of the selection", &self.outgoing),
            ("From tests", &self.tests),
        ] {
            writeln!(out, "\n{name} ({})", links.len())?;
            let key =
                |link: &Link<'a>| (link.site.from, link.site.file, link.target, link.site.kind);
            let mut counts = BTreeMap::new();
            for link in links {
                *counts.entry(key(link)).or_insert(0usize) += 1;
            }
            let mut seen = BTreeSet::new();
            let mut displayed = 0;
            for link in links {
                if !all && !seen.insert(key(link)) {
                    continue;
                }
                if !all && seen.len() > 10 {
                    break;
                }
                let count = if all { 1 } else { counts[&key(link)] };
                displayed += count;
                let more = if count > 1 {
                    format!(" · {count} use lines")
                } else {
                    String::new()
                };
                let site = link.site;
                let action = match site.kind {
                    Kind::Call => "calls",
                    Kind::Implements => "implements",
                    Kind::Block | Kind::Reference | Kind::Import => "references",
                };
                writeln!(
                    out,
                    "  {} at {}:{} {action} {} at {}:{}{more}",
                    graph.name(site.from),
                    site.file,
                    number(site.line),
                    graph.name(link.target),
                    link.file,
                    number(link.line)
                )?;
            }
            if links.len() > displayed {
                writeln!(out, "  {} more with --all", links.len() - displayed)?;
            }
        }
        writeln!(
            out,
            "\nLimits\n  Links use the first definition location. Imports, module targets and external packages are omitted."
        )?;
        for line in &self.limits {
            writeln!(out, "  {line}")?;
        }
        Ok(())
    }
}
