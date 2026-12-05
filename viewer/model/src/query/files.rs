use std::collections::{BTreeMap, BTreeSet};

use gosanja_schema::snapshot::{FileRow, Layer};

use super::{
    FileNode, FileScope, FileSelection, Page, PageRequest, QueryError, includes_target, page,
};
use crate::coverage::{Coverage, CoverageSlice, relative_to};
use crate::index::SnapshotModel;

impl SnapshotModel {
    /// Lists recorded source files, ordered by path.
    ///
    /// # Errors
    ///
    /// Rejects invalid page limits and unknown scope or target selectors.
    pub fn files(
        &self,
        selection: FileSelection<'_>,
        request: PageRequest,
    ) -> Result<Page<'_, &FileRow>, QueryError> {
        let scopes = self.file_selection_scopes(selection)?;
        let items = self.selected_files(selection, &scopes);
        let coverage = self.file_coverage(selection, &scopes, None, !items.is_empty());
        page(items, request, coverage)
    }

    /// Lists source files visible under both the file selection and the test evidence.
    ///
    /// # Errors
    ///
    /// Rejects invalid page limits and unknown scope or target selectors.
    pub fn visible_files(
        &self,
        selection: FileSelection<'_>,
        visibility: &crate::TestVisibility<'_>,
        request: PageRequest,
    ) -> Result<Page<'_, &FileRow>, QueryError> {
        let scopes = self.file_selection_scopes(selection)?;
        let mut items = self.selected_files(selection, &scopes);
        items.retain(|row| visibility.includes_position(&row.path, None));
        let coverage = self.file_coverage(selection, &scopes, None, !items.is_empty());
        page(items, request, coverage)
    }

    /// Finds the owning scope of an indexed or gap-only file, if a scope contains its path.
    #[must_use]
    pub fn scope_of_file(&self, path: &str) -> Option<FileScope<'_>> {
        (self.file_index(path).is_some()
            || self
                .tables
                .gaps
                .iter()
                .any(|gap| gap.file.as_deref() == Some(path)))
        .then(|| {
            self.file_scope(path)
                .map_or(FileScope::OutsideScopes, |index| {
                    FileScope::Recorded(&self.manifest.scopes[index].path)
                })
        })
    }

    /// Lists one directory's immediate files and subdirectories, including paths known only from gaps.
    ///
    /// # Errors
    ///
    /// Rejects invalid page limits and unknown scope or target selectors.
    pub fn file_children<'a>(
        &'a self,
        directory: &str,
        selection: FileSelection<'_>,
        request: PageRequest,
    ) -> Result<Page<'a, FileNode<'a>>, QueryError> {
        self.file_children_matching(directory, selection, |_| true, request)
    }

    /// Lists immediate paths after applying the shared test evidence.
    ///
    /// # Errors
    ///
    /// Rejects invalid page limits and unknown scope or target selectors.
    pub fn visible_file_children<'a>(
        &'a self,
        directory: &str,
        selection: FileSelection<'_>,
        visibility: &crate::TestVisibility<'_>,
        request: PageRequest,
    ) -> Result<Page<'a, FileNode<'a>>, QueryError> {
        self.file_children_matching(
            directory,
            selection,
            |path| visibility.includes_position(path, None),
            request,
        )
    }

    fn file_children_matching<'a>(
        &'a self,
        directory: &str,
        selection: FileSelection<'_>,
        includes: impl Fn(&str) -> bool,
        request: PageRequest,
    ) -> Result<Page<'a, FileNode<'a>>, QueryError> {
        let scopes = self.file_selection_scopes(selection)?;
        let mut children = BTreeMap::new();
        let mut add = |path: &'a str, node: FileNode<'a>| {
            if includes(path)
                && let Some(tail) = relative_to(path, directory)
            {
                if let Some((segment, _)) = tail.split_once('/') {
                    let end = path.len() - tail.len() + segment.len();
                    children
                        .entry(segment)
                        .or_insert(FileNode::Directory(&path[..end]));
                } else {
                    children.entry(tail).or_insert(node);
                }
            }
        };
        for file in self.selected_files(selection, &scopes) {
            add(&file.path, FileNode::File(file));
        }
        if selection.target.is_none() {
            for path in self
                .tables
                .gaps
                .iter()
                .filter_map(|gap| gap.file.as_deref())
            {
                if self.file_index(path).is_none() && self.file_in_scopes(path, selection, &scopes)
                {
                    add(path, FileNode::GapOnly(path));
                }
            }
        }
        let coverage =
            self.file_coverage(selection, &scopes, Some(directory), !children.is_empty());
        page(children.into_values().collect(), request, coverage)
    }

    fn selected_files(
        &self,
        selection: FileSelection<'_>,
        scopes: &BTreeSet<usize>,
    ) -> Vec<&FileRow> {
        self.order
            .files
            .iter()
            .map(|&id| &self.tables.files[id])
            .filter(|row| {
                (!selection.hide_tests || row.test.is_none())
                    && self.file_in_scopes(&row.path, selection, scopes)
                    && selection
                        .target
                        .is_none_or(|target| includes_target(row, target))
            })
            .collect()
    }

    fn file_coverage(
        &self,
        selection: FileSelection<'_>,
        scopes: &BTreeSet<usize>,
        directory: Option<&str>,
        observed: bool,
    ) -> Coverage<'_> {
        let layers = if selection.target.is_some() {
            &[Layer::Base, Layer::Build][..]
        } else {
            &[Layer::Base]
        };
        self.coverage(
            scopes,
            layers,
            CoverageSlice {
                target: selection.target,
                directory,
                observed,
                test_layers: if selection.hide_tests {
                    &[Layer::Build]
                } else {
                    &[]
                },
                ..CoverageSlice::default()
            },
        )
    }
}
