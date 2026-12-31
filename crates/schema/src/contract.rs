//! What an adapter prints and writes, as specified in `spec/adapter-contract.md`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::position::{PositionEncoding, Range, Site};
use crate::snapshot::{
    BuildContext, Context, FileTest, KeyStability, Mechanism, OutlineNode, Resolution, TargetRoot,
    Tool,
};

/// Adapter contract version this crate reads and writes.
pub const CONTRACT_VERSION: crate::compat::Version = crate::compat::Version::new(0, 9);

/// File name of the result an adapter writes into its output directory.
pub const RESULT_FILE: &str = "result.json";

/// The environment variable that names a directory of the adapter's own where it may keep
/// reusable work between runs. The engine sets it only when the user names a cache.
pub const CACHE_VARIABLE: &str = "GOSANJA_CACHE_DIR";

/// `resolved`, an answer of `Path::canonicalize`, as an adapter's tools spell the path.
///
/// Windows answers `\\?\C:\dir`. Cargo and compilers name the files of that directory
/// `C:\dir\file`, which does not start with it, and neither a POSIX shell nor MinGW's `gcc` can
/// open it. So a path on a drive starts with the drive's letter. Every other path stays as it
/// is, as all do on other platforms.
#[must_use]
pub fn plain_path(resolved: PathBuf) -> PathBuf {
    let on_drive = resolved
        .to_str()
        .and_then(|path| path.strip_prefix(r"\\?\"))
        .map(Path::new)
        .filter(|path| path.is_absolute())
        .map(Path::to_owned);
    on_drive.unwrap_or(resolved)
}

/// A layer an adapter can produce.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LayerName {
    /// Definitions, references and relationships, as a SCIP index.
    Base,
    /// Syntactic facts.
    Syntax,
    /// Call evidence.
    Calls,
    /// Build targets, file membership and file-level test code.
    Build,
    /// A value from a newer minor.
    #[serde(other)]
    Unknown,
}

impl LayerName {
    /// Name used by the adapter protocol.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Syntax => "syntax",
            Self::Calls => "calls",
            Self::Build => "build",
            Self::Unknown => "unknown",
        }
    }
}

/// Requested layers. The base layer is always included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerRequest {
    syntax: bool,
    calls: bool,
    build: bool,
}

impl LayerRequest {
    /// Ask for every known layer.
    pub const ALL: Self = Self {
        syntax: true,
        calls: true,
        build: true,
    };

    /// Check whether the request includes this layer.
    #[must_use]
    pub const fn contains(self, layer: LayerName) -> bool {
        match layer {
            LayerName::Base => true,
            LayerName::Syntax => self.syntax,
            LayerName::Calls => self.calls,
            LayerName::Build => self.build,
            LayerName::Unknown => false,
        }
    }

    /// Requested layers in protocol argument order.
    pub fn iter(self) -> impl Iterator<Item = LayerName> {
        [
            LayerName::Base,
            LayerName::Syntax,
            LayerName::Calls,
            LayerName::Build,
        ]
        .into_iter()
        .filter(move |&layer| self.contains(layer))
    }
}

impl std::str::FromStr for LayerRequest {
    type Err = String;

    fn from_str(list: &str) -> Result<Self, Self::Err> {
        let mut base = false;
        let mut request = Self {
            syntax: false,
            calls: false,
            build: false,
        };
        for name in list.split(',') {
            let selected = match name {
                "base" => &mut base,
                "syntax" => &mut request.syntax,
                "calls" => &mut request.calls,
                "build" => &mut request.build,
                _ => return Err(format!("unknown layer {name:?}")),
            };
            if *selected {
                return Err(format!("duplicate layer {name:?}"));
            }
            *selected = true;
        }
        if !base {
            return Err(format!("layer list {list:?} must include \"base\""));
        }
        Ok(request)
    }
}

