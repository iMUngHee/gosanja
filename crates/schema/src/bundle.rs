//! Canonical ZIP transport and source-set names defined in spec/snapshot-bundle.md.
use std::collections::BTreeMap;
use std::fmt;

use serde::Deserialize;

use crate::compat::Version as GraphVersion;
use crate::snapshot::{
    COMPOSITE_SCHEMA_VERSION, FileRow, PREVIOUS_COMPOSITE_SCHEMA_VERSION, PREVIOUS_SCHEMA_VERSION,
    SCHEMA_VERSION,
};

mod comparison;

pub use comparison::{
    COMPARISON_NAME, ComparisonArchive, ComparisonDescriptor, ComparisonSide, DIFF_NAMES,
};

/// The kind admitted by a canonical ZIP directory.
#[derive(Debug)]
pub enum ArchiveProfile {
    Snapshot(Archive),
    Comparison(ComparisonArchive),
}

pub const GRAPH_NAMES: [&str; 8] = [
    "manifest.json",
    "files.jsonl",
    "entities.jsonl",
    "externals.jsonl",
    "relations.jsonl",
    "syntax.jsonl",
    "targets.jsonl",
    "gaps.jsonl",
];
/// Feeds one member of the graph identity into a digest. Call in [`GRAPH_NAMES`] order.
/// An absent member and an empty member have distinct framing.
pub fn feed_graph_member(name: &str, bytes: Option<&[u8]>, mut feed: impl FnMut(&[u8])) {
    feed(name.as_bytes());
    feed(&[0, u8::from(bytes.is_some())]);
    if let Some(bytes) = bytes {
        feed(&(bytes.len() as u64).to_be_bytes());
        feed(bytes);
    }
}

pub const BUNDLE_NAME: &str = "bundle.json";
pub const SOURCES_NAME: &str = "sources.json";
pub const STRUCTURE_NAME: &str = "structure.json";
pub const STRUCTURE_REPORT_NAME: &str = "structure-report.json";
pub const STRUCTURE_POLICY_NAME: &str = "gosanja.toml";
pub const STRUCTURE_NAMES: [&str; 3] =
    [STRUCTURE_NAME, STRUCTURE_REPORT_NAME, STRUCTURE_POLICY_NAME];
pub const BUNDLE_DESCRIPTOR: &[u8] =
    b"{\"format\":\"gosanja-snapshot-bundle\",\"schema\":\"1.0\"}\n";
pub const COMPOSITE_BUNDLE_DESCRIPTOR: &[u8] =
    b"{\"format\":\"gosanja-snapshot-bundle\",\"schema\":\"1.1\"}\n";
pub const SOURCES_DESCRIPTOR: &[u8] =
    b"{\"format\":\"gosanja-snapshot-sources\",\"schema\":\"1.0\"}\n";

pub const STRUCTURE_DESCRIPTOR: &[u8] =
    b"{\"format\":\"gosanja-snapshot-structure\",\"report-version\":2}\n";
pub const COMPOSITE_STRUCTURE_DESCRIPTOR: &[u8] =
    b"{\"format\":\"gosanja-snapshot-structure\",\"report-version\":3}\n";
/// Declares a report with a rule that refuses cycles. A graph of either profile can have one.
pub const NO_CYCLES_STRUCTURE_DESCRIPTOR: &[u8] =
    b"{\"format\":\"gosanja-snapshot-structure\",\"report-version\":4}\n";

/// Declared snapshot archive profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotBundleProfile {
    Legacy,
    Composite,
}

impl SnapshotBundleProfile {
    /// Identifies the profile from its exact bytes before graph admission.
    ///
    /// # Errors
    /// Rejects any unsupported or noncanonical declaration.
    pub fn read(bytes: &[u8]) -> Result<Self, Invalid> {
        match bytes {
            BUNDLE_DESCRIPTOR => Ok(Self::Legacy),
            COMPOSITE_BUNDLE_DESCRIPTOR => Ok(Self::Composite),
            _ => Err(Invalid::new("unsupported or noncanonical bundle.json")),
        }
    }

