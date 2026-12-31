//! File I/O for snapshot bundles and independently declared source sets.
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use gosanja_schema::bundle::{
    self, Archive, ArchiveProfile, BUNDLE_NAME, END_LEN, Entry, GRAPH_NAMES, MAX_BUNDLE,
    MAX_DESCRIPTOR, MAX_GRAPH, MAX_STRUCTURE_POLICY, MAX_STRUCTURE_REPORT, MAX_TABLE,
    SOURCES_DESCRIPTOR, SOURCES_NAME, STRUCTURE_NAME, STRUCTURE_NAMES, STRUCTURE_POLICY_NAME,
    STRUCTURE_REPORT_NAME, SnapshotBundleProfile,
};
use gosanja_schema::snapshot::{FORMAT, FileRow};
use sha2::{Digest, Sha256};

use crate::graph::{hex, is_valid_path};
use crate::publish::{self, PublishError};
use crate::source::FsSource;
use crate::validate::{self, ReadSnapshot, SymbolIndex};
use crate::write::SnapshotFiles;

mod comparison;
mod structure;

pub use comparison::{
    ComparisonFile, VerifiedComparison, open_comparison, pack_comparison, write_comparison,
};

pub use structure::{StructureAttachment, StructureLayout, policy_id};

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

/// An admitted snapshot directory, snapshot ZIP, or comparison ZIP.
#[derive(Debug)]
pub enum Opened {
    Snapshot(Input),
    Comparison(ComparisonFile),
}

/// A single-snapshot entry point was given a comparison or unsupported comparison revision.
#[derive(Debug)]
pub struct SnapshotInputRefused(String);

impl std::fmt::Display for SnapshotInputRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SnapshotInputRefused {}

impl SnapshotInputRefused {
    /// Whether a single-snapshot entry point refused the archive profile.
    #[must_use]
    pub fn matches(error: &io::Error) -> bool {
        matches!(error.get_ref(), Some(cause) if cause.is::<Self>())
    }
}

