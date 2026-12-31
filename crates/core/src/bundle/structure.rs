use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;

use gosanja_schema::bundle::{
    MAX_STRUCTURE_POLICY, MAX_STRUCTURE_REPORT, STRUCTURE_NAME, STRUCTURE_NAMES,
    STRUCTURE_POLICY_NAME, STRUCTURE_REPORT_NAME, SnapshotBundleProfile,
};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::invalid;
use crate::graph::hex;
use crate::schemas::{Schema, validator};
use crate::write::SnapshotFiles;

pub(super) fn graph_profile(files: &SnapshotFiles) -> io::Result<SnapshotBundleProfile> {
    let manifest = files
        .manifest
        .as_deref()
        .ok_or_else(|| invalid("missing manifest.json"))?;
    let header: Value = serde_json::from_slice(manifest).map_err(invalid)?;
    let schema = header["schema"].as_str().unwrap_or_default();
    [
        SnapshotBundleProfile::Legacy,
        SnapshotBundleProfile::Composite,
    ]
    .into_iter()
    .find(|profile| profile.check_graph(schema).is_ok())
    .ok_or_else(|| invalid(format!("unsupported snapshot schema {schema:?}")))
}

/// Presence of the reserved structure members in a snapshot directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StructureLayout {
    /// No reserved names are present.
    Absent,
    /// Only the policy is present, as a pack input.
    BarePolicy,
    /// All three members are present.
    Attached,
}

impl StructureLayout {
    pub(super) fn from_names(names: &BTreeSet<String>) -> io::Result<Self> {
        let count = STRUCTURE_NAMES
            .iter()
            .filter(|name| names.contains(**name))
            .count();
        match count {
            0 => Ok(Self::Absent),
            1 if names.contains(STRUCTURE_POLICY_NAME) => Ok(Self::BarePolicy),
            3 => Ok(Self::Attached),
            _ => Err(invalid(
                "structure attachment requires structure.json, structure-report.json and gosanja.toml",
            )),
        }
    }
}

/// The identity of the original policy bytes used by a structure check.
#[must_use]
pub fn policy_id(bytes: &[u8]) -> String {
    format!("sha256:{}", hex(&Sha256::digest(bytes)))
}

/// The exact validated policy and report bytes carried with one snapshot.
#[derive(Debug)]
pub struct StructureAttachment {
    pub(super) policy: Vec<u8>,
    report: Vec<u8>,
    snapshot_id: String,
    descriptor: &'static [u8],
}

impl StructureAttachment {
    /// Binds a check report and its policy to the graph bytes it describes.
    ///
    /// # Errors
    ///
    /// Rejects invalid or oversized data, a report with previous evidence, or input ID mismatches.
    pub fn new(files: &SnapshotFiles, policy: Vec<u8>, report: Vec<u8>) -> io::Result<Self> {
        if policy.len() > MAX_STRUCTURE_POLICY as usize
            || report.len() > MAX_STRUCTURE_REPORT as usize
        {
            return Err(invalid(
                "structure attachment exceeds its byte limits; use --without-structure-report",
            ));
        }
        std::str::from_utf8(&policy)
            .map_err(|error| invalid(format!("{STRUCTURE_POLICY_NAME}: {error}")))?;
        if !report.ends_with(b"\n") {
            return Err(invalid("structure-report.json must end with a newline"));
        }
        let document: Value = serde_json::from_slice(&report)
            .map_err(|error| invalid(format!("{STRUCTURE_REPORT_NAME}: {error}")))?;
        let profile = graph_profile(files)?;
        let descriptor = document["format-version"]
            .as_u64()
            .and_then(|version| u32::try_from(version).ok())
            .and_then(|version| profile.structure_descriptor(version))
            .ok_or_else(|| {
                let ordinary = match profile {
                    SnapshotBundleProfile::Legacy => 2,
                    SnapshotBundleProfile::Composite => 3,
                };
                invalid(format!(
                    "structure-report.json requires format-version {ordinary}, or 4 with a \
                     no-cycles rule"
                ))
            })?;
        if document["inputs"].get("previous").is_some() {
            return Err(invalid(
                "attached structure-report.json must not contain inputs.previous",
            ));
        }
        let snapshot_id = document["inputs"]["current"]["snapshot-id"]
            .as_str()
            .ok_or_else(|| invalid("structure-report.json requires a snapshot-id"))?;
        if !validator(Schema::StructureReport).is_valid(&document) {
            return Err(invalid(
                "structure-report.json does not match the structure report schema",
            ));
        }
        if document["policy-id"].as_str() != Some(policy_id(&policy).as_str()) {
            return Err(invalid(
                "structure-report.json policy-id does not match gosanja.toml",
            ));
        }
        let attachment = Self {
            policy,
            report,
            snapshot_id: snapshot_id.to_owned(),
            descriptor,
        };
        attachment.check_graph(files)?;
        Ok(attachment)
    }

    pub(super) fn is_declared_by(&self, descriptor: &[u8]) -> bool {
        self.descriptor == descriptor
    }

    pub(super) fn check_graph(&self, files: &SnapshotFiles) -> io::Result<()> {
        if self.snapshot_id != files.snapshot_id() {
            return Err(invalid(
                "structure-report.json snapshot-id does not match the snapshot graph",
            ));
        }
        Ok(())
    }

    /// Writes the three members into a private snapshot staging directory.
    ///
    /// # Errors
    ///
    /// Returns filesystem errors. The caller owns publication of the staging directory.
    pub fn write(&self, dir: &Path) -> io::Result<()> {
        for (name, bytes) in self.members() {
            fs::write(dir.join(name), bytes)?;
        }
        Ok(())
    }

    pub(super) fn member(&self, name: &str) -> Option<&[u8]> {
        self.members()
            .into_iter()
            .find_map(|(member, bytes)| (member == name).then_some(bytes))
    }

    fn members(&self) -> [(&'static str, &[u8]); 3] {
        [
            (STRUCTURE_NAME, self.descriptor),
            (STRUCTURE_POLICY_NAME, &self.policy),
            (STRUCTURE_REPORT_NAME, &self.report),
        ]
    }
}
