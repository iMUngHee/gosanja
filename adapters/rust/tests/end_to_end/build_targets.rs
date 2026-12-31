use super::*;

fn targets() -> Case {
    let case = Case::new();
    fs::remove_dir_all(&case.root).expect("remove the default fixture copy");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/rust-targets");
    support::copy_tree(&fixture, &case.root);
    symlink(
        support::adapter_binary(),
        case.bin.join("gosanja-adapter-rust"),
    )
    .expect("install adapter");
    case
}

fn snapshot(case: &Case, selection: Option<&str>) -> PathBuf {
    let out = case.temp.path().join(selection.unwrap_or("default"));
    let mut command = index_command(case, &case.root, &out);
    if let Some(selection) = selection {
        command.args(["--layers", selection]);
    }
    ok(&command.output().expect("index runs"));
    ok(&case
        .command(engine())
        .arg("validate")
        .arg(&out)
        .arg("--root")
        .arg(&case.root)
        .output()
        .expect("validate runs"));
    out
}

#[test]
fn build_targets_one_row_per_cargo_target() {
    let case = targets();
    let rows = table(&snapshot(&case, Some("base,build")), "targets.jsonl");
    let keys: BTreeSet<_> = rows
        .iter()
        .map(|row| row["key"].as_str().expect("target key"))
        .collect();
    assert_eq!(
        keys,
        BTreeSet::from([
            "cargo:indep:lib:indep",
            "cargo:pm:proc-macro:pm",
            "cargo:rust-targets:bench:b",
            "cargo:rust-targets:bench:lib",
            "cargo:rust-targets:bin:feat",
            "cargo:rust-targets:bin:rust-targets",
            "cargo:rust-targets:build:build-script-build",
            "cargo:rust-targets:example:e",
            "cargo:rust-targets:example:plain",
            "cargo:rust-targets:lib:rust_targets",
            "cargo:rust-targets:test:it",
            "cargo:rust-targets:test:lib",
            "cargo:rust-targets:test:noharness",
        ])
    );
    assert_eq!(rows.len(), keys.len());
    for row in &rows {
        let test = matches!(row["kind"].as_str(), Some("test" | "bench"));
        assert_eq!(row.get("test"), test.then_some(&Value::Bool(true)), "{row}");
        if row["name"] == "feat" {
            assert_eq!(row["required_features"], json!(["x"]));
        }
    }
}

#[test]
fn build_roots_resolve_to_crate_members() {
    let case = targets();
    let out = snapshot(&case, Some("base,build"));
    let targets = table(&out, "targets.jsonl");
    let entities = table(&out, "entities.jsonl");
    for target in targets {
        let anchor = &target["root"]["anchor"];
        assert_eq!(anchor["line"], 0, "{target}");
        assert_eq!(anchor["col"], 0, "{target}");
        let entity = entities
            .iter()
            .find(|entity| entity["key"] == target["entity"])
            .expect("linked entity");
        assert_eq!(entity["def"]["file"], anchor["file"], "{entity}");
        assert_eq!(entity["symbol"], target["root"]["symbol"], "{entity}");
        if target["kind"] == "lib" && target["name"] == "rust_targets" {
            assert_eq!(target["entity"], "cargo:rust-targets:lib/");
        }
        if target["name"] == "indep" {
            assert_eq!(target["entity"], "cargo:indep:lib/");
        }
    }
    assert!(
        !table(&out, "gaps.jsonl")
            .iter()
            .any(|gap| gap["gap"] == "unresolved-root")
    );
}

#[test]
fn build_root_omitted_by_the_indexer() {
    let case = targets();
    let path = case.root.join("index.scip");
    let mut index = Index::parse_from_bytes(&fs::read(&path).unwrap()).unwrap();
    let file = index
        .documents
        .iter_mut()
        .find(|doc| doc.relative_path == "src/bin/feat.rs")
        .unwrap();
    assert!(
        file.occurrences
            .iter()
            .any(|occ| occ.symbol.ends_with(" bin/feat/"))
    );
    file.occurrences
        .retain(|occ| !occ.symbol.ends_with(" bin/feat/"));
    file.occurrences.push(Occurrence {
        symbol: "rust-analyzer cargo rust-targets 0.1.0 bin/feat/".into(),
        range: vec![0, 0, 1],
        ..Occurrence::default()
    });
    fs::write(&path, index.write_to_bytes().unwrap()).unwrap();
    let out = snapshot(&case, Some("base,build"));
    let target = table(&out, "targets.jsonl")
        .into_iter()
        .find(|row| row["name"] == "feat")
        .unwrap();
    assert!(target.get("root").is_none());
    assert!(target.get("entity").is_none());
    assert!(
        !table(&out, "gaps.jsonl")
            .iter()
            .any(|gap| gap["gap"] == "unresolved-root")
    );
}

