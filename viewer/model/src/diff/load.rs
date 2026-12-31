use std::collections::{BTreeMap, BTreeSet};

use super::{DiffModel, DiffOptions};
use crate::load::{Rows, check_version, decode_object};
use crate::{Limits, LoadError, LoadErrorKind, SnapshotModel};
use gosanja_schema::diff::{
    CandidateRow, Change, Counts, Endpoint, EntityCounts, EntityRow, ExternalCounts, ExternalRow,
    Manifest, RelationCounts, RelationKind, RelationRow, Side, coverage::ScopedSide,
    observations::scoped_facts,
};
use gosanja_schema::snapshot::{
    CompositeRows, EntityRow as SnapshotEntity, Mechanism, RefRole, RelationRow as GraphRelation,
    Resolution, SnapshotTable,
};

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

fn same_relations(actual: &[RelationRow], expected: &[RelationRow]) -> bool {
    let sorted = |rows: &[RelationRow]| {
        let mut keys: Vec<_> = rows
            .iter()
            .map(|row| serde_json::to_vec(row).unwrap_or_default())
            .collect();
        keys.sort_unstable();
        keys
    };
    actual.len() == expected.len() && sorted(actual) == sorted(expected)
}

impl DiffBuilder {
    /// Schema selected at manifest admission.
    #[must_use]
    pub fn schema(&self) -> &str {
        &self.manifest.schema
    }
    /// Reads the diff manifest before accepting tables.
    ///
    /// # Errors
    ///
    /// Returns an error for an unsupported, malformed or oversized manifest.
    pub fn begin(bytes: &[u8], limits: Limits) -> Result<Self, LoadError> {
        use gosanja_schema::diff::{FORMAT, SCHEMA_VERSION, SCOPED_DIFF_VERSION};
        if bytes.len() > limits.snapshot_bytes || bytes.len() > limits.table_bytes {
            return Err(manifest_error(
                LoadErrorKind::Limit,
                "manifest exceeds byte limit",
            ));
        }
        let manifest: Manifest = decode_object(bytes)
            .map_err(|detail| manifest_error(LoadErrorKind::Malformed, &detail))?;
        if manifest.schema.parse() != Ok(SCOPED_DIFF_VERSION) {
            check_version(bytes, SCHEMA_VERSION)?;
        }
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
        let scoped = self.manifest.schema.parse() == Ok(gosanja_schema::diff::SCOPED_DIFF_VERSION);
        if scoped != (old.manifest.is_composite() || new.manifest.is_composite()) {
            return Err(manifest_error(
                LoadErrorKind::Version,
                "diff schema does not match its snapshot profiles",
            ));
        }
        check_side(&self.manifest.old, old, "old", scoped)?;
        check_side(&self.manifest.new, new, "new", scoped)?;
        let pairs = if scoped {
            self.tables.validate_scoped(&self.manifest, [old, new])?
        } else {
            self.tables.validate(&self.manifest.counts, [old, new])?
        };
        DiffModel::build(self.manifest, self.tables, &pairs, [old, new], options)
    }
}

