//! File I/O for snapshot bundles and independently declared source sets.
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use gosanja_schema::bundle::{
    self, Archive, BUNDLE_DESCRIPTOR, BUNDLE_NAME, END_LEN, Entry, GRAPH_NAMES, MAX_BUNDLE,
    MAX_DESCRIPTOR, MAX_GRAPH, MAX_TABLE, SOURCES_DESCRIPTOR, SOURCES_NAME,
};
use gosanja_schema::snapshot::{FORMAT, FileRow};
use sha2::{Digest, Sha256};

use crate::graph::{hex, is_valid_path};
use crate::publish::{self, PublishError};
use crate::validate::{self, ReadSnapshot};
use crate::write::{FsSource, SnapshotFiles};

/// A snapshot directory or an open bundle. Graph readers do not load original source.
#[derive(Debug)]
pub struct Input(Storage);

#[derive(Debug)]
enum Storage {
    Directory(PathBuf),
    Bundle { file: File, archive: Archive },
}

fn invalid(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

impl Input {
    /// Identifies a local snapshot and admits a bundle's container metadata.
    ///
    /// # Errors
    ///
    /// Returns file-opening errors, unsupported bundle profiles and malformed ZIP metadata.
    pub fn open(path: &Path) -> io::Result<Self> {
        if !path.metadata().is_ok_and(|metadata| metadata.is_file()) {
            return Ok(Self(Storage::Directory(path.to_owned())));
        }
        let mut file = File::open(path)?;
        let length = file.metadata()?.len();
        if !(u64::from(END_LEN)..=u64::from(MAX_BUNDLE)).contains(&length) {
            return Err(invalid(format!("{}: invalid bundle size", path.display())));
        }
        let tail = range(&mut file, length - u64::from(END_LEN), END_LEN)?;
        let directory = bundle::read_end(length, &tail).map_err(invalid)?;
        let central = range(&mut file, u64::from(directory.offset), directory.size)?;
        let archive = directory.read(&central).map_err(invalid)?;
        let mut input = Self(Storage::Bundle { file, archive });
        input.read_member(BUNDLE_NAME, u64::from(MAX_DESCRIPTOR))?;
        Ok(input)
    }

    /// Reads the manifest alone so callers can check the graph version first.
    pub fn read_manifest(&mut self) -> SnapshotFiles {
        SnapshotFiles::from_manifest(|name| self.read_member(name, u64::MAX))
    }

    /// Loads the graph tables after manifest admission.
    pub fn read_tables(&mut self, files: &mut SnapshotFiles) {
        files.read_tables_from(|name| self.read_member(name, u64::MAX));
    }

    fn read_member(&mut self, name: &str, limit: u64) -> io::Result<Vec<u8>> {
        match &mut self.0 {
            Storage::Directory(dir) if limit == u64::MAX => fs::read(dir.join(name)),
            Storage::Directory(dir) => regular_bytes(&dir.join(name), limit),
            Storage::Bundle { file, archive } => {
                let entry = archive.get(name).ok_or(io::ErrorKind::NotFound)?;
                if u64::from(entry.size()) > limit {
                    return Err(invalid(format!("{name}: ZIP member exceeds {limit} bytes")));
                }
                let offset = u64::from(entry.offset());
                let header = range(file, offset, entry.header_size())?;
                entry.check_header(&header).map_err(invalid)?;
                let bytes = range(file, offset + u64::from(entry.header_size()), entry.size())?;
                entry.check_body(&bytes).map_err(invalid)?;
                Ok(bytes)
            }
        }
    }

    fn names(&self, strict: bool) -> io::Result<BTreeSet<String>> {
        match &self.0 {
            Storage::Bundle { archive, .. } => Ok(archive
                .entries()
                .iter()
                .map(|entry| entry.name().to_owned())
                .collect()),
            Storage::Directory(dir) => {
                let mut names = BTreeSet::new();
                let mut graph = 0;
                for entry in fs::read_dir(dir)? {
                    let entry = entry?;
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let is_graph = GRAPH_NAMES.contains(&name.as_str());
                    let known = is_graph || name == SOURCES_NAME || bundle::is_source_name(&name);
                    if strict && (!known || !entry.file_type()?.is_file()) {
                        return Err(invalid(format!(
                            "{}: unexpected nonmember or nonregular file",
                            entry.path().display()
                        )));
                    }
                    if strict && is_graph {
                        let size = entry.metadata()?.len();
                        graph += size;
                        if size > u64::from(MAX_TABLE) || graph > MAX_GRAPH {
                            return Err(invalid(format!("{name}: graph exceeds ZIP byte limits")));
                        }
                    }
                    if known {
                        names.insert(name);
                    }
                }
                Ok(names)
            }
        }
    }

    fn sources(
        &mut self,
        names: &BTreeSet<String>,
        rows: &[(usize, FileRow)],
    ) -> io::Result<Option<SourceSet>> {
        let actual: BTreeSet<_> = names
            .iter()
            .filter(|name| bundle::is_source_name(name))
            .cloned()
            .collect();
        if !names.contains(SOURCES_NAME) {
            return if actual.is_empty() {
                Ok(None)
            } else {
                Err(invalid("source members require sources.json"))
            };
        }
        let descriptor = self.read_member(SOURCES_NAME, u64::from(MAX_DESCRIPTOR))?;
        bundle::check_sources_descriptor(&descriptor).map_err(invalid)?;
        let members = bundle::source_members(rows.iter().map(|(_, row)| row)).map_err(invalid)?;
        if let Some(name) = actual.iter().find(|name| !members.contains_key(*name)) {
            return Err(invalid(format!("{name}: orphaned source member")));
        }
        for (name, size) in &members {
            if !actual.contains(name) {
                return Err(invalid(format!("{name}: missing declared source member")));
            }
            let actual_size = match &self.0 {
                Storage::Directory(dir) => regular_size(&dir.join(name))?,
                Storage::Bundle { archive, .. } => {
                    u64::from(archive.get(name).expect("known member").size())
                }
            };
            if actual_size != *size {
                return Err(invalid(format!("{name}: declared source size mismatch")));
            }
        }
        Ok(Some(SourceSet {
            descriptor,
            members,
        }))
    }

    fn read_source(&mut self, name: &str, size: u64) -> io::Result<Vec<u8>> {
        let bytes = self.read_member(name, size)?;
        check_source(name, size, &bytes)?;
        Ok(bytes)
    }

    /// Checks source membership and exact payload bytes independently of a project root.
    ///
    /// # Errors
    ///
    /// Returns I/O errors, incomplete source sets and invalid source sizes or digests.
    pub fn verify_sources(&mut self, rows: &[(usize, FileRow)]) -> io::Result<()> {
        let names = self.names(false)?;
        if let Some(sources) = self.sources(&names, rows)? {
            for (name, size) in sources.members {
                self.read_source(&name, size)?;
            }
        }
        Ok(())
    }
}

#[derive(Debug)]
struct SourceSet {
    descriptor: Vec<u8>,
    members: BTreeMap<String, u64>,
}

fn range(file: &mut File, offset: u64, size: u32) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = vec![0; size as usize];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn regular_size(path: &Path) -> io::Result<u64> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() {
        return Err(invalid(format!(
            "{}: expected a regular file",
            path.display()
        )));
    }
    Ok(metadata.len())
}

