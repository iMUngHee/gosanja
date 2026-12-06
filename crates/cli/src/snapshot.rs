use gosanja_core::bundle::{ArchiveOptions, StructureExport, StructureLayout};
use gosanja_core::write::{self, FsSource, SourceReader};
use gosanja_core::{bundle, publish, validate};
use gosanja_schema::bundle::STRUCTURE_POLICY_NAME;

use crate::command::{Failure, INPUT_FAILED, Options, REFUSED, VALIDATION_FAILED, fail, usage};
use crate::structure::AttachmentPolicy;

pub(super) fn validate(options: &Options) -> Result<(), Failure> {
    let [snapshot] = options.positional.as_slice() else {
        return Err(usage("validate takes one snapshot"));
    };
    // The version is decided from the manifest alone, before any table is opened and before
    // the root is resolved; unreadable tables become diagnostics, reported after that.
    let mut input = bundle::Input::open(snapshot)
        .map_err(|error| fail(INPUT_FAILED, format!("{}: {error}", snapshot.display())))?;
    let mut files = input.read_manifest();
    validate::check_version(&files)
        .map_err(|refusal| fail(REFUSED, format!("{}: {refusal}", snapshot.display())))?;
    input.read_tables(&mut files);
    let sources = match options.get("--root") {
        Some(root) => Some(FsSource::new(root).map_err(|e| {
            fail(
                INPUT_FAILED,
                format!("cannot read the root {}: {e}", root.display()),
            )
        })?),
        None => None,
    };
    let checked = validate::read_checked(&files, sources.as_ref().map(|s| s as &dyn SourceReader))
        .map_err(|refusal| fail(REFUSED, format!("{}: {refusal}", snapshot.display())))?;
    let diagnostics = checked.diagnostics;
    if diagnostics.is_empty() {
        return input
            .verify_sources(&checked.files)
            .and_then(|()| input.verify_structure(&files))
            .map_err(|error| {
                fail(
                    VALIDATION_FAILED,
                    format!("{}: {error}", snapshot.display()),
                )
            });
    }
    for diagnostic in &diagnostics {
        eprintln!("{}: {diagnostic}", snapshot.display());
    }
    Err(fail(
        VALIDATION_FAILED,
        format!("{} problem(s) in {}", diagnostics.len(), snapshot.display()),
    ))
}

pub(super) fn pack(options: &Options) -> Result<(), Failure> {
    let [directory] = options.positional.as_slice() else {
        return Err(usage("pack takes one snapshot directory"));
    };
    let out = options.require("--out")?;
    let config = options.get("--config");
    let omit = options.has("--without-structure-report");
    if omit && config.is_some() {
        return Err(usage(
            "--config and --without-structure-report cannot be combined",
        ));
    }
    let mut decided = None;
    publish::publish_bundle(&[directory], out, |_, file| {
        let mut export = ArchiveOptions {
            without_sources: options.has("--without-sources"),
            structure: StructureExport::Preserve,
        };
        let attachment;
        if omit {
            export.structure = StructureExport::Omit;
        } else {
            let mut input = bundle::Input::open(directory)?;
            if config.is_some() && input.has_structure_members()? {
                return Err(publish::PublishError::Refused(
                    "--config requires a directory without reserved structure members".into(),
                ));
            }
            let layout = input.structure_layout()?;
            let bare = directory.join(STRUCTURE_POLICY_NAME);
            let config = config
                .or_else(|| (layout == StructureLayout::BarePolicy).then_some(bare.as_path()));
            if let Some(config) = config {
                let policy = AttachmentPolicy::required(config).map_err(|failure| {
                    decided = Some(failure);
                    std::io::Error::other("policy selection failed")
                })?;
                let (graph, snapshot) = input.read_export_graph()?;
                attachment = policy.evaluate(&graph, &snapshot)?;
                export.structure = StructureExport::Attach {
                    attachment: &attachment,
                    expected: layout,
                };
            }
        }
        bundle::write_archive_with_options(directory, file, &export)
    })
    .map_err(|error| decided.unwrap_or_else(|| fail(error.exit_code(), error.to_string())))
}

pub(super) fn unpack(options: &Options) -> Result<(), Failure> {
    let [bundle] = options.positional.as_slice() else {
        return Err(usage("unpack takes one bundle"));
    };
    let out = options.require("--out")?;
    bundle::unpack(bundle, out).map_err(|error| fail(error.exit_code(), error.to_string()))
}

/// Compares two snapshots and publishes the diff. Nothing is written unless both inputs are
/// readable, of this engine's schema, valid and of one scope each.
pub(super) fn diff(options: &Options) -> Result<(), Failure> {
    let [old, new] = options.positional.as_slice() else {
        return Err(usage("diff takes two snapshots"));
    };
    let out = options.require("--out")?;
    let comparison = gosanja_core::diff::compare(old, new).map_err(|e| {
        let code = match e {
            gosanja_core::diff::CompareError::Invalid(_) => INPUT_FAILED,
            _ => REFUSED,
        };
        fail(code, e.to_string())
    })?;
    publish::publish_guarded(&[old, new], gosanja_schema::diff::FORMAT, out, |stage| {
        write::write_diff(stage, &comparison)
    })
    .map_err(|e| fail(e.exit_code(), e.to_string()))
}
