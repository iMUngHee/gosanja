//! The one reader through which the text of the indexed tree reaches the core.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

/// Where a source path leads once links are resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Location {
    /// Inside the root; the file may still be missing.
    Inside,
    /// Outside the root; the file must not be opened.
    Outside,
}

/// The one way the text of the indexed tree reaches the core.
pub trait SourceReader {
    /// Decides where `path`, relative to the root, leads, without reading the file.
    fn locate(&self, path: &str) -> Location;

    /// Reads the bytes of `path`, relative to the root. Called only after [`Self::locate`]
    /// returned [`Location::Inside`].
    ///
    /// # Errors
    ///
    /// Returns the I/O error when the file is missing or unreadable.
    fn read(&self, path: &str) -> io::Result<Vec<u8>>;
}

/// Reads sources from a directory on disk.
#[derive(Debug, Clone)]
pub struct FsSource {
    root: PathBuf,
}

impl FsSource {
    /// Reads sources below `root`.
    ///
    /// # Errors
    ///
    /// Returns the I/O error when `root` cannot be resolved.
    pub fn new(root: &Path) -> io::Result<Self> {
        Ok(Self {
            root: root.canonicalize()?,
        })
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    fn resolve(&self, path: &str) -> io::Result<PathBuf> {
        let resolved = self.root.join(path).canonicalize()?;
        if !resolved.starts_with(&self.root) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the path resolves outside the root",
            ));
        }
        Ok(resolved)
    }

    pub(crate) fn read_for_capture(&self, path: &str, expected: u64) -> io::Result<Vec<u8>> {
        let resolved = self.resolve(path)?;
        if !fs::metadata(&resolved)?.is_file() {
            return Err(io::Error::other("the source is not a regular file"));
        }
        let mut bytes = Vec::new();
        fs::File::open(resolved)?
            .take(expected + 1)
            .read_to_end(&mut bytes)?;
        Ok(bytes)
    }
}

impl SourceReader for FsSource {
    /// Resolves the longest existing prefix of the path, links included, and checks that it
    /// stays below the root. A missing file below the root is inside; reading it then fails.
    fn locate(&self, path: &str) -> Location {
        let mut candidate = self.root.join(path);
        loop {
            if let Ok(resolved) = candidate.canonicalize() {
                return if resolved.starts_with(&self.root) {
                    Location::Inside
                } else {
                    Location::Outside
                };
            }
            // Some prefix resolves before the loop runs out: the root itself, which `new`
            // resolved, or for a path that leaves it, the file-system root.
            if !candidate.pop() {
                return Location::Outside;
            }
        }
    }

    /// Opens the resolved path, and only after checking that it is below the root, so the file
    /// read is the one that was checked. The tree is assumed not to change during a run.
    fn read(&self, path: &str) -> io::Result<Vec<u8>> {
        fs::read(self.resolve(path)?)
    }
}
