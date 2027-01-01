use gosanja_schema::bundle::{
    Archive, END_LEN, GRAPH_NAMES, NO_CYCLES_STRUCTURE_DESCRIPTOR, STRUCTURE_DESCRIPTOR,
    STRUCTURE_NAME, STRUCTURE_POLICY_NAME, STRUCTURE_REPORT_NAME, read_end,
};
use gosanja_viewer_model::structure::summary::{
    PermissionScope, PolicyAttachment, PolicyAvailability, PolicyGrouping, PolicyReferenceSite,
    PolicyRelation, PolicyReportError, PolicyRuleKind, PolicyScope, PolicyTargetPlacement,
    ReferenceBasis, ReferenceFilter, ReportedSnapshot, ReportedSnapshotBuilder, Scope,
    UndeclaredDirections, ViolationKind,
};
use gosanja_viewer_model::{Limits, PageRequest, Table};

const BUNDLE: &[u8] = include_bytes!("../../../fixtures/snapshot-structure-report/example.gj");

fn archive() -> Archive {
    let end = BUNDLE.len() - END_LEN as usize;
    let directory = read_end(BUNDLE.len() as u64, &BUNDLE[end..]).unwrap();
    let start = directory.offset as usize;
    directory.read(&BUNDLE[start..end]).unwrap()
}

fn member(archive: &Archive, name: &str) -> Option<&'static [u8]> {
    let entry = archive.get(name)?;
    let start = entry.offset() as usize;
    let content = start + entry.header_size() as usize;
    let body = &BUNDLE[content..content + entry.size() as usize];
    entry.check_header(&BUNDLE[start..content]).unwrap();
    entry.check_body(body).unwrap();
    Some(body)
}

fn attachment(archive: &Archive) -> PolicyAttachment<'static> {
    PolicyAttachment {
        descriptor: member(archive, STRUCTURE_NAME),
        report: member(archive, STRUCTURE_REPORT_NAME),
        policy: member(archive, STRUCTURE_POLICY_NAME),
    }
}

fn graph(archive: &Archive, manifest: &[u8], omit_empty_syntax: bool) -> ReportedSnapshotBuilder {
    let mut builder = ReportedSnapshotBuilder::begin(manifest, Limits::default()).unwrap();
    for name in &GRAPH_NAMES[1..] {
        let table = Table::ALL
            .into_iter()
            .find(|table| table.file_name() == *name)
            .unwrap();
        let bytes = member(archive, name);
        builder
            .read_table(
                table,
                if omit_empty_syntax && table == Table::Syntax {
                    bytes.filter(|bytes| !bytes.is_empty())
                } else {
                    bytes
                },
            )
            .unwrap();
    }
    builder
}

fn read(archive: &Archive, input: PolicyAttachment<'_>) -> ReportedSnapshot {
    graph(archive, member(archive, GRAPH_NAMES[0]).unwrap(), false)
        .finish(input)
        .unwrap()
}