/// The build a run is asked to show. What is left out, the adapter decides.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildSelection {
    target: Option<String>,
    features: Option<Vec<String>>,
}

impl BuildSelection {
    /// Reads the values of the options `--target` and `--features`, the latter a comma-separated
    /// list.
    ///
    /// # Errors
    /// Reports a value that no build context can hold, and a feature given twice.
    pub fn parse(target: Option<&str>, features: Option<&str>) -> Result<Self, String> {
        if let Some(name) = target.filter(|name| !Context::is_target(name)) {
            return Err(format!("invalid target {name:?}"));
        }
        let features = features
            .map(|list| {
                let mut names: Vec<_> = list.split(',').map(str::to_owned).collect();
                if let Some(name) = names.iter().find(|name| !Context::is_feature(name)) {
                    return Err(format!("invalid feature {name:?} in {list:?}"));
                }
                names.sort();
                if let Some([name, ..]) = names.windows(2).find(|pair| pair[0] == pair[1]) {
                    return Err(format!("duplicate feature {name:?}"));
                }
                Ok(names)
            })
            .transpose()?;
        Ok(Self {
            target: target.map(str::to_owned),
            features,
        })
    }

    /// The options in protocol order, with their values.
    pub fn options(&self) -> impl Iterator<Item = (Selectable, String)> {
        let target = self.target.clone().map(|name| (Selectable::Target, name));
        let features = self.features.as_ref().map(|names| names.join(","));
        target
            .into_iter()
            .chain(features.map(|list| (Selectable::Features, list)))
    }

    /// Whether a run that reports `context` showed the selected build.
    #[must_use]
    pub fn matches(&self, context: Option<&Context>) -> bool {
        let Some(context) = context else {
            return *self == Self::default();
        };
        self.target.as_ref().is_none_or(|t| *t == context.target)
            && self
                .features
                .as_ref()
                .is_none_or(|names| *names == context.features)
    }
}

/// A part of the build that an adapter lets the caller choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Selectable {
    /// The target platform, `--target`.
    Target,
    /// Features, tags or flags, `--features`.
    Features,
    /// A value from a newer minor.
    #[serde(other)]
    Unknown,
}

impl Selectable {
    /// The option of `index` that carries the choice.
    #[must_use]
    pub const fn option(self) -> &'static str {
        match self {
            Self::Target => "--target",
            Self::Features => "--features",
            Self::Unknown => "--unknown",
        }
    }
}

/// What `describe` prints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterManifest {
    /// Contract version the adapter speaks, `major.minor`.
    pub contract: String,
    /// Adapter name: lower case letters, digits and `-`.
    pub name: String,
    /// The adapter's own version.
    pub version: String,
    /// Languages the adapter handles, lower case.
    pub languages: Vec<String>,
    /// Unit of every column in the adapter's side-car files.
    pub position_encoding: PositionEncoding,
    /// Layers the adapter can produce; always includes `base`.
    pub layers: Vec<LayerName>,
    /// External tools needed at run time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires: Option<Vec<Requirement>>,
    /// File names whose presence in a project root makes the adapter a candidate for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markers: Option<Vec<String>>,
    /// Parts of the build that `index` lets the caller choose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selects: Option<Vec<Selectable>>,
}

/// An external tool an adapter needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Requirement {
    pub tool: String,
    /// Version requirement, in the tool's own terms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// `result.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterResult {
    /// Contract version, as in the manifest.
    pub contract: String,
    /// One entry per layer the adapter reports on, keyed by layer name.
    pub layers: BTreeMap<String, LayerResult>,
    /// The build whose files the base, syntax and build layers show.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<Context>,
    /// Build contexts actually used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub builds: Option<Vec<BuildContext>>,
    /// Tools that were run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<Tool>>,
    /// Regions of indexed files left out of this build by the language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inactive: Option<Vec<Site>>,
    /// Written module specifiers the base layer's resolver could not resolve.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unresolved_modules: Option<Vec<Site>>,
}