#[test]
fn build_membership_from_dep_info() {
    let case = targets();
    let out = snapshot(&case, Some("base,build"));
    let rows = table(&out, "files.jsonl");
    let lib = "cargo:rust-targets:lib:rust_targets";
    let bin = "cargo:rust-targets:bin:rust-targets";
    let it = "cargo:rust-targets:test:it";
    for (file, membership, test) in [
        ("src/lib.rs", vec![lib], None),
        ("src/shared.rs", vec![bin, lib], None),
        ("src/a.rs", vec![lib, it], None),
        ("src/a/child.rs", vec![lib], None),
        ("src/child.rs", vec![lib], None),
        ("src/tests.rs", vec![lib], Some("cfg")),
        (
            "indep/src/only_test.rs",
            vec!["cargo:indep:lib:indep"],
            Some("cfg"),
        ),
        ("tests/it.rs", vec![it], Some("target")),
        (
            "src/bin/feat.rs",
            vec!["cargo:rust-targets:bin:feat", it],
            None,
        ),
        (
            "build.rs",
            vec!["cargo:rust-targets:build:build-script-build"],
            None,
        ),
        (
            "build_m.rs",
            vec!["cargo:rust-targets:build:build-script-build"],
            None,
        ),
        (
            "examples/support/e_t.rs",
            vec!["cargo:rust-targets:example:e"],
            Some("cfg"),
        ),
    ] {
        let row = rows
            .iter()
            .find(|row| row["path"] == file)
            .unwrap_or_else(|| panic!("missing {file}"));
        assert_eq!(row["targets"], json!(membership), "{row}");
        assert_eq!(row["test"].as_str(), test, "{row}");
    }
}

