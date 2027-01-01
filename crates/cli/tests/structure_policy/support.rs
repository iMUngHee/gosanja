use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

pub(super) const DIRECTIONS: &str = r#"
format-version = 1
[scope]
include = ["."]
[[module]]
name = "alpha"
paths = ["alpha/"]
description = "Owns the entry point."
[[module]]
name = "beta"
paths = ["beta/"]
[[module]]
name = "gamma"
paths = ["gamma/"]
[[rule]]
name = "directions"
kind = "allowed-dependencies"
group-by = "module"
reference-site = "all"
test-site-pattern = '(^|/)tests/'
allowed = [{ from = "alpha", to = "beta" }, { from = "beta", to = "alpha", scope = "test" }]
"#;

pub(super) const CYCLES: &str = r#"
format-version = 1
[scope]
include = ["."]
[[rule]]
name = "cycles"
kind = "no-cycle-regression"
group-by = "file"
reference-site = "all"
target-placement = "direct-definition"
non-increasing = ["nodes-in-cycles", "edges-in-cycles"]
"#;

pub(super) const WORKSPACE: &str = r#"
format-version = 1
[scope]
include = ["."]
[[module]]
name = "alpha"
paths = ["alpha/"]
package = { manager = "cargo", name = "alpha" }
[[module]]
name = "beta"
paths = ["beta/"]
package = { manager = "cargo", name = "beta" }
[[rule]]
name = "workspace"
kind = "allowed-dependencies"
group-by = "workspace-package"
reference-site = "first"
test-site-pattern = '(^|/)tests/'
allowed = [{ from = "alpha", to = "beta" }]
"#;

pub(super) const FILES: &[(&str, &str)] = &[
    ("alpha", "alpha/lib.rs"),
    ("beta", "beta/lib.rs"),
    ("delta", "delta/lib.rs"),
    ("gamma", "gamma/lib.rs"),
];

pub(super) fn gosanja(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_gosanja"))
        .env_clear()
        .current_dir(root)
        .args(args)
        .output()
        .expect("run gosanja")
}

pub(super) fn path_text(path: &Path) -> &str {
    path.to_str().expect("test paths are UTF-8")
}

pub(super) fn key(name: &str) -> String {
    format!("cargo:{name}:{name}().")
}

pub(super) fn reference(from: &str, to: &str, file: &str, lines: &[u32]) -> Value {
    let sites: Vec<_> = lines
        .iter()
        .map(|line| json!([file, line, 0, line, 1]))
        .collect();
    json!({"from": key(from), "to": key(to), "rel": "ref", "roles": [], "sites": sites,
           "src": "core:reference-in-body"})
}

pub(super) fn snapshot(
    root: &Path,
    name: &str,
    files: &[(&str, &str)],
    mut relations: Vec<Value>,
    gaps: &[Value],
) -> PathBuf {
    let dir = root.join(name);
    fs::create_dir(&dir).expect("snapshot directory");
    let mut file_rows: Vec<_> = files
        .iter()
        .map(|(_, file)| json!({"path":file,"language":"rust","bytes":50,"lines":10,"sha256":"0".repeat(64)}))
        .collect();
    file_rows.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    let mut entities: Vec<_> = files
        .iter()
        .map(|(name, file)| {
            json!({
                "key":key(name),"symbol":format!("fixture cargo {name} 1.0.0 {name}()."),
                "kind":"rust:function","role":"callable","name":name,
                "def":{"file":file,"name":[0,0,0,1],"body":[0,0,9,0],"body_src":"scip:fixture"},
                "src":"scip:fixture"
            })
        })
        .collect();
    entities.sort_by(|a, b| a["key"].as_str().cmp(&b["key"].as_str()));
    relations.sort_by(|a, b| {
        (a["from"].as_str(), a["to"].as_str()).cmp(&(b["from"].as_str(), b["to"].as_str()))
    });
    let manifest = json!({
        "format":"gosanja-snapshot","schema":"0.11","tool":{"name":"gosanja","version":"0.17.0"},
        "project":{"name":"fixture"},"scopes":[{"path":".","indexers":[{"name":"fixture","version":"1.0.0"}],
        "layers":{"base":"present","syntax":"absent","calls":"absent","build":"absent"},"builds":[]}],
        "counts":{"files":files.len(),"entities":entities.len(),"externals":0,"relations":relations.len(),
        "syntax":0,"gaps":gaps.len(),"targets":0,"dropped_local_references":0}
    });
    fs::write(dir.join("manifest.json"), format!("{manifest}\n")).expect("manifest");
    for (table, rows) in [
        ("files", file_rows.as_slice()),
        ("entities", entities.as_slice()),
        ("relations", relations.as_slice()),
        ("gaps", gaps),
        ("externals", &[]),
        ("syntax", &[]),
        ("targets", &[]),
    ] {
        write_rows(&dir, table, rows);
    }
    assert_status(&gosanja(root, &["validate", path_text(&dir)]), 0);
    dir
}

