use gosanja_schema::contract;
use gosanja_schema::position::{Range, Site};
use gosanja_schema::snapshot::{
    AdapterInfo, Counts, Def, EntityRow, Evidence, ExternalRow, FORMAT, FailedDetail, FileRow,
    GapKind, GapRow, Layer, LayerState, Layers, Manifest, Mechanism, Package, Project, RefRole,
    Rel, RelationRow, Resolution, Role, Scope, SyntaxRow, Tool,
};
use serde_json::json;

use super::support::{Schemas, anchor, build, outline, to_value};

fn entity(key: &str) -> EntityRow {
    EntityRow {
        key: key.into(),
        symbol: Some("rust-analyzer cargo demo 0.1.0 views/render().".into()),
        kind: Some("rust:function".into()),
        role: Some(Role::Callable),
        name: "render".into(),
        name_src: None,
        key_stability: None,
        parent: Some("cargo:demo:views/".into()),
        r#virtual: false,
        group: false,
        member_of: None,
        def: Some(Def {
            file: "src/views.rs".into(),
            name: Range::new(2, 7, 2, 13),
            body: Some(Range::new(2, 0, 8, 1)),
            body_src: Some("scip:rust-analyzer".into()),
        }),
        decls: None,
        test: None,
        src: "scip:rust-analyzer".into(),
    }
}

fn relation(rel: Rel) -> RelationRow {
    RelationRow {
        observed_symbol: None,
        from: "cargo:demo:views/render().".into(),
        to: "cargo:demo:views/empty().".into(),
        rel,
        roles: None,
        mechanism: None,
        resolution: None,
        sites: None,
        syntax_import_sites: None,
        evidence: None,
        src: "core:reference-in-body".into(),
    }
}

#[test]
fn manifest_file_and_entity_rows_pass_their_schemas() {
    let schemas = Schemas::load();

    let manifest = Manifest {
        format: FORMAT.into(),
        schema: "0.3".into(),
        tool: Tool {
            name: "gosanja".into(),
            version: "0.1.0".into(),
        },
        project: Project {
            name: "demo".into(),
        },
        scopes: vec![Scope {
            id: None,
            requested_adapter: None,
            path: ".".into(),
            adapter: Some(AdapterInfo {
                name: "fake".into(),
                version: "0.0.1".into(),
                contract: "0.3".into(),
            }),
            context: None,
            indexers: vec![Tool {
                name: "rust-analyzer".into(),
                version: "1.99.1".into(),
            }],
            layers: Layers {
                base: LayerState::Present,
                syntax: LayerState::Failed,
                calls: LayerState::Absent,
                build: LayerState::NotRequested,
            },
            builds: vec![build("debug-default")],
        }],
        counts: Counts {
            files: 2,
            entities: 9,
            externals: 3,
            relations: 7,
            syntax: 1,
            gaps: 2,
            targets: 0,
            dropped_local_references: 4,
        },
    };
    schemas.assert_valid("snapshot-manifest", &to_value(&manifest));

    let file = FileRow {
        scope: None,
        path: "src/views.rs".into(),
        language: Some("rust".into()),
        bytes: 612,
        lines: 33,
        sha256: "0".repeat(64),
        targets: None,
        test: None,
        constraint: None,
    };
    schemas.assert_valid("file", &to_value(&file));

    schemas.assert_valid("entity", &to_value(&entity("cargo:demo:views/render().")));
    let container = EntityRow {
        key: "cargo:demo:views/".into(),
        symbol: None,
        kind: None,
        role: Some(Role::Container),
        name: "views".into(),
        name_src: None,
        key_stability: None,
        parent: None,
        r#virtual: true,
        group: false,
        member_of: None,
        def: None,
        decls: None,
        test: None,
        src: "core:containment".into(),
    };
    schemas.assert_valid("entity", &to_value(&container));
    let group = EntityRow {
        r#virtual: false,
        group: true,
        role: None,
        key: "cargo:demo:a/f().".into(),
        symbol: Some("rust-analyzer cargo demo 0.1.0 a/f().".into()),
        src: "core:identity".into(),
        ..container.clone()
    };
    schemas.assert_valid("entity", &to_value(&group));
    let member = EntityRow {
        key: "cargo:demo:a/f().~1".into(),
        member_of: Some("cargo:demo:a/f().".into()),
        ..entity("unused")
    };
    schemas.assert_valid("entity", &to_value(&member));
}

