use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const ROUTE: &str = include_str!("fixtures/route.txt");
const ADDED: &str = "fn added() {}\n";
const PATH: &str = "src/route.rs";
const ADDED_PATH: &str = "src/added.rs";
const SINGLE_TEST: &str = "fn route() {}\n\n#[test] // a test\nfn retired() {}\n";
const DOUBLED_TEST: &str =
    "fn route() {}\n\n#[test] // a test\nfn inserted() {}\n\n#[test] // a test\nfn retired() {}\n";

struct Fixture {
    temp: tempfile::TempDir,
    repo: PathBuf,
    old: String,
    new: String,
    first: String,
    second: String,
    deletion: String,
    outside: String,
}

impl Fixture {
    fn new() -> Self {
        Self::with_object_format("sha1")
    }

    fn with_object_format(format: &str) -> Self {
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
            "format":"gosanja-diff","schema":"0.8","tool":{"name":"gosanja","version":"test"},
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

    fn command(&self, new: &str) -> Command {
        self.command_at(new, &self.repo)
    }

    fn command_at(&self, new: &str, repo: &Path) -> Command {
        self.command_between(&self.old, new, repo)
    }

    fn command_between(&self, old: &str, new: &str, repo: &Path) -> Command {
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

    fn run(&self, new: &str) -> (Vec<u8>, Value) {
        self.run_between(&self.old, new)
    }

    fn run_between(&self, old: &str, new: &str) -> (Vec<u8>, Value) {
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

fn git(repo: &Path, args: &[&str]) -> String {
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

fn commit(repo: &Path, subject: &str) -> String {
    git(repo, &["add", "--all"]);
    git(repo, &["commit", "-qm", subject]);
    git(repo, &["rev-parse", "HEAD"])
}

fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut output = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(output, "{byte:02x}").unwrap();
    }
    output
}

fn write_rows(path: &Path, values: &[Value]) {
    let mut out = fs::File::create(path).unwrap();
    for row in values {
        serde_json::to_writer(&mut out, row).unwrap();
        out.write_all(b"\n").unwrap();
    }
}

fn entity(key: &str, path: &str, first: u32, last: u32) -> Value {
    let body = if path == ADDED_PATH {
        [first, 0, last + 1, 0]
    } else {
        [first, 0, last, 1]
    };
    json!({"key":key,"kind":"rust:function","name":key,"role":"callable","src":"scip:fixture",
        "def":{"file":path,"name":[first,3,first,3+key.len()],"body":body,"body_src":"scip:fixture"}})
}

fn snapshot(path: &Path, files: &[(&str, &str)], entities: &[Value]) -> Value {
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

fn entry<'a>(payload: &'a Value, side: &str, key: &str) -> &'a Value {
    payload["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["side"] == side && row["entity_key"] == key)
        .unwrap()
}

#[test]
fn bundle_and_blob_identity() {
    let f = Fixture::new();
    let (before, payload) = f.run(&f.new);
    assert_eq!(before, f.run(&f.new).0);
    assert_eq!(payload["revisions"]["old"], f.old);
    assert_eq!(payload["revisions"]["new"], f.new);
    assert_eq!(payload["bundles"]["old"][0][0], "manifest.json");
    let file = f.temp.path().join("old/manifest.json");
    let mut bytes = fs::read(&file).unwrap();
    assert_eq!(payload["bundles"]["old"][0][1], digest(&bytes));
    bytes.push(b'\n');
    fs::write(file, &bytes).unwrap();
    let (_, rehashed) = f.run(&f.new);
    assert_eq!(rehashed["bundles"]["old"][0][1], digest(&bytes));
    assert_ne!(rehashed["bundles"], payload["bundles"]);
    assert_eq!(
        entry(&payload, "new", "route")["anchor"]["definition_key"],
        "route"
    );
    let input = f.temp.path().join("new/files.jsonl");
    let mut rows: Vec<Value> = fs::read_to_string(&input)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    rows[1]["sha256"] = json!(digest(ROUTE.as_bytes()));
    write_rows(&input, &rows);
    assert_eq!(
        entry(&f.run(&f.new).1, "new", "route")["reason"],
        "source_mismatch"
    );
}

#[test]
fn line_history_and_deletion() {
    let f = Fixture::new();
    let (_, value) = f.run(&f.new);
    let git_version = git(&f.repo, &["version"]);
    assert_eq!(
        value["git_version"],
        git_version.strip_prefix("git version ").unwrap()
    );
    let route = entry(&value, "new", "route");
    assert_eq!(route["status"], "attributed", "{route}");
    assert_eq!(route["anchor"]["anchor_scope"], "definition");
    assert_eq!(route["commits"].as_array().unwrap().len(), 2);
    assert_eq!(route["commits"][0]["oid"], f.first);
    assert_eq!(route["commits"][0]["added"], 2);
    assert_eq!(route["commits"][0]["removed"], 1);
    assert_eq!(route["commits"][1]["oid"], f.second);
    assert_eq!(route["commits"][1]["methods"], json!(["line_history"]));
    let retired = entry(&value, "old", "retired");
    assert_eq!(retired["commits"][0]["oid"], f.deletion, "{retired}");
    assert_eq!(retired["commits"][0]["added"], 0);
    assert_eq!(retired["commits"][0]["removed"], 3);
    assert_eq!(
        retired["commits"][0]["methods"],
        json!(["reverse_blame_deletion"])
    );
    let added = entry(&value, "new", "added");
    assert_eq!(added["anchor"]["anchor_scope"], "whole_file");
    assert_eq!(added["commits"][0]["oid"], f.first);
    assert_eq!(added["commits"][0]["file_scope"], "whole_file");
}

fn reference(to: &str, sites: &Value) -> Value {
    json!({"from":"route","rel":"ref","to":to,"roles":["read"],"sites":sites,"src":"core:reference-in-body"})
}

fn reference_comparison(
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

#[test]
fn different_hunk_grouping_cannot_prove_an_edit() {
    let f = Fixture::new();
    let before = "        z\nfn b() {\n\n    y();\n#[test]\n\n";
    let after = "        z\nfn b() {\n\nfn b() {\n\n    y();\n#[test]\n    y();\n#[test]\n\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Before adjacent insertions");
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Insert two line groups near the original group");
    reference_comparison(
        &f,
        [before, after],
        [[1, 4], [3, 6]],
        [
            &[],
            &[reference(
                "added",
                &json!([[PATH, 3, 3, 3, 4], [PATH, 5, 4, 5, 5], [PATH, 6, 2, 6, 6]]),
            )],
        ],
        &[
            json!({"change":"added","from":{"old":"route","new":"route"},"to":{"new":"added"},"endpoint":"to","rel":"ref","roles":["read"]}),
        ],
    );
    let output = f
        .command_between(&old, &new, &f.repo)
        .arg("--reference-sites")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let sites = value["reference_sites"]["items"].as_array().unwrap();
    assert_eq!(sites.len(), 3);
    for site in sites {
        assert_eq!(site["reason"], "line_mapping_ambiguous", "{site}");
        assert_eq!(site["commits"], json!([]));
    }
    assert_eq!(
        entry(&value, "new", "route")["reason"],
        "line_mapping_ambiguous"
    );
    git(&f.repo, &["config", "diff.algorithm", "patience"]);
    git(&f.repo, &["config", "diff.indentHeuristic", "false"]);
    let configured = f
        .command_between(&old, &new, &f.repo)
        .arg("--reference-sites")
        .output()
        .unwrap();
    assert!(
        configured.status.success(),
        "{}",
        String::from_utf8_lossy(&configured.stderr)
    );
    assert_eq!(configured.stdout, output.stdout);
}

#[test]
fn indented_myers_can_disagree_on_the_corresponding_line() {
    let f = Fixture::new();
    let before =
        "    y();\n\t}\n}\n#[test]\n}\n        z\n// c\n#[test]\nfn b() {\n// c\n        z\n\n";
    let after = "    y();\n\t}\n}\n        z\n        z\n// c\n#[test]\nfn b() {\n// c\n        z\n\n\t}\n    y();\n// c\n\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Before shifting a repeated group");
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Edit a repeated group");
    reference_comparison(
        &f,
        [before, after],
        [[6, 5], [3, 3]],
        [
            &[],
            &[reference(
                "added",
                &json!([[PATH, 2, 0, 2, 1], [PATH, 3, 8, 3, 9]]),
            )],
        ],
        &[],
    );
    let output = f
        .command_between(&old, &new, &f.repo)
        .arg("--reference-sites")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let attachment: Value = serde_json::from_slice(&output.stdout).unwrap();
    let items = attachment["reference_sites"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{items:?}");
    for site in items {
        assert_eq!(site["reason"], "line_mapping_ambiguous", "{site}");
        assert_eq!(site["commits"], json!([]));
    }
}

#[test]
fn a_new_definition_keeps_certain_edits_in_a_shifted_insertion() {
    let f = Fixture::new();
    let before = "use sample::*;\n\n#[test]\nfn existing() {}\n";
    let inserted = "use sample::*;\n\n#[test]\nfn inserted() {\n    stable();\n}\n\n#[test]\nfn existing() {}\n";
    let after = inserted.replace("stable()", "revised()");
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Start with one test");
    fs::write(f.repo.join(PATH), inserted).unwrap();
    let addition = commit(&f.repo, "Insert a test with the same attribute");
    fs::write(f.repo.join(PATH), &after).unwrap();
    let revision = commit(&f.repo, "Revise the added test");
    reference_comparison(&f, [before, &after], [[3, 3], [3, 5]], [&[], &[]], &[]);

    // The alignments can move the test attribute between the insertion and
    // existing code. The lines from the function name through its brace agree.
    let (_, attachment) = f.run_between(&old, &revision);
    let row = entry(&attachment, "new", "route");
    assert_eq!(row["status"], "attributed", "{row}");
    let commits = row["commits"].as_array().unwrap();
    assert_eq!(commits.len(), 2, "{row}");
    assert_eq!(commits[0]["oid"], addition);
    assert_eq!(commits[0]["added"], 3);
    assert_eq!(commits[0]["removed"], 0);
    assert_eq!(commits[1]["oid"], revision);
    assert_eq!(commits[1]["added"], 1);
    assert_eq!(commits[1]["removed"], 1);
}

#[test]
fn a_new_definition_needs_stable_edit_group_counts() {
    let f = Fixture::new();
    let before = "}\n        zz();\n#[test]\n        z\n";
    let after = "#[test]\nfn b() {\n#[test]\n        z\n// comment\n        z\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Before changing a repeated group");
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Add a definition next to a disputed removal");
    reference_comparison(&f, [before, after], [[1, 1], [1, 1]], [&[], &[]], &[]);
    let (_, attachment) = f.run_between(&old, &new);
    let definition = entry(&attachment, "new", "route");
    assert_eq!(
        definition["reason"], "line_mapping_ambiguous",
        "{definition}"
    );
    assert_eq!(definition["commits"], json!([]));
}

#[test]
fn repeated_attribute_at_an_insertion_boundary_has_no_commit() {
    let f = Fixture::new();
    let before = SINGLE_TEST;
    let after = DOUBLED_TEST;
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Old test");
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Insert a test before the old test");
    reference_comparison(
        &f,
        [before, after],
        [[3, 3], [5, 5]],
        [
            &[reference("retired", &json!([[PATH, 2, 2, 2, 6]]))],
            &[reference("added", &json!([[PATH, 5, 2, 5, 6]]))],
        ],
        &[
            json!({"change":"added","from":{"old":"route","new":"route"},"to":{"new":"added"},"endpoint":"to","rel":"ref","roles":["read"]}),
        ],
    );

    let output = f
        .command_between(&old, &new, &f.repo)
        .arg("--reference-sites")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let sites = value["reference_sites"]["items"].as_array().unwrap();
    let new_site = sites.iter().find(|site| site["side"] == "new").unwrap();
    assert_eq!(new_site["reason"], "line_mapping_ambiguous", "{new_site}");
    assert_eq!(new_site["commits"], json!([]));

    let definition = value["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["side"] == "new" && row["entity_key"] == "route")
        .unwrap();
    assert_eq!(
        definition["reason"], "line_mapping_ambiguous",
        "{definition}"
    );
    assert_eq!(definition["commits"], json!([]));

    // The first occurrence maps without an edit in the range trace.
    reference_comparison(&f, [before, after], [[3, 3], [2, 2]], [&[], &[]], &[]);
    let (_, empty_trace) = f.run_between(&old, &new);
    let definition = entry(&empty_trace, "new", "route");
    assert_eq!(
        definition["reason"], "line_mapping_ambiguous",
        "{definition}"
    );
}

#[test]
fn renamed_attribute_does_not_hide_an_ambiguous_intermediate_mapping() {
    let f = Fixture::new();
    let before = SINGLE_TEST.replace("#[test]", "#[former]");
    fs::write(f.repo.join(PATH), &before).unwrap();
    let old = commit(&f.repo, "Begin with another attribute");
    fs::write(f.repo.join(PATH), SINGLE_TEST).unwrap();
    let first = commit(&f.repo, "Introduce the test attribute");
    fs::write(f.repo.join(PATH), DOUBLED_TEST).unwrap();
    let middle = commit(&f.repo, "Insert another test with the same attribute");
    let after = DOUBLED_TEST.replace(
        "#[test] // a test\nfn retired",
        "#[different] // a test\nfn retired",
    );
    fs::write(f.repo.join(PATH), &after).unwrap();
    let new = commit(&f.repo, "Rename the second attribute");
    reference_comparison(
        &f,
        [&before, &after],
        [[3, 3], [0, 0]],
        [&[], &[reference("added", &json!([[PATH, 2, 2, 2, 6]]))]],
        &[],
    );
    let output = f
        .command_between(&old, &new, &f.repo)
        .arg("--reference-sites")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let site = &value["reference_sites"]["items"][0];
    assert_eq!(site["reason"], "line_mapping_ambiguous", "{site}");
    assert_eq!(site["commits"], json!([]));

    // The other ending maps the retained attribute cleanly at the endpoints.
    // The range trace nevertheless counts its insertion in the middle commit.
    git(&f.repo, &["switch", "--detach", &middle]);
    let after = DOUBLED_TEST.replace(
        "#[test] // a test\nfn inserted",
        "#[different] // a test\nfn inserted",
    );
    fs::write(f.repo.join(PATH), &after).unwrap();
    let new = commit(&f.repo, "Rename the first attribute");
    reference_comparison(&f, [SINGLE_TEST, &after], [[3, 3], [5, 5]], [&[], &[]], &[]);
    let (_, value) = f.run_between(&first, &new);
    let definition = entry(&value, "new", "route");
    assert_eq!(
        definition["reason"], "line_mapping_ambiguous",
        "{definition}"
    );
    assert_eq!(definition["commits"], json!([]));
}

#[test]
fn old_definition_cannot_cross_an_ambiguous_intermediate_commit() {
    let f = Fixture::new();
    let before = "// comment\nfn b() {\n// comment\n    y();\n";
    let middle = "    if q {\n// comment\n    y();\n    y();\n";
    let after = "    if q {\n        zz();\n    y();\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Before replacing one comment");
    fs::write(f.repo.join(PATH), middle).unwrap();
    commit(&f.repo, "Replace one of two identical comments");
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Replace the other comment");
    reference_comparison(&f, [before, after], [[0, 0], [0, 0]], [&[], &[]], &[]);
    let (_, attachment) = f.run_between(&old, &new);
    let row = entry(&attachment, "old", "retired");
    assert_eq!(row["reason"], "line_mapping_ambiguous", "{row}");
    assert_eq!(row["commits"], json!([]));
}

#[test]
fn old_definition_requires_certain_mapping_between_endpoints() {
    let f = Fixture::new();
    let before = "    other_33();\n}\n    other_33();\n";
    let middle = "    other_33();\n}\n";
    let after = "}\n#[test_33]\n    stmt_33();\nfn_33 item_33() {\n    other_33();\n}\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Start with two identical calls");
    fs::write(f.repo.join(PATH), middle).unwrap();
    commit(&f.repo, "Delete the second call");
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Insert lines around the surviving call");
    reference_comparison(&f, [before, after], [[0, 0], [1, 4]], [&[], &[]], &[]);

    // Each first-parent step preserves the first call. The endpoint patch can
    // instead match the surviving call to the deleted occurrence.
    let (_, attachment) = f.run_between(&old, &new);
    let row = entry(&attachment, "old", "retired");
    assert_eq!(row["reason"], "line_mapping_ambiguous", "{row}");
    assert_eq!(row["commits"], json!([]));
}

#[test]
fn new_definition_follows_replaced_parent_lines() {
    let f = Fixture::new();
    let before = "\n// comment\n    if q {\n        z\n        zz();\nfn b() {\n    y();\n";
    let first = "\n// comment\n#[test]\n        z\n}\n        zz();\n#[test]\n    if q {\n";
    let second = "\n// comment\n}\n}\n\n// comment\n#[test]\n        z\n}\n        zz();\n#[test]\n    if q {\n";
    let after = "    if q {\n    if q {\n}\n}\n}\n\n        z\n// comment\n#[test]\n        z\n}\n        zz();\n#[test]\n    if q {\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Before adding a repeated comment");
    fs::write(f.repo.join(PATH), first).unwrap();
    commit(&f.repo, "Replace the first group");
    fs::write(f.repo.join(PATH), second).unwrap();
    commit(
        &f.repo,
        "Add a second group beginning with the same comment",
    );
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Replace the parent lines of the definition");
    reference_comparison(&f, [before, after], [[4, 5], [1, 1]], [&[], &[]], &[]);

