use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::fmt;
use std::ops::Range;

use crate::SnapshotModel;

use super::projection::FileEdge;
use super::{EdgeReferenceSite, TestView};

#[derive(Clone)]
pub(super) struct EdgeSites<'a> {
    pub snapshot: &'a SnapshotModel,
    pub tests: TestView,
    // The projection walks file pairs in from-node order. File nodes are assigned in
    // path order, which is the first field of EdgeReferenceSite's source position.
    pub runs: Vec<&'a FileEdge>,
}

impl<'a> EdgeSites<'a> {
    pub fn window(&self, range: Range<usize>) -> Vec<EdgeReferenceSite<'a>> {
        let mut skip = range.start;
        let mut page = Vec::with_capacity(range.len());
        for runs in self.source_files() {
            let remaining = range.len() - page.len();
            if remaining == 0 {
                break;
            }
            let count = runs
                .iter()
                .map(|run| match self.tests {
                    TestView::Include => run.counts.recorded,
                    TestView::HideTests => run.counts.production,
                })
                .sum::<usize>();
            if skip >= count {
                skip -= count;
                continue;
            }
            if let ([run], TestView::Include) = (runs, self.tests) {
                page.extend(
                    run.sites
                        .iter()
                        .skip(skip)
                        .take(remaining)
                        .map(|site| site.reference(self.snapshot)),
                );
            } else {
                page.extend(self.merge(runs).skip(skip).take(remaining));
            }
            skip = 0;
        }
        page
    }

    fn source_files(&self) -> impl Iterator<Item = &[&'a FileEdge]> {
        self.runs.chunk_by(|left, right| left.from == right.from)
    }

    fn merge(&self, runs: &[&'a FileEdge]) -> impl Iterator<Item = EdgeReferenceSite<'a>> {
        let tests = self.tests;
        let snapshot = self.snapshot;
        let mut cursors: Vec<_> = runs
            .iter()
            .map(|run| {
                run.sites
                    .iter()
                    .filter(move |site| tests.accepts(site.test))
                    .map(move |site| site.reference(snapshot))
            })
            .collect();
        let mut heads = BinaryHeap::from(
            cursors
                .iter_mut()
                .enumerate()
                .filter_map(|(index, cursor)| cursor.next().map(|site| Reverse((site, index))))
                .collect::<Vec<_>>(),
        );
        std::iter::from_fn(move || {
            let Reverse((site, index)) = heads.pop()?;
            if let Some(next) = cursors[index].next() {
                heads.push(Reverse((next, index)));
            }
            Some(site)
        })
    }

    fn iter(&self) -> impl Iterator<Item = EdgeReferenceSite<'a>> {
        self.source_files().flat_map(|runs| self.merge(runs))
    }
}

impl fmt::Debug for EdgeSites<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_list().entries(self.iter()).finish()
    }
}

impl PartialEq for EdgeSites<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.iter().eq(other.iter())
    }
}

impl Eq for EdgeSites<'_> {}
