use std::collections::{BTreeMap, BTreeSet};

use gosanja_schema::snapshot::{GapKind, GapRow, Layer, LayerState, Layers};

use crate::index::SnapshotModel;

/// What a result can say about facts in the requested slice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverageStatus {
    /// None of the required layers contributed evidence.
    Unavailable,
    /// Some evidence is present, but a layer or a gap limits the result.
    Partial,
    /// The requested layers contributed and no known limit applies to the slice.
    Recorded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerEvidence<'a> {
    pub scope: &'a str,
    pub layer: Layer,
    pub state: LayerState,
}

/// A declared producer that supplied no base rows for its scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnavailableScope<'a> {
    pub scope: &'a str,
    pub path: &'a str,
    pub adapter: &'a str,
    pub reason: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverageIssue<'a> {
    /// A recorded limitation for this slice. An absent scope means attribution is uncertain.
    Gap {
        row: &'a GapRow,
        scope: Option<&'a str>,
    },
    /// A diagnostic with unspecified impact on the query.
    Advisory(&'a GapRow),
    /// The selected scope lacks a layer used to classify test code.
    TestEvidenceUnavailable {
        scope: &'a str,
        layer: Layer,
        state: LayerState,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Coverage<'a> {
    pub status: CoverageStatus,
    pub layers: Vec<LayerEvidence<'a>>,
    pub issues: Vec<CoverageIssue<'a>>,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct CoverageSlice<'a> {
    pub file: Option<&'a str>,
    pub directory: Option<&'a str>,
    pub entity: Option<usize>,
    pub target: Option<&'a str>,
    pub test_layers: &'a [Layer],
    pub observed: bool,
}

impl SnapshotModel {
    /// The explicit unavailable scopes, in manifest order.
    #[must_use]
    pub fn unavailable_scopes(&self) -> Vec<UnavailableScope<'_>> {
        if !self.manifest.is_composite() {
            return Vec::new();
        }
        let reasons: BTreeMap<_, _> = self
            .tables
            .gaps
            .iter()
            .filter(|gap| gap.gap == GapKind::ScopeUnavailable)
            .filter_map(|gap| Some((gap.scope.as_deref()?, gap.code.as_deref()?)))
            .collect();
        self.manifest
            .scopes
            .iter()
            .filter_map(|scope| {
                let id = scope.id.as_deref()?;
                Some(UnavailableScope {
                    scope: id,
                    path: &scope.path,
                    adapter: scope.requested_adapter.as_deref()?,
                    reason: reasons.get(id).copied()?,
                })
            })
            .collect()
    }

    /// The producer recorded for a file in the composite profile.
    #[must_use]
    pub fn file_adapter(&self, path: &str) -> Option<&str> {
        self.manifest.is_composite().then_some(())?;
        let scope = self.scope_index(self.file_row(path)?.scope.as_deref()?)?;
        self.manifest.scopes[scope].requested_adapter.as_deref()
    }
    pub(crate) fn all_scopes(&self) -> BTreeSet<usize> {
        (0..self.manifest.scopes.len()).collect()
    }

    pub(crate) fn coverage(
        &self,
        scopes: &BTreeSet<usize>,
        layers: &[Layer],
        slice: CoverageSlice<'_>,
    ) -> Coverage<'_> {
        let mut evidence = Vec::new();
        let mut issues = Vec::new();
        let mut incomplete = false;
        for &index in &self.order.scopes {
            if !scopes.contains(&index) {
                continue;
            }
            let scope = &self.manifest.scopes[index];
            evidence.extend(layers.iter().map(|&layer| LayerEvidence {
                scope: scope.identity(),
                layer,
                state: layer_state(scope.layers, layer),
            }));
            for &layer in slice.test_layers {
                let state = layer_state(scope.layers, layer);
                if state != LayerState::Present {
                    issues.push(CoverageIssue::TestEvidenceUnavailable {
                        scope: scope.identity(),
                        layer,
                        state,
                    });
                    incomplete = true;
                }
            }
        }
        for gap in &self.tables.gaps {
            if !concerns(gap, layers) || !self.gap_matches_slice(gap, &slice) {
                continue;
            }
            let gap_scopes = self.gap_scopes(gap);
            if scopes.is_empty() || (!gap_scopes.is_empty() && gap_scopes.is_disjoint(scopes)) {
                continue;
            }
            if matches!(gap.gap, GapKind::LayerDiagnostic | GapKind::SymbolCollision) {
                issues.push(CoverageIssue::Advisory(gap));
            } else {
                incomplete = true;
                if gap_scopes.is_empty() {
                    issues.push(CoverageIssue::Gap {
                        row: gap,
                        scope: None,
                    });
                } else {
                    for scope in gap_scopes.intersection(scopes) {
                        issues.push(CoverageIssue::Gap {
                            row: gap,
                            scope: Some(self.manifest.scopes[*scope].identity()),
                        });
                    }
                }
            }
        }
        let present = evidence
            .iter()
            .any(|entry| entry.state == LayerState::Present);
        incomplete |= evidence
            .iter()
            .any(|entry| entry.state != LayerState::Present);
        let status = if layers.is_empty() {
            CoverageStatus::Recorded
        } else if !present && !slice.observed {
            CoverageStatus::Unavailable
        } else if incomplete || !present {
            CoverageStatus::Partial
        } else {
            CoverageStatus::Recorded
        };
        Coverage {
            status,
            layers: evidence,
            issues,
        }
    }

    pub(crate) fn gap_scopes(&self, gap: &GapRow) -> BTreeSet<usize> {
        let explicit = gap
            .scope
            .as_deref()
            .and_then(|scope| self.scope_index(scope))
            .or_else(|| {
                let target = self.target_index(gap.target.as_deref()?)?;
                self.scope_index(&self.tables.targets[target].scope)
            });
        if let Some(scope) = explicit {
            return BTreeSet::from([scope]);
        }
        if let Some(scope) = gap.file.as_deref().and_then(|file| self.file_scope(file)) {
            return BTreeSet::from([scope]);
        }
        let mut scopes = BTreeSet::new();
        for entity in gap
            .keys
            .iter()
            .flatten()
            .filter_map(|key| self.entity_index(key))
        {
            let entity_scopes = self.entity_scopes(entity);
            if entity_scopes.is_empty() {
                return BTreeSet::new();
            }
            scopes.extend(entity_scopes);
        }
        scopes
    }

    fn gap_matches_slice(&self, gap: &GapRow, slice: &CoverageSlice<'_>) -> bool {
        if let Some(path) = gap_file(gap) {
            if slice.file.is_some_and(|file| file != path)
                || slice
                    .directory
                    .is_some_and(|dir| relative_to(path, dir).is_none())
            {
                return false;
            }
            if let Some(definition) = slice
                .entity
                .and_then(|id| self.tables.entities[id].def.as_ref())
                && definition.file != path
            {
                return false;
            }
        }
        if let (Some(selected), Some(actual)) = (slice.target, gap.target.as_deref())
            && selected != actual
        {
            return false;
        }
        if let (Some(entity), Some(keys)) = (slice.entity, &gap.keys) {
            let row = &self.tables.entities[entity];
            return keys
                .iter()
                .any(|key| *key == row.key || row.member_of.as_ref() == Some(key));
        }
        true
    }
}

