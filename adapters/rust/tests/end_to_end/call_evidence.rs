use super::*;

// The fixture of the calls layer: the snapshot is the golden, and every case of the
// fixture's note has the relations it says, and no others.
/// A site of an evidence entry: file, one-based line and column.
type Site = (String, u64, u64);

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one list of the note's cases, each beside the reason it holds"
)]
fn the_calls_of_the_fixture_reach_the_snapshot() {
    let (case, root) = rust_calls();
    let out = case.temp.path().join("snapshot");
    ok(&index_command(&case, &root, &out)
        .arg("--without-sources")
        .output()
        .expect("gosanja runs"));
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/rust-calls/expected");
    assert_eq!(
        on_golden_host(snapshot_bytes(&out)),
        snapshot_bytes(&golden)
    );

    let entities = table(&out, "entities.jsonl");
    let relations = table(&out, "relations.jsonl");
    let compiled: Vec<&Value> = relations
        .iter()
        .filter(|r| r["src"] == "adapter:rust/calls")
        .collect();
    for r in &compiled {
        assert_eq!(r["rel"], "call");
        assert_eq!(r["mechanism"], "static", "{r}");
        assert_eq!(r["resolution"], "direct", "{r}");
    }
    let evidence = |from: &str, to: &str| -> Vec<Site> {
        compiled
            .iter()
            .filter(|r| r["from"] == format!("cargo:{from}") && r["to"] == format!("cargo:{to}"))
            .flat_map(|r| r["evidence"].as_array().expect("evidence").clone())
            .map(|e| {
                (
                    e["file"].as_str().expect("a file").to_owned(),
                    e["line"].as_u64().expect("a line") + 1,
                    e["col"].as_u64().expect("a column") + 1,
                )
            })
            .collect()
    };
    let lib = "calls-lib/src/lib.rs";
    let at = |file: &str, sites: &[(u64, u64)]| -> Vec<Site> {
        sites
            .iter()
            .map(|&(l, c)| (file.to_owned(), l, c))
            .collect()
    };
    // Each relation the note expects, with its sites (one-based, compiler columns).
    let expected: [(&str, &str, Vec<Site>); 24] = [
        (
            "calls-lib:lib/direct().",
            "calls-lib:lib/leaf().",
            at(lib, &[(17, 5)]),
        ),
        // The binary emits its own instance of the library's generic function.
        (
            "calls-app:bin/calls-app/main().",
            "calls-lib:lib/generic().",
            at("calls-app/src/main.rs", &[(14, 13)]),
        ),
        (
            "calls-lib:lib/two_types().",
            "calls-lib:lib/generic().",
            at(lib, &[(25, 6), (25, 21)]),
        ),
        (
            "calls-lib:lib/get_two().",
            "calls-lib:lib/impl#[`Wrapper<T>`]get().",
            at(lib, &[(299, 19), (299, 40)]),
        ),
        // A closure's and an async body's calls belong to the function they are written in.
        (
            "calls-lib:lib/make_adder().",
            "calls-lib:lib/leaf().",
            at(lib, &[(39, 9)]),
        ),
        (
            "calls-lib:lib/after_await().",
            "calls-lib:lib/leaf().",
            at(lib, &[(54, 5)]),
        ),
        (
            "calls-lib:lib/two_on_one_line().",
            "calls-lib:lib/leaf().",
            at(lib, &[(312, 6), (312, 14)]),
        ),
        (
            "calls-lib:lib/use_operator().",
            "calls-lib:lib/impl#[Meters][`Add<Self>`]add().",
            at(lib, &[(326, 5)]),
        ),
        (
            "calls-lib:lib/use_greet().",
            "calls-lib:lib/Greeter#greet().",
            at(lib, &[(174, 11)]),
        ),
        // One generic caller emitted twice: two instructions at one site.
        (
            "calls-lib:lib/twice().",
            "calls-lib:lib/leaf().",
            at(lib, &[(29, 5), (29, 5)]),
        ),
        (
            "calls-lib:lib/use_shared_entry().",
            "calls-lib:lib/shared_entry().",
            at(lib, &[(330, 5)]),
        ),
        // Each binary's `main` calls its own `helper`.
        (
            "calls-app:bin/calls-twin/main().",
            "calls-app:bin/calls-twin/helper().",
            at("calls-app/src/bin/twin.rs", &[(6, 13)]),
        ),
        (
            "calls-app:bin/calls-app/main().",
            "calls-app:bin/calls-app/helper().",
            at("calls-app/src/main.rs", &[(17, 13)]),
        ),
        // A function that exists only under the configured `--cfg`.
        (
            "calls-lib:lib/use_flag().",
            "calls-lib:lib/only_with_flag().",
            at(lib, &[(308, 5)]),
        ),
        (
            "calls-lib:lib/only_with_flag().",
            "calls-lib:lib/leaf().",
            at(lib, &[(304, 5)]),
        ),
        // A file mounted under two module names, and one the integration test also mounts.
        (
            "calls-lib:lib/use_mounted().",
            "calls-lib:lib/under_test/mounted().",
            at(lib, &[(295, 6)]),
        ),
        (
            "calls-lib:lib/under_test/mounted().",
            "calls-lib:lib/leaf().",
            at("calls-lib/src/mounted.rs", &[(4, 5)]),
        ),
        (
            "calls-lib:lib/use_shared().",
            "calls-lib:shared/shared/shared_call().",
            at(lib, &[(420, 5)]),
        ),
        (
            "calls-lib:shared/shared/shared_call().",
            "calls-lib:shared/shared/shared_leaf().",
            at("calls-lib/src/shared.rs", &[(8, 5)]),
        ),
        (
            "calls-lib:lib/use_blanket().",
            "calls-lib:lib/impl#[T][Tagged]tag().",
            at(lib, &[(261, 9)]),
        ),
        // Of two methods whose closures are on lines of their own, one row each.
        (
            "calls-lib:lib/impl#[Apart][First]go().",
            "calls-lib:lib/leaf().",
            at(lib, &[(512, 13)]),
        ),
        (
            "calls-lib:lib/impl#[Apart][Second]go().",
            "calls-lib:lib/leaf().",
            at(lib, &[(518, 13)]),
        ),
        // Of the two whose bodies share a line, the second's own call only.
        (
            "calls-lib:lib/impl#[Joined][Second]go().",
            "calls-lib:lib/leaf().",
            at(lib, &[(526, 69)]),
        ),
        (
            "calls-lib:lib/drops/drop_lookalike().",
            "fake-core:lib/mem/drop().",
            at("calls-lib/src/drops.rs", &[(77, 5)]),
        ),
    ];
    for (from, to, sites) in &expected {
        assert_eq!(&evidence(from, to), sites, "{from} -> {to}");
    }
    // The base reference of each `helper` call points to that binary's own helper.
    for (target, file, line) in [
        ("calls-twin", "calls-app/src/bin/twin.rs", 5),
        ("calls-app", "calls-app/src/main.rs", 16),
    ] {
        assert!(
            relations.iter().any(|r| r["rel"] == "ref"
                && r["from"] == format!("cargo:calls-app:bin/{target}/main().")
                && r["to"] == format!("cargo:calls-app:bin/{target}/helper().")
                && r["sites"][0][0] == file
                && r["sites"][0][1] == line),
            "the reference of {target}'s `main` to its `helper`"
        );
    }

    // Only after those are found: what the layer withholds.
    let ends = |key: &str| {
        compiled
            .iter()
            .any(|r| r["from"] == format!("cargo:{key}") || r["to"] == format!("cargo:{key}"))
    };
    let from = |key: &str| compiled.iter().any(|r| r["from"] == format!("cargo:{key}"));
    // A call through a trait object: no compiled relation, the syntax layer's stays.
    assert!(!from("calls-lib:lib/dyn_call()."));
    assert!(
        relations
            .iter()
            .any(|r| r["from"] == "cargo:calls-lib:lib/dyn_call()."
                && r["to"] == "cargo:calls-lib:lib/Shape#area()."
                && r["src"] == "adapter:rust/syntax")
    );
    // The returned closure, the function passed by name, and the generated method's helper.
    assert_eq!(
        evidence("calls-lib:lib/use_adder().", "calls-lib:lib/make_adder()."),
        at(lib, &[(45, 5)])
    );
    assert_eq!(
        compiled
            .iter()
            .filter(|r| r["from"] == "cargo:calls-lib:lib/use_adder().")
            .count(),
        1
    );
    assert_eq!(
        evidence("calls-lib:lib/pass_by_name().", "calls-lib:lib/leaf()."),
        []
    );
    for key in [
        "calls-lib:lib/proxy_helper().",
        "calls-lib:lib/impl#[Engine]run().",
        "calls-lib:lib/use_proxy().",
        // Both calls on the `Slot` line, and the written method of `a::Task`.
        "calls-lib:lib/use_slots().",
        "calls-lib:lib/impl#[`Slot<u8>`]run().",
        "calls-lib:lib/impl#[Local][Task]work().",
        "calls-lib:lib/use_chosen().",
        // Lines a macro template or a derived local type takes.
        "calls-lib:lib/const_run/run().",
        "calls-lib:lib/const_run/run().nested().",
        // A file with a byte order mark.
        "calls-lib:lib/bom/bom_call().",
        "calls-lib:lib/bom/bom_leaf().",
        // Written methods that share a line with a derive's type.
        "calls-lib:lib/impl#[Panel]label().",
        "calls-lib:lib/impl#[Sheet]label().",
        // Anything under an attribute macro, however named, or a `cfg_attr` holding one.
        "calls-lib:lib/kept().",
        "calls-lib:lib/impl#[Kept]kept_method().",
        "calls-lib:lib/spelled/impl#[ByTest]by_test().",
        "calls-lib:lib/impl#[ByClippy]by_clippy().",
        "calls-lib:lib/maybe_kept().",
        // Two closure-bodied methods sharing a line, and the first of the joined pair.
        "calls-lib:lib/impl#[Shared][First]go().",
        "calls-lib:lib/impl#[Shared][Second]go().",
        "calls-lib:lib/impl#[Joined][First]go().",
        // A written method and its generated copy, and the function written twice on a line.
        "calls-lib:lib/impl#[Original]work().",
        "calls-lib:lib/use_copies().",
        "calls-lib:lib/alt().",
        // Functions that exist only under `cfg(test)`, and the binary that is not built.
        "calls-lib:lib/only_in_test().",
        "calls-lib:lib/call_only_in_test().",
        "calls-app:bin/calls-extra/main().",
    ] {
        assert!(
            entities
                .iter()
                .any(|entity| entity["key"] == format!("cargo:{key}")),
            "no definition {key}"
        );
        // These are called, with rows, from `use_go` and the like; only their own calls are
        // withheld.
        let withheld = key.ends_with("use_chosen().")
            || key.ends_with("use_copies().")
            || key.contains("[Shared]")
            || key.contains("[Joined][First]");
        if withheld {
            assert!(!from(key), "a compiled relation from {key}");
        } else {
            assert!(!ends(key), "a compiled relation at {key}");
        }
    }
    // `nested_run::run` keeps exactly its own call, not the nested function's closure.
    assert_eq!(
        evidence("calls-lib:lib/nested_run/run().", "calls-lib:lib/leaf()."),
        at(lib, &[(594, 48)])
    );
    // `templated::run`: the line of the template gives nothing, the next line its call.
    assert_eq!(
        evidence("calls-lib:lib/templated/run().", "calls-lib:lib/leaf()."),
        at(lib, &[(615, 22)])
    );
    // `local_derive`: the line of the derived type gives nothing.
    assert_eq!(
        evidence("calls-lib:lib/local_derive().", "calls-lib:lib/leaf()."),
        at(lib, &[(628, 18)])
    );
    // Nothing from a binary into the library other than through an instance it emits, and
    // nothing to the function the binary only declares under the name `_Read`.
    let into_lib: Vec<&Value> = compiled
        .iter()
        .filter(|r| {
            r["from"]
                .as_str()
                .is_some_and(|f| f.starts_with("cargo:calls-app:"))
                && r["to"]
                    .as_str()
                    .is_some_and(|t| t.starts_with("cargo:calls-lib:"))
        })
        .copied()
        .collect();
    let targets: BTreeSet<&str> = into_lib
        .iter()
        .map(|r| r["to"].as_str().expect("a key"))
        .collect();
    assert_eq!(
        targets,
        BTreeSet::from([
            "cargo:calls-lib:lib/generic().",
            "cargo:calls-lib:lib/hinted()."
        ])
    );
    assert!(!compiled.iter().any(|r| {
        r["to"] == "cargo:calls-lib:lib/read_value()."
            && r["from"]
                .as_str()
                .is_some_and(|f| f.starts_with("cargo:calls-app:"))
    }));
    assert!(!compiled.iter().any(|r| {
        r["to"] == "cargo:calls-lib:lib/shared_entry()."
            && r["from"]
                .as_str()
                .is_some_and(|f| f.starts_with("cargo:calls-app:"))
    }));
    // No relation says `mono-instantiated` or `drop`.
    assert!(
        !relations
            .iter()
            .any(|r| r["resolution"] == "mono-instantiated" || r["mechanism"] == "drop")
    );
    // Every entry of the note: 77 relations, 83 entries.
    assert_eq!(compiled.len(), 77);
    assert_eq!(
        compiled
            .iter()
            .map(|r| r["evidence"].as_array().expect("evidence").len())
            .sum::<usize>(),
        83
    );
}
