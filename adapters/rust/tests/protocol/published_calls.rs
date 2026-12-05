use super::*;

/// Runs the engine on the case's root with the adapter on its `PATH` and the adapter cache
/// under `cache`, writing the snapshot to `out`.
fn engine_run(c: &Case, cache: &std::path::Path, out: &std::path::Path) -> std::process::Output {
    let link = c.bin.join("gosanja-adapter-rust");
    if !link.exists() {
        symlink(support::adapter_binary(), link).unwrap();
    }
    let mut command = c.command(support::engine());
    // The variable the engine reads its user cache directory from on this host.
    if cfg!(target_os = "macos") {
        command.env("HOME", cache);
    } else {
        command.env("XDG_CACHE_HOME", cache);
    }
    command
        .arg("index")
        .arg("--root")
        .arg(&c.root)
        .arg("--out")
        .arg(out)
        .output()
        .unwrap()
}

fn snapshot_rows(out: &std::path::Path, file: &str) -> Vec<Value> {
    fs::read_to_string(out.join(file))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn calls_state(out: &std::path::Path) -> Value {
    let manifest: Value =
        serde_json::from_slice(&fs::read(out.join("manifest.json")).unwrap()).unwrap();
    manifest["scopes"][0]["layers"]["calls"].clone()
}

fn has_failed_calls_gap(out: &std::path::Path) -> bool {
    snapshot_rows(out, "gaps.jsonl")
        .iter()
        .any(|g| g["gap"] == "failed-layer" && g["layer"] == "calls")
}

fn calls_relations(out: &std::path::Path) -> Vec<Value> {
    snapshot_rows(out, "relations.jsonl")
        .into_iter()
        .filter(|r| r["src"] == "adapter:rust/calls")
        .collect()
}

#[test]
fn a_failed_calls_layer_reaches_the_snapshot_beside_the_syntax_facts() {
    let c = Case::new();
    probe(
        &c,
        "",
        &[(
            ".cargo/config.toml",
            "[build]\nrustflags = [\"-C\", \"opt-level=3\"]\n",
        )],
    );
    let out = c.temp.path().join("snapshot");
    let o = engine_run(&c, &c.temp.path().join("cache"), &out);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(calls_state(&out), "failed");
    assert!(has_failed_calls_gap(&out));
    assert_ne!(snapshot_rows(&out, "syntax.jsonl"), [] as [Value; 0]);
}

#[test]
fn a_comma_in_the_cache_path_and_not_in_the_destination_decides() {
    // The adapter writes into the engine's cache: a comma there disables the layer.
    let c = Case::new();
    probe(&c, "", &[]);
    let out = c.temp.path().join("snapshot");
    let o = engine_run(&c, &c.temp.path().join("ca,che"), &out);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(calls_state(&out), "failed");
    assert!(has_failed_calls_gap(&out));
    assert_ne!(snapshot_rows(&out, "syntax.jsonl"), [] as [Value; 0]);
    // A comma in the snapshot's destination only: every layer succeeds.
    let c = Case::new();
    probe(&c, "", &[]);
    let out = c.temp.path().join("snap,shot");
    let o = engine_run(&c, &c.temp.path().join("cache"), &out);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(calls_state(&out), "present");
    assert_eq!(calls_relations(&out).len(), 1);
}

#[test]
fn a_file_with_a_backslash_in_its_name_is_left_out() {
    let c = Case::new();
    probe(
        &c,
        "",
        &[(
            "src/odd\\name.rs",
            "pub fn through(f: fn() -> u32) -> u32 {\n    f()\n}\n",
        )],
    );
    fs::write(
        c.root.join("src/lib.rs"),
        format!("{PROBE_LIB}\n#[path = \"odd\\\\name.rs\"]\npub mod odd;\n"),
    )
    .unwrap();
    let (r, _) = calls_run(&c);
    assert_eq!(r["layers"]["calls"], json!({"status": "ok"}), "{r}");
    assert_eq!(row_files(&c), ["src/lib.rs"]);
    let out = c.temp.path().join("snapshot");
    let o = engine_run(&c, &c.temp.path().join("cache"), &out);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(calls_relations(&out).len(), 1);
}
