use std::{fs, process::Command};

use serde_json::{Value, json};

#[cfg(unix)]
use crate::fixture::ADDED_PATH;
use crate::fixture::{Fixture, ROUTE, digest, entry, git, write_rows};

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
