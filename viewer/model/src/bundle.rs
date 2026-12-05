//! Bundle metadata and the binding from graph file rows to exact source members.
use std::collections::BTreeMap;

use crate::SnapshotModel;

pub use gosanja_schema::bundle::{
    Archive, Directory, END_LEN, Invalid, MAX_BUNDLE, MAX_DESCRIPTOR, read_end,
};
use gosanja_schema::bundle::{check_sources_descriptor, source_members, source_name};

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
