use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub const PATCH_LIMIT: usize = 16 * 1024 * 1024;
pub const BLOB_LIMIT: usize = 32 * 1024 * 1024;
const REPOSITORY_OPTIONS: &[&str] = &[
    "--no-pager",
    "--no-replace-objects",
    "--no-lazy-fetch",
    "--no-optional-locks",
    "--literal-pathspecs",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.quotePath=true",
    "-c",
    "diff.algorithm=myers",
    "-c",
    "diff.indentHeuristic=true",
    "-c",
    "diff.submodule=short",
];
const MAX_HISTORY: usize = 65_536;
const MAX_COMMANDS: usize = 24_000;
const DEADLINE: Duration = Duration::from_secs(30);
const STDERR_LIMIT: usize = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Read,
    Limit,
    Malformed,
    PathMismatch,
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Read => "Git could not read the requested repository data",
            Self::Limit => "Git command exceeded its work limit",
            Self::Malformed => "Git output did not have the expected format",
            Self::PathMismatch => "Git output refers to another path",
        })
    }
}

impl std::error::Error for Error {}

pub struct Git {
    binary: PathBuf,
    search_path: OsString,
    root: PathBuf,
    settings: tempfile::TempDir,
    pub calls: usize,
    command_limit: usize,
    pub object_format: &'static str,
    pub version: String,
}

#[derive(Clone, Copy)]
pub enum PatchAlignment {
    Myers,
    IndentedMyers,
    IndentedHistogram,
}

#[derive(Debug)]
pub struct Commit {
    pub oid: String,
    pub parent: String,
    pub merge: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub old: Option<String>,
    pub new: Option<String>,
    pub added: Option<u32>,
    pub removed: Option<u32>,
}