#[test]
fn reads_and_uses_the_cli_produced_report_from_one_bundle() {
    let archive = archive();
    let snapshot = read(&archive, attachment(&archive));
    assert_eq!(snapshot.policy_availability(), PolicyAvailability::Verified);
    assert_eq!(
        snapshot.policy_rule_names().collect::<Vec<_>>(),
        ["rendering"]
    );
    let entry = snapshot.module_description("entry");
    assert_eq!(entry, Some("Calls the renderer."));
    assert_eq!(snapshot.module_description("views"), None);
    let summary = snapshot.summary("rendering").unwrap();
    let root = summary
        .view(Scope::Snapshot, ReferenceFilter::ExcludeTests)
        .unwrap();
    assert!(matches!(
        root.basis(),
        ReferenceBasis::PolicyTestPaths {
            rule: "rendering",
            ..
        }
    ));
    assert_eq!(root.counts().files, 2);
    assert!(snapshot.policy_count_basis("rendering").is_some());

    snapshot
        .with_policy_rule("rendering", |rule| {
            let whole = root.policy(rule);
            let declarations = whole.declarations(PageRequest::default()).unwrap().unwrap();
            assert_eq!(declarations.items[0].references, 3);
            assert_eq!(declarations.items[1].permission, PermissionScope::Test);
            assert_eq!(declarations.items[1].references, 0);
            assert_eq!(
                whole
                    .violations(PageRequest::default())
                    .unwrap()
                    .unwrap()
                    .total,
                0
            );
            let views = summary
                .view(Scope::PolicyModule("views"), ReferenceFilter::All)
                .unwrap();
            assert_eq!(views.counts().files, 1);
            assert_eq!(
                views.policy(rule).scope,
                PolicyScope::IncidentGroup("views")
            );
            let folder = summary
                .view(Scope::Directory("src"), ReferenceFilter::All)
                .unwrap();
            assert_eq!(folder.policy(rule).scope, PolicyScope::Unavailable);
        })
        .unwrap();
}

#[test]
fn a_report_that_refuses_cycles_names_the_members_of_each() {
    let archive = archive();
    let input = attachment(&archive);
    let mut report: serde_json::Value = serde_json::from_slice(input.report.unwrap()).unwrap();
    let groups: Vec<_> = report["rules"][0]["membership"]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|group| group["name"].clone())
        .collect();
    assert_eq!(groups.len(), 2);
    let edge = |from: usize, to: usize| {
        serde_json::json!({
            "from": groups[from], "to": groups[to], "scope": "all", "sites": [], "remaining-sites": 1
        })
    };
    report["format-version"] = 4.into();
    report["schema"] = "0.4".into();
    let rule = &mut report["rules"][0];
    rule["kind"] = "no-cycles".into();
    rule["status"] = "violation".into();
    rule["directions"]["declared"] = serde_json::json!([]);
    let mut violation = edge(0, 1);
    violation["kind"] = "cycle".into();
    violation["members"] = groups.clone().into();
    violation["cycle"] = serde_json::json!([edge(0, 1), edge(1, 0)]);
    violation["remaining-cycle-edges"] = 0.into();
    rule["violations"] = serde_json::json!([violation]);
    let availability = |report: &serde_json::Value, descriptor| {
        let bytes = serde_json::to_vec(report).unwrap();
        let snapshot = read(
            &archive,
            PolicyAttachment {
                descriptor: Some(descriptor),
                report: Some(&bytes),
                ..input
            },
        );
        snapshot.policy_availability()
    };

    let bytes = serde_json::to_vec(&report).unwrap();
    let snapshot = read(
        &archive,
        PolicyAttachment {
            descriptor: Some(NO_CYCLES_STRUCTURE_DESCRIPTOR),
            report: Some(&bytes),
            ..input
        },
    );
    assert_eq!(snapshot.policy_availability(), PolicyAvailability::Verified);
    snapshot
        .with_policy_rule("rendering", |rule| {
            assert_eq!(rule.kind, PolicyRuleKind::NoCycles);
            assert_eq!(rule.violations[0].kind, ViolationKind::Cycle);
            assert_eq!(rule.violations[0].members, groups);
        })
        .unwrap();

    let unavailable = PolicyAvailability::Unavailable;
    assert_eq!(
        availability(&report, STRUCTURE_DESCRIPTOR),
        unavailable(PolicyReportError::UnsupportedVersion)
    );
    let mut unnamed = report.clone();
    unnamed["rules"][0]["violations"][0]
        .as_object_mut()
        .unwrap()
        .remove("members");
    assert_eq!(
        availability(&unnamed, NO_CYCLES_STRUCTURE_DESCRIPTOR),
        unavailable(PolicyReportError::InvalidReport)
    );
    // One group is no cycle, and one direction leads around none.
    for (field, count) in [("members", 0), ("members", 1), ("cycle", 0), ("cycle", 1)] {
        let mut short = report.clone();
        let list = &mut short["rules"][0]["violations"][0][field];
        list.as_array_mut().unwrap().truncate(count);
        assert_eq!(
            availability(&short, NO_CYCLES_STRUCTURE_DESCRIPTOR),
            unavailable(PolicyReportError::InvalidReport),
            "{count} {field}"
        );
    }
    let mut unnamed = report.clone();
    unnamed["rules"][0]["violations"][0]["members"][0] = "".into();
    assert_eq!(
        availability(&unnamed, NO_CYCLES_STRUCTURE_DESCRIPTOR),
        unavailable(PolicyReportError::InvalidReport)
    );
    report["format-version"] = 2.into();
    report.as_object_mut().unwrap().remove("schema");
    assert_eq!(
        availability(&report, STRUCTURE_DESCRIPTOR),
        unavailable(PolicyReportError::InvalidReport)
    );
}

