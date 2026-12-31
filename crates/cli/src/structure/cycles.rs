//! The groups of files or modules that reach each other, and the directions between them that each
//! split one when they alone are gone.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsString;
use std::fmt::{self, Display, Formatter};
use std::io::{self, Write as _};

use gosanja_core::validate::ReadSnapshot;
use gosanja_schema::snapshot::{Layer, Rel, Scope};
use gosanja_structure_graph::{DEFAULT_EXCLUDED_KINDS, Split, splits};

use super::Candidate;
use super::policy::{GroupBy, Policy, Rule};
use super::projection::{self, Graph, Pair, layer_present};
use super::report::comparison::components;
use crate::command::{Count, Failure, Options, REFUSED, fail, usage, written};
use crate::input::{Checked, checked};

/// The policy for a question that names no rule.
fn files(exclude_tests: bool) -> Policy {
    let mut kinds = DEFAULT_EXCLUDED_KINDS.to_vec();
    // The files of a Go package share its declaration, so a reference to it has no one file. None is
    // part of a cycle, because the compiler refuses cycles between packages.
    kinds.push("go:package");
    let text = format!(
        "format-version = 1\n[scope]\ninclude = [\".\"]\n\
         [[rule]]\nname = \"files\"\nkind = \"no-cycle-regression\"\ngroup-by = \"file\"\n\
         exclude-target-kinds = {kinds:?}\nexclude-tests = {exclude_tests}\nnon-increasing = [\"nodes-in-cycles\"]\n"
    );
    Policy::parse(&text).expect("a valid policy of its own")
}

fn has_base(scope: &Scope) -> bool {
    layer_present(scope, Layer::Base)
}

/// Leaves tests out when every scope that has files tells them from other code.
fn files_of(snapshot: &ReadSnapshot) -> Result<Policy, Failure> {
    let manifest = snapshot.manifest.as_ref();
    let scopes = &manifest.expect("checked snapshot has a manifest").scopes;
    if !scopes.iter().any(has_base) {
        return Err(fail(REFUSED, "the snapshot has no base layer"));
    }
    let policy = files(true);
    let needed = policy.rules[0].test_layers();
    let told = scopes
        .iter()
        .filter(|scope| has_base(scope))
        .all(|scope| needed.iter().all(|&layer| layer_present(scope, layer)));
    Ok(if told { policy } else { files(false) })
}

/// What is listed without `--all`.
const CYCLES: usize = 10;
const MEMBERS: usize = 12;
const SPLITS: usize = 5;
const LINES: usize = 8;
const NAMES: usize = 5;

pub(super) fn run(args: &[OsString]) -> Result<(), Failure> {
    let options = Options::parse_with_switches(
        args,
        &["--config", "--rule"],
        &["--snapshot-config", "--all"],
    )?;
    let [path] = options.positional.as_slice() else {
        return Err(usage("expected structure cycles SNAPSHOT"));
    };
    let name = options.get("--rule");
    if name.is_none() && (options.get("--config").is_some() || options.has("--snapshot-config")) {
        return Err(usage("--config and --snapshot-config need --rule"));
    }
    let (current, mut policy) = if name.is_some() {
        let Candidate {
            current, policy, ..
        } = Candidate::read(path, &options)?;
        (current, policy)
    } else {
        let current = checked(path)?;
        let policy = files_of(&current.snapshot)?;
        (current, policy)
    };
    for rule in &mut policy.rules {
        rule.ask_for_directions();
    }
    let mut rules = policy.rules.iter();
    let rule = match name {
        None => rules.next().expect("a rule of its own"),
        Some(name) => rules
            .find(|rule| name.as_os_str() == rule.name.as_str())
            .ok_or_else(|| {
                let name = name.display();
                fail(REFUSED, format!("the policy has no rule {name}"))
            })?,
    };
    let Checked {
        snapshot,
        snapshot_id,
        ..
    } = &current;
    let graph = projection::build(snapshot.into(), &policy, rule, true, false);
    if name.is_some() && graph.lacks_a_layer() {
        return Err(fail(
            REFUSED,
            "the snapshot lacks a layer that the rule needs. `gosanja structure check` names it",
        ));
    }
    let cycles = cycles(&graph);
    let report = Report {
        uses: uses(snapshot, &graph, rule, &cycles),
        cycles,
        held: held(&graph),
        graph: &graph,
        rule,
        excluded: excluded(snapshot, rule),
        snapshot_id,
        all: options.has("--all"),
    };
    let mut out = io::stdout().lock();
    written(write!(out, "{report}").and_then(|()| out.flush()))
}

