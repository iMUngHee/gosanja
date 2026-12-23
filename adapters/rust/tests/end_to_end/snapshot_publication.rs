use super::*;

/// Every item the adapter describes in the fixture except the inactive one: file, name,
/// entity kind and the position of its name token (all columns here are ASCII).
const ITEMS: [(&str, &str, &str, u32, u32); 53] = [
    (APP, "flow-app", "rust:module", 0, 0),
    (APP, "marker", "rust:macro", 5, 13),
    (APP, "Shell", "rust:struct", 8, 7),
    (APP, "INNER_VALUE", "rust:constant", 13, 6),
    (APP, "outer", "rust:function", 14, 3),
    (APP, "flow", "rust:function", 16, 9),
    (APP, "nested", "rust:function", 17, 7),
    (APP, "item", "rust:macro", 18, 17),
    (APP, "main", "rust:function", 41, 3),
    (KIT, "lib", "rust:module", 0, 0),
    (KIT, "slot", "rust:macro", 2, 13),
    (KIT, "Op", "rust:struct", 5, 11),
    (KIT, "Flag", "rust:enum", 6, 9),
    (KIT, "Bits", "rust:union", 7, 10),
    (KIT, "Count", "rust:type-alias", 8, 9),
    (KIT, "LIMIT", "rust:constant", 9, 10),
    (KIT, "TOTAL", "rust:static-variable", 10, 15),
    (KIT, "Adjust", "rust:trait", 12, 10),
    (KIT, "Output", "rust:associated-type", 13, 9),
    (KIT, "START", "rust:constant", 14, 10),
    (KIT, "required", "rust:trait-method", 15, 7),
    (KIT, "apply", "rust:method", 20, 11),
    (KIT, "Output", "rust:associated-type", 24, 9),
    (KIT, "START", "rust:constant", 25, 10),
    (KIT, "required", "rust:method", 26, 7),
    (KIT, "step", "rust:function", 33, 7),
    (KIT, "make", "rust:function", 34, 7),
    (KIT, "r#type", "rust:function", 35, 20),
    (KIT, "foreign_abi", "rust:function", 36, 18),
    (KIT, "a", "rust:module", 38, 8),
    (KIT, "restricted", "rust:function", 39, 24),
    (KIT, "shared", "rust:function", 40, 18),
    (KIT, "one", "rust:macro", 48, 13),
    (KIT, "int", "rust:macro", 50, 13),
    (KIT, "ping", "rust:function", 52, 7),
    (KIT, "pong", "rust:function", 56, 3),
    (FUNCTION_ITEMS, "narrow", "rust:function", 0, 7),
    (FUNCTION_ITEMS, "LIMIT", "rust:constant", 1, 10),
    (FUNCTION_ITEMS, "adjust", "rust:function", 2, 7),
    (FUNCTION_ITEMS, "wide", "rust:function", 9, 7),
    (FUNCTION_ITEMS, "LIMIT", "rust:constant", 10, 10),
    (FUNCTION_ITEMS, "adjust", "rust:function", 11, 7),
    (FUNCTION_ITEMS, "Small", "rust:struct", 17, 11),
    (FUNCTION_ITEMS, "Large", "rust:struct", 18, 11),
    (FUNCTION_ITEMS, "size", "rust:static-method", 21, 11),
    (FUNCTION_ITEMS, "SIZE", "rust:constant", 22, 14),
    (FUNCTION_ITEMS, "size", "rust:static-method", 28, 11),
    (FUNCTION_ITEMS, "SIZE", "rust:constant", 29, 14),
    (FUNCTION_ITEMS, "tests", "rust:module", 35, 4),
    (FUNCTION_ITEMS, "narrow_limit", "rust:function", 39, 7),
    (FUNCTION_ITEMS, "EXPECTED", "rust:constant", 40, 14),
    (FUNCTION_ITEMS, "wide_limit", "rust:function", 45, 7),
    (FUNCTION_ITEMS, "EXPECTED", "rust:constant", 46, 14),
];

