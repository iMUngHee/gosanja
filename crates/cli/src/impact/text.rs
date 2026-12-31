//! The answer as text for a person or an agent.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Display, Formatter};

use super::graph::{Graph, Kind, number};
use super::reach::{Direct, Reach};
use super::target::{Targets, written};
use super::unknown::{Place, Words};
use crate::command::Count;

/// How many lines a list has before it gives way to a count.
const USES: usize = 50;
const FILES: usize = 20;
const PLACES: usize = 10;
const LISTED: usize = 5;

/// What is equally many steps away from a target.
#[derive(Default)]
struct Dependents<'a> {
    /// Each with its file and line, and its name.
    definitions: Vec<((&'a str, u32), String)>,
    /// Files with such code outside every definition.
    files: Vec<&'a str>,
}

impl Dependents<'_> {
    fn count(&self, separator: &str) -> String {
        let of_definitions: BTreeSet<_> =
            self.definitions.iter().map(|((file, _), _)| file).collect();
        let definitions = format!(
            "{} of {}",
            Count(self.definitions.len(), "definition"),
            Count(of_definitions.len(), "file")
        );
        let outside = format!(
            "code outside definitions in {}",
            Count(self.files.len(), "file")
        );
        match (self.definitions.is_empty(), self.files.is_empty()) {
            (_, true) => definitions,
            (true, false) => outside,
            (false, false) => definitions + separator + &outside,
        }
    }
}

pub(super) struct Detail {
    /// Definitions up to this many steps away are listed one by one.
    pub(super) depth: u32,
    /// Whether to list everything that would be cut otherwise.
    pub(super) all: bool,
}

pub(super) struct Report<'a, 'g> {
    pub(super) graph: &'g Graph<'a>,
    pub(super) targets: Targets<'a>,
    pub(super) reach: Reach<'a>,
    /// Nothing for a snapshot without sources.
    pub(super) words: Option<Words<'a>>,
    pub(super) lost: Vec<String>,
    pub(super) snapshot_id: &'g str,
    pub(super) detail: Detail,
}

impl Display for Report<'_, '_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.targets(f)?;
        let (tests, uses): (Vec<&Direct<'_>>, Vec<_>) = self
            .reach
            .direct
            .iter()
            .partition(|direct| self.graph.in_tests(direct.place.from, direct.place.file));
        self.uses(f, &uses, !tests.is_empty())?;
        self.further(f)?;
        self.tests(f)?;
        self.unknown(f)?;
        writeln!(f, "\nRead from snapshot {}", self.snapshot_id)
    }
}

impl Report<'_, '_> {
    fn limit(&self, limit: usize) -> usize {
        if self.detail.all { usize::MAX } else { limit }
    }

    fn targets(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let named = &self.targets.named;
        for file in &self.targets.files {
            writeln!(f, "{file}  the whole file")?;
        }
        for entity in named.iter().take(self.limit(FILES)) {
            let (file, line) = self.graph.place(&entity.key).unwrap_or_default();
            let kind = entity.kind.as_deref().unwrap_or("definition");
            let name = self.graph.name(&entity.key);
            writeln!(f, "{file}:{}  {name}  {kind}", number(line))?;
            for (declaration, others) in self.graph.implemented(&entity.key) {
                write!(f, "  implements {}", self.declaration(declaration))?;
                match others {
                    0 => writeln!(f)?,
                    1 => writeln!(f, ", as does 1 other definition")?,
                    _ => writeln!(f, ", as do {others} other definitions")?,
                }
            }
            if let Some(around) = self.graph.around(&entity.key)
                && !self.targets.keys.contains(around)
            {
                let (file, line) = self.graph.place(around).unwrap_or_default();
                let around = self.graph.name(around);
                writeln!(f, "  inside {around} at {file}:{}", number(line))?;
            }
        }
        self.rest(f, named.len(), FILES, "definition", "")
    }

    /// The name of a declaration that others implement, with its place or, when it is outside the
    /// snapshot, its package.
    fn declaration(&self, key: &str) -> String {
        let name = self.graph.name(key);
        if let Some((file, line)) = self.graph.place(key) {
            format!("{name} at {file}:{}", number(line))
        } else if let Some(origin) = self.graph.origin(key) {
            format!("{name} from {origin}")
        } else {
            name
        }
    }

    /// Says how many entries a list left out.
    fn rest(
        &self,
        f: &mut Formatter<'_>,
        count: usize,
        limit: usize,
        noun: &str,
        indent: &str,
    ) -> fmt::Result {
        match count.checked_sub(self.limit(limit)) {
            Some(left @ 1..) => {
                writeln!(f, "{indent}and {left} more {noun}s (--all lists them)")
            }
            _ => Ok(()),
        }
    }

