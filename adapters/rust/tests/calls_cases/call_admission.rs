use super::*;

#[test]
fn direct_call_has_written_anchors_and_site() {
    let result = run(IR, SOURCE, &index());
    check(&result, 1, None);
    let row = &result.evidence[0];
    assert_eq!(
        (&*row.caller.file, row.caller.line, row.caller.col),
        (FILE, 1, Some(7))
    );
    assert_eq!(
        (&*row.callee.file, row.callee.line, row.callee.col),
        (FILE, 0, Some(7))
    );
    let site = row.site.as_ref().unwrap();
    assert_eq!((&*site.file, site.line, site.col), (FILE, 2, Some(4)));
}

#[test]
fn debug_locations_and_targets_determine_the_gap() {
    let cases = [
        (
            IR.replace("line: 3, column: 5", "line: 0, column: 5"),
            Some("no-debug-location"),
        ),
        (
            IR.replace(CALL, &CALL.replace(", !dbg !19", "")),
            Some("no-debug-location"),
        ),
        (
            IR.replace(CALL, &CALL.replace("@_RNvCsjCVZgSmFKGc_4rows4leaf", "%ptr")),
            Some("indirect-call"),
        ),
        (IR.replace(CALL, "  %_0 = call i32 %ptr()"), None),
        (IR.replace(" #0 !dbg !17 !guid", " #0 !guid"), None),
        (
            IR.replace("filename: \"src/lib.rs\"", "filename: \"outside.rs\""),
            None,
        ),
        (
            IR.replace("line: 3, column: 5", "line: 3, column: 0"),
            Some("uncorroborated"),
        ),
        (
            IR.replace(SITE, &SITE.replace("scope: !17", "scope: !8")),
            Some("uncorroborated"),
        ),
    ];
    for (ir, gap) in cases {
        check(&run(&ir, SOURCE, &index()), 0, gap);
    }
}

#[test]
fn unreadable_source_reports_parse_failed() {
    for text in [format!("\u{feff}{SOURCE}"), format!("{SOURCE} fn {{")] {
        check(&run(IR, &text, &index()), 0, Some("parse-failed"));
    }
}

#[test]
fn definition_and_reference_must_both_be_indexed() {
    for (role, gap) in [(0, "uncorroborated"), (1, "callee-not-indexed")] {
        let mut idx = index();
        idx.documents[0]
            .occurrences
            .retain(|o| !o.symbol.ends_with("leaf().") || o.symbol_roles & 1 != role);
        check(&run(IR, SOURCE, &idx), 0, Some(gap));
    }
}

/// The callee's subprogram with another name or line than the index has for it.
fn callee_entry(from: &str, to: &str) -> String {
    let entry = IR.lines().find(|s| s.starts_with("!8 = ")).unwrap();
    assert!(entry.contains(from), "{entry}");
    IR.replace(entry, &entry.replace(from, to))
}

#[test]
fn a_callee_the_index_does_not_define_has_a_code_of_its_own() {
    for (from, to, gap) in [
        (
            "name: \"leaf\"",
            "name: \"{closure#0}\"",
            "callee-not-indexed",
        ),
        // The index has the function; only its line cannot be matched, as when `fn` and the
        // name are on two lines.
        ("line: 1,", "line: 2,", "uncorroborated"),
        ("line: 1,", "line: 0,", "uncorroborated"),
    ] {
        check(
            &run(&callee_entry(from, to), SOURCE, &index()),
            0,
            Some(gap),
        );
    }
    // Two definitions at one line and name are in the index; which one is called is unknown.
    let mut idx = index();
    let occurrences = &mut idx.documents[0].occurrences;
    let mut second = occurrences
        .iter()
        .find(|o| o.symbol.ends_with("leaf().") && o.symbol_roles & 1 != 0)
        .unwrap()
        .clone();
    second.symbol = second.symbol.replace("leaf().", "inner/leaf().");
    occurrences.push(second);
    check(&run(IR, SOURCE, &idx), 0, Some("uncorroborated"));
    // The index writes a raw identifier with its prefix and the compiler without.
    let mut idx = index();
    let document = &mut idx.documents[0];
    let raw = |symbol: &mut String| *symbol = symbol.replace("leaf().", "`r#leaf`().");
    document
        .occurrences
        .iter_mut()
        .for_each(|o| raw(&mut o.symbol));
    document.symbols.iter_mut().for_each(|s| raw(&mut s.symbol));
    check(&run(IR, SOURCE, &idx), 0, Some("uncorroborated"));
}