#[test]
fn build_selection_with_the_rust_adapter() {
    let case = targets();
    for (layers, build, syntax) in [
        (None, true, true),
        (Some("base"), false, false),
        (Some("base,syntax"), false, true),
        (Some("base,build"), true, false),
    ] {
        let out = snapshot(&case, layers);
        let manifest: Value =
            serde_json::from_slice(&fs::read(out.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(
            manifest["scopes"][0]["layers"]["build"],
            if build { "present" } else { "not-requested" }
        );
        assert_eq!(table(&out, "targets.jsonl").is_empty(), !build);
        let entities = table(&out, "entities.jsonl");
        let gate = entities
            .iter()
            .find(|row| row["name"] == "gated")
            .expect("gate admitted");
        let test = entities
            .iter()
            .find(|row| row["name"] == "it")
            .expect("integration test admitted");
        assert_eq!(gate["test"].as_str(), syntax.then_some("cfg"));
        assert_eq!(test["test"].as_str(), build.then_some("target"));
    }
}

#[test]
fn build_target_outside_the_root_is_not_reported() {
    use std::io::Write as _;
    let case = targets();
    fs::write(case.temp.path().join("outside.rs"), "fn main() {}").unwrap();
    let mut manifest = fs::OpenOptions::new()
        .append(true)
        .open(case.root.join("Cargo.toml"))
        .unwrap();
    writeln!(
        manifest,
        "\n[[bin]]\nname = \"outside\"\npath = \"../outside.rs\""
    )
    .unwrap();
    let out = snapshot(&case, Some("base,build"));
    let targets = table(&out, "targets.jsonl");
    assert_eq!(targets.len(), 13);
    assert!(targets.iter().all(|row| row["name"] != "outside"));
    let files = table(&out, "files.jsonl");
    assert!(files.iter().all(|row| row["path"] != "../outside.rs"));
    let lib = files
        .iter()
        .find(|row| row["path"] == "src/lib.rs")
        .unwrap();
    assert_eq!(
        lib["targets"],
        json!(["cargo:rust-targets:lib:rust_targets"])
    );
}

#[test]
fn build_check_failure() {
    use std::io::Write as _;
    for (cfg, expected) in [("", "failed"), ("#[cfg(feature = \"x\")]\n", "present")] {
        let case = targets();
        let mut source = fs::OpenOptions::new()
            .append(true)
            .open(case.root.join("src/lib.rs"))
            .unwrap();
        writeln!(
            source,
            "\n{cfg}compile_error!(\"the controlled check failure\");"
        )
        .unwrap();
        let out = snapshot(&case, Some("base,syntax,build"));
        let manifest: Value =
            serde_json::from_slice(&fs::read(out.join("manifest.json")).unwrap()).unwrap();
        let layers = &manifest["scopes"][0]["layers"];
        assert_eq!(layers["base"], "present");
        assert_eq!(layers["syntax"], "present");
        assert_eq!(layers["build"], expected);
        let files = table(&out, "files.jsonl");
        let marked = files
            .iter()
            .find(|file| file["path"] == "tests/it.rs")
            .unwrap();
        assert!(marked.get("test").is_none());
        let entities = table(&out, "entities.jsonl");
        let gated = entities
            .iter()
            .find(|entity| entity["name"] == "gated")
            .unwrap();
        assert!(gated.get("test").is_none());
        let gaps = table(&out, "gaps.jsonl");
        for code in [
            "test-rows-incomplete",
            if cfg.is_empty() {
                "check-failed"
            } else {
                "targets-incomplete"
            },
        ] {
            assert!(
                gaps.iter().any(|gap| gap["code"] == code),
                "missing {code}: {gaps:?}"
            );
        }
    }
}

#[test]
fn build_configured_compiler_is_not_used() {
    use std::os::unix::fs::PermissionsExt;
    let case = targets();
    let record = case.temp.path().join("compiler-trace");
    let config = case.root.join(".cargo");
    let wrapper = case.temp.path().join("compiler");
    fs::create_dir(&config).unwrap();
    fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$CARGO_BUILD_BUILD_DIR\" >> '{}'\nexec \"$@\"\n",
            record.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(
        config.join("config.toml"),
        format!(
            "[build]\nrustc-wrapper = {:?}\nrustc-workspace-wrapper = {:?}\n",
            wrapper.display().to_string(),
            wrapper.display().to_string()
        ),
    )
    .unwrap();
    let control = case.temp.path().join("control-build");
    ok(&case
        .command(&case.bin.join("cargo"))
        .current_dir(&case.root)
        .env("CARGO_TARGET_DIR", case.temp.path().join("control-target"))
        .env("CARGO_BUILD_BUILD_DIR", &control)
        .args(["check", "--locked", "--offline", "--lib"])
        .output()
        .unwrap());
    let trace = fs::read_to_string(&record).unwrap();
    assert!(trace.lines().any(|line| Path::new(line) == control));
    let out = snapshot(&case, Some("base,syntax,build"));
    let trace = fs::read_to_string(record).unwrap();
    assert!(
        !trace.lines().any(|line| line.contains("/work/check")),
        "{trace}"
    );
    assert!(
        table(&out, "entities.jsonl")
            .iter()
            .any(|entity| entity["name"] == "gated" && entity["test"] == "cfg")
    );
}

#[test]
fn build_root_with_unspecified_encoding_is_not_admitted() {
    use std::io::Write as _;
    let case = targets();
    let mut manifest = fs::OpenOptions::new()
        .append(true)
        .open(case.root.join("Cargo.toml"))
        .unwrap();
    writeln!(
        manifest,
        "\n[[test]]\nname = \"it\"\npath = \"tests/../tests/it.rs\""
    )
    .unwrap();
    let path = case.root.join("index.scip");
    let mut index = Index::parse_from_bytes(&fs::read(&path).unwrap()).unwrap();
    index.documents.push(Document {
        language: "rust".into(),
        relative_path: "data/text_only.rs".into(),
        position_encoding: PositionEncoding::UTF8CodeUnitOffsetFromLineStart.into(),
        ..Document::default()
    });
    fs::write(&path, index.write_to_bytes().unwrap()).unwrap();
    let out = snapshot(&case, Some("base,build"));
    let files = table(&out, "files.jsonl");
    let text = files
        .iter()
        .find(|row| row["path"] == "data/text_only.rs")
        .unwrap();
    assert_eq!(text["targets"], json!(["cargo:rust-targets:test:it"]));
    assert_eq!(text["test"], "target", "{text}");

    index
        .documents
        .iter_mut()
        .find(|doc| doc.relative_path == "tests/it.rs")
        .unwrap()
        .position_encoding = PositionEncoding::UnspecifiedPositionEncoding.into();
    fs::write(path, index.write_to_bytes().unwrap()).unwrap();
    let out = snapshot(&case, Some("base,syntax,build"));
    let files = table(&out, "files.jsonl");
    let text = files
        .iter()
        .find(|row| row["path"] == "data/text_only.rs")
        .unwrap();
    assert_eq!(text["targets"], json!(["cargo:rust-targets:test:it"]));
    assert!(text.get("test").is_none(), "{text}");
    assert!(files.iter().all(|row| row["path"] != "tests/it.rs"));
    let control = files
        .iter()
        .find(|row| row["path"] == "tests/same_name.rs")
        .unwrap();
    assert_eq!(control["test"], "target");
}

#[test]
fn build_marks_regenerated_source_withholds() {
    let case = targets();
    let source = fs::read_to_string(case.root.join("src/tests.rs")).unwrap();
    let path = case.root.join("build.rs");
    fs::write(
        path,
        format!(
            r#"#[path = "build_m.rs"] mod build_m;
fn main() {{
    build_m::f();
    let contents = if std::env::var_os("CARGO_FEATURE_X").is_some() {{ {:?} }} else {{ {:?} }};
    std::fs::write("src/tests.rs", contents).unwrap();
}}
"#,
            format!("{source}\n// regenerated under all features\n"),
            source,
        ),
    )
    .unwrap();
    let out = snapshot(&case, Some("base,syntax,build"));
    let files = table(&out, "files.jsonl");
    let rewritten = files
        .iter()
        .find(|row| row["path"] == "src/tests.rs")
        .unwrap();
    assert_eq!(
        rewritten["targets"],
        json!(["cargo:rust-targets:lib:rust_targets"])
    );
    assert!(rewritten.get("test").is_none(), "{rewritten}");
    let unchanged = files
        .iter()
        .find(|row| row["path"] == "indep/src/only_test.rs")
        .unwrap();
    assert_eq!(unchanged["test"], "cfg");
    assert!(
        table(&out, "gaps.jsonl")
            .iter()
            .any(|row| row["file"] == "src/tests.rs" && row["code"] == "test-rows-incomplete")
    );
    assert_eq!(
        fs::read_to_string(case.root.join("src/tests.rs")).unwrap(),
        source
    );
}

#[test]
fn build_root_requires_one_symbol_at_its_start() {
    let case = targets();
    let path = case.root.join("index.scip");
    let mut index = Index::parse_from_bytes(&fs::read(&path).unwrap()).unwrap();
    let file = index
        .documents
        .iter_mut()
        .find(|doc| doc.relative_path == "src/lib.rs")
        .unwrap();
    let root = file
        .occurrences
        .iter()
        .find(|occ| occ.symbol.ends_with(" lib/"))
        .unwrap()
        .clone();
    file.occurrences.push(root.clone());
    fs::write(&path, index.write_to_bytes().unwrap()).unwrap();
    let out = snapshot(&case, Some("base,build"));
    let rows = table(&out, "targets.jsonl");
    let lib = rows
        .iter()
        .find(|row| row["name"] == "rust_targets")
        .unwrap();
    assert_eq!(lib["entity"], "cargo:rust-targets:lib/");

    let file = index
        .documents
        .iter_mut()
        .find(|doc| doc.relative_path == "src/lib.rs")
        .unwrap();
    file.occurrences.push(Occurrence {
        symbol: "rust-analyzer cargo ambiguous 0.1.0 lib/".into(),
        ..root
    });
    fs::write(path, index.write_to_bytes().unwrap()).unwrap();
    let out = snapshot(&case, Some("base,syntax,build"));
    let rows = table(&out, "targets.jsonl");
    let lib = rows
        .iter()
        .find(|row| row["name"] == "rust_targets")
        .unwrap();
    assert!(lib.get("root").is_none());
}

#[test]
fn build_alias_only_document_keeps_membership() {
    let case = targets();
    symlink("tests.rs", case.root.join("src/tests_alias.rs")).unwrap();
    let path = case.root.join("index.scip");
    let mut index = Index::parse_from_bytes(&fs::read(&path).unwrap()).unwrap();
    index
        .documents
        .iter_mut()
        .find(|doc| doc.relative_path == "src/tests.rs")
        .unwrap()
        .relative_path = "src/tests_alias.rs".into();
    fs::write(path, index.write_to_bytes().unwrap()).unwrap();
    let out = snapshot(&case, Some("base,build"));
    let files = table(&out, "files.jsonl");
    let alias = files
        .iter()
        .find(|row| row["path"] == "src/tests_alias.rs")
        .unwrap();
    assert_eq!(
        alias["targets"],
        json!(["cargo:rust-targets:lib:rust_targets"])
    );
    assert!(alias.get("test").is_none());
    assert!(files.iter().all(|row| row["path"] != "src/tests.rs"));
    let unchanged = files
        .iter()
        .find(|row| row["path"] == "indep/src/only_test.rs")
        .unwrap();
    assert_eq!(unchanged["test"], "cfg");
    assert!(
        !table(&out, "gaps.jsonl")
            .iter()
            .any(|gap| gap["gap"] == "unknown-file")
    );
}

#[test]
fn build_alias_withholds_marks_on_both_document_paths() {
    let case = targets();
    symlink("tests.rs", case.root.join("src/tests_alias.rs")).unwrap();
    let path = case.root.join("index.scip");
    let mut index = Index::parse_from_bytes(&fs::read(&path).unwrap()).unwrap();
    let original = "src/tests.rs";
    let alias = "src/tests_alias.rs";
    let mut alias_doc = index
        .documents
        .iter()
        .find(|doc| doc.relative_path == original)
        .unwrap()
        .clone();
    alias_doc.relative_path = alias.into();
    index.documents.push(alias_doc);
    fs::write(path, index.write_to_bytes().unwrap()).unwrap();

    let out = snapshot(&case, Some("base,syntax,build"));
    let files = table(&out, "files.jsonl");
    let entities = table(&out, "entities.jsonl");
    let gaps = table(&out, "gaps.jsonl");
    let incomplete = |path| {
        gaps.iter()
            .any(|gap| gap["code"] == "test-rows-incomplete" && gap["file"] == path)
    };
    assert!(!incomplete("src/lib.rs"));
    for path in [original, alias] {
        assert!(incomplete(path), "{path}");
        let file = files.iter().find(|row| row["path"] == path).unwrap();
        assert_eq!(
            file["targets"],
            json!(["cargo:rust-targets:lib:rust_targets"])
        );
        assert!(file.get("test").is_none(), "{file}");
        let entity = entities
            .iter()
            .find(|row| row["def"]["file"] == path && row["name"] == "t")
            .unwrap();
        assert!(entity.get("test").is_none(), "{entity}");
    }
    let unchanged = files
        .iter()
        .find(|row| row["path"] == "indep/src/only_test.rs")
        .unwrap();
    assert_eq!(unchanged["test"], "cfg");
}

#[test]
fn build_contradiction_in_both_cfg_forms() {
    for flags in ["[\"--cfg\", \"test\"]", "[\"--cfg=test\"]"] {
        let case = targets();
        let config = case.root.join(".cargo");
        fs::create_dir(&config).unwrap();
        fs::write(
            config.join("config.toml"),
            format!("[build]\nrustflags = {flags}\n"),
        )
        .unwrap();
        let out = snapshot(&case, Some("base,syntax,build"));
        let files = table(&out, "files.jsonl");
        let tested = files
            .iter()
            .find(|row| row["path"] == "src/tests.rs")
            .unwrap();
        assert_eq!(
            tested["targets"],
            json!(["cargo:rust-targets:lib:rust_targets"])
        );
        assert!(tested.get("test").is_none());
        let entities = table(&out, "entities.jsonl");
        let gated = entities.iter().find(|row| row["name"] == "gated").unwrap();
        assert!(gated.get("test").is_none());
        assert!(
            table(&out, "gaps.jsonl")
                .iter()
                .any(|gap| gap["file"] == "src/lib.rs" && gap["code"] == "test-rows-incomplete")
        );
    }
}

#[test]
fn build_unknown_kind_reports_a_diagnostic_without_discarding_the_layer() {
    use std::os::unix::fs::PermissionsExt;
    let case = targets();
    let cargo = case.bin.join("cargo");
    let real = case.bin.join("real-cargo");
    let sed = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|path| path.join("sed"))
        .find(|path| path.is_file())
        .unwrap();
    fs::rename(&cargo, &real).unwrap();
    fs::write(
        &cargo,
        format!(
            r#"#!/bin/sh
if [ "$1" = metadata ] && [ "$2" = --locked ]; then
    '{}' "$@" | '{}' 's/"kind":\["example"\]/"kind":["future"]/g'
else
    exec '{}' "$@"
fi
"#,
            real.display(),
            sed.display(),
            real.display(),
        ),
    )
    .unwrap();
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).unwrap();
    let result = case.run(case.index().args(["--layers", "base,build"]));
    let build = &result["layers"]["build"];
    assert_eq!(build["status"], "ok", "{result}");
    assert_eq!(
        build["diagnostics"],
        json!([{"code": "target-kind-unknown"}])
    );
    let rows = table(&case.out, "build.jsonl");
    assert!(
        rows.iter()
            .any(|row| row["row"] == "target" && row["name"] == "rust_targets")
    );
    assert!(
        rows.iter()
            .all(|row| row["kind"] != "example" && row["kind"] != "future")
    );
}