fn regular_bytes(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    if regular_size(path)? > limit {
        return Err(invalid(format!("{} exceeds {limit} bytes", path.display())));
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(invalid(format!("{} exceeds {limit} bytes", path.display())));
    }
    Ok(bytes)
}

fn check_source(name: &str, size: u64, bytes: &[u8]) -> io::Result<()> {
    if bytes.len() as u64 != size {
        return Err(invalid(format!("{name}: indexed source size mismatch")));
    }
    if name.strip_prefix("source-") != Some(hex(&Sha256::digest(bytes)).as_str()) {
        return Err(invalid(format!("{name}: indexed source SHA-256 mismatch")));
    }
    Ok(())
}

/// Stages the exact source bytes named by the already indexed rows.
///
/// # Errors
///
/// An unavailable, changed, outside-root or oversized source fails the entire capture.
pub fn capture_sources(dir: &Path, root: &FsSource, rows: &[FileRow]) -> io::Result<()> {
    bundle::source_members(rows).map_err(invalid)?;
    let mut written = BTreeSet::new();
    for row in rows {
        let mut capture = || {
            if !is_valid_path(&row.path) {
                return Err(invalid("invalid indexed source path"));
            }
            let name = bundle::source_name(&row.sha256).map_err(invalid)?;
            let bytes = root.read_for_capture(&row.path, row.bytes)?;
            check_source(&name, row.bytes, &bytes)?;
            if written.insert(name.clone()) {
                fs::write(dir.join(name), bytes)?;
            }
            Ok(())
        };
        capture().map_err(|error: io::Error| invalid(format!("{}: {error}", row.path)))?;
    }
    fs::write(dir.join(SOURCES_NAME), SOURCES_DESCRIPTOR)
}

