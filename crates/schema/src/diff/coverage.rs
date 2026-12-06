//! Comparable owners and evidence losses in a scoped diff.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::position::{Range, Site};
use crate::snapshot::{
    CompositeRows, EntityRow, GapKind, GapRow, Layer, LayerState, Manifest, Rel, RelationRow,
    Scope, split_scoped_key,
};

/// The same request on either side, independent of local keys or executable versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ScopeIdentity<'a> {
    pub path: &'a str,
    pub adapter: Option<&'a str>,
}

impl<'a> From<&'a Scope> for ScopeIdentity<'a> {
    fn from(scope: &'a Scope) -> Self {
        Self {
            path: &scope.path,
            adapter: scope
                .requested_adapter
                .as_deref()
                .or_else(|| scope.adapter.as_ref().map(|adapter| adapter.name.as_str())),
        }
    }
}

/// Why an owner or a layer does not supply a comparable observation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Exclusion {
    ScopeMissing,
    BaseUnavailable,
    LayerUnavailable,
    BuildContextsDiffer,
    BaseEvidenceLost,
    SyntaxEvidenceLost,
    CallEvidenceLost,
    OutgoingEvidenceLost,
    UnresolvedModule,
}

/// Stable counts of source observations that limit a paired scope, in layer order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeDecision {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adapter: Option<String>,
    pub exclusions: BTreeMap<Layer, BTreeMap<Exclusion, u64>>,
}

#[derive(Debug, Default)]
struct Loss<'a> {
    all: bool,
    files: BTreeSet<&'a str>,
}

impl<'a> Loss<'a> {
    fn add(&mut self, file: Option<&'a str>) {
        if let Some(file) = file {
            self.files.insert(file);
        } else {
            self.all = true;
        }
    }

    fn contains(&self, file: &str) -> bool {
        self.all || self.files.contains(file)
    }
}

#[derive(Debug, Default)]
struct ScopeCoverage<'a> {
    bases: bool,
    syntax: bool,
    calls: bool,
    base_loss: Loss<'a>,
    syntax_loss: Loss<'a>,
    calls_loss: Loss<'a>,
    outgoing_loss: Loss<'a>,
    unresolved: BTreeMap<(&'a str, Range), [bool; 2]>,
    reasons: BTreeMap<Layer, BTreeMap<Exclusion, u64>>,
}

impl ScopeCoverage<'_> {
    fn exclude(&mut self, layer: Layer, reason: Exclusion, count: u64) {
        let count_for_reason = self
            .reasons
            .entry(layer)
            .or_default()
            .entry(reason)
            .or_default();
        *count_for_reason = count_for_reason.saturating_add(count);
    }
}

/// A snapshot paired against another by declared adapter scope and canonical file path.
#[derive(Debug)]
pub struct ScopedSide<'a> {
    // A direct SCIP invocation stays a separate producer, even beside an adapter under ".".
    legacy: Option<ScopeIdentity<'a>>,
    by_id: BTreeMap<&'a str, ScopeIdentity<'a>>,
}

impl<'a> ScopedSide<'a> {
    /// Resolves keyed and row ownership for one admitted snapshot.
    #[must_use]
    pub fn new(manifest: &'a Manifest) -> Self {
        Self {
            legacy: (!manifest.is_composite())
                .then(|| manifest.scopes.first().map(ScopeIdentity::from))
                .flatten(),
            by_id: manifest
                .scopes
                .iter()
                .filter_map(|scope| Some((scope.id.as_deref()?, ScopeIdentity::from(scope))))
                .collect(),
        }
    }

    /// Scope of a file or gap; a legacy graph uses its one manifest scope.
    #[must_use]
    pub fn owner(&self, id: Option<&str>) -> Option<ScopeIdentity<'a>> {
        self.legacy.or_else(|| self.by_id.get(id?).copied())
    }

    /// Scope of a keyed entity, external or target.
    #[must_use]
    pub fn key_owner(&self, key: &str) -> Option<ScopeIdentity<'a>> {
        self.owner(split_scoped_key(key).map(|(owner, _)| owner))
    }

    /// Local identity of an admitted key, in the producer's old representation.
    #[must_use]
    pub fn local_key<'k>(&self, key: &'k str) -> Option<&'k str> {
        if self.legacy.is_some() {
            Some(key)
        } else {
            split_scoped_key(key).map(|(_, local)| local)
        }
    }
}

/// Symmetric availability and loss facts derived from the two admitted inputs.
#[derive(Debug)]
pub struct CoverageProjection<'a> {
    pub old: ScopedSide<'a>,
    pub new: ScopedSide<'a>,
    by_scope: BTreeMap<ScopeIdentity<'a>, ScopeCoverage<'a>>,
}

