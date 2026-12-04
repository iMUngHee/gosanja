use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use gosanja_schema::position::Range;
use serde::Serialize;

use crate::git::{self, Commit as GitCommit, Git};
use crate::patch::Patch;

// The producer limit example loads this file through a path attribute.
#[path = "evidence/attachment.rs"]
mod attachment;
#[path = "evidence/interval.rs"]
mod interval;
#[path = "evidence/trace.rs"]
mod trace;

pub use attachment::{MAX_BYTES, produce};
pub(super) use attachment::{Status, entry_parts};
pub(super) use interval::{Coverage, Section};
pub(super) use trace::{LineCommit, Method, source_reason};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Old,
    New,
}

#[derive(Debug, Serialize)]
pub struct Anchor {
    pub definition_key: String,
    pub path: String,
    pub name: Range,
    pub body: Option<Range>,
    pub file_bytes: u64,
    pub file_sha256: String,
    #[serde(rename = "anchor_scope")]
    pub scope: Option<AnchorScope>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AnchorScope {
    Definition,
    WholeFile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    NoDefinition,
    MultipleDefinitions,
    FileMissing,
    SourceMismatch,
    RangeInvalid,
    UnsupportedHistory,
    TraceFailed,
    TraceLimit,
    NoLineChanges,
    LineMappingAmbiguous,
    GitOutputInvalid,
    UnsupportedRange,
    UnverifiedMovement,
    PathCoverageIncomplete,
    EntryLimit,
    ByteLimit,
}

impl From<git::Error> for Reason {
    fn from(error: git::Error) -> Self {
        match error {
            git::Error::Read => Self::TraceFailed,
            git::Error::Limit => Self::TraceLimit,
            git::Error::Malformed => Self::GitOutputInvalid,
            git::Error::PathMismatch => Self::LineMappingAmbiguous,
        }
    }
}

pub(super) type TraceResult<T> = std::result::Result<T, Reason>;

#[derive(Serialize)]
pub(super) struct Revisions {
    pub old: String,
    pub new: String,
}

#[derive(Default)]
struct Cache {
    blob_ids: BTreeMap<(String, String), Option<String>>,
    blobs: BTreeMap<String, Rc<[u8]>>,
    patches: BTreeMap<(usize, String), (Rc<Patch>, usize)>,
    endpoints: BTreeMap<String, Rc<Patch>>,
    definition_paths: BTreeMap<String, Vec<usize>>,
    unlisted_path_ranks: Vec<usize>,
    subjects: BTreeMap<usize, String>,
    bytes: usize,
    hits: usize,
}

pub(super) struct Context<'a> {
    pub git: &'a mut Git,
    pub revisions: &'a Revisions,
    interval: Option<Vec<GitCommit>>,
    ranks: BTreeMap<String, usize>,
    renames: BTreeSet<(usize, String)>,
    rename_coverage: BTreeSet<usize>,
    cache: Cache,
}

