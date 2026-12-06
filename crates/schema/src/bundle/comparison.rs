use serde::Deserialize;

use super::{
    Archive, Entry, GRAPH_NAMES, Invalid, MAX_DESCRIPTOR, MAX_GRAPH, MAX_SOURCES, MAX_TABLE,
    SOURCES_NAME, STRUCTURE_NAME, STRUCTURE_NAMES, is_source_name, snapshot_member_limit,
};

pub const COMPARISON_NAME: &str = "comparison.json";
pub const DIFF_NAMES: [&str; 5] = [
    "manifest.json",
    "entities.jsonl",
    "externals.jsonl",
    "relations.jsonl",
    "candidates.jsonl",
];

/// The ordered side of a comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComparisonSide {
    Old,
    New,
}

impl ComparisonSide {
    pub const ALL: [Self; 2] = [Self::Old, Self::New];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Old => "old",
            Self::New => "new",
        }
    }

    #[must_use]
    pub fn member(self, name: &str) -> String {
        format!("{}-{name}", self.name())
    }
}

fn side_file(name: &str) -> Option<(ComparisonSide, &str)> {
    let (side, logical) = name.split_once('-')?;
    let side = match side {
        "old" => ComparisonSide::Old,
        "new" => ComparisonSide::New,
        _ => return None,
    };
    Some((side, logical))
}

pub(super) fn side_structure_descriptor(name: &str) -> bool {
    side_file(name).is_some_and(|(_, logical)| logical == STRUCTURE_NAME)
}

impl Entry {
    /// Creates a named member of the comparison profile.
    ///
    /// # Errors
    ///
    /// Rejects unexpected names or exceeded size and ZIP position limits.
    pub fn comparison(name: &str, offset: u32, size: u32, crc: u32) -> Result<Self, Invalid> {
        let limit = comparison_member_limit(name)
            .ok_or_else(|| Invalid::new(format!("unexpected comparison ZIP member {name:?}")))?;
        Self::bounded(name, offset, size, crc, limit)
    }
}

fn comparison_member_limit(name: &str) -> Option<u32> {
    if name == COMPARISON_NAME {
        Some(MAX_DESCRIPTOR)
    } else if let Some(diff) = name.strip_prefix("diff-") {
        DIFF_NAMES.contains(&diff).then_some(MAX_TABLE)
    } else if let Some((_, logical)) = side_file(name) {
        if logical == super::BUNDLE_NAME || is_source_name(logical) {
            return None;
        }
        snapshot_member_limit(logical)
    } else {
        is_source_name(name).then_some(super::MAX_SOURCE)
    }
}

/// The declaration binding three byte-identities to their roles in a comparison.
#[derive(Debug, PartialEq, Eq)]
pub struct ComparisonDescriptor {
    snapshots: [String; 2],
    diff_id: String,
    composite: bool,
}

impl ComparisonDescriptor {
    /// Creates a declaration from the three canonical SHA-256 identities.
    ///
    /// # Errors
    ///
    /// Rejects an identity that is not a lowercase SHA-256 string.
    pub fn new(
        old_snapshot_id: String,
        new_snapshot_id: String,
        diff_id: String,
    ) -> Result<Self, Invalid> {
        if [&old_snapshot_id, &new_snapshot_id, &diff_id]
            .into_iter()
            .any(|id| {
                id.strip_prefix("sha256:").is_none_or(|digest| {
                    digest.len() != 64
                        || !digest
                            .bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                })
            })
        {
            return Err(Invalid::new("comparison.json: invalid SHA-256 identity"));
        }
        Ok(Self {
            snapshots: [old_snapshot_id, new_snapshot_id],
            diff_id,
            composite: false,
        })
    }

