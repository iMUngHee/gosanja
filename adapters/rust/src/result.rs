use crate::calls::Outcome;
use crate::index::Indexer;
use gosanja_schema::contract::{
    AdapterManifest, AdapterResult, CONTRACT_VERSION, Diagnostic, LayerRequest, LayerResult,
    LayerStatus, RESULT_FILE, Requirement, SkippedFile,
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
        selects: matches!(indexer, Indexer::Embedded)
            .then(|| vec![gosanja_schema::contract::Selectable::Target]),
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
/// What a run has to report beside its layers' outcomes.
#[derive(Debug, Default)]
pub struct Record {
    pub context: Option<gosanja_schema::snapshot::Context>,
    pub inactive: Vec<gosanja_schema::position::Site>,
    pub skipped: Vec<SkippedFile>,
    /// The tools that were run.
    pub tools: Vec<Tool>,
    /// What is to be said about the base layer when it is `ok`.
    pub notes: Vec<Diagnostic>,
}

impl Record {
    /// Adds a row for each of `files`, of which the base layer lacks some or all, with `code`.
    pub fn skip(&mut self, files: impl IntoIterator<Item = String>, code: &str) {
        self.skipped
            .extend(files.into_iter().map(|file| SkippedFile {
                file,
                code: code.into(),
            }));
    }

    /// Adds a note by its code, and says it on stderr with `message`. The result holds the
    /// code alone, as it does for a layer that failed.
    pub fn note(&mut self, code: &str, message: &str) {
        eprintln!("{code}: {message}");
        self.notes.push(Diagnostic {
            code: code.into(),
            message: None,
        });
    }
}

/// What the requested layers gave.
pub struct Layers {
    pub base: Result<(), Problem>,
    pub syntax: Option<LayerResult>,
    pub calls: Option<Outcome>,
    pub build: Option<LayerResult>,
}

pub fn publish(out: &Path, layers: Layers, record: Record) -> io::Result<()> {
    let Record {
        mut tools,
        notes,
        context,
        skipped,
        inactive,
    } = record;
    let Layers {
        base,
        syntax,
        calls,
        build,
    } = layers;
    let base = match base {
        Ok(()) => LayerResult {
            status: LayerStatus::Ok,
            diagnostics: (!notes.is_empty()).then_some(notes),
            skipped: (!skipped.is_empty()).then_some(skipped),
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
        context,
        builds,
        inactive: (!inactive.is_empty()).then_some(inactive),
        unresolved_modules: None,
    };
    serde_json::to_writer(File::create(out.join(RESULT_FILE))?, &result)?;
    Ok(())
}