impl Git {
    pub fn open(root: &Path) -> crate::Result<Self> {
        let search_path = std::env::var_os("PATH").ok_or("PATH is required to locate Git")?;
        let executable = if cfg!(windows) { "git.exe" } else { "git" };
        let binary = std::env::split_paths(&search_path)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(executable))
            .find(|path| path.is_file())
            .ok_or("Git is required on PATH")?
            .canonicalize()?;
        let settings = tempfile::tempdir()?;
        fs::write(settings.path().join("empty"), [])?;
        fs::create_dir(settings.path().join("hooks"))?;
        let mut git = Self {
            binary,
            search_path,
            root: root.canonicalize()?,
            settings,
            calls: 0,
            command_limit: MAX_COMMANDS,
            object_format: "",
            version: String::new(),
        };
        let version = git.read(&["version"], None, 128)?;
        std::str::from_utf8(&version)?
            .strip_prefix("git version ")
            .and_then(|version| version.strip_suffix('\n'))
            .filter(|version| !version.is_empty() && !version.chars().any(char::is_control))
            .ok_or("unexpected output from git version")?
            .clone_into(&mut git.version);
        let mut parts = git.version.split('.');
        let mut number = || {
            parts
                .next()
                .filter(|part| part.bytes().all(|b| b.is_ascii_digit()))?
                .parse::<u32>()
                .ok()
        };
        if number()
            .zip(number())
            .is_none_or(|version| version < (2, 45))
        {
            return Err(format!("Git 2.45 or newer is required; found {}", git.version).into());
        }
        let bytes = git.read(&["rev-parse", "--show-object-format"], None, 64)?;
        git.object_format = match bytes.as_slice() {
            b"sha1\n" => "sha1",
            b"sha256\n" => "sha256",
            _ => return Err("Git repository must use sha1 or sha256".into()),
        };
        if git.read(&["rev-parse", "--show-prefix"], None, 4096)? != b"\n" {
            return Err("pass the repository root or a bare repository to --repo".into());
        }
        match git
            .read(&["rev-parse", "--is-shallow-repository"], None, 64)?
            .as_slice()
        {
            b"false\n" => (),
            b"true\n" => {
                return Err(format!(
                    "repository is shallow at {}; use a complete Git history",
                    root.display()
                )
                .into());
            }
            _ => return Err("unexpected output from git rev-parse --is-shallow-repository".into()),
        }
        Ok(git)
    }

    pub fn limit_remaining_commands(&mut self, remaining: usize) {
        self.command_limit = self.command_limit.min(self.calls.saturating_add(remaining));
    }

    pub fn command_budget_exhausted(&self) -> bool {
        self.calls >= self.command_limit
    }

    pub fn oid(&self, value: &[u8]) -> Result<String, Error> {
        let len = if self.object_format == "sha1" { 40 } else { 64 };
        if value.len() != len
            || !value
                .iter()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            return Err(Error::Malformed);
        }
        Ok(std::str::from_utf8(value)
            .map_err(|_| Error::Malformed)?
            .to_owned())
    }

    pub fn revision(&mut self, user_revision: &OsStr) -> crate::Result<String> {
        let mut peeled = user_revision.to_owned();
        peeled.push("^{commit}");
        let raw = self.read(
            &[
                OsStr::new("rev-parse"),
                OsStr::new("--verify"),
                OsStr::new("--end-of-options"),
                &peeled,
            ],
            None,
            128,
        )?;
        Ok(self.oid(raw.strip_suffix(b"\n").ok_or(Error::Malformed)?)?)
    }

    pub fn interval(&mut self, old: &str, new: &str) -> Result<Option<Vec<Commit>>, Error> {
        if old == new {
            return Ok(Some(vec![]));
        }
        let range = format!("{old}..{new}");
        let limit = format!("--max-count={}", MAX_HISTORY + 1);
        let bytes = self.read(
            &["rev-list", "--first-parent", "--parents", &limit, &range],
            None,
            PATCH_LIMIT,
        )?;
        let mut expected = new.to_owned();
        let mut commits = Vec::new();
        for line in lines(&bytes) {
            let mut tokens = line.split(|&byte| byte == b' ');
            let oid = self.oid(tokens.next().ok_or(Error::Malformed)?)?;
            if oid != expected {
                return Ok(None);
            }
            let Some(parent) = tokens.next() else {
                return Ok(None);
            };
            let parent = self.oid(parent)?;
            let mut merge = false;
            for additional_parent in tokens {
                self.oid(additional_parent)?;
                merge = true;
            }
            expected.clone_from(&parent);
            commits.push(Commit { oid, parent, merge });
            if commits.len() > MAX_HISTORY {
                return Ok(None);
            }
        }
        Ok((expected == old).then_some(commits))
    }

    pub fn is_ancestor(&mut self, ancestor: &str, descendant: &str) -> Result<bool, Error> {
        let (_, matched) = self.read_status(
            &["merge-base", "--is-ancestor", ancestor, descendant],
            None,
            64,
            true,
        )?;
        Ok(matched)
    }

    pub fn subject(&mut self, oid: &str) -> String {
        let Ok(bytes) = self.read(
            &[
                "show",
                "-s",
                "--format=%s",
                "--encoding=UTF-8",
                "--no-notes",
                "--no-show-signature",
                "--no-decorate",
                "--no-color",
                oid,
                "--",
            ],
            None,
            4097,
        ) else {
            return String::new();
        };
        bytes
            .strip_suffix(b"\n")
            .and_then(|line| std::str::from_utf8(line).ok())
            .unwrap_or_default()
            .to_owned()
    }

    pub fn file_changes(
        &mut self,
        parent: &str,
        oid: &str,
    ) -> Result<(Vec<FileChange>, bool), Error> {
        let bytes = self.read(
            &[
                "diff",
                "--raw",
                "--numstat",
                "-z",
                "--find-renames=50%",
                "-l0",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--ignore-submodules=none",
                parent,
                oid,
                "--",
            ],
            Some(oid),
            PATCH_LIMIT,
        )?;
        parse_file_changes(&bytes)
    }

    pub fn blob_id(&mut self, oid: &str, path: &str) -> Result<Option<String>, Error> {
        let bytes = self.read(
            &["ls-tree", "-z", "--full-tree", oid, "--", path],
            None,
            64 * 1024,
        )?;
        if bytes.is_empty() {
            return Ok(None);
        }
        let line = bytes.strip_suffix(b"\0").ok_or(Error::Malformed)?;
        let (meta, exact) = line.split_once_byte(b'\t').ok_or(Error::Malformed)?;
        if exact != path.as_bytes() {
            return Err(Error::PathMismatch);
        }
        let parts: Vec<_> = meta.split(|&b| b == b' ').collect();
        match parts.as_slice() {
            [b"100644" | b"100755", b"blob", blob] => self.oid(blob).map(Some),
            [_, _, _] => Ok(None),
            _ => Err(Error::Malformed),
        }
    }

    pub fn blob(&mut self, oid: &str) -> Result<Vec<u8>, Error> {
        self.read(&["cat-file", "blob", oid], None, BLOB_LIMIT)
    }

    pub fn patch(
        &mut self,
        parent: &str,
        oid: &str,
        path: &str,
        alignment: PatchAlignment,
    ) -> Result<Vec<u8>, Error> {
        let (algorithm, indent) = match alignment {
            PatchAlignment::Myers => ("--diff-algorithm=myers", "--no-indent-heuristic"),
            PatchAlignment::IndentedMyers => ("--diff-algorithm=myers", "--indent-heuristic"),
            PatchAlignment::IndentedHistogram => {
                ("--diff-algorithm=histogram", "--indent-heuristic")
            }
        };
        self.read(
            &[
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--no-renames",
                algorithm,
                indent,
                "--src-prefix=a/",
                "--dst-prefix=b/",
                "--unified=0",
                "--inter-hunk-context=0",
                "--output-indicator-new=+",
                "--output-indicator-old=-",
                "--output-indicator-context= ",
                parent,
                oid,
                "--",
                path,
            ],
            Some(oid),
            PATCH_LIMIT,
        )
    }

    pub fn log_lines(
        &mut self,
        old: &str,
        new: &str,
        path: &str,
        first: u32,
        last: u32,
    ) -> Result<Vec<u8>, Error> {
        let extent = format!("{first},{last}:{path}");
        let interval = format!("{old}..{new}");
        self.read(
            &[
                "log",
                "--first-parent",
                "--diff-merges=first-parent",
                "--find-renames=50%",
                "-l0",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--no-notes",
                "--no-show-signature",
                "--no-decorate",
                "--no-indent-heuristic",
                "--src-prefix=a/",
                "--dst-prefix=b/",
                "--format=%x00%H%x00",
                "-L",
                &extent,
                &interval,
                "--",
            ],
            Some(new),
            PATCH_LIMIT,
        )
    }

    pub fn blame_lines(
        &mut self,
        old: &str,
        new: &str,
        path: &str,
        first: u32,
        last: u32,
    ) -> Result<Vec<u8>, Error> {
        let extent = format!("{first},{last}");
        let interval = format!("{old}..{new}");
        self.read(
            &[
                "blame",
                "--no-textconv",
                "--ignore-revs-file",
                "",
                "--reverse",
                "--first-parent",
                "--line-porcelain",
                "-L",
                &extent,
                &interval,
                "--",
                path,
            ],
            Some(old),
            PATCH_LIMIT,
        )
    }

    fn read<S: AsRef<OsStr>>(
        &mut self,
        arguments: &[S],
        attrs: Option<&str>,
        limit: usize,
    ) -> Result<Vec<u8>, Error> {
        self.read_status(arguments, attrs, limit, false)
            .map(|(bytes, _)| bytes)
    }

    fn read_status<S: AsRef<OsStr>>(
        &mut self,
        arguments: &[S],
        attrs: Option<&str>,
        limit: usize,
        allow_status_one: bool,
    ) -> Result<(Vec<u8>, bool), Error> {
        if self.command_budget_exhausted() {
            return Err(Error::Limit);
        }
        self.calls += 1;
        let empty = self.settings.path().join("empty");
        let hooks = self.settings.path().join("hooks");
        let mut cmd = Command::new(&self.binary);
        Command::env_clear(&mut cmd);
        Command::envs(
            &mut cmd,
            [
                ("LC_ALL", "C"),
                ("TZ", "UTC"),
                ("GIT_CONFIG_NOSYSTEM", "1"),
                ("GIT_ATTR_NOSYSTEM", "1"),
                ("GIT_ALLOW_PROTOCOL", ""),
                ("GIT_TERMINAL_PROMPT", "0"),
            ],
        );
        Command::env(&mut cmd, "PATH", &self.search_path);
        cmd.envs([("GIT_CONFIG_GLOBAL", &empty), ("GIT_GRAFT_FILE", &empty)]);
        if let Some(system_root) = std::env::var_os("SYSTEMROOT") {
            Command::env(&mut cmd, "SYSTEMROOT", system_root);
        }
        // Older Git can reject repository options before dispatching the version command.
        if arguments.first().map(AsRef::as_ref) != Some(OsStr::new("version")) {
            cmd.arg("-C").arg(&self.root).args(REPOSITORY_OPTIONS);
            for (key, file) in [("core.attributesFile=", empty), ("core.hooksPath=", hooks)] {
                let mut option = OsString::from(key);
                option.push(file);
                cmd.arg("-c").arg(option);
            }
            if let Some(attrs) = attrs {
                cmd.arg(format!("--attr-source={attrs}"));
            }
        }
        cmd.args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|error| {
            report_failure(arguments, &error, &[]);
            Error::Read
        })?;
        let stdout = child.stdout.take().expect("piped Git stdout");
        let stderr = child.stderr.take().expect("piped Git stderr");
        let start = Instant::now();
        std::thread::scope(|scope| {
            let stderr = scope.spawn(move || stderr_tail(stderr));
            let (tx, rx) = mpsc::sync_channel(1);
            scope.spawn(move || {
                let mut bytes = Vec::new();
                let result = stdout
                    .take(limit as u64 + 1)
                    .read_to_end(&mut bytes)
                    .map(|_| bytes);
                let _ = tx.send(result);
            });
            let bytes = match rx.recv_timeout(DEADLINE) {
                Ok(Ok(bytes)) if bytes.len() <= limit => Ok(bytes),
                Ok(Err(_)) => Err(Error::Read),
                _ => Err(Error::Limit),
            };
            let result = bytes.and_then(|bytes| {
                loop {
                    match child.try_wait() {
                        Ok(Some(status))
                            if status.success() || allow_status_one && status.code() == Some(1) =>
                        {
                            return Ok((bytes, status.success()));
                        }
                        Ok(None) if start.elapsed() < DEADLINE => {
                            std::thread::sleep(Duration::from_millis(1));
                        }
                        Ok(None) => return Err(Error::Limit),
                        Ok(Some(_)) | Err(_) => return Err(Error::Read),
                    }
                }
            });
            if let Err(error) = &result {
                let _ = child.kill();
                let _ = child.wait();
                let tail = stderr.join().unwrap_or_default();
                report_failure(arguments, error, &tail);
            }
            result
        })
    }
}