pub(super) fn write_rows(dir: &Path, table: &str, rows: &[Value]) {
    use std::fmt::Write as _;
    let mut text = String::new();
    for row in rows {
        writeln!(text, "{row}").expect("row");
    }
    fs::write(dir.join(format!("{table}.jsonl")), text).expect("table");
}

pub(super) fn update_manifest(dir: &Path, update: impl FnOnce(&mut Value)) {
    let path = dir.join("manifest.json");
    let mut manifest = serde_json::from_slice(&fs::read(&path).expect("manifest")).expect("JSON");
    update(&mut manifest);
    fs::write(path, format!("{manifest}\n")).expect("updated manifest");
}

pub(super) fn read_rows(dir: &Path, table: &str) -> Vec<Value> {
    fs::read_to_string(dir.join(format!("{table}.jsonl")))
        .expect("table")
        .lines()
        .map(|line| serde_json::from_str(line).expect("row"))
        .collect()
}

/// A copy of the checked-in map of three languages, one scope each.
pub(super) fn languages(root: &Path, name: &str) -> PathBuf {
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/multi-language/expected");
    let map = root.join(name);
    fs::create_dir(&map).expect("snapshot directory");
    for entry in fs::read_dir(fixture).expect("fixture") {
        let entry = entry.expect("fixture file");
        fs::copy(entry.path(), map.join(entry.file_name())).expect("copy");
    }
    map
}

/// Lets the files refer to a container that the snapshot gives no place.
pub(super) fn refer_to_unplaced(dir: &Path, from: &[(&str, &str)]) {
    let mut entities = read_rows(dir, "entities");
    // Nothing in the snapshot is defined inside this container.
    entities.push(
        json!({"key":key("zz"), "role":"container", "name":"zz", "virtual":true,
                         "src":"core:containment"}),
    );
    write_rows(dir, "entities", &entities);
    let mut relations = read_rows(dir, "relations");
    relations.extend(
        from.iter()
            .map(|&(name, file)| reference(name, "zz", file, &[9])),
    );
    relations.sort_by_key(|row| {
        let end = |field: &str| row[field].as_str().map(str::to_owned);
        (end("from"), end("to"))
    });
    write_rows(dir, "relations", &relations);
    update_manifest(dir, |manifest| {
        manifest["counts"]["entities"] = json!(entities.len());
        manifest["counts"]["relations"] = json!(relations.len());
    });
    assert_status(&gosanja(dir, &["validate", "."]), 0);
}