fn check_side(
    side: &Side,
    snapshot: &SnapshotModel,
    name: &str,
    scoped: bool,
) -> Result<(), LoadError> {
    let manifest = &snapshot.manifest;
    let matching = if scoped {
        (manifest.is_composite() || manifest.scopes.len() == 1)
            && side.scopes.as_ref() == Some(&manifest.scopes)
            && side.adapter.is_none()
            && side.context.is_none()
            && side.layers.is_none()
            && side.builds.is_none()
    } else {
        let [scope] = manifest.scopes.as_slice() else {
            return Err(manifest_error(
                LoadErrorKind::Malformed,
                "diff sides require one snapshot scope",
            ));
        };
        side.scopes.is_none()
            && side.adapter == scope.adapter
            && side.context == scope.context
            && side.layers == Some(scope.layers)
            && side.builds.as_ref() == Some(&scope.builds)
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
        && matching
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
        reason = "one pass validates scoped rows and builds the admitted index"
    )]
    fn validate_scoped(
        &self,
        manifest: &Manifest,
        snapshots: [&SnapshotModel; 2],
    ) -> Result<Vec<Pair>, LoadError> {
        let relations = snapshots.map(|snapshot| {
            snapshot
                .relations
                .iter()
                .map(|relation| GraphRelation {
                    from: snapshot.node_key(relation.from).to_owned(),
                    to: snapshot.node_key(relation.to).to_owned(),
                    rel: relation.rel,
                    roles: relation.roles.clone(),
                    mechanism: relation.mechanism,
                    resolution: relation.resolution,
                    sites: relation.sites.clone(),
                    syntax_import_sites: relation.syntax_import_sites.clone(),
                    evidence: relation.evidence.clone(),
                    observed_symbol: relation.observed_symbol.clone(),
                    src: relation.src.clone(),
                })
                .collect::<Vec<_>>()
        });
        let rows = [0, 1].map(|i| {
            let snapshot = snapshots[i];
            CompositeRows {
                manifest: snapshot.manifest(),
                files: SnapshotTable::Sequential(&snapshot.tables.files),
                entities: SnapshotTable::Sequential(&snapshot.tables.entities),
                externals: SnapshotTable::Sequential(&snapshot.tables.externals),
                relations: SnapshotTable::Sequential(&relations[i]),
                syntax: SnapshotTable::Sequential(&snapshot.tables.syntax),
                targets: SnapshotTable::Sequential(&snapshot.tables.targets),
                gaps: SnapshotTable::Sequential(&snapshot.tables.gaps),
            }
        });
        let expected = scoped_facts(&rows[0], &rows[1]);
        if manifest.coverage.as_ref() != Some(&expected.coverage)
            || manifest.not_compared != expected.not_compared
            || manifest.packages_added != expected.packages_added
            || manifest.packages_removed != expected.packages_removed
            || self.entities != expected.entities
            || self.externals != expected.externals
            || !same_relations(&self.relations, &expected.relations)
        {
            return Err(manifest_error(
                LoadErrorKind::Malformed,
                "scoped diff does not match its recorded snapshots",
            ));
        }
        let mut counts = Counts::default();
        let mut unpaired = [BTreeSet::new(), BTreeSet::new()];
        let mut seen = BTreeSet::new();
        let mut pairs = Vec::new();
        for (i, row) in self.entities.iter().enumerate() {
            let (old, new) = match row {
                EntityRow::Added { new, .. } => {
                    counts.entities.added += 1;
                    unpaired[1].insert(new.as_str());
                    (None, Some(new.as_str()))
                }
                EntityRow::Removed { old, .. } => {
                    counts.entities.removed += 1;
                    unpaired[0].insert(old.as_str());
                    (Some(old.as_str()), None)
                }
                EntityRow::Changed { old, new, .. } => {
                    counts.entities.changed += 1;
                    (Some(old.as_str()), Some(new.as_str()))
                }
                EntityRow::Rekeyed { old, new } => {
                    counts.entities.rekeyed += 1;
                    (Some(old.as_str()), Some(new.as_str()))
                }
            };
            seen.extend(old);
            pairs.push(Pair {
                indexes: [
                    old.and_then(|key| snapshots[0].entity_index(key)),
                    new.and_then(|key| snapshots[1].entity_index(key)),
                ],
                change: Some(i),
            });
        }
        for (old, new) in expected.pairs {
            if !seen.contains(old)
                && let Some(old) = snapshots[0].entity_index(old)
            {
                pairs.push(Pair {
                    indexes: [Some(old), snapshots[1].entity_index(new)],
                    change: None,
                });
            }
        }
        for row in &self.externals {
            match row {
                ExternalRow::Added { .. } => counts.externals.added += 1,
                ExternalRow::Removed { .. } => counts.externals.removed += 1,
                ExternalRow::Rekeyed { .. } => counts.externals.rekeyed += 1,
            }
        }
        for row in &self.relations {
            match row.change {
                Change::Added => counts.relations.added += 1,
                Change::Removed => counts.relations.removed += 1,
            }
        }
        counts.candidates = self.candidates.len();
        if counts != manifest.counts {
            return Err(manifest_error(
                LoadErrorKind::Count,
                "scoped diff change counts do not match manifest",
            ));
        }
        self.validate_candidates(&unpaired)?;
        let sides = snapshots.map(|snapshot| ScopedSide::new(snapshot.manifest()));
        for (i, candidate) in self.candidates.iter().enumerate() {
            if sides[0].key_owner(&candidate.old) != sides[1].key_owner(&candidate.new) {
                return Err(row_error(
                    DiffTable::Candidates,
                    i,
                    LoadErrorKind::Malformed,
                    "candidate crosses an adapter scope",
                ));
            }
        }
        Ok(pairs)
    }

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
