//! Guards the output path and replaces a completed snapshot or diff.
use gosanja_schema::snapshot::FORMAT;
use serde_json::Value;
use std::{fs, io, path::Path};

/// An unsafe output choice or a filesystem failure during publication.
#[derive(Debug)]
pub enum PublishError {
    Refused(String),
    Io(io::Error),
}
impl PublishError {
    #[must_use]
    pub const fn exit_code(&self) -> u8 {
        match self {
            Self::Refused(_) => 2,
            Self::Io(_) => 3,
        }
    }
}
impl From<io::Error> for PublishError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}
impl std::fmt::Display for PublishError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(reason) => f.write_str(reason),
            Self::Io(error) => error.fmt(f),
        }
    }
}
impl std::error::Error for PublishError {}

/// Whether `out` may be used: it is missing, an empty directory, or an earlier output whose
/// manifest has `format` equal to `marker`. `Ok(true)` means there is something to replace.
fn replaceable(out: &Path, marker: Option<&str>) -> Result<bool, PublishError> {
    let meta = match fs::symlink_metadata(out) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        other => other?,
    };
    if meta.is_dir() {
        if fs::read_dir(out)?.next().transpose()?.is_none() {
            return Ok(true);
        }
        let manifest = out.join("manifest.json");
        if let Some(marker) = marker
            && fs::symlink_metadata(&manifest).is_ok_and(|m| m.is_file())
            && fs::File::open(manifest)
                .ok()
                .and_then(|f| serde_json::from_reader::<_, Value>(f).ok())
                .is_some_and(|v| v["format"] == marker)
        {
            return Ok(true);
        }
    }
    let expected = marker.map_or_else(
        || "an empty directory".to_owned(),
        |marker| format!("an empty directory or an earlier {marker}"),
    );
    Err(PublishError::Refused(format!(
        "{} is not {expected}",
        out.display()
    )))
}

