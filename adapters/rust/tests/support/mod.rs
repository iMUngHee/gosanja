use gosanja_schema::contract::plain_path;
use serde_json::Value;
#[cfg(unix)]
use std::{collections::BTreeMap, os::unix::fs::symlink};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};
use tempfile::TempDir;

pub struct Case {
    pub temp: TempDir,
    pub root: PathBuf,
    pub out: PathBuf,
    pub bin: PathBuf,
}
/// Copies a tree and leaves every copied file writable by its owner, since `fs::copy` keeps
/// the source's mode and a test run from a read-only checkout still edits its copies.
pub fn copy_tree(src: &Path, dest: &Path) {
    fs::create_dir(dest).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let e = entry.unwrap();
        let to = dest.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_tree(&e.path(), &to);
        } else {
            fs::copy(e.path(), &to).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = fs::metadata(&to).unwrap().permissions().mode();
                fs::set_permissions(&to, fs::Permissions::from_mode(mode | 0o200)).unwrap();
            }
        }
    }
}
#[cfg(unix)]
pub fn listing(root: &Path) -> BTreeMap<PathBuf, (u32, Vec<u8>)> {
    use std::os::unix::fs::PermissionsExt;
    let mut result = BTreeMap::new();
    let mut paths = vec![root.to_owned()];
    while let Some(path) = paths.pop() {
        let meta = fs::symlink_metadata(&path).unwrap();
        let bytes = if meta.is_dir() {
            paths.extend(fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
            Vec::new()
        } else if meta.is_symlink() {
            fs::read_link(&path)
                .unwrap()
                .as_os_str()
                .as_encoded_bytes()
                .to_vec()
        } else {
            fs::read(&path).unwrap()
        };
        result.insert(
            path.strip_prefix(root).unwrap().to_owned(),
            (meta.permissions().mode(), bytes),
        );
    }
    result
}
/// Links the programs a case runs into `bin`, with a stand-in for `rust-analyzer`.
#[cfg(unix)]
fn link_programs(bin: &Path) {
    let cargo = Path::new(env!("CARGO"));
    symlink(cargo, bin.join("cargo")).unwrap();
    symlink(cargo.with_file_name("rustc"), bin.join("rustc")).unwrap();
    // `cc` links the binaries of the calls build; it finds `ld` on `PATH`.
    for name in ["cp", "env", "cc", "ld"] {
        symlink(host_directory(name).unwrap().join(name), bin.join(name)).unwrap();
    }
    let stand_in =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/stub-tools/rust-analyzer");
    symlink(stand_in, bin.join("rust-analyzer")).unwrap();
}
/// The directory of the host's `PATH` that holds `program`.
fn host_directory(program: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .find(|directory| directory.join(program).is_file())
}
impl Case {
    pub fn new() -> Self {
        // The adapter reports real paths, and the temporary directory can lie behind a link.
        let above = plain_path(std::env::temp_dir().canonicalize().unwrap());
        let temp = tempfile::tempdir_in(above).unwrap();
        let root = temp.path().join("project");
        let out = temp.path().join("out");
        let bin = temp.path().join("bin");
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
        copy_tree(&fixtures.join("rust-flow"), &root);
        for dir in [
            &out,
            &bin,
            &temp.path().join("home"),
            &temp.path().join("cargo-home"),
        ] {
            fs::create_dir(dir).unwrap();
        }
        #[cfg(unix)]
        link_programs(&bin);
        Self {
            temp,
            root,
            out,
            bin,
        }
    }
    /// What `PATH` holds: the case's programs alone.
    #[cfg(unix)]
    fn path(&self) -> OsString {
        self.bin.clone().into()
    }
    /// What `PATH` holds. A program of Windows looks for its libraries beside itself, so the
    /// directories of the toolchain and of the GNU linker stand for links to them.
    #[cfg(windows)]
    fn path(&self) -> OsString {
        let toolchain = Path::new(env!("CARGO")).parent().unwrap().to_owned();
        let linker = host_directory("gcc.exe");
        std::env::join_paths([self.bin.clone(), toolchain].into_iter().chain(linker)).unwrap()
    }
    pub fn command(&self, program: &Path) -> Command {
        let mut c = Command::new(program);
        c.current_dir(self.temp.path()).env_clear();
        // Without them no program of Windows opens a socket or finds a temporary directory.
        #[cfg(windows)]
        for name in ["SystemRoot", "TEMP"] {
            c.env(name, std::env::var_os(name).unwrap());
        }
        c.env("PATH", self.path())
            .env("HOME", self.temp.path().join("home"))
            .env("CARGO_HOME", self.temp.path().join("cargo-home"))
            .env(
                if cfg!(windows) {
                    "LOCALAPPDATA"
                } else {
                    "XDG_CACHE_HOME"
                },
                self.temp.path().join("cache"),
            )
            .env("GOSANJA_ADAPTER_PATH", &self.bin);
        c
    }
    pub fn adapter(&self) -> Command {
        self.command(adapter_binary())
    }
    pub fn index(&self) -> Command {
        let mut c = self.adapter();
        c.arg("index")
            .arg("--root")
            .arg(&self.root)
            .arg("--out")
            .arg(&self.out);
        c
    }
    pub fn run(&self, c: &mut Command) -> Value {
        let o = c.output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice(&fs::read(self.out.join("result.json")).unwrap()).unwrap()
    }
    #[cfg(unix)]
    pub fn stub(&self, body: &str) {
        use std::os::unix::fs::PermissionsExt;
        let script = self.bin.join("case-indexer");
        fs::write(&script, format!("#!/bin/sh\nset -eu\n{body}\n")).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        fs::rename(script, self.bin.join("rust-analyzer")).unwrap();
    }
}
/// The target triple that the cases' `rustc` writes into an LLVM module for the host, which a
/// build without `--target` records. It differs between hosts: the goldens hold an `x86_64`
/// Linux one.
pub fn host_ir_triple() -> &'static str {
    static TRIPLE: OnceLock<String> = OnceLock::new();
    TRIPLE.get_or_init(|| {
        let rustc = Path::new(env!("CARGO")).with_file_name("rustc");
        let o = Command::new(rustc)
            .env_clear()
            .args([
                "--crate-type=lib",
                "--crate-name=probe",
                "--emit=llvm-ir",
                "-o",
                "-",
                "-",
            ])
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8(o.stdout)
            .unwrap()
            .lines()
            .find_map(|l| l.strip_prefix("target triple = \"")?.strip_suffix('"'))
            .expect("a target triple")
            .to_owned()
    })
}

