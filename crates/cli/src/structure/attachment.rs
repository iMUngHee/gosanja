use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

use gosanja_core::bundle::{StructureAttachment, policy_id};
use gosanja_core::validate::{self, ReadSnapshot};
use gosanja_core::write::SnapshotFiles;
use gosanja_schema::bundle::{MAX_STRUCTURE_POLICY, MAX_STRUCTURE_REPORT, STRUCTURE_POLICY_NAME};

use super::evaluate::evaluate;
use super::policy::Policy;
use super::report::{Input, Inputs};
use crate::command::{Failure, INPUT_FAILED, REFUSED, fail};

pub(crate) struct AttachmentPolicy {
    bytes: Vec<u8>,
    policy: Policy,
}

impl AttachmentPolicy {
    pub fn from_root(root: &Path, omit: bool) -> Result<Option<Self>, Failure> {
        if omit {
            return Ok(None);
        }
        Self::read(&root.join(STRUCTURE_POLICY_NAME), true)
    }

    pub fn required(path: &Path) -> Result<Self, Failure> {
        Self::read(path, false).map(|policy| policy.expect("required file is not optional"))
    }

    fn read(path: &Path, optional: bool) -> Result<Option<Self>, Failure> {
        let failed = |error: io::Error| fail(INPUT_FAILED, format!("{}: {error}", path.display()));
        let metadata = match fs::symlink_metadata(path) {
            Err(error)
                if optional
                    && matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                    ) =>
            {
                return Ok(None);
            }
            other => other.map_err(failed)?,
        };
        if !metadata.is_file() {
            return Err(failed(io::Error::other(
                "expected a regular structure policy file",
            )));
        }
        let limit = u64::from(MAX_STRUCTURE_POLICY);
        let oversized = || failed(size_limit(STRUCTURE_POLICY_NAME, limit));
        if metadata.len() > limit {
            return Err(oversized());
        }
        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|file| file.take(limit + 1).read_to_end(&mut bytes))
            .map_err(failed)?;
        if bytes.len() as u64 > limit {
            return Err(oversized());
        }
        let refused =
            |error: &dyn std::fmt::Display| fail(REFUSED, format!("{}: {error}", path.display()));
        let text = std::str::from_utf8(&bytes).map_err(|error| refused(&error))?;
        let policy = Policy::parse(text).map_err(|error| refused(&error))?;
        Ok(Some(Self { bytes, policy }))
    }

    pub fn capture(self, stage: &Path) -> io::Result<()> {
        let files = SnapshotFiles::read(stage);
        let snapshot = validate::read_checked(&files, None).map_err(io::Error::other)?;
        if let Some(diagnostic) = snapshot.diagnostics.first() {
            return Err(io::Error::other(diagnostic.to_string()));
        }
        self.evaluate(&files, &snapshot)?.write(stage)
    }

    pub fn evaluate(
        self,
        files: &SnapshotFiles,
        snapshot: &ReadSnapshot,
    ) -> io::Result<StructureAttachment> {
        let snapshot_id = files.snapshot_id();
        let policy_id = policy_id(&self.bytes);
        let current = Input::identified(
            snapshot.manifest.as_ref().expect("checked manifest"),
            &snapshot_id,
        );
        let report = evaluate(
            &self.policy,
            snapshot.into(),
            None,
            None,
            Inputs {
                current,
                previous: None,
            },
            Some(&policy_id),
        )
        .map_err(|failure| io::Error::other(failure.message))?;
        let mut bytes = ReportBytes(Vec::new());
        serde_json::to_writer(&mut bytes, &report).map_err(io::Error::other)?;
        bytes.write_all(b"\n")?;
        StructureAttachment::new(files, self.bytes, bytes.0)
    }
}

fn size_limit(member: &str, limit: u64) -> io::Error {
    io::Error::other(format!(
        "{member} exceeds {limit} bytes; use --without-structure-report"
    ))
}

struct ReportBytes(Vec<u8>);

impl Write for ReportBytes {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let limit = MAX_STRUCTURE_REPORT as usize;
        if buf.len() > limit - self.0.len() {
            return Err(size_limit("structure-report.json", limit as u64));
        }
        self.0.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
