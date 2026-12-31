use std::collections::BTreeMap;
use std::fmt;

use gosanja_schema::snapshot::{EntityRow, FileRow, GapKind, GapRow};

use crate::{
    RelationId, RelationSite, SnapshotModel,
    snapshot_evidence::{SnapshotEvidence, TestView},
};

/// Applies the snapshot's test evidence to files, definitions and recorded sites.
pub struct TestVisibility<'a> {
    model: &'a SnapshotModel,
    evidence: Option<SnapshotEvidence<'a>>,
}

impl fmt::Debug for TestVisibility<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TestVisibility")
            .field("hide_tests", &self.hides_tests())
            .finish_non_exhaustive()
    }
}

impl TestVisibility<'_> {
    /// Whether the filter hides tests for this view.
    #[must_use]
    pub const fn hides_tests(&self) -> bool {
        self.evidence.is_some()
    }

    /// Whether this file or line stays visible. A missing location supplies no test evidence.
    #[must_use]
    pub fn includes_position(&self, path: &str, line: Option<u32>) -> bool {
        self.evidence
            .as_ref()
            .is_none_or(|evidence| !evidence.site_is_test(path, line))
    }

    /// Whether this recorded definition is visible.
    #[must_use]
    pub fn includes_entity(&self, key: &str) -> bool {
        self.evidence.as_ref().is_none_or(|evidence| {
            self.model
                .entity_index(key)
                .is_none_or(|id| evidence.entities[id].is_none())
        })
    }

    /// Whether a gap is visible at its recorded location or collision members.
    #[must_use]
    pub fn includes_gap(&self, gap: &GapRow) -> bool {
        if let Some(path) = gap.file.as_deref() {
            return self.includes_position(path, gap.range.map(|range| range.start().0));
        }
        if !self.hides_tests() || gap.gap != GapKind::SymbolCollision {
            return true;
        }
        if let Some(anchor) = &gap.anchor {
            return self.includes_position(&anchor.file, Some(anchor.line));
        }
        let mut has_definition = false;
        for key in gap.keys.iter().flatten() {
            let Some(id) = self.model.entity_index(key) else {
                return true;
            };
            let entity = &self.model.tables.entities[id];
            if entity.def.is_some() {
                has_definition = true;
                if self.includes_entity(key) {
                    return true;
                }
            } else if !entity.group {
                return true;
            }
        }
        !has_definition
    }

    /// Whether the relationship has production endpoints and some visible or
    /// unlocated evidence.
    #[must_use]
    pub fn includes_relation(&self, id: RelationId) -> bool {
        self.evidence.as_ref().is_none_or(|evidence| {
            let Some(relation) = self.model.relations.get(id.0) else {
                return false;
            };
            if evidence.relation_endpoints_are_test(relation) {
                return false;
            }
            let mut locations = relation
                .sites
                .iter()
                .flatten()
                .map(|site| (Some(site.file()), Some(site.range().start().0)))
                .chain(
                    relation
                        .evidence
                        .iter()
                        .flatten()
                        .map(|site| (site.file.as_deref(), site.line)),
                )
                .peekable();
            locations.peek().is_none()
                || locations
                    .any(|(path, line)| path.is_none_or(|path| self.includes_position(path, line)))
        })
    }

    /// Whether a source site is visible in this selection.
    #[must_use]
    pub fn includes_site(&self, site: RelationSite<'_>) -> bool {
        let (path, line, _, _) = site.position();
        path.is_none_or(|path| self.includes_position(path, line))
    }

    /// Counts visible relations, including site-less rows with production endpoints.
    #[must_use]
    pub fn relation_count(&self) -> usize {
        if !self.hides_tests() {
            return self.model.relations.len();
        }
        (0..self.model.relations.len())
            .filter(|&index| self.includes_relation(RelationId(index)))
            .count()
    }
}

/// Counts of recorded file, definition and gap rows for a path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StructureCounts {
    pub files: usize,
    pub definitions: usize,
    pub gaps: usize,
}