    let (_, attachment) = f.run_between(&old, &new);
    let definition = entry(&attachment, "new", "route");
    assert_eq!(
        definition["reason"], "line_mapping_ambiguous",
        "{definition}"
    );
    assert_eq!(definition["commits"], json!([]));
}

#[test]
fn a_removal_next_to_a_repeated_attribute_is_ambiguous_on_the_old_side() {
    let f = Fixture::new();
    fs::write(f.repo.join(PATH), DOUBLED_TEST).unwrap();
    let old = commit(&f.repo, "Two tests share an attribute");
    fs::write(f.repo.join(PATH), SINGLE_TEST).unwrap();
    let new = commit(&f.repo, "Remove one of the tests");
    reference_comparison(
        &f,
        [DOUBLED_TEST, SINGLE_TEST],
        [[5, 6], [0, 0]],
        [&[], &[]],
        &[],
    );
    let (_, value) = f.run_between(&old, &new);
    let definition = entry(&value, "old", "retired");
    assert_eq!(
        definition["reason"], "line_mapping_ambiguous",
        "{definition}"
    );
    assert_eq!(definition["commits"], json!([]));
}

#[test]
fn reference_sites_extension_proves_only_changed_reference_lines() {
    let f = Fixture::new();
    let before = "fn route() {\n    retired();\n    route();\n}\nfn retired() {}\n";
    let replacement = "fn route() {\n    added();\n    route();\n}\n";
    let after = format!("// Shift the lines.\n{replacement}");
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Use the old target");
    fs::write(f.repo.join(PATH), replacement).unwrap();
    let change = commit(&f.repo, "Replace the reference");
    fs::write(f.repo.join(PATH), &after).unwrap();
    let new = commit(&f.repo, "Shift the references without changing them");
    reference_comparison(
        &f,
        [before, &after],
        [[4, 3], [1, 4]],
        [
            &[
                reference("retired", &json!([[PATH, 1, 4, 1, 11]])),
                reference("route", &json!([[PATH, 1, 4, 2, 9], [PATH, 2, 4, 2, 9]])),
            ],
            &[
                reference("added", &json!([[PATH, 2, 4, 2, 9]])),
                reference("route", &json!([[PATH, 2, 4, 3, 9], [PATH, 3, 4, 3, 9]])),
            ],
        ],
        &[
            json!({"change":"removed","from":{"old":"route","new":"route"},"to":{"old":"retired"},"endpoint":"to","rel":"ref","roles":["read"]}),
            json!({"change":"added","from":{"old":"route","new":"route"},"to":{"new":"added"},"endpoint":"to","rel":"ref","roles":["read"]}),
        ],
    );

    let command = || f.command_between(&old, &new, &f.repo);
    let legacy = command().output().unwrap();
    assert!(
        legacy.status.success(),
        "{}",
        String::from_utf8_lossy(&legacy.stderr)
    );
    let output = command().arg("--reference-sites").output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["version"], "1.1");
    value["version"] = json!("1.0");
    let section = value
        .as_object_mut()
        .unwrap()
        .remove("reference_sites")
        .unwrap();
    assert_eq!(
        value,
        serde_json::from_slice::<Value>(&legacy.stdout).unwrap()
    );
    assert_eq!(section["reasons"]["unsupported_range"], 2);
    let sites = section["items"].as_array().unwrap();
    assert_eq!(sites.len(), 2, "{section}");
    for (site, side, to, range, method, added, removed) in [
        (
            &sites[0],
            "old",
            "retired",
            [1, 4, 1, 11],
            "reverse_blame_deletion",
            0,
            1,
        ),
        (
            &sites[1],
            "new",
            "added",
            [2, 4, 2, 9],
            "line_history",
            1,
            0,
        ),
    ] {
        assert_eq!(site["side"], side);
        assert_eq!(site["from"], "route");
        assert_eq!(site["to"], to);
        assert_eq!(site["roles"], json!(["read"]));
        assert_eq!(site["path"], PATH);
        assert_eq!(site["range"], json!(range));
        assert_eq!(site["status"], "attributed", "{site}");
        assert_eq!(site["commits"][0]["oid"], change);
        assert_eq!(site["commits"][0]["methods"], json!([method]));
        assert_eq!(site["commits"][0]["added"], added);
        assert_eq!(site["commits"][0]["removed"], removed);
    }
}

