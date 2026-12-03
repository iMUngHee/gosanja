use std::collections::{BTreeMap, BTreeSet};

use super::{DiffModel, DiffOptions};
use crate::load::{Rows, check_version, decode_object};
use crate::{Limits, LoadError, LoadErrorKind, SnapshotModel};
use gosanja_schema::diff::{
    CandidateRow, Change, Counts, Endpoint, EntityCounts, EntityRow, ExternalCounts, ExternalRow,
    Manifest, RelationCounts, RelationKind, RelationRow, Side,
};
use gosanja_schema::snapshot::{EntityRow as SnapshotEntity, Mechanism, RefRole, Resolution};

const MANIFEST: &str = "manifest.json";

/// Canonical files of a diff, in ingestion order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffTable {
    Entities,
    Externals,
    Relations,
    Candidates,
}

impl DiffTable {
    pub const ALL: [Self; 4] = [
        Self::Entities,
        Self::Externals,
        Self::Relations,
        Self::Candidates,
    ];

    #[must_use]
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Entities => "entities.jsonl",
            Self::Externals => "externals.jsonl",
            Self::Relations => "relations.jsonl",
            Self::Candidates => "candidates.jsonl",
        }
    }

    fn expected(self, counts: &Counts) -> Option<u64> {
        let parts: &[usize] = match self {
            Self::Entities => &[
                counts.entities.added,
                counts.entities.removed,
                counts.entities.changed,
                counts.entities.rekeyed,
            ],
            Self::Externals => &[
                counts.externals.added,
                counts.externals.removed,
                counts.externals.rekeyed,
            ],
            Self::Relations => &[counts.relations.added, counts.relations.removed],
            Self::Candidates => &[counts.candidates],
        };
        parts
            .iter()
            .try_fold(0_u64, |sum, &n| sum.checked_add(u64::try_from(n).ok()?))
    }
}

#[derive(Debug, Default)]
pub(super) struct Tables {
    pub entities: Vec<EntityRow>,
    pub externals: Vec<ExternalRow>,
    pub relations: Vec<RelationRow>,
    pub candidates: Vec<CandidateRow>,
}

/// Diff byte ingestion. A failed builder cannot publish a model.
#[derive(Debug)]
pub struct DiffBuilder {
    manifest: Manifest,
    tables: Tables,
    expected: [u64; 4],
    limits: Limits,
    bytes: usize,
    rows: u32,
    next: usize,
    failure: Option<LoadError>,
}

fn manifest_error(kind: LoadErrorKind, detail: &str) -> LoadError {
    LoadError::new(kind, MANIFEST, None, detail)
}

fn row_error(table: DiffTable, i: usize, kind: LoadErrorKind, detail: &str) -> LoadError {
    LoadError::new(kind, table.file_name(), Some(i + 1), detail)
}

impl DiffBuilder {
    /// Reads the diff manifest before accepting tables.
    ///
    /// # Errors
    ///
    /// Returns an error for an unsupported, malformed or oversized manifest.
    pub fn begin(bytes: &[u8], limits: Limits) -> Result<Self, LoadError> {
        use gosanja_schema::diff::{FORMAT, SCHEMA_VERSION};
        if bytes.len() > limits.snapshot_bytes || bytes.len() > limits.table_bytes {
            return Err(manifest_error(
                LoadErrorKind::Limit,
                "manifest exceeds byte limit",
            ));
        }
        check_version(bytes, SCHEMA_VERSION)?;
        let manifest: Manifest = decode_object(bytes)
            .map_err(|detail| manifest_error(LoadErrorKind::Malformed, &detail))?;
        if manifest.format != FORMAT {
            return Err(manifest_error(
                LoadErrorKind::Malformed,
                "wrong diff format",
            ));
        }
        let mut expected = [0; 4];
        let mut total = 0_u64;
        for (i, table) in DiffTable::ALL.into_iter().enumerate() {
            let limit = || {
                manifest_error(
                    LoadErrorKind::Limit,
                    "declared row count exceeds record limit",
                )
            };
            let count = table.expected(&manifest.counts).ok_or_else(limit)?;
            total = total.checked_add(count).ok_or_else(limit)?;
            if total > u64::from(limits.records) {
                return Err(limit());
            }
            expected[i] = count;
        }
        Ok(Self {
            manifest,
            tables: Tables::default(),
            expected,
            limits,
            bytes: bytes.len(),
            rows: 0,
            next: 0,
            failure: None,
        })
    }

