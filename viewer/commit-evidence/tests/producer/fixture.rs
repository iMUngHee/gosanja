use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub(crate) const ROUTE: &str = include_str!("../fixtures/route.txt");

pub(crate) const ADDED: &str = "fn added() {}\n";

pub(crate) const PATH: &str = "src/route.rs";

pub(crate) const ADDED_PATH: &str = "src/added.rs";

pub(crate) const SINGLE_TEST: &str = "fn route() {}\n\n#[test] // a test\nfn retired() {}\n";

pub(crate) const DOUBLED_TEST: &str =
    "fn route() {}\n\n#[test] // a test\nfn inserted() {}\n\n#[test] // a test\nfn retired() {}\n";

pub(crate) struct Fixture {
    pub(crate) temp: tempfile::TempDir,
    pub(crate) repo: PathBuf,
    pub(crate) old: String,
    pub(crate) new: String,
    pub(crate) first: String,
    pub(crate) second: String,
    pub(crate) deletion: String,
    pub(crate) outside: String,
}

impl Fixture {
    pub(crate) fn new() -> Self {
        Self::with_object_format("sha1")
    }

    pub(crate) fn with_object_format(format: &str) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("repo");
        fs::write(temp.path().join("empty-config"), []).unwrap();
        fs::create_dir(temp.path().join("no-hooks")).unwrap();
        fs::create_dir_all(repo.join("src")).unwrap();
        fs::create_dir(repo.join("notes")).unwrap();
        git(
            &repo,
            &[
                "init",
                "-q",
                &format!("--object-format={format}"),
                "-b",
                "main",
            ],
        );
        fs::write(repo.join(PATH), ROUTE).unwrap();
        fs::write(repo.join("notes/old name.txt"), "research\n").unwrap();
        fs::write(repo.join("notes/blob.bin"), b"\0old").unwrap();
        fs::write(repo.join("notes/removed-empty.txt"), []).unwrap();
        let old = commit(&repo, "Before");
        let first_body = ROUTE.replace("    1\n", "    let n = 2;\n    n\n");
        fs::write(repo.join(PATH), &first_body).unwrap();
        fs::write(repo.join(ADDED_PATH), ADDED).unwrap();
        let first = commit(&repo, "Add an item and change the route");
        let second_body = first_body.replace("let n = 2", "let n = 3");
        fs::write(repo.join(PATH), &second_body).unwrap();
        let second = commit(&repo, "Change the route again");
        let final_body = second_body.replace("\nfn retired() -> u8 {\n    7\n} // retired\n", "");
        fs::write(repo.join(PATH), &final_body).unwrap();
        fs::remove_file(repo.join("notes/removed-empty.txt")).unwrap();
        let deletion = commit(&repo, "Remove an item");
        git(&repo, &["mv", "notes/old name.txt", "notes/new name.txt"]);
        fs::write(repo.join("notes/blob.bin"), b"\0new").unwrap();
        fs::write(repo.join("notes/empty.txt"), []).unwrap();
        let outside = commit(&repo, "Update documentation");
        let final_body = final_body.replace("// Route information.", "// A map.");
        fs::write(repo.join(PATH), &final_body).unwrap();
        let new = commit(&repo, "Update an unrelated line");

