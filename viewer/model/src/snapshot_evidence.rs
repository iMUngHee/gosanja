use gosanja_schema::position::Range;

use crate::index::{Relation, SnapshotModel};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestEvidence {
    Entity,
    File,
    Target,
    Containment,
    PathHeuristic,
}

/// An opt-in heuristic applied to recorded paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestPath {
    DirectoryComponent(String),
    FileName(String),
}

/// The model returns all rows unless the caller chooses a filter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TestView {
    #[default]
    Include,
    HideTests,
}

impl TestView {
    pub(crate) const fn index(self) -> usize {
        match self {
            Self::Include => 0,
            Self::HideTests => 1,
        }
    }

    pub(crate) const fn accepts(self, test_only: bool) -> bool {
        self.index() == 0 || !test_only
    }
}

#[derive(Debug)]
pub(crate) struct SnapshotEvidence<'a> {
    pub snapshot: &'a SnapshotModel,
    pub files: Vec<Option<TestEvidence>>,
    pub entities: Vec<Option<TestEvidence>>,
    spans: Vec<Vec<(u64, u64)>>,
}

fn marked_path(path: &str, rules: &[TestPath]) -> bool {
    let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
    rules.iter().any(|rule| match rule {
        TestPath::DirectoryComponent(part) => parent.split('/').any(|piece| piece == part),
        TestPath::FileName(file) => file == name,
    })
}

impl<'a> SnapshotEvidence<'a> {
    pub fn new(snapshot: &'a SnapshotModel, rules: &[TestPath]) -> Self {
        let files = snapshot
            .tables
            .files
            .iter()
            .enumerate()
            .map(|(index, file)| {
                if file.test.is_some() {
                    return Some(TestEvidence::File);
                }
                let incomplete = snapshot.files[index].gaps.iter().any(|&id| {
                    matches!(
                        snapshot.tables.gaps[id].code.as_deref(),
                        Some("targets-incomplete" | "target-unknown")
                    )
                });
                if !incomplete
                    && file.targets.as_ref().is_some_and(|targets| {
                        !targets.is_empty()
                            && targets.iter().all(|target| {
                                snapshot.target_index(target).is_some_and(|index| {
                                    snapshot.tables.targets[index].test == Some(true)
                                })
                            })
                    })
                {
                    return Some(TestEvidence::Target);
                }
                marked_path(&file.path, rules).then_some(TestEvidence::PathHeuristic)
            })
            .collect::<Vec<_>>();
        let mut spans = vec![Vec::new(); files.len()];
        let file_test = |path: &str| snapshot.file_index(path).and_then(|index| files[index]);
        let mut entities = vec![None; snapshot.tables.entities.len()];
        let mut pending = snapshot.root_entities.clone();
        while let Some(id) = pending.pop() {
            let own = &snapshot.tables.entities[id];
            let links = &snapshot.entities[id];
            let observed = if own.test.is_some() {
                Some(TestEvidence::Entity)
            } else if let Some(def) = &own.def {
                file_test(&def.file)
            } else {
                own.decls.as_ref().and_then(|decls| {
                    decls
                        .first()
                        .and_then(|first| file_test(&first.file))
                        .filter(|_| decls.iter().all(|site| file_test(&site.file).is_some()))
                })
            };
            entities[id] = observed.or_else(|| {
                links
                    .parent
                    .and_then(|parent| entities[parent])
                    .map(|_| TestEvidence::Containment)
            });
            pending.extend(&links.children);
        }
        for (id, entity) in snapshot.tables.entities.iter().enumerate() {
            if entities[id].is_some()
                && let Some(def) = &entity.def
                && let Some(file) = snapshot.file_index(&def.file)
                && files[file].is_none()
            {
                spans[file].push(line_interval(def.body.unwrap_or(def.name)));
            }
        }
        for file in &mut spans {
            file.sort_unstable();
            let mut merged: Vec<(u64, u64)> = Vec::new();
            for (start, end) in file.drain(..) {
                if let Some(last) = merged.last_mut().filter(|last| start <= last.1) {
                    last.1 = last.1.max(end);
                } else {
                    merged.push((start, end));
                }
            }
            *file = merged;
        }
        let mut evidence = Self {
            snapshot,
            files,
            entities,
            spans,
        };
        for (id, links) in snapshot.entities.iter().enumerate() {
            if !links.members.is_empty()
                && links
                    .members
                    .iter()
                    .all(|&m| evidence.entities[m].is_some())
            {
                evidence.entities[id] = Some(TestEvidence::Containment);
            }
        }
        evidence
    }