impl SnapshotModel {
    /// Returns the metadata recorded for an indexed file.
    #[must_use]
    pub fn file_row(&self, path: &str) -> Option<&FileRow> {
        self.file_index(path).map(|id| &self.tables.files[id])
    }
    /// Classifies test-only files and sites using the same evidence as a diff
    /// with no user-supplied path rules.
    #[must_use]
    pub fn test_visibility(&self, tests: TestView) -> TestVisibility<'_> {
        TestVisibility {
            model: self,
            evidence: (tests == TestView::HideTests).then(|| SnapshotEvidence::new(self, &[])),
        }
    }

    /// Counts visible gaps without a recorded file, which do not belong to a directory row.
    #[must_use]
    pub fn visible_unplaced_gap_count(&self, visibility: &TestVisibility<'_>) -> usize {
        self.tables
            .gaps
            .iter()
            .filter(|gap| gap.file.is_none() && visibility.includes_gap(gap))
            .count()
    }

    /// A file's recorded definitions, in model order. Declaration-only rows keep
    /// their own locations and do not count as definitions.
    pub fn definitions_in_file(&self, path: &str) -> impl Iterator<Item = &EntityRow> {
        self.file_index(path)
            .into_iter()
            .flat_map(|index| self.definitions_for_file(index))
    }

    /// Counts recorded rows for one file, including gap-only paths.
    #[must_use]
    pub fn file_structure(&self, path: &str) -> StructureCounts {
        let file = self.file_index(path);
        let gaps = file.map_or_else(
            || {
                self.tables
                    .gaps
                    .iter()
                    .filter(|row| row.file.as_deref() == Some(path))
                    .count()
            },
            |index| {
                self.files[index]
                    .gaps
                    .iter()
                    .filter(|&&gap| self.tables.gaps[gap].file.as_deref() == Some(path))
                    .count()
            },
        );
        StructureCounts {
            files: usize::from(file.is_some()),
            definitions: self.definitions_in_file(path).count(),
            gaps,
        }
    }

    /// Counts visible definitions and gaps for one file.
    #[must_use]
    pub fn visible_file_structure(
        &self,
        path: &str,
        visibility: &TestVisibility<'_>,
    ) -> StructureCounts {
        if !visibility.hides_tests() {
            return self.file_structure(path);
        }
        let file = self.file_index(path);
        let matching_gap =
            |gap: &GapRow| gap.file.as_deref() == Some(path) && visibility.includes_gap(gap);
        let gaps = file.map_or_else(
            || {
                self.tables
                    .gaps
                    .iter()
                    .filter(|gap| matching_gap(gap))
                    .count()
            },
            |file| {
                self.files[file]
                    .gaps
                    .iter()
                    .filter(|&&gap| matching_gap(&self.tables.gaps[gap]))
                    .count()
            },
        );
        StructureCounts {
            files: usize::from(file.is_some() && visibility.includes_position(path, None)),
            definitions: self
                .definitions_in_file(path)
                .filter(|row| visibility.includes_entity(&row.key))
                .count(),
            gaps,
        }
    }

    /// Counts visible rows for the directory and each direct child directory.
    /// If present, `paths` is the sorted set of files admitted by a target.
    #[must_use]
    pub fn visible_directory_counts(
        &self,
        directory: &str,
        visibility: &TestVisibility<'_>,
        paths: Option<&[&str]>,
    ) -> (StructureCounts, BTreeMap<&str, StructureCounts>) {
        let prefix = if directory.is_empty() {
            String::new()
        } else {
            format!("{directory}/")
        };
        let selected = |path: &str| paths.is_none_or(|paths| paths.binary_search(&path).is_ok());
        let mut counts = StructureCounts::default();
        let mut children = BTreeMap::<&str, StructureCounts>::new();
        let files = &self.order.files;
        let start = files.partition_point(|&id| self.tables.files[id].path < prefix);
        for &id in &files[start..] {
            let path = self.tables.files[id].path.as_str();
            let Some(relative) = path.strip_prefix(&prefix) else {
                break;
            };
            if selected(path) && visibility.includes_position(path, None) {
                let definitions = self
                    .definitions_for_file(id)
                    .filter(|row| visibility.includes_entity(&row.key))
                    .count();
                counts.files += 1;
                counts.definitions += definitions;
                if let Some((child, _)) = relative.split_once('/') {
                    let entry = children.entry(child).or_default();
                    entry.files += 1;
                    entry.definitions += definitions;
                }
            }
        }
        for gap in &self.tables.gaps {
            if !visibility.includes_gap(gap) {
                continue;
            }
            match gap.file.as_deref() {
                Some(path) if selected(path) => {
                    if let Some(relative) = path.strip_prefix(&prefix) {
                        counts.gaps += 1;
                        if let Some((child, _)) = relative.split_once('/') {
                            children.entry(child).or_default().gaps += 1;
                        }
                    }
                }
                None if directory.is_empty() && paths.is_none() => counts.gaps += 1,
                _ => {}
            }
        }
        (counts, children)
    }

    /// Counts recorded rows below a directory. The empty path means project root.
    #[must_use]
    pub fn directory_structure(&self, directory: &str) -> StructureCounts {
        let prefix = if directory.is_empty() {
            String::new()
        } else {
            format!("{directory}/")
        };
        let files = &self.order.files;
        let start = files.partition_point(|&index| self.tables.files[index].path < prefix);
        let mut counts = StructureCounts::default();
        for &index in &files[start..] {
            let path = &self.tables.files[index].path;
            if !path.starts_with(&prefix) {
                break;
            }
            counts.files += 1;
            counts.definitions += self.definitions_for_file(index).count();
        }
        counts.gaps = self
            .tables
            .gaps
            .iter()
            .filter(|row| {
                directory.is_empty()
                    || row
                        .file
                        .as_deref()
                        .is_some_and(|path| path.starts_with(&prefix))
            })
            .count();
        counts
    }

    fn definitions_for_file(&self, file: usize) -> impl Iterator<Item = &EntityRow> {
        let path = &self.tables.files[file].path;
        self.files[file]
            .entities
            .iter()
            .map(|&index| &self.tables.entities[index])
            .filter(move |row| row.def.as_ref().is_some_and(|def| def.file == *path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GapSelection, Limits, PageRequest, SnapshotBuilder, Table};

    fn fixture(name: &str) -> SnapshotModel {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(name)
            .join("expected");
        let bytes = |file| std::fs::read(folder.join(file)).unwrap();
        let mut builder =
            SnapshotBuilder::begin(&bytes("manifest.json"), Limits::default()).unwrap();
        for table in Table::ALL {
            builder
                .read_table(table, &bytes(table.file_name()))
                .unwrap();
        }
        builder.finish().unwrap()
    }

    #[test]
    fn test_visibility_agrees_across_search_gaps_and_directory_counts() {
        let model = fixture("ts-flow");
        let production = model.test_visibility(TestView::HideTests);
        let recorded = model.test_visibility(TestView::Include);
        let request = PageRequest {
            offset: 0,
            limit: 1,
        };
        let (test_matches, hidden_matches) = model
            .visible_search("loadShapes", &production, request)
            .unwrap();
        assert_eq!((test_matches.total, hidden_matches), (0, 1));
        assert!(!production.includes_position("src/imports.test.ts", None));
        let (gaps, excluded) = model
            .visible_gaps(GapSelection::default(), &production, request)
            .unwrap();
        let (visible_counts, _) = model.visible_directory_counts("", &production, None);
        let (recorded_counts, _) = model.visible_directory_counts("", &recorded, None);
        assert_eq!(visible_counts.gaps, gaps.total);
        assert_eq!(visible_counts.gaps + excluded, recorded_counts.gaps);
        assert!(excluded > 0);
        assert!(production.relation_count() < recorded.relation_count());
    }

    #[test]
    fn rust_fixture_counts_partition_by_directory_and_file() {
        let model = fixture("rust-basic");
        let counts = StructureCounts {
            files: 2,
            definitions: 9,
            gaps: 0,
        };
        assert_eq!(model.directory_structure(""), counts);
        assert_eq!(model.directory_structure("src"), counts);
        assert_eq!(model.directory_structure("sr"), StructureCounts::default());
        assert_eq!(
            model.directory_structure("src/views.rs"),
            StructureCounts::default()
        );
        assert_eq!(
            model.file_structure("src/views.rs"),
            StructureCounts {
                files: 1,
                definitions: 8,
                gaps: 0
            }
        );
        assert_eq!(model.definitions_in_file("src/views.rs").count(), 8);
        assert_eq!(
            model.file_structure("no-such-file"),
            StructureCounts::default()
        );
    }

    #[test]
    fn gaps_are_counted_where_they_were_recorded() {
        let model = fixture("go-flow");
        assert_eq!(
            model.directory_structure("meter"),
            StructureCounts {
                files: 1,
                definitions: 13,
                gaps: 0
            }
        );
        assert_eq!(
            model.directory_structure("ignored"),
            StructureCounts {
                files: 0,
                definitions: 0,
                gaps: 1
            }
        );
        assert_eq!(model.file_structure("flow.go").gaps, 4);
        assert_eq!(
            model.file_structure("ignored/ignored.go"),
            StructureCounts {
                files: 0,
                definitions: 0,
                gaps: 1
            }
        );
    }
}