/// Gives the snapshot an adapter with complete syntax and build layers, the given files a mark,
/// and the gaps.
pub(super) fn mark(dir: &Path, files: &[&str], gaps: &[Value]) {
    let mut rows = read_rows(dir, "files");
    for row in &mut rows {
        let path = row["path"].as_str().expect("path").to_owned();
        if gaps
            .iter()
            .any(|gap| gap["code"] == "target-unknown" && gap["file"] == path.as_str())
        {
            continue;
        }
        row["targets"] = json!(["fixture"]);
        if files.contains(&path.as_str()) {
            row["test"] = json!("file");
        }
    }
    write_rows(dir, "files", &rows);
    let mut entities = read_rows(dir, "entities");
    for row in &mut entities {
        if files.contains(&row["def"]["file"].as_str().expect("file")) {
            row["test"] = json!("file");
        }
    }
    write_rows(dir, "entities", &entities);
    write_rows(
        dir,
        "targets",
        &[
            json!({"scope":".", "key":"fixture", "kind":"package", "name":"fixture",
                 "src":"adapter:fixture/build"}),
        ],
    );
    write_rows(dir, "gaps", gaps);
    update_manifest(dir, |manifest| {
        manifest["scopes"][0]["adapter"] =
            json!({"name":"fixture", "version":"1.0.0", "contract":"0.9"});
        manifest["scopes"][0]["layers"] = json!({"base":"present", "syntax":"present",
            "calls":"not-requested", "build":"present"});
        manifest["counts"]["gaps"] = json!(gaps.len());
        manifest["counts"]["targets"] = json!(1);
    });
}

pub(super) fn assert_status(output: &Output, expected: i32) {
    assert_eq!(
        output.status.code(),
        Some(expected),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

pub(super) fn check(root: &Path, current: &Path, previous: Option<&Path>, code: i32) -> Value {
    check_report(root, current, previous, code, None)
}

pub(super) fn check_report(
    root: &Path,
    current: &Path,
    previous: Option<&Path>,
    code: i32,
    golden: Option<&str>,
) -> Value {
    let mut args = vec!["structure", "check", path_text(current), "--format", "json"];
    if let Some(previous) = previous {
        args.extend(["--previous", path_text(previous)]);
    }
    report_json(&gosanja(root, &args), code, golden)
}

pub(super) fn report_json(output: &Output, status: i32, golden: Option<&str>) -> Value {
    assert_status(output, status);
    if let Some(golden) = golden {
        if let Some(directory) = std::env::var_os("GOSANJA_STRUCTURE_GOLDEN_OUT") {
            let path = PathBuf::from(directory).join(golden);
            fs::File::create_new(path)
                .expect("create capture in scratch directory")
                .write_all(&output.stdout)
                .expect("capture report stdout");
        } else {
            let fixture = if golden.starts_with("check-") {
                "snapshot-structure-report"
            } else {
                "structure-report"
            };
            let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures")
                .join(fixture)
                .join("expected")
                .join(golden);
            let expected = fs::read_to_string(fixture).expect("read report golden");
            assert_eq!(
                str::from_utf8(&output.stdout).expect("UTF-8 report"),
                expected,
                "{golden}"
            );
        }
    }
    serde_json::from_slice(&output.stdout).expect("JSON result")
}

pub(super) fn evidence_fixture(root: &Path) -> PathBuf {
    fs::write(root.join("gosanja.toml"), DIRECTIONS).expect("policy");
    snapshot(
        root,
        "current",
        &[FILES[0], FILES[1], FILES[3]],
        vec![
            reference("gamma", "alpha", "gamma/lib.rs", &[1, 2, 3, 4]),
            reference("gamma", "beta", "gamma/lib.rs", &[5]),
        ],
        &[
            json!({"gap":"unattributed-references","file":"beta/lib.rs","count":12,"src":"core:reference-in-body"}),
        ],
    )
}

pub(super) fn explain(root: &Path, snapshot: &Path, subject: &str) -> Value {
    explain_report(root, snapshot, subject, None)
}

pub(super) fn explain_report(
    root: &Path,
    snapshot: &Path,
    subject: &str,
    golden: Option<&str>,
) -> Value {
    let output = gosanja(
        root,
        &[
            "structure",
            "explain",
            path_text(snapshot),
            subject,
            "--format",
            "json",
        ],
    );
    report_json(&output, 0, golden)
}
