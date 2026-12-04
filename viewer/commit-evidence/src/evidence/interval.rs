use std::collections::BTreeSet;

use serde::Serialize;

use super::{Anchor, Context};
use crate::Result;
use crate::git;

const SECTION_BYTES: usize = 24 * 1024 * 1024;
const COMMIT_CAP: usize = 4096;
const PATH_CAP: usize = 16_384;
const ALL_PATH_CAP: usize = 200_000;

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Coverage {
    Complete,
    Truncated,
    Unavailable,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
enum SectionReason {
    ByteLimit,
    CommitLimit,
    GitReadFailed,
    GitOutputInvalid,
    PathLimit,
    PathUnrepresentable,
    UnsupportedInterval,
}

#[derive(Serialize)]
pub(crate) struct PathChange {
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    added: Option<u32>,
    removed: Option<u32>,
    pub binary: bool,
}

#[derive(Serialize)]
pub(crate) struct FileCommit {
    oid: String,
    subject: String,
    path_coverage: Coverage,
    pub paths: Vec<PathChange>,
}

#[derive(Serialize)]
pub(crate) struct Section {
    pub coverage: Coverage,
    reasons: BTreeSet<SectionReason>,
    pub items: Vec<FileCommit>,
}

impl Context<'_> {
    pub(super) fn file_facts<'a>(
        &mut self,
        anchors: impl Iterator<Item = &'a Anchor>,
    ) -> Result<Section> {
        let mut section = Section {
            coverage: Coverage::Complete,
            reasons: BTreeSet::new(),
            items: vec![],
        };
        let Some(interval) = self.interval.as_ref() else {
            section.coverage = Coverage::Unavailable;
            section.reasons.insert(SectionReason::UnsupportedInterval);
            return Ok(section);
        };
        let count = interval.len();
        if count > COMMIT_CAP {
            section.reasons.insert(SectionReason::CommitLimit);
        }
        let mut bytes = 256;
        let mut total_paths = 0;
        for rank in 0..count.min(COMMIT_CAP) {
            let commit = &self.interval.as_ref().expect("supported interval")[rank];
            let oid = commit.oid.clone();
            let changes = self.git.file_changes(&commit.parent, &oid);
            let subject = self.subject(rank);
            let mut item = FileCommit {
                oid,
                subject,
                path_coverage: Coverage::Complete,
                paths: vec![],
            };
            let size = serde_json::to_vec(&item)?.len() + 3;
            if bytes + size > SECTION_BYTES {
                section.reasons.insert(SectionReason::ByteLimit);
                break;
            }
            bytes += size;
            let changes = path_changes(changes, &mut item, &mut section.reasons);
            for change in changes {
                if item.paths.len() == PATH_CAP || total_paths == ALL_PATH_CAP {
                    if item.path_coverage == Coverage::Complete {
                        item.path_coverage = Coverage::Truncated;
                    }
                    section.reasons.insert(SectionReason::PathLimit);
                    break;
                }
                let path = PathChange {
                    old_path: change.old,
                    new_path: change.new,
                    added: change.added,
                    removed: change.removed,
                    binary: change.added.is_none(),
                };
                let size = serde_json::to_vec(&path)?.len() + 1;
                if bytes + size > SECTION_BYTES {
                    if item.path_coverage == Coverage::Complete {
                        item.path_coverage = Coverage::Truncated;
                    }
                    section.reasons.insert(SectionReason::ByteLimit);
                    break;
                }
                bytes += size;
                total_paths += 1;
                item.paths.push(path);
            }
            if item.path_coverage == Coverage::Complete {
                self.rename_coverage.insert(rank);
                for path in &item.paths {
                    if let (Some(old), Some(new)) = (&path.old_path, &path.new_path)
                        && old != new
                    {
                        self.renames.insert((rank, old.clone()));
                        self.renames.insert((rank, new.clone()));
                    }
                }
            }
            section.items.push(item);
        }
        section.coverage = if section
            .items
            .iter()
            .any(|item| item.path_coverage == Coverage::Unavailable)
        {
            Coverage::Unavailable
        } else if section.reasons.is_empty() {
            Coverage::Complete
        } else {
            Coverage::Truncated
        };
        self.index_definition_paths(&section, anchors);
        Ok(section)
    }

    fn index_definition_paths<'a>(
        &mut self,
        section: &Section,
        anchors: impl Iterator<Item = &'a Anchor>,
    ) {
        for anchor in anchors {
            self.cache
                .definition_paths
                .entry(anchor.path.clone())
                .or_default();
        }
        for (rank, commit) in section.items.iter().enumerate() {
            if commit.path_coverage != Coverage::Complete {
                continue;
            }
            for change in &commit.paths {
                for path in [change.old_path.as_deref(), change.new_path.as_deref()]
                    .into_iter()
                    .flatten()
                {
                    if let Some(ranks) = self.cache.definition_paths.get_mut(path)
                        && ranks.last() != Some(&rank)
                    {
                        ranks.push(rank);
                    }
                }
            }
        }
        self.cache.unlisted_path_ranks = (0..self.ranks.len())
            .filter(|rank| !self.rename_coverage.contains(rank))
            .collect();
    }

    pub(super) fn subject(&mut self, rank: usize) -> String {
        self.cache
            .subjects
            .entry(rank)
            .or_insert_with(|| {
                let commit = &self.interval.as_ref().expect("supported interval")[rank];
                self.git.subject(&commit.oid)
            })
            .clone()
    }
}

fn path_changes(
    result: std::result::Result<(Vec<git::FileChange>, bool), git::Error>,
    item: &mut FileCommit,
    reasons: &mut BTreeSet<SectionReason>,
) -> Vec<git::FileChange> {
    match result {
        Ok((changes, unrepresentable)) => {
            if unrepresentable {
                item.path_coverage = Coverage::Unavailable;
                reasons.insert(SectionReason::PathUnrepresentable);
            }
            changes
        }
        Err(git::Error::Limit) => {
            item.path_coverage = Coverage::Truncated;
            reasons.insert(SectionReason::ByteLimit);
            vec![]
        }
        Err(git::Error::Malformed | git::Error::PathMismatch) => {
            item.path_coverage = Coverage::Unavailable;
            reasons.insert(SectionReason::GitOutputInvalid);
            vec![]
        }
        Err(git::Error::Read) => {
            item.path_coverage = Coverage::Unavailable;
            reasons.insert(SectionReason::GitReadFailed);
            vec![]
        }
    }
}