struct Cycle {
    members: Vec<usize>,
    directions: usize,
    /// The most effective first.
    splits: Vec<Split>,
}

fn cycles(graph: &Graph<'_>) -> Vec<Cycle> {
    let at = |name| graph.nodes.binary_search(&name).expect("a node");
    let mut cycles: Vec<_> = components(&graph.nodes, graph.edges.keys().copied())
        .into_iter()
        .map(|names| {
            let members: Vec<_> = names.into_iter().map(at).collect();
            let inside = |id: &usize| members.binary_search(id).is_ok();
            let directions: Vec<Pair> = graph
                .edges
                .keys()
                .copied()
                .filter(|(from, to)| inside(from) && inside(to))
                .collect();
            let mut splits = splits(directions.iter().copied());
            splits.sort_by_key(|split| (split.pairs(), graph.edges[&split.edge].sites.len()));
            Cycle {
                directions: directions.len(),
                members,
                splits,
            }
        })
        .collect();
    cycles.sort_by_key(|cycle| Reverse(cycle.members.len()));
    cycles
}

/// The kinds of definitions in the snapshot whose references the rule leaves out.
fn excluded<'a>(snapshot: &'a ReadSnapshot, rule: &Rule) -> BTreeSet<&'a str> {
    let kinds = snapshot
        .entities
        .iter()
        .filter_map(|(_, entity)| entity.kind.as_deref());
    kinds
        .filter(|kind| {
            rule.exclude_target_kinds
                .iter()
                .any(|excluded| excluded == kind)
        })
        .collect()
}

/// The directions that have a reference without a place among the edges.
fn held(graph: &Graph<'_>) -> BTreeSet<Pair> {
    let workspace = graph.workspace.iter();
    let unplaced = workspace.flat_map(projection::workspace::Observations::unplaced);
    unplaced.chain(graph.impact.pairs.iter().copied()).collect()
}

/// Names of definitions with the number of times each is used, the most frequent first.
type Names<'a> = Vec<(&'a str, usize)>;

/// What a direction consists of.
#[derive(Default)]
struct Uses<'a> {
    references: Names<'a>,
    implementations: Names<'a>,
}

fn uses<'a>(
    snapshot: &'a ReadSnapshot,
    graph: &Graph<'_>,
    rule: &Rule,
    cycles: &[Cycle],
) -> BTreeMap<Pair, Uses<'a>> {
    // The graph keeps the sites of the relations themselves. The address of one leads back to its
    // relation, also when two relations have references at the same place.
    let mut sites = HashMap::new();
    for split in cycles.iter().flat_map(|cycle| &cycle.splits) {
        for found in &graph.edges[&split.edge].sites {
            sites.insert(std::ptr::from_ref(found.site), split.edge);
        }
    }
    let names: HashMap<_, _> = snapshot
        .entities
        .iter()
        .map(|(_, entity)| (entity.key.as_str(), entity.name.as_str()))
        .collect();
    let mut counts: BTreeMap<(Pair, bool), BTreeMap<&str, usize>> = BTreeMap::new();
    for (_, relation) in &snapshot.relations {
        if !rule.relations.contains(&relation.rel) {
            continue;
        }
        let Some(name) = names.get(relation.to.as_str()) else {
            continue;
        };
        for site in relation.sites.iter().flatten() {
            if let Some(&pair) = sites.get(&std::ptr::from_ref(site)) {
                let kind = (pair, relation.rel == Rel::Implements);
                *counts.entry(kind).or_default().entry(name).or_default() += 1;
            }
        }
    }
    let mut uses: BTreeMap<_, Uses<'_>> = BTreeMap::new();
    for ((pair, implements), counts) in counts {
        let mut names: Vec<_> = counts.into_iter().collect();
        names.sort_by_key(|&(_, count)| Reverse(count));
        let uses = uses.entry(pair).or_default();
        if implements {
            uses.implementations = names;
        } else {
            uses.references = names;
        }
    }
    uses
}