    pub fn site_is_test(&self, path: &str, line: Option<u32>) -> bool {
        self.snapshot.file_index(path).is_some_and(|index| {
            self.files[index].is_some()
                || line.is_some_and(|line| {
                    let line = u64::from(line);
                    let ranges = &self.spans[index];
                    let pos = ranges.partition_point(|&(start, _)| start <= line);
                    pos > 0 && line < ranges[pos - 1].1
                })
        })
    }

    pub fn relation_endpoints_are_test(&self, relation: &Relation) -> bool {
        self.entities[relation.from as usize].is_some()
            || self
                .entities
                .get(relation.to as usize)
                .is_some_and(Option::is_some)
    }

    pub fn file_lines(&self, file: usize) -> [u64; 2] {
        let total = self.snapshot.tables.files[file].lines;
        let hidden = self.spans[file]
            .iter()
            .map(|(start, end)| end - start)
            .sum::<u64>();
        [
            total,
            if self.files[file].is_some() {
                0
            } else {
                total.saturating_sub(hidden)
            },
        ]
    }

    /// The lines of an entity's body, all of them and without the tests in them. An entity
    /// declared in several files, such as a Go package, has the lines of all its files, and
    /// none when a declaration records no body.
    pub fn body_lines(&self, id: usize) -> [Option<u64>; 2] {
        let mut sites = self.snapshot.tables.entities[id].sites().peekable();
        if sites.peek().is_none() {
            return [None; 2];
        }
        let measured = sites
            .map(|site| {
                let (start, end) = line_interval(site.body?);
                let hidden: u64 = self.snapshot.file_index(&site.file).map_or(0, |file| {
                    self.spans[file]
                        .iter()
                        .map(|&(left, right)| end.min(right).saturating_sub(start.max(left)))
                        .sum()
                });
                Some((end - start, hidden))
            })
            .try_fold((0, 0), |(total, hidden), site| {
                site.map(|(lines, tests)| (total + lines, hidden + tests))
            });
        let Some((total, hidden)) = measured else {
            return [None; 2];
        };
        [
            Some(total),
            self.entities[id]
                .is_none()
                .then_some(total.saturating_sub(hidden)),
        ]
    }

    pub fn gap_count(&self, view: TestView) -> usize {
        self.snapshot
            .tables
            .gaps
            .iter()
            .filter(|gap| {
                view.accepts(gap.file.as_deref().is_some_and(|file| {
                    self.site_is_test(file, gap.range.map(|range| range.start().0))
                }))
            })
            .count()
    }
}

fn line_interval(range: Range) -> (u64, u64) {
    let (start, _) = range.start();
    let (end, col) = range.end();
    (
        u64::from(start),
        u64::from(end) + u64::from(col != 0 || start == end),
    )
}

pub(crate) fn placement_files(snapshot: &SnapshotModel) -> Vec<Option<&str>> {
    let mut files = vec![None; snapshot.tables.entities.len()];
    let mut pending = snapshot.root_entities.clone();
    while let Some(id) = pending.pop() {
        let entity = &snapshot.tables.entities[id];
        let links = &snapshot.entities[id];
        files[id] = if let Some(def) = &entity.def {
            Some(def.file.as_str())
        } else if let Some(decls) = &entity.decls {
            decls
                .first()
                .filter(|first| decls.iter().all(|decl| decl.file == first.file))
                .map(|first| first.file.as_str())
        } else if !links.members.is_empty() {
            let mut members = links.members.iter().filter_map(|&member| {
                snapshot.tables.entities[member]
                    .def
                    .as_ref()
                    .map(|def| def.file.as_str())
            });
            members
                .next()
                .filter(|first| members.all(|file| *first == file))
        } else {
            links.parent.and_then(|parent| files[parent])
        };
        pending.extend(&links.children);
    }
    files
}
