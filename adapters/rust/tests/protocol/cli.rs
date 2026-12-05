use super::*;

#[test]
fn manifest() {
    let c = Case::new();
    let o = c.adapter().arg("describe").output().unwrap();
    let r: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(validator(Schema::AdapterManifest).is_valid(&r), "{r}");
    assert_eq!(
        r,
        json!({"name":"rust","version":env!("CARGO_PKG_VERSION"),"contract":"0.8","languages":["rust"],"layers":["base","syntax","calls","build"],"position_encoding":"utf-32","markers":["Cargo.toml"],"requires":[{"tool":"rust-analyzer"},{"tool":"cargo"}]})
    );
}
#[test]
fn invalid_invocation() {
    let c = Case::new();
    let missing = c.temp.path().join("missing");
    let link = c.temp.path().join("link");
    let nested = c.root.join("empty");
    fs::create_dir(&nested).unwrap();
    symlink(&nested, &link).unwrap();
    let file = c.root.join("Cargo.toml");
    for (root, out) in [
        (&missing, &c.out),
        (&file, &c.out),
        (&c.root, &missing),
        (&c.root, &file),
        (&c.root, &c.bin),
        (&c.root, &c.root),
        (&c.root, &nested),
        (&c.root, &link),
    ] {
        let before = listing(c.temp.path());
        let o = c
            .adapter()
            .arg("index")
            .arg("--out")
            .arg(out)
            .arg("--root")
            .arg(root)
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(2));
        let invalid = if root == &c.root { out } else { root };
        assert!(String::from_utf8_lossy(&o.stderr).contains(invalid.to_str().unwrap()));
        assert_eq!(listing(c.temp.path()), before, "{root:?} -> {out:?}");
    }
}
#[test]
fn cli_options_and_order() {
    let c = Case::new();
    for (args, reverse) in [
        (["--root", "--bogus"], false),
        (["--bogus", "--out"], false),
        (["--out", "--bogus"], true),
        (["--bogus", "--root"], true),
    ] {
        let (first, second) = if reverse {
            (&c.out, &c.root)
        } else {
            (&c.root, &c.out)
        };
        let o = c
            .adapter()
            .arg("index")
            .arg(args[0])
            .arg(first)
            .arg(args[1])
            .arg(second)
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(2), "{args:?}");
    }
    assert_eq!(
        c.adapter().arg("unknown").output().unwrap().status.code(),
        Some(2)
    );
    assert_eq!(
        c.run(
            c.adapter()
                .arg("index")
                .arg("--out")
                .arg(&c.out)
                .arg("--root")
                .arg(&c.root)
        )["layers"]["base"]["status"],
        "ok"
    );
}

