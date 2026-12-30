//! The file dependencies that one snapshot recorded, and where it may have missed some.

use std::collections::{BTreeMap, BTreeSet};

use gosanja_core::validate::ReadSnapshot;
use gosanja_schema::diff::coverage::{ScopeIdentity, ScopedSide};
use gosanja_schema::position::Site;
use gosanja_schema::snapshot::{EntityRow, FileRow, GapKind, Layer, LayerState, Manifest, Rel};
use gosanja_structure_graph::{Reference, SiteBasis, project};

/// What a file depends on, as one snapshot recorded it.
pub(super) struct FileGraph<'a> {
    pub(super) name: &'static str,
    pub(super) files: BTreeMap<&'a str, &'a FileRow>,
    pub(super) dependencies: BTreeMap<(&'a str, &'a str), Dependency<'a>>,
    /// Reference sites whose target has no single definition file.
    pub(super) unplaced: u128,
    /// A file, and one of several files with a definition of the name that it refers to.
    ambiguous: BTreeSet<(&'a str, &'a str)>,
    side: ScopedSide<'a>,
    losses: Losses<'a>,
}

#[derive(Clone, Copy)]
pub(super) struct Dependency<'a> {
    pub(super) first: &'a Site,
    pub(super) first_production: Option<&'a Site>,
}

/// Facts that a snapshot says it lacks.
#[derive(Default)]
struct Losses<'a> {
    everything: bool,
    /// Scopes with a base layer and no lost rows that could be of any file.
    covered: BTreeSet<ScopeIdentity<'a>>,
    /// Scopes with a dropped document that the snapshot does not name. The files it has rows for
    /// are other documents.
    dropped: BTreeSet<ScopeIdentity<'a>>,
    /// Files with lost base facts.
    files: BTreeSet<&'a str>,
    /// How many references of a file have no owner.
    unowned: BTreeMap<&'a str, u128>,
    /// How many imports of a file have no module.
    unresolved: BTreeMap<&'a str, u128>,
    /// How many references of a file reach a name that several scopes declare.
    undecided: BTreeMap<&'a str, u128>,
    /// The gaps of a file that can withhold a test mark.
    marks: BTreeMap<&'a str, BTreeMap<MarkGap<'a>, u128>>,
}

/// The layer, kind and code of a gap.
type MarkGap<'a> = (Layer, GapKind, Option<&'a str>);

impl<'a> Losses<'a> {
    fn new(snapshot: &'a ReadSnapshot, manifest: &'a Manifest, side: &ScopedSide<'a>) -> Self {
        let mut losses = Self {
            everything: snapshot.skipped > 0,
            covered: manifest
                .scopes
                .iter()
                .filter(|scope| scope.layers.base == LayerState::Present)
                .map(ScopeIdentity::from)
                .collect(),
            ..Self::default()
        };
        for (_, gap) in &snapshot.gaps {
            let anchored = gap.anchor.as_ref().map(|anchor| anchor.file.as_str());
            let file = gap.file.as_deref().or(anchored);
            if gap.loses_base_facts() {
                if let Some(file) = file {
                    losses.files.insert(file);
                } else if let Some(scope) = side.owner(gap.scope.as_deref()) {
                    if gap.gap == GapKind::DocumentOutsideRoot {
                        losses.dropped.insert(scope);
                    } else {
                        losses.covered.remove(&scope);
                    }
                } else {
                    losses.everything = true;
                }
            }
            let Some(file) = file else { continue };
            // A row can hold any 64-bit count, so their sum needs more.
            let count = u128::from(gap.count.unwrap_or(1));
            let counts = match gap.gap {
                GapKind::UnattributedReferences => &mut losses.unowned,
                GapKind::UnresolvedModule => &mut losses.unresolved,
                GapKind::AmbiguousScopeReference => &mut losses.undecided,
                GapKind::SkippedFile
                | GapKind::PositionOutOfRange
                | GapKind::UnknownFile
                | GapKind::Unanchored => {
                    if let Some(layer @ (Layer::Syntax | Layer::Build)) = gap.layer {
                        let gaps = losses.marks.entry(file).or_default();
                        *gaps
                            .entry((layer, gap.gap, gap.code.as_deref()))
                            .or_default() += count;
                    }
                    continue;
                }
                _ => continue,
            };
            *counts.entry(file).or_default() += count;
        }
        losses
    }