#[test]
fn external_rows_pass_their_schema() {
    let schemas = Schemas::load();

    let external = ExternalRow {
        key: "cargo:alloc:string/String#".into(),
        symbol: "rust-analyzer cargo alloc 1.99.1 string/String#".into(),
        package: Package {
            manager: "cargo".into(),
            name: "alloc".into(),
            version: "1.99.1".into(),
        },
        src: "scip:rust-analyzer".into(),
    };
    schemas.assert_valid("external", &to_value(&external));
}

#[test]
fn relation_rows_pass_their_schema() {
    let schemas = Schemas::load();

    let reference = RelationRow {
        roles: Some(vec![RefRole::Read]),
        sites: Some(vec![Site::new("src/views.rs", Range::new(4, 8, 4, 13))]),
        ..relation(Rel::Ref)
    };
    schemas.assert_valid("relation", &to_value(&reference));
    let declared = RelationRow {
        mechanism: Some(Mechanism::Unknown),
        resolution: Some(Resolution::Declared),
        evidence: Some(vec![Evidence {
            file: Some("src/views.rs".into()),
            line: Some(4),
            col: Some(8),
            end: Some([4, 13]),
            build: None,
        }]),
        src: "adapter:fake/syntax".into(),
        ..relation(Rel::Call)
    };
    schemas.assert_valid("relation", &to_value(&declared));
    let dropped = RelationRow {
        mechanism: Some(Mechanism::Drop),
        resolution: Some(Resolution::Direct),
        evidence: Some(vec![Evidence {
            file: None,
            line: None,
            col: None,
            end: None,
            build: Some("debug-default".into()),
        }]),
        src: "adapter:fake/calls".into(),
        ..relation(Rel::Call)
    };
    schemas.assert_valid("relation", &to_value(&dropped));
    let implements = RelationRow {
        sites: Some(vec![Site::new("src/views.rs", Range::new(29, 7, 29, 10))]),
        src: "scip:scip-go".into(),
        ..relation(Rel::Implements)
    };
    schemas.assert_valid("relation", &to_value(&implements));
}

#[test]
fn syntax_rows_pass_their_schema() {
    let schemas = Schemas::load();

    let syntax = SyntaxRow {
        key: "cargo:demo:views/render().".into(),
        visibility: Some("pub".into()),
        qualifiers: Some(vec!["async".into()]),
        attributes: Some(vec!["inline".into()]),
        directives: Some(vec!["use strict".into()]),
        outline: Some(outline()),
        src: "adapter:fake/syntax".into(),
    };
    schemas.assert_valid("syntax", &to_value(&syntax));
}

