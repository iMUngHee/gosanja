use std::fmt;

use gosanja_schema::compat::{self, Acceptance, Version};
use gosanja_schema::snapshot::{
    COMPOSITE_SCHEMA_VERSION, CompositeRows, Context, Counts, EntityRow, ExternalRow, FORMAT,
    FileRow, GapRow, LayerState, Manifest, RelationRow, SnapshotTable, SyntaxRow, TargetRow,
    accept_version, check_composite,
};

use crate::index::{SnapshotModel, Tables};

const MANIFEST: &str = "manifest.json";

#[derive(serde::Deserialize)]
struct VersionHeader {
    schema: String,
}

/// The seven JSONL tables in ingestion order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Table {
    Files,
    Entities,
    Externals,
    Targets,
    Relations,
    Syntax,
    Gaps,
}

impl Table {
    pub const ALL: [Self; 7] = [
        Self::Files,
        Self::Entities,
        Self::Externals,
        Self::Targets,
        Self::Relations,
        Self::Syntax,
        Self::Gaps,
    ];

    #[must_use]
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Files => "files.jsonl",
            Self::Entities => "entities.jsonl",
            Self::Externals => "externals.jsonl",
            Self::Targets => "targets.jsonl",
            Self::Relations => "relations.jsonl",
            Self::Syntax => "syntax.jsonl",
            Self::Gaps => "gaps.jsonl",
        }
    }

    const fn expected(self, counts: &Counts) -> u64 {
        match self {
            Self::Files => counts.files,
            Self::Entities => counts.entities,
            Self::Externals => counts.externals,
            Self::Targets => counts.targets,
            Self::Relations => counts.relations,
            Self::Syntax => counts.syntax,
            Self::Gaps => counts.gaps,
        }
    }
}

/// Limits checked against actual input as well as manifest row counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub snapshot_bytes: usize,
    pub table_bytes: usize,
    pub record_bytes: usize,
    pub records: u32,
    pub source_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            snapshot_bytes: 256 * 1024 * 1024,
            table_bytes: 128 * 1024 * 1024,
            record_bytes: 8 * 1024 * 1024,
            records: 2_000_000,
            source_bytes: 32 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadErrorKind {
    Version,
    TableOrder,
    MissingTable,
    Limit,
    Malformed,
    Count,
    Duplicate,
    Dangling,
    Cycle,
}

/// Rejected snapshot input. JSONL row numbers start at one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadError {
    pub kind: LoadErrorKind,
    pub file: &'static str,
    pub line: Option<usize>,
    pub detail: String,
}

impl LoadError {
    pub(crate) fn new(
        kind: LoadErrorKind,
        file: &'static str,
        line: Option<usize>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            file,
            line,
            detail: detail.into(),
        }
    }

    pub(crate) fn row(
        table: Table,
        index: usize,
        kind: LoadErrorKind,
        detail: impl Into<String>,
    ) -> Self {
        Self::new(kind, table.file_name(), Some(index + 1), detail)
    }
}

impl fmt::Display for LoadError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(output, "{}", self.file)?;
        if let Some(line) = self.line {
            write!(output, ":{line}")?;
        }
        write!(output, ": {}", self.detail)
    }
}

impl std::error::Error for LoadError {}

/// A snapshot under construction. A failed builder cannot publish a model.
#[derive(Debug)]
pub struct SnapshotBuilder {
    manifest: Manifest,
    tables: Tables,
    limits: Limits,
    bytes: usize,
    rows: u32,
    next_table: usize,
    table_order: [Table; 7],
    failure: Option<LoadError>,
}

