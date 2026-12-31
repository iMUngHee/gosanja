//! The uses that one snapshot recorded, by the definition that they reach.

use std::collections::{BTreeSet, HashMap, HashSet};

use gosanja_core::validate::ReadSnapshot;
use gosanja_schema::position::Range;
use gosanja_schema::snapshot::{EntityRow, RefRole, Rel, RelationRow, Role};

/// What a use says about its target, weakest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Kind {
    Import,
    /// The type at the head of its implementation block.
    Block,
    Reference,
    Call,
    Implements,
}

/// A line where `from` uses something.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Use<'a> {
    pub(super) file: &'a str,
    pub(super) line: u32,
    pub(super) from: &'a str,
    pub(super) kind: Kind,
    /// Whether what depends on `from` can depend on the used definition too. An import, or the
    /// implementation of a declaration, does not carry a change any further by itself.
    pub(super) carries: bool,
}

pub(super) struct Graph<'a> {
    entities: HashMap<&'a str, &'a EntityRow>,
    test_files: HashSet<&'a str>,
    uses: HashMap<&'a str, Vec<Use<'a>>>,
    /// The declarations through which a definition can be reached: the interface or trait method
    /// that it implements, or the group of definitions that share its name.
    declared: HashMap<&'a str, Vec<&'a str>>,
    /// The type that an implementation block is written for.
    self_types: HashMap<&'a str, &'a str>,
    /// The function or value that a definition is written in.
    around: HashMap<&'a str, &'a str>,
}

/// A name under which a definition can be used.
#[derive(Debug, Clone, Copy)]
pub(super) struct Way<'a> {
    pub(super) key: &'a str,
    /// The definition that implements the declaration `key`, or is written in it.
    pub(super) of: &'a str,
    pub(super) by: By,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum By {
    /// Its own name.
    Itself,
    /// A declaration that it implements.
    Declaration,
    /// The function or value around it, which changes with it.
    Around,
    /// The module that it is written in, where that is used as a value.
    Module,
}

impl<'a> Graph<'a> {
    pub(super) fn new(snapshot: &'a ReadSnapshot) -> Self {
        let entities: HashMap<_, _> = snapshot
            .entities
            .iter()
            .map(|(_, entity)| (entity.key.as_str(), entity))
            .collect();
        let mut graph = Self {
            entities,
            test_files: snapshot
                .files
                .iter()
                .filter(|(_, file)| file.test.is_some())
                .map(|(_, file)| file.path.as_str())
                .collect(),
            uses: HashMap::new(),
            declared: HashMap::new(),
            self_types: HashMap::new(),
            around: enclosing(snapshot),
        };
        let names = Names::new(snapshot, &graph);
        let mut traits = HashMap::new();
        for (_, relation) in &snapshot.relations {
            let (from, to) = (relation.from.as_str(), relation.to.as_str());
            let kind = match relation.rel {
                Rel::Ref if is_import(relation) => Kind::Import,
                Rel::Ref => Kind::Reference,
                Rel::Call => Kind::Call,
                Rel::Implements => {
                    graph.declared.entry(from).or_default().push(to);
                    Kind::Implements
                }
                Rel::ImplTrait => {
                    traits.insert(from, to);
                    Kind::Implements
                }
                Rel::ImplSelfType => {
                    graph.self_types.insert(from, to);
                    continue;
                }
                Rel::Unknown => continue,
            };
            let sites = relation.sites.iter().flatten();
            let sites = sites.filter_map(|site| {
                let (file, range) = (site.file(), site.range());
                let kind = match kind {
                    Kind::Reference => graph.reference(relation, file, range, &names)?,
                    _ => kind,
                };
                Some((file, range.start().0, kind))
            });
            let evidence = relation.evidence.iter().flatten();
            let evidence =
                evidence.filter_map(|seen| Some((seen.file.as_deref()?, seen.line?, kind)));
            let found: Vec<_> = sites
                .chain(evidence)
                .map(|(file, line, kind)| Use {
                    file,
                    line,
                    from,
                    kind,
                    carries: matches!(kind, Kind::Reference | Kind::Call),
                })
                .collect();
            graph.uses.entry(to).or_default().extend(found);
        }
        graph.declare(snapshot, &traits);
        // A call is recorded as a reference as well. One line of a definition is one use.
        for uses in graph.uses.values_mut() {
            uses.sort_unstable();
            uses.reverse();
            uses.dedup_by(|weaker, place| {
                let same =
                    (weaker.file, weaker.line, weaker.from) == (place.file, place.line, place.from);
                place.carries |= same && weaker.carries;
                same
            });
        }
        graph
    }