/// Outcome of one layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayerResult {
    /// Whether the layer was produced.
    pub status: LayerStatus,
    /// What went wrong, or what was skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<Vec<Diagnostic>>,
    /// Files the layer was meant to cover and could not process.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped: Option<Vec<SkippedFile>>,
    /// On the base entry: SCIP symbols whose definitions at several sites declare one entity,
    /// sorted by bytes, each once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged: Option<Vec<String>>,
}

/// The code of a syntax layer's skipped file whose test rows are missing. Its syntax rows and the
/// attributes on them are not affected.
pub const TEST_ROWS_INCOMPLETE: &str = "test-rows-incomplete";

/// A file a layer could not process.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SkippedFile {
    /// Path relative to the scope root.
    pub file: String,
    /// Why, as a diagnostic code.
    pub code: String,
}

/// Whether a layer was produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LayerStatus {
    /// The layer's file was written.
    Ok,
    /// The layer could not be produced.
    Failed,
    /// A value from a newer minor.
    #[serde(other)]
    Unknown,
}

/// A problem an adapter reports as data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    /// Names the kind of problem; matches `^[a-z][a-z0-9-]{0,63}$`.
    pub code: String,
    /// Free text for a human; never stored in a snapshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Points at a definition by the position of its name token.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Anchor {
    /// Path relative to the scope root.
    pub file: String,
    /// Zero-based line of the name token.
    pub line: u32,
    /// Start column of the name token, in the adapter's position encoding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col: Option<u32>,
    /// The definition's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// A row of an adapter's `syntax.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyntaxFact {
    /// The definition described.
    pub anchor: Anchor,
    /// The whole definition, first token to last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Range>,
    /// Visibility as written in the source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<String>,
    /// Keywords on the definition, in source order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qualifiers: Option<Vec<String>>,
    /// Attributes directly on the definition, in source order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attributes: Option<Vec<String>>,
    /// Prologue directives, in source order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directives: Option<Vec<String>>,
    /// Control-flow outline of the body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<Vec<OutlineNode>>,
}

/// The evidence a test row gives for its definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ItemTest {
    /// The language's built-in test or benchmark, proven at its expansion site.
    Attribute,
    /// Its own gate excludes it from every non-test compilation.
    Cfg,
    /// A value from a newer minor.
    #[serde(other)]
    Unknown,
}

/// A test row of an adapter's `syntax.jsonl`, marked by `"row": "test"`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestRow {
    /// Always `test`.
    pub row: String,
    /// The definition the evidence is about.
    pub anchor: Anchor,
    /// The evidence.
    pub test: ItemTest,
}

/// Source name or key stability attached to an exact definition anchor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentityFact {
    /// Always `identity`.
    pub row: String,
    /// The definition the evidence is about.
    pub anchor: Anchor,
    /// The name the source declares.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Evidence about the stability of the definition's key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_stability: Option<KeyStability>,
}

/// Written import tokens in one source file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportFact {
    /// Always `imports`.
    pub row: String,
    /// Source file.
    pub file: String,
    /// Exact token ranges.
    pub sites: Vec<Range>,
}

/// Written component tag tokens in one source file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderFact {
    /// Always `renders`.
    pub row: String,
    /// Source file.
    pub file: String,
    /// Exact opening tag-name ranges and their selected value symbols.
    pub sites: Vec<RenderSite>,
}

/// An opening tag token and the raw SCIP symbol of its value reference.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RenderSite {
    /// Exact tag-name range in the manifest's position unit.
    pub range: Range,
    /// Global SCIP symbol to match at that range.
    pub symbol: String,
}

/// Written tokens from one implementation block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImplFact {
    /// Always `impl`.
    pub row: String,
    /// Source file.
    pub file: String,
    /// From the impl keyword through the closing brace.
    pub extent: Range,
    /// Exact name ranges of direct members.
    pub members: Vec<Range>,
    /// Final token of the self type path, when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub self_type: Option<Range>,
    /// Final token of the implemented trait path, when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trait_type: Option<Range>,
}