#[test]
fn omission_index_uses_original_site_order_on_each_side() {
    let f = Fixture::new();
    let before = "fn route() {\n    retired();\n    route();\n}\nfn retired() {}\n";
    let after = "fn route() {\n    added();\n    route();\n}\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Use the old target");
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Replace the reference");
    let mut first_new_row = reference(
        "route",
        &json!([
            [PATH, 2, 0, 2, 0],
            [PATH, 2, 0, 2, 1],
            [PATH, 2, 1, 2, 2],
            [PATH, 2, 2, 2, 3],
            [PATH, 2, 3, 2, 4],
            [PATH, 2, 4, 2, 9],
            [PATH, 2, 5, 2, 6],
            [PATH, 2, 6, 3, 0],
        ]),
    );
    first_new_row["roles"] = json!(["write", "read"]);
    reference_comparison(
        &f,
        [before, after],
        [[4, 3], [0, 3]],
        [
            &[reference(
                "retired",
                &json!([[PATH, 1, 4, 1, 11], [PATH, 2, 4, 2, 4]]),
            )],
            &[
                first_new_row,
                json!({"from":"route","rel":"implements","to":"added","sites":[[PATH,1,4,1,9]],"src":"fixture"}),
                reference(
                    "added",
                    &json!([
                        [PATH, 1, 0, 1, 0],
                        [PATH, 1, 4, 1, 9],
                        [PATH, u32::MAX, 0, u32::MAX, 1],
                    ]),
                ),
            ],
        ],
        &[],
    );

    let attachment = |revision: &str, flag: &str| {
        let output = f
            .command_between(&old, revision, &f.repo)
            .arg(flag)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let mut value = attachment(&new, "--reference-site-counts");
    assert_eq!(value["version"], "1.2");
    let section = &mut value["reference_sites"];
    assert_eq!(
        section.as_object_mut().unwrap().remove("omission_index"),
        Some(json!({
            "old": {"recorded": 2, "omitted_bits": "02"},
            "new": {"recorded": 11, "omitted_bits": "8105"}
        })),
    );
    assert_eq!(section["counts"]["omitted"], 5);
    assert_eq!(section["reasons"]["range_invalid"], 1);
    assert_eq!(section["counts"]["unchanged"], 6);
    assert_eq!(section["counts"]["attributed"], 2);
    value["version"] = json!("1.1");
    assert_eq!(value, attachment(&new, "--reference-sites"));

    let tree = git(&f.repo, &["write-tree"]);
    let disconnected = git(&f.repo, &["commit-tree", &tree, "-m", "Unrelated history"]);
    let value = attachment(&disconnected, "--reference-site-counts");
    let section = &value["reference_sites"];
    assert_eq!(section["coverage"], "unavailable");
    assert_eq!(section["counts"]["omitted"], 13);
    assert_eq!(section["items"], json!([]));
    assert_eq!(
        section["omission_index"],
        json!({
            "old": {"recorded": 2, "omitted_bits": "03"},
            "new": {"recorded": 11, "omitted_bits": "ff07"}
        }),
    );
}