    #[must_use]
    pub const fn descriptor(self) -> &'static [u8] {
        match self {
            Self::Legacy => BUNDLE_DESCRIPTOR,
            Self::Composite => COMPOSITE_BUNDLE_DESCRIPTOR,
        }
    }

    /// The declaration of a structure report of this revision, or `None` for a revision that a
    /// graph of this profile cannot have.
    #[must_use]
    pub const fn structure_descriptor(self, report_version: u32) -> Option<&'static [u8]> {
        match (self, report_version) {
            (Self::Legacy, 2) => Some(STRUCTURE_DESCRIPTOR),
            (Self::Composite, 3) => Some(COMPOSITE_STRUCTURE_DESCRIPTOR),
            (_, 4) => Some(NO_CYCLES_STRUCTURE_DESCRIPTOR),
            _ => None,
        }
    }

    /// Enforces the relationship between the outer and graph declarations.
    ///
    /// # Errors
    /// Rejects an invalid or incompatible graph version.
    pub fn check_graph(self, schema: &str) -> Result<(), Invalid> {
        let (expected, previous) = match self {
            Self::Legacy => (SCHEMA_VERSION, PREVIOUS_SCHEMA_VERSION),
            Self::Composite => (COMPOSITE_SCHEMA_VERSION, PREVIOUS_COMPOSITE_SCHEMA_VERSION),
        };
        if schema
            .parse::<GraphVersion>()
            .is_ok_and(|version| version == expected || version == previous)
        {
            Ok(())
        } else {
            Err(Invalid::new(format!(
                "bundle requires snapshot schema {expected}, got {schema:?}"
            )))
        }
    }

    /// Reads the graph declaration and checks it against this archive profile.
    ///
    /// # Errors
    /// Rejects missing or incompatible graph declarations.
    pub fn check_manifest(self, bytes: &[u8]) -> Result<(), Invalid> {
        #[derive(Deserialize)]
        struct Header {
            schema: String,
        }
        let header: Header = serde_json::from_slice(bytes)
            .map_err(|error| Invalid::new(format!("manifest.json: {error}")))?;
        self.check_graph(&header.schema)
    }

    /// Checks the declared report revision against this archive profile.
    ///
    /// # Errors
    /// Rejects unsupported declarations and declarations for another graph profile.
    pub fn check_structure(self, bytes: &[u8]) -> Result<(), Invalid> {
        check_structure_descriptor(bytes)?;
        let other = match self {
            Self::Legacy => COMPOSITE_STRUCTURE_DESCRIPTOR,
            Self::Composite => STRUCTURE_DESCRIPTOR,
        };
        if bytes == other {
            return Err(Invalid::new(
                "structure descriptor does not match the graph profile",
            ));
        }
        Ok(())
    }
}
pub const MAX_STRUCTURE_POLICY: u32 = 1024 * 1024;
pub const MAX_STRUCTURE_REPORT: u32 = 32 * 1024 * 1024;

pub const MAX_BUNDLE: u32 = 1024 * 1024 * 1024;
pub const MAX_DIRECTORY: u32 = 8 * 1024 * 1024;
pub const MAX_ENTRIES: u16 = 65534;
pub const MAX_DESCRIPTOR: u32 = 4 * 1024;
pub const MAX_GRAPH: u64 = 256 * 1024 * 1024;
pub const MAX_TABLE: u32 = 128 * 1024 * 1024;
pub const MAX_SOURCE: u32 = 32 * 1024 * 1024;
pub const MAX_SOURCES: u64 = 768 * 1024 * 1024;
pub const END_LEN: u32 = 22;

const LOCAL_LEN: usize = 30;
const CENTRAL_LEN: usize = 46;
const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
const VERSION: u16 = 20;
const DATE: u16 = 33;

/// An archive or source set that does not meet its format contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invalid {
    reason: String,
    unsupported_comparison: bool,
}

impl Invalid {
    fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            unsupported_comparison: false,
        }
    }

    /// Whether the comparison declaration names an unsupported format or revision.
    #[must_use]
    pub const fn is_unsupported_comparison(&self) -> bool {
        self.unsupported_comparison
    }
}

