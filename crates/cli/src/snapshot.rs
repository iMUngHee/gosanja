use std::io::{self, Write};

use gosanja_core::bundle::{
    ArchiveOptions, Opened, SnapshotInputRefused, StructureExport, StructureLayout,
};
use gosanja_core::diff::{self, CompareError};
use gosanja_core::write::{self, FsSource, SourceReader};
use gosanja_core::{bundle, publish, validate};
use gosanja_schema::bundle::STRUCTURE_POLICY_NAME;
use gosanja_schema::diff::Manifest;

use crate::command::{
    Failure, INPUT_FAILED, Options, REFUSED, VALIDATION_FAILED, fail, tell, usage, written,
};
use crate::structure::AttachmentPolicy;

mod summary;
use summary::{Summary, different_builds};

pub(super) fn validate(options: &Options) -> Result<(), Failure> {
    let [snapshot] = options.positional.as_slice() else {
        return Err(usage("validate takes one snapshot or comparison bundle"));
    };
    // The version is decided from the manifest alone, before any table is opened and before
    // the root is resolved; unreadable tables become diagnostics, reported after that.
    let mut input = match bundle::admit(snapshot).map_err(|error| {
        fail(
            error.exit_code(),
            format!("{}: {error}", snapshot.display()),
        )
    })? {
        Opened::Snapshot(input) => input,
        Opened::Comparison(_) if options.get("--root").is_some() => {
            return Err(usage("--root requires a single snapshot"));
        }
        Opened::Comparison(comparison) => {
            return comparison.verify().map(drop).map_err(|error| {
                let code = match &error {
                    publish::PublishError::Refused(_) => REFUSED,
                    publish::PublishError::Io(error)
                        if error.kind() == std::io::ErrorKind::InvalidData =>
                    {
                        VALIDATION_FAILED
                    }
                    publish::PublishError::Io(_) => INPUT_FAILED,
                };
                fail(code, format!("{}: {error}", snapshot.display()))
            });
        }
    };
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
        tell(format_args!("{}: {diagnostic}", snapshot.display()));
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
    let without_sources = options.has("--without-sources");
    if options.has("--comparison") {
        if config.is_some() || omit || without_sources {
            return Err(usage(
                "--comparison cannot be combined with snapshot pack options",
            ));
        }
        return publish::publish_bundle(&[directory], out, |_, file| {
            if directory.is_file() && matches!(bundle::admit(directory)?, Opened::Comparison(_)) {
                return Err(publish::PublishError::Refused(
                    "comparison pack expects the directory restored by unpack".into(),
                ));
            }
            bundle::pack_comparison(directory, file)
        })
        .map_err(|error| fail(error.exit_code(), error.to_string()));
    }
    if omit && config.is_some() {
        return Err(usage(
            "--config and --without-structure-report cannot be combined",
        ));
    }
    let mut decided = None;
    publish::publish_bundle(&[directory], out, |_, file| {
        let mut export = ArchiveOptions {
            without_sources,
            structure: StructureExport::Preserve,
        };
        let mut input = bundle::Input::open(directory).map_err(|error| {
            if SnapshotInputRefused::matches(&error) {
                publish::PublishError::Refused(error.to_string())
            } else {
                error.into()
            }
        })?;
        let attachment;
        if omit {
            export.structure = StructureExport::Omit;
        } else {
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

/// Compares two snapshots and publishes the diff, or describes it on stdout when no output is
/// named. Nothing is written unless both inputs are readable, of this engine's schema and valid.
pub(super) fn diff(options: &Options) -> Result<(), Failure> {
    let [old, new] = options.positional.as_slice() else {
        return Err(usage("diff takes two snapshots"));
    };
    if options.get("--out").is_none() && !options.has("--bundle") {
        let compared = diff::compare_snapshots(old, new).map_err(|e| refused(&e))?;
        let mut stdout = io::stdout().lock();
        return written(write!(stdout, "{}", Summary(&compared)).and_then(|()| stdout.flush()));
    }
    let out = options.require("--out")?;
    if options.has("--bundle") {
        let mut manifest = None;
        publish::publish_bundle(&[old, new], out, |_, file| {
            manifest = Some(bundle::write_comparison(old, new, file)?);
            Ok(())
        })
        .map_err(|error| fail(error.exit_code(), error.to_string()))?;
        tell_of_builds(manifest.as_ref());
        return Ok(());
    }
    let comparison = diff::compare(old, new).map_err(|e| refused(&e))?;
    tell_of_builds(Some(&comparison.manifest));
    publish::publish_guarded(&[old, new], gosanja_schema::diff::FORMAT, out, |stage| {
        write::write_diff(stage, &comparison)
    })
    .map_err(|e| fail(e.exit_code(), e.to_string()))
}

fn tell_of_builds(manifest: Option<&Manifest>) {
    if let Some(line) = manifest.and_then(different_builds) {
        tell(format_args!("{line}"));
    }
}

fn refused(error: &CompareError) -> Failure {
    let code = match error {
        CompareError::Invalid(diagnostic) if diagnostic.code != "comparison-kind" => INPUT_FAILED,
        _ => REFUSED,
    };
    fail(code, error.to_string())
}
