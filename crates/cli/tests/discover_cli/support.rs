use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Mutex, MutexGuard};

use sha2::{Digest, Sha256};
use tempfile::TempDir;

/// One test at a time writes fake adapters and starts processes: a script being written while
/// another thread forks could still be open for writing in that child when it is executed.
static SERIAL: Mutex<()> = Mutex::new(());

pub(super) fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository")
}

fn fake_adapter() -> PathBuf {
    repository().join("fixtures/fake-adapter/adapter.sh")
}

/// A shell word that stands for `value` exactly.
fn quoted(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

fn executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

pub(super) fn write_executable(path: &Path, text: &str) {
    fs::write(path, text).expect("write an executable");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("make it executable");
}

/// Options of one fake adapter; `None` keeps the fake's default.
#[derive(Clone, Default)]
pub(super) struct Fake {
    /// The name its manifest gives; the file's name when absent.
    pub(super) manifest_name: Option<String>,
    pub(super) markers: Option<String>,
    pub(super) version_json: Option<String>,
    pub(super) languages: Option<String>,
    pub(super) layers: Option<String>,
    pub(super) encoding: Option<String>,
    pub(super) requires: Option<String>,
    /// The choices its manifest offers.
    pub(super) selects: Option<String>,
    /// The build its result reports.
    pub(super) context: Option<String>,
    pub(super) mode: Option<String>,
}

impl Fake {
    pub(super) fn markers(markers: &str) -> Self {
        Self {
            markers: Some(markers.to_owned()),
            ..Self::default()
        }
    }

    pub(super) fn mode(mut self, mode: &str) -> Self {
        self.mode = Some(mode.to_owned());
        self
    }
}

/// Writes a fake adapter script to `path`, recording under `label`.
pub(super) fn write_fake(path: &Path, name: &str, label: &str, fake: &Fake) {
    let manifest_name = fake
        .manifest_name
        .clone()
        .unwrap_or_else(|| name.to_owned());
    let mut options = vec![("--name", Some(manifest_name))];
    options.extend([
        ("--markers", fake.markers.clone()),
        ("--version-json", fake.version_json.clone()),
        ("--languages", fake.languages.clone()),
        ("--layers", fake.layers.clone()),
        ("--encoding", fake.encoding.clone()),
        ("--requires", fake.requires.clone()),
        ("--selects", fake.selects.clone()),
        ("--context", fake.context.clone()),
        ("--mode", fake.mode.clone()),
    ]);
    let mut script = format!(
        "#!/bin/sh\nexec /bin/sh {} --record \"$GOSANJA_TEST_RECORDS\"/{} --record-argv \"$GOSANJA_TEST_RECORDS\"/{}.argv",
        quoted(&fake_adapter().to_string_lossy()),
        quoted(label),
        quoted(label)
    );
    for (option, value) in options {
        if let Some(value) = value {
            let _ = write!(script, " {option} {}", quoted(&value));
        }
    }
    script.push_str(" \"$@\"\n");
    write_executable(path, &script);
}

/// Writes `gosanja-adapter-<name>` into `dir`, recording under `label`.
pub(super) fn install_in(dir: &Path, name: &str, label: &str, fake: &Fake) -> PathBuf {
    let path = dir.join(format!("gosanja-adapter-{name}"));
    write_fake(&path, name, label, fake);
    path
}

/// The finished run of one `gosanja` process and the records of the adapters it started.
pub(super) struct Run {
    output: Output,
    records: PathBuf,
}

impl Run {
    fn code(&self) -> i32 {
        self.output.status.code().expect("exited")
    }

    fn stderr(&self) -> String {
        String::from_utf8_lossy(&self.output.stderr).into_owned()
    }

    pub(super) fn stdout(&self) -> String {
        String::from_utf8_lossy(&self.output.stdout).into_owned()
    }

    /// The protocol commands the adapter recording under `label` was asked for, in order.
    pub(super) fn record(&self, label: &str) -> Vec<String> {
        match fs::read_to_string(self.records.join(label)) {
            Ok(text) => text.lines().map(str::to_owned).collect(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => panic!("record {label}: {e}"),
        }
    }

    #[track_caller]
    pub(super) fn expect(&self, code: i32) -> &Self {
        assert_eq!(
            self.code(),
            code,
            "stdout:\n{}\nstderr:\n{}",
            self.stdout(),
            self.stderr()
        );
        self
    }

    #[track_caller]
    pub(super) fn says(&self, text: &str) -> &Self {
        assert!(
            self.stderr().contains(text),
            "{text:?} not in:\n{}",
            self.stderr()
        );
        self
    }
}

/// A temporary world: the binary, its `PATH`, a home, a cache and adapter directories.
pub(super) struct World {
    temp: TempDir,
    /// Holds the copied `gosanja` and nothing the test did not put there.
    pub(super) bin: PathBuf,
    /// The `PATH` of every run.
    pub(super) tools: PathBuf,
    /// The entries of `GOSANJA_ADAPTER_PATH`, in order.
    pub(super) search: Vec<OsString>,
    cache: PathBuf,
    runs: std::cell::Cell<usize>,
    _serial: MutexGuard<'static, ()>,
}

impl World {
    pub(super) fn new() -> Self {
        let serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Under the target directory, so that the binary can be hard-linked: a link is never
        // open for writing, so executing it cannot fail as "text file busy".
        let temp =
            tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).expect("a temporary directory");
        let base = temp.path().canonicalize().expect("canonical");
        let bin = base.join("bin");
        let tools = base.join("tools");
        let adapters = base.join("adapters");
        for dir in [
            &bin,
            &tools,
            &adapters,
            &base.join("home"),
            &base.join("records"),
        ] {
            fs::create_dir(dir).expect("mkdir");
        }
        fs::hard_link(env!("CARGO_BIN_EXE_gosanja"), bin.join("gosanja")).expect("link gosanja");
        let path = std::env::var_os("PATH").expect("the test has a PATH");
        for tool in ["cp", "dirname", "cat"] {
            let found = std::env::split_paths(&path)
                .filter(|d| d.is_absolute())
                .map(|d| d.join(tool))
                .find(|p| executable(p))
                .unwrap_or_else(|| panic!("{tool} on the test's PATH"));
            symlink(found, tools.join(tool)).expect("link a utility");
        }
        Self {
            bin,
            tools,
            search: vec![adapters.into_os_string()],
            cache: base.join("cache"),
            temp,
            runs: std::cell::Cell::new(0),
            _serial: serial,
        }
    }

    pub(super) fn base(&self) -> PathBuf {
        self.temp.path().canonicalize().expect("canonical")
    }

    /// The first adapter search directory.
    pub(super) fn adapters(&self) -> PathBuf {
        PathBuf::from(&self.search[0])
    }

    /// A new directory under the world.
    pub(super) fn dir(&self, name: &str) -> PathBuf {
        let dir = self.base().join(name);
        fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    /// Installs a fake in the first search directory, recording under its own name.
    pub(super) fn install(&self, name: &str, fake: &Fake) -> PathBuf {
        install_in(&self.adapters(), name, name, fake)
    }

    /// A copy of `fixtures/rust-basic` without its goldens.
    pub(super) fn project(&self, name: &str) -> PathBuf {
        let root = self.dir(name);
        let source = repository().join("fixtures/rust-basic");
        fs::copy(source.join("Cargo.toml"), root.join("Cargo.toml")).expect("copy");
        fs::copy(source.join("index.scip"), root.join("index.scip")).expect("copy");
        fs::create_dir(root.join("src")).expect("mkdir");
        for file in ["lib.rs", "views.rs"] {
            fs::copy(source.join("src").join(file), root.join("src").join(file)).expect("copy");
        }
        root
    }

    /// A snapshot written at `out` by `--scip`, which starts no program.
    pub(super) fn snapshot(&self, root: &Path, out: &Path) {
        self.run(&[
            "index".as_ref(),
            "--scip".as_ref(),
            repository()
                .join("fixtures/rust-basic/index.scip")
                .as_os_str(),
            "--root".as_ref(),
            root.as_os_str(),
            "--out".as_ref(),
            out.as_os_str(),
        ])
        .expect(0);
    }

    fn command(&self) -> (Command, PathBuf) {
        let n = self.runs.get();
        self.runs.set(n + 1);
        let records = self.base().join("records").join(n.to_string());
        fs::create_dir(&records).expect("a record directory");
        let mut command = Command::new(self.bin.join("gosanja"));
        command
            .env_clear()
            .env("PATH", &self.tools)
            .env("HOME", self.base().join("home"))
            .env("XDG_CACHE_HOME", &self.cache)
            .env(
                "GOSANJA_ADAPTER_PATH",
                std::env::join_paths(&self.search).expect("joinable"),
            )
            .env("GOSANJA_TEST_RECORDS", &records)
            .current_dir(self.base());
        (command, records)
    }

    pub(super) fn run(&self, args: &[&OsStr]) -> Run {
        self.run_with(args, |_| {})
    }

    pub(super) fn run_with(&self, args: &[&OsStr], adjust: impl Fn(&mut Command)) -> Run {
        let (mut command, records) = self.command();
        command.args(args);
        adjust(&mut command);
        Run {
            output: command.output().expect("gosanja runs"),
            records,
        }
    }

    /// `gosanja index --root <root> --out <out>`, choosing automatically.
    pub(super) fn index(&self, root: &Path, out: &Path) -> Run {
        self.run(&[
            "index".as_ref(),
            "--root".as_ref(),
            root.as_os_str(),
            "--out".as_ref(),
            out.as_os_str(),
        ])
    }

    /// `gosanja index --adapter <adapter> --root <root> --out <out>`.
    pub(super) fn index_with(&self, adapter: &OsStr, root: &Path, out: &Path) -> Run {
        self.run(&[
            "index".as_ref(),
            "--adapter".as_ref(),
            adapter,
            "--root".as_ref(),
            root.as_os_str(),
            "--out".as_ref(),
            out.as_os_str(),
        ])
    }

    pub(super) fn list(&self) -> Run {
        self.run(&["adapter".as_ref(), "list".as_ref()])
    }

    pub(super) fn describe(&self, adapter: &OsStr) -> Run {
        self.run(&["adapter".as_ref(), "describe".as_ref(), adapter])
    }
}

/// What the tree listing records for one entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Node {
    Directory(u32),
    File(u32, Vec<u8>),
    /// A link's own target, as `read_link` gives it.
    Link(PathBuf),
}

/// Every entry under `root`, `root` included, by its path relative to `root`; links are not
/// followed.
pub(super) fn listing(root: &Path) -> BTreeMap<PathBuf, Node> {
    fn walk(root: &Path, relative: &Path, out: &mut BTreeMap<PathBuf, Node>) {
        let path = root.join(relative);
        let meta = fs::symlink_metadata(&path).expect("inspectable");
        let mode = meta.permissions().mode() & 0o7777;
        let node = if meta.file_type().is_symlink() {
            Node::Link(fs::read_link(&path).expect("a link"))
        } else if meta.is_dir() {
            let mut names: Vec<_> = fs::read_dir(&path)
                .expect("readable")
                .map(|e| e.expect("an entry").file_name())
                .collect();
            names.sort();
            for name in names {
                walk(root, &relative.join(name), out);
            }
            Node::Directory(mode)
        } else {
            Node::File(
                mode,
                Sha256::digest(fs::read(&path).expect("readable")).to_vec(),
            )
        };
        out.insert(relative.to_path_buf(), node);
    }
    let mut out = BTreeMap::new();
    walk(root, Path::new(""), &mut out);
    out
}

/// Whether permissions bind this process; they do not for the super-user.
pub(super) fn permissions_bind(world: &World) -> bool {
    let probe = world.dir("permission-probe");
    fs::set_permissions(&probe, fs::Permissions::from_mode(0o000)).expect("chmod");
    let binds = fs::read_dir(&probe).is_err();
    fs::set_permissions(&probe, fs::Permissions::from_mode(0o755)).expect("chmod");
    if !binds {
        println!("skipped: permissions do not bind the super-user, who may read any directory");
    }
    binds
}

pub(super) fn manifest(snapshot: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(snapshot.join("manifest.json")).expect("a manifest"))
        .expect("JSON")
}

pub(super) fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

pub(super) const RUST: &str = r#"["Cargo.toml"]"#;

pub(super) const GO: &str = r#"["go.mod"]"#;

/// A refusal that must leave the snapshot at `out` and the project as they were.
#[track_caller]
pub(super) fn refused_unchanged(world: &World, root: &Path, out: &Path, code: i32) -> Run {
    let project = listing(root);
    let snapshot = listing(out);
    let run = world.index(root, out);
    run.expect(code);
    assert_eq!(listing(root), project, "the project changed");
    assert_eq!(listing(out), snapshot, "the snapshot changed");
    run
}

/// A world with `rust` and `go` installed, an empty project and a snapshot already at `out`.
pub(super) fn two_adapters() -> (World, PathBuf, PathBuf) {
    let world = World::new();
    world.install("rust", &Fake::markers(RUST));
    world.install("go", &Fake::markers(GO));
    let root = world.dir("project");
    fs::write(root.join("README"), "no marker here\n").expect("write");
    let out = world.base().join("out");
    world.snapshot(&root, &out);
    (world, root, out)
}