#[test]
#[ignore = "requires the v0.6.0 release snapshot, policy and report"]
fn historical_policy_reports_its_actual_counting_basis() {
    let root = std::path::PathBuf::from(std::env::var_os("GOSANJA_SUMMARY_BASELINE_NEW").unwrap());
    let report =
        std::fs::read(std::env::var_os("GOSANJA_POLICY_BASELINE_REPORT").unwrap()).unwrap();
    let policy = std::fs::read(std::env::var_os("GOSANJA_POLICY_BASELINE_TOML").unwrap()).unwrap();
    let manifest = std::fs::read(root.join(GRAPH_NAMES[0])).unwrap();
    let mut builder = ReportedSnapshotBuilder::begin(&manifest, Limits::default()).unwrap();
    for name in &GRAPH_NAMES[1..] {
        let table = Table::ALL
            .into_iter()
            .find(|table| table.file_name() == *name)
            .unwrap();
        builder
            .read_table(table, Some(&std::fs::read(root.join(name)).unwrap()))
            .unwrap();
    }
    let snapshot = builder
        .finish(PolicyAttachment {
            descriptor: Some(STRUCTURE_DESCRIPTOR),
            report: Some(&report),
            policy: Some(&policy),
        })
        .unwrap();
    let rule = "workspace-package-layering";
    let basis = snapshot.policy_count_basis(rule).unwrap();
    assert_eq!(
        basis.relations,
        [PolicyRelation::Ref, PolicyRelation::Implements]
    );
    assert_eq!(basis.reference_site, PolicyReferenceSite::First);
    assert_eq!(basis.target_placement, PolicyTargetPlacement::UniqueGroup);
    assert_eq!(basis.group_by, PolicyGrouping::WorkspacePackage);
    assert!(!basis.exclude_tests);
    let summary = snapshot.summary(rule).unwrap();
    let root = summary.view(Scope::Snapshot, ReferenceFilter::All).unwrap();
    let counts = snapshot
        .with_policy_rule(rule, |evidence| {
            root.policy(evidence).undeclared_directions()
        })
        .unwrap()
        .unwrap();
    assert_eq!(
        counts,
        UndeclaredDirections {
            pairs: 0,
            observation_rows: 0
        }
    );
    println!("policy counting basis {basis:?}, undeclared {counts:?}");
}

