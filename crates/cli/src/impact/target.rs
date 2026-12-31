//! What a target written on the command line means in a snapshot.

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::fmt::Write as _;

use gosanja_core::validate::ReadSnapshot;
use gosanja_schema::position::Range;
use gosanja_schema::snapshot::{Def, EntityRow, GapKind};

use super::graph::{Graph, number};

/// How many definitions are offered in place of one that does not exist.
const SIMILAR: usize = 10;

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

fn numbered(text: &str) -> Option<(&str, u32)> {
    let (path, number) = text.rsplit_once(':')?;
    Some((path, number.parse().ok()?))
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
    let indexed_line = |(path, line)| Some((file(path)?, line));
    // Compilers and search tools write a column after the line.
    let at_line = numbered(path).and_then(|location| {
        indexed_line(location).or_else(|| numbered(location.0).and_then(indexed_line))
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
    let mut parts = parts(text);
    let last = parts.pop().unwrap_or(text);
    let mut found: Vec<_> = definitions(snapshot, graph)
        .filter(|entity| {
            let around = graph
                .parents(&entity.key)
                .map(|around| around.name.as_str());
            entity.name == text || is_called(&entity.name, last) && is_in(around, &parts)
        })
        .collect();
    found.sort_by_key(|entity| graph.place(&entity.key));
    // With names around it, the one that has exactly these is meant.
    if !parts.is_empty() {
        let whole = [parts.as_slice(), &[last]].concat().join(".");
        // `Slot.run` can mean a definition of `Slot<u8>` as well as one of another `Slot`.
        let mut exact = found.iter().filter(|entity| {
            let name = graph.name(&entity.key);
            name == whole || without_arguments(&name) == whole
        });
        if let (Some(entity), None) = (exact.next(), exact.next()) {
            return Ok(entity);
        }
    }
    match found.as_slice() {
        [entity] => Ok(entity),
        [] => {
            let called = |name: &str| -> Vec<_> {
                definitions(snapshot, graph)
                    .filter(|entity| is_called(&entity.name, name))
                    .collect()
            };
            // One can miss or add the sign of a private name.
            let other = match last.strip_prefix('#') {
                Some(public) => public.to_owned(),
                None => format!("#{last}"),
            };
            let (last, mut called) = match called(last) {
                found if found.is_empty() => (other.as_str(), called(&other)),
                found => (last, found),
            };
            // The most likely ones have a name around them that was asked for.
            let shared = |entity: &EntityRow| {
                let around: Vec<_> = graph.parents(&entity.key).collect();
                let has = |part: &str| {
                    let mut names = around.iter().map(|around| unquoted(&around.name));
                    names.any(|name| without_arguments(name) == without_arguments(part))
                };
                parts.iter().filter(|part| has(part)).count()
            };
            called.sort_by_key(|entity| (Reverse(shared(entity)), graph.place(&entity.key)));
            Err(not_found(snapshot, graph, text, last, &called))
        }
        _ => Err(format!(
            "{} definitions are called {text}. Name one by its file and line:\n{}",
            found.len(),
            places(graph, &found)
        )),
    }
}

/// The names that a text gives, from the outside in. The sign of a private name such as `#count`
/// stands where a name begins, unlike the `#` between two names.
fn parts(text: &str) -> Vec<&str> {
    let mut arguments = Arguments::default();
    let mut parts = Vec::new();
    let mut start = 0;
    for (at, next) in text.char_indices() {
        let between = !arguments.holds(next) && ['.', ':', '#', '/'].contains(&next);
        if between && !(next == '#' && at == start) {
            parts.push(&text[start..at]);
            start = at + next.len_utf8();
        }
    }
    parts.push(&text[start..]);
    for part in &mut parts {
        *part = part.trim_end_matches("()");
    }
    parts.retain(|part| !part.is_empty() && *part != "#");
    parts
}

/// A line for each definition with its place and name.
fn places(graph: &Graph<'_>, entities: &[&EntityRow]) -> String {
    let lines = entities.iter().map(|entity| {
        let (file, line) = graph.place(&entity.key).unwrap_or_default();
        format!("  {file}:{}  {}", number(line), graph.name(&entity.key))
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// Tells the characters of a name's type arguments from the others.
#[derive(Default)]
struct Arguments {
    depth: usize,
    before: Option<char>,
}

impl Arguments {
    /// Whether the next character belongs to type arguments. They follow a name, unlike the
    /// brackets of `<constructor>`.
    fn holds(&mut self, next: char) -> bool {
        let before = self.before.replace(next);
        let after_name = before.is_some_and(|before| before.is_alphanumeric() || before == '_');
        match next {
            '<' if self.depth > 0 || after_name => self.depth += 1,
            // The arrow of a function type closes nothing.
            '>' if self.depth > 0 && before != Some('-') => {
                self.depth -= 1;
                return true;
            }
            _ => {}
        }
        self.depth > 0
    }
}

/// A name as one says it, without the type arguments that an implementation block is written with.
fn without_arguments(name: &str) -> String {
    let mut arguments = Arguments::default();
    name.chars()
        .filter(|next| !arguments.holds(*next))
        .collect()
}

/// A name without the quotes that it has in the source, such as that of a property.
fn unquoted(name: &str) -> &str {
    name.trim_matches(['"', '\''])
}

/// The name of a definition as the source writes it, without the mark that tells a getter from its
/// setter.
pub(super) fn written(name: &str) -> &str {
    let name = unquoted(name);
    ["<get>", "<set>"]
        .iter()
        .find_map(|mark| name.strip_prefix(mark))
        .unwrap_or(name)
}

fn is_called(name: &str, text: &str) -> bool {
    unquoted(name) == text
        || written(name) == text
        || name == "<constructor>" && text == "constructor"
}

/// Whether the names before the last one occur in this order among those around a definition.
fn is_in<'a>(mut around: impl Iterator<Item = &'a str>, parts: &[&str]) -> bool {
    parts.iter().rev().all(|part| {
        around.any(|name| {
            let name = unquoted(name).rsplit('/').next();
            name.is_some_and(|name| name == *part || without_arguments(name) == *part)
        })
    })
}

fn not_found(
    snapshot: &ReadSnapshot,
    graph: &Graph<'_>,
    text: &str,
    last: &str,
    called: &[&EntityRow],
) -> String {
    let path = text.strip_prefix("./").unwrap_or(text);
    let file = numbered(path).map_or(path, |(path, _)| {
        numbered(path).map_or(path, |(file, _)| file)
    });
    let left_out = snapshot
        .gaps
        .iter()
        .map(|(_, gap)| gap)
        .filter(|gap| gap.gap == GapKind::SkippedFile && gap.file.as_deref() == Some(file))
        .min_by_key(|gap| gap.unobserved_source());
    let mut files = snapshot.files.iter().map(|(_, file)| file.path.as_str());
    let directory = text.trim_start_matches("./").trim_end_matches('/');
    let mut modules = snapshot.entities.iter().map(|(_, entity)| entity);
    let module = modules.find(|entity| {
        let named = entity.key == text || entity.name == text;
        named && graph.is_container(&entity.key) && entity.sites().next().is_some()
    });
    if let Some(gap) = left_out {
        if gap.unobserved_source() {
            format!(
                "this index did not account for {file}. Check which build or project includes it"
            )
        } else if gap.code.as_deref() == Some("build-constraint") {
            format!("the snapshot leaves out {file}, which belongs to another build")
        } else {
            format!(
                "the adapter skipped {file} ({})",
                gap.code.as_deref().unwrap_or("unknown")
            )
        }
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
        let mut answer = format!("the snapshot has no definition or file called {text}");
        if !called.is_empty() {
            let shown = &called[..called.len().min(SIMILAR)];
            let _ = write!(
                answer,
                ". These are called {last}:\n{}",
                places(graph, shown)
            );
            if let Some(left @ 1..) = called.len().checked_sub(SIMILAR) {
                let _ = write!(answer, "\n  and {left} more");
            }
        }
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_arguments_are_no_part_of_a_name() {
        for (name, plain) in [
            ("Slot<u8>.run", "Slot.run"),
            ("Map<K, Vec<io::Error>>.From<&'a str>.from", "Map.From.from"),
            ("Task<dyn Fn(u8) -> io::Result<()>>.run", "Task.run"),
            ("RegExpRouter.<constructor>", "RegExpRouter.<constructor>"),
            ("a < b", "a < b"),
        ] {
            assert_eq!(without_arguments(name), plain);
        }
    }

    #[test]
    fn a_text_is_cut_between_names_only() {
        for (text, names) in [
            (
                "store::Repository::save",
                &["store", "Repository", "save"][..],
            ),
            ("Shape#area().", &["Shape", "area"]),
            ("lib/`shapes.ts`", &["lib", "`shapes", "ts`"]),
            (
                "CommandError.From<io::Error>.from",
                &["CommandError", "From<io::Error>", "from"],
            ),
            ("Hono.#dispatch", &["Hono", "#dispatch"]),
            ("Hono##dispatch", &["Hono", "#dispatch"]),
            ("#dispatch", &["#dispatch"]),
            ("Hono#", &["Hono"]),
            ("::", &[]),
            ("한글.이름", &["한글", "이름"]),
        ] {
            assert_eq!(parts(text), names, "{text}");
        }
    }
}