    /// What a reference says, or nothing at the head of a trait's implementation, where the
    /// relation of the block says more.
    fn reference(
        &self,
        relation: &RelationRow,
        file: &str,
        range: Range,
        names: &Names<'_>,
    ) -> Option<Kind> {
        let (from, to) = (relation.from.as_str(), relation.to.as_str());
        let in_module = self.is_container(from);
        if in_module && let Some(head) = names.heads.get(&(to, (file, range.start()))) {
            return *head;
        }
        if !self.is_container(to) {
            return Some(Kind::Reference);
        }
        // The name of a module says where to look, as an import does. Code elsewhere can take the
        // module as a value, and then no name of a member follows. Outside every definition a
        // module is also named where it is declared and in the text that an import looks for,
        // so only the name that was imported is a use.
        let is_within = |inner, outer: &str| self.parents(inner).any(|around| around.key == outer);
        // The tag of a component takes it as a value. The name behind it is that of a property.
        let roles = relation.roles.as_deref().unwrap_or_default();
        let as_value = (roles.contains(&RefRole::Render)
            || (!in_module || names.is_imported(to, file, range) && !is_within(to, from))
                && !self.has_member(to, file, range, names))
            && !is_within(from, to);
        Some(if as_value {
            Kind::Reference
        } else {
            Kind::Import
        })
    }

    /// Whether the name of a member follows that of its module, behind `.` or `::`.
    fn has_member(&self, module: &str, file: &str, range: Range, names: &Names<'_>) -> bool {
        let (line, column) = range.end();
        let behind = [1, 2]
            .into_iter()
            .filter_map(|gap| Some((file, (line, column.checked_add(gap)?))));
        behind
            .filter_map(|start| names.starts.get(&start))
            .flatten()
            .any(|&name| name != module && self.offers(module, name, names))
    }

    /// Whether a name can be had from a module: it is that of the module, or is written in it, or
    /// the module passes it on from another one.
    fn offers(&self, module: &str, name: &str, names: &Names<'_>) -> bool {
        let around = self.parents(name).map(|entity| entity.key.as_str());
        std::iter::once(name)
            .chain(around)
            .any(|key| key == module || names.passed_on.contains(&(module, key)))
    }

    /// Finds the trait's declaration of each item in an implementation block. The snapshot names
    /// the trait of the block alone.
    fn declare(&mut self, snapshot: &'a ReadSnapshot, traits: &HashMap<&'a str, &'a str>) {
        let named = |entity: &'a EntityRow| Some((entity.parent.as_deref()?, entity.name.as_str()));
        let members: HashMap<_, _> = snapshot
            .entities
            .iter()
            .filter_map(|(_, entity)| Some((named(entity)?, entity.key.as_str())))
            .collect();
        for (_, entity) in &snapshot.entities {
            if let Some(group) = entity.member_of.as_deref() {
                self.declared.entry(&entity.key).or_default().push(group);
            }
            let Some((block, name)) = named(entity) else {
                continue;
            };
            if let Some(&declaring) = traits.get(block) {
                let declaration = members.get(&(declaring, name));
                if declaration.is_some() || !self.entities.contains_key(declaring) {
                    let declaration = declaration.copied().unwrap_or(declaring);
                    self.declared
                        .entry(&entity.key)
                        .or_default()
                        .push(declaration);
                }
            }
        }
    }