#[test]
fn build_rows_pass_their_schema() {
    let schemas = Schemas::load();
    let target = json!({"row": "target", "key": "cargo:demo:lib:demo", "kind": "lib", "name": "demo",
        "root": {"symbol": "rust-analyzer cargo demo 0.1.0 crate/", "anchor": {"file": "src/lib.rs", "line": 0, "col": 0}},
        "required_features": ["x"], "test": true});
    schemas.assert_valid("build", &target);
    schemas.assert_valid("build", &json!({"row": "target", "key": "gomod:m:m/p:package", "kind": "package", "name": "p", "root": {"symbol": "scip-go gomod m v1 `m/p`/"}}));
    schemas.assert_valid("build", &json!({"row": "file", "file": "src/lib.rs", "targets": ["cargo:demo:lib:demo"], "test": "target", "constraint": "//go:build linux"}));
    for only in [
        json!({"targets": ["k"]}),
        json!({"test": "cfg"}),
        json!({"constraint": ""}),
    ] {
        let mut row = json!({"row": "file", "file": "a.go"});
        row.as_object_mut()
            .unwrap()
            .extend(only.as_object().unwrap().clone());
        schemas.assert_valid("build", &row);
    }
    for bad in [
        json!({"row": "file", "file": "a.go"}),
        json!({"row": "file", "file": "a.go", "targets": []}),
        json!({"row": "file", "file": "a.go", "targets": ["k", "k"]}),
        json!({"row": "file", "file": "a.go", "test": "attribute"}),
        json!({"row": "file", "file": "/abs/a.go", "test": "file"}),
        json!({"row": "target", "kind": "lib", "name": "demo"}),
        json!({"row": "target", "key": "has space", "kind": "lib", "name": "demo"}),
        json!({"row": "target", "key": "bad%zz", "kind": "lib", "name": "demo"}),
        json!({"row": "target", "key": "k", "kind": "Lib", "name": "demo"}),
        json!({"row": "target", "key": "k", "kind": "lib", "name": "demo", "test": false}),
        json!({"row": "target", "key": "k", "kind": "lib", "name": "demo", "root": {"anchor": {"file": "a", "line": 0, "col": 0}}}),
        json!({"row": "other", "key": "k"}),
        json!({"key": "k", "kind": "lib", "name": "demo"}),
    ] {
        schemas.assert_invalid("build", &bad);
    }
    let long = "k".repeat(1025);
    schemas.assert_invalid(
        "build",
        &json!({"row": "target", "key": long, "kind": "lib", "name": "demo"}),
    );
    schemas.assert_valid(
        "build",
        &json!({"row": "target", "key": "k".repeat(1024), "kind": "lib", "name": "demo"}),
    );
}

#[test]
fn test_rows_pass_their_schema() {
    let schemas = Schemas::load();
    for test in ["attribute", "cfg"] {
        schemas.assert_valid("syntax-fact", &json!({"row": "test", "anchor": {"file": "src/lib.rs", "line": 3, "col": 7}, "test": test}));
    }
    schemas.assert_valid("syntax-fact", &json!({"row": "test", "anchor": {"file": "src/lib.rs", "line": 3, "name": "t"}, "test": "cfg"}));
    for bad in [
        json!({"row": "test", "anchor": {"file": "src/lib.rs", "line": 3, "col": 7}}),
        json!({"row": "test", "anchor": {"file": "src/lib.rs", "line": 3, "col": 7}, "test": "target"}),
        json!({"row": "test", "anchor": {"file": "src/lib.rs", "line": 3, "col": 7}, "test": "cfg", "attributes": ["test"]}),
        json!({"row": "syntax", "anchor": {"file": "src/lib.rs", "line": 3, "col": 7}, "test": "cfg"}),
        json!({"row": "test", "test": "cfg"}),
        json!({"anchor": {"file": "src/lib.rs", "line": 3, "col": 7}, "test": "cfg"}),
    ] {
        schemas.assert_invalid("syntax-fact", &bad);
    }
    schemas.assert_valid(
        "syntax-fact",
        &json!({"anchor": {"file": "src/lib.rs", "line": 3, "col": 7}, "attributes": ["test"]}),
    );
}

#[test]
fn target_rows_pass_their_schema() {
    let schemas = Schemas::load();
    let full = json!({"scope": ".", "key": "cargo:demo:lib:demo", "kind": "lib", "name": "demo",
        "root": {"symbol": "rust-analyzer cargo demo 0.1.0 crate/", "anchor": {"file": "src/lib.rs", "line": 0, "col": 0}},
        "entity": "cargo:demo:crate/~1", "required_features": ["x"], "test": true, "src": "adapter:rust/build"});
    schemas.assert_valid("target", &full);
    schemas.assert_valid("target", &json!({"scope": "pkg", "key": "gomod:m:m/p:test", "kind": "test", "name": "p", "src": "adapter:go/build"}));
    for (field, value) in [
        ("scope", json!("/abs")),
        ("key", json!("a b")),
        ("entity", json!("not a key")),
        ("src", json!("adapter:rust/syntax")),
        ("test", json!(false)),
    ] {
        let mut row = full.clone();
        row[field] = value;
        schemas.assert_invalid("target", &row);
    }
    for missing in ["scope", "key", "kind", "name", "src"] {
        let mut row = full.clone();
        row.as_object_mut().unwrap().remove(missing);
        schemas.assert_invalid("target", &row);
    }
}

