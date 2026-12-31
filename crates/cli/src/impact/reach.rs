//! What depends on the targets, found by following the recorded uses.

use std::collections::{BTreeMap, BTreeSet};

use gosanja_schema::snapshot::Role;

use super::graph::{By, Graph, Kind, Use, Way};
use super::target::Targets;

/// A use of a target, and the definition whose name it uses instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Direct<'a> {
    pub(super) place: Use<'a>,
    pub(super) target: &'a str,
    pub(super) through: Option<&'a str>,
}

/// What depends on the targets.
#[derive(Default)]
pub(super) struct Reach<'a> {
    pub(super) direct: BTreeSet<Direct<'a>>,
    /// The number of uses between a definition and the nearest target.
    pub(super) steps: BTreeMap<&'a str, u32>,
    /// The same for the files whose tests depend on a target. It is 0 where a target is a test.
    pub(super) tests: BTreeMap<&'a str, u32>,
    /// Files outside the tests with code that depends on a target and is in no definition, with
    /// the number of uses in between. What only imports such a file is not followed.
    pub(super) loaded: BTreeMap<&'a str, u32>,
    /// The same for the modules of that code.
    modules: BTreeMap<&'a str, u32>,
    /// Functions that depend on a target and that nothing uses.
    pub(super) unused: BTreeSet<&'a str>,
    /// Definitions that implement a declaration from outside the snapshot, whose users can call
    /// them wherever they get a value of the type.
    pub(super) outside: BTreeSet<(&'a str, &'a str)>,
}

impl<'a> Reach<'a> {
    /// Follows the uses of the targets, and of whatever uses them, to the end.
    pub(super) fn new(graph: &Graph<'a>, targets: &Targets<'a>) -> Self {
        let mut reach = Self::default();
        let mut waiting = BTreeSet::new();
        // A test file can have no definition.
        for file in &targets.files {
            if graph.is_test_file(file) {
                reach.tested(file, 0);
            }
        }
        for &key in &targets.keys {
            waiting.insert((0, key));
            if !graph.is_container(key) {
                reach.reached(graph, key, 0);
            }
        }
        while let Some((steps, key)) = waiting.pop_first() {
            let known = reach.steps.get(key).or_else(|| reach.modules.get(key));
            if known.is_some_and(|nearest| *nearest < steps) {
                continue;
            }
            for user in reach.follow(graph, targets, key, steps) {
                waiting.insert(user);
            }
        }
        reach
    }

    /// Records the uses of one definition, and returns the users to follow with their steps.
    fn follow(
        &mut self,
        graph: &Graph<'a>,
        targets: &Targets<'a>,
        key: &'a str,
        steps: u32,
    ) -> Vec<(u32, &'a str)> {
        let mut users = Vec::new();
        let mut shown = BTreeSet::new();
        let (mut outermost, mut used) = (key, false);
        for way in graph.ways(key) {
            if way.by == By::Around {
                self.reached(graph, way.key, steps);
                outermost = way.key;
            }
            let Some((name, next)) = self.name_of(graph, way, steps) else {
                used = true;
                continue;
            };
            // A module that was asked about has its uses once, not for each definition in it.
            if way.by == By::Module && targets.keys.contains(name) {
                continue;
            }
            for &place in graph.uses(name) {
                if is_target(graph, targets, &place) {
                    continue;
                }
                match way.by {
                    // What implements the same declaration does not use this implementation.
                    By::Declaration if place.kind == Kind::Implements => continue,
                    By::Module if !place.carries => continue,
                    _ => {}
                }
                if steps == 0 && next == 1 && shown.insert(place) {
                    let through = (way.by != By::Itself).then_some(way.key);
                    self.direct.insert(Direct {
                        place,
                        target: key,
                        through,
                    });
                }
                let from = place.from;
                if !place.carries {
                    // Whatever imports a file that was asked about runs its code.
                    let is_asked = steps == 0 && graph.is_container(key);
                    let loads = place.kind == Kind::Import && is_asked;
                    if loads && graph.in_tests(from, place.file) {
                        self.tested(place.file, next);
                    }
                    continue;
                }
                used |= from != key;
                if graph.is_container(from) {
                    if graph.in_tests(from, place.file) {
                        self.tested(place.file, next);
                    } else {
                        nearer(&mut self.loaded, place.file, next);
                    }
                    // Code that takes the module as a value depends on what is written in it.
                    // The tag of a component does that.
                    if nearer(&mut self.modules, from, next) {
                        users.push((next, from));
                    }
                } else if self.reached(graph, from, next) {
                    users.push((next, from));
                }
            }
        }
        let is_function =
            graph.entity(outermost).and_then(|entity| entity.role) == Some(Role::Callable);
        if steps > 0 && !used && is_function && !graph.is_test(outermost) {
            self.unused.insert(outermost);
        }
        users
    }

    /// The name whose uses count, and how far away those are. Code outside the snapshot that calls
    /// a declaration is one more step, from wherever it gets the value. Nothing if the type of
    /// that value is not known.
    fn name_of(&mut self, graph: &Graph<'a>, way: Way<'a>, steps: u32) -> Option<(&'a str, u32)> {
        if way.by != By::Declaration || graph.entity(way.key).is_some() {
            return Some((way.key, steps + 1));
        }
        self.outside.insert((way.of, way.key));
        Some((graph.owner(way.of)?, steps + 2))
    }

    /// Notes how far away a definition is, and says whether that is nearer than before.
    fn reached(&mut self, graph: &Graph<'a>, key: &'a str, steps: u32) -> bool {
        if !nearer(&mut self.steps, key, steps) {
            return false;
        }
        if let (true, Some((file, _))) = (graph.is_test(key), graph.place(key)) {
            self.tested(file, steps);
        }
        true
    }

    fn tested(&mut self, file: &'a str, steps: u32) {
        nearer(&mut self.tests, file, steps);
    }
}

/// Keeps the smaller number of steps, and says whether that is the new one.
fn nearer<'a>(known: &mut BTreeMap<&'a str, u32>, key: &'a str, steps: u32) -> bool {
    let nearest = known.entry(key).or_insert(u32::MAX);
    let is_nearer = steps < *nearest;
    *nearest = steps.min(*nearest);
    is_nearer
}

fn is_target(graph: &Graph<'_>, targets: &Targets<'_>, place: &Use<'_>) -> bool {
    targets.keys.contains(place.from)
        || targets.files.contains(place.file) && graph.is_container(place.from)
}
