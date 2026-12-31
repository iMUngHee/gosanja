//! The SCIP index of a loaded project, written a few files at a time.
//!
//! The emission follows rust-analyzer's `crates/rust-analyzer/src/cli/scip.rs` (MIT OR
//! Apache-2.0). A compiler-proven declaration directly in a named function body may add
//! that function's descriptors. A few worker threads index parts of at most [`PART`] files
//! in separate database snapshots. The analyser collects its caches after every batch, so the
//! token data of the whole project is never held at once. One thread merges the results in
//! order and decides whether each symbol's information has been written, so the index does
//! not depend on the number of workers.
//!
//! Two things are not rust-analyzer's, because it decides them over the tokens of the whole
//! project at once. The symbols that are referred to and defined in no indexed file are
//! written in the order of their names, not of a hash. And a local symbol that a second file
//! names is numbered in that file's own count when the two files fall into different parts;
//! a local symbol means something in its own document only, so neither numbering says more.
//!
//! A process indexes one project at a time: two databases indexed at once in one process end
//! in a segmentation fault.

mod inactive;
mod included;
mod merge;
mod names;
mod part;
mod scope;
mod scoped;
pub(super) mod source;
mod symbols;

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use ra_ap_ide::{Analysis, AnalysisHost, FileId, RootDatabase};
use ra_ap_vfs::{AbsPath, Vfs};
use scip::types::Index;

use super::files::{Calls, Compiled};
pub use inactive::Excluded;
use merge::Merge;
use names::Names;
use part::{Output, index_part};
pub use part::{Part, View};
pub use scope::{Options, Published, SplitScope};

/// The most files one part holds, and so the most a worker has in flight.
pub const PART: usize = 25;

/// The most worker threads, whatever the host offers: more gain little time and each adds its
/// part's token data to the peak.
pub const WORKERS: usize = 4;

/// The stack rust-analyzer gives its own threads (`stdx::thread::DEFAULT_STACK_SIZE`).
const STACK: usize = 16 * 1024 * 1024;

/// What a finished batch looked like, for a caller that checks the bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Batch {
    /// The files of the batch's parts together.
    pub files: usize,
    /// Threads that indexed at least one part.
    pub workers: usize,
    /// The most files that were being indexed at one moment.
    pub in_flight: usize,
    /// Parts whose token data still existed when the caches were collected.
    pub alive: usize,
}

/// `files` cut into parts of at most [`PART`], in the order of their paths.
///
/// The analyser lists files in the order of a hash that differs between runs, and the merge
/// keeps the information of the first definition that carries a symbol.
#[must_use]
pub fn parts(view: &View, vfs: &Vfs, files: &[FileId]) -> Vec<Part> {
    let mut files = files.to_vec();
    files.sort_by(|one, other| vfs.file_path(*one).cmp(vfs.file_path(*other)));
    files
        .chunks(PART)
        .map(|files| Part {
            view: view.clone(),
            again: false,
            files: files.to_vec(),
            calls: Calls::default(),
        })
        .collect()
}

/// The parts of a crate's files, some of them included.
pub(super) fn crate_parts(view: &View, vfs: &Vfs, compiled: &Compiled) -> Vec<Part> {
    let mut parts = parts(view, vfs, &compiled.files);
    for part in &mut parts {
        part.again = compiled.again;
        part.calls = part
            .files
            .iter()
            .filter_map(|file| Some((*file, *compiled.calls.get(file)?)))
            .collect();
    }
    parts
}

/// The index of `parts`, whose files lie under `root`. `observe` is told about each batch
/// after its caches were collected.
///
/// # Panics
/// When a worker thread cannot be started or panics.
pub fn index(
    host: &mut AnalysisHost,
    vfs: &Vfs,
    root: &AbsPath,
    parts: &[Part],
    workers: usize,
    options: Options<'_>,
    observe: &mut dyn FnMut(Batch),
) -> (Index, Excluded) {
    let mut excluded = Excluded::roots(&host.analysis(), host.raw_database(), vfs, root);
    let workers = workers.clamp(1, WORKERS);
    let names = Names::read(host.raw_database(), options.split);
    let mut merge = Merge::default();
    let mut next = 0;
    while next < parts.len() {
        let mut end = next + 1;
        let mut files = parts[next].files.len();
        while end < parts.len() && files + parts[end].files.len() <= PART * workers {
            files += parts[end].files.len();
            end += 1;
        }
        let batch = &parts[next..end];
        next = end;
        let gauge = Gauge::default();
        for mut output in run(host, vfs, root, batch, workers, &gauge, &names) {
            excluded.extend(std::mem::take(&mut output.excluded));
            merge.add(output);
        }
        host.trigger_garbage_collection();
        observe(Batch {
            files,
            workers: gauge.workers.load(Ordering::Relaxed),
            in_flight: gauge.most.load(Ordering::Relaxed),
            alive: gauge.alive.load(Ordering::Relaxed),
        });
    }
    (
        merge.finish(host.raw_database(), vfs, root, options),
        excluded,
    )
}

/// Counts what a batch has in flight.
#[derive(Default)]
struct Gauge {
    workers: AtomicUsize,
    files: AtomicUsize,
    most: AtomicUsize,
    alive: AtomicUsize,
}

/// One part's token data, counted for as long as it exists.
struct Held<'a> {
    gauge: &'a Gauge,
    files: usize,
}

impl<'a> Held<'a> {
    fn new(gauge: &'a Gauge, files: usize) -> Self {
        let now = gauge.files.fetch_add(files, Ordering::Relaxed) + files;
        gauge.most.fetch_max(now, Ordering::Relaxed);
        gauge.alive.fetch_add(1, Ordering::Relaxed);
        Self { gauge, files }
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.gauge.files.fetch_sub(self.files, Ordering::Relaxed);
        self.gauge.alive.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Indexes the parts of one batch; the outputs are in the parts' order. Every snapshot of the
/// database is gone when this returns.
fn run(
    host: &AnalysisHost,
    vfs: &Vfs,
    root: &AbsPath,
    batch: &[Part],
    workers: usize,
    gauge: &Gauge,
    names: &Names<'_>,
) -> Vec<Output> {
    let cursor = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<Output>>> = batch.iter().map(|_| Mutex::new(None)).collect();
    let work = |analysis: &Analysis, db: &RootDatabase| {
        let mut ran = false;
        while let Some((slot, part)) = slots
            .iter()
            .zip(batch)
            .nth(cursor.fetch_add(1, Ordering::Relaxed))
        {
            if !std::mem::replace(&mut ran, true) {
                gauge.workers.fetch_add(1, Ordering::Relaxed);
            }
            let output = {
                let _held = Held::new(gauge, part.files.len());
                index_part(analysis, db, vfs, root, part, names)
            };
            *slot.lock().expect("no worker panicked holding a slot") = Some(output);
        }
    };
    let snapshots: Vec<(Analysis, RootDatabase)> = (0..workers.min(batch.len()))
        .map(|_| (host.analysis(), host.raw_database().clone()))
        .collect();
    std::thread::scope(|scope| {
        for (analysis, db) in snapshots {
            let work = &work;
            std::thread::Builder::new()
                .stack_size(STACK)
                .spawn_scoped(scope, move || work(&analysis, &db))
                .expect("a worker thread starts");
        }
    });
    slots
        .into_iter()
        .map(|slot| {
            slot.into_inner()
                .expect("no worker panicked holding a slot")
                .expect("every part of the batch was indexed")
        })
        .collect()
}

#[cfg(test)]
pub(super) mod tests;
