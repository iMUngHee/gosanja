//! Bundle metadata and the binding from graph file rows to exact source members.
use std::{collections::BTreeMap, fmt::Write as _};

use sha2::{Digest, Sha256};

use crate::SnapshotModel;

pub use gosanja_schema::bundle::{
    Archive, Directory, END_LEN, Invalid, MAX_BUNDLE, MAX_DESCRIPTOR, read_end,
};
use gosanja_schema::bundle::{
    DIFF_NAMES, check_sources_descriptor, feed_graph_member, source_members, source_name,
};

/// Byte identity of the five ordered members of a comparison's diff component.
#[derive(Debug, Default)]
pub struct ComparisonDiffIdentity {
    digest: Sha256,
    next: usize,
}

impl ComparisonDiffIdentity {
    /// Hashes the next exact member before its received buffer is released.
    ///
    /// # Errors
    /// Returns the name of the expected member when the stream is out of order.
    pub fn read(&mut self, name: &str, bytes: &[u8]) -> Result<(), &'static str> {
        let wanted = DIFF_NAMES.get(self.next).ok_or("end of comparison diff")?;
        if name != *wanted {
            return Err(wanted);
        }
        self.next += 1;
        feed_graph_member(name, Some(bytes), |chunk| self.digest.update(chunk));
        Ok(())
    }

    /// Checks that a complete stream has the declared identity.
    #[must_use]
    pub fn matches(self, expected: &str) -> bool {
        if self.next != DIFF_NAMES.len() {
            return false;
        }
        let mut identity = String::from("sha256:");
        for byte in self.digest.finalize() {
            write!(identity, "{byte:02x}").expect("writing to a string succeeds");
        }
        identity == expected
    }
}

impl SnapshotModel {
    /// Admits a declaration and returns every expected source name and size.
    ///
    /// # Errors
    ///
    /// Returns an unsupported descriptor or invalid source membership.
    pub fn bundled_sources(&self, descriptor: &[u8]) -> Result<BTreeMap<String, u64>, Invalid> {
        check_sources_descriptor(descriptor)?;
        source_members(&self.tables.files)
    }

    /// Finds the member expected to contain the source for an indexed path.
    #[must_use]
    pub fn bundled_source(&self, path: &str) -> Option<(String, u32)> {
        let row = &self.tables.files[self.file_index(path)?];
        Some((
            source_name(&row.sha256).ok()?,
            u32::try_from(row.bytes).ok()?,
        ))
    }
}