impl<'a> CoverageProjection<'a> {
    /// Derives masks and counts from the snapshots, independent of supplied diff rows.
    #[must_use]
    pub fn new(old: &CompositeRows<'a>, new: &CompositeRows<'a>) -> Self {
        let old_side = ScopedSide::new(old.manifest);
        let new_side = ScopedSide::new(new.manifest);
        let mut pairs: BTreeMap<ScopeIdentity<'a>, (Option<&Scope>, Option<&Scope>)> =
            BTreeMap::new();
        for scope in &old.manifest.scopes {
            pairs.entry(scope.into()).or_default().0 = Some(scope);
        }
        for scope in &new.manifest.scopes {
            pairs.entry(scope.into()).or_default().1 = Some(scope);
        }
        let mut by_scope = pairs
            .into_iter()
            .map(|(id, (old, new))| (id, layer_agreement(old, new)))
            .collect::<BTreeMap<_, _>>();
        for (index, (rows, side)) in [(old, &old_side), (new, &new_side)].into_iter().enumerate() {
            for (_, gap) in rows.gaps.iter() {
                if let Some(coverage) = side
                    .owner(gap.scope.as_deref())
                    .and_then(|owner| by_scope.get_mut(&owner))
                {
                    apply_gap(coverage, gap, index);
                }
            }
        }
        if by_scope
            .values()
            .any(|coverage| !coverage.unresolved.is_empty())
        {
            let observed = [(old, &old_side), (new, &new_side)].map(|(rows, side)| {
                let mut sites = BTreeSet::new();
                for (_, relation) in rows.relations.iter().filter(|(_, row)| row.rel == Rel::Ref) {
                    if let Some(owner) = side.key_owner(&relation.from) {
                        sites.extend(
                            relation
                                .sites
                                .iter()
                                .flatten()
                                .map(|site| (owner, site.file(), site.range())),
                        );
                    }
                }
                sites
            });
            for (&owner, coverage) in &mut by_scope {
                for (&(file, range), origins) in &coverage.unresolved {
                    if origins.iter().enumerate().any(|(index, &unresolved)| {
                        unresolved && !observed[1 - index].contains(&(owner, file, range))
                    }) {
                        coverage.outgoing_loss.add(Some(file));
                    }
                }
            }
        }
        Self {
            old: old_side,
            new: new_side,
            by_scope,
        }
    }

    /// Canonical ordered coverage for the manifest, keeping graph row counts independent.
    #[must_use]
    pub fn decisions(&self) -> Vec<ScopeDecision> {
        self.by_scope
            .iter()
            .map(|(id, coverage)| ScopeDecision {
                path: id.path.to_owned(),
                adapter: id.adapter.map(str::to_owned),
                exclusions: coverage.reasons.clone(),
            })
            .collect()
    }