/// The join on a snapshot of the fixture.
fn assert_joined(snapshot: &Path) {
    let entities = table(snapshot, "entities.jsonl");
    let syntax: BTreeSet<String> = table(snapshot, "syntax.jsonl")
        .iter()
        .map(|r| r["key"].as_str().expect("a key").to_owned())
        .collect();
    let mut keys = BTreeSet::new();
    for (file, name, kind, line, col) in ITEMS {
        let entity = entities
            .iter()
            .find(|e| {
                e["def"]["file"] == file
                    && e["def"]["name"][0] == line
                    && e["def"]["name"][1] == col
            })
            .unwrap_or_else(|| panic!("no entity at {file}:{line}:{col}"));
        assert_eq!(
            (entity["name"].as_str(), entity["kind"].as_str()),
            (Some(name), Some(kind)),
            "{file}:{line}:{col}"
        );
        if (file, name) == (APP, "nested") {
            assert_eq!(
                entity["key"],
                "cargo:flow-app:bin/flow-app/flow().nested()."
            );
            assert_eq!(entity["parent"], "cargo:flow-app:bin/flow-app/flow().");
        }
        let key = entity["key"].as_str().expect("a key");
        assert!(syntax.contains(key), "no syntax row for {key}");
        assert!(keys.insert(key.to_owned()), "{key} twice");
    }

    for (owner, item) in [
        ("narrow().", "LIMIT."),
        ("narrow().", "adjust()."),
        ("wide().", "LIMIT."),
        ("wide().", "adjust()."),
        ("impl#[Small]size().", "SIZE."),
        ("impl#[Large]size().", "SIZE."),
        ("tests/narrow_limit().", "EXPECTED."),
        ("tests/wide_limit().", "EXPECTED."),
    ] {
        let parent = format!("cargo:flow-kit:lib/function_items/{owner}");
        let key = format!("{parent}{item}");
        let entity = entities
            .iter()
            .find(|entity| entity["key"] == key)
            .unwrap_or_else(|| panic!("no entity with the key {key}"));
        assert_eq!(entity["parent"], parent);
        assert!(syntax.contains(&key), "no syntax row for {key}");
    }

    let gaps = table(snapshot, "gaps.jsonl");
    let unanchored: Vec<_> = gaps.iter().filter(|g| g["gap"] == "unanchored").collect();
    assert_eq!(unanchored.len(), 1, "{unanchored:?}");
    assert_eq!(
        unanchored[0]["anchor"],
        json!({"file": KIT, "line": 46, "col": 3})
    );
    for kind in ["position-out-of-range", "skipped-file", "failed-layer"] {
        assert!(
            !gaps
                .iter()
                .any(|g| g["gap"] == kind && g["src"] == "adapter:rust/syntax"),
            "a {kind} gap for the syntax layer"
        );
    }

    assert_calls(&table(snapshot, "relations.jsonl"));
    assert_syntax_gaps(&gaps);
    // No row of the syntax layer joins anything but the listed items.
    assert_eq!(syntax, keys);
}

/// A call of a function item case: caller, callee and the evidence at its callee token.
fn item(from: &str, to: &str, [line, col, end]: [u32; 3]) -> (String, String, String) {
    let site = json!([{"file": FUNCTION_ITEMS, "line": line, "col": col, "end": [line, end]}]);
    (
        format!("cargo:flow-kit:lib/function_items/{from}"),
        to.to_owned(),
        site.to_string(),
    )
}