    /// Reads a table. The caller may release its bytes after this call.
    ///
    /// # Errors
    ///
    /// Returns an error for wrong table order, invalid records or exceeded limits.
    pub fn read_table(&mut self, table: DiffTable, bytes: &[u8]) -> Result<(), LoadError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        let result = self.ingest(table, bytes);
        if let Err(error) = &result {
            self.failure = Some(error.clone());
        }
        result
    }

    fn ingest(&mut self, table: DiffTable, bytes: &[u8]) -> Result<(), LoadError> {
        let error = |kind, detail| LoadError::new(kind, table.file_name(), None, detail);
        if DiffTable::ALL.get(self.next) != Some(&table) {
            return Err(error(LoadErrorKind::TableOrder, "unexpected diff table"));
        }
        if bytes.len() > self.limits.table_bytes
            || bytes.len() > self.limits.snapshot_bytes - self.bytes
        {
            return Err(error(LoadErrorKind::Limit, "table exceeds byte limit"));
        }
        if !bytes.is_empty() && !bytes.ends_with(b"\n") {
            return Err(error(LoadErrorKind::Malformed, "table must end with LF"));
        }
        let mut rows = Rows::new(
            table.file_name(),
            self.expected[self.next],
            self.limits.record_bytes,
            self.limits.records - self.rows,
        );
        match table {
            DiffTable::Entities => self.tables.entities = rows.decode(bytes)?,
            DiffTable::Externals => self.tables.externals = rows.decode(bytes)?,
            DiffTable::Relations => self.tables.relations = rows.decode(bytes)?,
            DiffTable::Candidates => self.tables.candidates = rows.decode(bytes)?,
        }
        self.rows += rows.count;
        self.bytes += bytes.len();
        self.next += 1;
        Ok(())
    }

    /// Checks both snapshot sides and builds independent diff projections.
    ///
    /// # Errors
    ///
    /// Returns an error for incomplete input, mismatched sides or invalid rows or options.
    pub fn finish(
        self,
        old: &SnapshotModel,
        new: &SnapshotModel,
        options: &DiffOptions,
    ) -> Result<DiffModel, LoadError> {
        if let Some(error) = self.failure {
            return Err(error);
        }
        if let Some(table) = DiffTable::ALL.get(self.next) {
            return Err(LoadError::new(
                LoadErrorKind::MissingTable,
                table.file_name(),
                None,
                "missing table",
            ));
        }
        check_side(&self.manifest.old, old, "old")?;
        check_side(&self.manifest.new, new, "new")?;
        let pairs = self.tables.validate(&self.manifest.counts, [old, new])?;
        DiffModel::build(self.manifest, self.tables, &pairs, [old, new], options)
    }
}