    /// Reads a supported declaration and requires its canonical bytes.
    ///
    /// # Errors
    ///
    /// Rejects an oversized, unsupported or noncanonical declaration.
    pub fn read(bytes: &[u8]) -> Result<Self, Invalid> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields, rename_all = "kebab-case")]
        struct Wire {
            format: String,
            schema: String,
            old_snapshot_id: String,
            new_snapshot_id: String,
            diff_id: String,
        }
        if bytes.len() > MAX_DESCRIPTOR as usize {
            return Err(Invalid::new("comparison.json exceeds its byte limit"));
        }
        let wire: Wire = serde_json::from_slice(bytes)
            .map_err(|error| Invalid::new(format!("comparison.json: {error}")))?;
        if wire.format != "gosanja-comparison-bundle"
            || !matches!(wire.schema.as_str(), "1.0" | "1.1")
        {
            return Err(Invalid {
                reason: "unsupported comparison bundle format or schema".into(),
                unsupported_comparison: true,
            });
        }
        let descriptor = Self::new(wire.old_snapshot_id, wire.new_snapshot_id, wire.diff_id)?
            .with_composite(wire.schema == "1.1");
        if bytes != descriptor.bytes() {
            return Err(Invalid::new("noncanonical comparison.json"));
        }
        Ok(descriptor)
    }

    #[must_use]
    pub fn bytes(&self) -> Vec<u8> {
        format!(
            concat!(
                "{{\"format\":\"gosanja-comparison-bundle\",\"schema\":\"{}\",",
                "\"old-snapshot-id\":\"{}\",\"new-snapshot-id\":\"{}\",\"diff-id\":\"{}\"}}\n"
            ),
            if self.composite { "1.1" } else { "1.0" },
            self.snapshots[0],
            self.snapshots[1],
            self.diff_id
        )
        .into_bytes()
    }

    /// Selects the profile with at least one composite snapshot and a scoped diff.
    #[must_use]
    pub const fn with_composite(mut self, composite: bool) -> Self {
        self.composite = composite;
        self
    }

    #[must_use]
    pub const fn is_composite(&self) -> bool {
        self.composite
    }

    /// Checks the graph pair and diff schema against the outer declaration.
    ///
    /// # Errors
    /// Refuses a profile mismatch even if all member digests match.
    pub fn check_graphs(&self, composite_graph: bool, diff_schema: &str) -> Result<(), Invalid> {
        let expected = if self.composite {
            crate::diff::SCOPED_DIFF_VERSION
        } else {
            crate::diff::SCHEMA_VERSION
        };
        if self.composite != composite_graph || diff_schema.parse() != Ok(expected) {
            return Err(Invalid::new(
                "comparison graph and diff revisions do not match the bundle profile",
            ));
        }
        Ok(())
    }

    #[must_use]
    pub fn snapshot_id(&self, side: ComparisonSide) -> &str {
        match side {
            ComparisonSide::Old => &self.snapshots[0],
            ComparisonSide::New => &self.snapshots[1],
        }
    }

    #[must_use]
    pub fn diff_id(&self) -> &str {
        &self.diff_id
    }
}

/// A canonical comparison ZIP layout with bounded ranges for each member.
#[derive(Debug)]
pub struct ComparisonArchive(Archive);