#[test]
fn retains_tool_stderr_outside_the_result() {
    let c = Case::new();
    c.stub("if [ \"$1\" = --version ]; then echo 'rust-analyzer test'; else echo 'test indexer error' >&2; exit 1; fi");
    let o = c.index().output().unwrap();
    assert!(o.status.success());
    let stderr = String::from_utf8(o.stderr).unwrap();
    assert!(stderr.contains("indexer-failed\ntest indexer error"));
    let bytes = fs::read_to_string(c.out.join("result.json")).unwrap();
    assert!(!bytes.contains("test indexer error"));
}
#[test]
fn unwritable_output() {
    if Command::new("id").arg("-u").output().unwrap().stdout == b"0\n" {
        eprintln!("skipping permission case as super-user");
        return;
    }
    let c = Case::new();
    fs::set_permissions(&c.out, fs::Permissions::from_mode(0o555)).unwrap();
    let o = c.index().output().unwrap();
    fs::set_permissions(&c.out, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert_ne!(o.stderr, b"");
}

#[test]
fn successful_result_bytes_match_between_output_directories() {
    let mut c = Case::new();
    c.run(&mut c.index());
    let first = fs::read(c.out.join("result.json")).unwrap();
    c.out = c.temp.path().join("second-out");
    fs::create_dir(&c.out).unwrap();
    let r = c.run(&mut c.index());
    assert_eq!(r["layers"]["syntax"]["status"], "ok");
    assert_eq!(first, fs::read(c.out.join("result.json")).unwrap());
}

#[test]
fn requested_layers_control_output_and_the_cargo_rustc_build() {
    let choices = [
        (Some("base,syntax"), true, false),
        (Some("base,calls"), false, true),
        (Some("calls,base"), false, true),
        (Some("base"), false, false),
        (Some("base,build"), false, false),
        (None, true, true),
    ];
    for (i, (list, syntax, calls)) in choices.into_iter().enumerate() {
        let c = Case::new();
        probe_with_binary(&c);
        let deep = format!(
            "fn deep() {{ {} }}",
            "if true { ".repeat(40) + &"} ".repeat(40)
        );
        fs::write(c.root.join("src/unused.rs"), deep).unwrap();
        write_index(
            &c,
            &[
                ("src/lib.rs", probe_document()),
                ("src/main.rs", vec![]),
                ("src/unused.rs", vec![]),
            ],
        );
        let log = c.temp.path().join("cargo.log");
        wrap(
            &c,
            "cargo",
            &format!(
                "{{ printf '%s\\t' \"$@\"; printf '\\n'; }} >> '{}'\nexec \"$REAL\" \"$@\"",
                log.display()
            ),
        );
        let mut command = c.adapter();
        command.arg("index");
        if i == 0 {
            command.args(["--layers", list.unwrap()]);
        }
        command.arg("--root").arg(&c.root);
        if i == 1 {
            command.args(["--layers", list.unwrap()]);
        }
        command.arg("--out").arg(&c.out);
        if i >= 2
            && let Some(selection) = list
        {
            command.args(["--layers", selection]);
        }
        let output = command.output().unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success(), "{stderr}");
        let result: Value =
            serde_json::from_slice(&fs::read(c.out.join("result.json")).unwrap()).unwrap();
        assert!(
            validator(Schema::AdapterResult).is_valid(&result),
            "{result}"
        );
        let layers = result["layers"].as_object().unwrap();
        let build = list.is_none_or(|list| list.contains("build"));
        assert_eq!(
            layers.len(),
            1 + usize::from(syntax) + usize::from(calls) + usize::from(build)
        );
        assert_eq!(layers.contains_key("build"), build);
        assert_eq!(c.out.join("build.jsonl").is_file(), build);
        assert_eq!(layers["base"]["status"], "ok", "{result}");
        assert_eq!(layers.contains_key("syntax"), syntax);
        assert_eq!(layers.contains_key("calls"), calls);
        assert_eq!(c.out.join("syntax.jsonl").is_file(), syntax);
        assert_eq!(c.out.join("calls.jsonl").is_file(), calls);
        assert_eq!(result.get("builds").is_some(), calls);
        assert_eq!(stderr.contains("outline-too-deep"), syntax, "{stderr}");
        if calls {
            assert!(!calls_rows(&c).is_empty(), "{result}");
        }
        let cargo = fs::read_to_string(log).unwrap();
        assert_eq!(
            cargo
                .lines()
                .filter(|line| line.starts_with("check\t"))
                .count(),
            if build || syntax { 4 } else { 0 }
        );
        let targets: Vec<_> = cargo
            .lines()
            .filter(|line| line.starts_with("rustc\t"))
            .map(|line| {
                let (cargo_args, _) = line.split_once("\t--\t").expect("rustc argument boundary");
                let (_, target) = cargo_args.split_once("\t-p\t").expect("package selection");
                target
            })
            .collect();
        let expected: &[&str] = if calls {
            &["probe@0.1.0\t--bin\tprobe", "probe@0.1.0\t--lib"]
        } else {
            &[]
        };
        assert_eq!(targets, expected, "{cargo}");
    }
}

#[test]
fn base_failure_reports_the_requested_optional_layers() {
    let c = Case::new();
    probe(&c, "", &[]);
    fs::remove_file(c.root.join("Cargo.lock")).unwrap();
    let result = c.run(c.index().args(["--layers", "base,calls,build"]));
    assert_eq!(
        result["layers"],
        json!({
            "base": {"status":"failed", "diagnostics":[{"code":"lockfile-missing"}]},
            "calls": {"status":"failed", "diagnostics":[{"code":"base-failed"}]},
            "build": {"status":"failed", "diagnostics":[{"code":"base-failed"}]},
        })
    );
}

#[test]
fn invalid_layer_lists_leave_the_output_empty() {
    for (list, diagnostic) in [
        ("syntax", "must include \"base\""),
        ("base,base", "duplicate layer \"base\""),
        ("base,graph", "unknown layer \"graph\""),
        ("base,", "unknown layer \"\""),
        ("base, syntax", "unknown layer \" syntax\""),
        ("", "unknown layer \"\""),
    ] {
        let c = Case::new();
        let output = c.index().args(["--layers", list]).output().unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(2), "{stderr}");
        assert!(stderr.contains(diagnostic), "{stderr}");
        assert!(fs::read_dir(&c.out).unwrap().next().is_none());
    }
}

#[test]
fn duplicate_index_options_are_rejected_before_writing() {
    let c = Case::new();
    for (option, value) in [
        ("--root", c.root.as_os_str()),
        ("--out", c.out.as_os_str()),
        ("--layers", std::ffi::OsStr::new("base")),
    ] {
        let mut command = c.index();
        if option == "--layers" {
            command.args(["--layers", "base,syntax"]);
        }
        let output = command.arg(option).arg(value).output().unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(2), "{stderr}");
        assert!(
            stderr.contains(&format!("unexpected index option {option}")),
            "{stderr}"
        );
        assert!(fs::read_dir(&c.out).unwrap().next().is_none());
    }
}

#[test]
fn only_index_accepts_index_options() {
    let c = Case::new();
    let output = c
        .adapter()
        .arg("bogus")
        .arg("--root")
        .arg(&c.root)
        .arg("--out")
        .arg(&c.out)
        .args(["--layers", "base"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(fs::read_dir(&c.out).unwrap().next().is_none());
}