        let old_side = snapshot(
            &temp.path().join("old"),
            &[(PATH, ROUTE)],
            &[entity("retired", PATH, 6, 8), entity("route", PATH, 2, 4)],
        );
        let new_side = snapshot(
            &temp.path().join("new"),
            &[(ADDED_PATH, ADDED), (PATH, &final_body)],
            &[
                entity("added", ADDED_PATH, 0, 0),
                entity("route", PATH, 2, 5),
            ],
        );
        let packet = temp.path().join("diff");
        fs::create_dir(&packet).unwrap();
        fs::write(packet.join("manifest.json"), serde_json::to_vec(&json!({
            "format":"gosanja-diff","schema":"0.10","tool":{"name":"gosanja","version":"test"},
            "weights":{"name":30,"file":18,"parents":18,"size":12,"outgoing":13,"incoming":9,"threshold":440_000},
            "old":old_side,"new":new_side,
            "counts":{"entities":{"added":1,"removed":1,"changed":1,"rekeyed":0},
                "externals":{"added":0,"removed":0,"rekeyed":0},
                "relations":{"added":0,"removed":0},"candidates":0},
            "packages_added":[],"packages_removed":[],"not_compared":["calls","syntax","test","build"]
        })).unwrap()).unwrap();
        write_rows(
            &packet.join("entities.jsonl"),
            &[
                json!({"change":"removed","old":"retired","name":"retired","file":PATH}),
                json!({"change":"changed","old":"route","new":"route","properties":{"lines":{"old":3,"new":4}}}),
                json!({"change":"added","new":"added","name":"added","file":ADDED_PATH}),
            ],
        );
        for file in ["externals.jsonl", "relations.jsonl", "candidates.jsonl"] {
            fs::write(packet.join(file), []).unwrap();
        }
        Self {
            temp,
            repo,
            old,
            new,
            first,
            second,
            deletion,
            outside,
        }
    }

    pub(crate) fn command(&self, new: &str) -> Command {
        self.command_at(new, &self.repo)
    }

    pub(crate) fn command_at(&self, new: &str, repo: &Path) -> Command {
        self.command_between(&self.old, new, repo)
    }

    pub(crate) fn command_between(&self, old: &str, new: &str, repo: &Path) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_gosanja-commit-evidence"));
        cmd.arg("--old-snapshot")
            .arg(self.temp.path().join("old"))
            .arg("--new-snapshot")
            .arg(self.temp.path().join("new"))
            .arg("--diff")
            .arg(self.temp.path().join("diff"))
            .arg("--repo")
            .arg(repo)
            .args(["--old-rev", old, "--new-rev", new]);
        cmd
    }

    pub(crate) fn run(&self, new: &str) -> (Vec<u8>, Value) {
        self.run_between(&self.old, new)
    }

    pub(crate) fn run_between(&self, old: &str, new: &str) -> (Vec<u8>, Value) {
        let output = self.command_between(old, new, &self.repo).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(output.stdout.ends_with(b"\n"));
        (output.stdout, value)
    }
}

pub(crate) fn git(repo: &Path, args: &[&str]) -> String {
    let mut command = Command::new("git");
    command.arg("-C").arg(repo).args([
        "-c",
        "commit.gpgSign=false",
        "-c",
        "core.autocrlf=false",
        "-c",
        "core.fsmonitor=false",
    ]);
    Command::envs(
        &mut command,
        [
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_CONFIG_COUNT", "0"),
            ("GIT_AUTHOR_NAME", "Fixture Author"),
            ("GIT_AUTHOR_EMAIL", "fixture@example.invalid"),
            ("GIT_COMMITTER_NAME", "Fixture Author"),
            ("GIT_COMMITTER_EMAIL", "fixture@example.invalid"),
            ("GIT_AUTHOR_DATE", "2001-02-03T04:05:06+00:00"),
            ("GIT_COMMITTER_DATE", "2001-02-03T04:05:06+00:00"),
        ],
    );
    let settings = repo.parent().unwrap();
    Command::env(
        &mut command,
        "GIT_CONFIG_GLOBAL",
        settings.join("empty-config"),
    );
    let mut hooks = std::ffi::OsString::from("core.hooksPath=");
    hooks.push(settings.join("no-hooks"));
    command.arg("-c").arg(hooks).args(args);
    let result = command.output().unwrap();
    assert!(
        result.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout)
        .unwrap()
        .trim_end()
        .to_owned()
}

pub(crate) fn commit(repo: &Path, subject: &str) -> String {
    git(repo, &["add", "--all"]);
    git(repo, &["commit", "-qm", subject]);
    git(repo, &["rev-parse", "HEAD"])
}