    /// Whether a keyed observation can use the requested layer for all its recorded files.
    #[must_use]
    pub fn layer(
        &self,
        owner: ScopeIdentity<'_>,
        layer: Layer,
        files: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> bool {
        self.by_scope.get(&owner).is_some_and(|coverage| {
            let basis = match layer {
                Layer::Base => coverage.bases,
                Layer::Syntax => coverage.syntax && !coverage.syntax_loss.all,
                Layer::Calls => coverage.calls && !coverage.calls_loss.all,
                _ => false,
            };
            basis
                && !coverage.base_loss.all
                && files.into_iter().all(|file| {
                    let file = file.as_ref();
                    !coverage.base_loss.contains(file)
                        && match layer {
                            Layer::Syntax => !coverage.syntax_loss.contains(file),
                            Layer::Calls => !coverage.calls_loss.contains(file),
                            _ => true,
                        }
                })
        })
    }

    /// Whether the entity's own declaration sites remain observable before mask propagation.
    #[must_use]
    pub fn entity(&self, side: &ScopedSide<'_>, entity: &EntityRow, layer: Layer) -> bool {
        side.key_owner(&entity.key)
            .is_some_and(|owner| self.layer(owner, layer, declaration_files(entity)))
    }

    /// Whether a definition has a recorded loss of outgoing evidence to carry to its partner.
    #[must_use]
    pub fn outgoing(&self, side: &ScopedSide<'_>, entity: &EntityRow) -> bool {
        side.key_owner(&entity.key)
            .and_then(|id| self.by_scope.get(&id))
            .is_some_and(|coverage| {
                coverage.outgoing_loss.all
                    || declaration_files(entity).any(|file| coverage.outgoing_loss.contains(file))
            })
    }

    pub(super) fn unlocalised_outgoing(
        &self,
        owner: ScopeIdentity<'_>,
        localised: impl Fn(&str) -> bool,
    ) -> bool {
        self.by_scope.get(&owner).is_some_and(|coverage| {
            coverage.outgoing_loss.all
                || coverage
                    .outgoing_loss
                    .files
                    .iter()
                    .any(|file| !localised(file))
        })
    }

    pub(super) fn has_file_loss(&self, owner: ScopeIdentity<'_>) -> bool {
        self.by_scope
            .get(&owner)
            .is_some_and(|coverage| !coverage.base_loss.files.is_empty())
    }

    /// Checks the original evidence sites before reducing a relation to its diff identity.
    #[must_use]
    pub fn relation(&self, side: &ScopedSide<'_>, row: &RelationRow) -> bool {
        let Some(owner) = side.key_owner(&row.from) else {
            return false;
        };
        let sites = row.sites.iter().flatten().map(Site::file);
        let observations = row
            .evidence
            .iter()
            .flatten()
            .filter_map(|site| site.file.as_deref());
        if !self.layer(
            owner,
            Layer::Base,
            sites.clone().chain(observations.clone()),
        ) {
            return false;
        }
        let usable = match row.rel {
            Rel::Call => self.layer(owner, Layer::Calls, observations),
            Rel::ImplSelfType | Rel::ImplTrait => self.layer(owner, Layer::Syntax, sites),
            Rel::Ref => {
                self.layer(owner, Layer::Syntax, sites.clone())
                    || self.by_scope.get(&owner).is_some_and(|coverage| {
                        !coverage.syntax_loss.all
                            && sites
                                .clone()
                                .all(|file| !coverage.syntax_loss.contains(file))
                    })
            }
            _ => true,
        };
        usable
            && self.by_scope.get(&owner).is_some_and(|coverage| {
                row.rel != Rel::Ref
                    || row.sites.iter().flatten().all(|site| {
                        !coverage.outgoing_loss.contains(site.file())
                            && !coverage
                                .unresolved
                                .contains_key(&(site.file(), site.range()))
                    })
            })
    }
}

/// File paths of all recorded declarations of an entity.
pub fn declaration_files(entity: &EntityRow) -> impl Iterator<Item = &str> {
    entity
        .def
        .iter()
        .map(|def| def.file.as_str())
        .chain(entity.decls.iter().flatten().map(|decl| decl.file.as_str()))
}

fn layer_agreement<'a>(old: Option<&Scope>, new: Option<&Scope>) -> ScopeCoverage<'a> {
    let mut coverage = ScopeCoverage::default();
    let (Some(old), Some(new)) = (old, new) else {
        coverage.exclude(Layer::Base, Exclusion::ScopeMissing, 1);
        return coverage;
    };
    let present = |a, b| a == LayerState::Present && b == LayerState::Present;
    coverage.bases = present(old.layers.base, new.layers.base);
    if !coverage.bases {
        coverage.exclude(Layer::Base, Exclusion::BaseUnavailable, 1);
        return coverage;
    }
    coverage.syntax = present(old.layers.syntax, new.layers.syntax);
    if !coverage.syntax {
        coverage.exclude(Layer::Syntax, Exclusion::LayerUnavailable, 1);
    }
    let calls = present(old.layers.calls, new.layers.calls);
    coverage.calls = calls && old.builds == new.builds;
    if !coverage.calls {
        let reason = if calls {
            Exclusion::BuildContextsDiffer
        } else {
            Exclusion::LayerUnavailable
        };
        coverage.exclude(Layer::Calls, reason, 1);
    }
    if old.layers.build == LayerState::Present || new.layers.build == LayerState::Present {
        coverage.exclude(Layer::Build, Exclusion::LayerUnavailable, 1);
    }
    coverage
}

fn apply_gap<'a>(coverage: &mut ScopeCoverage<'a>, gap: &'a GapRow, side: usize) {
    let file = gap
        .file
        .as_deref()
        .or_else(|| gap.anchor.as_ref().map(|anchor| anchor.file.as_str()));
    let layer = gap.layer.unwrap_or(Layer::Base);
    let loss = match (layer, gap.gap) {
        (Layer::Base, GapKind::UnattributedReferences | GapKind::OverlappingBodies) => {
            coverage.outgoing_loss.add(file);
            Exclusion::OutgoingEvidenceLost
        }
        (Layer::Base, GapKind::UnresolvedModule) => {
            if let (Some(file), Some(range)) = (file, gap.range) {
                coverage.unresolved.entry((file, range)).or_default()[side] = true;
            } else {
                coverage.outgoing_loss.add(file);
            }
            Exclusion::UnresolvedModule
        }
        (
            Layer::Base,
            GapKind::SkippedFile
            | GapKind::SourceUnavailable
            | GapKind::UndecodableDocument
            | GapKind::DocumentOutsideRoot
            | GapKind::PositionOutOfRange
            | GapKind::UnknownValue,
        ) => {
            coverage.base_loss.add(file);
            Exclusion::BaseEvidenceLost
        }
        (
            Layer::Syntax,
            GapKind::SkippedFile
            | GapKind::PositionOutOfRange
            | GapKind::UnknownFile
            | GapKind::Unanchored
            | GapKind::UnknownValue,
        ) => {
            coverage.syntax_loss.add(file);
            Exclusion::SyntaxEvidenceLost
        }
        (
            Layer::Calls,
            GapKind::SkippedFile
            | GapKind::PositionOutOfRange
            | GapKind::Unanchored
            | GapKind::UnknownBuildContext
            | GapKind::UnknownValue,
        ) => {
            coverage.calls_loss.add(file);
            Exclusion::CallEvidenceLost
        }
        _ => return,
    };
    coverage.exclude(layer, loss, gap.count.unwrap_or(1));
}
