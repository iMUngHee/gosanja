use gosanja_schema::bundle::{
    Archive, END_LEN, GRAPH_NAMES, STRUCTURE_NAME, STRUCTURE_POLICY_NAME, STRUCTURE_REPORT_NAME,
    read_end,
};
use gosanja_viewer_model::structure::summary::{
    PermissionScope, PolicyAttachment, PolicyAvailability, PolicyReportError, PolicyScope,
    ReferenceBasis, ReferenceFilter, ReportedSnapshot, ReportedSnapshotBuilder, Scope,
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