#[test]
fn legacy_reference_section_names_missing_history_even_without_sites() {
    let f = Fixture::new();
    let tree = git(&f.repo, &["write-tree"]);
    let disconnected = git(&f.repo, &["commit-tree", &tree, "-m", "Unrelated history"]);
    let output = f
        .command(&disconnected)
        .arg("--reference-sites")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let section = concat!(
        r#","reference_sites":{"coverage":"unavailable","counts":{"recorded":0,"unchanged":0,"attributed":0,"ambiguous":0,"unavailable":0,"omitted":0},"reasons":{"unsupported_history":0},"git_calls":0,"items":[]}}"#,
        "\n",
    );
    assert!(output.stdout.ends_with(section.as_bytes()));
}

#[test]
fn omission_index_reserves_cli_bytes_and_marks_later_file_groups() {
    let f = Fixture::new();
    let before = "fn route() {\n    retired();\n}\nfn retired() {}\n";
    let after = "fn route() {}\n";
    fs::remove_file(f.repo.join(ADDED_PATH)).unwrap();
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Before the added file");
    fs::write(f.repo.join(PATH), after).unwrap();
    fs::write(f.repo.join(ADDED_PATH), ADDED).unwrap();
    let new = commit(&f.repo, "Replace the old file reference");
    reference_comparison(
        &f,
        [before, after],
        [[3, 2], [0, 0]],
        [
            &[reference("retired", &json!([[PATH, 1, 4, 1, 11]]))],
            &[reference("added", &json!([[ADDED_PATH, 0, 3, 0, 8]]))],
        ],
        &[],
    );
    let command = f.command_between(&old, &new, &f.repo);
    let legacy = f
        .command_between(&old, &new, &f.repo)
        .arg("--reference-sites")
        .output()
        .unwrap();
    assert!(
        legacy.status.success(),
        "{}",
        String::from_utf8_lossy(&legacy.stderr)
    );
    let legacy: Value = serde_json::from_slice(&legacy.stdout).unwrap();
    let items = legacy["reference_sites"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["side"], "old");
    assert_eq!(items[0]["status"], "attributed");
    assert_eq!(items[1]["side"], "new");
    assert_eq!(items[1]["path"], ADDED_PATH);

    let build = Command::new(env!("CARGO"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "build",
            "--locked",
            "--example",
            "producer_with_reference_limit",
            "--message-format=json",
        ])
        .args((!cfg!(debug_assertions)).then_some("--release"))
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let executable = String::from_utf8(build.stdout)
        .unwrap()
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find_map(|row| row["executable"].as_str().map(PathBuf::from))
        .unwrap();
    let run = |limit: usize| {
        Command::new(&executable)
            .arg(limit.to_string())
            .args(command.get_args())
            .arg("--reference-site-counts")
            .output()
            .unwrap()
    };
    let empty_index = r#","omission_index":{"old":{"recorded":1,"omitted_bits":"00"},"new":{"recorded":1,"omitted_bits":"00"}}"#;
    let section_overhead = 1024 + empty_index.len();
    let error = run(section_overhead - 1);
    assert_eq!(error.status.code(), Some(1));
    assert_eq!(error.stdout, b"");
    assert!(
        String::from_utf8_lossy(&error.stderr).contains(
            "reference-site omission index exceeds the attachment byte allowance; use --reference-sites for 1.1"
        )
    );

    // After reserving the index, the Old item falls one byte short. The New
    // file group starts with the exhausted budget.
    let old_item_bytes = serde_json::to_vec(&items[0]).unwrap().len() + 1;
    let result = run(section_overhead + old_item_bytes - 1);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let value: Value = serde_json::from_slice(&result.stdout).unwrap();
    let section = &value["reference_sites"];
    assert_eq!(section["items"], json!([]));
    assert_eq!(section["reasons"]["byte_limit"], 2);
    assert_eq!(section["counts"]["omitted"], 2);
    assert_eq!(
        section["omission_index"],
        json!({
            "old": {"recorded": 1, "omitted_bits": "01"},
            "new": {"recorded": 1, "omitted_bits": "01"}
        }),
    );
}

#[test]
fn reference_sites_reject_surviving_tokens_and_moved_lines() {
    let f = Fixture::new();
    let before = "fn route() {\n    route(1);\n    moved();\n    a();\n    b();\n    c();\n}\nfn retired() {}\n";
    let after = "fn route() {\n    route(2);\n    a();\n    b();\n    c();\n    moved();\n    fresh();\n    shifted();\n}\n";
    let other_path = f.repo.join("notes/transferred.txt");
    fs::write(&other_path, "shifted();\n").unwrap();
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Reference before the edit");
    fs::write(f.repo.join(PATH), after).unwrap();
    fs::remove_file(other_path).unwrap();
    let new = commit(&f.repo, "Edit arguments, move a line and add a reference");
    reference_comparison(
        &f,
        [before, after],
        [[7, 6], [0, 8]],
        [
            &[reference(
                "route",
                &json!([[PATH, 1, 4, 1, 9], [PATH, 2, 4, 2, 9]]),
            )],
            &[reference(
                "route",
                &json!([
                    [PATH, 1, 4, 1, 9],
                    [PATH, 5, 4, 5, 9],
                    [PATH, 6, 4, 6, 9],
                    [PATH, 7, 4, 7, 11]
                ]),
            )],
        ],
        &[],
    );
    let output = f
        .command_between(&old, &new, &f.repo)
        .arg("--reference-sites")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let section = &value["reference_sites"];
    assert_eq!(section["counts"]["ambiguous"], 5, "{section}");
    assert_eq!(section["reasons"]["unverified_movement"], 5);
    assert_eq!(section["counts"]["attributed"], 1);
    let fresh = &section["items"][4];
    assert_eq!(fresh["side"], "new");
    assert_eq!(fresh["range"], json!([6, 4, 6, 9]));
    assert_eq!(fresh["commits"][0]["oid"], new);
}

#[test]
fn reference_sites_do_not_attribute_tokens_retained_across_commits() {
    let f = Fixture::new();
    let before = "fn route() {\n    route(1);\n}\nfn retired() {}\n";
    let after = "fn route() {\n    route(2);\n}\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Establish reference");
    fs::write(f.repo.join(PATH), "fn route() {\n    temporary();\n}\n").unwrap();
    commit(&f.repo, "Remove the reference during a refactor");
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(
        &f.repo,
        "Restore the same reference with a different argument",
    );
    let rows = [reference("route", &json!([[PATH, 1, 4, 1, 9]]))];
    reference_comparison(&f, [before, after], [[3, 2], [0, 2]], [&rows, &rows], &[]);
    let output = f
        .command_between(&old, &new, &f.repo)
        .arg("--reference-sites")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let section = &value["reference_sites"];
    assert_eq!(section["counts"]["attributed"], 0, "{section}");
    assert_eq!(section["reasons"]["unverified_movement"], 2, "{section}");
}

#[test]
fn reference_site_needs_a_range_trace_for_an_earlier_merge() {
    let f = Fixture::new();
    let before = "fn route() {\n    a();\n    b();\n}\nfn retired() {}\n";
    let after = "fn route() {\n    a();\n    fresh();\n    b();\n}\nfn retired() {}\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Before the reference");
    git(&f.repo, &["switch", "-qc", "reference-feature"]);
    fs::write(f.repo.join(PATH), after).unwrap();
    commit(&f.repo, "Introduce a reference on the feature branch");
    git(&f.repo, &["switch", "-q", "main"]);
    git(
        &f.repo,
        &[
            "merge",
            "-q",
            "--no-ff",
            "-m",
            "Integrate the reference",
            "reference-feature",
        ],
    );
    let merge = git(&f.repo, &["rev-parse", "HEAD"]);
    fs::write(f.repo.join("notes/release.txt"), "Later release notes\n").unwrap();
    let later = commit(&f.repo, "Publish release notes");
    reference_comparison(
        &f,
        [before, after],
        [[4, 3], [0, 4]],
        [&[], &[reference("route", &json!([[PATH, 2, 4, 2, 9]]))]],
        &[
            json!({"change":"added","from":{"old":"route","new":"route"},"to":{"old":"route","new":"route"},"rel":"ref","roles":["read"]}),
        ],
    );
    let run = |new| {
        let output = f
            .command_between(&old, new, &f.repo)
            .arg("--reference-sites")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["reference_sites"]["items"][0]
            .clone()
    };
    let endpoint = run(&merge);
    assert_eq!(endpoint["status"], "attributed", "{endpoint}");
    assert_eq!(endpoint["commits"][0]["oid"], merge);
    let earlier = run(&later);
    assert_eq!(earlier["reason"], "line_mapping_ambiguous", "{earlier}");
    assert_eq!(earlier["commits"], json!([]));
}