fn check_side(side: &Side, snapshot: &SnapshotModel, name: &str) -> Result<(), LoadError> {
    let manifest = &snapshot.manifest;
    let [scope] = manifest.scopes.as_slice() else {
        return Err(manifest_error(
            LoadErrorKind::Malformed,
            "diff sides require one snapshot scope",
        ));
    };
    let mut gaps = BTreeMap::new();
    for gap in &snapshot.tables.gaps {
        let kind = serde_json::to_value(gap.gap)
            .map_err(|error| manifest_error(LoadErrorKind::Malformed, &error.to_string()))?;
        if let serde_json::Value::String(kind) = kind {
            *gaps.entry(kind).or_insert(0_u64) += 1;
        }
    }
    if side.schema == manifest.schema
        && side.project == manifest.project
        && side.adapter == scope.adapter
        && side.layers == scope.layers
        && side.builds == scope.builds
        && side.counts == manifest.counts
        && side.gaps == gaps
    {
        Ok(())
    } else {
        Err(manifest_error(
            LoadErrorKind::Malformed,
            &format!("{name} snapshot metadata differs from diff side"),
        ))
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Pair {
    pub indexes: [Option<usize>; 2],
    pub change: Option<usize>,
}

impl Tables {
    #[expect(
        clippy::too_many_lines,
        reason = "verify explicit and implicit pairings with the same side bookkeeping"
    )]
    fn validate(
        &self,
        expected: &Counts,
        snapshots: [&SnapshotModel; 2],
    ) -> Result<Vec<Pair>, LoadError> {
        let [old, new] = snapshots;
        let mut seen: [BTreeSet<&str>; 2] = Default::default();
        let mut unpaired: [BTreeSet<&str>; 2] = Default::default();
        let mut counts = EntityCounts::default();
        let mut pairs = Vec::new();
        for (i, row) in self.entities.iter().enumerate() {
            let malformed =
                |reason| row_error(DiffTable::Entities, i, LoadErrorKind::Malformed, reason);
            let keys = match row {
                EntityRow::Added { new, description } => {
                    if description
                        .file
                        .as_deref()
                        .is_some_and(|path| !crate::load::valid_path(path))
                    {
                        return Err(malformed("invalid description file"));
                    }
                    counts.added += 1;
                    unpaired[1].insert(new.as_str());
                    [None, Some(new)]
                }
                EntityRow::Removed { old, description } => {
                    if description
                        .file
                        .as_deref()
                        .is_some_and(|path| !crate::load::valid_path(path))
                    {
                        return Err(malformed("invalid description file"));
                    }
                    counts.removed += 1;
                    unpaired[0].insert(old.as_str());
                    [Some(old), None]
                }
                EntityRow::Changed {
                    old,
                    new,
                    properties,
                } => {
                    if **properties == gosanja_schema::diff::Properties::default() {
                        return Err(malformed("empty change properties"));
                    }
                    counts.changed += 1;
                    [Some(old), Some(new)]
                }
                EntityRow::Rekeyed { old, new } => {
                    if old == new {
                        return Err(malformed("rekey must change the key"));
                    }
                    counts.rekeyed += 1;
                    [Some(old), Some(new)]
                }
            };
            let mut indexes = [None; 2];
            for (side, (key, snapshot)) in keys.into_iter().zip(snapshots).enumerate() {
                if let Some(key) = key {
                    indexes[side] = Some(snapshot.entity_index(key).ok_or_else(|| {
                        row_error(
                            DiffTable::Entities,
                            i,
                            LoadErrorKind::Dangling,
                            "entity missing from snapshot side",
                        )
                    })?);
                    if !seen[side].insert(key) {
                        return Err(row_error(
                            DiffTable::Entities,
                            i,
                            LoadErrorKind::Duplicate,
                            "entity listed twice on the same side",
                        ));
                    }
                }
            }
            pairs.push(Pair {
                indexes,
                change: Some(i),
            });
        }
        if counts != expected.entities {
            return Err(manifest_error(
                LoadErrorKind::Count,
                "entity change counts do not match manifest",
            ));
        }
        for (i, SnapshotEntity { key, .. }) in old.tables.entities.iter().enumerate() {
            if seen[0].contains(key.as_str()) {
                continue;
            }
            let partner = new
                .entity_index(key)
                .filter(|_| !seen[1].contains(key.as_str()))
                .ok_or_else(|| {
                    manifest_error(
                        LoadErrorKind::Dangling,
                        "unrecorded old entity has no unchanged partner",
                    )
                })?;
            seen[1].insert(key);
            pairs.push(Pair {
                indexes: [Some(i), Some(partner)],
                change: None,
            });
        }
        if seen[1].len() != new.tables.entities.len() {
            return Err(manifest_error(
                LoadErrorKind::Dangling,
                "unrecorded new entity has no unchanged partner",
            ));
        }
        self.validate_externals(&expected.externals, snapshots)?;
        self.validate_relations(&expected.relations, snapshots)?;
        self.validate_candidates(&unpaired)?;
        Ok(pairs)
    }

    fn validate_externals(
        &self,
        expected: &ExternalCounts,
        snapshots: [&SnapshotModel; 2],
    ) -> Result<(), LoadError> {
        let mut counts = ExternalCounts::default();
        let mut seen: [BTreeSet<&str>; 2] = Default::default();
        for (i, row) in self.externals.iter().enumerate() {
            let keys = match row {
                ExternalRow::Added { new, .. } => {
                    counts.added += 1;
                    [None, Some(new)]
                }
                ExternalRow::Removed { old, .. } => {
                    counts.removed += 1;
                    [Some(old), None]
                }
                ExternalRow::Rekeyed { old, new } => {
                    if old == new {
                        return Err(row_error(
                            DiffTable::Externals,
                            i,
                            LoadErrorKind::Malformed,
                            "rekey must change the key",
                        ));
                    }
                    counts.rekeyed += 1;
                    [Some(old), Some(new)]
                }
            };
            for (side, (snapshot, key)) in snapshots.into_iter().zip(keys).enumerate() {
                if let Some(key) = key {
                    if snapshot.external_index(key).is_none() {
                        return Err(row_error(
                            DiffTable::Externals,
                            i,
                            LoadErrorKind::Dangling,
                            "external missing from snapshot side",
                        ));
                    }
                    if !seen[side].insert(key) {
                        return Err(row_error(
                            DiffTable::Externals,
                            i,
                            LoadErrorKind::Duplicate,
                            "external listed twice on the same side",
                        ));
                    }
                }
            }
        }
        if *expected != counts {
            return Err(manifest_error(
                LoadErrorKind::Count,
                "external changes do not match manifest",
            ));
        }
        Ok(())
    }

    fn validate_relations(
        &self,
        expected: &RelationCounts,
        snapshots: [&SnapshotModel; 2],
    ) -> Result<(), LoadError> {
        let mut counts = RelationCounts::default();
        let mut signatures = BTreeSet::new();
        for (i, row) in self.relations.iter().enumerate() {
            let present = match row.change {
                Change::Added => {
                    counts.added += 1;
                    row.from.new.is_some() && row.to.new.is_some()
                }
                Change::Removed => {
                    counts.removed += 1;
                    row.from.old.is_some() && row.to.old.is_some()
                }
            };
            let from_unpaired = row.from.old.is_none() || row.from.new.is_none();
            let to_unpaired = row.to.old.is_none() || row.to.new.is_none();
            let endpoint = match (from_unpaired, to_unpaired) {
                (true, true) => Some(Endpoint::Both),
                (true, false) => Some(Endpoint::From),
                (false, true) => Some(Endpoint::To),
                (false, false) => None,
            };
            let unknown = match &row.kind {
                RelationKind::Ref { roles } => roles.contains(&RefRole::Unknown),
                RelationKind::Call {
                    mechanism,
                    resolution,
                    ..
                } => *mechanism == Mechanism::Unrecognised || *resolution == Resolution::Unknown,
                _ => false,
            };
            if !present || row.endpoint != endpoint || unknown {
                return Err(row_error(
                    DiffTable::Relations,
                    i,
                    LoadErrorKind::Malformed,
                    "invalid relation endpoints or evidence",
                ));
            }
            if !signatures.insert((row.change, &row.from, &row.to, row.endpoint, &row.kind)) {
                return Err(row_error(
                    DiffTable::Relations,
                    i,
                    LoadErrorKind::Duplicate,
                    "duplicate relation identity",
                ));
            }
            for (snapshot, from, to) in [
                (snapshots[0], row.from.old.as_ref(), row.to.old.as_ref()),
                (snapshots[1], row.from.new.as_ref(), row.to.new.as_ref()),
            ] {
                if from.is_some_and(|key| snapshot.entity_index(key).is_none())
                    || to.is_some_and(|key| {
                        snapshot.entity_index(key).is_none()
                            && snapshot.external_index(key).is_none()
                    })
                {
                    return Err(row_error(
                        DiffTable::Relations,
                        i,
                        LoadErrorKind::Dangling,
                        "relation endpoint missing from snapshot side",
                    ));
                }
            }
        }
        if *expected != counts {
            return Err(manifest_error(
                LoadErrorKind::Count,
                "relation changes do not match manifest",
            ));
        }
        Ok(())
    }

    fn validate_candidates(&self, unpaired: &[BTreeSet<&str>; 2]) -> Result<(), LoadError> {
        let mut rankings = BTreeMap::<&str, BTreeMap<u32, (u32, usize)>>::new();
        let mut seen = BTreeSet::new();
        for (i, row) in self.candidates.iter().enumerate() {
            if !unpaired[0].contains(row.old.as_str()) || !unpaired[1].contains(row.new.as_str()) {
                return Err(row_error(
                    DiffTable::Candidates,
                    i,
                    LoadErrorKind::Dangling,
                    "candidate must link a removed and an added entity",
                ));
            }
            if !(1..=3).contains(&row.rank)
                || [
                    row.score,
                    row.name,
                    row.file,
                    row.parents,
                    row.size,
                    row.outgoing,
                    row.incoming,
                ]
                .into_iter()
                .any(|v| v > 1_000_000)
            {
                return Err(row_error(
                    DiffTable::Candidates,
                    i,
                    LoadErrorKind::Malformed,
                    "invalid candidate rank or score",
                ));
            }
            let by_rank = rankings.entry(row.old.as_str()).or_default();
            if by_rank.insert(row.rank, (row.score, i)).is_some()
                || !seen.insert((&row.old, &row.new))
            {
                return Err(row_error(
                    DiffTable::Candidates,
                    i,
                    LoadErrorKind::Duplicate,
                    "duplicate candidate rank or pair",
                ));
            }
        }
        for by_rank in rankings.values() {
            let mut previous_score = u32::MAX;
            for (expected, (&rank, &(score, i))) in (1..).zip(by_rank) {
                if rank != expected || score > previous_score {
                    return Err(row_error(
                        DiffTable::Candidates,
                        i,
                        LoadErrorKind::Malformed,
                        "candidate ranks must start at one with no gaps and nonincreasing scores",
                    ));
                }
                previous_score = score;
            }
        }
        Ok(())
    }
}
