//! How a selection relates to the modules and folders around it.

use gosanja_schema::snapshot::RefRole;
use gosanja_viewer_model::structure::summary::{
    DependencySelection, MapItemId, PartRelation, ReferenceFilter, ReportedSnapshot, Scope,
    Summary, SummaryError, SummaryView,
};
use gosanja_viewer_model::{Direction, SnapshotModel};
use serde::Serialize;
use tsify::Tsify;

use super::{
    DependencyGrouping, MapDependencyRequest, MapKey, MapPolicyVerdict, MapReply, MapSelectionKey,
    paged_dependencies, policy_evidence,
};

const NAMED_DEFINITIONS: usize = 3;

/// The selection's own part and what it exchanges with the parts around it.
#[derive(Debug, Serialize, Tsify)]
pub struct MapParts {
    /// The module or folder that holds the selection. The whole snapshot has none.
    home: Option<MapKey>,
    description: Option<String>,
    incoming: Vec<MapPartRow>,
    outgoing: Vec<MapPartRow>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct MapPartRow {
    part: MapKey,
    description: Option<String>,
    references: usize,
    definitions: usize,
    /// The most referenced definitions by name.
    names: Vec<String>,
    /// Set between two declared modules.
    verdict: Option<MapPolicyVerdict>,
}

/// What a part query reads besides its selection.
#[derive(Clone, Copy)]
pub(super) struct PartBasis<'a> {
    pub summary: &'a Summary<'a>,
    pub tests: ReferenceFilter,
    pub roles: &'a [RefRole],
}

impl<'a> PartBasis<'a> {
    fn select<'key>(
        self,
        selection: &'key MapSelectionKey,
    ) -> Result<(SummaryView<'a, 'a>, DependencySelection<'key>), SummaryError> {
        let (scope, selection) = match selection {
            MapSelectionKey::Boundary { scope } => (scope.native(), DependencySelection::Scope),
            MapSelectionKey::File { path } => (Scope::Snapshot, DependencySelection::File(path)),
            MapSelectionKey::Scope
            | MapSelectionKey::Definition { .. }
            | MapSelectionKey::DefinitionGroup { .. }
            | MapSelectionKey::Direction { .. }
            | MapSelectionKey::PolicyDirection { .. } => return Err(SummaryError::UnknownScope),
        };
        Ok((self.summary.view(scope, self.tests)?, selection))
    }
}

pub(super) fn description(
    report: Option<&ReportedSnapshot>,
    part: MapItemId<'_>,
) -> Option<String> {
    let MapItemId::PolicyModule(name) = part else {
        return None;
    };
    report?.module_description(name).map(str::to_owned)
}

pub(super) fn relations(
    snapshot: &SnapshotModel,
    basis: PartBasis<'_>,
    report: Option<(&ReportedSnapshot, &str)>,
    selection: &MapSelectionKey,
) -> Result<MapReply, SummaryError> {
    let (view, selected) = basis.select(selection)?;
    let home = view.home(selected)?;
    let source = report.map(|(report, _)| report);
    // A part of a module does not stand for the direction its whole module may take.
    let whole = match (home, selection) {
        (
            Some(MapItemId::PolicyModule(name)),
            MapSelectionKey::Boundary {
                scope: super::MapParentScope::PolicyModule { .. },
            },
        ) => Some(name),
        _ => None,
    };
    let verdict = |part: MapItemId<'_>, direction| {
        let (report, rule) = report?;
        let (MapItemId::PolicyModule(other), Some(name)) = (part, whole) else {
            return None;
        };
        let (from, to) = match direction {
            Direction::Incoming => (other, name),
            Direction::Outgoing => (name, other),
        };
        report
            .with_policy_rule(rule, |policy| policy_evidence(policy, from, to))?
            .verdict
    };
    let rows = |direction| {
        let relations = view.part_relations(selected, direction, basis.roles)?;
        let row = |row: PartRelation<'_>| MapPartRow {
            part: row.part.into(),
            description: description(source, row.part),
            references: row.references,
            definitions: row.definitions.len(),
            names: row
                .definitions
                .iter()
                .take(NAMED_DEFINITIONS)
                .map(|&(key, _)| {
                    let detail = snapshot.entity(key).detail;
                    detail.map_or_else(|| key.into(), |detail| detail.row.name.clone())
                })
                .collect(),
            verdict: verdict(row.part, direction),
        };
        Ok(relations.into_iter().map(row).collect())
    };
    Ok(MapReply::Parts(MapParts {
        home: home.map(MapKey::from),
        description: home.and_then(|home| description(source, home)),
        incoming: rows(Direction::Incoming)?,
        outgoing: rows(Direction::Outgoing)?,
    }))
}

/// Opens the references between a selection and one part outside it.
pub(super) fn dependencies(
    snapshot: &SnapshotModel,
    basis: PartBasis<'_>,
    request: &MapDependencyRequest,
    part: &MapKey,
) -> Result<MapReply, SummaryError> {
    let (view, selected) = basis.select(&request.selection)?;
    let direction = if request.incoming {
        Direction::Incoming
    } else {
        Direction::Outgoing
    };
    let dependencies = view.part_dependencies(
        selected,
        direction,
        part.native().ok_or(SummaryError::UnknownScope)?,
        request
            .grouping
            .map_or(DependencyGrouping::ReferencedDefinition, Into::into),
        basis.roles,
    )?;
    paged_dependencies(
        snapshot,
        None,
        &dependencies,
        request.group.as_ref(),
        request.offset,
    )
}