impl Context<'_> {
    pub(super) fn has_interval(&self) -> bool {
        self.interval.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::trace::{merge_edits, qualified_deletion, verified_edits};
    use super::*;
    use crate::patch::{self, Sign};

    fn decoded(body: &[u8]) -> Patch {
        let head = b"diff --git a/file b/file\n--- a/file\n+++ b/file\n";
        patch::parse(&[head.as_slice(), body].concat(), "file").unwrap()
    }

    #[test]
    fn merge_hunk_at_range_edges_needs_unique_correspondence() {
        let deletion = decoded(b"@@ -6 +5,0 @@\n-removed\n");
        assert_eq!(
            merge_edits(&deletion, 5, 7).unwrap(),
            BTreeSet::from([(Sign::Removed, 6)])
        );
        assert!(merge_edits(&deletion, 5, 5).unwrap().is_empty());
        assert!(merge_edits(&deletion, 6, 8).unwrap().is_empty());

        let shifted = decoded(b"@@ -9 +5 @@\n-before\n+after\n");
        assert_eq!(
            merge_edits(&shifted, 5, 5).unwrap(),
            BTreeSet::from([(Sign::Added, 5), (Sign::Removed, 9)])
        );

        let replacement = decoded(b"@@ -4 +4,2 @@\n-before\n+after\n+extra\n");
        assert!(merge_edits(&replacement, 6, 8).unwrap().is_empty());
        assert!(matches!(
            merge_edits(&replacement, 5, 5),
            Err(Reason::LineMappingAmbiguous)
        ));

        let several = decoded(b"@@ -4 +4 @@\n-first\n+one\n@@ -6 +6 @@\n-second\n+two\n");
        assert!(matches!(
            merge_edits(&several, 4, 7),
            Err(Reason::LineMappingAmbiguous)
        ));
        assert_eq!(
            merge_edits(&several, 6, 7).unwrap(),
            BTreeSet::from([(Sign::Added, 6), (Sign::Removed, 6)])
        );
    }

    #[test]
    fn trace_projection_counts_only_full_patch_edits() {
        let full =
            decoded(b"@@ -17,3 +17,4 @@\n-one\n-two\n-three\n+first\n+second\n+third\n+fourth\n");
        let with_removals = decoded(b"@@ -17,3 +19,1 @@\n-one\n-two\n-three\n+third\n");
        let without_removals = decoded(b"@@ -20,0 +19,1 @@\n+third\n");
        let elsewhere = decoded(b"@@ -31 +31 @@\n-unrelated\n+unrelated change\n");
        let edits = BTreeSet::from([
            (Sign::Added, 19),
            (Sign::Removed, 17),
            (Sign::Removed, 18),
            (Sign::Removed, 19),
        ]);
        assert_eq!(verified_edits(&with_removals, &full).unwrap(), edits);
        assert_eq!(verified_edits(&without_removals, &full).unwrap(), edits);
        assert!(matches!(
            verified_edits(&elsewhere, &full),
            Err(Reason::LineMappingAmbiguous)
        ));
    }

    #[test]
    fn trace_projection_requires_deletion_inside_range_or_at_its_exact_gap() {
        let full = decoded(b"@@ -2 +2 @@\n-before\n+after\n@@ -6,3 +5,0 @@\n-one\n-two\n-three\n@@ -12 +9 @@\n-unrelated\n+unrelated change\n");
        let through_gap = decoded(b"@@ -5,5 +5,2 @@\n before\n-one\n-two\n-three\n after\n");
        let exact_gap = decoded(b"@@ -7 +5,0 @@\n-two\n");
        let expected = BTreeSet::from([(Sign::Removed, 6), (Sign::Removed, 7), (Sign::Removed, 8)]);
        assert_eq!(verified_edits(&through_gap, &full).unwrap(), expected);
        assert_eq!(verified_edits(&exact_gap, &full).unwrap(), expected);

        for trace in [
            b"@@ -5 +5 @@\n-before\n+before\n".as_slice(),
            b"@@ -9 +6 @@\n-after\n+after\n",
            b"@@ -9 +5,0 @@\n-after\n",
            b"@@ -7 +4,0 @@\n-two\n",
            b"@@ -2 +2,0 @@\n-before\n",
        ] {
            assert!(matches!(
                verified_edits(&decoded(trace), &full),
                Err(Reason::LineMappingAmbiguous)
            ));
        }
    }

    #[test]
    fn reverse_blame_requires_a_direct_parent_and_an_exact_removal() {
        let full = decoded(b"@@ -6 +5,0 @@\n-removed\n");
        let mut line = patch::BlameLine {
            last_oid: "previous".to_owned(),
            last_line: 6,
            successor: Some("current".to_owned()),
            text: b"removed".to_vec(),
        };
        assert_eq!(
            qualified_deletion("previous", &full, &line).unwrap(),
            (Sign::Removed, 6)
        );
        assert!(matches!(
            qualified_deletion("too recent", &full, &line),
            Err(Reason::LineMappingAmbiguous)
        ));
        assert!(matches!(
            qualified_deletion("previous", &Patch::default(), &line),
            Err(Reason::LineMappingAmbiguous)
        ));
        line.text = b"a different line".to_vec();
        assert!(matches!(
            qualified_deletion("previous", &full, &line),
            Err(Reason::LineMappingAmbiguous)
        ));
    }
}