fn checked(
    input: &mut Input,
    bounded: bool,
) -> Result<(SnapshotFiles, ReadSnapshot), PublishError> {
    let mut remaining = MAX_GRAPH;
    let mut read = |name| {
        let limit = if bounded {
            remaining.min(u64::from(MAX_TABLE))
        } else {
            u64::MAX
        };
        let bytes = input.read_member(name, limit)?;
        if bounded {
            remaining -= bytes.len() as u64;
        }
        Ok(bytes)
    };
    let mut files = SnapshotFiles::from_manifest(&mut read);
    validate::check_version(&files).map_err(|error| PublishError::Refused(error.to_string()))?;
    files.read_tables_from(read);
    let snapshot = validate::read_checked(&files, None)
        .map_err(|error| PublishError::Refused(error.to_string()))?;
    if let Some(diagnostic) = snapshot.diagnostics.first() {
        return Err(invalid(diagnostic.to_string()).into());
    }
    Ok((files, snapshot))
}

/// Validates and writes a canonical archive from a complete directory.
/// The caller owns the private destination file and its publication.
///
/// # Errors
///
/// Refuses unsupported graphs and returns malformed input and I/O errors.
pub fn write_archive(
    dir: &Path,
    output: &mut File,
    without_sources: bool,
) -> Result<(), PublishError> {
    let mut input = Input(Storage::Directory(dir.to_owned()));
    let names = input.names(true)?;
    let (files, snapshot) = checked(&mut input, true)?;
    let sources = input.sources(&names, &snapshot.files)?;
    let mut entries = Vec::new();
    let graph: BTreeMap<_, _> = files.named().into_iter().collect();
    let mut names = names;
    names.insert(BUNDLE_NAME.to_owned());
    for name in names {
        let owned;
        let bytes = if name == BUNDLE_NAME {
            BUNDLE_DESCRIPTOR
        } else if let Some(bytes) = graph.get(name.as_str()) {
            bytes.ok_or_else(|| invalid(format!("{name}: missing graph member")))?
        } else if without_sources {
            continue;
        } else {
            let sources = sources
                .as_ref()
                .ok_or_else(|| invalid("missing source set"))?;
            if name == SOURCES_NAME {
                &sources.descriptor
            } else {
                owned = input.read_source(
                    &name,
                    *sources
                        .members
                        .get(&name)
                        .ok_or_else(|| invalid(format!("{name}: missing source member")))?,
                )?;
                &owned
            }
        };
        let offset = u32::try_from(output.stream_position()?).map_err(invalid)?;
        let size = u32::try_from(bytes.len()).map_err(invalid)?;
        let entry = Entry::new(&name, offset, size, bundle::crc32(bytes)).map_err(invalid)?;
        output.write_all(&entry.local_header())?;
        output.write_all(bytes)?;
        entries.push(entry);
    }
    let archive = Archive::new(entries).map_err(invalid)?;
    output.write_all(&archive.trailer())?;
    Ok(())
}

/// Restores every snapshot graph and source file byte for byte.
///
/// # Errors
///
/// Refuses unsupported input and unsafe publication and reports format and I/O errors.
pub fn unpack(source: &Path, out: &Path) -> Result<(), PublishError> {
    let mut input = Input::open(source)?;
    if !matches!(input.0, Storage::Bundle { .. }) {
        return Err(PublishError::Refused("unpack needs a bundle file".into()));
    }
    let (files, snapshot) = checked(&mut input, false)?;
    let names = input.names(false)?;
    let sources = input.sources(&names, &snapshot.files)?;
    publish::publish_guarded(&[source], FORMAT, out, |stage| {
        for (name, body) in files.named() {
            fs::write(
                stage.join(name),
                body.ok_or_else(|| invalid(format!("{name}: missing graph member")))?,
            )?;
        }
        if let Some(sources) = sources {
            for (name, size) in sources.members {
                let bytes = input.read_source(&name, size)?;
                fs::write(stage.join(name), bytes)?;
            }
            fs::write(stage.join(SOURCES_NAME), sources.descriptor)?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::file_row;

    #[test]
    fn a_changed_path_with_identical_size_cannot_hide_behind_a_duplicate_digest() {
        let root = tempfile::tempdir().unwrap();
        let stage = tempfile::tempdir().unwrap();
        let first = b"same";
        fs::write(root.path().join("a"), first).unwrap();
        fs::write(root.path().join("b"), b"diff").unwrap();
        let rows = [file_row("a", None, first), file_row("b", None, first)];
        let source = FsSource::new(root.path()).unwrap();
        let error = capture_sources(stage.path(), &source, &rows).unwrap_err();
        assert!(error.to_string().contains("b:"));
        assert!(error.to_string().contains("SHA-256 mismatch"));
        assert!(!stage.path().join(SOURCES_NAME).exists());
    }
}