#[test]
fn one_file_carries_each_code_of_its_calls_once() {
    let start = IR.find("define i32").unwrap();
    let end = IR[start..].find("\n}").unwrap() + start + 2;
    let declared = IR.replace(
        &IR[start..end],
        "declare i32 @_RNvCsjCVZgSmFKGc_4rows4leaf()",
    );
    let unproved = IR.replace("line: 3, column: 5", "line: 3, column: 0");
    let closure = callee_entry("name: \"leaf\"", "name: \"{closure#0}\"");
    let units = [&closure, &unproved, &declared, &closure];
    let result = run_units(&units.map(String::as_str), SOURCE, &index());
    assert_eq!(result.evidence, []);
    let codes: Vec<_> = result.skipped.iter().map(|s| &*s.code).collect();
    assert_eq!(
        codes,
        ["callee-not-indexed", "callee-unresolved", "uncorroborated"]
    );
}

#[test]
fn root_records_require_matching_bytes_and_carriable_paths() {
    let dir = tempdir().unwrap();
    let root = plain_path(dir.path().canonicalize().unwrap());
    let mut files = RootFiles::new(&root);
    let base = File {
        directory: root.display().to_string(),
        filename: String::new(),
        md5: Some(checksum(b"text")),
    };
    fs::create_dir(root.join("@")).unwrap();
    for name in ["@/file.rs", "a:b.rs", "extensionless"] {
        // On Windows `a:` is a drive, and no file name holds `:`.
        if cfg!(windows) && name.contains(':') {
            continue;
        }
        fs::write(root.join(name), b"text").unwrap();
        let f = File {
            filename: name.into(),
            ..base.clone()
        };
        assert_eq!(files.get(&f).unwrap().path, name);
        assert!(
            files
                .get(&File {
                    md5: None,
                    ..f.clone()
                })
                .is_none()
        );
        assert!(
            files
                .get(&File {
                    md5: Some("0".repeat(32)),
                    ..f.clone()
                })
                .is_none()
        );
        assert!(
            files
                .get(&File {
                    directory: "relative".into(),
                    ..f
                })
                .is_none()
        );
    }
    for name in [
        "<unknown>",
        "missing",
        "a:b.rs/@/hash",
        r"C:\src\lib.rs",
        r"back\slash",
    ] {
        if name.contains('\\') && cfg!(unix) {
            fs::write(root.join(name), b"text").unwrap();
        }
        assert!(
            files
                .get(&File {
                    filename: name.into(),
                    ..base.clone()
                })
                .is_none()
        );
    }
    #[cfg(unix)]
    {
        let outside = tempdir().unwrap();
        let path = outside.path().join("real");
        fs::write(&path, b"text").unwrap();
        std::os::unix::fs::symlink(path, root.join("link")).unwrap();
        assert!(
            files
                .get(&File {
                    filename: "link".into(),
                    ..base
                })
                .is_none()
        );
    }
}

#[test]
fn only_declarations_in_member_paths_get_a_gap() {
    let start = IR.find("define i32").unwrap();
    let end = IR[start..].find("\n}").unwrap() + start + 2;
    for (target, member) in [
        ("_RNvCsjCVZgSmFKGc_4rows4leaf", true),
        ("_RNvMC4rowsNtB2_1T4leaf", true),
        (
            "_RNvXCsjCVZgSmFKGc_4rowsINtCsjhmpXLHu1Ea_7outside4WrapIBm_hEENtB2_5Local4work",
            true,
        ),
        (
            "_RNvXs0_CsjCVZgSmFKGc_4rowsRNtB5_4ItemNtCsjhmpXLHu1Ea_7outside8External4work",
            true,
        ),
        ("_RNvXs1_CsjCVZgSmFKGc_4rowsmNtB5_5Local4work", true),
        (
            "_RNvXs_CsjCVZgSmFKGc_4rowsNtB4_4ItemNtCsjhmpXLHu1Ea_7outside8External4work",
            true,
        ),
        (
            "_RNvXs2_CsjCVZgSmFKGc_4rowsQINtCsjhmpXLHu1Ea_7outside4WraptENtB5_5Local4work",
            true,
        ),
        ("_RNvXs5_CsjCVZgSmFKGc_4rowsFEmNtB5_5Local4work", true),
        // The receiver's generic argument is a type local to a different trait impl.
        (
            "_RNvXNvXCsjCVZgSmFKGc_4rowsNtB5_4ItemNtCsjhmpXLHu1Ea_7outside8External4workINtBA_4WrapNtB2_6NestedENtB5_5Local2go",
            true,
        ),
        ("_RNvC5other4leaf", false),
        ("_RINvC5other4leafNtC4rows1TE", false),
        ("_RNvXC4rowsmINtC5other4FromNtB2_1TE4from", false),
        ("_ZN4rows4leafE", false),
        ("_Read", false),
    ] {
        let ir = IR
            .replace(&IR[start..end], &format!("declare i32 @{target}()"))
            .replace(CALL, &CALL.replace("_RNvCsjCVZgSmFKGc_4rows4leaf", target));
        check(
            &run(&ir, SOURCE, &index()),
            0,
            member.then_some("callee-unresolved"),
        );
    }
}