/// Identifies a directory or verifies a ZIP's layout and declaration.
///
/// # Errors
///
/// Returns file-opening and malformed or unsupported archive errors.
pub fn admit(path: &Path) -> Result<Opened, PublishError> {
    if !path.metadata().is_ok_and(|metadata| metadata.is_file()) {
        return Ok(Opened::Snapshot(Input(Storage::Directory(path.to_owned()))));
    }
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    if !(u64::from(END_LEN)..=u64::from(MAX_BUNDLE)).contains(&length) {
        return Err(invalid(format!("{}: invalid bundle size", path.display())).into());
    }
    let tail = range(&mut file, length - u64::from(END_LEN), END_LEN)?;
    let directory = bundle::read_end(length, &tail).map_err(invalid)?;
    let central = range(&mut file, u64::from(directory.offset), directory.size)?;
    match directory.read_any(&central).map_err(invalid)? {
        ArchiveProfile::Snapshot(archive) => {
            let mut input = Input(Storage::Bundle { file, archive });
            let descriptor = input.read_member(BUNDLE_NAME, u64::from(MAX_DESCRIPTOR))?;
            let profile = SnapshotBundleProfile::read(&descriptor).map_err(invalid)?;
            let manifest = input.read_member("manifest.json", u64::from(MAX_TABLE))?;
            profile.check_manifest(&manifest).map_err(invalid)?;
            match input.read_member(STRUCTURE_NAME, u64::from(MAX_DESCRIPTOR)) {
                Ok(bytes) => profile.check_structure(&bytes).map_err(invalid)?,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
            Ok(Opened::Snapshot(input))
        }
        ArchiveProfile::Comparison(archive) => {
            ComparisonFile::admit(path.to_owned(), file, archive)
                .map(Opened::Comparison)
                .map_err(|error| {
                    if error
                        .get_ref()
                        .and_then(|cause| cause.downcast_ref::<bundle::Invalid>())
                        .is_some_and(bundle::Invalid::is_unsupported_comparison)
                    {
                        PublishError::Refused(error.to_string())
                    } else {
                        error.into()
                    }
                })
        }
    }
}

impl Input {
    /// Identifies a local snapshot and admits a bundle's container metadata.
    ///
    /// # Errors
    ///
    /// Returns file-opening errors, unsupported bundle profiles and malformed ZIP metadata.
    pub fn open(path: &Path) -> io::Result<Self> {
        match admit(path) {
            Ok(Opened::Snapshot(input)) => Ok(input),
            Ok(Opened::Comparison(_)) => Err(invalid(SnapshotInputRefused(
                "a comparison bundle cannot be used as a single snapshot".into(),
            ))),
            Err(PublishError::Refused(reason)) => Err(invalid(SnapshotInputRefused(reason))),
            Err(PublishError::Io(error)) => Err(error),
        }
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
                read_entry(file, entry, limit)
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
                    let known = is_graph
                        || name == SOURCES_NAME
                        || STRUCTURE_NAMES.contains(&name.as_str())
                        || bundle::is_source_name(&name);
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

    /// Whether any of the three names reserved for the structure attachment are present.
    ///
    /// # Errors
    ///
    /// Reports failures to read directory entries.
    pub fn has_structure_members(&self) -> io::Result<bool> {
        let names = self.names(false)?;
        Ok(STRUCTURE_NAMES.iter().any(|name| names.contains(*name)))
    }

    /// Reports which reserved structure members are present.
    ///
    /// # Errors
    ///
    /// Rejects a partial attachment other than a bare policy in a directory.
    pub fn structure_layout(&self) -> io::Result<StructureLayout> {
        StructureLayout::from_names(&self.names(false)?)
    }

    fn read_structure(&mut self, files: &SnapshotFiles) -> io::Result<StructureAttachment> {
        read_structure(files, |name, limit| self.read_member(name, limit))
    }

    /// Reads the exact UTF-8 policy from an attachment verified against this graph.
    ///
    /// # Errors
    ///
    /// Rejects missing, partial, unreadable or mismatched attachments. A bare policy
    /// in a directory is not bound to the graph and cannot be used here.
    pub fn attached_policy(&mut self, files: &SnapshotFiles) -> io::Result<String> {
        if self.structure_layout()? != StructureLayout::Attached {
            return Err(invalid("no attached structure policy and report"));
        }
        String::from_utf8(self.read_structure(files)?.policy).map_err(invalid)
    }

    /// Checks the attachment, if present, against the supplied graph bytes.
    ///
    /// # Errors
    ///
    /// Returns errors for incomplete or invalid attachments and unreadable members.
    pub fn verify_structure(&mut self, files: &SnapshotFiles) -> io::Result<()> {
        if self.structure_layout()? == StructureLayout::Attached {
            self.read_structure(files)?;
        }
        Ok(())
    }

    /// Loads and validates a graph within the archive writer's byte limits.
    ///
    /// # Errors
    ///
    /// Refuses unsupported graphs and returns malformed input and I/O errors.
    pub fn read_export_graph(&mut self) -> Result<(SnapshotFiles, ReadSnapshot), PublishError> {
        checked(self, true)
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
        let sources = SourceSet::new(descriptor, rows)?;
        let members = &sources.members;
        if let Some(name) = actual.iter().find(|name| !members.contains_key(*name)) {
            return Err(invalid(format!("{name}: orphaned source member")));
        }
        for (name, size) in members {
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
        Ok(Some(sources))
    }

    fn read_source(&mut self, name: &str, size: u64) -> io::Result<Vec<u8>> {
        let bytes = self.read_member(name, size)?;
        check_source(name, size, &bytes)?;
        Ok(bytes)
    }

    /// Reads the stored text of each file in `rows`, by path, or nothing if this snapshot was
    /// written without sources.
    ///
    /// # Errors
    ///
    /// Returns I/O errors, incomplete source sets and invalid source sizes or digests.
    pub fn read_sources(
        &mut self,
        rows: &[(usize, FileRow)],
    ) -> io::Result<Option<BTreeMap<String, Vec<u8>>>> {
        let names = self.names(false)?;
        if self.sources(&names, rows)?.is_none() {
            return Ok(None);
        }
        rows.iter()
            .map(|(_, row)| {
                let name = bundle::source_name(&row.sha256).map_err(invalid)?;
                let bytes = self.read_source(&name, row.bytes)?;
                Ok((row.path.clone(), bytes))
            })
            .collect::<io::Result<_>>()
            .map(Some)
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

impl SourceSet {
    fn new(descriptor: Vec<u8>, rows: &[(usize, FileRow)]) -> io::Result<Self> {
        bundle::check_sources_descriptor(&descriptor).map_err(invalid)?;
        let members = bundle::source_members(rows.iter().map(|(_, row)| row)).map_err(invalid)?;
        Ok(Self {
            descriptor,
            members,
        })
    }
}

fn read_structure(
    files: &SnapshotFiles,
    mut read: impl FnMut(&str, u64) -> io::Result<Vec<u8>>,
) -> io::Result<StructureAttachment> {
    let descriptor = read(STRUCTURE_NAME, u64::from(MAX_DESCRIPTOR))?;
    structure::graph_profile(files)?
        .check_structure(&descriptor)
        .map_err(invalid)?;
    let mut payload = |name, limit| {
        read(name, u64::from(limit)).map_err(|error| {
            invalid(format!("{name}: {error}; use --without-structure-report to omit structure members when exporting"))
        })
    };
    let policy = payload(STRUCTURE_POLICY_NAME, MAX_STRUCTURE_POLICY)?;
    let report = payload(STRUCTURE_REPORT_NAME, MAX_STRUCTURE_REPORT)?;
    let attachment = StructureAttachment::new(files, policy, report)?;
    if !attachment.is_declared_by(&descriptor) {
        return Err(invalid(
            "structure descriptor does not match the report's format-version",
        ));
    }
    Ok(attachment)
}

fn read_entry(file: &mut File, entry: &Entry, limit: u64) -> io::Result<Vec<u8>> {
    if u64::from(entry.size()) > limit {
        return Err(invalid(format!(
            "{}: ZIP member exceeds {limit} bytes",
            entry.name()
        )));
    }
    let offset = u64::from(entry.offset());
    let header = range(file, offset, entry.header_size())?;
    entry.check_header(&header).map_err(invalid)?;
    let bytes = range(file, offset + u64::from(entry.header_size()), entry.size())?;
    entry.check_body(&bytes).map_err(invalid)?;
    Ok(bytes)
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
    let (files, snapshot, _) =
        checked_graph(bounded, |name, limit| input.read_member(name, limit))?;
    Ok((files, snapshot))
}

fn checked_graph(
    bounded: bool,
    mut read_member: impl FnMut(&str, u64) -> io::Result<Vec<u8>>,
) -> Result<(SnapshotFiles, ReadSnapshot, SymbolIndex), PublishError> {
    let mut remaining = MAX_GRAPH;
    let mut read = |name| {
        let limit = if bounded {
            remaining.min(u64::from(MAX_TABLE))
        } else {
            u64::MAX
        };
        let bytes = read_member(name, limit)?;
        if bounded {
            remaining -= bytes.len() as u64;
        }
        Ok(bytes)
    };
    let mut files = SnapshotFiles::from_manifest(&mut read);
    validate::check_version(&files).map_err(|error| PublishError::Refused(error.to_string()))?;
    files.read_tables_from(read);
    let snapshot = validate::read(&files, gosanja_schema::snapshot::COMPOSITE_SCHEMA_VERSION)
        .map_err(|error| PublishError::Refused(error.to_string()))?;
    let (snapshot, symbols) = validate::checked(snapshot, &files, None);
    if let Some(diagnostic) = snapshot.diagnostics.first() {
        return Err(invalid(diagnostic.to_string()).into());
    }
    Ok((files, snapshot, symbols))
}

/// How a canonical archive obtains its optional structure attachment.
#[derive(Debug)]
pub enum StructureExport<'a> {
    /// Use the existing attachment if the input carries one.
    Preserve,
    /// Skip all reserved structure members.
    Omit,
    /// Use an attachment evaluated by the caller from the given layout.
    Attach {
        /// The report and policy to carry.
        attachment: &'a StructureAttachment,
        /// The original layout, absent or a bare policy.
        expected: StructureLayout,
    },
}

/// Selects the optional members of a canonical archive.
#[derive(Debug)]
pub struct ArchiveOptions<'a> {
    /// Omit the source set independently of the report.
    pub without_sources: bool,
    /// Preserve, generate or omit the structure attachment.
    pub structure: StructureExport<'a>,
}

/// Validates and writes a canonical archive, preserving any complete attachment.
///
/// # Errors
///
/// Refuses unsupported graphs and returns malformed input and I/O errors.
pub fn write_archive(
    dir: &Path,
    output: &mut File,
    without_sources: bool,
) -> Result<(), PublishError> {
    write_archive_with_options(
        dir,
        output,
        &ArchiveOptions {
            without_sources,
            structure: StructureExport::Preserve,
        },
    )
}

/// Validates and writes a canonical archive using a private destination file.
///
/// # Errors
///
/// Refuses unsupported graphs and returns malformed input and I/O errors.
pub fn write_archive_with_options(
    dir: &Path,
    output: &mut File,
    options: &ArchiveOptions<'_>,
) -> Result<(), PublishError> {
    let mut input = Input(Storage::Directory(dir.to_owned()));
    let names = input.names(true)?;
    let (files, snapshot) = input.read_export_graph()?;
    let profile = structure::graph_profile(&files)?;
    let sources = input.sources(&names, &snapshot.files)?;
    let stored;
    let attachment = match options.structure {
        StructureExport::Omit => None,
        StructureExport::Preserve => match StructureLayout::from_names(&names)? {
            StructureLayout::Absent => None,
            StructureLayout::BarePolicy => {
                return Err(
                    invalid("bare gosanja.toml requires an evaluated report when packing").into(),
                );
            }
            StructureLayout::Attached => {
                stored = input.read_structure(&files)?;
                Some(&stored)
            }
        },
        StructureExport::Attach {
            attachment,
            expected,
        } => {
            let actual = StructureLayout::from_names(&names)?;
            if actual != expected || actual == StructureLayout::Attached {
                return Err(
                    invalid("structure attachment input members changed before export").into(),
                );
            }
            attachment.check_graph(&files)?;
            Some(attachment)
        }
    };
    let mut entries = Vec::new();
    let graph: BTreeMap<_, _> = files.named().into_iter().collect();
    let mut names = names;
    for name in STRUCTURE_NAMES {
        if attachment.is_some() {
            names.insert(name.to_owned());
        } else {
            names.remove(name);
        }
    }
    names.insert(BUNDLE_NAME.to_owned());
    for name in names {
        let owned;
        let bytes = if name == BUNDLE_NAME {
            profile.descriptor()
        } else if let Some(bytes) = graph.get(name.as_str()) {
            bytes.ok_or_else(|| invalid(format!("{name}: missing graph member")))?
        } else if let Some(bytes) = attachment.and_then(|attachment| attachment.member(&name)) {
            bytes
        } else if options.without_sources {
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

/// Restores each snapshot graph, source and structure member byte for byte.
///
/// # Errors
///
/// Refuses unsupported input and unsafe publication and reports format and I/O errors.
pub fn unpack(source: &Path, out: &Path) -> Result<(), PublishError> {
    let mut input = match admit(source)? {
        Opened::Comparison(comparison) => return comparison.unpack(out),
        Opened::Snapshot(input) if matches!(input.0, Storage::Bundle { .. }) => input,
        Opened::Snapshot(_) => {
            return Err(PublishError::Refused("unpack needs a bundle file".into()));
        }
    };
    let (files, snapshot) = checked(&mut input, false)?;
    let names = input.names(false)?;
    let sources = input.sources(&names, &snapshot.files)?;
    let attachment = (StructureLayout::from_names(&names)? == StructureLayout::Attached)
        .then(|| input.read_structure(&files))
        .transpose()?;
    publish::publish_guarded(&[source], FORMAT, out, |stage| {
        for (name, body) in files.named() {
            fs::write(
                stage.join(name),
                body.ok_or_else(|| invalid(format!("{name}: missing graph member")))?,
            )?;
        }
        if let Some(attachment) = attachment {
            attachment.write(stage)?;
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
    fn archive_rechecks_the_graph_after_a_report_is_evaluated() {
        let scratch = tempfile::tempdir().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/snapshot-structure-report/example.gj");
        let dir = scratch.path().join("snapshot");
        unpack(&fixture, &dir).unwrap();
        let files = SnapshotFiles::read(&dir);
        let attachment = StructureAttachment::new(
            &files,
            fs::read(dir.join(STRUCTURE_POLICY_NAME)).unwrap(),
            fs::read(dir.join(STRUCTURE_REPORT_NAME)).unwrap(),
        )
        .unwrap();
        for name in STRUCTURE_NAMES {
            fs::remove_file(dir.join(name)).unwrap();
        }
        let mut manifest = files.manifest.unwrap();
        manifest.push(b' ');
        fs::write(dir.join("manifest.json"), manifest).unwrap();

        let destination = scratch.path().join("stale.gj");
        let error = publish::publish_bundle(&[&dir], &destination, |_, output| {
            write_archive_with_options(
                &dir,
                output,
                &ArchiveOptions {
                    without_sources: false,
                    structure: StructureExport::Attach {
                        attachment: &attachment,
                        expected: StructureLayout::Absent,
                    },
                },
            )
        })
        .unwrap_err();
        assert!(error.to_string().contains("snapshot-id does not match"));
        assert!(!destination.exists());
    }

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

    #[test]
    fn stored_sources_are_read_by_path_from_a_directory_and_a_bundle() {
        let scratch = tempfile::tempdir().unwrap();
        let bundle = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/snapshot-structure-report/example.gj");
        let directory = scratch.path().join("snapshot");
        unpack(&bundle, &directory).unwrap();
        let rows = |files: &SnapshotFiles| {
            let checked = crate::validate::read_checked(files, None).unwrap();
            checked.files
        };
        for path in [&bundle, &directory] {
            let mut input = Input::open(path).unwrap();
            let mut files = input.read_manifest();
            input.read_tables(&mut files);
            let rows = rows(&files);
            let sources = input.read_sources(&rows).unwrap().expect("sources");
            assert_eq!(sources.len(), rows.len());
            for (_, row) in &rows {
                assert_eq!(sources[&row.path].len() as u64, row.bytes);
            }
        }

        for entry in fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap();
            if name.starts_with("source") {
                fs::remove_file(&path).unwrap();
            }
        }
        let mut input = Input::open(&directory).unwrap();
        let rows = rows(&SnapshotFiles::read(&directory));
        assert_eq!(input.read_sources(&rows).unwrap(), None);
    }
}