fn stderr_tail(mut stream: impl Read) -> Vec<u8> {
    let mut chunk = [0; STDERR_LIMIT];
    let mut tail = Vec::with_capacity(STDERR_LIMIT);
    while let Ok(count @ 1..) = stream.read(&mut chunk) {
        let discard = (tail.len() + count).saturating_sub(STDERR_LIMIT);
        tail.drain(..discard);
        tail.extend_from_slice(&chunk[..count]);
    }
    tail
}

fn report_failure(arguments: &[impl AsRef<OsStr>], error: &dyn fmt::Display, tail: &[u8]) {
    let args: Vec<_> = arguments.iter().map(AsRef::as_ref).collect();
    eprintln!("gosanja-commit-evidence: Git {args:?}: {error}");
    if !tail.is_empty() {
        eprintln!(
            "gosanja-commit-evidence: Git stderr tail: {:?}",
            String::from_utf8_lossy(tail).trim_end()
        );
    }
}

pub fn lines(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes
        .strip_suffix(b"\n")
        .unwrap_or(bytes)
        .split(|&b| b == b'\n')
        .take(if bytes.is_empty() { 0 } else { usize::MAX })
}

pub trait SplitByte {
    fn split_once_byte(&self, byte: u8) -> Option<(&[u8], &[u8])>;
}