/// Writes a snapshot of `root` to a private sibling directory and installs it after the writer
/// succeeds.
///
/// # Errors
/// Refuses overlapping paths and unrelated output. Returns filesystem and writer errors.
pub fn publish(
    root: &Path,
    out: &Path,
    write: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<(), PublishError> {
    publish_guarded(&[root], FORMAT, out, write)
}

/// Writes to a private sibling directory of `out` and installs it after the writer succeeds.
///
/// `out` may not be, contain or lie inside any of `protected`, after links are resolved, and an
/// existing non-empty `out` is replaced only when its manifest's `format` is `marker`.
///
/// # Errors
/// Refuses overlapping paths and unrelated output. Returns filesystem and writer errors.
pub fn publish_guarded(
    protected: &[&Path],
    marker: &str,
    out: &Path,
    write: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<(), PublishError> {
    publish_with(
        protected,
        Some(marker),
        out,
        |stage| Ok(write(stage)?),
        |a, b| fs::rename(a, b),
    )
}

pub(crate) fn publish_empty(
    protected: &[&Path],
    out: &Path,
    write: impl FnOnce(&Path) -> Result<(), PublishError>,
) -> Result<(), PublishError> {
    publish_with(protected, None, out, write, |a, b| fs::rename(a, b))
}

fn publish_with(
    protected: &[&Path],
    marker: Option<&str>,
    out: &Path,
    write: impl FnOnce(&Path) -> Result<(), PublishError>,
    install: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> Result<(), PublishError> {
    let out = guarded_path(protected, out, "directory")?;
    let parent = out.parent().expect("guarded output has a parent");
    // An output that must stay is refused before the work of writing. The turn keeps another
    // publisher from renaming the output while its manifest is read.
    let turn = publishing_turn(parent)?;
    replaceable(&out, marker)?;
    drop(turn);
    let stage = tempfile::tempdir_in(parent)?;
    write(stage.path())?;
    // Serialize competing publishers across the check and both renames.
    let _turn = publishing_turn(parent)?;
    if !replaceable(&out, marker)? {
        install(stage.path(), &out)?;
        return Ok(());
    }
    let backup = tempfile::tempdir_in(parent)?;
    let old = backup.path().join("previous");
    fs::rename(&out, &old)?;
    if let Err(failure) = install(stage.path(), &out) {
        if let Err(restore) = fs::rename(&old, &out) {
            let preserved = backup.keep();
            return Err(io::Error::other(format!(
                "install failed ({failure}); rollback failed ({restore}); previous output at {}",
                preserved.join("previous").display()
            ))
            .into());
        }
        return Err(failure.into());
    }
    Ok(())
}

/// Publishes a finished bundle file under a new name.
///
/// # Errors
///
/// Refuses a colliding or overlapping path. Returns writer and installation errors.
pub fn publish_bundle(
    protected: &[&Path],
    out: &Path,
    write: impl FnOnce(&Path, &mut fs::File) -> Result<(), PublishError>,
) -> Result<(), PublishError> {
    publish_bundle_with(protected, out, write, |file, out| {
        file.persist_noclobber(out)
            .map(drop)
            .map_err(|error| error.error)
    })
}

fn publish_bundle_with(
    protected: &[&Path],
    out: &Path,
    write: impl FnOnce(&Path, &mut fs::File) -> Result<(), PublishError>,
    install: impl FnOnce(tempfile::NamedTempFile, &Path) -> io::Result<()>,
) -> Result<(), PublishError> {
    let out = guarded_path(protected, out, "bundle file")?;
    let collision = || PublishError::Refused(format!("{} already exists", out.display()));
    match fs::symlink_metadata(&out) {
        Ok(_) => return Err(collision()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let parent = out
        .parent()
        .ok_or_else(|| PublishError::Refused("output needs a parent".into()))?;
    let stage = tempfile::tempdir_in(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    write(stage.path(), file.as_file_mut())?;
    file.as_file().sync_all()?;
    install(file, &out).map_err(|error| {
        if error.kind() == io::ErrorKind::AlreadyExists {
            collision()
        } else {
            io::Error::new(
                error.kind(),
                format!("cannot install {}: {}", out.display(), error),
            )
            .into()
        }
    })
}

fn guarded_path(
    protected: &[&Path],
    out: &Path,
    kind: &str,
) -> Result<std::path::PathBuf, PublishError> {
    let protected = protected
        .iter()
        .map(|dir| dir.canonicalize())
        .collect::<io::Result<Vec<_>>>()?;
    let name_required = || PublishError::Refused(format!("output must name a {kind}"));
    // Path normalization drops a trailing dot. Inspect the spelling before resolving links.
    let leaf = out
        .as_os_str()
        .as_encoded_bytes()
        .rsplit(|&b| std::path::is_separator(char::from(b)))
        .find(|component| !component.is_empty());
    let resolves_directory = matches!(leaf, Some(b"." | b".."));
    #[cfg(windows)]
    let resolves_directory = resolves_directory
        || matches!(
            out.components().next_back(),
            Some(std::path::Component::CurDir | std::path::Component::ParentDir)
        );
    if resolves_directory && kind != "directory" {
        return Err(name_required());
    }
    let absolute = if resolves_directory {
        let directory_error = |err: io::Error| match err.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => name_required(),
            _ => err.into(),
        };
        // Win32 can remove a trailing parent component before visiting the directory.
        #[cfg(windows)]
        if out.ends_with("..")
            && let Some(through) = out.parent().filter(|path| !path.as_os_str().is_empty())
            && !through.metadata().map_err(directory_error)?.is_dir()
        {
            return Err(name_required());
        }
        let resolved = out.canonicalize().map_err(directory_error)?;
        #[cfg(windows)]
        if !resolved.metadata().map_err(directory_error)?.is_dir() {
            return Err(name_required());
        }
        resolved
    } else {
        std::path::absolute(out)?
    };
    let name = absolute.file_name().ok_or_else(name_required)?;
    let parent = absolute
        .parent()
        .ok_or_else(|| PublishError::Refused("output needs a parent".into()))?;
    let parent = parent.canonicalize().map_err(|err| match err.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => PublishError::Refused(format!(
            "output parent {} must be an existing directory",
            parent.display()
        )),
        _ => err.into(),
    })?;
    if !parent.is_dir() {
        return Err(PublishError::Refused(
            "output parent must be a directory".into(),
        ));
    }
    let out = parent.join(name);
    if let Some(dir) = protected
        .iter()
        .find(|dir| out.starts_with(dir) || dir.starts_with(&out))
    {
        return Err(PublishError::Refused(format!(
            "output overlaps {}",
            dir.display()
        )));
    }
    Ok(out)
}

/// Waits for the publishers already installing into `parent`, and holds off later ones until
/// the handle is dropped.
#[cfg(not(windows))]
fn publishing_turn(parent: &Path) -> io::Result<fs::File> {
    let directory = fs::File::open(parent)?;
    directory.lock()?;
    Ok(directory)
}

/// Waits for the publishers already installing into `parent`, and holds off later ones until
/// the handle is dropped.
///
/// Windows locks no directory, so a file in it is held instead: opened for one handle at a
/// time, and removed with that handle, also when the process is killed. A file that already
/// has the name is held the same way and left where it is.
#[cfg(windows)]
fn publishing_turn(parent: &Path) -> io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    let path = parent.join(".gosanja-publish.lock");
    let open = || {
        let created = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
            .open(&path);
        match created {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                fs::OpenOptions::new().read(true).share_mode(0).open(&path)
            }
            created => created,
        }
    };
    let mut refusals = 0;
    loop {
        match open() {
            Err(error) if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => {}
            // The file of an earlier publisher is going away. A directory that forbids
            // writing or is gone gives the same errors, and gives them every time.
            Err(error)
                if refusals < 100
                    && matches!(
                        error.kind(),
                        io::ErrorKind::PermissionDenied | io::ErrorKind::NotFound
                    ) =>
            {
                refusals += 1;
            }
            opened => return opened,
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_destination_created_during_bundle_staging_is_left_intact() {
        use std::io::Write;
        let temp = tempfile::tempdir().unwrap();
        let out = temp.path().join("snapshot.gj");
        let result = publish_bundle(&[], &out, |_, file| {
            file.write_all(b"new bytes")?;
            fs::write(&out, b"other producer")?;
            Ok(())
        });
        assert_eq!(result.unwrap_err().exit_code(), 2);
        assert_eq!(fs::read(out).unwrap(), b"other producer");
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
    }

    #[test]
    fn an_unsupported_bundle_installation_releases_the_complete_stage() {
        use std::io::Write;
        let temp = tempfile::tempdir().unwrap();
        let out = temp.path().join("snapshot.gj");
        let error = publish_bundle_with(
            &[],
            &out,
            |_, file| {
                file.write_all(b"complete staged bundle")?;
                Ok(())
            },
            |_, _| Err(io::ErrorKind::Unsupported.into()),
        )
        .unwrap_err();
        assert_eq!(error.exit_code(), 3);
        assert!(error.to_string().contains("cannot install"));
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
    }

    #[test]
    fn final_rename_failure_restores_previous_directory() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("src");
        let out = temp.path().join("out");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&out).unwrap();
        let bytes = br#"{"format":"gosanja-snapshot","other":42}"#;
        fs::write(out.join("manifest.json"), bytes).unwrap();
        fs::write(out.join("data"), [0, 255]).unwrap();
        let err = publish_with(
            &[&root],
            Some(FORMAT),
            &out,
            |stage| Ok(fs::write(stage.join("new"), "new")?),
            |_, destination| {
                assert!(!destination.exists());
                Err(io::Error::other("injected install failure"))
            },
        )
        .unwrap_err();
        assert_eq!(err.exit_code(), 3);
        assert_eq!(fs::read(out.join("manifest.json")).unwrap(), bytes);
        assert_eq!(fs::read(out.join("data")).unwrap(), [0, 255]);
        assert_eq!(fs::read_dir(out).unwrap().count(), 2);
    }

    #[test]
    fn final_rename_failure_restores_an_earlier_diff() {
        let temp = tempfile::tempdir().unwrap();
        let old = temp.path().join("old");
        let new = temp.path().join("new");
        let out = temp.path().join("out");
        for dir in [&old, &new, &out] {
            fs::create_dir(dir).unwrap();
        }
        let bytes = br#"{"format":"gosanja-diff","schema":"0.1"}"#;
        fs::write(out.join("manifest.json"), bytes).unwrap();
        fs::write(out.join("entities.jsonl"), [0, 255, b'\n']).unwrap();
        let err = publish_with(
            &[&old, &new],
            Some("gosanja-diff"),
            &out,
            |stage| Ok(fs::write(stage.join("manifest.json"), "replacement")?),
            |_, destination| {
                assert!(!destination.exists(), "the earlier diff was moved aside");
                Err(io::Error::other("injected install failure"))
            },
        )
        .unwrap_err();
        assert_eq!(err.exit_code(), 3);
        assert_eq!(fs::read(out.join("manifest.json")).unwrap(), bytes);
        assert_eq!(
            fs::read(out.join("entities.jsonl")).unwrap(),
            [0, 255, b'\n']
        );
        assert_eq!(fs::read_dir(&out).unwrap().count(), 2);
        assert_eq!(
            fs::read_dir(temp.path()).unwrap().count(),
            3,
            "no staging or backup directory is left beside the output"
        );
    }
}
