use super::support::{Fake, GO, RUST, World, strings, write_executable};

#[test]
fn adapter_takes_list_or_describe_only() {
    let world = World::new();
    world.install("rust", &Fake::default());
    let run = world.run(&["adapter".as_ref(), "show".as_ref(), "rust".as_ref()]);
    run.expect(2).says("usage:");
    assert_eq!(run.record("rust"), Vec::<String>::new());
    world
        .run(&["adapter".as_ref(), "list".as_ref(), "rust".as_ref()])
        .expect(2);
}

#[test]
fn unusable_adapters_are_reported_and_never_chosen() {
    let world = World::new();
    world.install("rust", &Fake::markers(RUST));
    let unusable: [(&str, Fake, i32); 5] = [
        ("silent", Fake::markers(RUST).mode("describe-failed"), 3),
        ("shapeless", Fake::markers(RUST).mode("invalid-manifest"), 3),
        ("chatty", Fake::markers(RUST).mode("extra-stdout"), 3),
        ("old", Fake::markers(RUST).mode("old-contract"), 2),
        (
            "misnamed",
            Fake {
                manifest_name: Some("other".into()),
                ..Fake::markers(RUST)
            },
            2,
        ),
    ];
    for (name, fake, _) in &unusable {
        world.install(name, fake);
    }
    let root = world.project("project");
    let run = world.index(&root, &world.base().join("out"));
    run.expect(0);
    assert_eq!(run.record("rust"), strings(&["describe", "index"]));
    let list = world.list();
    list.expect(0);
    for (name, _, code) in &unusable {
        let path = world.adapters().join(format!("gosanja-adapter-{name}"));
        let line = format!("{name} path={} unusable: ", path.display());
        let stdout = list.stdout();
        let reason = stdout
            .lines()
            .find_map(|l| l.strip_prefix(&line))
            .filter(|r| !r.is_empty())
            .unwrap_or_else(|| panic!("{line} with a reason in\n{stdout}"));
        // Automatic choice reports the same reason on standard error.
        run.says(&format!(
            "the adapter {name} at {} is unusable: {reason}",
            path.display()
        ));
        let out = world.base().join(format!("out-{name}"));
        world.index_with(name.as_ref(), &root, &out).expect(*code);
        assert!(!out.exists());
        world.describe(name.as_ref()).expect(*code);
    }
    let described = world.describe("rust".as_ref());
    described.expect(0);
    let manifest: serde_json::Value =
        serde_json::from_str(&described.stdout()).expect("a manifest");
    assert_eq!(
        manifest,
        serde_json::json!({
            "contract": "0.8",
            "name": "rust",
            "version": "1",
            "languages": ["rust"],
            "position_encoding": "utf-8",
            "layers": ["base", "syntax", "calls", "build"],
            "markers": ["Cargo.toml"]
        })
    );
}

#[test]
fn the_listing_shows_each_adapter_on_its_own_lines() {
    let world = World::new();
    let found = world.tools.join("tool-a");
    write_executable(&found, "#!/bin/sh\n");
    world.install(
        "rust",
        &Fake {
            version_json: Some(r#""1.2.3""#.into()),
            languages: Some(r#"["rust"]"#.into()),
            layers: Some(r#"["base","syntax","calls"]"#.into()),
            requires: Some(
                r#"[{"tool":"tool-a","version":">=1"},{"tool":"tool-b"},{"tool":"/opt/tool-c"}]"#
                    .into(),
            ),
            ..Fake::markers(r#"["Cargo.toml","rust-toolchain.toml"]"#)
        },
    );
    world.install(
        "go",
        &Fake {
            version_json: Some(r#""0.9""#.into()),
            languages: Some(r#"["go","templ"]"#.into()),
            layers: Some(r#"["base"]"#.into()),
            ..Fake::markers(GO)
        },
    );
    let run = world.list();
    run.expect(0);
    let adapters = world.adapters();
    let expected = format!(
        "go 0.9 contract=0.8 languages=go,templ layers=base markers=go.mod path={go}\n\
         rust 1.2.3 contract=0.8 languages=rust layers=base,syntax,calls markers=Cargo.toml,rust-toolchain.toml path={rust}\n\
         \x20 requires tool-a >=1: found {found}\n\
         \x20 requires tool-b: missing\n\
         \x20 requires /opt/tool-c: not checked\n",
        go = adapters.join("gosanja-adapter-go").display(),
        rust = adapters.join("gosanja-adapter-rust").display(),
        found = found.display(),
    );
    assert_eq!(run.stdout(), expected);
    println!("{}", run.stdout());
}

#[test]
fn an_empty_listing_names_the_searched_directories() {
    let world = World::new();
    let run = world.list();
    run.expect(0);
    let stdout = run.stdout();
    let mut lines = stdout.lines();
    assert_eq!(lines.next(), Some("no adapters installed"));
    let rest: Vec<_> = lines.collect();
    for dir in [world.adapters(), world.bin.clone(), world.tools.clone()] {
        assert!(
            rest.iter().any(|l| l.contains(&*dir.to_string_lossy())),
            "{} in\n{stdout}",
            dir.display()
        );
    }
}

#[test]
fn listed_values_stay_on_one_line() {
    let world = World::new();
    world.install(
        "alpha",
        &Fake {
            version_json: Some(r#""1\n2\u2028\u2029\u00853""#.into()),
            requires: Some(r#"[{"tool":"a\nb"}]"#.into()),
            ..Fake::default()
        },
    );
    world.install("beta", &Fake::default());
    let run = world.list();
    run.expect(0);
    let stdout = run.stdout();
    // `lines` splits at `\n` only; the Unicode line and paragraph separators must not appear.
    assert!(
        !stdout.contains(['\u{2028}', '\u{2029}', '\u{85}']),
        "{stdout:?}"
    );
    let lines: Vec<_> = stdout.lines().collect();
    assert_eq!(lines.len(), 3, "{stdout}");
    assert!(
        lines[0].starts_with(r"alpha 1\u{a}2\u{2028}\u{2029}\u{85}3 contract=0.8 "),
        "{stdout}"
    );
    assert_eq!(lines[1], r"  requires a\u{a}b: not checked");
    assert!(lines[2].starts_with("beta 1 contract=0.8 "), "{stdout}");
}