    fn unowned(&self, file: &str) -> u128 {
        self.unowned.get(file).copied().unwrap_or(0)
    }
}

/// The files that define what a reference to `target` reaches, each with whether the definition
/// is a test.
fn definitions<'a>(
    target: &'a EntityRow,
    members: &BTreeMap<&str, Vec<&'a EntityRow>>,
) -> BTreeMap<&'a str, bool> {
    let mut files = BTreeMap::new();
    let members = members.get(target.key.as_str()).into_iter().flatten();
    for entity in std::iter::once(target).chain(members.copied()) {
        let sites = entity
            .def
            .iter()
            .map(|def| def.file.as_str())
            .chain(entity.decls.iter().flatten().map(|decl| decl.file.as_str()));
        for file in sites {
            *files.entry(file).or_insert(true) &= entity.test.is_some();
        }
    }
    files
}

impl<'a> FileGraph<'a> {
    pub(super) fn new(
        name: &'static str,
        snapshot: &'a ReadSnapshot,
        separate_tests: bool,
    ) -> Self {
        let manifest = manifest(snapshot);
        let files: BTreeMap<_, _> = snapshot
            .files
            .iter()
            .map(|(_, file)| (file.path.as_str(), file))
            .collect();
        let paths: Vec<_> = files.keys().copied().collect();
        let mut entities = BTreeMap::new();
        let mut members: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for (_, entity) in &snapshot.entities {
            entities.insert(entity.key.as_str(), entity);
            if let Some(group) = entity.member_of.as_deref() {
                members.entry(group).or_default().push(entity);
            }
        }
        let id = |path: &str| paths.binary_search(&path).ok();
        let mut unplaced = 0;
        let mut ambiguous = BTreeSet::new();
        let references = snapshot.relations.iter().filter_map(|(_, relation)| {
            if relation.rel != Rel::Ref {
                return None;
            }
            let target = *entities.get(relation.to.as_str())?;
            let sites = relation.sites.as_deref().unwrap_or_default();
            let definitions = definitions(target, &members);
            let (1, Some((file, test))) = (definitions.len(), definitions.first_key_value()) else {
                unplaced += sites.len() as u128;
                // An entity declared in several files is one thing, such as a package. The
                // members of a group are different things, and the reference means one of them.
                if target.group {
                    ambiguous.extend(
                        sites
                            .iter()
                            .flat_map(|site| definitions.keys().map(|&file| (site.file(), file))),
                    );
                }
                return None;
            };
            Some(Reference {
                target_module: id(file),
                target_kind: None,
                sites,
                endpoint_is_test: separate_tests
                    && (*test
                        || entities
                            .get(relation.from.as_str())
                            .is_some_and(|source| source.test.is_some())),
            })
        });
        let projection = project(references, SiteBasis::All, &[], true, |site| {
            let file = files.get(site.file());
            (
                id(site.file()),
                separate_tests && file.is_some_and(|file| file.test.is_some()),
            )
        });
        let dependencies = projection
            .edges
            .iter()
            .filter(|((from, to), _)| from != to)
            .filter_map(|(&(from, to), edge)| {
                let production = edge.sites.iter().find(|site| !site.test);
                Some((
                    (paths[from], paths[to]),
                    Dependency {
                        first: edge.sites.first()?.site,
                        first_production: production.map(|site| site.site),
                    },
                ))
            })
            .collect();
        let side = ScopedSide::new(manifest);
        let losses = Losses::new(snapshot, manifest, &side);
        unplaced += losses.undecided.values().sum::<u128>();
        Self {
            name,
            files,
            dependencies,
            unplaced,
            ambiguous,
            side,
            losses,
        }
    }

