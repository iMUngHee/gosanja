mod rust_project;
mod units;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::index::scip::Published;
pub(super) use rust_project::write;

#[cfg(all(test, unix))]
use crate::project::Project;
#[cfg(test)]
use crate::{base::capture::Capture, ownership::Ownership};
#[cfg(test)]
use rust_project::selected;
#[cfg(all(test, unix))]
use rust_project::sysroot;
#[cfg(test)]
use units::{Unit, cargo_units};

/// The crate graph written for the analyser: one crate for each compiler invocation, over
/// the sources where they lie.
pub(super) struct Graph {
    /// The directory that holds the graph's file.
    pub root: PathBuf,
    /// The project's units by label, each with the files the compiler read for it, by their
    /// real paths from the project's root. The analyser's documents for a unit carry its
    /// label, and only these files are the unit's.
    pub documents: BTreeMap<String, BTreeSet<PathBuf>>,
    /// Each unit's name in the graph with the package and target its symbols are published
    /// under: one item compiled in several configurations is one symbol in the index.
    pub units: BTreeMap<String, Published>,
    /// The labels of the units of workspace members, their build scripts apart.
    pub members: BTreeSet<String>,
    /// The crate roots of the project's units, by their real paths from the project's root.
    pub roots: BTreeSet<PathBuf>,
    /// What the check that failed left out of the graph or put into it uncompiled; `None`
    /// when the check succeeded.
    pub failures: Option<Failures>,
}

/// The targets a failed check touched, each as its package, kind and name.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Failures {
    /// Did not compile; analysed from the compiler's invocation.
    pub analysed: Vec<String>,
    /// Did not compile, and the compiler left no usable account of the files it read.
    pub dropped: Vec<String>,
    /// Did not compile and are not the project's, so they are not analysed either way.
    pub outside: Vec<String>,
    /// Targets of workspace members that no compiler invocation was matched to.
    pub unmatched: Vec<String>,
    /// The root files of the targets that `dropped` and `unmatched` name.
    pub roots: BTreeSet<PathBuf>,
}