#[test]
fn build_unkeyed_test_units_only_veto_from_evidence_runs() {
    use std::io::Write as _;
    for (feature_required, expected) in [(true, Some("cfg")), (false, None)] {
        let case = targets();
        fs::write(
            case.temp.path().join("outside.rs"),
            "const TEXT: &str = include_str!(\"project/src/tests.rs\");\n#[test] fn read() { assert!(!TEXT.is_empty()); }\n",
        )
        .unwrap();
        let mut manifest = fs::OpenOptions::new()
            .append(true)
            .open(case.root.join("Cargo.toml"))
            .unwrap();
        writeln!(
            manifest,
            "\n[[test]]\nname = \"outside\"\npath = \"../outside.rs\""
        )
        .unwrap();
        if feature_required {
            writeln!(manifest, "required-features = [\"x\"]").unwrap();
        }
        let out = snapshot(&case, Some("base,syntax,build"));
        let rows = table(&out, "files.jsonl");
        let t = rows
            .iter()
            .find(|row| row["path"] == "src/tests.rs")
            .unwrap();
        assert_eq!(t["targets"], json!(["cargo:rust-targets:lib:rust_targets"]));
        assert_eq!(t["test"].as_str(), expected, "{t}");
        let control = rows
            .iter()
            .find(|row| row["path"] == "indep/src/only_test.rs")
            .unwrap();
        assert_eq!(control["test"], "cfg");
        assert!(
            table(&out, "targets.jsonl")
                .iter()
                .all(|row| row["name"] != "outside")
        );
    }
}