impl SnapshotBuilder {
    /// Reads the manifest before accepting any table.
    ///
    /// # Errors
    ///
    /// Returns an error for unsupported versions, malformed manifests, or exceeded limits.
    pub fn begin(manifest_bytes: &[u8], limits: Limits) -> Result<Self, LoadError> {
        let error = |kind, detail: &str| LoadError::new(kind, MANIFEST, None, detail);
        if manifest_bytes.len() > limits.snapshot_bytes || manifest_bytes.len() > limits.table_bytes
        {
            return Err(error(LoadErrorKind::Limit, "manifest exceeds byte limit"));
        }

        check_version_with(manifest_bytes, |version| {
            accept_version(COMPOSITE_SCHEMA_VERSION, version)
        })?;

        let manifest: Manifest = decode_object(manifest_bytes)
            .map_err(|detail| error(LoadErrorKind::Malformed, &detail))?;
        if manifest.format != FORMAT || manifest.scopes.is_empty() {
            return Err(error(
                LoadErrorKind::Malformed,
                "wrong format or missing scopes",
            ));
        }
        let mut scopes = std::collections::BTreeSet::new();
        for scope in &manifest.scopes {
            let layers = scope.layers;
            if (scope.path != "." && !valid_path(&scope.path))
                || layers.base == LayerState::NotRequested
                || [layers.base, layers.syntax, layers.calls, layers.build]
                    .contains(&LayerState::Unknown)
            {
                return Err(error(
                    LoadErrorKind::Malformed,
                    "invalid scope or layer state",
                ));
            }
            let identity = if manifest.is_composite() {
                scope.identity()
            } else {
                &scope.path
            };
            if !scopes.insert(identity) {
                return Err(error(LoadErrorKind::Duplicate, "duplicate scope identity"));
            }
            let mut builds = std::collections::BTreeSet::new();
            if scope.builds.iter().any(|build| !builds.insert(&build.id)) {
                return Err(error(LoadErrorKind::Duplicate, "duplicate build context"));
            }
            if !scope.context.iter().all(Context::is_valid) {
                return Err(error(LoadErrorKind::Malformed, "invalid build context"));
            }
        }
        let count = Table::ALL.into_iter().try_fold(0_u64, |sum, table| {
            sum.checked_add(table.expected(&manifest.counts))
        });
        if count.is_none_or(|count| count > u64::from(limits.records)) {
            return Err(error(
                LoadErrorKind::Limit,
                "declared row count exceeds record limit",
            ));
        }
        Ok(Self {
            manifest,
            tables: Tables::default(),
            limits,
            bytes: manifest_bytes.len(),
            rows: 0,
            next_table: 0,
            table_order: Table::ALL,
            failure: None,
        })
    }

    pub(crate) fn in_table_order(mut self, order: [Table; 7]) -> Self {
        self.table_order = order;
        self
    }

    /// Takes one table's bytes. The caller may release them after the call returns.
    ///
    /// # Errors
    ///
    /// Returns an error on wrong order, framing, row shape, count or limit.
    pub fn read_table(&mut self, table: Table, bytes: &[u8]) -> Result<(), LoadError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        let result = self.ingest(table, bytes);
        if let Err(error) = &result {
            self.failure = Some(error.clone());
        }
        result
    }

    fn ingest(&mut self, table: Table, bytes: &[u8]) -> Result<(), LoadError> {
        let error = |kind, detail| LoadError::new(kind, table.file_name(), None, detail);
        let Some(expected_table) = self.table_order.get(self.next_table) else {
            return Err(error(
                LoadErrorKind::TableOrder,
                "all tables have already been read",
            ));
        };
        if *expected_table != table {
            return Err(LoadError::new(
                LoadErrorKind::TableOrder,
                expected_table.file_name(),
                None,
                format!(
                    "expected {}, got {}",
                    expected_table.file_name(),
                    table.file_name()
                ),
            ));
        }
        if bytes.len() > self.limits.table_bytes
            || bytes.len() > self.limits.snapshot_bytes - self.bytes
        {
            return Err(error(LoadErrorKind::Limit, "table exceeds byte limit"));
        }
        if !bytes.is_empty() && !bytes.ends_with(b"\n") {
            return Err(error(LoadErrorKind::Malformed, "table must end with LF"));
        }
        let expected = table.expected(&self.manifest.counts);
        let max_record_bytes = self.limits.record_bytes;
        let remaining = self.limits.records - self.rows;
        let mut rows = Rows::new(table.file_name(), expected, max_record_bytes, remaining);
        match table {
            Table::Files => self.tables.files = rows.decode::<FileRow>(bytes)?,
            Table::Entities => self.tables.entities = rows.decode::<EntityRow>(bytes)?,
            Table::Externals => self.tables.externals = rows.decode::<ExternalRow>(bytes)?,
            Table::Targets => self.tables.targets = rows.decode::<TargetRow>(bytes)?,
            Table::Relations => self.tables.relations = rows.decode::<RelationRow>(bytes)?,
            Table::Syntax => self.tables.syntax = rows.decode::<SyntaxRow>(bytes)?,
            Table::Gaps => self.tables.gaps = rows.decode::<GapRow>(bytes)?,
        }
        self.rows += rows.count;
        self.bytes += bytes.len();
        self.next_table += 1;
        Ok(())
    }

    /// Checks cross-table integrity and publishes the immutable model.
    ///
    /// # Errors
    ///
    /// Returns an error if input failed, a table is missing, or a row violates model integrity.
    pub fn finish(self) -> Result<SnapshotModel, LoadError> {
        if let Some(error) = self.failure {
            return Err(error);
        }
        if let Some(table) = self.table_order.get(self.next_table) {
            return Err(LoadError::new(
                LoadErrorKind::MissingTable,
                table.file_name(),
                None,
                "missing table",
            ));
        }
        if self.manifest.is_composite() {
            let rows = CompositeRows {
                manifest: &self.manifest,
                files: SnapshotTable::Sequential(&self.tables.files),
                entities: SnapshotTable::Sequential(&self.tables.entities),
                externals: SnapshotTable::Sequential(&self.tables.externals),
                relations: SnapshotTable::Sequential(&self.tables.relations),
                syntax: SnapshotTable::Sequential(&self.tables.syntax),
                targets: SnapshotTable::Sequential(&self.tables.targets),
                gaps: SnapshotTable::Sequential(&self.tables.gaps),
            };
            if let Some(issue) = check_composite(&rows).into_iter().next() {
                return Err(LoadError::new(
                    LoadErrorKind::Malformed,
                    issue.file,
                    issue.line,
                    format!("{}: {}", issue.code, issue.detail),
                ));
            }
        }
        SnapshotModel::new(self.manifest, self.tables, self.limits.source_bytes)
    }
}