/// Every call relation of the fixture and the references the calls keep.
fn assert_calls(relations: &[Value]) {
    // The calls layer records `ping` calling `pong` and both calls to local `adjust` functions.
    let compiled: Vec<_> = relations
        .iter()
        .filter(|r| r["src"] == "adapter:rust/calls")
        .collect();
    assert_eq!(
        compiled,
        [
            &json!({"from": "cargo:flow-kit:lib/function_items/narrow().", "to": "cargo:flow-kit:lib/function_items/narrow().adjust().", "rel": "call", "mechanism": "static", "resolution": "direct", "evidence": [{"file": FUNCTION_ITEMS, "line": 6, "col": 4, "build": "flow-kit-lib-flow_kit"}], "src": "adapter:rust/calls"}),
            &json!({"from": "cargo:flow-kit:lib/function_items/wide().", "to": "cargo:flow-kit:lib/function_items/wide().adjust().", "rel": "call", "mechanism": "static", "resolution": "direct", "evidence": [{"file": FUNCTION_ITEMS, "line": 14, "col": 4, "build": "flow-kit-lib-flow_kit"}], "src": "adapter:rust/calls"}),
            &json!({"from": "cargo:flow-kit:lib/ping().", "to": "cargo:flow-kit:lib/pong().", "rel": "call", "mechanism": "static", "resolution": "direct", "evidence": [{"file": KIT, "line": 53, "col": 4, "build": "flow-kit-lib-flow_kit"}], "src": "adapter:rust/calls"})
        ]
    );
    let calls: Vec<_> = relations
        .iter()
        .filter(|r| r["rel"] == "call" && r["src"] == "adapter:rust/syntax")
        .collect();
    assert!(
        calls
            .iter()
            .all(|c| c["resolution"] == "declared" && c["mechanism"] == "unknown")
    );
    let has_ref = |from: &str, to: &str| {
        relations
            .iter()
            .any(|r| r["rel"] == "ref" && r["from"] == from && r["to"] == to)
    };
    let flow = "cargo:flow-app:bin/flow-app/flow().";
    let outer = "cargo:flow-app:bin/flow-app/outer().";
    // Every call the syntax layer gives the fixture, with the byte column of its callee token:
    // by path across the member crates after `/*é*/` (byte 29), by method syntax, `outer`
    // twice (in the closure and in `outer(INNER_VALUE)`, which calls no constant), `make` in
    // `make()(x)`, the constructor `Some`, `outer` in the nested function, `adjust` and `min`
    // in each of the two function item cases, and each case in the `assert_eq!` of its test.
    let found: BTreeSet<(String, String, String)> = calls
        .iter()
        .map(|c| {
            let text = |v: &Value| v.as_str().expect("a key").to_owned();
            (text(&c["from"]), text(&c["to"]), c["evidence"].to_string())
        })
        .collect();
    let evidence = |sites: &[(u32, u32, u32)]| {
        json!(
            sites
                .iter()
                .map(|(line, col, end)| json!({"file": APP, "line": line, "col": col, "end": [line, end]}))
                .collect::<Vec<_>>()
        )
        .to_string()
    };
    let call = |from: &str, to: &str, sites: &[(u32, u32, u32)]| {
        (from.to_owned(), to.to_owned(), evidence(sites))
    };
    assert_eq!(
        found,
        BTreeSet::from([
            (
                "cargo:flow-kit:lib/ping().".to_owned(),
                "cargo:flow-kit:lib/pong().".to_owned(),
                json!([{"file": KIT, "line": 53, "col": 4, "end": [53, 8]}]).to_string()
            ),
            call(flow, "cargo:core:lib/option/Option#Some#", &[(38, 4, 8)]),
            call(flow, outer, &[(28, 16, 21), (33, 4, 9)]),
            call(flow, "cargo:flow-kit:lib/impl#[Op]apply().", &[(32, 7, 12)]),
            call(flow, "cargo:flow-kit:lib/make().", &[(34, 4, 8)]),
            call(flow, "cargo:flow-kit:lib/step().", &[(31, 29, 33)]),
            call(
                "cargo:flow-app:bin/flow-app/flow().nested().",
                outer,
                &[(17, 18, 23)]
            ),
            item(
                "narrow().",
                "cargo:flow-kit:lib/function_items/narrow().adjust().",
                [6, 4, 10]
            ),
            item("narrow().", "cargo:core:lib/cmp/Ord#min().", [6, 18, 21]),
            item(
                "wide().",
                "cargo:flow-kit:lib/function_items/wide().adjust().",
                [14, 4, 10]
            ),
            item("wide().", "cargo:core:lib/cmp/Ord#min().", [14, 18, 21]),
            item(
                "tests/narrow_limit().",
                "cargo:flow-kit:lib/function_items/narrow().",
                [41, 19, 25]
            ),
            item(
                "tests/wide_limit().",
                "cargo:flow-kit:lib/function_items/wide().",
                [47, 19, 23]
            ),
        ])
    );
    // Each call keeps its reference; the constant passed to `outer` is a reference only.
    for to in [
        "cargo:flow-kit:lib/step().",
        "cargo:flow-kit:lib/impl#[Op]apply().",
        outer,
        "cargo:flow-kit:lib/make().",
        "cargo:flow-app:bin/flow-app/INNER_VALUE.",
    ] {
        assert!(has_ref(flow, to), "{to}");
    }
}