    pub(super) fn entity(&self, key: &str) -> Option<&'a EntityRow> {
        self.entities.get(key).copied()
    }

    pub(super) fn uses(&self, key: &str) -> &[Use<'a>] {
        self.uses.get(key).map(Vec::as_slice).unwrap_or_default()
    }

    /// The package and module of a symbol that the snapshot does not define, as its key has them.
    pub(super) fn origin(&self, key: &str) -> Option<String> {
        let (origin, _) = external(key);
        let is_outside = self.entity(key).is_none() && !origin.is_empty();
        is_outside.then(|| origin.replace('`', ""))
    }

    /// Where a definition is, by file and line.
    pub(super) fn place(&self, key: &str) -> Option<(&'a str, u32)> {
        let site = self.entity(key)?.sites().next()?;
        Some((&site.file, site.name.start().0))
    }

    pub(super) fn is_test_file(&self, file: &str) -> bool {
        self.test_files.contains(file)
    }

    /// Whether code of `from` in `file` is test code. Everything in a test module is, with or
    /// without a mark of its own.
    pub(super) fn in_tests(&self, from: &str, file: &str) -> bool {
        self.is_test_file(file)
            || self
                .entity(from)
                .into_iter()
                .chain(self.parents(from))
                .any(|entity| entity.test.is_some())
    }

    pub(super) fn is_test(&self, key: &str) -> bool {
        let file = self.place(key).map_or("", |(file, _)| file);
        self.in_tests(key, file)
    }

    /// Whether `key` is a module, package or file, rather than a definition in one.
    pub(super) fn is_container(&self, key: &str) -> bool {
        self.entity(key)
            .is_some_and(|entity| entity.role == Some(Role::Container) && !self.is_block(entity))
    }

    /// Whether an entity is an implementation block: a container that no input names, in the type
    /// that stands for the word before it.
    fn is_block(&self, entity: &EntityRow) -> bool {
        entity.r#virtual
            && entity.role == Some(Role::Container)
            && entity
                .parent
                .as_deref()
                .and_then(|parent| self.entity(parent))
                .is_some_and(|parent| {
                    parent.r#virtual && parent.role == Some(Role::Type) || self.is_block(parent)
                })
    }

    /// The name of a definition with those of the types and functions around it.
    pub(super) fn name(&self, key: &'a str) -> String {
        let Some(mut entity) = self.entity(key) else {
            return external_name(key);
        };
        let mut names = vec![entity.name.as_str()];
        while let Some(parent) = entity.parent.as_deref() {
            if self.is_container(parent) {
                break;
            }
            let Some(around) = self.entity(parent) else {
                break;
            };
            entity = around;
            // The parts of an implementation block have a name each, and so has the word for it.
            if !(entity.r#virtual && entity.role == Some(Role::Type)) {
                names.push(&entity.name);
            }
        }
        names.reverse();
        names.join(".")
    }

    /// Everything that a definition belongs to, from the inside out.
    pub(super) fn parents(&self, key: &str) -> impl Iterator<Item = &'a EntityRow> {
        let parent = |entity: &'a EntityRow| self.entity(entity.parent.as_deref()?);
        std::iter::successors(self.entity(key).and_then(parent), move |entity| {
            parent(entity)
        })
    }

    /// The function or value that a definition is written in.
    pub(super) fn around(&self, key: &str) -> Option<&'a str> {
        self.around.get(key).copied()
    }

    /// The interface or trait members that a definition implements, and how many other definitions
    /// implement each.
    pub(super) fn implemented(&self, key: &'a str) -> Vec<(&'a str, usize)> {
        let others = |declaration: &str| {
            let users = self.uses(declaration).iter();
            let users = users.filter(|place| place.kind == Kind::Implements && place.from != key);
            users.map(|place| place.from).collect::<BTreeSet<_>>().len()
        };
        let declared = self.declared.get(key).into_iter().flatten();
        declared
            .filter(|declaration| !self.entity(declaration).is_some_and(|entity| entity.group))
            .map(|&declaration| (declaration, others(declaration)))
            .collect()
    }

    /// The definition itself and everything through which it can be reached.
    pub(super) fn ways(&self, key: &'a str) -> Vec<Way<'a>> {
        let mut found = vec![Way {
            key,
            of: key,
            by: By::Itself,
        }];
        let mut next = 0;
        while let Some(&Way { key: of, by, .. }) = found.get(next) {
            next += 1;
            if by == By::Module {
                continue;
            }
            let declared = self.declared.get(of).into_iter().flatten();
            let declared = declared.map(|&key| (key, By::Declaration));
            let around = self.around(of).map(|key| (key, By::Around));
            let module = self.entity(of).and_then(|entity| entity.parent.as_deref());
            let module = module
                .filter(|module| self.is_container(module))
                .map(|key| (key, By::Module));
            for (key, by) in declared.chain(around).chain(module) {
                if found.iter().all(|known| known.key != key) {
                    found.push(Way { key, of, by });
                }
            }
        }
        found
    }

    /// The type that a method belongs to.
    pub(super) fn owner(&self, key: &str) -> Option<&'a str> {
        let parent = self.entity(key)?.parent.as_deref()?;
        Some(self.self_types.get(parent).copied().unwrap_or(parent))
    }
}

/// A file with a line and column of it.
type Start<'a> = (&'a str, (u32, u32));

/// Where the names of a snapshot's relations stand.
struct Names<'a> {
    /// What the names at a place mean.
    starts: HashMap<Start<'a>, Vec<&'a str>>,
    /// Modules, each with what it names outside its definitions, as an export of another
    /// module's definition does.
    passed_on: HashSet<(&'a str, &'a str)>,
    /// How long the names are under which a file has imported a module.
    imported: HashMap<(&'a str, &'a str), HashSet<Option<u32>>>,
    /// Where the names of modules stand in the text that an import looks for.
    paths: HashSet<Start<'a>>,
    /// The type and the trait at the head of each implementation block, by their key and place.
    /// A trait has no kind, as the block itself implements it.
    heads: HashMap<(&'a str, Start<'a>), Option<Kind>>,
}