pub(crate) struct Rows {
    file: &'static str,
    expected: u64,
    max_record_bytes: usize,
    remaining: u32,
    pub count: u32,
}

impl Rows {
    pub(crate) const fn new(
        file: &'static str,
        expected: u64,
        max_record_bytes: usize,
        remaining: u32,
    ) -> Self {
        Self {
            file,
            expected,
            max_record_bytes,
            remaining,
            count: 0,
        }
    }

    pub(crate) fn decode<T: serde::de::DeserializeOwned>(
        &mut self,
        bytes: &[u8],
    ) -> Result<Vec<T>, LoadError> {
        let mut rows = Vec::new();
        let mut lines = bytes.split(|byte| *byte == b'\n');
        lines.next_back();
        for (index, line) in lines.enumerate() {
            if line.len() > self.max_record_bytes || self.count == self.remaining {
                return Err(LoadError::new(
                    LoadErrorKind::Limit,
                    self.file,
                    Some(index + 1),
                    "record exceeds limit",
                ));
            }
            if u64::from(self.count) == self.expected {
                return Err(LoadError::new(
                    LoadErrorKind::Count,
                    self.file,
                    Some(index + 1),
                    "more rows than declared",
                ));
            }
            if line.contains(&b'\r') {
                return Err(LoadError::new(
                    LoadErrorKind::Malformed,
                    self.file,
                    Some(index + 1),
                    "JSONL requires LF line endings",
                ));
            }
            let row = decode_object(line).map_err(|detail| {
                LoadError::new(LoadErrorKind::Malformed, self.file, Some(index + 1), detail)
            })?;
            rows.push(row);
            self.count += 1;
        }
        if u64::from(self.count) != self.expected {
            return Err(LoadError::new(
                LoadErrorKind::Count,
                self.file,
                None,
                format!("expected {} rows, read {}", self.expected, self.count),
            ));
        }
        Ok(rows)
    }
}

pub(crate) fn check_version(manifest_bytes: &[u8], reader: Version) -> Result<(), LoadError> {
    check_version_with(manifest_bytes, |version| compat::accept(reader, version))
}

fn check_version_with(
    manifest_bytes: &[u8],
    accept: impl FnOnce(Version) -> Result<Acceptance, compat::Refusal>,
) -> Result<(), LoadError> {
    let error = |kind, detail: &str| LoadError::new(kind, MANIFEST, None, detail);
    let header: VersionHeader =
        decode_object(manifest_bytes).map_err(|detail| error(LoadErrorKind::Malformed, &detail))?;
    let version = header
        .schema
        .parse::<Version>()
        .map_err(|invalid| error(LoadErrorKind::Version, &invalid.to_string()))?;
    match accept(version) {
        Ok(Acceptance::Full) => {}
        Ok(Acceptance::SkipUnknown) => {
            return Err(error(
                LoadErrorKind::Version,
                "reader cannot skip rows from a later version",
            ));
        }
        Err(refusal) => return Err(error(LoadErrorKind::Version, &refusal.to_string())),
    }

    Ok(())
}

pub(crate) fn decode_object<'a, T: serde::Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, String> {
    let text = std::str::from_utf8(bytes).map_err(|invalid| invalid.to_string())?;
    if !text.trim_start().starts_with('{') {
        return Err("expected a JSON object".into());
    }
    serde_json::from_str(text).map_err(|invalid| invalid.to_string())
}

pub(crate) fn valid_path(path: &str) -> bool {
    let drive = matches!(path.as_bytes(), [letter, b':', b'/', ..] if letter.is_ascii_alphabetic());
    !drive
        && !path.contains('\\')
        && !path.contains('\0')
        && path
            .split('/')
            .all(|segment| !matches!(segment, "" | "." | ".."))
}