pub(crate) fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut output = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(output, "{byte:02x}").unwrap();
    }
    output
}

pub(crate) fn write_rows(path: &Path, values: &[Value]) {
    let mut out = fs::File::create(path).unwrap();
    for row in values {
        serde_json::to_writer(&mut out, row).unwrap();
        out.write_all(b"\n").unwrap();
    }
}

pub(crate) fn entity(key: &str, path: &str, first: u32, last: u32) -> Value {
    let body = if path == ADDED_PATH {
        [first, 0, last + 1, 0]
    } else {
        [first, 0, last, 1]
    };
    json!({"key":key,"kind":"rust:function","name":key,"role":"callable","src":"scip:fixture",
        "def":{"file":path,"name":[first,3,first,3+key.len()],"body":body,"body_src":"scip:fixture"}})
}

pub(crate) fn snapshot(path: &Path, files: &[(&str, &str)], entities: &[Value]) -> Value {
    fs::create_dir_all(path).unwrap();
    let counts = json!({"files":files.len(),"entities":entities.len(),"externals":0,
        "targets":0,"relations":0,"syntax":0,"gaps":0,"dropped_local_references":0});
    let scope = json!({"path":".","indexers":[],
        "layers":{"base":"present","syntax":"not-requested","calls":"not-requested","build":"not-requested"},
        "builds":[]});
    fs::write(
        path.join("manifest.json"),
        serde_json::to_vec(&json!({
            "format":"gosanja-snapshot","schema":"0.9","tool":{"name":"gosanja","version":"test"},
            "project":{"name":"route-fixture"},"scopes":[scope], "counts":counts
        }))
        .unwrap(),
    )
    .unwrap();
    let file_rows: Vec<_> = files
        .iter()
        .map(|(file, source)| {
            json!({
                "path":file,"language":"rust","bytes":source.len(),
                "lines":source.lines().count(),"sha256":digest(source.as_bytes())
            })
        })
        .collect();
    write_rows(&path.join("files.jsonl"), &file_rows);
    write_rows(&path.join("entities.jsonl"), entities);
    for file in [
        "externals.jsonl",
        "targets.jsonl",
        "relations.jsonl",
        "syntax.jsonl",
        "gaps.jsonl",
    ] {
        fs::write(path.join(file), []).unwrap();
    }
    json!({"schema":"0.9","project":{"name":"route-fixture"},"layers":scope["layers"],
        "builds":[],"counts":counts,"gaps":{}})
}

pub(crate) fn entry<'a>(payload: &'a Value, side: &str, key: &str) -> &'a Value {
    payload["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["side"] == side && row["entity_key"] == key)
        .unwrap()
}

pub(crate) fn reference(to: &str, sites: &Value) -> Value {
    json!({"from":"route","rel":"ref","to":to,"roles":["read"],"sites":sites,"src":"core:reference-in-body"})
}

