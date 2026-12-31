//! Which files under the analysed root are the project's own.
//!
//! The project's packages are the workspace members and what they reach through dependencies
//! declared by `path`. Any other path package of the build was put there by Cargo in place of
//! a package from a registry or a git repository, through `[patch]`, `[replace]` or a `paths`
//! override, and stands for it wherever it lies: its files are a dependency's.

use crate::path::canonical;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The analysed root and, for each package of the build, whether it stands in for a registry
/// package.
#[derive(Debug)]
pub struct Ownership {
    root: PathBuf,
    packages: Vec<(PathBuf, bool)>,
    own: Vec<PathBuf>,
}

impl Ownership {
    /// `root` must be resolved; `metadata` is `cargo metadata`'s output with dependencies.
    #[must_use]
    pub fn new(root: &Path, metadata: &Value) -> Self {
        let dir = |package: &Value| {
            Some(resolve(
                Path::new(package["manifest_path"].as_str()?).parent()?,
            ))
        };
        let packages: Vec<(PathBuf, &Value)> = list(&metadata["packages"])
            .iter()
            .filter_map(|package| Some((dir(package)?, package)))
            .collect();
        let members = list(&metadata["workspace_members"]);
        let mut own: Vec<&PathBuf> = Vec::new();
        let mut pending: Vec<&(PathBuf, &Value)> = packages
            .iter()
            .filter(|(_, package)| members.contains(&package["id"]))
            .collect();
        while let Some((dir, package)) = pending.pop() {
            if own.contains(&dir) {
                continue;
            }
            own.push(dir);
            for declared in list(&package["dependencies"])
                .iter()
                .filter_map(|dependency| dependency["path"].as_str().map(resolve))
            {
                pending.extend(packages.iter().filter(|(dir, _)| *dir == declared));
            }
        }
        let own: Vec<PathBuf> = own.into_iter().cloned().collect();
        let packages = packages
            .iter()
            .map(|(dir, package)| {
                (
                    dir.clone(),
                    package["source"].is_null() && !own.contains(dir),
                )
            })
            .collect();
        Self {
            root: root.to_owned(),
            packages,
            own,
        }
    }

    /// The directories of the project's own packages, which can lie outside the root.
    pub fn own_packages(&self) -> impl Iterator<Item = &Path> {
        self.own.iter().map(PathBuf::as_path)
    }

    /// The analysed root.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Whether `path`, an absolute path, is a file of the project: it lies under the root, and
    /// the nearest package directory around the file it names is not a stand-in's.
    #[must_use]
    pub fn owns(&self, path: &Path) -> bool {
        path.starts_with(&self.root) && !self.in_stand_in(&resolve(path))
    }

    /// Whether `relative`, a path from the root, names a file of a stand-in package.
    #[must_use]
    pub fn stands_in(&self, relative: &Path) -> bool {
        canonical(self.root.join(relative)).is_ok_and(|path| self.in_stand_in(&path))
    }

    fn in_stand_in(&self, path: &Path) -> bool {
        self.packages
            .iter()
            .filter(|(dir, _)| path.starts_with(dir))
            .max_by_key(|(dir, _)| dir.components().count())
            .is_some_and(|(_, stands_in)| *stands_in)
    }
}

/// The elements of `value`, none when it is no array.
fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// `path` with links resolved, or as it stands when it cannot be.
fn resolve(path: impl AsRef<Path>) -> PathBuf {
    let path = path.as_ref();
    canonical(path).unwrap_or_else(|_| path.to_owned())
}

#[cfg(test)]
mod tests;