impl SplitByte for [u8] {
    fn split_once_byte(&self, byte: u8) -> Option<(&[u8], &[u8])> {
        let index = self.iter().position(|&b| b == byte)?;
        Some((&self[..index], &self[index + 1..]))
    }
}

fn count(bytes: &[u8]) -> Result<Option<u32>, Error> {
    if bytes == b"-" {
        return Ok(None);
    }
    let count = std::str::from_utf8(bytes)
        .ok()
        .and_then(|s| s.parse().ok())
        .ok_or(Error::Malformed)?;
    Ok(Some(count))
}

fn parse_file_changes(bytes: &[u8]) -> Result<(Vec<FileChange>, bool), Error> {
    let mut fields = if bytes.is_empty() {
        bytes
    } else {
        bytes.strip_suffix(b"\0").ok_or(Error::Malformed)?
    }
    .split(|&b| b == 0)
    .peekable();
    let mut raw = BTreeMap::new();
    while fields.peek().is_some_and(|field| field.starts_with(b":")) {
        let status = fields
            .next()
            .and_then(|meta| meta.rsplit(|&b| b == b' ').next())
            .and_then(|status| status.first())
            .ok_or(Error::Malformed)?;
        let first = fields
            .next()
            .filter(|path| !path.is_empty())
            .ok_or(Error::Malformed)?;
        let pair = match status {
            b'A' => (None, Some(first)),
            b'D' => (Some(first), None),
            b'M' | b'T' => (Some(first), Some(first)),
            b'R' => (
                Some(first),
                Some(
                    fields
                        .next()
                        .filter(|p| !p.is_empty())
                        .ok_or(Error::Malformed)?,
                ),
            ),
            _ => return Err(Error::Malformed),
        };
        if raw.insert((first, pair.1.unwrap_or(first)), pair).is_some() {
            return Err(Error::Malformed);
        }
    }
    let mut changes = Vec::new();
    let mut unrepresentable = false;
    while let Some(field) = fields.next() {
        if field.is_empty() && bytes.is_empty() {
            break;
        }
        let (added, rest) = field.split_once_byte(b'\t').ok_or(Error::Malformed)?;
        let (removed, path) = rest.split_once_byte(b'\t').ok_or(Error::Malformed)?;
        let pair = if path.is_empty() {
            (
                fields.next().ok_or(Error::Malformed)?,
                fields.next().ok_or(Error::Malformed)?,
            )
        } else {
            (path, path)
        };
        let (old, new) = raw.remove(&pair).ok_or(Error::Malformed)?;
        let added = count(added)?;
        let removed = count(removed)?;
        if added.is_some() != removed.is_some() {
            return Err(Error::Malformed);
        }
        let path = |bytes: Option<&[u8]>| {
            bytes
                .map(|b| std::str::from_utf8(b).map(str::to_owned))
                .transpose()
        };
        match (path(old), path(new)) {
            (Ok(old), Ok(new)) => changes.push(FileChange {
                old,
                new,
                added,
                removed,
            }),
            _ => unrepresentable = true,
        }
    }
    if !raw.is_empty() {
        return Err(Error::Malformed);
    }
    changes.sort_unstable_by(|a, b| (&a.old, &a.new).cmp(&(&b.old, &b.new)));
    Ok((changes, unrepresentable))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn additional_budget_cannot_raise_the_global_limit() {
        let settings = tempfile::tempdir().unwrap();
        let mut git = Git {
            binary: PathBuf::new(),
            search_path: OsString::new(),
            root: settings.path().to_owned(),
            settings,
            calls: MAX_COMMANDS - 2,
            command_limit: MAX_COMMANDS,
            object_format: "sha1",
            version: String::new(),
        };
        git.limit_remaining_commands(8_000);
        assert_eq!(git.command_limit, MAX_COMMANDS);
        git.limit_remaining_commands(0);
        assert_eq!(git.command_limit, MAX_COMMANDS - 2);
        assert_eq!(git.read(&["version"], None, 128), Err(Error::Limit));
        assert_eq!(git.calls, MAX_COMMANDS - 2);
    }

    #[test]
    fn git_stderr_retains_only_the_bounded_tail() {
        let mut bytes = vec![b'a'; STDERR_LIMIT * 3];
        bytes.extend_from_slice(b"fatal: final diagnostic\n");
        assert_eq!(
            stderr_tail(bytes.as_slice()),
            bytes[bytes.len() - STDERR_LIMIT..]
        );
    }

    #[test]
    fn empty_record_cannot_hide_trailing_git_output() {
        assert!(matches!(parse_file_changes(b""), Ok((paths, false)) if paths.is_empty()));
        let malformed = b":000000 100644 0000000 7898192 A\0file\x001\t0\tfile\x00\x00junk\x00";
        assert!(matches!(
            parse_file_changes(malformed),
            Err(Error::Malformed)
        ));
    }
}