struct Report<'a> {
    cycles: Vec<Cycle>,
    uses: BTreeMap<Pair, Uses<'a>>,
    held: BTreeSet<Pair>,
    graph: &'a Graph<'a>,
    rule: &'a Rule,
    excluded: BTreeSet<&'a str>,
    snapshot_id: &'a str,
    all: bool,
}

fn listed(items: &[String]) -> String {
    match items {
        [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        _ => items.concat(),
    }
}

/// Says how many are not listed.
fn cut(f: &mut Formatter<'_>, left: usize, noun: &str, indent: &str) -> fmt::Result {
    match left {
        0 => Ok(()),
        1 => writeln!(f, "{indent}and 1 more {noun} (--all lists it)"),
        _ => writeln!(f, "{indent}and {left} more {noun}s (--all lists them)"),
    }
}

impl Display for Report<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let noun = self.noun();
        let inside: usize = self.cycles.iter().map(|cycle| cycle.members.len()).sum();
        let total = Count(self.total(), noun);
        let tests = if self.rule.exclude_tests {
            "Tests are left out."
        } else {
            "Tests count like other code."
        };
        if self.cycles.is_empty() {
            write!(f, "No cycle among {total}. {tests}")?;
        } else {
            let cycles = Count(self.cycles.len(), "cycle");
            write!(f, "{cycles} with {inside} of {total}. {tests}")?;
        }
        if !self.excluded.is_empty() {
            let kinds: Vec<_> = self.excluded.iter().map(ToString::to_string).collect();
            write!(f, " References to {} are left out.", listed(&kinds))?;
        }
        writeln!(f)?;
        let shown = self.shown(self.cycles.len(), CYCLES);
        for cycle in &self.cycles[..shown] {
            self.cycle(f, cycle)?;
        }
        if shown < self.cycles.len() {
            writeln!(f)?;
        }
        cut(f, self.cycles.len() - shown, "cycle", "")?;
        self.open(f)?;
        writeln!(f, "\nRead from snapshot {}", self.snapshot_id)
    }
}