#[test]
fn different_documents_and_parse_error_precedence() {
    for (site, callee, expected) in [
        (SOURCE, SOURCE, None),
        (SOURCE, "\u{feff}", Some("callee.rs")),
        ("\u{feff}", "\u{feff}", Some(FILE)),
    ] {
        let dir = tempdir().unwrap();
        let root = plain_path(dir.path().canonicalize().unwrap());
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join(FILE), site).unwrap();
        fs::write(root.join("callee.rs"), callee).unwrap();
        let mut idx = index();
        let mut other = idx.documents[0].clone();
        other.relative_path = "callee.rs".into();
        idx.documents.push(other);
        let entry = IR.lines().find(|s| s.starts_with("!8 = ")).unwrap();
        let ir=format!("{}\n!21 = !DIFile(filename: \"callee.rs\", directory: \"@ROOT@\", checksumkind: CSK_MD5, checksum: \"{}\")\n",
            IR.replace(entry,&entry.replace("file: !9","file: !21")).replace("34cb2f2a1489a93bacc40e216e394fb0",&checksum(site.as_bytes())),checksum(callee.as_bytes())).replace("@ROOT@",&in_ir(&root));
        let m = Module::read(&ir).unwrap();
        let result = rows(
            &[(&m, "z"), (&m, "a"), (&m, "a")],
            &idx,
            &mut RootFiles::new(&root),
            &BTreeSet::new(),
        );
        if let Some(file) = expected {
            assert_eq!(result.evidence.len(), 0);
            assert_eq!(result.skipped.len(), 1);
            assert_eq!(
                (&*result.skipped[0].file, &*result.skipped[0].code),
                (file, "parse-failed")
            );
        } else {
            check(&result, 3, None);
            assert_eq!(
                result
                    .evidence
                    .iter()
                    .map(|e| e.build.as_str())
                    .collect::<Vec<_>>(),
                ["a", "a", "z"]
            );
            assert!(
                result
                    .evidence
                    .iter()
                    .all(|e| e.caller.file == FILE && e.callee.file == "callee.rs")
            );
        }
    }
}

#[test]
fn admission_of_the_site_and_callee_is_independent() {
    for prefix in ["!8 =", "!17 ="] {
        let sp = IR.lines().find(|s| s.starts_with(prefix)).unwrap();
        let ir = IR.replace(sp, &sp.replace("file: !9", "file: !21"))
            + "\n!21 = !DIFile(filename: \"absent.rs\", directory: \"@ROOT@\", checksumkind: CSK_MD5, checksum: \"34cb2f2a1489a93bacc40e216e394fb0\")\n";
        check(&run(&ir, SOURCE, &index()), 0, None);
    }
}

#[test]
fn a_file_of_a_package_that_stands_in_for_a_registry_package_is_not_a_root_file() {
    let dir = tempdir().unwrap();
    let root = plain_path(dir.path().canonicalize().unwrap());
    for package in ["app", "vendor/copy"] {
        fs::create_dir_all(root.join(package).join("src")).unwrap();
        fs::write(root.join(package).join("src/lib.rs"), b"source").unwrap();
    }
    let registry = "registry+https://github.com/rust-lang/crates.io-index";
    let metadata = json!({
        "packages": [
            {"id": "app", "source": null, "manifest_path": root.join("app/Cargo.toml"),
             "dependencies": [{"name": "copy", "source": registry, "path": null}]},
            {"id": "copy", "source": null, "manifest_path": root.join("vendor/copy/Cargo.toml"),
             "dependencies": []},
        ],
        "workspace_members": ["app"],
        "resolve": {"nodes": [{"id": "app", "deps": [{"pkg": "copy"}]}]},
    });
    let file = |package: &str| File {
        directory: root.join(package).to_str().unwrap().to_owned(),
        filename: "src/lib.rs".into(),
        md5: Some(checksum(b"source")),
    };
    let mut files = RootFiles::owned(Ownership::new(&root, &metadata));
    assert_eq!(files.get(&file("app")).unwrap().path, "app/src/lib.rs");
    assert!(files.get(&file("vendor/copy")).is_none());
    assert!(RootFiles::new(&root).get(&file("vendor/copy")).is_some());
}
