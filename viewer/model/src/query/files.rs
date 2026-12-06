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
                    FileScope::Recorded(self.manifest.scopes[index].identity())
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

    /// Finds the immediate indexed entry file under the directory's selection and visibility.
    ///
    /// # Errors
    /// Rejects unknown scope or target selectors.
    pub fn representative_file_in_directory(
        &self,
        directory: &str,
        selection: FileSelection<'_>,
        visibility: &crate::TestVisibility<'_>,
    ) -> Result<Option<&str>, QueryError> {
        let scopes = self.file_selection_scopes(selection)?;
        let prefix = if directory.is_empty() || directory == "." {
            String::new()
        } else {
            format!("{directory}/")
        };
        let start = self
            .order
            .files
            .partition_point(|&id| self.tables.files[id].path.as_str() < prefix.as_str());
        Ok(self.order.files[start..]
            .iter()
            .map(|&id| &self.tables.files[id])
            .take_while(|row| row.path.starts_with(&prefix))
            .filter(|row| {
                !row.path[prefix.len()..].contains('/')
                    && self.matches_file_selection(row, selection, &scopes)
                    && visibility.includes_position(&row.path, None)
            })
            .filter_map(|row| {
                let path = row.path.as_str();
                Some((Self::entry_file_rank(path)?, path))
            })
            .min()
            .map(|(_, path)| path))
    }

    pub(crate) fn entry_file_rank(path: &str) -> Option<(u8, u8, usize)> {
        let (directory, file) = path.rsplit_once('/').unwrap_or(("", path));
        let folder = directory.rsplit('/').next().unwrap_or("");
        let (stem, extension) = file.rsplit_once('.')?;
        let named = !folder.is_empty() && stem == folder;
        match extension {
            "rs" => {
                let name = match stem {
                    "mod" => 0,
                    "lib" => 1,
                    "main" => 2,
                    _ if named => 3,
                    _ => return None,
                };
                Some((0, name, 0))
            }
            "go" if stem == "main" => Some((1, 0, 0)),
            "go" if named => Some((1, 1, 0)),
            _ => {
                let name = match stem {
                    "index" => 0,
                    "main" => 1,
                    _ if named => 2,
                    _ => return None,
                };
                if let Some(extension) = ["ts", "tsx", "mts", "cts"]
                    .iter()
                    .position(|&entry| entry == extension)
                {
                    Some((2, name, extension))
                } else {
                    let extension = ["js", "jsx", "mjs", "cjs"]
                        .iter()
                        .position(|&entry| entry == extension)?;
                    Some((3, name, extension))
                }
            }
        }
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
        let observed = !children.is_empty();
        if selection.target.is_none() {
            for scope in self.unavailable_scopes() {
                if scope.path != "."
                    && scope.path != directory
                    && self
                        .scope_index(scope.scope)
                        .is_some_and(|id| scopes.contains(&id))
                    && let Some(tail) = relative_to(scope.path, directory)
                {
                    let segment = tail.split('/').next().unwrap_or_default();
                    let end = scope.path.len() - tail.len() + segment.len();
                    children
                        .entry(segment)
                        .or_insert(FileNode::Directory(&scope.path[..end]));
                }
            }
        }
        let coverage = self.file_coverage(selection, &scopes, Some(directory), observed);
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
            .filter(|row| self.matches_file_selection(row, selection, scopes))
            .collect()
    }

    fn matches_file_selection(
        &self,
        row: &FileRow,
        selection: FileSelection<'_>,
        scopes: &BTreeSet<usize>,
    ) -> bool {
        (!selection.hide_tests || row.test.is_none())
            && self.file_in_scopes(&row.path, selection, scopes)
            && selection
                .target
                .is_none_or(|target| includes_target(row, target))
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
