use std::collections::{BTreeMap, BTreeSet};

use super::super::{Cycle, FanIn, SummaryView};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CycleSide<'a> {
    pub id: String,
    pub directory: &'a str,
    pub files: usize,
    /// The first member paths in canonical order, for a short display label.
    pub first_files: [Option<&'a str>; 2],
}

impl<'a> From<&Cycle<'a, '_>> for CycleSide<'a> {
    fn from(cycle: &Cycle<'a, '_>) -> Self {
        let files = cycle.files();
        Self {
            id: cycle.id(),
            directory: cycle.directory(),
            files: files.len(),
            first_files: std::array::from_fn(|index| files.get(index).copied()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CycleGroupChange<'a> {
    Matched {
        previous: CycleSide<'a>,
        current: CycleSide<'a>,
    },
    Added(CycleSide<'a>),
    Removed(CycleSide<'a>),
    AmbiguousPrevious(CycleSide<'a>),
    AmbiguousCurrent(CycleSide<'a>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FanInGrowth<'a> {
    pub file: &'a str,
    pub previous: usize,
    pub current: usize,
    pub increase: usize,
}

pub(super) fn cycle_group_changes<'a>(
    previous: &[Cycle<'a, '_>],
    current: &[Cycle<'a, '_>],
) -> Vec<CycleGroupChange<'a>> {
    let by_file: BTreeMap<_, _> = previous
        .iter()
        .enumerate()
        .flat_map(|(index, group)| group.files().into_iter().map(move |file| (file, index)))
        .collect();
    let mut previous_links = vec![BTreeSet::new(); previous.len()];
    let mut current_links = vec![BTreeSet::new(); current.len()];
    for (index, group) in current.iter().enumerate() {
        for file in group.files() {
            if let Some(&old) = by_file.get(file) {
                previous_links[old].insert(index);
                current_links[index].insert(old);
            }
        }
    }
    let mut rows = Vec::new();
    for (index, cycle) in current.iter().enumerate() {
        let mut overlaps = current_links[index].iter();
        let row = match (overlaps.next(), overlaps.next()) {
            (None, None) => CycleGroupChange::Added(cycle.into()),
            (Some(&old), None) if previous_links[old].len() == 1 => CycleGroupChange::Matched {
                previous: (&previous[old]).into(),
                current: cycle.into(),
            },
            _ => CycleGroupChange::AmbiguousCurrent(cycle.into()),
        };
        rows.push(row);
    }
    for (index, cycle) in previous.iter().enumerate() {
        let mut overlaps = previous_links[index].iter();
        match (overlaps.next(), overlaps.next()) {
            (None, None) => rows.push(CycleGroupChange::Removed(cycle.into())),
            (Some(&new), None) if current_links[new].len() == 1 => {}
            _ => rows.push(CycleGroupChange::AmbiguousPrevious(cycle.into())),
        }
    }
    rows
}

pub(super) fn fan_in_growth<'a>(
    previous: &SummaryView<'_, '_>,
    previous_rows: &[FanIn<'a>],
    current_rows: &[FanIn<'a>],
) -> Vec<FanInGrowth<'a>> {
    let previous_counts: BTreeMap<_, _> = previous_rows
        .iter()
        .map(|row| (row.item, row.depending_files))
        .collect();
    let mut rows: Vec<_> = current_rows
        .iter()
        .filter_map(|row| {
            let node = previous.summary.node(row.item)?;
            if !previous.members.contains(&node) || !previous.includes(node) {
                return None;
            }
            let before = previous_counts.get(row.item).copied().unwrap_or(0);
            let increase = row.depending_files.checked_sub(before)?;
            (increase != 0).then_some(FanInGrowth {
                file: row.item,
                previous: before,
                current: row.depending_files,
                increase,
            })
        })
        .collect();
    rows.sort_unstable_by(|left, right| {
        right
            .increase
            .cmp(&left.increase)
            .then(left.file.cmp(right.file))
    });
    rows
}
