//! The modules of a rule and the directions between them as the text of a Mermaid flowchart.
//!
//! The text holds every direction and the picture leaves out those that its other arrows lead
//! along. Reference counts are not in it. They only choose the arrows that close circles.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fmt::{self, Display, Formatter, Write as _};
use std::io::{self, Write as _};

use super::Candidate;
use super::evaluate::evaluate;
use super::evidence::Direction;
use super::policy::{GroupBy, Kind, Rule};
use super::projection::Pair;
use super::report::cyclic::components;
use super::report::{Inputs, RuleReport, Status};
use crate::command::{Failure, Options, REFUSED, fail, tell, usage, written};

/// The largest circle of modules that is put in order. Each module more doubles the work.
const ORDERED: usize = 18;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Arrow {
    Drawn,
    /// Drawn arrows lead from the one module to the other.
    Implied,
    /// One of the directions with the fewest references without which there is no circle.
    Against,
    Forbidden,
    ForbiddenInTests,
    /// A check holds its judgment of this one, or passes over it.
    Unsettled,
    /// Allowed, and nothing but tests has it.
    OnlyTests,
}

#[derive(Debug)]
struct Diagram<'a> {
    rule: &'a str,
    modules: Vec<&'a str>,
    /// The modules from top to bottom.
    order: Vec<usize>,
    arrows: BTreeMap<Pair, (Arrow, usize)>,
    /// The sizes of the circles that are drawn as they are.
    whole: Vec<usize>,
    /// Whether a check holds its judgment of a direction.
    held: bool,
    /// The modules that may have more directions than the snapshot shows.
    open: BTreeSet<usize>,
    without_tests: bool,
}

pub(super) fn run(args: &[OsString]) -> Result<(), Failure> {
    let options =
        Options::parse_with_switches(args, &["--config", "--rule"], &["--snapshot-config"])?;
    let [path] = options.positional.as_slice() else {
        return Err(usage("expected structure diagram SNAPSHOT"));
    };
    let Candidate {
        current,
        policy,
        policy_id,
        ..
    } = Candidate::read(path, &options)?;
    let mut drawable = policy
        .rules
        .iter()
        .filter(|rule| rule.group_by != GroupBy::File);
    let rule = match options.get("--rule") {
        None => drawable
            .next()
            .ok_or("the policy has no rule that groups by module or workspace package".to_owned()),
        Some(name) => drawable
            .find(|rule| name.as_os_str() == rule.name.as_str())
            .ok_or_else(|| {
                let name = name.display();
                format!("the policy has no rule {name} that groups by module or workspace package")
            }),
    }
    .map_err(|message| fail(REFUSED, message))?;
    let inputs = Inputs {
        current: current.input(),
        previous: None,
    };
    let snapshot = (&current.snapshot).into();
    let report = evaluate(&policy, snapshot, None, None, inputs, Some(&policy_id))?;
    let row = report
        .rules
        .iter()
        .find(|row| row.name == rule.name)
        .expect("a report has every rule");
    if row.lacks_a_layer() {
        return Err(fail(
            REFUSED,
            "the snapshot lacks a layer that the rule needs. `gosanja structure check` names it",
        ));
    }
    let diagram = Diagram::new(row, rule);
    let mut out = io::stdout().lock();
    written(write!(out, "{diagram}").and_then(|()| out.flush()))?;
    drop(out);
    diagram.explain();
    if diagram.held {
        tell(format_args!(
            "gosanja: this snapshot cannot settle every direction between the modules. `gosanja structure check` says why."
        ));
    }
    Ok(())
}

