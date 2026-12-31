use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use gosanja_schema::bundle::{
    self, ComparisonArchive, ComparisonDescriptor, ComparisonSide, DIFF_NAMES, MAX_DESCRIPTOR,
    MAX_GRAPH, MAX_TABLE, SOURCES_NAME, STRUCTURE_NAME, feed_graph_member,
};
use gosanja_schema::diff::{Manifest, SCHEMA_VERSION, SCOPED_DIFF_VERSION};
use sha2::{Digest, Sha256};

use super::{
    Opened, SourceSet, StructureAttachment, check_source, checked_graph, invalid, read_entry,
    read_structure,
};
use crate::changes::{CompareError, compare_rows};
use crate::comparison::Comparison;
use crate::graph::hex;
use crate::publish::{self, PublishError};
use crate::schemas::{Schema, validator};
use crate::validate::{ReadSnapshot, SymbolIndex};
use crate::write::{SnapshotFiles, serialise_diff};

mod writing;
pub use writing::{pack_comparison, write_comparison};

type DiffFiles = Vec<(&'static str, Vec<u8>)>;

/// An admitted comparison file whose component payloads have yet to be checked.
#[derive(Debug)]
pub struct ComparisonFile {
    path: PathBuf,
    file: File,
    archive: ComparisonArchive,
    descriptor: ComparisonDescriptor,
}

/// A comparison checked against the exact pair of snapshots it carries.
#[derive(Debug)]
pub struct VerifiedComparison {
    bundle: ComparisonFile,
    old: SnapshotParts,
    new: SnapshotParts,
    diff: DiffFiles,
}

#[derive(Debug)]
struct SnapshotParts {
    files: SnapshotFiles,
    sources: Option<SourceSet>,
    structure: Option<StructureAttachment>,
}

struct CheckedSide {
    parts: SnapshotParts,
    snapshot: ReadSnapshot,
    symbols: SymbolIndex,
}

/// Admits and checks a comparison archive, including the derivation of its diff.
///
/// # Errors
///
/// Rejects other input kinds, malformed bundles, incompatible graphs and incorrect comparisons.
pub fn open_comparison(path: &Path) -> Result<VerifiedComparison, PublishError> {
    match super::admit(path)? {
        Opened::Comparison(bundle) => bundle.verify(),
        Opened::Snapshot(_) => Err(PublishError::Refused("expected a comparison bundle".into())),
    }
}

impl ComparisonFile {
    pub(super) fn admit(
        path: PathBuf,
        mut file: File,
        archive: ComparisonArchive,
    ) -> io::Result<Self> {
        let entry = archive
            .descriptor()
            .expect("admitted comparison descriptor");
        let bytes = read_entry(&mut file, entry, u64::from(MAX_DESCRIPTOR))?;
        let descriptor = ComparisonDescriptor::read(&bytes).map_err(invalid)?;
        Ok(Self {
            path,
            file,
            archive,
            descriptor,
        })
    }

    /// Verifies graph and diff identities, recomputes the diff, and checks every attachment.
    ///
    /// # Errors
    ///
    /// Reports input I/O, invalid data, compatibility refusals or a derivation mismatch.
    pub fn verify(mut self) -> Result<VerifiedComparison, PublishError> {
        let old = self.checked_side(ComparisonSide::Old)?;
        let new = self.checked_side(ComparisonSide::New)?;
        let verified = [
            (ComparisonSide::Old, &old.parts.files),
            (ComparisonSide::New, &new.parts.files),
        ];
        for (side, files) in verified {
            if files.snapshot_id() != self.descriptor.snapshot_id(side) {
                return Err(invalid(format!(
                    "{} snapshot-id does not match the comparison declaration",
                    side.name()
                ))
                .into());
            }
        }
        let files = read_diff(|name, limit| {
            let entry = self.archive.diff(name).ok_or(io::ErrorKind::NotFound)?;
            read_entry(&mut self.file, entry, limit)
        })?;
        if diff_id(&files) != self.descriptor.diff_id() {
            return Err(invalid("diff-id does not match the comparison declaration").into());
        }
        let diff: Manifest = serde_json::from_slice(&files[0].1).map_err(invalid)?;
        self.descriptor
            .check_graphs(
                old.snapshot.is_composite() || new.snapshot.is_composite(),
                &diff.schema,
            )
            .map_err(invalid)?;
        check_derivation(&old, &new, &files)?;

        let sources = source_union(old.parts.sources.as_ref(), new.parts.sources.as_ref())?;
        if self
            .archive
            .entries()
            .iter()
            .filter(|entry| bundle::is_source_name(entry.name()))
            .count()
            != sources.len()
        {
            return Err(
                invalid("comparison originals do not match the declared source sets").into(),
            );
        }
        for (name, size) in sources {
            self.read_original(&name, size)?;
        }
        Ok(VerifiedComparison {
            bundle: self,
            old: old.parts,
            new: new.parts,
            diff: files,
        })
    }

    /// Restores the three component directories in a single guarded installation.
    ///
    /// # Errors
    ///
    /// Refuses overlapping or occupied targets and returns invalid input or I/O errors.
    pub fn unpack(self, out: &Path) -> Result<(), PublishError> {
        let protected = self.path.clone();
        publish::publish_empty(&[&protected], out, |stage| {
            self.verify()?.write(stage).map_err(Into::into)
        })
    }

    fn checked_side(&mut self, side: ComparisonSide) -> Result<CheckedSide, PublishError> {
        let legacy = !self.descriptor.is_composite();
        let mut read = |name: &str, limit| {
            let entry = self
                .archive
                .snapshot(side, name)
                .ok_or(io::ErrorKind::NotFound)?;
            let bytes = read_entry(&mut self.file, entry, limit)?;
            if legacy && name == "manifest.json" {
                bundle::SnapshotBundleProfile::Legacy
                    .check_manifest(&bytes)
                    .map_err(invalid)?;
            }
            Ok(bytes)
        };
        let (files, snapshot, symbols) = checked_graph(true, &mut read)?;
        let sources = self
            .archive
            .snapshot(side, SOURCES_NAME)
            .is_some()
            .then(|| {
                let entry = self
                    .archive
                    .snapshot(side, SOURCES_NAME)
                    .expect("admitted source declaration");
                let body = read_entry(&mut self.file, entry, u64::from(MAX_DESCRIPTOR))?;
                SourceSet::new(body, &snapshot.files)
            })
            .transpose()?;
        let structure = if self.archive.snapshot(side, STRUCTURE_NAME).is_some() {
            Some(read_structure(&files, |name, limit| {
                let entry = self
                    .archive
                    .snapshot(side, name)
                    .ok_or(io::ErrorKind::NotFound)?;
                read_entry(&mut self.file, entry, limit)
            })?)
        } else {
            None
        };
        Ok(CheckedSide {
            parts: SnapshotParts {
                files,
                sources,
                structure,
            },
            snapshot,
            symbols,
        })
    }

    fn read_original(&mut self, name: &str, size: u64) -> io::Result<Vec<u8>> {
        let entry = self
            .archive
            .original(name)
            .ok_or_else(|| invalid(format!("{name}: missing comparison source member")))?;
        let bytes = read_entry(&mut self.file, entry, size)?;
        check_source(name, size, &bytes)?;
        Ok(bytes)
    }
}

impl VerifiedComparison {
    /// The exact eight admitted graph member bytes for one side.
    #[must_use]
    pub fn snapshot(&self, side: ComparisonSide) -> &SnapshotFiles {
        &self.parts(side).files
    }

    /// The exact admitted structure member bytes for one side.
    #[must_use]
    pub fn structure_member(&self, side: ComparisonSide, name: &str) -> Option<&[u8]> {
        self.parts(side).structure.as_ref()?.member(name)
    }

    /// The original source declaration, when this side carries originals.
    #[must_use]
    pub fn sources_descriptor(&self, side: ComparisonSide) -> Option<&[u8]> {
        self.parts(side)
            .sources
            .as_ref()
            .map(|set| set.descriptor.as_slice())
    }

    /// The checked ordered identity declaration.
    #[must_use]
    pub fn descriptor(&self) -> &ComparisonDescriptor {
        &self.bundle.descriptor
    }

    /// The exact diff bytes in specification order.
    pub fn diff_files(&self) -> impl Iterator<Item = (&'static str, &[u8])> {
        self.diff
            .iter()
            .map(|(name, bytes)| (*name, bytes.as_slice()))
    }

    /// Reads an original only if this side declared the digest.
    ///
    /// # Errors
    ///
    /// Returns I/O or integrity errors if the archive changed since verification.
    pub fn original(&mut self, side: ComparisonSide, name: &str) -> io::Result<Option<Vec<u8>>> {
        let length = self
            .parts(side)
            .sources
            .as_ref()
            .and_then(|set| set.members.get(name))
            .copied();
        length
            .map(|size| self.bundle.read_original(name, size))
            .transpose()
    }

    fn parts(&self, side: ComparisonSide) -> &SnapshotParts {
        match side {
            ComparisonSide::Old => &self.old,
            ComparisonSide::New => &self.new,
        }
    }

    fn write(&mut self, stage: &Path) -> io::Result<()> {
        for (name, parts) in [("old", &self.old), ("new", &self.new)] {
            let child = stage.join(name);
            fs::create_dir(&child)?;
            for (name, bytes) in parts.files.named() {
                fs::write(child.join(name), bytes.expect("checked snapshot member"))?;
            }
            if let Some(structure) = &parts.structure {
                structure.write(&child)?;
            }
            if let Some(sources) = &parts.sources {
                fs::write(child.join(SOURCES_NAME), &sources.descriptor)?;
                for (name, size) in &sources.members {
                    fs::write(child.join(name), self.bundle.read_original(name, *size)?)?;
                }
            }
        }
        let child = stage.join("diff");
        fs::create_dir(&child)?;
        for (name, bytes) in self.diff_files() {
            fs::write(child.join(name), bytes)?;
        }
        Ok(())
    }
}

fn source_union(
    old: Option<&SourceSet>,
    new: Option<&SourceSet>,
) -> io::Result<BTreeMap<String, u64>> {
    let mut originals = BTreeMap::new();
    for (name, size) in [old, new]
        .into_iter()
        .flatten()
        .flat_map(|source| &source.members)
    {
        if originals
            .insert(name.clone(), *size)
            .is_some_and(|other| other != *size)
        {
            return Err(invalid(format!(
                "{name}: conflicting sizes for a shared source"
            )));
        }
    }
    Ok(originals)
}

fn read_diff(mut read: impl FnMut(&str, u64) -> io::Result<Vec<u8>>) -> io::Result<DiffFiles> {
    let mut remaining = MAX_GRAPH;
    DIFF_NAMES
        .into_iter()
        .map(|name| {
            let bytes = read(name, remaining.min(u64::from(MAX_TABLE)))?;
            remaining -= bytes.len() as u64;
            Ok((name, bytes))
        })
        .collect()
}

fn diff_id(diff: &DiffFiles) -> String {
    let mut digest = Sha256::new();
    for (name, bytes) in diff {
        feed_graph_member(name, Some(bytes), |part| digest.update(part));
    }
    format!("sha256:{}", hex(&digest.finalize()))
}

fn derive(old: &CheckedSide, new: &CheckedSide) -> Result<Comparison, PublishError> {
    compare_rows(&old.snapshot, &new.snapshot, &old.symbols, &new.symbols).map_err(|error| {
        match error {
            CompareError::Invalid(_) => invalid(error).into(),
            _ => PublishError::Refused(error.to_string()),
        }
    })
}

fn check_derivation(
    old: &CheckedSide,
    new: &CheckedSide,
    files: &DiffFiles,
) -> Result<(), PublishError> {
    let raw_manifest: serde_json::Value = serde_json::from_slice(&files[0].1)
        .map_err(|error| invalid(format!("diff-manifest.json: {error}")))?;
    if !validator(Schema::DiffManifest).is_valid(&raw_manifest) {
        return Err(invalid("diff-manifest.json does not match its schema").into());
    }
    let manifest: Manifest = serde_json::from_value(raw_manifest).map_err(invalid)?;
    let expected = if old.snapshot.is_composite() || new.snapshot.is_composite() {
        SCOPED_DIFF_VERSION
    } else {
        SCHEMA_VERSION
    };
    if manifest.schema != expected.to_string() {
        return Err(PublishError::Refused(format!(
            "unsupported comparison diff schema {}",
            manifest.schema
        )));
    }
    if manifest.tool.name != "gosanja" {
        return Err(invalid(
            "unsupported diff producer; regenerate with gosanja diff OLD NEW --bundle",
        )
        .into());
    }
    let mut comparison = derive(old, new)?;
    comparison.manifest.tool.version = manifest.tool.version;
    if serialise_diff(&comparison) != *files {
        return Err(invalid("diff does not derive from the bundled snapshots; regenerate with gosanja diff OLD NEW --bundle").into());
    }
    Ok(())
}