/// Every gap of the syntax layer but the unanchored one.
fn assert_syntax_gaps(gaps: &[Value]) {
    let flow = "cargo:flow-app:bin/flow-app/flow().";
    // Every gap of the syntax layer: the open calls (the outer call of `make()(x)`, `(op.f)(x)`,
    // `(self.f)(x)` in `apply`) and the opaque regions. The call of the local closure `f` names its
    // target in the outline, so it is none.
    let syntax_gaps: BTreeSet<String> = gaps
        .iter()
        .filter(|g| g["src"] == "adapter:rust/syntax" && g["gap"] != "unanchored")
        .map(Value::to_string)
        .collect();
    let gap = |kind: &str, file: &str, range: [u32; 4], key: Option<&str>| {
        let mut g = json!({"gap": kind, "file": file, "range": range});
        if let Some(key) = key {
            g["keys"] = json!([key]);
        }
        g["src"] = json!("adapter:rust/syntax");
        g.to_string()
    };
    let app_module = Some("cargo:flow-app:bin/flow-app/");
    let kit_module = Some("cargo:flow-kit:lib/");
    assert_eq!(
        syntax_gaps,
        BTreeSet::from([
            gap("open-call", APP, [34, 4, 34, 13], None),
            gap("open-call", APP, [35, 4, 35, 13], None),
            gap("open-call", KIT, [20, 41, 20, 52], None),
            gap("opaque-region", APP, [6, 0, 6, 10], app_module), // top-level invocation
            gap("opaque-region", APP, [10, 4, 10, 14], app_module), // inside the impl block
            gap("opaque-region", APP, [19, 4, 19, 12], Some(flow)), // item! in the function
            gap("opaque-region", APP, [36, 12, 36, 25], Some(flow)), // stringify!
            gap("opaque-region", APP, [37, 4, 37, 17], Some(flow)), // assert!
            gap("opaque-region", APP, [37, 26, 37, 42], Some(flow)), // type position
            gap("opaque-region", APP, [37, 55, 37, 71], Some(flow)), // pattern position
            gap("opaque-region", KIT, [3, 0, 3, 8], kit_module),
            gap(
                "opaque-region",
                FUNCTION_ITEMS,
                [41, 8, 41, 39],
                Some("cargo:flow-kit:lib/function_items/tests/narrow_limit().")
            ),
            gap(
                "opaque-region",
                FUNCTION_ITEMS,
                [47, 8, 47, 37],
                Some("cargo:flow-kit:lib/function_items/tests/wide_limit().")
            ),
            gap(
                "opaque-region",
                KIT,
                [16, 4, 16, 12],
                Some("cargo:flow-kit:lib/Adjust#")
            ),
        ])
    );
}

// The engine chooses the adapter by its marker and gives the checked-in snapshot.
#[test]
fn the_engine_finds_and_runs_the_adapter_and_gives_the_golden_snapshot() {
    let (case, root) = rust_flow();
    let out = case.temp.path().join("snapshot");
    ok(&index_command(&case, &root, &out)
        .arg("--without-sources")
        .output()
        .expect("gosanja runs"));
    ok(&case
        .command(engine())
        .arg("validate")
        .arg(&out)
        .arg("--root")
        .arg(&root)
        .output()
        .expect("gosanja runs"));
    assert_eq!(
        on_golden_host(snapshot_bytes(&out)),
        snapshot_bytes(&fixture().join("expected"))
    );
    let manifest: Value =
        serde_json::from_slice(&fs::read(out.join("manifest.json")).expect("a manifest"))
            .expect("JSON");
    let scope = &manifest["scopes"][0];
    assert_eq!(scope["adapter"]["name"], "rust");
    assert_eq!(scope["adapter"]["contract"], "0.8");
    assert_eq!(
        scope["layers"],
        json!({"base": "present", "syntax": "present", "calls": "present", "build": "present"})
    );
    let list = case
        .command(engine())
        .args(["adapter", "list"])
        .output()
        .expect("gosanja runs");
    ok(&list);
    let text = String::from_utf8_lossy(&list.stdout);
    let bin = case.bin.display();
    assert!(text.starts_with("rust "), "{text}");
    assert!(
        text.contains(&format!(
            "  requires rust-analyzer: found {bin}/rust-analyzer\n"
        )),
        "{text}"
    );
    assert!(
        text.contains(&format!("  requires cargo: found {bin}/cargo\n")),
        "{text}"
    );
}