#[test]
fn file_build_fields_pass_their_schema() {
    let schemas = Schemas::load();
    let plain = json!({"path": "src/lib.rs", "language": "rust", "bytes": 3, "lines": 1, "sha256": "0".repeat(64)});
    schemas.assert_valid("file", &plain);
    for (field, value) in [
        (
            "targets",
            json!(["cargo:demo:lib:demo", "cargo:demo:test:it"]),
        ),
        ("test", json!("cfg")),
        ("test", json!("target")),
        ("test", json!("file")),
        ("constraint", json!("//go:build linux && amd64")),
    ] {
        let mut row = plain.clone();
        row[field] = value;
        schemas.assert_valid("file", &row);
    }
    for (field, value) in [
        ("targets", json!([])),
        ("targets", json!(["k", "k"])),
        ("targets", json!(["a b"])),
        ("test", json!("attribute")),
        ("test", json!(true)),
        ("constraint", json!(1)),
    ] {
        let mut row = plain.clone();
        row[field] = value;
        schemas.assert_invalid("file", &row);
    }
    schemas.assert_valid("entity", &json!({"key": "cargo:demo:t().", "symbol": "s", "role": "callable", "name": "t",
        "def": {"file": "src/lib.rs", "name": [0, 3, 0, 4]}, "test": "attribute", "src": "scip:rust-analyzer"}));
    schemas.assert_invalid("entity", &json!({"key": "cargo:demo:t().", "symbol": "s", "role": "callable", "name": "t",
        "def": {"file": "src/lib.rs", "name": [0, 3, 0, 4]}, "test": "yes", "src": "scip:rust-analyzer"}));
}

#[test]
fn unresolved_root_gap_passes_its_schema() {
    let schemas = Schemas::load();
    let gap = json!({"gap": "unresolved-root", "layer": "build", "target": "cargo:demo:bin:demo",
        "anchor": {"file": "src/main.rs", "line": 0, "col": 0}, "src": "adapter:rust/build"});
    schemas.assert_valid("gap", &gap);
    schemas.assert_valid("gap", &json!({"gap": "unresolved-root", "layer": "build", "target": "k", "src": "adapter:rust/build"}));
    schemas.assert_valid("gap", &json!({"gap": "unknown-file", "layer": "build", "file": "gen/x.rs", "src": "adapter:rust/build"}));
    schemas.assert_valid("gap", &json!({"gap": "skipped-file", "layer": "build", "file": "src/a.rs", "code": "target-unknown", "src": "adapter:rust/build"}));
    schemas.assert_valid("gap", &json!({"gap": "missing-layer", "layer": "build", "scope": ".", "src": "adapter:rust/build"}));
    schemas.assert_valid("gap", &json!({"gap": "failed-layer", "layer": "build", "scope": "pkg", "detail": "row-invalid", "src": "adapter:rust/build"}));
    for bad in [
        json!({"gap": "unresolved-root", "layer": "build", "src": "adapter:rust/build"}),
        json!({"gap": "unresolved-root", "target": "k", "src": "adapter:rust/build"}),
        json!({"gap": "unresolved-root", "layer": "syntax", "target": "k", "src": "adapter:rust/syntax"}),
        json!({"gap": "unresolved-root", "layer": "build", "target": "a b", "src": "adapter:rust/build"}),
        json!({"gap": "unresolved-root", "layer": "build", "target": "k", "file": "src/a.rs", "src": "adapter:rust/build"}),
        json!({"gap": "unresolved-root", "layer": "build", "target": "k", "src": "scip:rust-analyzer"}),
        json!({"gap": "unknown-file", "layer": "build", "src": "adapter:rust/build"}),
        json!({"gap": "unknown-file", "layer": "build", "file": "a", "target": "k", "src": "adapter:rust/build"}),
        json!({"gap": "missing-layer", "layer": "build", "src": "adapter:rust/build"}),
        json!({"gap": "failed-layer", "layer": "build", "detail": "row-invalid", "src": "adapter:rust/build"}),
        json!({"gap": "skipped-file", "layer": "build", "file": "src/a.rs", "code": "target-unknown", "src": "adapter:rust/syntax"}),
    ] {
        schemas.assert_invalid("gap", &bad);
    }
}