impl<'a> Diagram<'a> {
    fn new(row: &RuleReport<'a>, rule: &Rule) -> Self {
        let check = row.check.as_ref().expect("whole-policy check");
        let modules: Vec<_> = check.groups().collect();
        let at = |name| modules.binary_search(&name).expect("a group of the rule");
        let mut arrows: BTreeMap<Pair, (Arrow, usize)> = BTreeMap::new();
        let mut add = |direction: &Direction<'a>, arrow: Arrow, count| {
            let pair = (at(direction.from), at(direction.to));
            let row = arrows.entry(pair).or_insert((arrow, 0));
            *row = (row.0.min(arrow), row.1 + count);
        };
        for seen in &check.directions.observed {
            let (placed, test) = (seen.kind == "placed", seen.direction.scope == "test");
            let arrow = match check.kind {
                Kind::NoCycleRegression | Kind::NoCycles if placed => Arrow::Drawn,
                Kind::AllowedDependencies if seen.declared && test => Arrow::OnlyTests,
                Kind::AllowedDependencies if seen.declared => Arrow::Drawn,
                Kind::AllowedDependencies if placed && test => Arrow::ForbiddenInTests,
                Kind::AllowedDependencies if placed => Arrow::Forbidden,
                _ => Arrow::Unsettled,
            };
            let count = if arrow == Arrow::OnlyTests {
                0
            } else {
                seen.count
            };
            add(&seen.direction, arrow, count);
        }
        for direction in &row.coverage.held.pairs {
            add(direction, Arrow::Unsettled, 0);
        }
        let (is_held, open) = held_modules(row, rule, &modules);
        let mut diagram = Self {
            rule: row.name,
            order: (0..modules.len()).collect(),
            modules,
            arrows,
            whole: Vec::new(),
            held: is_held,
            open,
            without_tests: rule.exclude_tests,
        };
        let circles = diagram.order_circles();
        diagram.leave_out_implied(&circles);
        diagram
    }

    fn drawn(&self) -> impl Iterator<Item = Pair> + '_ {
        let arrows = self.arrows.iter();
        arrows.filter_map(|(&pair, &(arrow, _))| (arrow == Arrow::Drawn).then_some(pair))
    }

    /// Marks the directions against the order of each circle. Gives the pairs inside a circle
    /// that is too large for one.
    fn order_circles(&mut self) -> BTreeSet<Pair> {
        let mut unordered = BTreeSet::new();
        for circle in components(&self.modules, self.drawn()) {
            let members: Vec<_> = circle
                .iter()
                .map(|name| self.modules.binary_search(name).expect("a module"))
                .collect();
            let inside = |&(from, to): &Pair| members.contains(&from) && members.contains(&to);
            let pairs: Vec<_> = self.drawn().filter(inside).collect();
            if members.len() > ORDERED {
                unordered.extend(pairs);
                self.whole.push(members.len());
                continue;
            }
            let references = |from, to| match self.arrows.get(&(from, to)) {
                Some(&(Arrow::Drawn, count)) => count as u64,
                _ => 0,
            };
            let row = |&from: &usize| members.iter().map(|&to| references(from, to)).collect();
            let places = arrange(&members.iter().map(row).collect::<Vec<_>>());
            let place = |module| {
                let member = members.iter().position(|&member| member == module);
                places[member.expect("a member")]
            };
            for pair in pairs {
                if place(pair.0) > place(pair.1) {
                    self.arrows.get_mut(&pair).expect("a direction").0 = Arrow::Against;
                }
            }
        }
        unordered
    }

    /// Leaves out each direction between two modules that the rest leads along.
    fn leave_out_implied(&mut self, unordered: &BTreeSet<Pair>) {
        let onward: BTreeSet<_> = self
            .drawn()
            .filter(|pair| !unordered.contains(pair))
            .collect();
        for &(from, to) in &onward {
            let mut pending = vec![from];
            let mut reached = BTreeSet::new();
            while let Some(module) = pending.pop() {
                for &(_, next) in onward.range((module, 0)..=(module, usize::MAX)) {
                    if (module, next) != (from, to) && reached.insert(next) {
                        pending.push(next);
                    }
                }
            }
            if reached.contains(&to) {
                self.arrows.get_mut(&(from, to)).expect("a direction").0 = Arrow::Implied;
            }
        }
        self.stack(&onward);
    }

    /// Puts a module with a longer way down along `onward`, which has no circle, before the
    /// others. A renderer that follows the text then points most of these arrows down.
    fn stack(&mut self, onward: &BTreeSet<Pair>) {
        let mut below = vec![0; self.modules.len()];
        for _ in &self.modules {
            for &(from, to) in onward {
                below[from] = below[from].max(below[to] + 1);
            }
        }
        self.order.sort_by_key(|&module| Reverse(below[module]));
    }

    /// What the title says after the name of the rule.
    fn legend(&self, drawn: usize) -> String {
        let mut parts = Vec::new();
        let all = drawn + self.count(Arrow::Implied);
        if drawn < all {
            parts.push(format!(
                "{drawn} of {all} directions drawn, solid arrows lead along the rest"
            ));
        }
        if self.count(Arrow::Against) > 0 {
            parts.push("dotted arrows close circles".to_owned());
        }
        if self.held {
            parts.push("not every direction is settled".to_owned());
        }
        if parts.is_empty() {
            return String::new();
        }
        format!(": {}", parts.join("; "))
    }

    fn count(&self, arrow: Arrow) -> usize {
        let arrows = self.arrows.values();
        arrows.filter(|(other, _)| *other == arrow).count()
    }

    /// The directions with this arrow, from top to bottom.
    fn pairs(&self, arrow: Arrow) -> impl Iterator<Item = Pair> + '_ {
        let order = &self.order;
        order.iter().flat_map(move |&from| {
            let pairs = order.iter().map(move |&to| (from, to));
            pairs.filter(move |pair| self.arrows.get(pair).is_some_and(|it| it.0 == arrow))
        })
    }

    /// Says on stderr which directions are dotted and how many references each has, which the
    /// text leaves out because they change with the code.
    fn explain(&self) {
        for size in &self.whole {
            tell(format_args!(
                "gosanja: a circle of {size} modules is too large to be put in order, so its arrows are solid."
            ));
        }
        let mut against: Vec<_> = self
            .arrows
            .iter()
            .filter(|(_, (arrow, _))| *arrow == Arrow::Against)
            .map(|(&(from, to), &(_, count))| (count, self.modules[from], self.modules[to]))
            .collect();
        if against.is_empty() {
            return;
        }
        against.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.cmp(b)));
        tell(format_args!(
            "gosanja: the dotted arrows close circles. No other choice there has fewer references, {} of {}:",
            against.iter().map(|(count, ..)| count).sum::<usize>(),
            self.arrows.values().map(|(_, count)| count).sum::<usize>(),
        ));
        for (count, from, to) in against {
            tell(format_args!("  {from} -> {to}: {count}"));
        }
    }
}