pub fn engine() -> &'static Path {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| built(&["-p", "gosanja", "--bin", "gosanja"]))
}

/// A link of its own to the program that `cargo build` with `target` gives.
fn built(target: &[&str]) -> PathBuf {
    let o = Command::new(env!("CARGO"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["build", "--locked", "--message-format=json"])
        // The profile of the tests themselves, so that one build serves both.
        .args((!cfg!(debug_assertions)).then_some("--release"))
        .args(target)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let exe = String::from_utf8(o.stdout)
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find_map(|v| v["executable"].as_str().map(PathBuf::from))
        .unwrap();
    linked_program(&exe)
}

fn linked_program(executable: &Path) -> PathBuf {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR"))
        .unwrap()
        .keep();
    let p = dir.join(executable.file_name().unwrap());
    fs::hard_link(executable, &p).unwrap();
    p
}
/// The adapter whose indexer is the program named `rust-analyzer` on `PATH`, where a case
/// puts an indexer of its own. It is an example of the package, which Cargo gives tests no
/// path for, so it is built here as the engine is.
pub fn adapter_binary() -> &'static Path {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        built(&[
            "-p",
            "gosanja-adapter-rust",
            "--example",
            "adapter_with_program_indexer",
        ])
    })
}

/// The adapter as it is installed.
pub fn shipped_binary() -> &'static Path {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| linked_program(Path::new(env!("CARGO_BIN_EXE_gosanja-adapter-rust"))))
}