#[test]
fn mismatched_or_incomplete_policy_does_not_publish_report_evidence() {
    let archive = archive();
    let input = attachment(&archive);
    let manifest = member(&archive, GRAPH_NAMES[0]).unwrap();
    let mut different_manifest = manifest.to_vec();
    different_manifest.push(b' ');
    let mismatch = graph(&archive, &different_manifest, false)
        .finish(input)
        .unwrap();
    assert_eq!(
        mismatch.policy_availability(),
        PolicyAvailability::Unavailable(PolicyReportError::SnapshotMismatch)
    );
    assert_eq!(
        read(
            &archive,
            PolicyAttachment {
                policy: Some(b"changed"),
                ..input
            }
        )
        .policy_availability(),
        PolicyAvailability::Unavailable(PolicyReportError::PolicyMismatch)
    );
    assert_eq!(
        read(
            &archive,
            PolicyAttachment {
                report: None,
                ..input
            }
        )
        .policy_availability(),
        PolicyAvailability::Unavailable(PolicyReportError::PartialAttachment)
    );
    let absent = read(&archive, PolicyAttachment::default());
    assert_eq!(absent.policy_availability(), PolicyAvailability::Absent);
    assert_eq!(
        absent
            .summary("rendering")
            .unwrap()
            .view(Scope::Snapshot, ReferenceFilter::All)
            .unwrap()
            .counts()
            .files,
        2
    );
    assert!(absent.with_policy_rule("rendering", |_| ()).is_none());

    assert_eq!(member(&archive, Table::Syntax.file_name()), Some(&[][..]));
    let missing = graph(&archive, manifest, true).finish(input).unwrap();
    assert_eq!(
        missing.policy_availability(),
        PolicyAvailability::Unavailable(PolicyReportError::SnapshotMismatch)
    );
}

#[test]
fn attachment_rejects_previous_inputs_and_incomplete_test_path_evidence() {
    let archive = archive();
    let input = attachment(&archive);
    let mut report: serde_json::Value = serde_json::from_slice(input.report.unwrap()).unwrap();
    report["inputs"]["previous"] = report["inputs"]["current"].clone();
    let previous = serde_json::to_vec(&report).unwrap();
    assert_eq!(
        read(
            &archive,
            PolicyAttachment {
                report: Some(&previous),
                ..input
            }
        )
        .policy_availability(),
        PolicyAvailability::Unavailable(PolicyReportError::InvalidReport)
    );
    report["inputs"].as_object_mut().unwrap().remove("previous");
    report["rules"][0]
        .as_object_mut()
        .unwrap()
        .remove("test-file-paths");
    let partial = serde_json::to_vec(&report).unwrap();
    assert_eq!(
        read(
            &archive,
            PolicyAttachment {
                report: Some(&partial),
                ..input
            }
        )
        .policy_availability(),
        PolicyAvailability::Unavailable(PolicyReportError::InvalidMembership)
    );
}

#[test]
fn unassigned_files_come_from_notices_that_name_an_indexed_file_outside_every_group() {
    let archive = archive();
    let input = attachment(&archive);
    let read_with = |path: &str| {
        let mut report: serde_json::Value = serde_json::from_slice(input.report.unwrap()).unwrap();
        report["rules"][0]["coverage"]["notes"] = serde_json::json!([
            { "reason": "observation-note", "path": "src/lib.rs", "groups": ["entry"] },
            { "reason": "unassigned-file", "path": path, "groups": [] },
            { "reason": "a-later-reason", "groups": [] },
        ]);
        report["rules"][0]["membership"]["groups"][1]["files"] = serde_json::json!([]);
        let report = serde_json::to_vec(&report).unwrap();
        read(
            &archive,
            PolicyAttachment {
                report: Some(&report),
                ..input
            },
        )
    };
    let snapshot = read_with("src/views.rs");
    assert_eq!(snapshot.policy_availability(), PolicyAvailability::Verified);
    snapshot
        .with_policy_rule("rendering", |rule| {
            assert_eq!(rule.unassigned_files, ["src/views.rs"]);
        })
        .unwrap();
    read_with("src/lib.rs")
        .with_policy_rule("rendering", |rule| {
            assert!(rule.groups[0].files.contains(&"src/lib.rs"));
            assert_eq!(rule.unassigned_files, &[] as &[&str]);
        })
        .unwrap();
    assert_eq!(
        read_with("src/missing.rs").policy_availability(),
        PolicyAvailability::Unavailable(PolicyReportError::InvalidMembership)
    );
}