/// Whether a check holds its judgment under the rule, and the modules with a direction that it
/// holds for what the snapshot lacks about the module, not for a reference.
fn held_modules(row: &RuleReport, rule: &Rule, modules: &[&str]) -> (bool, BTreeSet<usize>) {
    let coverage = &row.coverage;
    if rule.kind == Kind::NoCycleRegression {
        let notes: Vec<_> = coverage.notes.iter().filter(|note| note.held).collect();
        // A note without a group is about the whole scope.
        let whole = notes.iter().any(|note| note.groups.is_empty());
        let named = |name| whole || notes.iter().any(|note| note.groups.contains(name));
        let open = (0..modules.len()).filter(|&at| named(&modules[at]));
        return (!notes.is_empty(), open.collect());
    }
    let held = &coverage.held;
    let incident = |name| held.scope || held.incident.contains(name);
    let open = (0..modules.len()).filter(|&at| {
        let module = &modules[at];
        modules.iter().any(|other| {
            let out = incident(module) || held.outgoing.contains(module);
            other != module
                && (out && !rule.permits(module, other, false)
                    || incident(module) && !rule.permits(other, module, false))
        })
    });
    let is_held = held.count != 0 || row.status == Status::Indeterminate;
    (is_held, open.collect())
}

/// The place of each node in the order in which the fewest references lead back to an earlier
/// one, given the references from each node to each. Of several such orders this is always the
/// same.
fn arrange(references: &[Vec<u64>]) -> Vec<usize> {
    let nodes = 0..references.len();
    let all = (1_usize << nodes.len()) - 1;
    let has = |set: usize, node: usize| set >> node & 1 == 1;
    // For each set of nodes that come first, the references back among them and the last one.
    let mut least = vec![(0_u64, 0_usize); all + 1];
    for set in 1..=all {
        let ending = nodes.clone().filter(|&node| has(set, node)).map(|last| {
            let before = set & !(1 << last);
            let earlier = nodes.clone().filter(|&node| has(before, node));
            let back: u64 = earlier.map(|node| references[last][node]).sum();
            (least[before].0 + back, last)
        });
        least[set] = ending.min().expect("a set with a node");
    }
    let mut places = vec![0; nodes.len()];
    let mut left = all;
    for place in nodes.rev() {
        let node = least[left].1;
        places[node] = place;
        left &= !(1 << node);
    }
    places
}

