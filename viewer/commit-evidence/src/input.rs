use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use gosanja_viewer_model::diff::{
    DiffBuilder, DiffFilter, DiffModel, DiffOptions, DiffTable, EntitySide, ImpactKind, ImpactRow,
};
use gosanja_viewer_model::{Limits, PageRequest, SnapshotBuilder, SnapshotModel, Table};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::evidence::{Anchor, Reason, Side};
use crate::reference_sites::{self, ReferenceRows};
use crate::{OutputMode, Result};

#[derive(Serialize)]
pub struct Bundles {
    old: Vec<(&'static str, String)>,
    new: Vec<(&'static str, String)>,
    diff: Vec<(&'static str, String)>,
}

pub type Targets = BTreeMap<(Side, String), std::result::Result<Anchor, Reason>>;

pub struct Inputs {
    pub old: SnapshotModel,
    pub new: SnapshotModel,
    pub bundles: Bundles,
    pub targets: Targets,
    pub bytes: usize,
    pub mode: OutputMode,
    pub references: Option<[ReferenceRows; 2]>,
}

pub fn load(old: &Path, new: &Path, diff: &Path, mode: OutputMode) -> Result<Inputs> {
    let mut total = 0;
    let references = mode != OutputMode::Definitions;
    let (old, old_hash, old_refs) = snapshot(old, &mut total, references)?;
    let (new, new_hash, new_refs) = snapshot(new, &mut total, references)?;
    let mut packet = BundleReader::new(diff);
    let mut builder = DiffBuilder::begin(&packet.read("manifest.json")?, Limits::default())?;
    for table in DiffTable::ALL {
        builder.read_table(table, &packet.read(table.file_name())?)?;
    }
    let model = builder.finish(&old, &new, &DiffOptions::default())?;
    let targets = targets(&model, &old, &new)?;
    Ok(Inputs {
        old,
        new,
        targets,
        bytes: total + packet.bytes,
        mode,
        references: old_refs.zip(new_refs).map(|(old, new)| [old, new]),
        bundles: Bundles {
            old: old_hash,
            new: new_hash,
            diff: packet.hashes,
        },
    })
}

type Hashes = Vec<(&'static str, String)>;

fn snapshot(
    root: &Path,
    total: &mut usize,
    references: bool,
) -> Result<(SnapshotModel, Hashes, Option<ReferenceRows>)> {
    let mut packet = BundleReader::new(root);
    let mut builder = SnapshotBuilder::begin(&packet.read("manifest.json")?, Limits::default())?;
    let mut relation_bytes = None;
    for table in Table::ALL {
        let bytes = packet.read(table.file_name())?;
        builder.read_table(table, &bytes)?;
        if references && table == Table::Relations {
            relation_bytes = Some(bytes);
        }
    }
    *total += packet.bytes;
    let model = builder.finish()?;
    let rows = relation_bytes
        .as_deref()
        .map(reference_sites::read_rows)
        .transpose()?;
    Ok((model, packet.hashes, rows))
}

struct BundleReader {
    root: PathBuf,
    bytes: usize,
    hashes: Hashes,
}

impl BundleReader {
    fn new(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
            bytes: 0,
            hashes: vec![],
        }
    }

    fn read(&mut self, name: &'static str) -> Result<Vec<u8>> {
        let limits = Limits::default();
        let remaining = (limits.snapshot_bytes - self.bytes).min(limits.table_bytes);
        let path = self.root.join(name);
        let read_error = |error| format!("cannot read input file {}: {error}", path.display());
        if !path.metadata().map_err(read_error)?.is_file() {
            return Err(format!("input file {} is not a regular file", path.display()).into());
        }
        let mut bytes = Vec::new();
        File::open(&path)
            .map_err(read_error)?
            .take(remaining as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(read_error)?;
        if bytes.len() > remaining {
            return Err(format!("input file {name} exceeds the bundle or table byte limit").into());
        }
        self.bytes += bytes.len();
        let mut hash = String::with_capacity(64);
        for byte in Sha256::digest(&bytes) {
            write!(hash, "{byte:02x}")?;
        }
        self.hashes.push((name, hash));
        Ok(bytes)
    }
}

fn targets(model: &DiffModel, old: &SnapshotModel, new: &SnapshotModel) -> Result<Targets> {
    let mut entries = BTreeMap::new();
    for kind in [
        ImpactKind::PublicSurface,
        ImpactKind::Internal,
        ImpactKind::RenameCandidates,
    ] {
        let mut request = PageRequest {
            offset: 0,
            limit: 200,
        };
        loop {
            let page = model.impact(kind, DiffFilter::default(), request)?;
            for row in page.items {
                let (before, after) = match row {
                    ImpactRow::Entity(entity) => (entity.old.as_ref(), entity.new.as_ref()),
                    ImpactRow::Candidate(candidate) => (Some(&candidate.old), Some(&candidate.new)),
                    ImpactRow::Module(_) => continue,
                };
                for (side, entity, snapshot) in [(Side::Old, before, old), (Side::New, after, new)]
                {
                    if let Some(entity) = entity {
                        entries
                            .entry((side, entity.canonical_key.clone()))
                            .or_insert_with(|| definition(snapshot, entity));
                    }
                }
                if entries.len() > 250_000 {
                    return Err("attachment exceeds the 250000 entry limit".into());
                }
            }
            let Some(offset) = page.next_offset else {
                break;
            };
            request.offset = offset;
        }
    }
    Ok(entries)
}

fn definition(
    snapshot: &SnapshotModel,
    entity: &EntitySide,
) -> std::result::Result<Anchor, Reason> {
    let mut anchors = entity.anchors.iter().filter(|a| {
        snapshot
            .entity(&a.definition_key)
            .detail
            .and_then(|detail| detail.row.def.as_ref())
            .is_some_and(|def| def.file == a.path && def.name == a.name && def.body == a.body)
    });
    let first = anchors.next().ok_or(Reason::NoDefinition)?;
    if anchors.next().is_some() {
        return Err(Reason::MultipleDefinitions);
    }
    let anchor = Anchor {
        definition_key: first.definition_key.clone(),
        path: first.path.clone(),
        name: first.name,
        body: first.body,
        file_bytes: first.file_bytes,
        file_sha256: first.file_sha256.clone(),
        scope: None,
    };
    // A source larger than JSON's safe integer range cannot supply a v1 anchor.
    if anchor.file_bytes > (1_u64 << 53) - 1 {
        return Err(Reason::RangeInvalid);
    }
    Ok(anchor)
}
