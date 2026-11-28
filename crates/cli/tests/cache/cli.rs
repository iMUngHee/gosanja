// The cache a user names with `--cache`, and the adapter's environment without one.

/// `gosanja index` with the fake adapter, `extra` added to its arguments.
fn cache_cli(mode: &str, root: &Path, out: &Path, cache: &Path, extra: &[&Path]) -> Output {
    let mut cmd = binary();
    cmd.args(["index", "--adapter"])
        .arg(fixture().join("fake-adapter/adapter.sh"))
        .arg("--root")
        .arg(root)
        .arg("--out")
        .arg(out);
    for named in extra {
        cmd.arg("--cache").arg(named);
    }
    configure(&mut cmd, mode, cache);
    cmd.output().unwrap()
}

/// What the fake adapter saw in `GOSANJA_CACHE_DIR`, `<unset>` when it was not set.
fn cache_seen(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr)
        .lines()
        .find_map(|line| line.strip_prefix("GOSANJA_CACHE_DIR="))
        .expect("the adapter ran")
        .to_owned()
}

#[test]
fn a_cache_in_the_hosts_environment_does_not_reach_the_adapter() {
    let temp = tempdir().unwrap();
    let base = temp.path().canonicalize().unwrap();
    let host = base.join("host-cache");
    let mut cmd = binary();
    cmd.args(["index", "--adapter"])
        .arg(fixture().join("fake-adapter/adapter.sh"))
        .arg("--root")
        .arg(fixture().join("rust-basic"))
        .arg("--out")
        .arg(base.join("snapshot"));
    Command::env(&mut cmd, "GOSANJA_CACHE_DIR", &host);
    configure(&mut cmd, "show-cache-env", &base.join("cache"));
    let run = cmd.output().unwrap();
    check(&run, 0);
    assert_eq!(cache_seen(&run), "<unset>");
    assert!(!host.exists());
}

#[test]
fn a_named_cache_reaches_the_adapter_as_a_directory_of_its_own() {
    let temp = tempdir().unwrap();
    let base = temp.path().canonicalize().unwrap();
    let caches = base.join("caches");
    let link = base.join("link");
    fs::create_dir(&caches).unwrap();
    std::os::unix::fs::symlink(&caches, &link).unwrap();
    let run = cache_cli(
        "show-cache-env",
        &fixture().join("rust-basic"),
        &base.join("snapshot"),
        &base.join("cache"),
        &[&link.join("named")],
    );
    check(&run, 0);
    let named = caches.join("named/fake");
    assert_eq!(cache_seen(&run), named.to_str().unwrap());
    assert!(named.is_dir());
}

#[test]
fn a_cache_inside_the_root_or_the_output_is_refused_before_anything_is_written() {
    let temp = tempdir().unwrap();
    let base = temp.path().canonicalize().unwrap();
    let root = base.join("project");
    for path in ["Cargo.toml", "src/views.rs", "src/lib.rs", "index.scip"] {
        let to = root.join(path);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(fixture().join("rust-basic").join(path), to).unwrap();
    }
    fs::create_dir(root.join("cache")).unwrap();
    let out = base.join("snapshot");
    let empty = base.join("empty");
    fs::create_dir(&empty).unwrap();
    // The cache itself lies elsewhere; the adapter's directory in it is a link into the
    // output.
    let linked = base.join("linked");
    fs::create_dir(&linked).unwrap();
    std::os::unix::fs::symlink(&empty, linked.join("fake")).unwrap();
    let user_cache = base.join("user-cache");
    for (cache, out, place) in [
        (root.join("cache"), &out, "root"),
        (root.join("missing/cache"), &out, "root"),
        (empty.join("cache"), &empty, "output"),
        (out.join("missing/cache"), &out, "output"),
        (linked.clone(), &empty, "output"),
    ] {
        let before = (listing(&root), listing(&empty));
        let run = cache_cli("show-cache-env", &root, out, &user_cache, &[&cache]);
        check(&run, 2);
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(
            stderr.contains(&format!("lies in the {place}")),
            "{}: {stderr}",
            cache.display()
        );
        assert!(!stderr.contains("unknown option"), "{stderr}");
        assert!(!stderr.contains("GOSANJA_CACHE_DIR="), "{stderr}");
        assert_eq!(
            (listing(&root), listing(&empty)),
            before,
            "{}",
            cache.display()
        );
        assert!(!out.exists() || out == &empty, "{}", cache.display());
    }
}

#[test]
fn a_cache_cannot_be_combined_with_a_scip_file() {
    let temp = tempdir().unwrap();
    let root = fixture().join("rust-basic");
    let out = temp.path().join("snapshot");
    let cache = temp.path().join("cache");
    let run = binary()
        .arg("index")
        .arg("--scip")
        .arg(root.join("index.scip"))
        .arg("--root")
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .arg("--cache")
        .arg(&cache)
        .output()
        .unwrap();
    check(&run, 2);
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        stderr.contains("cannot be combined with --scip"),
        "{stderr}"
    );
    assert!(!stderr.contains("unknown option"), "{stderr}");
    assert!(!out.exists() && !cache.exists());
}