#[cfg(unix)]
struct GitShim {
    directory: PathBuf,
    path: std::ffi::OsString,
}

#[cfg(unix)]
impl GitShim {
    fn new(fixture: &Fixture) -> Self {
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

    fn run(&self, fixture: &Fixture, old: &str, new: &str) -> Value {
        self.run_with_flag(fixture, old, new, "--reference-sites")
    }

    fn run_with_flag(&self, fixture: &Fixture, old: &str, new: &str, flag: &str) -> Value {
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

#[cfg(unix)]
#[test]
fn reverse_blame_cannot_claim_an_ambiguous_deletion_at_another_coordinate() {
    let f = Fixture::new();
    let end = "fn separate() {}\n#[test] // a test\n";
    let before = format!("{DOUBLED_TEST}{end}");
    let after = format!("{SINGLE_TEST}{end}");
    let anchor = u32::try_from(before.lines().count()).unwrap();
    fs::write(f.repo.join(PATH), &before).unwrap();
    let old = commit(&f.repo, "Before deleting one of the identical attributes");
    fs::write(f.repo.join(PATH), &after).unwrap();
    let new = commit(&f.repo, "Remove one test");
    reference_comparison(
        &f,
        [&before, &after],
        [[anchor - 1, 0], [0, 0]],
        [&[], &[]],
        &[],
    );
    let (_, unmodified) = f.run_between(&old, &new);
    assert_eq!(
        entry(&unmodified, "old", "retired")["reason"],
        "no_line_changes"
    );

    let shim = GitShim::new(&f);
    fs::write(
        shim.directory.join("blame-range"),
        format!("{anchor},{anchor}\n"),
    )
    .unwrap();
    fs::write(
        shim.directory.join("blame"),
        format!(
            "{old} 6 {anchor} 1\nprevious {new} {PATH}\nfilename {PATH}\n\t#[test] // a test\n"
        ),
    )
    .unwrap();
    let attachment = shim.run(&f, &old, &new);
    let definition = entry(&attachment, "old", "retired");
    assert_eq!(
        definition["reason"], "line_mapping_ambiguous",
        "{definition}"
    );
    assert_eq!(definition["commits"], json!([]));
}

#[cfg(unix)]
#[test]
fn reference_site_requires_the_exact_trace_rank_and_source_bytes() {
    let f = Fixture::new();
    let before = "fn route() {\n    former();\n    step(0);\n}\nfn retired() {}\n";
    let interim = "fn route() {\n    interim();\n    step(0);\n}\n";
    let after = "fn route() {\n    added();\n    step(1);\n}\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Before the site");
    fs::write(f.repo.join(PATH), interim).unwrap();
    let wrong = commit(&f.repo, "Another edit on the same line");
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Introduce the final site");
    reference_comparison(
        &f,
        [before, after],
        [[4, 3], [0, 3]],
        [&[], &[reference("added", &json!([[PATH, 1, 4, 1, 9]]))]],
        &[
            json!({"change":"added","from":{"old":"route","new":"route"},"to":{"new":"added"},"endpoint":"to","rel":"ref","roles":["read"]}),
        ],
    );

    let shim = GitShim::new(&f);
    let trace = shim.directory.join("trace");
    let check = || shim.run(&f, &old, &new)["reference_sites"]["items"][0].clone();
    assert_eq!(check()["commits"][0]["oid"], new);

    fs::write(&trace, []).unwrap();
    let empty = check();
    assert_eq!(empty["reason"], "line_mapping_ambiguous", "{empty}");
    assert_eq!(empty["commits"], json!([]));

    let patch = git(
        &f.repo,
        &[
            "diff",
            "--no-indent-heuristic",
            "--unified=0",
            &old,
            &wrong,
            "--",
            PATH,
        ],
    );
    fs::write(&trace, format!("\0{wrong}\0\n{patch}\n")).unwrap();
    let wrong_rank = check();
    assert_eq!(
        wrong_rank["reason"], "line_mapping_ambiguous",
        "{wrong_rank}"
    );
    assert_eq!(wrong_rank["commits"], json!([]));

    let adjacent_trace = git(
        &f.repo,
        &[
            "log",
            "--first-parent",
            "--format=%x00%H%x00",
            "-L",
            &format!("3,3:{PATH}"),
            &format!("{wrong}..{new}"),
        ],
    );
    fs::write(&trace, format!("{adjacent_trace}\n")).unwrap();
    let wrong_line = check();
    assert_eq!(
        wrong_line["reason"], "line_mapping_ambiguous",
        "{wrong_line}"
    );
    assert_eq!(wrong_line["commits"], json!([]));

    fs::remove_file(trace).unwrap();
    fs::write(shim.directory.join("rewrite-patch"), []).unwrap();
    let wrong_bytes = check();
    assert_eq!(
        wrong_bytes["reason"], "line_mapping_ambiguous",
        "{wrong_bytes}"
    );
    assert_eq!(wrong_bytes["commits"], json!([]));
}

#[cfg(unix)]
#[test]
fn reference_site_command_budget_reports_every_omission() {
    let f = Fixture::new();
    let before = "fn route() {\n}\nfn retired() {}\n";
    let after = format!("fn route() {{\n{}}}\n", "    added();\n".repeat(8_006));
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Before the references");
    fs::write(f.repo.join("unrelated.txt"), "Unrelated\n").unwrap();
    let unrelated = commit(&f.repo, "Change an unrelated file");
    fs::write(f.repo.join(PATH), &after).unwrap();
    let new = commit(&f.repo, "Add many individually traceable lines");
    let sites = (1..=8_006)
        .map(|line| json!([PATH, line, 4, line, 9]))
        .collect::<Vec<_>>();
    reference_comparison(
        &f,
        [before, &after],
        [[2, 1], [0, 8_007]],
        [&[], &[reference("added", &json!(sites))]],
        &[
            json!({"change":"added","from":{"old":"route","new":"route"},"to":{"new":"added"},"endpoint":"to","rel":"ref","roles":["read"]}),
        ],
    );
    let shim = GitShim::new(&f);
    fs::write(shim.directory.join("trace"), []).unwrap();
    let value = shim.run_with_flag(&f, &old, &new, "--reference-site-counts");
    let sites = &value["reference_sites"];
    assert_eq!(sites["git_calls"], 8_000);
    assert_eq!(sites["coverage"], "truncated");
    let skipped = sites["counts"]["omitted"].as_u64().unwrap();
    let skipped_sites = usize::try_from(skipped).unwrap();
    assert!(skipped > 0);
    assert_eq!(sites["reasons"]["trace_limit"], skipped);
    assert_eq!(
        sites["counts"]["ambiguous"].as_u64().unwrap() + skipped,
        8_006
    );
    let omitted = |section: &Value| {
        let bitmap = section["omission_index"]["new"]["omitted_bits"]
            .as_str()
            .unwrap();
        assert_eq!(bitmap.len(), 2 * 8_006usize.div_ceil(8));
        (0..bitmap.len() / 2)
            .flat_map(|byte| {
                let bits = u8::from_str_radix(&bitmap[2 * byte..2 * byte + 2], 16).unwrap();
                (0..8).filter_map(move |bit| ((bits & (1 << bit)) != 0).then_some(8 * byte + bit))
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        omitted(sites),
        ((8_006 - skipped_sites)..8_006).collect::<Vec<_>>()
    );

    let last = sites["items"].as_array().unwrap().last().unwrap()["range"][0]
        .as_u64()
        .unwrap()
        + 1;
    fs::write(
        shim.directory.join("late-trace"),
        format!("{last},{last}:{PATH}\n"),
    )
    .unwrap();
    fs::write(
        shim.directory.join("late-result"),
        format!("\0{unrelated}\0\n"),
    )
    .unwrap();
    let interrupted = shim.run_with_flag(&f, &old, &new, "--reference-site-counts");
    let interrupted = &interrupted["reference_sites"];
    assert_eq!(interrupted["git_calls"], 8_000);
    assert_eq!(interrupted["reasons"]["trace_limit"], skipped + 1);
    assert_eq!(interrupted["counts"]["omitted"], skipped + 1);
    assert_eq!(
        omitted(interrupted),
        ((8_005 - skipped_sites)..8_006).collect::<Vec<_>>(),
    );
    assert_eq!(
        interrupted["items"].as_array().unwrap().len() + 1,
        sites["items"].as_array().unwrap().len()
    );
}

#[test]
fn reference_site_entry_budget_keeps_each_relationships_first_site() {
    let f = Fixture::new();
    let before = "fn route() {\n}\nfn retired() {}\n";
    let after = format!(
        "fn route() {{\n    {}\n    fresh();\n}}\n",
        "added(); ".repeat(25_001)
    );
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Establish the definitions");
    fs::write(f.repo.join(PATH), &after).unwrap();
    let new = commit(&f.repo, "Add two reference relations");
    let sites = (0..25_001)
        .map(|index| json!([PATH, 1, 4 + index * 9, 1, 9 + index * 9]))
        .collect::<Vec<_>>();
    reference_comparison(
        &f,
        [before, &after],
        [[2, 1], [0, 3]],
        [
            &[],
            &[
                reference("added", &json!(sites)),
                reference("route", &json!([[PATH, 2, 4, 2, 9]])),
            ],
        ],
        &[
            json!({"change":"added","from":{"old":"route","new":"route"},"to":{"old":"route","new":"route"},"rel":"ref","roles":["read"]}),
            json!({"change":"added","from":{"old":"route","new":"route"},"to":{"new":"added"},"endpoint":"to","rel":"ref","roles":["read"]}),
        ],
    );
    let output = f
        .command_between(&old, &new, &f.repo)
        .arg("--reference-site-counts")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let sites = &value["reference_sites"];
    assert_eq!(sites["coverage"], "truncated");
    assert_eq!(sites["reasons"]["entry_limit"], 2);
    assert_eq!(sites["counts"]["attributed"], 25_000);
    assert_eq!(
        sites["omission_index"],
        json!({
            "old": {"recorded": 0, "omitted_bits": ""},
            "new": {"recorded": 25_002, "omitted_bits": format!("{}8001", "00".repeat(3124))}
        }),
    );
    let items = sites["items"].as_array().unwrap();
    assert_eq!(items.len(), 25_000);
    assert_eq!(items[0]["range"], json!([1, 4, 1, 9]));
    assert_eq!(items[24_999]["to"], "route");
    assert_eq!(items[24_999]["range"], json!([2, 4, 2, 9]));
}

#[test]
fn movement_checks_identifier_boundaries_and_known_language() {
    let f = Fixture::new();
    let before = "fn route() {\n    position_encoding();\n}\nfn retired() {}\n";
    let after = "fn route() {\n    position();\n}\n";
    let readme = f.repo.join("notes/position.md");
    fs::write(&readme, "The position in this example.\n").unwrap();
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(
        &f.repo,
        "Use a different identifier and mention the idea in prose",
    );
    fs::remove_file(readme).unwrap();
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Add the actual reference");
    reference_comparison(
        &f,
        [before, after],
        [[3, 2], [0, 2]],
        [&[], &[reference("added", &json!([[PATH, 1, 4, 1, 12]]))]],
        &[
            json!({"change":"added","from":{"old":"route","new":"route"},"to":{"new":"added"},"endpoint":"to","rel":"ref","roles":["read"]}),
        ],
    );
    let output = f
        .command_between(&old, &new, &f.repo)
        .arg("--reference-sites")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let site = &value["reference_sites"]["items"][0];
    assert_eq!(site["commits"][0]["oid"], new, "{site}");
}

#[test]
fn reverse_blame_claim_requires_the_first_parent_patch() {
    let f = Fixture::new();
    let before = "\n    retired();\n";
    let after = "    retired();\n\n";
    fs::write(f.repo.join(PATH), before).unwrap();
    let old = commit(&f.repo, "Blank line before the call");
    fs::write(f.repo.join(PATH), after).unwrap();
    let new = commit(&f.repo, "Move the blank line after the call");

    let range = format!("{old}..{new}");
    let blame = git(
        &f.repo,
        &[
            "blame",
            "--reverse",
            "--first-parent",
            "--line-porcelain",
            "-L",
            "2,2",
            &range,
            "--",
            PATH,
        ],
    );
    assert!(blame.contains(&format!("previous {new} {PATH}")), "{blame}");
    let patch = git(
        &f.repo,
        &[
            "diff",
            "--no-indent-heuristic",
            "--unified=0",
            &old,
            &new,
            "--",
            PATH,
        ],
    );
    assert!(patch.lines().any(|line| line == "@@ -1 +0,0 @@"), "{patch}");

    let mut prefix = entity("route", PATH, 0, 0);
    prefix["def"]["name"] = json!([0, 0, 0, 0]);
    prefix["def"]["body"] = json!([0, 0, 1, 0]);
    snapshot(
        &f.temp.path().join("old"),
        &[(PATH, before)],
        &[entity("retired", PATH, 1, 1), prefix],
    );
    snapshot(
        &f.temp.path().join("new"),
        &[(ADDED_PATH, ADDED), (PATH, after)],
        &[
            entity("added", ADDED_PATH, 0, 0),
            entity("route", PATH, 0, 0),
        ],
    );

    let output = f.command_between(&old, &new, &f.repo).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let retired = entry(&value, "old", "retired");
    assert_eq!(retired["reason"], "line_mapping_ambiguous", "{retired}");
    assert_eq!(retired["commits"], json!([]));
    let prefix = entry(&value, "old", "route");
    assert_eq!(prefix["anchor"]["anchor_scope"], "definition", "{prefix}");
}

#[cfg(unix)]
#[test]
fn producer_rejects_git_older_than_2_45() {
    use std::os::unix::fs::PermissionsExt;

    let f = Fixture::new();
    let fake = f.temp.path().join("git");
    fs::write(
        &fake,
        "#!/bin/sh\n[ \"$#\" -eq 1 ] && [ \"$1\" = version ] || exit 86\nprintf 'git version 2.44.9\\n'\n",
    )
    .unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    let output = f
        .command(&f.new)
        .env("PATH", f.temp.path())
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert_eq!(output.stdout, b"");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Git 2.45 or newer is required"), "{stderr}");
    assert!(stderr.contains("2.44.9"), "{stderr}");
}

#[test]
fn change_outside_new_anchor_stays_file_only() {
    let f = Fixture::new();
    let previous = git(&f.repo, &["rev-parse", "HEAD^"]);
    let output = f
        .command_between(&previous, &f.new, &f.repo)
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let route = entry(&value, "new", "route");
    assert_eq!(route["reason"], "no_line_changes", "{route}");
    assert_eq!(route["commits"], json!([]));
    let touched = &value["interval_commits"]["items"][0];
    assert_eq!(touched["oid"], f.new);
    assert_eq!(touched["paths"][0]["new_path"], PATH);
}

#[test]
fn interval_commits_and_limits() {
    let f = Fixture::new();
    let (_, value) = f.run(&f.new);
    assert_eq!(value["interval_commits"]["coverage"], "complete");
    let commits = value["interval_commits"]["items"].as_array().unwrap();
    assert_eq!(commits.len(), 5);
    assert_eq!(commits[0]["oid"], f.new);
    assert_eq!(commits[1]["oid"], f.outside);
    let paths = commits[1]["paths"].as_array().unwrap();
    assert!(paths.contains(&json!({"old_path":"notes/old name.txt","new_path":"notes/new name.txt","added":0,"removed":0,"binary":false})));
    assert!(paths.contains(&json!({"old_path":"notes/blob.bin","new_path":"notes/blob.bin","added":null,"removed":null,"binary":true})));
    assert!(paths.contains(
        &json!({"old_path":null,"new_path":"notes/empty.txt","added":0,"removed":0,"binary":false})
    ));
    assert!(commits[2]["paths"].as_array().unwrap().contains(&json!({
        "old_path":"notes/removed-empty.txt","new_path":null,"added":0,"removed":0,"binary":false
    })));
}

fn update_route_snapshot(fixture: &Fixture, path: &str, body: &str) {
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

#[test]
fn uncertain_histories_are_scoped() {
    let f = Fixture::new();
    let renamed = "src/route map é.rs";
    git(&f.repo, &["mv", PATH, renamed]);
    let rename = commit(&f.repo, "Rename the route");
    let text = fs::read_to_string(f.repo.join(renamed)).unwrap();
    update_route_snapshot(&f, renamed, &text);
    let (_, value) = f.run(&rename);
    let case = entry(&value, "new", "route");
    assert_eq!(case["status"], "ambiguous", "{case}");
    assert_eq!(case["reason"], "line_mapping_ambiguous");
    assert_eq!(case["commits"], json!([]));
    assert_eq!(
        value["interval_commits"]["items"][0]["paths"][0]["new_path"],
        renamed
    );

    git(&f.repo, &["switch", "--orphan", "disconnected"]);
    fs::write(f.repo.join("unrelated"), "A separate history\n").unwrap();
    let separate = commit(&f.repo, "Start elsewhere");
    let (_, value) = f.run(&separate);
    assert_eq!(value["history"], "unsupported-interval");
    assert_eq!(
        value["interval_commits"],
        json!({
            "coverage":"unavailable","reasons":["unsupported_interval"],"items":[]
        })
    );
    assert_eq!(
        entry(&value, "new", "route")["reason"],
        "unsupported_history"
    );
}

#[test]
fn merge_uses_the_verified_first_parent() {
    let f = Fixture::new();
    git(&f.repo, &["switch", "-qc", "feature"]);
    let text = fs::read_to_string(f.repo.join(PATH))
        .unwrap()
        .replace("let n = 3", "let n = 4");
    fs::write(f.repo.join(PATH), &text).unwrap();
    let feature = commit(&f.repo, "Change feature line");
    git(&f.repo, &["switch", "-q", "main"]);
    git(
        &f.repo,
        &[
            "merge",
            "-q",
            "--no-ff",
            "-m",
            "Integrate feature",
            "feature",
        ],
    );
    let merged = git(&f.repo, &["rev-parse", "HEAD"]);
    update_route_snapshot(&f, PATH, &text);
    let (_, value) = f.run(&merged);
    let case = entry(&value, "new", "route");
    assert_eq!(case["status"], "attributed", "{case}");
    let lines = case["commits"].as_array().unwrap();
    assert!(
        lines.iter().any(|commit| commit["oid"] == merged
            && commit["added"] == 1
            && commit["removed"] == 1),
        "{case}"
    );
    assert!(lines.iter().all(|commit| commit["oid"] != feature));
    assert_eq!(
        value["interval_commits"]["items"][0]["paths"][0]["added"],
        1
    );
    assert_eq!(
        value["interval_commits"]["items"][0]["paths"][0]["removed"],
        1
    );

    fs::write(f.repo.join("notes/after-merge.txt"), "Release notes\n").unwrap();
    let later = commit(&f.repo, "Publish release notes");
    let (_, after) = f.run(&later);
    let case = entry(&after, "new", "route");
    assert_eq!(case["reason"], "line_mapping_ambiguous", "{case}");
    assert_eq!(case["commits"], json!([]));
}

#[test]
fn hunkless_endpoint_merge_requires_agreement_on_hunk_bounds() {
    let prefix = "fn example() {\n// boundary\n    repeat();\n}\n";
    let suffix = "// boundary\n    repeat();\n}\n\n    finish();\n}\n";
    let before =
        format!("{prefix}\n    repeat();\n    repeat();\n    repeat();\n    repeat();\n{suffix}");
    let next = before.replacen("\n\n    repeat();", "\n\n\n    repeat();", 1);
    let middle =
        format!("{prefix}    other();\n\n\n    repeat();\n    repeat();\n    repeat();\n{suffix}");
    let after = format!(
        "{prefix}    other();\n    keep();\n\n    keep();\n\n\n    marker();\n    repeat();\n    repeat();\n{suffix}"
    );

    for crlf in [false, true] {
        let f = Fixture::new();
        let encode = |text: &str| {
            if crlf {
                text.trim_end_matches('\n').replace('\n', "\r\n")
            } else {
                text.to_owned()
            }
        };
        let make_commit = |text: &str, subject: &str, parents: &[&str]| {
            fs::write(f.repo.join(PATH), encode(text)).unwrap();
            git(&f.repo, &["add", "--", PATH]);
            let tree = git(&f.repo, &["write-tree"]);
            let mut args = vec!["commit-tree", &tree, "-m", subject];
            for parent in parents {
                args.extend(["-p", parent]);
            }
            git(&f.repo, &args)
        };
        let old = make_commit(&before, "Start with repeated calls", &[&f.new]);
        let first = make_commit(&next, "Add a blank line", &[&old]);
        let branch = make_commit(&format!("{before}// Side change\n"), "Side change", &[&old]);
        let merge = make_commit(&middle, "Merge with another call", &[&first, &branch]);
        let branch = make_commit(&format!("{next}// Side change\n"), "Side change", &[&first]);
        let new = make_commit(&after, "Merge the repeated insertion", &[&merge, &branch]);
        reference_comparison(
            &f,
            [&encode(&before), &encode(&after)],
            [[2, 2], [7, 7]],
            [&[], &[]],
            &[],
        );

        // The range log supplies no hunk. Myers puts only line 8 in its hunk,
        // while Histogram groups it with the two preceding lines.
        let (_, attachment) = f.run_between(&old, &new);
        let row = entry(&attachment, "new", "route");
        assert_eq!(row["reason"], "line_mapping_ambiguous", "{row}");
        assert_eq!(row["commits"], json!([]));
    }
}

#[test]
fn reports_shallow_reversed_and_missing_inputs() {
    let f = Fixture::new();
    let shallow = f.temp.path().join("shallow");
    git(
        f.temp.path(),
        &["clone", "-q", "--depth=1", "--no-local", "repo", "shallow"],
    );
    for (mut command, expected) in [
        (
            f.command_at(&f.new, &shallow),
            vec!["repository is shallow"],
        ),
        (
            f.command_between(&f.new, &f.old, &f.repo),
            vec!["--old-rev", "--new-rev", "reversed", &f.old],
        ),
        (
            f.command("not-a-known-revision"),
            vec!["--new-rev", "not-a-known-revision", "rev-parse", "fatal:"],
        ),
    ] {
        let output = command.output().unwrap();
        assert!(!output.status.success());
        assert_eq!(output.stdout, b"");
        let stderr = String::from_utf8_lossy(&output.stderr);
        for text in expected {
            assert!(stderr.contains(text), "{stderr}");
        }
    }

    fs::remove_file(f.temp.path().join("new/targets.jsonl")).unwrap();
    let output = f.command(&f.new).output().unwrap();
    assert!(!output.status.success());
    assert_eq!(output.stdout, b"");
    assert!(String::from_utf8_lossy(&output.stderr).contains("targets.jsonl"));
}

#[cfg(unix)]
#[test]
fn git_configuration_isolation() {
    use std::os::unix::fs::PermissionsExt;

    let f = Fixture::new();
    let settings = f.temp.path();
    let marker = settings.join("helper-ran");
    let helper = settings.join("helper");
    fs::write(
        &helper,
        format!("#!/bin/sh\nprintf invoked >> '{}'\n", marker.display()),
    )
    .unwrap();
    fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
    let tree = git(&f.repo, &["rev-parse", "HEAD^{tree}"]);
    let replacement = git(&f.repo, &["commit-tree", &tree, "-m", "A replacement"]);
    git(&f.repo, &["replace", &f.new, &replacement]);
    let helper = helper.to_str().unwrap();
    for key in [
        "diff.external",
        "diff.route.textconv",
        "core.fsmonitor",
        "core.pager",
        "pager.log",
    ] {
        git(&f.repo, &["config", key, helper]);
    }
    fs::create_dir_all(f.repo.join(".git/info")).unwrap();
    fs::write(f.repo.join(".git/info/attributes"), "*.rs diff=route\n").unwrap();
    for name in ["post-index-change", "reference-transaction"] {
        let hook = settings.join(name);
        fs::copy(helper, &hook).unwrap();
        fs::set_permissions(hook, fs::Permissions::from_mode(0o700)).unwrap();
    }
    git(
        &f.repo,
        &["config", "core.hooksPath", settings.to_str().unwrap()],
    );
    let mut cmd = f.command(&f.new);
    Command::envs(
        &mut cmd,
        [
            ("GIT_DIR", "/invalid-git-directory"),
            ("GIT_EXTERNAL_DIFF", helper),
            ("GIT_PAGER", helper),
            ("GIT_CONFIG_COUNT", "1"),
            ("GIT_CONFIG_KEY_0", "core.fsmonitor"),
            ("GIT_CONFIG_VALUE_0", helper),
        ],
    );
    let output = cmd.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        value["interval_commits"]["items"][0]["subject"],
        "Update an unrelated line"
    );
    assert_eq!(entry(&value, "new", "route")["commits"][0]["oid"], f.first);
    assert!(!marker.exists());
}

#[cfg(unix)]
#[test]
fn missing_promised_object_is_unavailable_without_fetching() {
    use std::os::unix::fs::PermissionsExt;

    let f = Fixture::new();
    let id = git(&f.repo, &["rev-parse", &format!("HEAD:{ADDED_PATH}")]);
    let (prefix, rest) = id.split_at(2);
    fs::remove_file(f.repo.join(".git/objects").join(prefix).join(rest)).unwrap();
    git(&f.repo, &["config", "extensions.partialClone", "origin"]);
    git(&f.repo, &["config", "remote.origin.promisor", "true"]);
    git(
        &f.repo,
        &["config", "remote.origin.url", "sentinel::missing"],
    );
    let helper = f.temp.path().join("git-remote-sentinel");
    let marker = f.temp.path().join("fetch-ran");
    fs::write(
        &helper,
        format!("#!/bin/sh\nprintf invoked >> '{}'\n", marker.display()),
    )
    .unwrap();
    fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
    let mut cmd = f.command(&f.new);
    let inherited = std::env::var_os("PATH").unwrap();
    let path = std::env::join_paths(
        std::iter::once(f.temp.path().to_path_buf()).chain(std::env::split_paths(&inherited)),
    )
    .unwrap();
    Command::env(&mut cmd, "PATH", path);
    let output = cmd.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(entry(&value, "new", "added")["reason"], "trace_failed");
    assert!(!marker.exists());
}

#[test]
fn large_change_keeps_a_sorted_path_prefix() {
    let f = Fixture::new();
    for index in 0..16_386 {
        fs::write(f.repo.join(format!("notes/case-{index:05}")), []).unwrap();
    }
    let oid = commit(&f.repo, "Update many files");
    let after = fs::read_to_string(f.repo.join(PATH)).unwrap();
    let refs = [reference("route", &json!([[PATH, 3, 4, 3, 5]]))];
    reference_comparison(&f, [ROUTE, &after], [[6, 4], [2, 5]], [&refs, &refs], &[]);
    let output = f.command(&oid).arg("--reference-sites").output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let facts = &value["interval_commits"];
    assert_eq!(facts["coverage"], "truncated");
    assert!(
        facts["reasons"]
            .as_array()
            .unwrap()
            .contains(&json!("path_limit"))
    );
    assert_eq!(facts["items"][0]["path_coverage"], "truncated");
    let paths = facts["items"][0]["paths"].as_array().unwrap();
    assert_eq!(paths.len(), 16_384);
    assert_eq!(paths[0]["new_path"], "notes/case-00000");
    assert_eq!(paths[16_383]["new_path"], "notes/case-16383");
    assert_eq!(entry(&value, "new", "route")["commits"][0]["oid"], f.first);
    let sites = &value["reference_sites"];
    assert_eq!(sites["coverage"], "unavailable");
    assert_eq!(sites["reasons"]["path_coverage_incomplete"], 2);
    assert_eq!(sites["items"], json!([]));
    assert_eq!(sites["git_calls"], 0);
}

#[test]
fn source_boundaries_and_bare_sha256_repository() {
    let f = Fixture::with_object_format("sha256");
    let bare = f.temp.path().join("bare");
    git(
        &f.repo,
        &["clone", "-q", "--bare", ".", bare.to_str().unwrap()],
    );
    let output = f.command_at(&f.new, &bare).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["object_format"], "sha256");
    assert_eq!(value["revisions"]["old"].as_str().unwrap().len(), 64);
    assert_eq!(entry(&value, "new", "route")["commits"][0]["oid"], f.first);

    let (_, equal) = f.run(&f.old);
    assert_eq!(equal["history"], "first-parent-interval");
    assert_eq!(equal["interval_commits"]["items"], json!([]));
    assert_eq!(entry(&equal, "old", "route")["reason"], "no_line_changes");
    assert_eq!(entry(&equal, "new", "added")["reason"], "file_missing");
}

#[test]
fn broad_file_scope_is_independent_of_line_counts() {
    let f = Fixture::new();
    let body = "// Revised\n\nfn route() -> u8 {\n    let count = 5;\n    count\n}\n\nfn rewritten() -> u8 {\n    // Separate change.\n    let rare = 100;\n    rare - 1\n}\n";
    fs::write(f.repo.join(PATH), body).unwrap();
    let wide = commit(&f.repo, "Rewrite the file");
    update_route_snapshot(&f, PATH, body);
    let (_, value) = f.run(&wide);
    let case = entry(&value, "new", "route");
    let evidence = case["commits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|commit| commit["oid"] == wide)
        .unwrap();
    assert_eq!(evidence["file_scope"], "broad");
    assert_eq!(evidence["added"], 2);
    assert_eq!(evidence["removed"], 2);
}

#[test]
fn mismatched_comparison_fails_without_output() {
    let f = Fixture::new();
    let file = f.temp.path().join("diff/manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    manifest["old"]["counts"]["files"] = json!(0);
    fs::write(file, serde_json::to_vec(&manifest).unwrap()).unwrap();
    let output = f.command(&f.new).output().unwrap();
    assert!(!output.status.success());
    assert_eq!(output.stdout, b"");
    assert!(String::from_utf8_lossy(&output.stderr).contains("manifest.json"));
}

#[test]
fn several_definition_anchors_never_choose_one_for_the_group() {
    let f = Fixture::new();
    let root = f.temp.path().join("new");
    let mut rows = vec![
        entity("added", ADDED_PATH, 0, 0),
        json!({"key":"route","name":"route","symbol":"fixture route","group":true,"src":"scip:fixture"}),
        entity("route#one", PATH, 2, 5),
        entity("route#two", PATH, 7, 8),
    ];
    for row in &mut rows[2..] {
        row["member_of"] = json!("route");
        row["symbol"] = json!("fixture route");
    }
    write_rows(&root.join("entities.jsonl"), &rows);
    for (file, side) in [
        (root.join("manifest.json"), false),
        (f.temp.path().join("diff/manifest.json"), true),
    ] {
        let mut manifest: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        let counts = if side {
            &mut manifest["new"]["counts"]
        } else {
            &mut manifest["counts"]
        };
        counts["entities"] = json!(rows.len());
        fs::write(file, serde_json::to_vec(&manifest).unwrap()).unwrap();
    }
    let diff = f.temp.path().join("diff");
    let rows_path = diff.join("entities.jsonl");
    let mut changes: Vec<Value> = fs::read_to_string(&rows_path)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    changes.extend(rows[2..].iter().map(|row| {
        json!({
            "change":"added","new":row["key"],"name":row["name"],"file":PATH
        })
    }));
    write_rows(&rows_path, &changes);
    let manifest_path = diff.join("manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["counts"]["entities"]["added"] = json!(3);
    fs::write(manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    let (_, value) = f.run(&f.new);
    let group = entry(&value, "new", "route");
    assert_eq!(group["status"], "ambiguous", "{group}");
    assert_eq!(group["reason"], "multiple_definitions");
    assert_eq!(group["anchor"], Value::Null);
    assert_eq!(group["commits"], json!([]));
}

#[test]
fn command_usage_is_explicit() {
    for (args, success) in [
        (vec!["--help"], true),
        (vec![], false),
        (vec!["--help", "--repo", "."], false),
        (vec!["--repo", ".", "--help"], false),
        (vec!["--repo", "."], false),
        (vec!["--repo", ".", "--repo", "."], false),
        (vec!["--old-rev"], false),
        (vec!["--reference-sites", "--reference-site-counts"], false),
        (
            vec!["--reference-site-counts", "--reference-site-counts"],
            false,
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_gosanja-commit-evidence"))
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(output.status.success(), success, "{args:?}");
        if success {
            assert!(output.stdout.starts_with(b"usage: gosanja-commit-evidence"));
            assert!(String::from_utf8_lossy(&output.stdout).contains("--reference-site-counts"));
        } else {
            assert_eq!(output.stdout, b"");
            assert!(String::from_utf8_lossy(&output.stderr).contains("usage:"));
        }
    }
}