impl Report<'_> {
    fn noun(&self) -> &'static str {
        match self.rule.group_by {
            GroupBy::File => "file",
            GroupBy::Module => "module",
            GroupBy::WorkspacePackage => "package",
        }
    }

    /// Whether a node is what the rule asks about. A test file is one of the nodes in any case.
    fn counted(&self, id: usize) -> bool {
        self.rule.group_by != GroupBy::File
            || !self.rule.exclude_tests
            || !self.graph.is_test_file(self.graph.nodes[id])
    }

    fn total(&self) -> usize {
        let nodes = 0..self.graph.nodes.len();
        nodes.filter(|&id| self.counted(id)).count()
    }

    fn shown(&self, count: usize, limit: usize) -> usize {
        if self.all { count } else { count.min(limit) }
    }

    fn cycle(&self, f: &mut Formatter<'_>, cycle: &Cycle) -> fmt::Result {
        let names = &self.graph.nodes;
        let members = Count(cycle.members.len(), self.noun());
        let directions = Count(cycle.directions, "direction");
        writeln!(f, "\n{members} with {directions} between them")?;
        let shown = self.shown(cycle.members.len(), MEMBERS);
        for &member in &cycle.members[..shown] {
            writeln!(f, "  {}", names[member])?;
        }
        cut(f, cycle.members.len() - shown, self.noun(), "  ")?;
        match cycle.splits.len() {
            0 => writeln!(f, "  Removing a single direction does not split it.")?,
            1 => writeln!(f, "  Removing 1 direction splits it:")?,
            count if cycle.members.len() > 2 => writeln!(
                f,
                "  Removing any one of {count} directions splits it. The most effective first:"
            )?,
            _ => writeln!(f, "  Removing either direction ends it:")?,
        }
        let shown = self.shown(cycle.splits.len(), SPLITS);
        for split in &cycle.splits[..shown] {
            self.split(f, cycle, split)?;
        }
        cut(f, cycle.splits.len() - shown, "direction", "    ")
    }

    fn split(&self, f: &mut Formatter<'_>, cycle: &Cycle, split: &Split) -> fmt::Result {
        let (from, to) = split.edge;
        let names = &self.graph.nodes;
        writeln!(f, "    {} -> {}", names[from], names[to])?;
        write!(f, "      ")?;
        let uses = &self.uses[&split.edge];
        if !uses.references.is_empty() {
            let count = uses.references.iter().map(|&(_, count)| count).sum();
            write!(f, "{} to ", Count(count, "reference"))?;
            self.names(f, &uses.references)?;
        }
        if !uses.implementations.is_empty() {
            if !uses.references.is_empty() {
                write!(f, "; ")?;
            }
            let count = uses.implementations.iter().map(|&(_, count)| count).sum();
            write!(f, "{} of ", Count(count, "implementation"))?;
            self.names(f, &uses.implementations)?;
        }
        write!(f, " at ")?;
        let lines = self.graph.edges[&split.edge]
            .sites
            .iter()
            .map(|found| (found.site.file(), found.site.range().start().0 + 1))
            .collect();
        self.lines(f, &lines)?;
        if self.held.contains(&split.edge) || self.graph.impact.names(split.edge) {
            writeln!(f, "      It can have more references than these.")?;
        }
        if cycle.members.len() == 2 {
            return Ok(());
        }
        let groups: Vec<_> = split
            .rest
            .iter()
            .map(|group| group.len().to_string())
            .collect();
        let cycles = match groups.len() {
            0 => return writeln!(f, "      leaves no cycle"),
            1 => "a cycle",
            _ => "cycles",
        };
        let groups = listed(&groups);
        write!(f, "      leaves {cycles} of {groups} {}s", self.noun())?;
        match cycle.members.len() - split.rest.iter().map(Vec::len).sum::<usize>() {
            0 => writeln!(f),
            free => writeln!(f, ", and {} in none", Count(free, self.noun())),
        }
    }

    fn names(&self, f: &mut Formatter<'_>, names: &Names<'_>) -> fmt::Result {
        let shown = self.shown(names.len(), NAMES);
        let listed: Vec<_> = names[..shown].iter().map(|&(name, _)| name).collect();
        write!(f, "{}", listed.join(", "))?;
        if shown < names.len() {
            write!(f, " and {} more", names.len() - shown)?;
        }
        Ok(())
    }

    fn lines(&self, f: &mut Formatter<'_>, lines: &BTreeSet<(&str, u32)>) -> fmt::Result {
        let shown = self.shown(lines.len(), LINES);
        let mut before = None;
        for &(file, line) in lines.iter().take(shown) {
            match before {
                Some(last) if last == file => write!(f, ",{line}")?,
                Some(_) => write!(f, ", {file}:{line}")?,
                None => write!(f, "{file}:{line}")?,
            }
            before = Some(file);
        }
        match lines.len() - shown {
            0 => writeln!(f),
            left => cut(f, left, "line", " "),
        }
    }

    /// Where a direction can be missing. A larger cycle, or a way around a split, can be there.
    fn open(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let impact = &self.graph.impact;
        let mut open: BTreeSet<_> = impact.incident.union(&impact.outgoing).copied().collect();
        open.extend(self.held.iter().flat_map(|&(from, to)| [from, to]));
        open.retain(|&id| self.counted(id));
        if !impact.scope_unavailable && open.is_empty() {
            return Ok(());
        }
        writeln!(f, "\nNot covered above")?;
        for scope in self.graph.scopes.iter().filter(|scope| !has_base(scope)) {
            writeln!(f, "  The base layer of {} is missing.", scope.identity())?;
        }
        let result = if self.cycles.is_empty() {
            "There can be a cycle that is not listed."
        } else {
            "There can be more or larger cycles, and removing a direction can leave one whole."
        };
        let noun = self.noun();
        if impact.scope_unavailable {
            return writeln!(
                f,
                "  The snapshot can lack references from or to any {noun}. {result}"
            );
        }
        write!(
            f,
            "  The snapshot does not settle every reference from or to "
        )?;
        let nodes: Vec<_> = open.into_iter().map(|id| self.graph.nodes[id]).collect();
        if let [one] = nodes[..] {
            return writeln!(f, "{one}. {result}");
        }
        let count = Count(nodes.len(), noun);
        if !self.all {
            let first = nodes[0];
            return writeln!(f, "{count}, such as {first} (--all lists them). {result}");
        }
        writeln!(f, "{count}. {result}")?;
        nodes.iter().try_for_each(|node| writeln!(f, "    {node}"))
    }
}