#[test]
fn build_marks_rewritten_gate_withheld() {
    use std::io::Write as _;
    let case = targets();
    let mut macros = fs::OpenOptions::new()
        .append(true)
        .open(case.root.join("pm/src/lib.rs"))
        .unwrap();
    macros.write_all(br#"
#[proc_macro_attribute]
pub fn retype(_: TokenStream, item: TokenStream) -> TokenStream {
    use proc_macro::{Delimiter, Group, Ident, TokenTree};
    let copy = item.clone().into_iter().map(|token| match token {
        TokenTree::Ident(id) if id.to_string() == "u16" =>
            TokenTree::Ident(Ident::new("u8", id.span())),
        TokenTree::Group(body) if body.delimiter() == Delimiter::Brace => {
            // The fixture's first two tokens are the nested #[cfg(test)].
            let mut ungated = Group::new(Delimiter::Brace, body.stream().into_iter().skip(2).collect());
            ungated.set_span(body.span());
            TokenTree::Group(ungated)
        }
        other => other,
    });
    item.clone().into_iter().chain(copy).collect()
}
"#).unwrap();
    let lib = case.root.join("src/lib.rs");
    let mut source = fs::read_to_string(&lib).unwrap();
    source.push_str(
        r"
pub struct Host<T>(pub T);
#[pm::retype]
impl Host<u16> {
    #[cfg(test)]
    pub fn run(&self) {}
}
pub fn production_can_call_the_copy() {
    Host(0_u8).run();
}
",
    );
    fs::write(lib, &source).unwrap();
    let path = case.root.join("index.scip");
    let mut index = Index::parse_from_bytes(&fs::read(&path).unwrap()).unwrap();
    let file = index
        .documents
        .iter_mut()
        .find(|doc| doc.relative_path == "src/lib.rs")
        .unwrap();
    let (line, text) = source
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains("pub fn run"))
        .unwrap();
    let col = i32::try_from(text.find("run").unwrap()).unwrap();
    let line = i32::try_from(line).unwrap();
    file.occurrences.push(definition(
        "rust-analyzer cargo rust-targets 0.1.0 lib/Host#run().",
        [line, col, col + 3],
        [line, 4, i32::try_from(text.len()).unwrap()],
    ));
    fs::write(path, index.write_to_bytes().unwrap()).unwrap();

    let out = snapshot(&case, Some("base,syntax,build"));
    let manifest: Value =
        serde_json::from_slice(&fs::read(out.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["scopes"][0]["layers"]["build"], "present");
    let rows = table(&out, "entities.jsonl");
    let rewritten = rows
        .iter()
        .find(|row| row["name"] == "run" && row["def"]["file"] == "src/lib.rs")
        .unwrap();
    assert!(rewritten.get("test").is_none(), "{rewritten}");
    let unchanged = rows.iter().find(|row| row["name"] == "gated").unwrap();
    assert_eq!(unchanged["test"], "cfg");
}

#[test]
fn build_marks_tests_of_packages_without_a_library() {
    let case = targets();
    let files = [
        (
            "src/main.rs",
            "main",
            "fn main() {}\n#[cfg(test)]\nmod checks;\n",
        ),
        ("src/checks.rs", "works", "#[test]\nfn works() {}\n"),
        ("tests/it.rs", "it", "#[test]\nfn it() {}\n"),
    ];
    let mut index =
        Index::parse_from_bytes(&fs::read(case.root.join("index.scip")).unwrap()).unwrap();
    index.documents.clear();
    index.external_symbols.clear();
    fs::remove_dir_all(&case.root).unwrap();
    for (path, name, source) in files {
        let file = case.root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, source).unwrap();
        let line = source
            .lines()
            .position(|line| line.starts_with("fn "))
            .unwrap();
        let line = i32::try_from(line).unwrap();
        let end = 3 + i32::try_from(name.len()).unwrap();
        index.documents.push(Document {
            relative_path: path.into(),
            language: "rust".into(),
            position_encoding: PositionEncoding::UTF8CodeUnitOffsetFromLineStart.into(),
            occurrences: vec![definition(
                &format!("rust-analyzer cargo tool 0.1.0 {name}()."),
                [line, 3, end],
                [line, 0, end + 5],
            )],
            ..Document::default()
        });
    }
    fs::write(
        case.root.join("Cargo.toml"),
        "[package]\nname = 'tool'\nversion = '0.1.0'\nedition = '2021'\n",
    )
    .unwrap();
    fs::write(
        case.root.join("Cargo.lock"),
        "version = 4\n\n[[package]]\nname = \"tool\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(
        case.root.join("index.scip"),
        index.write_to_bytes().unwrap(),
    )
    .unwrap();

    let out = snapshot(&case, Some("base,build"));
    let marks: Vec<_> = table(&out, "files.jsonl")
        .iter()
        .map(|row| {
            let [path, test] = ["path", "test"].map(|field| row[field].as_str());
            (path.unwrap().to_owned(), test.map(str::to_owned))
        })
        .collect();
    let mark = |path: &str, test: Option<&str>| (path.to_owned(), test.map(str::to_owned));
    assert_eq!(
        marks,
        [
            mark("src/checks.rs", Some("cfg")),
            mark("src/main.rs", None),
            mark("tests/it.rs", Some("target")),
        ]
    );
    let gaps = table(&out, "gaps.jsonl");
    assert!(gaps.iter().all(|gap| gap["layer"] != "build"), "{gaps:?}");
}

