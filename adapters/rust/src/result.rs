use crate::calls::Outcome;
use crate::index::Indexer;
use gosanja_schema::contract::{
    AdapterManifest, AdapterResult, CONTRACT_VERSION, Diagnostic, LayerRequest, LayerResult,
    LayerStatus, RESULT_FILE, Requirement,
};
use gosanja_schema::position::PositionEncoding;
use gosanja_schema::snapshot::Tool;
use std::{collections::BTreeMap, fs::File, io, path::Path};

/// What the adapter says about itself. It needs `cargo` on the host, and the indexer too when
/// that is a program of the host's.
pub fn manifest(indexer: Indexer) -> AdapterManifest {
    let tools: &[&str] = match indexer {
        Indexer::Embedded => &["cargo"],
        Indexer::Program => &["rust-analyzer", "cargo"],
    };
    AdapterManifest {
        contract: CONTRACT_VERSION.to_string(),
        name: "rust".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        languages: vec!["rust".into()],
        position_encoding: PositionEncoding::Utf32,
        layers: LayerRequest::ALL.iter().collect(),
        requires: Some(
            tools
                .iter()
                .map(|name| Requirement {
                    tool: (*name).into(),
                    version: None,
                })
                .collect(),
        ),
        markers: Some(vec!["Cargo.toml".into()]),
    }
}
pub struct Problem {
    pub code: &'static str,
    pub detail: String,
}
impl Problem {
    pub fn new(code: &'static str, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
        }
    }
}
pub fn failed(code: &str) -> LayerResult {
    LayerResult {
        status: LayerStatus::Failed,
        diagnostics: Some(vec![Diagnostic {
            code: code.into(),
            message: None,
        }]),
        skipped: None,
        merged: None,
    }
}
/// What the requested layers gave.
pub struct Layers {
    pub base: Result<(), Problem>,
    pub syntax: Option<LayerResult>,
    pub calls: Option<Outcome>,
    pub build: Option<LayerResult>,
}

pub fn publish(out: &Path, layers: Layers, mut tools: Vec<Tool>) -> io::Result<()> {
    let Layers {
        base,
        syntax,
        calls,
        build,
    } = layers;
    let base = match base {
        Ok(()) => LayerResult {
            status: LayerStatus::Ok,
            diagnostics: None,
            skipped: None,
            merged: None,
        },
        Err(p) => {
            eprintln!("{}", p.code);
            if !p.detail.is_empty() {
                eprintln!("{}", p.detail);
            }
            failed(p.code)
        }
    };
    let mut entries = BTreeMap::from([("base".into(), base)]);
    if let Some(syntax) = syntax {
        entries.insert("syntax".into(), syntax);
    }
    if let Some(build) = build {
        entries.insert("build".into(), build);
    }
    let builds = calls.and_then(|calls| {
        if let Some(version) = calls.rustc {
            tools.push(Tool {
                name: "rustc".into(),
                version,
            });
        }
        entries.insert("calls".into(), calls.layer);
        calls.builds
    });
    let result = AdapterResult {
        contract: CONTRACT_VERSION.to_string(),
        layers: entries,
        tools: (!tools.is_empty()).then_some(tools),
        builds,
    };
    serde_json::to_writer(File::create(out.join(RESULT_FILE))?, &result)?;
    Ok(())
}