/// Words that a renderer does not take as the name of a node: those of Mermaid and those that
/// every JavaScript object has.
const WORDS: [&str; 19] = [
    "call",
    "class",
    "classdef",
    "click",
    "constructor",
    "end",
    "flowchart",
    "graph",
    "hasownproperty",
    "href",
    "interpolate",
    "isprototypeof",
    "linkstyle",
    "propertyisenumerable",
    "style",
    "subgraph",
    "tolocalestring",
    "tostring",
    "valueof",
];

/// Names for the modules that Mermaid takes without quotes, each one's own.
fn identifiers(modules: &[&str]) -> Vec<String> {
    let mut taken = BTreeSet::new();
    let mut own = Vec::new();
    for module in modules {
        let plain = |c: char| if c.is_ascii_alphanumeric() { c } else { '_' };
        let mut name: String = module.chars().map(plain).collect();
        if name.starts_with('_') || WORDS.iter().any(|word| name.eq_ignore_ascii_case(word)) {
            name.insert_str(0, "m_");
        }
        let numbers = 2..=modules.len();
        let free = std::iter::once(name.clone())
            .chain(numbers.map(|number| format!("{name}_{number}")))
            .find(|name| !taken.contains(name))
            .expect("as many names as modules");
        taken.insert(free.clone());
        own.push(free);
    }
    own
}

/// A name as the text of a node. Some renderers read Markdown and names of icons in it, so a mark
/// that could belong to either is written as its number. They also drop spaces at either end
/// and join those in a row, so these are written as spaces that stay.
struct Label<'a>(&'a str);

impl Display for Label<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let mut before = None;
        let mut rest = self.0.chars();
        while let Some(c) = rest.next() {
            let around = [before, rest.clone().next()];
            let inside = |plain: fn(char) -> bool| around.iter().all(|c| c.is_some_and(plain));
            let plain = match c {
                ' ' => inside(|c| c != ' '),
                '/' => true,
                '-' | '_' | '.' => inside(char::is_alphanumeric),
                _ => c.is_alphanumeric() || !c.is_ascii(),
            };
            match c {
                _ if plain => f.write_char(c)?,
                ' ' => f.write_str("#160;")?,
                _ => write!(f, "#{};", u32::from(c))?,
            }
            before = Some(c);
        }
        Ok(())
    }
}