#[test]
fn only_a_lost_syntax_row_may_lose_written_attributes() {
    let gap = |kind, layer, code: Option<&str>| GapRow {
        layer: Some(layer),
        code: code.map(Into::into),
        ..GapRow::new(kind, "syntax:rust")
    };
    let rows_only = Some(contract::TEST_ROWS_INCOMPLETE);
    for (gap, expected) in [
        (gap(GapKind::SkippedFile, Layer::Syntax, rows_only), false),
        (
            gap(GapKind::SkippedFile, Layer::Syntax, Some("test-unknown")),
            true,
        ),
        (
            gap(GapKind::SkippedFile, Layer::Syntax, Some("parse-failed")),
            true,
        ),
        (gap(GapKind::SkippedFile, Layer::Syntax, None), true),
        (gap(GapKind::PositionOutOfRange, Layer::Syntax, None), true),
        (
            gap(GapKind::SkippedFile, Layer::Base, Some("parse-failed")),
            false,
        ),
        (gap(GapKind::PositionOutOfRange, Layer::Base, None), false),
        (gap(GapKind::SkippedFile, Layer::Build, rows_only), false),
        (gap(GapKind::Unanchored, Layer::Syntax, None), false),
    ] {
        assert_eq!(gap.may_lose_written_attributes(), expected, "{gap:?}");
    }
}

/// One valid row of every gap kind.
fn gap_of_every_kind() -> Vec<GapRow> {
    vec![
        GapRow {
            keys: Some(vec![
                "cargo:demo:a/f().".into(),
                "cargo:demo:a/f().~1".into(),
                "cargo:demo:a/f().~2".into(),
            ]),
            ..GapRow::new(GapKind::SymbolCollision, "core:identity")
        },
        GapRow {
            file: Some("src/x.rs".into()),
            ..GapRow::new(GapKind::UndecodableDocument, "scip:scip-go")
        },
        GapRow {
            count: Some(2),
            ..GapRow::new(GapKind::DocumentOutsideRoot, "scip:scip-go")
        },
        GapRow {
            file: Some("link.rs".into()),
            ..GapRow::new(GapKind::DocumentOutsideRoot, "scip:scip-go")
        },
        GapRow {
            file: Some("src/x.rs".into()),
            ..GapRow::new(GapKind::SourceUnavailable, "scip:scip-go")
        },
        GapRow {
            file: Some("src/x.rs".into()),
            count: Some(3),
            ..GapRow::new(GapKind::PositionOutOfRange, "scip:scip-go")
        },
        GapRow {
            file: Some("src/x.rs".into()),
            count: Some(5),
            ..GapRow::new(GapKind::UnattributedReferences, "core:reference-in-body")
        },
        GapRow {
            file: Some("src/x.rs".into()),
            keys: Some(vec!["cargo:demo:a/f().".into(), "cargo:demo:a/g().".into()]),
            ..GapRow::new(GapKind::OverlappingBodies, "core:reference-in-body")
        },
        GapRow {
            layer: Some(Layer::Calls),
            ..GapRow::new(GapKind::MissingLayer, "adapter:fake/calls")
        },
        GapRow {
            layer: Some(Layer::Syntax),
            code: Some("toolchain-missing".into()),
            detail: Some(FailedDetail::ReportedFailed),
            ..GapRow::new(GapKind::FailedLayer, "adapter:fake/syntax")
        },
        GapRow {
            layer: Some(Layer::Syntax),
            detail: Some(FailedDetail::NoStatus),
            ..GapRow::new(GapKind::FailedLayer, "adapter:fake/syntax")
        },
        GapRow {
            layer: Some(Layer::Syntax),
            anchor: Some(anchor(None, Some("g"))),
            ..GapRow::new(GapKind::Unanchored, "adapter:fake/syntax")
        },
        GapRow {
            file: Some("src/x.rs".into()),
            range: Some(Range::new(1, 2, 1, 5)),
            ..GapRow::new(GapKind::OpenCall, "adapter:fake/syntax")
        },
        GapRow {
            file: Some("src/x.rs".into()),
            range: Some(Range::new(1, 2, 3, 5)),
            keys: Some(vec!["cargo:demo:a/f().".into()]),
            ..GapRow::new(GapKind::OpaqueRegion, "adapter:fake/syntax")
        },
        GapRow {
            layer: Some(Layer::Calls),
            count: Some(1),
            ..GapRow::new(GapKind::UnknownBuildContext, "adapter:fake/calls")
        },
        GapRow {
            layer: Some(Layer::Calls),
            count: Some(1),
            ..GapRow::new(GapKind::UnknownValue, "adapter:fake/calls")
        },
        skipped_file("base"),
        layer_diagnostic("base"),
    ]
}