/// The entry of a unit's crate environment that carries the unit's label. A unit's name does
/// not tell it apart from the others, and the analyser takes two crates that are equal in
/// everything it reads for one; the label does both.
pub(super) const UNIT: &str = "GOSANJA_UNIT";

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use super::Project;
    use super::{Capture, Failures, Ownership, Unit, cargo_units, selected};
    use serde_json::{Value, json};
    use std::path::{Path, PathBuf};

    fn unit<'a>(
        target: &'a Value,
        package: &'a Value,
        args: &[&'a str],
        outputs: &[PathBuf],
    ) -> Unit<'a> {
        Unit {
            target,
            package,
            source: PathBuf::from("/project/mac/src/lib.rs"),
            cwd: Path::new("/project"),
            args: args.to_vec(),
            depfile: PathBuf::from("/out/mac.d"),
            outputs: outputs.to_vec(),
            vars: json!({}),
            failed: false,
        }
    }

    /// A compiler that answers `--print sysroot` with `sysroot`, which holds the standard
    /// library's sources.
    #[cfg(unix)]
    fn compiler(dir: &Path) -> (PathBuf, PathBuf) {
        use std::os::unix::fs::PermissionsExt as _;
        let sysroot = dir.join("sysroot");
        std::fs::create_dir_all(sysroot.join("lib/rustlib/src/rust/library")).unwrap();
        let program = dir.join("rustc");
        std::fs::write(
            &program,
            format!("#!/bin/sh\necho '{}'\n", sysroot.display()),
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        (program, sysroot)
    }

    #[cfg(unix)]
    #[test]
    fn the_build_must_have_used_the_compiler_cargo_named() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().canonicalize().unwrap();
        let (program, sysroot) = compiler(&dir);
        let out = dir.join("out");
        std::fs::create_dir(&out).unwrap();
        let Ok(project) = Project::new(&dir, &out) else {
            panic!("the project's environment");
        };
        let capture = Capture {
            messages: Vec::new(),
            records: vec![json!({"compiler": program})],
            failed: false,
        };

        let other = dir.join("other-rustc");
        std::fs::copy(&program, &other).unwrap();
        let refused = super::sysroot(&project, &capture, Some(&other)).unwrap_err();
        assert_eq!(
            refused.to_string(),
            "Cargo compiled with another compiler than the one it named"
        );

        // Another name for the same file is the same compiler.
        let link = dir.join("linked-rustc");
        std::os::unix::fs::symlink(&program, &link).unwrap();
        for named in [Some(link.as_path()), Some(program.as_path()), None] {
            let (found, sources) = super::sysroot(&project, &capture, named).unwrap();
            assert_eq!(found, sysroot);
            assert_eq!(sources, sysroot.join("lib/rustlib/src/rust/library"));
        }
    }

    #[test]
    fn a_proc_macro_checked_on_its_own_is_a_proc_macro_without_a_library() {
        let artifact = json!({"kind": ["proc-macro"]});
        let package = json!({});
        let checked = unit(
            &artifact,
            &package,
            &["--crate-type", "proc-macro", "--emit=dep-info,metadata"],
            &[],
        );
        assert!(checked.is_proc_macro());
        assert_eq!(checked.library().unwrap(), None);
    }

    #[test]
    fn a_linked_proc_macro_names_its_library_and_needs_one() {
        let artifact = json!({"kind": ["proc-macro"]});
        let package = json!({});
        let dir = tempfile::tempdir().unwrap();
        let dylib = dir.path().join("libmac.so");
        std::fs::write(&dylib, b"").unwrap();
        let linked = unit(
            &artifact,
            &package,
            &["--crate-type", "proc-macro", "--emit", "dep-info,link"],
            std::slice::from_ref(&dylib),
        );
        assert!(linked.is_proc_macro());
        assert_eq!(linked.library().unwrap(), Some(dylib.as_path()));
        let missing = unit(
            &artifact,
            &package,
            &["--crate-type", "proc-macro", "--emit=dep-info,link"],
            &[],
        );
        missing.library().unwrap_err();
        // A unit whose compiler failed linked nothing and is asked for nothing.
        let failed = Unit {
            failed: true,
            ..unit(
                &artifact,
                &package,
                &["--crate-type", "proc-macro", "--emit=dep-info,link"],
                &[],
            )
        };
        assert_eq!(failed.library().unwrap(), None);
    }

    #[test]
    fn units_of_a_package_are_ordered_libraries_first_and_test_harnesses_last() {
        let package = json!({});
        let library = json!({"kind": ["lib"], "name": "p"});
        let binary = json!({"kind": ["bin"], "name": "b"});
        let units = [
            unit(&library, &package, &["--test"], &[]),
            unit(&binary, &package, &[], &[]),
            unit(&library, &package, &[], &[]),
        ];
        let mut order = units.each_ref().map(Unit::priority);
        order.sort_unstable();
        assert_eq!(
            order,
            [(false, false, "p"), (false, true, "b"), (true, false, "p")]
        );
    }

    #[test]
    fn a_proc_macro_test_harness_is_no_proc_macro() {
        let artifact = json!({"kind": ["proc-macro"]});
        let package = json!({});
        let harness = unit(
            &artifact,
            &package,
            &["--test", "--emit=dep-info,link"],
            &[],
        );
        assert!(!harness.is_proc_macro());
        assert_eq!(harness.library().unwrap(), None);
    }

    /// A project of one package, `p`, with a library, and what a check of it left: invocation
    /// records and artifact messages over the out-dir `<root>/out`.
    struct Checked {
        dir: tempfile::TempDir,
        metadata: Value,
    }

    impl Checked {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let root = crate::path::canonical(dir.path()).unwrap();
            std::fs::create_dir_all(root.join("src")).unwrap();
            std::fs::create_dir_all(root.join("out")).unwrap();
            std::fs::write(root.join("src/lib.rs"), "").unwrap();
            let metadata = json!({
                "workspace_members": ["p"],
                "packages": [{
                    "id": "p", "name": "p", "version": "0.1.0", "source": null,
                    "manifest_path": root.join("Cargo.toml"),
                    "targets": [Self::target(&root)],
                }],
            });
            Self { dir, metadata }
        }

        fn target(root: &Path) -> Value {
            json!({"name": "p", "kind": ["lib"], "src_path": root.join("src/lib.rs"), "edition": "2024"})
        }

        fn root(&self) -> PathBuf {
            crate::path::canonical(self.dir.path()).unwrap()
        }

        /// The invocation with `suffix` in its file names; `exit` is what the wrapper wrote of
        /// how the compiler ended, if it wrote anything.
        fn record(&self, suffix: &str, exit: Option<Value>, more: &[&str]) -> Value {
            let root = self.root();
            let mut args = vec![
                json!("--crate-name"),
                json!("p"),
                json!("src/lib.rs"),
                json!("--out-dir"),
                json!(root.join("out")),
                json!("-C"),
                json!(format!("extra-filename=-{suffix}")),
            ];
            args.extend(more.iter().map(|arg| json!(arg)));
            let mut record = json!({
                "cwd": root, "compiler": "rustc", "args": args,
                "env": {"CARGO_MANIFEST_DIR": root},
            });
            if let Some(exit) = exit {
                record["exit"] = exit;
            }
            record
        }

        fn artifact(&self, suffix: &str) -> Value {
            let root = self.root();
            json!({
                "reason": "compiler-artifact", "package_id": "p",
                "target": Self::target(&root),
                "filenames": [root.join("out").join(format!("libp-{suffix}.rmeta"))],
            })
        }

        /// The dependency file a failed compiler left for the invocation with `suffix`.
        fn left(&self, suffix: &str, read: &str) {
            let out = self.root().join("out");
            std::fs::write(
                out.join(format!("p-{suffix}.d")),
                format!(
                    "{}: {read}\n\n{}: {read}\n\n{read}:\n",
                    out.join(format!("p-{suffix}.d")).display(),
                    out.join(format!("libp-{suffix}.rmeta")).display()
                ),
            )
            .unwrap();
        }
    }

    fn ok() -> Value {
        json!({"code": 0})
    }

    fn rejected() -> Value {
        json!({"code": 1})
    }

    fn capture(records: Vec<Value>, messages: Vec<Value>, failed: bool) -> Capture {
        Capture {
            messages,
            records,
            failed,
        }
    }

    fn fault(capture: &Capture, metadata: &Value) -> String {
        match cargo_units(capture, metadata) {
            Ok(_) => panic!("the capture was taken as sound"),
            Err(error) => error.to_string(),
        }
    }

    #[test]
    fn a_capture_that_does_not_add_up_is_a_fault_whether_or_not_the_check_failed() {
        let case = Checked::new();
        for failed in [false, true] {
            // A compiler that succeeded and no artifact of it.
            let lone = capture(vec![case.record("1", Some(ok()), &[])], Vec::new(), failed);
            assert_eq!(
                fault(&lone, &case.metadata),
                "cannot match rustc unit p-1 to one Cargo artifact"
            );
            // A wrapper that did not live to say how its compiler ended.
            let cut = capture(vec![case.record("1", None, &[])], Vec::new(), failed);
            assert_eq!(
                fault(&cut, &case.metadata),
                "no exit status was recorded for rustc unit p-1"
            );
            // A compiler something ended: it did not judge the code.
            let killed = capture(
                vec![case.record("1", Some(json!({"code": null})), &[])],
                Vec::new(),
                failed,
            );
            assert_eq!(
                fault(&killed, &case.metadata),
                "the compiler of rustc unit p-1 ended without an exit code, as after a signal"
            );
            // An artifact Cargo reported and compiled nothing for.
            let fresh = capture(Vec::new(), vec![case.artifact("1")], failed);
            assert_eq!(
                fault(&fresh, &case.metadata),
                "captured the compiler for 0 of 1 Cargo artifacts"
            );
            // Two invocations for one artifact, while another artifact has none.
            let doubled = capture(
                vec![
                    case.record("1", Some(ok()), &[]),
                    case.record("1", Some(ok()), &[]),
                ],
                vec![case.artifact("1"), case.artifact("2")],
                failed,
            );
            assert_eq!(
                fault(&doubled, &case.metadata),
                "rustc unit p-1 matches a Cargo artifact another unit took"
            );
        }
        // A compiler that failed in a check that succeeded.
        let odd = capture(
            vec![case.record("1", Some(rejected()), &[])],
            Vec::new(),
            false,
        );
        assert_eq!(
            fault(&odd, &case.metadata),
            "the compiler of rustc unit p-1 failed in a check Cargo reported as successful"
        );
        // Two failed invocations that would write one dependency file.
        let twice = capture(
            vec![
                case.record("1", Some(rejected()), &[]),
                case.record("1", Some(rejected()), &["--test"]),
            ],
            Vec::new(),
            true,
        );
        assert_eq!(
            fault(&twice, &case.metadata),
            format!(
                "two rustc units write {}",
                case.root().join("out").join("p-1.d").display()
            )
        );
    }

    #[test]
    fn a_target_that_builds_as_a_library_and_fails_as_its_harness_is_two_units() {
        let case = Checked::new();
        let capture = capture(
            vec![
                case.record("1", Some(ok()), &[]),
                case.record("2", Some(rejected()), &["--test"]),
            ],
            vec![case.artifact("1")],
            true,
        );
        // A binary of the same name is another target: the source file tells them apart.
        let mut metadata = case.metadata.clone();
        metadata["packages"][0]["targets"]
            .as_array_mut()
            .unwrap()
            .push(
                json!({"name": "p", "kind": ["bin"], "src_path": case.root().join("src/main.rs")}),
            );
        let (units, unnamed) = cargo_units(&capture, &metadata).unwrap();
        assert_eq!(unnamed, Vec::<String>::new());
        let seen: Vec<_> = units
            .iter()
            .map(|unit| (unit.failed, unit.cfg().contains("test"), unit.outputs.len()))
            .collect();
        assert_eq!(seen, [(false, false, 1), (true, true, 0)]);
        assert_eq!(units[1].described(), "p lib \"p\" as a test harness");
    }

    #[test]
    fn a_failed_invocation_no_target_accounts_for_is_named_and_is_no_unit() {
        let case = Checked::new();
        let mut record = case.record("1", Some(rejected()), &[]);
        record["args"][1] = json!("q");
        let capture = capture(vec![record], Vec::new(), true);
        let (units, unnamed) = cargo_units(&capture, &case.metadata).unwrap();
        assert!(units.is_empty());
        assert_eq!(unnamed, ["rustc unit q-1"]);
        // It is said among what could not be analysed, and the target nothing compiled too.
        let root = case.root();
        let ownership = Ownership::new(&root, &case.metadata);
        let (_, failures) = selected(&capture, &case.metadata, &ownership, &root).unwrap();
        assert_eq!(
            failures.unwrap(),
            Failures {
                dropped: vec!["rustc unit q-1".to_owned()],
                unmatched: vec!["p lib \"p\"".to_owned()],
                roots: [root.join("src/lib.rs")].into(),
                ..Failures::default()
            }
        );
    }

    #[test]
    fn a_failed_unit_is_kept_when_what_it_read_is_known_and_dropped_alone_when_not() {
        let case = Checked::new();
        let root = case.root();
        let ownership = Ownership::new(&root, &case.metadata);
        let capture = capture(
            vec![
                case.record("1", Some(ok()), &[]),
                case.record("2", Some(rejected()), &["--test"]),
            ],
            vec![case.artifact("1")],
            true,
        );
        let select = || {
            let (units, failures) = selected(&capture, &case.metadata, &ownership, &root).unwrap();
            let failed: Vec<bool> = units.iter().map(|unit| unit.failed).collect();
            (failed, failures.unwrap())
        };
        let harness = || vec!["p lib \"p\" as a test harness".to_owned()];

        // No dependency file: the compiler stopped before it wrote one.
        let (failed, failures) = select();
        assert_eq!(failed, [false]);
        assert_eq!(
            failures,
            Failures {
                dropped: harness(),
                roots: [root.join("src/lib.rs")].into(),
                ..Failures::default()
            }
        );
        // One that names a file that is not there.
        case.left("2", "src/gone.rs");
        assert_eq!(select().1.dropped, harness());
        // One that does not name the unit's own root.
        std::fs::write(root.join("src/other.rs"), "").unwrap();
        case.left("2", "src/other.rs");
        assert_eq!(select().1.dropped, harness());
        // The compiler's account of the unit.
        case.left("2", "src/lib.rs");
        let (failed, failures) = select();
        assert_eq!(failed, [false, true]);
        assert_eq!(
            failures,
            Failures {
                analysed: harness(),
                ..Failures::default()
            }
        );
    }

    #[test]
    fn a_failed_unit_that_is_not_the_projects_is_named_and_left_to_the_trimming() {
        let case = Checked::new();
        // The analysed root is another directory: the package is a dependency of it.
        let elsewhere = case.root().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        let ownership = Ownership::new(&elsewhere, &case.metadata);
        let capture = capture(
            vec![case.record("1", Some(rejected()), &[])],
            Vec::new(),
            true,
        );
        let (units, failures) = selected(&capture, &case.metadata, &ownership, &elsewhere).unwrap();
        assert_eq!(units.len(), 1);
        assert_eq!(
            failures.unwrap(),
            Failures {
                outside: vec!["p lib \"p\"".to_owned()],
                // Its package is a member by the metadata, and it was compiled.
                ..Failures::default()
            }
        );
    }

    #[test]
    fn a_unit_started_on_a_dependency_that_then_failed_is_a_fault_before_anything_is_dropped() {
        let case = Checked::new();
        let root = case.root();
        let ownership = Ownership::new(&root, &case.metadata);
        let missing = root.join("out/libgone-9.rmeta");
        let extern_arg = format!("gone={}", missing.display());
        for failed in [false, true] {
            // The consumer failed too and left no dependency file: still the fault.
            let exit = Some(if failed { rejected() } else { ok() });
            let messages = if failed {
                Vec::new()
            } else {
                vec![case.artifact("1")]
            };
            let capture = capture(
                vec![case.record("1", exit, &["--extern", &extern_arg])],
                messages,
                failed,
            );
            let Err(error) = selected(&capture, &case.metadata, &ownership, &root) else {
                panic!("a missing producer was let through");
            };
            assert_eq!(
                error.to_string(),
                format!("no rustc unit for {}", missing.display())
            );
        }
    }

    #[test]
    fn member_targets_nothing_compiled_are_listed_and_those_needing_features_are_not() {
        let case = Checked::new();
        let root = case.root();
        let mut metadata = case.metadata.clone();
        let targets = metadata["packages"][0]["targets"].as_array_mut().unwrap();
        targets.push(
            json!({"name": "waits", "kind": ["test"], "src_path": root.join("tests/waits.rs")}),
        );
        targets.push(json!({"name": "gated", "kind": ["bin"], "src_path": root.join("src/gated.rs"), "required-features": ["extra"]}));
        metadata["packages"].as_array_mut().unwrap().push(json!({
            "id": "outsider", "name": "outsider", "version": "1.0.0",
            "manifest_path": "/registry/outsider/Cargo.toml",
            "targets": [{"name": "outsider", "kind": ["lib"], "src_path": "/registry/outsider/src/lib.rs"}],
        }));
        let ownership = Ownership::new(&root, &metadata);
        case.left("1", "src/lib.rs");
        let capture = capture(
            vec![case.record("1", Some(rejected()), &[])],
            Vec::new(),
            true,
        );
        let (_, failures) = selected(&capture, &metadata, &ownership, &root).unwrap();
        assert_eq!(
            failures.unwrap(),
            Failures {
                analysed: vec!["p lib \"p\"".to_owned()],
                unmatched: vec!["p test \"waits\"".to_owned()],
                roots: [root.join("tests/waits.rs")].into(),
                ..Failures::default()
            }
        );
    }
}