impl Display for Diagram<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let names = identifiers(&self.modules);
        let left_out = self.count(Arrow::Implied) + self.count(Arrow::OnlyTests);
        let drawn = self.arrows.len() - left_out;
        let title = format!("{}{}", self.rule, self.legend(drawn));
        writeln!(f, "---\ntitle: {}\n---", serde_json::Value::from(title))?;
        let tests = if self.without_tests {
            " Tests are left out."
        } else {
            ""
        };
        writeln!(f, "%% Written by `gosanja structure diagram`.{tests}")?;
        for size in &self.whole {
            writeln!(
                f,
                "%% A circle of {size} modules is too large to be put in order."
            )?;
        }
        f.write_str("flowchart TD\n")?;
        for &module in &self.order {
            let (name, text) = (&names[module], self.modules[module]);
            if name == text {
                writeln!(f, "  {name}")?;
            } else {
                writeln!(f, "  {name}[\"{}\"]", Label(text))?;
            }
        }
        if !self.open.is_empty() {
            let open: Vec<_> = self.open.iter().map(|&it| names[it].as_str()).collect();
            f.write_str("  classDef open stroke-dasharray:4\n")?;
            writeln!(f, "  class {} open", open.join(","))?;
        }
        let mut red = Vec::new();
        let mut links = 0..drawn;
        for (arrow, line) in [
            (Arrow::Drawn, "-->"),
            (Arrow::Against, "-.->"),
            (Arrow::Unsettled, "-.->|not settled|"),
            (Arrow::Forbidden, "==>|not allowed|"),
            (Arrow::ForbiddenInTests, "==>|not allowed in tests|"),
        ] {
            for (from, to) in self.pairs(arrow) {
                writeln!(f, "  {} {line} {}", names[from], names[to])?;
                let link = links.next().expect("a link for each drawn arrow");
                if matches!(arrow, Arrow::Forbidden | Arrow::ForbiddenInTests) {
                    red.push(link.to_string());
                }
            }
        }
        if !red.is_empty() {
            writeln!(
                f,
                "  linkStyle {} stroke:#d1242f,color:#d1242f",
                red.join(",")
            )?;
        }
        for (arrow, why) in [
            (Arrow::Implied, "Not drawn, because solid arrows lead there"),
            (Arrow::OnlyTests, "Not drawn, because only tests have it"),
        ] {
            if self.count(arrow) > 0 {
                writeln!(f, "  %% {why}:")?;
            }
            for (from, to) in self.pairs(arrow) {
                writeln!(f, "  %% {} --> {}", names[from], names[to])?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The references back in the order that `places` gives.
    fn back(references: &[Vec<u64>], places: &[usize]) -> u64 {
        let mut back = 0;
        for (from, row) in references.iter().enumerate() {
            for (to, count) in row.iter().enumerate() {
                if places[from] > places[to] {
                    back += count;
                }
            }
        }
        back
    }

    fn orders(nodes: usize) -> Vec<Vec<usize>> {
        if nodes == 0 {
            return vec![Vec::new()];
        }
        let mut all = Vec::new();
        for order in orders(nodes - 1) {
            for at in 0..nodes {
                let mut order = order.clone();
                order.insert(at, nodes - 1);
                all.push(order);
            }
        }
        all
    }

    #[test]
    fn no_other_order_has_fewer_references_back() {
        // Counts without a pattern, the same in every run.
        let mut state = 7_u64;
        for _ in 0..200 {
            let mut references = vec![vec![0; 6]; 6];
            for (from, row) in references.iter_mut().enumerate() {
                for (to, count) in row.iter_mut().enumerate() {
                    state = state
                        .wrapping_mul(6_364_136_223_846_793_005)
                        .wrapping_add(1);
                    let drawn = state >> 60;
                    if from != to && drawn > 7 {
                        *count = drawn - 7;
                    }
                }
            }
            let places = arrange(&references);
            let mut sorted = places.clone();
            sorted.sort_unstable();
            assert_eq!(sorted, [0, 1, 2, 3, 4, 5]);
            let least = orders(6)
                .iter()
                .map(|places| back(&references, places))
                .min();
            assert_eq!(Some(back(&references, &places)), least);
        }
    }

    #[test]
    fn every_module_has_a_name_of_its_own_that_mermaid_takes() {
        assert_eq!(
            identifiers(&[
                "End", "a b", "a-b", "a.b", "한글", "endpoint", "toString", "_self"
            ]),
            [
                "m_End",
                "a_b",
                "a_b_2",
                "a_b_3",
                "m___",
                "endpoint",
                "m_toString",
                "m__self"
            ]
        );
        assert_eq!(Label("a<\"b\"#1>").to_string(), "a#60;#34;b#34;#35;1#62;");
        assert_eq!(Label("한글/a-b_c.d 1").to_string(), "한글/a-b_c.d 1");
        assert_eq!(Label("__a-__").to_string(), "#95;#95;a#45;#95;#95;");
        assert_eq!(Label("- x: 1. y").to_string(), "#45; x#58; 1#46; y");
        assert_eq!(Label("a  b (c)").to_string(), "a#160;#160;b #40;c#41;");
        assert_eq!(Label(" a ").to_string(), "#160;a#160;");
    }
}