fn layer_diagnostic(layer: &str) -> GapRow {
    serde_json::from_value(json!({"gap": "layer-diagnostic", "layer": layer, "scope": ".", "code": "sources-missing", "src": format!("adapter:fake/{layer}")}))
        .expect("a layer-diagnostic gap")
}

fn skipped_file(layer: &str) -> GapRow {
    serde_json::from_value(json!({"gap": "skipped-file", "file": "src/generated.rs", "layer": layer, "code": "parse-error", "src": format!("adapter:fake/{layer}")}))
        .expect("a skipped-file gap")
}

#[test]
fn overlapping_bodies_name_two_keys_or_more() {
    let schemas = Schemas::load();
    for keys in [
        json!(["cargo:d:f().", "cargo:d:g()."]),
        json!(["cargo:d:f().", "cargo:d:g().", "cargo:d:h()."]),
    ] {
        schemas.assert_valid(
            "gap",
            &json!({"gap": "overlapping-bodies", "file": "a.rs", "keys": keys, "src": "core:reference-in-body"}),
        );
    }
}

#[test]
fn every_gap_kind_passes_its_schema() {
    let schemas = Schemas::load();
    for gap in &gap_of_every_kind() {
        schemas.assert_valid("gap", &to_value(gap));
    }
}

#[test]
fn unknown_fields_pass_and_forbidden_shapes_fail() {
    let schemas = Schemas::load();

    let mut with_extra = to_value(&entity("cargo:demo:views/render()."));
    with_extra["added_by_a_later_minor"] = json!(1);
    schemas.assert_valid("entity", &with_extra);

    // An anchor needs a column or a name.
    schemas.assert_invalid(
        "syntax-fact",
        &json!({"anchor": {"file": "src/a.rs", "line": 3}}),
    );
    // A call carries mechanism, resolution and evidence, and no sites.
    let call = json!({"from": "cargo:d:a().", "to": "cargo:d:b().", "rel": "call", "resolution": "direct", "evidence": [{"build": "b"}], "src": "adapter:x/calls"});
    schemas.assert_invalid("relation", &call);
    let reference_with_evidence = json!({"from": "cargo:d:a().", "to": "cargo:d:b().", "rel": "ref", "roles": [], "sites": [["a.rs", 0, 0, 0, 1]], "evidence": [{}], "src": "core:reference-in-body"});
    schemas.assert_invalid("relation", &reference_with_evidence);
    // The syntax layer may only say `declared`; the calls layer may never say it.
    let syntax_direct = json!({"from": "cargo:d:a().", "to": "cargo:d:b().", "rel": "call", "mechanism": "unknown", "resolution": "direct", "evidence": [{}], "src": "adapter:x/syntax"});
    schemas.assert_invalid("relation", &syntax_direct);
    schemas.assert_invalid(
        "call-evidence",
        &json!({"caller": {"file": "a.rs", "line": 1, "col": 0}, "callee": {"file": "a.rs", "line": 5, "col": 0}, "mechanism": "static", "resolution": "declared", "build": "b"}),
    );
    // The syntax layer claims neither a target nor a dispatch.
    let syntax_dynamic = json!({"from": "cargo:d:a().", "to": "cargo:d:b().", "rel": "call", "mechanism": "dynamic", "resolution": "declared", "evidence": [{}], "src": "adapter:x/syntax"});
    schemas.assert_invalid("relation", &syntax_dynamic);
    // A row is a definition, a member, a group or a virtual container, and nothing in between.
    schemas.assert_invalid(
        "entity",
        &json!({"key": "cargo:d:c.", "name": "c", "role": "value", "src": "scip:x"}),
    );
    schemas.assert_invalid(
        "entity",
        &json!({"key": "cargo:d:f().", "name": "f", "group": true, "src": "core:identity"}),
    );
    // No path can enter a snapshot through a build context.
    schemas.assert_invalid("adapter-result", &json!({"contract": "0.3", "layers": {}, "builds": [{"id": "release", "toolchain": "/home/dev/rustc"}]}));
    schemas.assert_valid("adapter-result", &json!({"contract": "0.3", "layers": {}, "builds": [{"id": "release", "cwd": "ignored, not copied"}]}));
    // A qualified feature name is not a path; an absolute path is refused in any spelling.
    schemas.assert_valid("adapter-result", &json!({"contract": "0.3", "layers": {}, "builds": [{"id": "release", "features": ["ascii/std", "derive"]}]}));
    for absolute in [
        "/abs/feature",
        "~/feature",
        "C:\\feature",
        "\\\\host\\share",
    ] {
        schemas.assert_invalid("adapter-result", &json!({"contract": "0.3", "layers": {}, "builds": [{"id": "release", "features": [absolute]}]}));
    }
    schemas.assert_invalid(
        "adapter-result",
        &json!({"contract": "0.3", "layers": {}, "builds": [{"id": "a/b"}]}),
    );
    // A group row carries no kind.
    schemas.assert_invalid("entity", &json!({"key": "cargo:d:f().", "symbol": "s cargo d 1 f().", "name": "f", "group": true, "kind": "rust:function", "src": "core:identity"}));
    // A gap's provenance and fields follow its kind.
    schemas.assert_invalid("gap", &json!({"gap": "position-out-of-range", "file": "a.rs", "count": 1, "src": "adapter:x/syntax"}));
    schemas.assert_invalid("gap", &json!({"gap": "position-out-of-range", "file": "a.rs", "count": 1, "layer": "calls", "src": "adapter:x/syntax"}));
    schemas.assert_invalid("gap", &json!({"gap": "position-out-of-range", "file": "a.rs", "count": 1, "layer": "syntax", "src": "scip:x"}));
    schemas.assert_invalid("gap", &json!({"gap": "overlapping-bodies", "file": "a.rs", "keys": ["cargo:d:f()."], "src": "core:reference-in-body"}));
    schemas.assert_invalid("gap", &json!({"gap": "overlapping-bodies", "file": "a.rs", "keys": ["cargo:d:f().", "cargo:d:f()."], "src": "core:reference-in-body"}));
    schemas.assert_invalid("gap", &json!({"gap": "overlapping-bodies", "file": "a.rs", "keys": ["cargo:d:f().", "cargo:d:g()."], "src": "scip:x"}));
    schemas.assert_invalid("gap", &json!({"gap": "symbol-collision", "keys": ["cargo:d:f().", "cargo:d:f().~1", "cargo:d:f().~2"], "src": "scip:x"}));
    // Closed enumerations are closed.
    schemas.assert_invalid(
        "gap",
        &json!({"gap": "something-new", "src": "core:identity"}),
    );
    schemas.assert_invalid(
        "entity",
        &json!({"key": "cargo:d:k.", "role": "widget", "name": "n", "virtual": true, "src": "core:containment"}),
    );
    // Paths are relative and normalised; ranges have four coordinates.
    schemas.assert_invalid(
        "file",
        &json!({"path": "/abs/a.rs", "bytes": 1, "lines": 1, "sha256": "0".repeat(64)}),
    );
    schemas.assert_invalid(
        "file",
        &json!({"path": "a/../b.rs", "bytes": 1, "lines": 1, "sha256": "0".repeat(64)}),
    );
    schemas.assert_invalid(
        "syntax-fact",
        &json!({"anchor": {"file": "a.rs", "line": 1, "col": 0}, "body": [1, 2, 3]}),
    );
    // A diagnostic code is a short identifier, not a sentence.
    schemas.assert_invalid("adapter-result", &json!({"contract": "0.3", "layers": {"base": {"status": "failed", "diagnostics": [{"code": "Could not run"}]}}}));
    // A version is two integers.
    schemas.assert_invalid("adapter-manifest", &json!({"contract": "0.1.0", "name": "x", "version": "1", "languages": ["go"], "position_encoding": "utf-8", "layers": ["base"]}));
}

