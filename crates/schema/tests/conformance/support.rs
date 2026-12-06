use std::fs;
use std::path::{Path, PathBuf};

use gosanja_schema::contract::Anchor;
use gosanja_schema::position::Range;
use gosanja_schema::snapshot::{BuildContext, OutlineKind, OutlineNode};
use jsonschema::{Registry, Validator};
use serde_json::{Value, json};

const BASE: &str = "https://gosanja.invalid/schema/";

pub(super) fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub(super) struct Schemas {
    registry: Registry<'static>,
}

impl Schemas {
    pub(super) fn load() -> Self {
        let dir = repository().join("spec/schema");
        let mut registry = Registry::new();
        let mut count = 0;
        for entry in fs::read_dir(&dir).expect("spec/schema exists") {
            let path = entry.expect("readable directory entry").path();
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .expect("schema file names are UTF-8")
                .to_owned();
            let text = fs::read_to_string(&path).expect("schema file is readable");
            let schema: Value = serde_json::from_str(&text).expect("schema file is JSON");
            registry = registry
                .add(format!("{BASE}{name}"), schema)
                .expect("schema registers");
            count += 1;
        }
        assert_eq!(count, 23, "the specification names twenty-three schemas");
        Self {
            registry: registry
                .prepare()
                .expect("every reference between schemas resolves"),
        }
    }

    pub(super) fn validator(&self, name: &str) -> Validator {
        jsonschema::options()
            .with_registry(&self.registry)
            .build(&json!({"$ref": format!("{BASE}{name}.schema.json")}))
            .expect("schema compiles")
    }

    pub(super) fn assert_valid(&self, name: &str, value: &Value) {
        let validator = self.validator(name);
        let errors: Vec<String> = validator
            .iter_errors(value)
            .map(|e| format!("{e} at {}", e.instance_path()))
            .collect();
        assert!(
            errors.is_empty(),
            "{name}: {value} should be valid, got {errors:?}"
        );
    }

    pub(super) fn assert_invalid(&self, name: &str, value: &Value) {
        assert!(
            !self.validator(name).is_valid(value),
            "{name}: {value} should be invalid"
        );
    }
}

pub(super) fn to_value<T: serde::Serialize>(row: &T) -> Value {
    serde_json::to_value(row).expect("row serialises")
}

pub(super) fn anchor(col: Option<u32>, name: Option<&str>) -> Anchor {
    Anchor {
        file: "src/views.rs".into(),
        line: 2,
        col,
        name: name.map(str::to_owned),
    }
}

pub(super) fn outline() -> Vec<OutlineNode> {
    vec![OutlineNode {
        k: OutlineKind::Branch,
        detail: Some("if".into()),
        range: Range::new(3, 4, 7, 5),
        callee: None,
        tag: None,
        name: None,
        target: None,
        directives: None,
        children: Some(vec![
            OutlineNode {
                k: OutlineKind::Call,
                detail: None,
                range: Range::new(4, 8, 4, 15),
                callee: Some(Range::new(4, 8, 4, 13)),
                tag: None,
                name: None,
                target: None,
                directives: None,
                children: None,
            },
            OutlineNode {
                k: OutlineKind::Opaque,
                detail: Some("macro".into()),
                range: Range::new(6, 8, 6, 30),
                callee: None,
                tag: None,
                name: None,
                target: None,
                directives: None,
                children: None,
            },
        ]),
    }]
}

pub(super) fn build(id: &str) -> BuildContext {
    BuildContext {
        id: id.into(),
        toolchain: Some("rustc 1.99.1".into()),
        target: Some("x86_64-unknown-linux-gnu".into()),
        profile: Some("debug".into()),
        features: Some(vec!["default".into()]),
    }
}