    /// The lines outside tests that use the targets.
    fn uses(&self, f: &mut Formatter<'_>, uses: &[&Direct<'_>], tested: bool) -> fmt::Result {
        let mut files: BTreeMap<&str, BTreeMap<(String, String), BTreeSet<u64>>> = BTreeMap::new();
        let mut imports: BTreeSet<&str> = BTreeSet::new();
        let mut lines = BTreeSet::new();
        for direct in uses {
            let place = direct.place;
            if place.kind == Kind::Import {
                imports.insert(place.file);
                continue;
            }
            lines.insert((place.file, place.line));
            files
                .entry(place.file)
                .or_default()
                .entry((self.user(direct), self.manner(direct)))
                .or_default()
                .insert(number(place.line));
        }
        imports.retain(|file| !files.contains_key(file));
        if files.is_empty() {
            let answer = if tested {
                "No use is recorded outside tests."
            } else if self.targets.files.is_empty() {
                "No use is recorded."
            } else {
                "No use elsewhere is recorded."
            };
            writeln!(f, "\n{answer}")?;
        } else {
            writeln!(
                f,
                "\nUsed at {} of {}",
                Count(lines.len(), "line"),
                Count(files.len(), "file")
            )?;
        }
        let short = lines.len() > self.limit(USES);
        for (file, users) in &files {
            if short {
                let lines: BTreeSet<_> = users.values().flatten().collect();
                writeln!(f, "  {file}  {}", Count(lines.len(), "line"))?;
                continue;
            }
            writeln!(f, "  {file}")?;
            for ((user, manner), lines) in users {
                let lines: Vec<_> = lines.iter().map(ToString::to_string).collect();
                writeln!(f, "    {}  {user}{manner}", lines.join(","))?;
            }
        }
        if short {
            writeln!(f, "  --all lists the lines")?;
        }
        if !imports.is_empty() {
            writeln!(f, "Only imported in {}", self.list(&imports))?;
        }
        Ok(())
    }

    fn user(&self, direct: &Direct<'_>) -> String {
        if direct.place.kind == Kind::Block {
            "an implementation block".to_owned()
        } else if self.graph.is_container(direct.place.from) {
            "outside every definition".to_owned()
        } else {
            self.graph.name(direct.place.from)
        }
    }

    /// How a line uses a target, as far as that is not plain.
    fn manner(&self, direct: &Direct<'_>) -> String {
        let mut manner = String::new();
        match direct.place.kind {
            Kind::Call => manner.push_str("  calls"),
            Kind::Implements => manner.push_str("  implements"),
            Kind::Reference | Kind::Import | Kind::Block => manner.push_str("  uses"),
        }
        if self.targets.keys.len() > 1 {
            manner.push(' ');
            manner.push_str(&self.graph.name(direct.target));
        }
        if let Some(through) = direct.through {
            // A group of definitions has the name of each.
            let through = self.graph.name(through);
            if through != self.graph.name(direct.target) {
                manner.push_str(" through ");
                manner.push_str(&through);
            }
        }
        manner
    }

    /// Code outside tests that uses a target through others.
    fn further(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let mut steps: BTreeMap<u32, Dependents<'_>> = BTreeMap::new();
        for (&key, &step) in &self.reach.steps {
            if step > 1 && !self.graph.is_test(key) {
                let place = self.graph.place(key).unwrap_or_default();
                let definition = (place, self.graph.name(key));
                steps.entry(step).or_default().definitions.push(definition);
            }
        }
        for (&file, &step) in &self.reach.loaded {
            if step > 1 {
                steps.entry(step).or_default().files.push(file);
            }
        }
        let Some(last) = steps.keys().next_back() else {
            return Ok(());
        };
        let mut all = Dependents::default();
        for dependents in steps.values() {
            all.definitions.extend_from_slice(&dependents.definitions);
            all.files.extend_from_slice(&dependents.files);
        }
        let mut count = all.count(" and ");
        count[..1].make_ascii_uppercase();
        writeln!(
            f,
            "\n{count} can depend on it through others, up to {last} steps away"
        )?;
        for (step, dependents) in &mut steps {
            writeln!(f, "  {step} steps  {}", dependents.count(", "))?;
            if *step <= self.detail.depth {
                dependents.definitions.sort();
                for ((file, line), name) in &dependents.definitions {
                    writeln!(f, "    {file}:{}  {name}", number(*line))?;
                }
                for file in &dependents.files {
                    writeln!(f, "    {file}  outside every definition")?;
                }
            }
        }
        Ok(())
    }

    /// The test files that reach a target, with the fewest steps of each.
    fn tests(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let tests = self.reach.tests.iter();
        let mut nearest: Vec<_> = tests.map(|(&file, &step)| (step, file)).collect();
        nearest.sort_unstable();
        if nearest.is_empty() {
            return writeln!(f, "\nNo test that reaches it is recorded.");
        }
        writeln!(
            f,
            "\nTests in {} can reach it",
            Count(nearest.len(), "file")
        )?;
        for (step, file) in nearest.iter().take(self.limit(FILES)) {
            match *step {
                0 => writeln!(f, "  {file}  part of what was asked about")?,
                _ => writeln!(f, "  {file}  {}", Count(*step as usize, "step"))?,
            }
        }
        self.rest(f, nearest.len(), FILES, "file", "  ")
    }

    /// What the walk did not follow, and where the snapshot can lack a use.
    fn unknown(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let mut lines = Vec::new();
        if self.reach.direct.is_empty() {
            lines.push(
                "Reflection, a framework or another repository can still use it. Such a use is not recorded."
                    .to_owned(),
            );
        }
        let outside: BTreeSet<_> = self
            .reach
            .outside
            .iter()
            .filter(|(key, _)| self.targets.keys.contains(key))
            .map(|(key, declaration)| (self.graph.name(key), self.declaration(declaration)))
            .collect();
        for (name, declaration) in &outside {
            lines.push(format!(
                "Code outside the snapshot can call {name} as {declaration}. Each use of its type counts as 2 steps away."
            ));
        }
        if !self.reach.loaded.is_empty() {
            lines.push(format!(
                "Code outside every definition can depend on it too, in {}. What only imports such a file is not followed.",
                self.list(&self.reach.loaded.keys().copied().collect())
            ));
        }
        if !self.reach.unused.is_empty() {
            let names = self.reach.unused.iter().map(|key| {
                let (file, line) = self.graph.place(key).unwrap_or_default();
                format!("{} at {file}:{}", self.graph.name(key), number(line))
            });
            let names: BTreeSet<_> = names.collect();
            let names: BTreeSet<_> = names.iter().map(String::as_str).collect();
            lines.push(format!(
                "No use is recorded of {} that can depend on it: {}. An entry point or a function for other code looks like this.",
                Count(names.len(), "function"),
                self.list(&names)
            ));
        }
        let names = self.targets.named.iter();
        let names: BTreeSet<_> = names.map(|entity| written(&entity.name)).collect();
        let name = match names.first() {
            Some(name) if names.len() == 1 => format!("The word {name}"),
            _ => "One of these names".to_owned(),
        };
        match &self.words {
            None => lines.push(
                "The snapshot has no sources, so the name was not looked for in macros and strings."
                    .to_owned(),
            ),
            Some(words) => {
                if !words.unread.is_empty() {
                    lines.push(format!(
                        "{name} is in text that the snapshot could not read: {}",
                        self.places(&words.unread)
                    ));
                }
                if !words.other.is_empty() {
                    lines.push(format!(
                        "{name} is also in {} that no recorded use explains, such as comments, strings and local names: {}",
                        Count(words.other.len(), "line"),
                        self.places(&words.other)
                    ));
                }
            }
        }
        lines.extend(self.lost.iter().cloned());
        if lines.is_empty() {
            return Ok(());
        }
        writeln!(f, "\nNot covered above")?;
        lines.iter().try_for_each(|line| writeln!(f, "  {line}"))
    }

    fn places(&self, places: &BTreeSet<Place<'_>>) -> String {
        let shown: Vec<_> = places
            .iter()
            .take(self.limit(PLACES))
            .map(|(file, line)| format!("{file}:{}", number(*line)))
            .collect();
        let shown = shown.join(", ");
        match places.len().checked_sub(self.limit(PLACES)) {
            Some(left @ 1..) => format!("{shown} and {left} more (--all lists them)"),
            _ => shown,
        }
    }

    /// The first entries of a list, and how many follow.
    fn list(&self, entries: &BTreeSet<&str>) -> String {
        let shown: Vec<_> = entries.iter().take(self.limit(LISTED)).copied().collect();
        let shown = shown.join(", ");
        match entries.len().checked_sub(self.limit(LISTED)) {
            Some(left @ 1..) => format!("{shown} and {left} more"),
            _ => shown,
        }
    }
}