#[test]
fn a_skipped_file_gap_has_exactly_its_fields() {
    let schemas = Schemas::load();
    for layer in ["base", "syntax", "calls"] {
        let gap = to_value(&skipped_file(layer));
        schemas.assert_valid("gap", &gap);
        let mut extra = gap.clone();
        extra["added_by_a_later_minor"] = json!(true);
        schemas.assert_valid("gap", &extra);
        for (field, value) in [
            ("range", json!([0, 0, 0, 1])),
            ("count", json!(1)),
            ("keys", json!(["cargo:demo:a/f()."])),
            ("anchor", json!({"file": "a.rs", "line": 0, "col": 0})),
            ("detail", json!("reported-failed")),
        ] {
            let mut forbidden = gap.clone();
            forbidden[field] = value;
            schemas.assert_invalid("gap", &forbidden);
        }
        for field in ["file", "layer", "code"] {
            let mut missing = gap.clone();
            missing.as_object_mut().expect("an object").remove(field);
            schemas.assert_invalid("gap", &missing);
        }
        for other in ["base", "syntax", "calls"]
            .into_iter()
            .filter(|o| *o != layer)
        {
            let mut disagreeing = gap.clone();
            disagreeing["layer"] = json!(other);
            schemas.assert_invalid("gap", &disagreeing);
        }
    }
}