#[test]
fn build_ordinary_production_run_fails() {
    use std::os::unix::fs::PermissionsExt;

    let case = targets();
    let selection = Some("base,syntax,build");
    let control = snapshot(&case, selection);
    let control_files = table(&control, "files.jsonl");
    assert!(
        control_files
            .iter()
            .any(|row| { row["path"] == "tests/it.rs" && row["test"] == "target" })
    );
    fs::rename(&control, case.temp.path().join("control")).unwrap();

    let cargo = case.bin.join("cargo");
    let real_dir = case.temp.path().join("real-tool");
    fs::create_dir(&real_dir).unwrap();
    let real_cargo = real_dir.join("cargo");
    fs::rename(&cargo, &real_cargo).unwrap();
    let record = case.temp.path().join("ordinary-failure");
    fs::write(
        &cargo,
        format!(
            r#"#!/bin/sh
if [ "$1" = check ]; then
    all=0
    for arg in "$@"; do
        case "$arg" in
            --all-targets) all=1 ;;
        esac
    done
    if [ "$all" = 0 ]; then
        printf '%s\n' intercepted > '{}'
        exit 29
    fi
fi
exec '{}' "$@"
"#,
            record.display(),
            real_cargo.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).unwrap();

    let out = snapshot(&case, selection);
    assert_eq!(fs::read_to_string(&record).unwrap(), "intercepted\n");
    let manifest: Value =
        serde_json::from_slice(&fs::read(out.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["scopes"][0]["layers"]["build"], "present");
    for table_name in ["files.jsonl", "entities.jsonl"] {
        for row in table(&out, table_name) {
            assert!(row.get("test").is_none(), "{table_name}: {row}");
        }
    }
    let with_membership = table(&out, "files.jsonl")
        .into_iter()
        .filter(|row| row.get("targets").is_some())
        .map(|row| row["path"].as_str().unwrap().to_owned())
        .collect::<BTreeSet<_>>();
    assert!(with_membership.contains("tests/it.rs"));
    let incomplete = table(&out, "gaps.jsonl")
        .into_iter()
        .filter(|row| row["layer"] == "build" && row["code"] == "targets-incomplete")
        .map(|row| row["file"].as_str().unwrap().to_owned())
        .collect::<BTreeSet<_>>();
    assert_eq!(incomplete, with_membership);
}

/// Cargo passes `-l` to a unit of a package whose build script names a library to link.
#[test]
fn build_link_library_keeps_membership_complete() {
    let case = targets();
    fs::write(
        case.root.join("build_m.rs"),
        "pub fn f() { println!(\"cargo::rustc-link-lib=m\"); }\n",
    )
    .unwrap();
    let out = snapshot(&case, Some("base,syntax,build"));
    let build_gaps: Vec<_> = table(&out, "gaps.jsonl")
        .into_iter()
        .filter(|row| row["layer"] == "build")
        .collect();
    assert!(build_gaps.is_empty(), "{build_gaps:?}");
    let files = table(&out, "files.jsonl");
    let row = |path: &str| {
        files
            .iter()
            .find(|row| row["path"] == path)
            .unwrap_or_else(|| panic!("missing {path}"))
    };
    assert_eq!(
        row("src/lib.rs")["targets"],
        json!(["cargo:rust-targets:lib:rust_targets"])
    );
    assert_eq!(row("tests/it.rs")["test"], "target");
}

fn lib_depfiles(dir: &Path, matches: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            lib_depfiles(&path, matches);
        } else if path.extension().is_some_and(|ext| ext == "d")
            && entry
                .file_name()
                .to_string_lossy()
                .starts_with("rust_targets")
        {
            let text = fs::read_to_string(path).unwrap();
            if text.contains("src/lib.rs") {
                matches.push(text);
            }
        }
    }
}