#[test]
fn selecting_only_base_keeps_all_snapshot_files() {
    let (case, root) = rust_flow();
    let out = case.temp.path().join("snapshot");
    ok(&index_command(&case, &root, &out)
        .args(["--layers", "base", "--without-sources"])
        .output()
        .expect("gosanja runs"));
    let files = snapshot_bytes(&out);
    assert_eq!(
        files
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        [
            "entities.jsonl",
            "externals.jsonl",
            "files.jsonl",
            "gaps.jsonl",
            "manifest.json",
            "relations.jsonl",
            "syntax.jsonl",
            "targets.jsonl"
        ]
    );
    assert_eq!(
        fs::read(out.join("syntax.jsonl")).expect("syntax file"),
        Vec::<u8>::new()
    );
    let manifest: Value =
        serde_json::from_slice(&fs::read(out.join("manifest.json")).expect("a manifest"))
            .expect("JSON");
    assert_eq!(
        manifest["scopes"][0]["layers"],
        json!({"base":"present","syntax":"not-requested","calls":"not-requested","build":"not-requested"})
    );
}

#[test]
fn selecting_base_and_syntax_keeps_declared_calls_without_the_calls_layer() {
    let (case, root) = rust_flow();
    let out = case.temp.path().join("snapshot");
    ok(&index_command(&case, &root, &out)
        .args(["--layers", "base,syntax"])
        .output()
        .expect("gosanja runs"));
    let manifest: Value =
        serde_json::from_slice(&fs::read(out.join("manifest.json")).expect("a manifest"))
            .expect("JSON");
    let scope = &manifest["scopes"][0];
    assert_eq!(
        scope["layers"],
        json!({"base":"present","syntax":"present","calls":"not-requested","build":"not-requested"})
    );
    assert_eq!(scope["builds"], json!([]));

    let relations = table(&out, "relations.jsonl");
    let gaps = table(&out, "gaps.jsonl");
    for rows in [&relations, &gaps] {
        let compiled: Vec<_> = rows
            .iter()
            .filter(|r| r["src"] == "adapter:rust/calls")
            .collect();
        assert_eq!(compiled, Vec::<&Value>::new());
    }
    let syntax_call = json!({
        "from":"cargo:flow-kit:lib/ping().","to":"cargo:flow-kit:lib/pong().","rel":"call",
        "mechanism":"unknown","resolution":"declared","src":"adapter:rust/syntax",
        "evidence":[{"file":KIT,"line":53,"col":4,"end":[53,8]}]
    });
    assert!(relations.contains(&syntax_call), "{relations:?}");
    ok(&case
        .command(engine())
        .arg("validate")
        .arg(&out)
        .output()
        .expect("gosanja runs"));
}

// Every described item joins its entity, and the calls and gaps the syntax layer implies are there.
#[test]
fn the_syntax_facts_reach_the_snapshot() {
    let (case, root) = rust_flow();
    let out = case.temp.path().join("snapshot");
    ok(&index(&case, &root, &out));
    assert_joined(&out);
}

// Runs are deterministic, the adapter's output and the snapshot alike.
#[test]
fn two_runs_give_the_same_bytes() {
    let (case, root) = rust_flow();
    let mut adapter_outputs = Vec::new();
    for name in ["a", "b"] {
        let out = case.temp.path().join(name);
        fs::create_dir(&out).expect("mkdir");
        ok(&case
            .adapter()
            .arg("index")
            .arg("--root")
            .arg(&root)
            .arg("--out")
            .arg(&out)
            .output()
            .expect("the adapter runs"));
        adapter_outputs
            .push(["result.json", "syntax.jsonl"].map(|f| fs::read(out.join(f)).expect(f)));
    }
    assert_eq!(adapter_outputs[0], adapter_outputs[1]);
    let snapshots: Vec<_> = ["snap-a", "snap-b"]
        .iter()
        .map(|name| {
            let out = case.temp.path().join(name);
            ok(&index(&case, &root, &out));
            snapshot_bytes(&out)
        })
        .collect();
    assert_eq!(snapshots[0], snapshots[1]);
}