#[cfg(test)]
mod tests {
    use gosanja_schema::bundle::{
        Archive, END_LEN, GRAPH_NAMES, STRUCTURE_NAME, STRUCTURE_POLICY_NAME,
        STRUCTURE_REPORT_NAME, read_end,
    };
    use gosanja_viewer_model::structure::summary::{PolicyAttachment, ReportedSnapshotBuilder};
    use gosanja_viewer_model::{Limits, Table};
    use serde_json::{Value, json};

    use super::ReportedSnapshot;

    const BUNDLE: &[u8] =
        include_bytes!("../../../../fixtures/snapshot-structure-report/example.gj");

    fn layered(with_policy: bool) -> ReportedSnapshot {
        let end = BUNDLE.len() - END_LEN as usize;
        let directory = read_end(BUNDLE.len() as u64, &BUNDLE[end..]).unwrap();
        let archive: Archive = directory
            .read(&BUNDLE[directory.offset as usize..end])
            .unwrap();
        let member = |name: &str| {
            let entry = archive.get(name)?;
            let start = (entry.offset() + entry.header_size()) as usize;
            Some(&BUNDLE[start..start + entry.size() as usize])
        };
        let policy = |name| member(name).filter(|_| with_policy);
        let manifest = member(GRAPH_NAMES[0]).unwrap();
        let mut builder = ReportedSnapshotBuilder::begin(manifest, Limits::default()).unwrap();
        for name in &GRAPH_NAMES[1..] {
            let mut tables = Table::ALL.into_iter();
            let table = tables.find(|table| table.file_name() == *name).unwrap();
            builder.read_table(table, member(name)).unwrap();
        }
        let attachment = PolicyAttachment {
            descriptor: policy(STRUCTURE_NAME),
            report: policy(STRUCTURE_REPORT_NAME),
            policy: policy(STRUCTURE_POLICY_NAME),
        };
        builder.finish(attachment).unwrap()
    }

    fn answer(snapshot: &ReportedSnapshot, action: &Value) -> Value {
        let request = json!({ "scope": { "kind": "snapshot" }, "action": action });
        let request = serde_json::from_value(request).unwrap();
        let reply = super::super::project(snapshot.snapshot(), Some(snapshot), &request);
        serde_json::to_value(reply.unwrap()).unwrap()
    }

    #[test]
    fn a_module_names_its_role_its_neighbours_and_whether_each_direction_is_allowed() {
        let snapshot = layered(true);
        let module = |name| json!({ "kind": "policy-module", "name": name });
        let selection = |name| {
            let scope = json!({ "kind": "policy-module", "rule": "rendering", "name": name });
            json!({ "kind": "boundary", "scope": scope })
        };
        let parts = |selection: Value| {
            answer(
                &snapshot,
                &json!({ "kind": "parts", "selection": selection }),
            )
        };

        let entry = parts(selection("entry"));
        assert_eq!(entry["home"], module("entry"));
        assert_eq!(entry["description"], "Calls the renderer.");
        assert_eq!(entry["incoming"], json!([]));
        assert_eq!(entry["outgoing"][0]["part"], module("views"));
        assert_eq!(entry["outgoing"][0]["verdict"], "allowed");

        let views = parts(selection("views"));
        assert_eq!(views["description"], Value::Null);
        assert_eq!(views["incoming"][0]["description"], "Calls the renderer.");
        assert_eq!(views["incoming"][0]["verdict"], "allowed");

        let file = json!({ "kind": "file", "path": "src/lib.rs" });
        let file = parts(file);
        assert_eq!(file["home"], module("entry"));
        assert_eq!(file["outgoing"][0]["part"], module("views"));
        assert_eq!(
            file["outgoing"][0]["verdict"],
            Value::Null,
            "a file does not stand for its module's direction"
        );

        let opened = answer(
            &snapshot,
            &json!({
                "kind": "dependencies", "selection": selection("entry"), "part": module("views"),
                "incoming": false, "offset": 0
            }),
        );
        assert_eq!(
            opened["references"], entry["outgoing"][0]["references"],
            "opening a part shows the references its row counts"
        );
        assert_eq!(opened["total"], entry["outgoing"][0]["definitions"]);

        let scene = answer(&snapshot, &json!({ "kind": "scene" }));
        let roles: Vec<_> = scene["card_details"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|card| card["description"].as_str())
            .collect();
        assert_eq!(roles, ["Calls the renderer."]);
    }

    #[test]
    fn a_snapshot_without_a_policy_falls_back_to_folders() {
        let snapshot = layered(false);
        let file = json!({ "kind": "file", "path": "src/lib.rs" });
        let parts = answer(&snapshot, &json!({ "kind": "parts", "selection": file }));
        assert_eq!(parts["home"], json!({ "kind": "directory", "path": "src" }));
        assert_eq!(parts["description"], Value::Null);
        assert_eq!(
            parts["outgoing"][0]["part"],
            json!({ "kind": "file", "path": "src/views.rs" }),
            "a neighbour in the same folder is told apart by its file"
        );
    }
}