#[test]
fn a_layer_diagnostic_gap_has_exactly_its_fields() {
    let schemas = Schemas::load();
    let layers = ["base", "syntax", "calls", "build"];
    for layer in layers {
        let gap = to_value(&layer_diagnostic(layer));
        schemas.assert_valid("gap", &gap);
        for (field, value) in [
            ("file", json!("src/a.rs")),
            ("range", json!([0, 0, 0, 1])),
            ("count", json!(1)),
            ("keys", json!(["cargo:demo:a/f()."])),
            ("target", json!("cargo:demo:lib:demo")),
            ("anchor", json!({"file": "a.rs", "line": 0, "col": 0})),
            ("detail", json!("reported-failed")),
        ] {
            let mut forbidden = gap.clone();
            forbidden[field] = value;
            schemas.assert_invalid("gap", &forbidden);
        }
        for field in ["layer", "scope", "code"] {
            let mut missing = gap.clone();
            missing.as_object_mut().expect("an object").remove(field);
            schemas.assert_invalid("gap", &missing);
        }
        for other in layers.into_iter().filter(|o| *o != layer) {
            let mut disagreeing = gap.clone();
            disagreeing["layer"] = json!(other);
            schemas.assert_invalid("gap", &disagreeing);
        }
        for src in ["core:identity", "scip:rust-analyzer"] {
            let mut derived = gap.clone();
            derived["src"] = json!(src);
            schemas.assert_invalid("gap", &derived);
        }
    }
}

#[test]
fn only_what_an_adapter_reported_about_a_layer_names_the_base_layer() {
    let schemas = Schemas::load();
    for gap in gap_of_every_kind() {
        let mut row = to_value(&gap);
        let kind = row["gap"].clone();
        row["src"] = json!("adapter:x/base");
        if row.get("layer").is_some() {
            row["layer"] = json!("base");
        }
        if kind == json!("skipped-file") || kind == json!("layer-diagnostic") {
            schemas.assert_valid("gap", &row);
        } else {
            schemas.assert_invalid("gap", &row);
        }
    }
    let mut relation = to_value(&relation(Rel::Ref));
    relation["src"] = json!("adapter:x/base");
    schemas.assert_invalid("relation", &relation);
    schemas.assert_invalid(
        "syntax",
        &json!({"key": "cargo:demo:a/f().", "src": "adapter:x/base"}),
    );
    schemas.assert_invalid(
        "entity",
        &json!({"key": "cargo:d:k.", "role": "module", "name": "k", "virtual": true, "src": "adapter:x/base"}),
    );
}