/// One line of an adapter's `syntax.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyntaxLine {
    /// Syntactic facts about a definition.
    Fact(SyntaxFact),
    /// Test evidence about a definition.
    Test(TestRow),
    /// Identity evidence about a definition.
    Identity(IdentityFact),
    /// Import token candidates in one file.
    Imports(ImportFact),
    /// Component tag token candidates in one file.
    Renders(RenderFact),
    /// Header and member token candidates in one impl block.
    Impl(ImplFact),
}

impl Serialize for SyntaxLine {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Fact(fact) => fact.serialize(serializer),
            Self::Test(test) => test.serialize(serializer),
            Self::Identity(fact) => fact.serialize(serializer),
            Self::Imports(imports) => imports.serialize(serializer),
            Self::Renders(renders) => renders.serialize(serializer),
            Self::Impl(block) => block.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for SyntaxLine {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        match value.get("row").and_then(serde_json::Value::as_str) {
            Some("identity") => serde_json::from_value(value).map(Self::Identity),
            Some("imports") => serde_json::from_value(value).map(Self::Imports),
            Some("renders") => serde_json::from_value(value).map(Self::Renders),
            Some("impl") => serde_json::from_value(value).map(Self::Impl),
            _ if value.get("row").is_some() => serde_json::from_value(value).map(Self::Test),
            _ => serde_json::from_value(value).map(Self::Fact),
        }
        .map_err(serde::de::Error::custom)
    }
}

/// A row of an adapter's `build.jsonl`, told apart by `row`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "row", rename_all = "kebab-case")]
pub enum BuildRow {
    /// A build target.
    Target(TargetFact),
    /// Build facts of one source file.
    File(FileFact),
}

/// A build target as an adapter states it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetFact {
    /// Unique in the layer.
    pub key: String,
    /// Lower-case word from an open set.
    pub kind: String,
    /// The adapter's name for the target.
    pub name: String,
    /// The target's root, when the adapter can name one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<TargetRoot>,
    /// Features the target needs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_features: Option<Vec<String>>,
    /// Set when the target is built only for tests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test: Option<bool>,
}

/// Build facts of one source file as an adapter states them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileFact {
    /// Path relative to the scope root.
    pub file: String,
    /// Targets proven to include the file, sorted, distinct.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub targets: Option<Vec<String>>,
    /// Every compilation that read the file was a test compilation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test: Option<FileTest>,
    /// The file's build constraint as written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constraint: Option<String>,
}

/// A row of an adapter's `calls.jsonl`: one observation of a call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallEvidence {
    /// The calling definition.
    pub caller: Anchor,
    /// The called definition.
    pub callee: Anchor,
    /// How control reaches the callee.
    pub mechanism: Mechanism,
    /// How far the target was established; never `declared`.
    pub resolution: Resolution,
    /// Where the call was observed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<CallSite>,
    /// Id of a build context in `result.json`.
    pub build: String,
}

/// Where a call was observed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallSite {
    /// Path relative to the scope root.
    pub file: String,
    /// Zero-based line.
    pub line: u32,
    /// Column, in the adapter's position encoding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col: Option<u32>,
}

#[cfg(test)]
mod tests {
    use super::{BuildSelection, Context, LayerName, LayerRequest, Selectable, plain_path};

    #[test]
    fn a_build_selection_reads_only_what_a_context_can_hold() {
        let selection = BuildSelection::parse(Some("aix-ppc64"), Some("selfupdate,_x,debug"));
        let options: Vec<_> = selection.expect("a selection").options().collect();
        assert_eq!(
            options,
            [
                (Selectable::Target, "aix-ppc64".to_owned()),
                (Selectable::Features, "_x,debug,selfupdate".to_owned())
            ]
        );
        for target in ["", "-x", "linux/amd64", "a b", "é"] {
            assert!(
                BuildSelection::parse(Some(target), None).is_err(),
                "{target:?}"
            );
        }
        for features in ["", ",", "a,", "a b", "-tags", "__a", "a,b,a", "!a"] {
            assert!(
                BuildSelection::parse(None, Some(features)).is_err(),
                "{features:?}"
            );
        }
    }