impl<'a> Names<'a> {
    fn new(snapshot: &'a ReadSnapshot, graph: &Graph<'a>) -> Self {
        let mut names = Self {
            starts: HashMap::new(),
            passed_on: HashSet::new(),
            imported: HashMap::new(),
            paths: HashSet::new(),
            heads: HashMap::new(),
        };
        // By file, the names that are imported and those of modules, in the order of the text.
        let mut mentions: HashMap<&str, Vec<(Range, bool, &str)>> = HashMap::new();
        for (_, relation) in &snapshot.relations {
            if graph.is_container(&relation.from) {
                names.passed_on.insert((&relation.from, &relation.to));
            }
            let is_mention = relation.rel == Rel::Ref
                && (is_import(relation) || graph.is_container(&relation.to));
            for site in relation.sites.iter().flatten() {
                let (file, start) = (site.file(), site.range().start());
                let meant = names.starts.entry((file, start)).or_default();
                meant.push(&relation.to);
                if is_mention {
                    let mention = (site.range(), is_import(relation), relation.to.as_str());
                    mentions.entry(file).or_default().push(mention);
                }
                if is_import(relation) {
                    let lengths = names.imported.entry((&relation.to, file)).or_default();
                    lengths.insert(length(site.range()));
                }
                let kind = match relation.rel {
                    Rel::ImplSelfType => Some(Kind::Block),
                    Rel::ImplTrait => None,
                    _ => continue,
                };
                names.heads.insert((&relation.to, (file, start)), kind);
            }
        }
        for (file, mut mentions) in mentions {
            mentions.sort_unstable();
            // The text that an import looks for comes next after the names that it gives.
            let mut given = Vec::new();
            for (range, is_import, name) in mentions {
                if is_import {
                    given.push(name);
                } else if given
                    .drain(..)
                    .any(|given| graph.offers(name, given, &names))
                {
                    names.paths.insert((file, range.start()));
                }
            }
        }
        names
    }

    /// Whether a name of a module in a file can be one that was imported, rather than the text
    /// that an import looks for.
    fn is_imported(&self, module: &str, file: &str, range: Range) -> bool {
        let lengths = self.imported.get(&(module, file));
        lengths.is_some_and(|lengths| lengths.contains(&length(range)))
            && !self.paths.contains(&(file, range.start()))
    }
}

/// The function or value that each definition is written in, for those that are in one.
fn enclosing(snapshot: &ReadSnapshot) -> HashMap<&str, &str> {
    let mut files: HashMap<&str, Vec<(Range, bool, &EntityRow)>> = HashMap::new();
    for (_, entity) in &snapshot.entities {
        if entity.role == Some(Role::Container) {
            continue;
        }
        for site in entity.sites() {
            let extent = (site.body.unwrap_or(site.name), site.body.is_some(), entity);
            files.entry(&site.file).or_default().push(extent);
        }
    }
    let mut around = HashMap::new();
    for sites in files.values_mut() {
        // An outer definition comes before what is written in it.
        sites.sort_by_key(|(range, ..)| (range.start(), std::cmp::Reverse(range.end())));
        let mut open: Vec<(Range, &EntityRow)> = Vec::new();
        for &(range, has_body, entity) in &*sites {
            while open.last().is_some_and(|(outer, _)| !outer.contains(range)) {
                open.pop();
            }
            // Several names of one declaration share its extent, and none is in another.
            let outer = open.iter().rev().find(|(outer, _)| *outer != range);
            if let Some((_, outer)) = outer
                && outer.role != Some(Role::Type)
            {
                around.insert(entity.key.as_str(), outer.key.as_str());
            }
            if has_body {
                open.push((range, entity));
            }
        }
    }
    around
}

fn is_import(relation: &RelationRow) -> bool {
    let mut roles = relation.roles.iter().flatten();
    roles.any(|role| *role == RefRole::Import)
}

/// The length of a name, or nothing if it spans lines.
fn length(range: Range) -> Option<u32> {
    let (start, end) = (range.start(), range.end());
    (start.0 == end.0).then(|| end.1.saturating_sub(start.1))
}

/// The number of a line, which a snapshot counts from zero.
pub(super) fn number(line: u32) -> u64 {
    u64::from(line) + 1
}

/// The key of a symbol that the snapshot does not define, cut into its package and module and the
/// descriptors in them.
fn external(key: &str) -> (&str, &str) {
    key.rsplit_once('/').unwrap_or(("", key))
}

/// A short name for a symbol that the snapshot does not define.
fn external_name(key: &str) -> String {
    let (_, name) = external(key);
    let name = name.trim_end_matches(['.', '#', '(', ')', ':', '!']);
    let name = name.replace('#', ".").replace("().", ".");
    if name.is_empty() {
        key.to_owned()
    } else {
        name
    }
}