pub(crate) fn reference_comparison(
    f: &Fixture,
    snapshots: [&str; 2],
    ranges: [[u32; 2]; 2],
    rows: [&[Value]; 2],
    changes: &[Value],
) {
    let [before, after] = snapshots;
    let [[retired, old_end], [new_start, new_end]] = ranges;
    let old_root = f.temp.path().join("old");
    let new_root = f.temp.path().join("new");
    let mut old_side = snapshot(
        &old_root,
        &[(PATH, before)],
        &[
            entity("retired", PATH, retired, retired),
            entity("route", PATH, 0, old_end),
        ],
    );
    let mut new_side = snapshot(
        &new_root,
        &[(ADDED_PATH, ADDED), (PATH, after)],
        &[
            entity("added", ADDED_PATH, 0, 0),
            entity("route", PATH, new_start, new_end),
        ],
    );
    for ((root, side), rows) in [(&old_root, &mut old_side), (&new_root, &mut new_side)]
        .into_iter()
        .zip(rows)
    {
        write_rows(&root.join("relations.jsonl"), rows);
        side["counts"]["relations"] = json!(rows.len());
        let path = root.join("manifest.json");
        let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        manifest["counts"] = side["counts"].clone();
        fs::write(path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    }
    let diff = f.temp.path().join("diff");
    let manifest_path = diff.join("manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["old"] = old_side;
    manifest["new"] = new_side;
    let removed = changes
        .iter()
        .filter(|row| row["change"] == "removed")
        .count();
    manifest["counts"]["relations"] = json!({"added":changes.len()-removed,"removed":removed});
    fs::write(manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    write_rows(&diff.join("relations.jsonl"), changes);
}

#[cfg(unix)]
pub(crate) struct GitShim {
    pub(crate) directory: PathBuf,
    path: std::ffi::OsString,
}

#[cfg(unix)]
impl GitShim {
    pub(crate) fn new(fixture: &Fixture) -> Self {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let directory = fixture.temp.path().join("git-shim");
        fs::create_dir_all(directory.join("real")).unwrap();
        let original_path = std::env::var_os("PATH").unwrap();
        let real_git = std::env::split_paths(&original_path)
            .filter(|root| root.is_absolute())
            .map(|root| root.join("git"))
            .find(|candidate| candidate.is_file())
            .unwrap();
        symlink(real_git, directory.join("real/git")).unwrap();
        let shim = directory.join("git");
        fs::write(
            &shim,
            r#"#!/bin/sh
dir=${0%/*}
real="$dir/real/git"
for arg do
    case "$arg" in
        blame) if [ -f "$dir/blame" ]; then
                   IFS= read -r extent < "$dir/blame-range"
                   for blame_arg do
                       if [ "$blame_arg" = "$extent" ]; then exec cat "$dir/blame"; fi
                   done
               fi ;;
        log) if [ -f "$dir/trace" ]; then
                 if [ -f "$dir/late-trace" ]; then
                     IFS= read -r extent < "$dir/late-trace"
                     for trace_arg do
                         if [ "$trace_arg" = "$extent" ]; then exec cat "$dir/late-result"; fi
                     done
                 fi
                 if [ -s "$dir/trace" ]; then exec cat "$dir/trace"; fi
                 exit 0
             fi ;;
        --unified=0)
            if [ -f "$dir/rewrite-patch" ]; then
                output=$("$real" "$@") || exit "$?"
                printf '%s\n' "$output" | sed 's/^+    added();$/+    added(); \/\/ wrong suffix/'
                exit "$?"
            fi ;;
    esac
done
exec "$real" "$@"
"#,
        )
        .unwrap();
        fs::set_permissions(shim, fs::Permissions::from_mode(0o755)).unwrap();
        let path = std::env::join_paths(
            std::iter::once(directory.clone()).chain(std::env::split_paths(&original_path)),
        )
        .unwrap();
        Self { directory, path }
    }

    pub(crate) fn run(&self, fixture: &Fixture, old: &str, new: &str) -> Value {
        self.run_with_flag(fixture, old, new, "--reference-sites")
    }

    pub(crate) fn run_with_flag(
        &self,
        fixture: &Fixture,
        old: &str,
        new: &str,
        flag: &str,
    ) -> Value {
        let output = fixture
            .command_between(old, new, &fixture.repo)
            .arg(flag)
            .env("PATH", &self.path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

pub(crate) fn update_route_snapshot(fixture: &Fixture, path: &str, body: &str) {
    let root = fixture.temp.path().join("new");
    let old = root.join("files.jsonl");
    let mut files: Vec<Value> = fs::read_to_string(&old)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    files[1] = json!({
        "path":path,"language":"rust","bytes":body.len(),
        "lines":body.lines().count(),"sha256":digest(body.as_bytes())
    });
    write_rows(&old, &files);
    write_rows(
        &root.join("entities.jsonl"),
        &[
            entity("added", ADDED_PATH, 0, 0),
            entity("route", path, 2, 5),
        ],
    );
}
