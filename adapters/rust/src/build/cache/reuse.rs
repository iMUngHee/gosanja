use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use super::super::scripts::{Scripts, Seen};
use super::super::units::{Invocation, Known};
use super::fingerprint::{Hashes, Inputs, file_digest};
use super::identity::Identity;

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct RecordedInvocation {
    pub(super) depfile: PathBuf,
    pub(super) invocation: Invocation,
    pub(super) files: Option<BTreeMap<PathBuf, String>>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct RecordedScript {
    pub(super) out_dir: PathBuf,
    pub(super) seen: Seen,
    pub(super) inputs: Option<Inputs>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct State {
    #[serde(flatten)]
    pub(super) identity: Identity,
    pub(super) generation: String,
    pub(super) invocations: Vec<RecordedInvocation>,
    pub(super) scripts: Vec<RecordedScript>,
}

/// What a run starts from in a generation an earlier run left.
#[derive(Default)]
pub(in crate::build) struct Reuse {
    pub known: Known,
    pub scripts: Scripts,
    /// The dep-info files of recorded invocations whose files now differ or cannot be read.
    pub changed: BTreeSet<PathBuf>,
    pub hashes: Hashes,
}

impl Reuse {
    pub(super) fn load(state: State, started: SystemTime) -> Self {
        let mut reuse = Self::default();
        for recorded in state.invocations {
            let unchanged = recorded.files.as_ref().is_some_and(|files| {
                files
                    .iter()
                    .all(|(path, digest)| file_digest(path).as_ref() == Some(digest))
            });
            if !unchanged {
                reuse.changed.insert(recorded.depfile.clone());
            }
            reuse
                .hashes
                .files
                .insert(recorded.depfile.clone(), recorded.files);
            reuse.known.insert(recorded.depfile, recorded.invocation);
        }
        let mut first = BTreeMap::new();
        let mut changed = BTreeSet::new();
        for recorded in state.scripts {
            if !recorded.inputs.as_ref().is_some_and(Inputs::unchanged) {
                changed.insert(recorded.out_dir.clone());
            }
            reuse
                .hashes
                .inputs
                .insert(recorded.out_dir.clone(), recorded.inputs);
            first.insert(recorded.out_dir, recorded.seen);
        }
        reuse.scripts = Scripts::recorded(first, changed, started);
        reuse
    }
}