pub(crate) fn gap_file(gap: &GapRow) -> Option<&str> {
    gap.file.as_deref().or_else(|| match gap.gap {
        GapKind::UnresolvedRoot => gap.anchor.as_ref().map(|anchor| anchor.file.as_str()),
        _ => None,
    })
}

pub(crate) fn relative_to<'a>(path: &'a str, dir: &str) -> Option<&'a str> {
    if dir.is_empty() || dir == "." {
        Some(path)
    } else {
        path.strip_prefix(dir)?.strip_prefix('/')
    }
}

pub(crate) fn layer_state(layers: Layers, layer: Layer) -> LayerState {
    match layer {
        Layer::Base => layers.base,
        Layer::Syntax => layers.syntax,
        Layer::Calls => layers.calls,
        Layer::Build => layers.build,
        Layer::Unknown => LayerState::Unknown,
    }
}

fn concerns(gap: &GapRow, layers: &[Layer]) -> bool {
    if let Some(layer) = gap.layer {
        return layers.contains(&layer);
    }
    match gap.gap {
        GapKind::OpenCall | GapKind::OpaqueRegion => {
            layers.contains(&Layer::Syntax) || layers.contains(&Layer::Calls)
        }
        GapKind::UnresolvedRoot | GapKind::UnknownFile => layers.contains(&Layer::Build),
        _ => layers.contains(&Layer::Base),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use gosanja_schema::contract::Anchor;

    use super::*;
    use crate::{Limits, SnapshotBuilder, Table};

    fn model() -> SnapshotModel {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/go-flow/expected");
        let mut manifest: gosanja_schema::snapshot::Manifest =
            serde_json::from_slice(&fs::read(fixture.join("manifest.json")).unwrap()).unwrap();
        manifest.scopes[0].layers.calls = LayerState::Absent;
        let mut nested = manifest.scopes[0].clone();
        nested.path = "nested".into();
        manifest.scopes.push(nested);
        let mut builder =
            SnapshotBuilder::begin(&serde_json::to_vec(&manifest).unwrap(), Limits::default())
                .unwrap();
        for table in Table::ALL {
            builder
                .read_table(table, &fs::read(fixture.join(table.file_name())).unwrap())
                .unwrap();
        }
        let mut result = builder.finish().unwrap();
        result.tables.gaps.clear();
        result
    }

    #[test]
    fn layer_state_and_a_positive_observation_have_independent_meaning() {
        let mut snapshot = model();
        for (layers, observed, status) in [
            (&[Layer::Base][..], false, CoverageStatus::Recorded),
            (
                &[Layer::Base, Layer::Calls][..],
                false,
                CoverageStatus::Partial,
            ),
            (&[Layer::Calls][..], false, CoverageStatus::Unavailable),
            (&[Layer::Calls][..], true, CoverageStatus::Partial),
            (&[][..], false, CoverageStatus::Recorded),
        ] {
            let evidence = snapshot.coverage(
                &BTreeSet::from([0]),
                layers,
                CoverageSlice {
                    observed,
                    ..CoverageSlice::default()
                },
            );
            assert_eq!(evidence.status, status, "{layers:?}, {observed}");
        }
        snapshot.manifest.scopes[0].layers.build = LayerState::NotRequested;
        let evidence = snapshot.coverage(
            &BTreeSet::from([0]),
            &[Layer::Base],
            CoverageSlice {
                test_layers: &[Layer::Build],
                ..CoverageSlice::default()
            },
        );
        assert_eq!(evidence.status, CoverageStatus::Partial);
        assert_eq!(
            evidence.issues,
            [CoverageIssue::TestEvidenceUnavailable {
                scope: ".",
                layer: Layer::Build,
                state: LayerState::NotRequested
            }]
        );
        assert_eq!(
            snapshot
                .coverage(
                    &BTreeSet::new(),
                    &[Layer::Base],
                    CoverageSlice {
                        observed: true,
                        ..CoverageSlice::default()
                    }
                )
                .status,
            CoverageStatus::Partial
        );
    }

    #[test]
    fn gaps_affect_only_plausible_scopes_layers_and_slices() {
        let mut snapshot = model();
        let mut syntax_only = GapRow::new(GapKind::OpaqueRegion, "adapter:go/syntax");
        syntax_only.file = Some("flow.go".into());
        let mut scoped = GapRow::new(GapKind::SourceUnavailable, "scip:fixture");
        scoped.file = Some("nested/missing.go".into());
        let mut other_file = GapRow::new(GapKind::SourceUnavailable, "scip:fixture");
        other_file.file = Some("meter/meter.go".into());
        snapshot.tables.gaps = vec![syntax_only, scoped, other_file];
        let one = BTreeSet::from([0]);
        let coverage = snapshot.coverage(
            &one,
            &[Layer::Base],
            CoverageSlice {
                file: Some("flow.go"),
                ..CoverageSlice::default()
            },
        );
        assert_eq!(coverage.status, CoverageStatus::Recorded);
        assert_eq!(coverage.issues, []);
        let syntax = snapshot.coverage(
            &one,
            &[Layer::Syntax],
            CoverageSlice {
                file: Some("flow.go"),
                ..CoverageSlice::default()
            },
        );
        assert_eq!(syntax.status, CoverageStatus::Partial);
        assert!(
            matches!(syntax.issues.as_slice(), [CoverageIssue::Gap { row, scope: Some(".") }] if row.gap == GapKind::OpaqueRegion)
        );
        let root = snapshot.coverage(&one, &[Layer::Base], CoverageSlice::default());
        assert!(
            matches!(root.issues.as_slice(), [CoverageIssue::Gap { row, scope: Some(".") }] if row.file.as_deref() == Some("meter/meter.go"))
        );
        // A disjoint scoped gap has no issue row and cannot lower the status on its own.
        let other = snapshot.coverage(
            &BTreeSet::from([1]),
            &[Layer::Syntax],
            CoverageSlice::default(),
        );
        assert_eq!(other.status, CoverageStatus::Recorded);
        let empty = snapshot.coverage(&BTreeSet::new(), &[Layer::Base], CoverageSlice::default());
        assert_eq!(empty.issues, []);
        let unidentified = GapRow::new(GapKind::DocumentOutsideRoot, "scip:fixture");
        snapshot.tables.gaps = vec![unidentified];
        for scope in [0, 1] {
            let evidence = snapshot.coverage(
                &BTreeSet::from([scope]),
                &[Layer::Base],
                CoverageSlice::default(),
            );
            assert_eq!(evidence.status, CoverageStatus::Partial);
            assert!(matches!(
                evidence.issues.as_slice(),
                [CoverageIssue::Gap { scope: None, .. }]
            ));
        }
        assert_eq!(
            snapshot
                .coverage(&BTreeSet::new(), &[Layer::Base], CoverageSlice::default())
                .issues,
            []
        );
    }

    #[test]
    fn gap_anchor_target_and_group_are_matched_independently() {
        let mut snapshot = model();
        let id = snapshot
            .tables
            .entities
            .iter()
            .position(|row| row.name == "Box")
            .unwrap();
        let row = &mut snapshot.tables.entities[id];
        let identity = row.key.clone();
        row.member_of = Some("group".into());
        let mut gap = GapRow::new(GapKind::UnresolvedRoot, "adapter:go/build");
        gap.anchor = Some(Anchor {
            file: "meter/meter.go".into(),
            line: 0,
            col: Some(0),
            name: None,
        });
        gap.target = Some("target".into());
        for (file, directory, entity, target, expected) in [
            (Some("meter/meter.go"), None, Some(id), Some("target"), true),
            (Some("flow.go"), None, None, None, false),
            (None, Some("meter"), None, None, true),
            (None, Some("other"), None, None, false),
            (None, None, None, Some("other"), false),
        ] {
            assert_eq!(
                snapshot.gap_matches_slice(
                    &gap,
                    &CoverageSlice {
                        file,
                        directory,
                        entity,
                        target,
                        ..CoverageSlice::default()
                    }
                ),
                expected
            );
        }
        gap.file = Some("flow.go".into());
        assert!(!snapshot.gap_matches_slice(
            &gap,
            &CoverageSlice {
                entity: Some(id),
                ..CoverageSlice::default()
            }
        ));
        gap.file = Some("meter/meter.go".into());
        for (key, expected) in [
            (identity.as_str(), true),
            ("group", true),
            ("unrelated", false),
        ] {
            gap.keys = Some(vec![key.into()]);
            assert_eq!(
                snapshot.gap_matches_slice(
                    &gap,
                    &CoverageSlice {
                        entity: Some(id),
                        ..CoverageSlice::default()
                    }
                ),
                expected
            );
        }
        assert_eq!(relative_to("meter/meter.go", "."), Some("meter/meter.go"));
        assert_eq!(relative_to("meter/meter.go", "met"), None);
    }

    #[test]
    fn gaps_use_their_declared_layer_or_the_kind_specific_default() {
        for (kind, layer, expected) in [
            (GapKind::OpenCall, Layer::Syntax, true),
            (GapKind::OpaqueRegion, Layer::Calls, true),
            (GapKind::OpaqueRegion, Layer::Base, false),
            (GapKind::UnresolvedRoot, Layer::Build, true),
            (GapKind::UnknownFile, Layer::Base, false),
            (GapKind::SourceUnavailable, Layer::Base, true),
        ] {
            assert_eq!(concerns(&GapRow::new(kind, "fixture"), &[layer]), expected);
        }
        let mut gap = GapRow::new(GapKind::OpenCall, "fixture");
        gap.layer = Some(Layer::Base);
        assert!(!concerns(&gap, &[Layer::Calls]));
    }
}