#[test]
fn build_dev_dependency_feature_unification() {
    use std::io::Write as _;

    let case = targets();
    let manifest = case.root.join("Cargo.toml");
    let original = fs::read_to_string(&manifest).unwrap();
    assert!(original.contains("[features]\nx = []\n"));
    fs::write(
        &manifest,
        original
            .replace("[features]\nx = []\n", "[features]\nx = []\nextra = []\n")
            .replace(
                "edition = \"2021\"\n",
                "edition = \"2021\"\nautobins = false\n",
            )
            + "\n[dev-dependencies]\nprobe-helper = { path = \"../probe-helper\" }\n",
    )
    .unwrap();
    let helper = case.temp.path().join("probe-helper");
    fs::create_dir_all(helper.join("src")).unwrap();
    fs::write(
        helper.join("Cargo.toml"),
        r#"[package]
name = "probe-helper"
version = "0.1.0"
edition = "2021"

[dependencies]
rust-targets = { path = "../project", features = ["extra"] }
"#,
    )
    .unwrap();
    fs::write(helper.join("src/lib.rs"), "pub fn helper() {}\n").unwrap();

    let lib = case.root.join("src/lib.rs");
    let source = fs::read_to_string(&lib).unwrap();
    let path = r#"#[path = "shared.rs"]"#;
    assert!(source.contains(path));
    fs::write(
        lib,
        source.replace(
            path,
            r#"#[cfg(not(feature = "extra"))] #[path = "shared.rs"]"#,
        ),
    )
    .unwrap();
    let mut integration = fs::OpenOptions::new()
        .append(true)
        .open(case.root.join("tests/it.rs"))
        .unwrap();
    writeln!(integration, "\n#[path = \"../src/shared.rs\"]\nmod shared;").unwrap();

    ok(&case
        .command(&case.bin.join("cargo"))
        .current_dir(&case.root)
        .args(["generate-lockfile", "--offline"])
        .output()
        .unwrap());

    let result = case.run(case.index().args(["--layers", "base,build"]));
    assert_eq!(result["layers"]["build"]["status"], "ok", "{result}");

    // The checks share their directories, and the library was compiled there both with the
    // feature the development dependency turns on and, by the last check, without it.
    let mut listed = Vec::new();
    lib_depfiles(&case.out.join("work/checks"), &mut listed);
    let with_shared = listed
        .iter()
        .filter(|depfile| depfile.contains("src/shared.rs"))
        .count();
    assert!(0 < with_shared && with_shared < listed.len(), "{listed:?}");
    for run in 0..4 {
        assert!(!case.out.join(format!("work/check-{run}")).exists());
    }

    let snapshot = snapshot(&case, Some("base,build"));
    let files = table(&snapshot, "files.jsonl");
    let shared = files
        .iter()
        .find(|file| file["path"] == "src/shared.rs")
        .unwrap();
    assert!(shared.get("test").is_none(), "{shared}");
    assert_eq!(
        shared["targets"],
        json!([
            "cargo:rust-targets:lib:rust_targets",
            "cargo:rust-targets:test:it"
        ])
    );
    assert!(
        files
            .iter()
            .any(|file| { file["path"] == "tests/it.rs" && file["test"] == "target" })
    );
}

#[test]
fn cargo_check_errors_keep_the_reason_without_verbose_commands() {
    let case = targets();
    fs::write(
        case.root.join("src/lib.rs"),
        "compile_error!(\"cannot build this library\");\n",
    )
    .unwrap();
    let output = index_command(&case, &case.root, &case.temp.path().join("snapshot"))
        .args(["--layers", "base,build"])
        .output()
        .unwrap();
    ok(&output);
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(log.contains("cannot build this library"), "{log}");
    assert!(log.contains("src/lib.rs"), "{log}");
    assert!(!log.contains("--crate-name"), "verbose compiler command");
    assert!(!log.contains("Running `"), "cargo progress");
}