    fn scope(&self, path: &str) -> Option<ScopeIdentity<'a>> {
        self.side.owner(self.files.get(path)?.scope.as_deref())
    }

    /// Whether this snapshot could have missed `path`, a file of `other`, or facts of it.
    pub(super) fn may_miss(&self, other: &Self, path: &str) -> bool {
        // A file that this snapshot read belongs to a scope of its own, whatever `other` calls it.
        let known = self.files.contains_key(path);
        let scope = if known { self } else { other }.scope(path);
        self.losses.everything
            || self.losses.files.contains(path)
            || scope.is_none_or(|scope| {
                !self.losses.covered.contains(&scope)
                    || !known && self.losses.dropped.contains(&scope)
            })
    }

    /// References without an owner and imports without a module. Neither gives a dependency.
    pub(super) fn unlinked(&self) -> u128 {
        let Losses {
            unowned,
            unresolved,
            ..
        } = &self.losses;
        unowned.values().chain(unresolved.values()).sum()
    }

    /// Why a dependency of `path` that `other` lists may be here among the references that the
    /// snapshot could not link.
    pub(super) fn unlinked_in(&self, other: &Self, path: &str) -> Option<&'static str> {
        if self.losses.unresolved.contains_key(path) {
            Some("has an import without a module here")
        } else if self.losses.undecided.contains_key(path) {
            Some("has a reference to a name of several scopes here")
        } else if self.losses.unowned(path) > other.losses.unowned(path) {
            // An equal number is no proof of the opposite, but holding it back would hold back
            // everything where imports never have an owner, as in Go.
            Some("has more references without an owner here")
        } else {
            None
        }
    }

    /// Whether this snapshot may lack a test mark in `path` that `other` could give.
    pub(super) fn withheld_marks(&self, other: &Self, path: &str) -> bool {
        let gaps = |graph: &Self| graph.losses.marks.get(path).cloned().unwrap_or_default();
        let theirs = gaps(other);
        gaps(self)
            .iter()
            .any(|(gap, count)| theirs.get(gap).is_none_or(|other| count > other))
    }

    /// Whether a reference in `from` has several definitions, one of them in `to`.
    pub(super) fn is_ambiguous(&self, from: &'a str, to: &'a str) -> bool {
        self.ambiguous.contains(&(from, to))
    }

    /// Whether `from` may use `to` outside tests as well, in a reference that this snapshot
    /// could not link.
    pub(super) fn may_miss_production(&self, from: &'a str, to: &'a str) -> bool {
        let test = |path| self.files.get(path).is_some_and(|file| file.test.is_some());
        !test(from)
            && !test(to)
            && (self.may_miss(self, from)
                || self.may_miss(self, to)
                || self.is_ambiguous(from, to)
                || self.losses.unowned(from) > 0
                || self.losses.unresolved.contains_key(from)
                || self.losses.undecided.contains_key(from))
    }
}

fn manifest(snapshot: &ReadSnapshot) -> &Manifest {
    snapshot
        .manifest
        .as_ref()
        .expect("a compared snapshot has a manifest")
}

/// Whether both snapshots could mark tests alike in the files that both of them read.
pub(super) fn tests_comparable(old: &ReadSnapshot, new: &ReadSnapshot) -> bool {
    let [old, new] = [old, new].map(|snapshot| -> BTreeMap<_, _> {
        let manifest = manifest(snapshot);
        let side = ScopedSide::new(manifest);
        let layers: BTreeMap<_, _> = manifest
            .scopes
            .iter()
            .map(|scope| {
                let layers = [scope.layers.syntax, scope.layers.build];
                (
                    ScopeIdentity::from(scope),
                    layers.map(|layer| layer == LayerState::Present),
                )
            })
            .collect();
        snapshot
            .files
            .iter()
            .filter_map(|(_, file)| {
                let scope = side.owner(file.scope.as_deref())?;
                Some((file.path.as_str(), *layers.get(&scope)?))
            })
            .collect()
    });
    old.iter()
        .all(|(path, layers)| new.get(path).is_none_or(|other| other == layers))
}