impl ComparisonArchive {
    /// Checks the comparison allowlist, logical member sets and aggregate limits.
    ///
    /// # Errors
    ///
    /// Rejects wrong names, noncanonical layout, incomplete sets and oversized payloads.
    pub fn new(entries: Vec<Entry>) -> Result<Self, Invalid> {
        for entry in &entries {
            if comparison_member_limit(entry.name()).is_none_or(|limit| entry.size() > limit) {
                return Err(Invalid::new(format!(
                    "invalid comparison ZIP member {:?}",
                    entry.name()
                )));
            }
        }
        let archive = Self(Archive::layout(entries)?);
        if archive.0.get(COMPARISON_NAME).is_none() {
            return Err(Invalid::new("missing comparison.json"));
        }
        for side in ComparisonSide::ALL {
            let graph = GRAPH_NAMES.iter().map(|name| archive.snapshot(side, name));
            check_tables(graph, MAX_GRAPH, side.name())?;
            let structure_count = STRUCTURE_NAMES
                .iter()
                .filter(|name| archive.snapshot(side, name).is_some())
                .count();
            if structure_count != 0 && structure_count != STRUCTURE_NAMES.len() {
                return Err(Invalid::new(format!(
                    "{} structure attachment requires structure.json, structure-report.json and gosanja.toml",
                    side.name()
                )));
            }
        }
        check_tables(
            DIFF_NAMES.iter().map(|name| archive.diff(name)),
            MAX_GRAPH,
            "diff",
        )?;
        let mut sources = archive
            .entries()
            .iter()
            .filter(|entry| is_source_name(entry.name()))
            .peekable();
        if sources.peek().is_some()
            && ComparisonSide::ALL
                .iter()
                .all(|&side| archive.snapshot(side, SOURCES_NAME).is_none())
        {
            return Err(Invalid::new(
                "comparison source members require a side's sources.json",
            ));
        }
        if sources.map(|entry| u64::from(entry.size())).sum::<u64>() > MAX_SOURCES {
            return Err(Invalid::new(
                "comparison original source pool exceeds its byte limit",
            ));
        }
        Ok(archive)
    }

    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        self.0.entries()
    }

    #[must_use]
    pub fn snapshot(&self, side: ComparisonSide, member: &str) -> Option<&Entry> {
        self.0.get(&side.member(member))
    }

    #[must_use]
    pub fn diff(&self, member: &str) -> Option<&Entry> {
        self.0.get(&format!("diff-{member}"))
    }

    #[must_use]
    pub fn original(&self, name: &str) -> Option<&Entry> {
        is_source_name(name).then(|| self.0.get(name)).flatten()
    }

    #[must_use]
    pub fn descriptor(&self) -> Option<&Entry> {
        self.0.get(COMPARISON_NAME)
    }

    #[must_use]
    pub fn trailer(&self) -> Vec<u8> {
        self.0.trailer()
    }

    pub(super) fn directory_offset(&self) -> u32 {
        self.0.directory().offset
    }
}

fn check_tables<'a>(
    table_members: impl IntoIterator<Item = Option<&'a Entry>>,
    limit: u64,
    component: &str,
) -> Result<(), Invalid> {
    let mut size = 0;
    for table in table_members {
        let table = table.ok_or_else(|| {
            Invalid::new(format!(
                "comparison is missing a required {component} table"
            ))
        })?;
        size += u64::from(table.size());
    }
    if size > limit {
        return Err(Invalid::new(format!(
            "comparison {component} exceeds its byte limit"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::{ArchiveProfile, END_LEN, read_end};

    #[test]
    fn central_directory_rejects_a_partial_structure_attachment_even_on_one_side_only() {
        let entries = |partial| {
            let mut names = vec![COMPARISON_NAME.to_owned()];
            names.extend(DIFF_NAMES.iter().map(|name| format!("diff-{name}")));
            for side in ComparisonSide::ALL {
                names.extend(GRAPH_NAMES.iter().map(|name| side.member(name)));
            }
            if partial {
                names.push(ComparisonSide::New.member(STRUCTURE_NAME));
            }
            names.sort_unstable();
            let mut offset = 0;
            names
                .into_iter()
                .map(|name| {
                    let entry = Entry::comparison(&name, offset, 0, 0).unwrap();
                    offset = entry.tail();
                    entry
                })
                .collect()
        };
        for partial in [false, true] {
            let layout = Archive::layout(entries(partial)).unwrap();
            let trailer = layout.trailer();
            let end = trailer.len() - END_LEN as usize;
            let directory = read_end(
                u64::from(layout.directory().offset) + trailer.len() as u64,
                &trailer[end..],
            )
            .unwrap();
            let admitted = directory.read_any(&trailer[..end]);
            if partial {
                assert!(
                    admitted
                        .unwrap_err()
                        .to_string()
                        .contains("new structure attachment requires")
                );
            } else {
                assert!(matches!(admitted.unwrap(), ArchiveProfile::Comparison(_)));
            }
        }
    }
}