    #[test]
    fn a_selection_matches_the_context_in_what_it_names() {
        let context = |target: &str, features: &[&str]| Context {
            target: target.to_owned(),
            features: features.iter().map(|&name| name.to_owned()).collect(),
        };
        let linux = context("linux-amd64", &["debug"]);
        for (target, features, reported, matches) in [
            (None, None, None, true),
            (None, None, Some(&linux), true),
            (Some("linux-amd64"), None, Some(&linux), true),
            (Some("linux-amd64"), Some("debug"), Some(&linux), true),
            (Some("linux-arm64"), None, Some(&linux), false),
            (None, Some("debug,fuse"), Some(&linux), false),
            (Some("linux-amd64"), None, None, false),
        ] {
            let selection = BuildSelection::parse(target, features).expect("a selection");
            assert_eq!(
                selection.matches(reported),
                matches,
                "{target:?} {features:?} {reported:?}"
            );
        }
    }

    #[test]
    fn only_a_verbatim_path_on_a_windows_drive_is_spelled_anew() {
        let drive = if cfg!(windows) {
            r"C:\dir\file"
        } else {
            r"\\?\C:\dir\file"
        };
        for (resolved, plain) in [
            (r"\\?\C:\dir\file", drive),
            (r"C:\dir\file", r"C:\dir\file"),
            (r"\\?\UNC\server\share\file", r"\\?\UNC\server\share\file"),
            (r"\\?\Volume{0}\file", r"\\?\Volume{0}\file"),
            ("/dir/file", "/dir/file"),
        ] {
            assert_eq!(plain_path(resolved.into()).to_str(), Some(plain));
        }
    }

    #[test]
    fn layer_arguments_use_the_manifest_spellings() {
        let layers = [
            LayerName::Base,
            LayerName::Syntax,
            LayerName::Calls,
            LayerName::Build,
            LayerName::Unknown,
        ];
        assert_eq!(
            layers.map(LayerName::as_str),
            ["base", "syntax", "calls", "build", "unknown"]
        );
        for layer in layers {
            assert_eq!(serde_json::to_value(layer).unwrap(), layer.as_str());
        }
    }

    #[test]
    fn requests_include_base_and_list_each_selected_layer_in_order() {
        for (list, expected) in [
            ("base", &[LayerName::Base][..]),
            ("syntax,base", &[LayerName::Base, LayerName::Syntax][..]),
            ("calls,base", &[LayerName::Base, LayerName::Calls][..]),
            (
                "calls,syntax,base",
                &[LayerName::Base, LayerName::Syntax, LayerName::Calls][..],
            ),
            ("build,base", &[LayerName::Base, LayerName::Build][..]),
            (
                "build,calls,syntax,base",
                &[
                    LayerName::Base,
                    LayerName::Syntax,
                    LayerName::Calls,
                    LayerName::Build,
                ][..],
            ),
        ] {
            let request = list.parse::<LayerRequest>().unwrap();
            assert_eq!(request.iter().collect::<Vec<_>>(), expected);
            assert!(!request.contains(LayerName::Unknown));
        }
        assert_eq!(
            LayerRequest::ALL,
            "base,syntax,calls,build".parse::<LayerRequest>().unwrap()
        );
        for list in [
            "syntax",
            "base,base",
            "base,graph",
            "base,build,build",
            "base,",
            "base, syntax",
            "",
        ] {
            assert!(list.parse::<LayerRequest>().is_err(), "{list:?}");
        }
    }
}
