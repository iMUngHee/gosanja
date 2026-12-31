use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use gosanja_schema::bundle::{
    COMPARISON_NAME, ComparisonArchive, ComparisonDescriptor, ComparisonSide, DIFF_NAMES, Entry,
    SOURCES_NAME, STRUCTURE_NAMES, crc32,
};
use gosanja_schema::diff::Manifest;

use super::super::{
    Input, SnapshotInputRefused, StructureLayout, checked_graph, invalid, regular_bytes,
};
use super::{
    CheckedSide, DiffFiles, SnapshotParts, check_derivation, derive, diff_id, read_diff,
    source_union,
};
use crate::publish::PublishError;
use crate::write::serialise_diff;

/// Writes a comparison from two individual snapshots to a private ZIP file, and returns the
/// manifest of its diff.
///
/// # Errors
///
/// Refuses invalid, incompatible or oversized inputs and returns publication I/O errors.
pub fn write_comparison(
    old: &Path,
    new: &Path,
    output: &mut File,
) -> Result<Manifest, PublishError> {
    let (old, new) = (load(old)?, load(new)?);
    let comparison = derive(&old.1, &new.1)?;
    write_members(old, new, &serialise_diff(&comparison), output)?;
    Ok(comparison.manifest)
}

/// Packs the three exact component directories restored by comparison unpack.
///
/// # Errors
///
/// Refuses unexpected members, invalid graphs or a diff that does not match them.
pub fn pack_comparison(root: &Path, output: &mut File) -> Result<(), PublishError> {
    check_directory(root, &["old", "new", "diff"], true)?;
    let diff = root.join("diff");
    check_directory(&diff, &DIFF_NAMES, false)?;
    let (old, new) = (load(&root.join("old"))?, load(&root.join("new"))?);
    let files = read_diff(|name, limit| regular_bytes(&diff.join(name), limit))?;
    check_derivation(&old.1, &new.1, &files)?;
    write_members(old, new, &files, output)
}

fn check_directory(dir: &Path, allowed: &[&str], children_are_directories: bool) -> io::Result<()> {
    let mut names = BTreeSet::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let kind = entry.file_type()?;
        if !name.to_str().is_some_and(|name| allowed.contains(&name))
            || (if children_are_directories {
                !kind.is_dir()
            } else {
                !kind.is_file()
            })
        {
            return Err(invalid(format!(
                "{}: unexpected comparison directory member",
                entry.path().display()
            )));
        }
        names.insert(name);
    }
    if names.len() != allowed.len() {
        return Err(invalid(format!(
            "{}: incomplete comparison component directory",
            dir.display()
        )));
    }
    Ok(())
}

fn load(path: &Path) -> Result<(Input, CheckedSide), PublishError> {
    let mut input = Input::open(path).map_err(|error| {
        if SnapshotInputRefused::matches(&error) {
            PublishError::Refused(error.to_string())
        } else {
            error.into()
        }
    })?;
    let names = input.names(true)?;
    let (files, snapshot, symbols) =
        checked_graph(true, |name, limit| input.read_member(name, limit))?;
    let sources = input.sources(&names, &snapshot.files)?;
    let structure = match StructureLayout::from_names(&names)? {
        StructureLayout::Absent => None,
        StructureLayout::BarePolicy => {
            return Err(invalid("a comparison needs a complete existing structure attachment; pack or remove the bare policy first").into());
        }
        StructureLayout::Attached => Some(input.read_structure(&files)?),
    };
    Ok((
        input,
        CheckedSide {
            parts: SnapshotParts {
                files,
                sources,
                structure,
            },
            snapshot,
            symbols,
        },
    ))
}

enum Body<'a> {
    Bytes(&'a [u8]),
    Original(u64),
}

impl Body<'_> {
    fn size(&self) -> u64 {
        match self {
            Self::Bytes(bytes) => bytes.len() as u64,
            Self::Original(size) => *size,
        }
    }
}

fn component_members<'a>(
    members: &mut BTreeMap<String, Body<'a>>,
    side: ComparisonSide,
    parts: &'a SnapshotParts,
) {
    for (name, bytes) in parts.files.named() {
        members.insert(
            side.member(name),
            Body::Bytes(bytes.expect("checked graph member")),
        );
    }
    if let Some(sources) = &parts.sources {
        members.insert(side.member(SOURCES_NAME), Body::Bytes(&sources.descriptor));
    }
    if let Some(attachment) = &parts.structure {
        for name in STRUCTURE_NAMES {
            members.insert(
                side.member(name),
                Body::Bytes(attachment.member(name).expect("known structure member")),
            );
        }
    }
}

fn layout(members: &BTreeMap<String, Body<'_>>) -> io::Result<ComparisonArchive> {
    let mut offset = 0;
    let mut entries = Vec::new();
    for (name, body) in members {
        let size = u32::try_from(body.size()).map_err(invalid)?;
        let entry = Entry::comparison(name, offset, size, 0).map_err(invalid)?;
        offset += entry.header_size() + entry.size();
        entries.push(entry);
    }
    ComparisonArchive::new(entries).map_err(invalid)
}

fn write_members(
    (mut old_input, old): (Input, CheckedSide),
    (mut new_input, new): (Input, CheckedSide),
    diff: &DiffFiles,
    output: &mut File,
) -> Result<(), PublishError> {
    let descriptor = ComparisonDescriptor::new(
        old.parts.files.snapshot_id(),
        new.parts.files.snapshot_id(),
        diff_id(diff),
    )
    .map_err(invalid)?
    .with_composite(old.snapshot.is_composite() || new.snapshot.is_composite())
    .bytes();
    let originals = source_union(old.parts.sources.as_ref(), new.parts.sources.as_ref())?;
    let mut members = BTreeMap::new();
    members.insert(COMPARISON_NAME.to_owned(), Body::Bytes(&descriptor));
    component_members(&mut members, ComparisonSide::Old, &old.parts);
    component_members(&mut members, ComparisonSide::New, &new.parts);
    for (name, bytes) in diff {
        members.insert(format!("diff-{name}"), Body::Bytes(bytes));
    }
    for (name, size) in originals {
        members.insert(name, Body::Original(size));
    }
    let planned = layout(&members).map_err(|error| {
        invalid(format!("{error}; to reduce a comparison, pack each snapshot with --without-sources or use three directories"))
    })?;
    let old_sources = old.parts.sources.as_ref();
    let new_sources = new.parts.sources.as_ref();
    let mut written = Vec::new();
    for entry in planned.entries() {
        let name = entry.name();
        let source;
        let bytes = match &members[name] {
            Body::Bytes(bytes) => *bytes,
            Body::Original(size) => {
                if old_sources.is_some_and(|sources| sources.members.contains_key(name)) {
                    // Verify the new input too, even though the archive stores one copy.
                    if new_sources.is_some_and(|sources| sources.members.contains_key(name)) {
                        new_input.read_source(name, *size)?;
                    }
                    source = old_input.read_source(name, *size)?;
                } else {
                    source = new_input.read_source(name, *size)?;
                }
                &source
            }
        };
        let written_entry =
            Entry::comparison(name, entry.offset(), entry.size(), crc32(bytes)).map_err(invalid)?;
        output.write_all(&written_entry.local_header())?;
        output.write_all(bytes)?;
        written.push(written_entry);
    }
    output.write_all(&ComparisonArchive::new(written).map_err(invalid)?.trailer())?;
    Ok(())
}