#[test]
fn a_broken_test_harness_does_not_hide_other_tests() {
    for gate in ["", "#[cfg(feature = \"x\")]\n"] {
        let case = targets();
        fs::write(
            case.root.join("tests/same_name.rs"),
            format!("{gate}compile_error!(\"broken harness\");\n"),
        )
        .unwrap();
        let out = snapshot(&case, Some("base,syntax,build"));
        let files = table(&out, "files.jsonl");
        let file = |name| files.iter().find(|f| f["path"] == name).unwrap();
        assert_eq!(file("tests/it.rs")["test"], "target");
        assert_eq!(file("src/bin/feat.rs")["test"], Value::Null);
        assert_eq!(
            file("tests/same_name.rs")["targets"],
            json!(["cargo:rust-targets:test:lib"])
        );
        assert!(
            table(&out, "entities.jsonl")
                .iter()
                .any(|e| e["name"] == "gated" && e["test"] == "cfg")
        );
        assert!(
            table(&out, "gaps.jsonl")
                .iter()
                .any(|g| g["layer"] == "build" && g["code"] == "targets-not-compiled")
        );
    }
}

#[test]
fn a_failed_bench_without_a_harness_keeps_its_test_membership() {
    let case = targets();
    fs::write(case.root.join("benches/b.rs"), "fn main() { missing(); }\n").unwrap();
    let out = snapshot(&case, Some("base,syntax,build"));
    let files = table(&out, "files.jsonl");
    for path in ["tests/it.rs", "benches/b.rs"] {
        assert!(
            files
                .iter()
                .any(|f| f["path"] == path && f["test"] == "target"),
            "{path}"
        );
    }
}

#[test]
fn a_failed_example_or_binary_still_accounts_for_production_reads() {
    for file in ["examples/plain.rs", "src/main.rs"] {
        let case = targets();
        fs::write(
            case.root.join(file),
            "const _: &str = include_str!(\"../tests/it.rs\");\nfn main() { missing(); }\n",
        )
        .unwrap();
        let out = snapshot(&case, Some("base,syntax,build"));
        let files = table(&out, "files.jsonl");
        let row = |name| files.iter().find(|f| f["path"] == name).unwrap();
        assert_eq!(row("tests/same_name.rs")["test"], "target", "{file}");
        assert!(row("tests/it.rs").get("test").is_none());
        assert_eq!(row("tests/it.rs")["targets"].as_array().unwrap().len(), 2);
    }
}

fn targets_without_required_features() -> Case {
    let case = targets();
    // All targets can also be observed with default features.
    let manifest = case.root.join("Cargo.toml");
    fs::write(
        &manifest,
        fs::read_to_string(&manifest)
            .unwrap()
            .replace("required-features = [\"x\"]", ""),
    )
    .unwrap();
    case
}

#[test]
fn a_failed_all_features_build_script_reports_its_cause_and_keeps_default_marks() {
    let case = targets_without_required_features();
    fs::write(
        case.root.join("build.rs"),
        r#"fn main() {
    if std::env::var_os("CARGO_FEATURE_X").is_some() {
        panic!("missing native dependency");
    }
}"#,
    )
    .unwrap();
    let out = case.temp.path().join("snapshot");
    let output = index_command(&case, &case.root, &out)
        .args(["--layers", "base,syntax,build"])
        .output()
        .unwrap();
    ok(&output);
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(log.contains("missing native dependency"), "{log}");
    let files = table(&out, "files.jsonl");
    let row = |name| files.iter().find(|f| f["path"] == name).unwrap();
    assert_eq!(row("tests/same_name.rs")["test"], "target");
    assert!(row("src/bin/feat.rs").get("test").is_none());
    assert!(
        table(&out, "gaps.jsonl")
            .iter()
            .any(|g| g["layer"] == "build" && g["code"] == "all-features-check-failed")
    );
}

#[test]
fn a_failed_all_features_library_can_disprove_but_not_supply_a_mark() {
    use std::io::Write as _;
    let case = targets_without_required_features();
    let mut source = fs::OpenOptions::new()
        .append(true)
        .open(case.root.join("src/lib.rs"))
        .unwrap();
    writeln!(source, "\n#[cfg(feature = \"x\")] const _: &str = include_str!(\"../tests/it.rs\");\n#[cfg(feature = \"x\")] compile_error!(\"not all together\");").unwrap();
    let out = snapshot(&case, Some("base,syntax,build"));
    let files = table(&out, "files.jsonl");
    let row = |name| files.iter().find(|f| f["path"] == name).unwrap();
    assert_eq!(row("tests/same_name.rs")["test"], "target");
    assert!(row("tests/it.rs").get("test").is_none());
    assert!(
        row("tests/it.rs")["targets"]
            .as_array()
            .unwrap()
            .contains(&json!("cargo:rust-targets:lib:rust_targets"))
    );
    assert!(
        table(&out, "gaps.jsonl")
            .iter()
            .any(|g| g["layer"] == "build" && g["code"] == "all-features-check-failed")
    );
}

#[test]
fn a_later_check_reports_only_new_compiler_errors() {
    let case = targets();
    fs::write(case.root.join("tests/same_name.rs"),"compile_error!(\"first failure\");\n#[cfg(feature = \"x\")] compile_error!(\"only with x\");\n").unwrap();
    let output = index_command(&case, &case.root, &case.temp.path().join("snapshot"))
        .args(["--layers", "base,build"])
        .output()
        .unwrap();
    ok(&output);
    let log = String::from_utf8_lossy(&output.stderr);
    for text in ["error: first failure", "error: only with x"] {
        assert_eq!(log.matches(text).count(), 1, "{log}");
    }
}