impl fmt::Display for Invalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason)
    }
}

impl std::error::Error for Invalid {}

/// Returns the canonical flat member name for a file row's SHA-256.
///
/// # Errors
///
/// Rejects a digest that is not exactly 64 hexadecimal digits.
pub fn source_name(digest: &str) -> Result<String, Invalid> {
    if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(Invalid::new("invalid source SHA-256"));
    }
    Ok(format!("source-{}", digest.to_ascii_lowercase()))
}

#[must_use]
pub fn is_source_name(name: &str) -> bool {
    name.strip_prefix("source-").is_some_and(|digest| {
        digest.len() == 64
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

/// Derives the unique source membership and its limits from the file table.
///
/// # Errors
///
/// Rejects invalid digests, conflicting lengths and exceeded source limits.
pub fn source_members<'a>(
    rows: impl IntoIterator<Item = &'a FileRow>,
) -> Result<BTreeMap<String, u64>, Invalid> {
    let mut members = BTreeMap::new();
    let mut total = 0;
    for row in rows {
        if row.bytes > u64::from(MAX_SOURCE) {
            return Err(Invalid::new(format!(
                "{} exceeds the {MAX_SOURCE}-byte source limit; use --without-sources",
                row.path
            )));
        }
        let name = source_name(&row.sha256)?;
        match members.insert(name.clone(), row.bytes) {
            None => total += row.bytes,
            Some(bytes) if bytes == row.bytes => {}
            Some(_) => return Err(Invalid::new(format!("{name} has conflicting byte lengths"))),
        }
        if total > MAX_SOURCES {
            return Err(Invalid::new(format!(
                "source set exceeds {MAX_SOURCES} bytes; use --without-sources"
            )));
        }
    }
    Ok(members)
}

/// Checks the source-set declaration before consuming its members.
///
/// # Errors
///
/// Rejects unrecognized revisions, invalid shape or oversized metadata.
pub fn check_sources_descriptor(bytes: &[u8]) -> Result<(), Invalid> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Descriptor {
        format: String,
        schema: String,
    }

    if bytes.len() > MAX_DESCRIPTOR as usize {
        return Err(Invalid::new("sources.json exceeds its byte limit"));
    }
    let descriptor: Descriptor = serde_json::from_slice(bytes)
        .map_err(|error| Invalid::new(format!("sources.json: {error}")))?;
    if descriptor.format != "gosanja-snapshot-sources" || descriptor.schema != "1.0" {
        return Err(Invalid::new("unsupported source-set format or schema"));
    }
    Ok(())
}

/// Checks the exact descriptor bytes before consuming a structure report.
///
/// # Errors
///
/// Rejects unsupported revisions or noncanonical descriptor bytes.
pub fn check_structure_descriptor(bytes: &[u8]) -> Result<(), Invalid> {
    match bytes {
        STRUCTURE_DESCRIPTOR | COMPOSITE_STRUCTURE_DESCRIPTOR | NO_CYCLES_STRUCTURE_DESCRIPTOR => {
            Ok(())
        }
        _ => Err(Invalid::new("unsupported or noncanonical structure.json")),
    }
}

/// The verified location of a canonical ZIP central directory.
#[derive(Debug, Clone, Copy)]
pub struct Directory {
    pub offset: u32,
    pub size: u32,
    count: u16,
}

/// Parses the fixed terminal record, after the caller reads the last 22 bytes.
///
/// # Errors
///
/// Rejects unsupported records, limits and out-of-range directory positions.
pub fn read_end(length: u64, bytes: &[u8]) -> Result<Directory, Invalid> {
    if length > u64::from(MAX_BUNDLE) {
        return Err(Invalid::new(format!("bundle exceeds {MAX_BUNDLE} bytes")));
    }
    if bytes.len() != END_LEN as usize || read_u32(bytes, 0) != END {
        return Err(Invalid::new("missing fixed ZIP end record"));
    }
    let directory = Directory {
        offset: read_u32(bytes, 16),
        size: read_u32(bytes, 12),
        count: read_u16(bytes, 10),
    };
    if bytes != directory.end_record()
        || directory.count > MAX_ENTRIES
        || directory.size > MAX_DIRECTORY
        || u64::from(directory.offset) + u64::from(directory.size) + u64::from(END_LEN) != length
    {
        return Err(Invalid::new("invalid ZIP end record or directory limits"));
    }
    Ok(directory)
}

impl Directory {
    fn end_record(self) -> [u8; END_LEN as usize] {
        let mut bytes = [0; END_LEN as usize];
        put32(&mut bytes, 0, END);
        put16(&mut bytes, 8, self.count);
        put16(&mut bytes, 10, self.count);
        put32(&mut bytes, 12, self.size);
        put32(&mut bytes, 16, self.offset);
        bytes
    }

    /// Admits the central directory and computes bounded local member ranges.
    ///
    /// # Errors
    ///
    /// Rejects unexpected metadata, entries, names, lengths or local record positions.
    pub fn read(self, bytes: &[u8]) -> Result<Archive, Invalid> {
        let entries = self.read_entries(bytes, Entry::new)?;
        let archive = Archive::new(entries)?;
        self.check_local_extent(archive.directory().offset)?;
        Ok(archive)
    }

    /// Admits a comparison directory without opening its members.
    ///
    /// # Errors
    ///
    /// Rejects invalid ZIP metadata or an incomplete comparison layout.
    pub fn read_comparison(self, bytes: &[u8]) -> Result<ComparisonArchive, Invalid> {
        let entries = self.read_entries(bytes, Entry::comparison)?;
        let archive = ComparisonArchive::new(entries)?;
        self.check_local_extent(archive.directory_offset())?;
        Ok(archive)
    }

    /// Admits a supported ZIP profile using its first canonical member.
    ///
    /// # Errors
    ///
    /// Rejects unsupported or malformed ZIP metadata.
    pub fn read_any(self, bytes: &[u8]) -> Result<ArchiveProfile, Invalid> {
        let comparison = bytes.get(..CENTRAL_LEN).is_some_and(|record| {
            usize::from(read_u16(record, 28)) == COMPARISON_NAME.len()
                && bytes.get(CENTRAL_LEN..CENTRAL_LEN + COMPARISON_NAME.len())
                    == Some(COMPARISON_NAME.as_bytes())
        });
        if comparison {
            self.read_comparison(bytes).map(ArchiveProfile::Comparison)
        } else {
            self.read(bytes).map(ArchiveProfile::Snapshot)
        }
    }

    fn check_local_extent(self, offset: u32) -> Result<(), Invalid> {
        if offset != self.offset {
            return Err(Invalid::new("ZIP directory and local records disagree"));
        }
        Ok(())
    }

    fn read_entries(
        self,
        mut bytes: &[u8],
        entry: fn(&str, u32, u32, u32) -> Result<Entry, Invalid>,
    ) -> Result<Vec<Entry>, Invalid> {
        if bytes.len() != self.size as usize {
            return Err(Invalid::new("truncated ZIP directory"));
        }
        let mut entries = Vec::with_capacity(self.count as usize);
        for _ in 0..self.count {
            if bytes.len() < CENTRAL_LEN {
                return Err(Invalid::new("truncated ZIP central record"));
            }
            let end = CENTRAL_LEN + usize::from(read_u16(bytes, 28));
            let record = bytes
                .get(..end)
                .ok_or_else(|| Invalid::new("truncated ZIP central name"))?;
            let name = std::str::from_utf8(&record[CENTRAL_LEN..]).map_err(|error| {
                Invalid::new(format!("invalid ZIP member name encoding: {error}"))
            })?;
            let entry = entry(
                name,
                read_u32(record, 42),
                read_u32(record, 24),
                read_u32(record, 16),
            )?;
            if record != entry.central_header() {
                return Err(Invalid::new(format!(
                    "{name}: noncanonical ZIP central record"
                )));
            }
            bytes = &bytes[end..];
            entries.push(entry);
        }
        if !bytes.is_empty() {
            return Err(Invalid::new(
                "ZIP directory has bytes after the last member",
            ));
        }
        Ok(entries)
    }
}

/// The admitted member metadata. A record header and its data can be read separately.
#[derive(Debug)]
pub struct Entry {
    name: String,
    offset: u32,
    size: u32,
    crc: u32,
}

impl Entry {
    /// Constructs a canonical ZIP member with a validated name and size.
    ///
    /// # Errors
    ///
    /// Rejects names outside the bundle contract and exceeded size or position limits.
    pub fn new(name: &str, offset: u32, size: u32, crc: u32) -> Result<Self, Invalid> {
        let limit = snapshot_member_limit(name)
            .ok_or_else(|| Invalid::new(format!("unexpected ZIP member {name:?}")))?;
        Self::bounded(name, offset, size, crc, limit)
    }

    fn bounded(name: &str, offset: u32, size: u32, crc: u32, limit: u32) -> Result<Self, Invalid> {
        if size > limit
            || u64::from(offset) + LOCAL_LEN as u64 + name.len() as u64 + u64::from(size)
                > u64::from(MAX_BUNDLE)
        {
            return Err(Invalid::new(format!(
                "{name}: ZIP member range or size exceeds limit"
            )));
        }
        Ok(Self {
            name: name.to_owned(),
            offset,
            size,
            crc,
        })
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub const fn offset(&self) -> u32 {
        self.offset
    }

    #[must_use]
    pub fn header_size(&self) -> u32 {
        30 + u32::from(self.name_len())
    }

    fn name_len(&self) -> u16 {
        u16::try_from(self.name.len()).expect("admitted names are at most 71 bytes")
    }

    #[must_use]
    pub const fn size(&self) -> u32 {
        self.size
    }

    fn tail(&self) -> u32 {
        self.offset + self.header_size() + self.size
    }

    #[must_use]
    pub fn local_header(&self) -> Vec<u8> {
        let mut bytes = vec![0; LOCAL_LEN];
        put32(&mut bytes, 0, LOCAL);
        put16(&mut bytes, 4, VERSION);
        put16(&mut bytes, 12, DATE);
        put32(&mut bytes, 14, self.crc);
        put32(&mut bytes, 18, self.size);
        put32(&mut bytes, 22, self.size);
        put16(&mut bytes, 26, self.name_len());
        bytes.extend(self.name.as_bytes());
        bytes
    }

    fn central_header(&self) -> Vec<u8> {
        let mut bytes = vec![0; CENTRAL_LEN];
        put32(&mut bytes, 0, CENTRAL);
        put16(&mut bytes, 4, VERSION);
        put16(&mut bytes, 6, VERSION);
        put16(&mut bytes, 14, DATE);
        put32(&mut bytes, 16, self.crc);
        put32(&mut bytes, 20, self.size);
        put32(&mut bytes, 24, self.size);
        put16(&mut bytes, 28, self.name_len());
        put32(&mut bytes, 42, self.offset);
        bytes.extend(self.name.as_bytes());
        bytes
    }

    /// Checks the local header against its central directory record.
    ///
    /// # Errors
    ///
    /// Rejects any disagreement, including names, flags, lengths and CRC.
    pub fn check_header(&self, bytes: &[u8]) -> Result<(), Invalid> {
        if bytes != self.local_header() {
            return Err(Invalid::new(format!(
                "{}: ZIP local and central headers disagree",
                self.name
            )));
        }
        Ok(())
    }

    /// Checks a bounded payload before it reaches the graph or source reader.
    ///
    /// # Errors
    ///
    /// Rejects a size or CRC mismatch and noncanonical bundle descriptors.
    pub fn check_body(&self, bytes: &[u8]) -> Result<(), Invalid> {
        if bytes.len() != self.size as usize || crc32(bytes) != self.crc {
            return Err(Invalid::new(format!(
                "{}: ZIP size or CRC mismatch",
                self.name
            )));
        }
        if self.name == BUNDLE_NAME {
            SnapshotBundleProfile::read(bytes)?;
        }
        if self.name == STRUCTURE_NAME || comparison::side_structure_descriptor(&self.name) {
            check_structure_descriptor(bytes)?;
        }
        if self.name == COMPARISON_NAME {
            ComparisonDescriptor::read(bytes)?;
        }
        Ok(())
    }
}

fn snapshot_member_limit(name: &str) -> Option<u32> {
    if GRAPH_NAMES.contains(&name) {
        Some(MAX_TABLE)
    } else if matches!(name, BUNDLE_NAME | SOURCES_NAME | STRUCTURE_NAME) {
        Some(MAX_DESCRIPTOR)
    } else if name == STRUCTURE_POLICY_NAME {
        Some(MAX_STRUCTURE_POLICY)
    } else if name == STRUCTURE_REPORT_NAME {
        Some(MAX_STRUCTURE_REPORT)
    } else {
        is_source_name(name).then_some(MAX_SOURCE)
    }
}

/// The name-ordered set of admitted bundle members.
#[derive(Debug)]
pub struct Archive(Vec<Entry>);

impl Archive {
    /// Checks archive-level layout, membership and aggregate limits.
    ///
    /// # Errors
    ///
    /// Rejects gaps, duplicates, absent required graph files and exceeded limits.
    pub fn new(entries: Vec<Entry>) -> Result<Self, Invalid> {
        let mut graph = 0;
        let mut sources = 0;
        for entry in &entries {
            if snapshot_member_limit(entry.name()).is_none_or(|limit| entry.size > limit) {
                return Err(Invalid::new(format!(
                    "unexpected ZIP member {:?}",
                    entry.name()
                )));
            }
            if GRAPH_NAMES.contains(&entry.name()) {
                graph += u64::from(entry.size);
            } else if is_source_name(entry.name()) {
                sources += u64::from(entry.size);
            }
        }
        let archive = Self::layout(entries)?;
        if graph > MAX_GRAPH || sources > MAX_SOURCES {
            return Err(Invalid::new("ZIP aggregate payload size exceeds limit"));
        }
        if GRAPH_NAMES
            .iter()
            .chain([&BUNDLE_NAME])
            .any(|name| archive.get(name).is_none())
        {
            return Err(Invalid::new("missing required ZIP graph or bundle member"));
        }
        if archive.get(SOURCES_NAME).is_none()
            && archive.0.iter().any(|entry| is_source_name(entry.name()))
        {
            return Err(Invalid::new("ZIP source members require sources.json"));
        }
        let structure_members = STRUCTURE_NAMES
            .iter()
            .filter(|name| archive.get(name).is_some())
            .count();
        if structure_members != 0 && structure_members != STRUCTURE_NAMES.len() {
            return Err(Invalid::new(
                "ZIP structure attachment requires structure.json, structure-report.json and gosanja.toml",
            ));
        }
        Ok(archive)
    }

    fn layout(entries: Vec<Entry>) -> Result<Self, Invalid> {
        if entries.len() > usize::from(MAX_ENTRIES) {
            return Err(Invalid::new("ZIP membership exceeds limit"));
        }
        let mut end = 0;
        let mut previous = "";
        for entry in &entries {
            if entry.name() <= previous || entry.offset != end {
                return Err(Invalid::new(
                    "ZIP members must be distinct, sorted and contiguous",
                ));
            }
            previous = entry.name();
            end = entry.tail();
        }
        let archive = Self(entries);
        let directory = archive.directory();
        if directory.size > MAX_DIRECTORY
            || u64::from(directory.offset) + u64::from(directory.size) + u64::from(END_LEN)
                > u64::from(MAX_BUNDLE)
        {
            return Err(Invalid::new("ZIP directory or bundle exceeds byte limit"));
        }
        Ok(archive)
    }

    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.0
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Entry> {
        let index = self.0.binary_search_by_key(&name, Entry::name).ok()?;
        self.0.get(index)
    }

    fn directory(&self) -> Directory {
        Directory {
            offset: self.0.last().map_or(0, Entry::tail),
            size: self
                .0
                .iter()
                .map(|entry| 46 + u32::from(entry.name_len()))
                .sum(),
            count: u16::try_from(self.0.len()).expect("admitted ZIP32 count"),
        }
    }

    /// Encodes the canonical central directory and terminal record.
    #[must_use]
    pub fn trailer(&self) -> Vec<u8> {
        let directory = self.directory();
        let mut bytes = Vec::with_capacity(directory.size as usize + END_LEN as usize);
        for entry in &self.0 {
            bytes.extend(entry.central_header());
        }
        bytes.extend(directory.end_record());
        bytes
    }
}

fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(
        bytes[offset..offset + 4]
            .try_into()
            .expect("fixed ZIP field width"),
    )
}

fn put16(bytes: &mut [u8], offset: usize, value: u16) {
    bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn put32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

const CRC_TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut index = 0_u32;
    while index < 256 {
        let mut crc = index;
        let mut bit = 0;
        while bit < 8 {
            crc = (crc >> 1) ^ if crc & 1 == 0 { 0 } else { 0xedb8_8320 };
            bit += 1;
        }
        table[index as usize] = crc;
        index += 1;
    }
    table
};

/// The ZIP CRC-32 (IEEE) of a payload.
#[must_use]
pub fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |crc, byte| {
        (crc >> 8) ^ CRC_TABLE[usize::from(crc.to_le_bytes()[0] ^ byte)]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_set_can_normalize_the_digest_and_read_equivalent_json() {
        let uppercase = "A".repeat(64);
        assert_eq!(
            source_name(&uppercase).unwrap(),
            format!("source-{}", "a".repeat(64))
        );
        source_name(&"g".repeat(64)).unwrap_err();
        check_sources_descriptor(br#"{"schema":"1.0","format":"gosanja-snapshot-\u0073ources"}"#)
            .unwrap();
    }

    #[test]
    fn zip_crc_known_answers() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn member_verification_checks_size_crc_and_the_exact_bundle_marker() {
        let marker = Entry::new(
            BUNDLE_NAME,
            0,
            u32::try_from(BUNDLE_DESCRIPTOR.len()).unwrap(),
            crc32(BUNDLE_DESCRIPTOR),
        )
        .unwrap();
        marker.check_body(BUNDLE_DESCRIPTOR).unwrap();
        marker.check_body(b"shorter").unwrap_err();
        let wrong = b"same contract name, different marker bytes";
        let wrong_marker = Entry::new(
            BUNDLE_NAME,
            0,
            u32::try_from(wrong.len()).unwrap(),
            crc32(wrong),
        )
        .unwrap();
        wrong_marker.check_body(wrong).unwrap_err();
        let table = Entry::new("files.jsonl", 0, 4, crc32(b"row\n")).unwrap();
        table.check_body(b"row\n").unwrap();
        table.check_body(b"bad\n").unwrap_err();
    }

    #[test]
    fn directory_and_header_must_agree_before_reading_body() {
        let mut names = GRAPH_NAMES.to_vec();
        names.push(BUNDLE_NAME);
        names.sort_unstable();
        let mut offset = 0;
        let entries = names
            .into_iter()
            .map(|name| {
                let entry = Entry::new(name, offset, 0, 0).unwrap();
                offset = entry.tail();
                entry
            })
            .collect();
        let archive = Archive::new(entries).unwrap();
        let trailer = archive.trailer();
        let end = trailer.len() - END_LEN as usize;
        let directory =
            read_end(u64::from(offset) + trailer.len() as u64, &trailer[end..]).unwrap();
        let read = directory.read(&trailer[..end]).unwrap();
        let member = read.get("files.jsonl").unwrap();
        let mut header = member.local_header();
        member.check_header(&header).unwrap();
        header[18] = 1;
        member.check_header(&header).unwrap_err();
        let mut central = trailer[..end].to_vec();
        central[10] = 8;
        directory.read(&central).unwrap_err();
    }
}
