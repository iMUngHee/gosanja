//! Rows of a snapshot, as specified in `spec/snapshot.md`.
//!
//! Field order in each struct is the order in which the engine writes the fields.

use serde::{Deserialize, Serialize};

mod body;
pub use body::{EntityBody, innermost_body, owning_bodies};
mod composite;
pub use composite::{
    CompositeIssue, CompositeRows, SnapshotTable, check_composite, declaration_candidates,
};

use crate::position::{Range, Site};

mod scope;
pub use scope::{scope_contains_file, scope_id, scoped_key, split_scoped_key};

/// Value of `format` in `manifest.json`; marks a directory as an engine-written snapshot.
pub const FORMAT: &str = "gosanja-snapshot";

/// Snapshot schema version for an ordinary single-adapter or direct SCIP graph.
pub const SCHEMA_VERSION: crate::compat::Version = crate::compat::Version::new(0, 11);

/// Snapshot schema version for a graph composed from several adapter scopes.
pub const COMPOSITE_SCHEMA_VERSION: crate::compat::Version = crate::compat::Version::new(0, 12);

/// The versions before [`SCHEMA_VERSION`] and [`COMPOSITE_SCHEMA_VERSION`]. Their scopes have no
/// [`Scope::context`], which is optional, so that a reader of the current ones reads them too.
pub const PREVIOUS_SCHEMA_VERSION: crate::compat::Version = crate::compat::Version::new(0, 9);
/// See [`PREVIOUS_SCHEMA_VERSION`].
pub const PREVIOUS_COMPOSITE_SCHEMA_VERSION: crate::compat::Version =
    crate::compat::Version::new(0, 10);

/// The current reader admits every implemented snapshot profile.
///
/// # Errors
/// Returns the ordinary version refusal for any other unsupported profile.
pub fn accept_version(
    reader: crate::compat::Version,
    writer: crate::compat::Version,
) -> Result<crate::compat::Acceptance, crate::compat::Refusal> {
    use crate::compat::{self, Acceptance};
    match (reader, writer) {
        (
            COMPOSITE_SCHEMA_VERSION,
            SCHEMA_VERSION | PREVIOUS_SCHEMA_VERSION | PREVIOUS_COMPOSITE_SCHEMA_VERSION,
        ) => Ok(Acceptance::Full),
        _ => compat::accept(reader, writer),
    }
}

impl Manifest {
    /// Whether the manifest uses the ownership rules of the composite profile.
    #[must_use]
    pub fn is_composite(&self) -> bool {
        matches!(
            self.schema.parse(),
            Ok(COMPOSITE_SCHEMA_VERSION | PREVIOUS_COMPOSITE_SCHEMA_VERSION)
        )
    }
}

/// `manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// Always [`FORMAT`].
    pub format: String,
    /// Snapshot schema version, `major.minor`.
    pub schema: String,
    /// The engine that wrote the snapshot.
    pub tool: Tool,
    /// Display information about the project.
    pub project: Project,
    /// One entry per indexed scope, in path order.
    pub scopes: Vec<Scope>,
    /// Number of rows per file.
    pub counts: Counts,
}

/// A named tool with its version.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Tool {
    pub name: String,
    /// Tool version, as the tool states it.
    pub version: String,
}

/// Display information about the indexed project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    /// A display name; it carries no identity.
    pub name: String,
}

/// One indexed scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scope {
    /// Stable ID of the declared adapter and path, required in a composite graph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Adapter selected for this scope, including one that could not be run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_adapter: Option<String>,
    /// Scope root relative to the project root, or `.`.
    pub path: String,
    /// The adapter that produced the inputs; absent when an index was given directly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adapter: Option<AdapterInfo>,
    /// What the scope's files were selected and read for; absent when the adapter did not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<Context>,
    /// Tools named in the metadata of the SCIP input, sorted.
    pub indexers: Vec<Tool>,
    /// State of each layer.
    pub layers: Layers,
    /// Build contexts the adapter reported, sorted by id.
    pub builds: Vec<BuildContext>,
}

impl Scope {
    /// Identity used by this scope's rows: its composite ID or its legacy root path.
    #[must_use]
    pub fn identity(&self) -> &str {
        self.id.as_deref().unwrap_or(&self.path)
    }
}

/// The adapter a scope was produced with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterInfo {
    pub name: String,
    pub version: String,
    /// Contract version the adapter speaks.
    pub contract: String,
}

/// State of the four layers of a scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layers {
    /// Definitions, references and relationships.
    pub base: LayerState,
    /// Syntactic facts.
    pub syntax: LayerState,
    /// Call evidence.
    pub calls: LayerState,
    /// Build targets, file membership and file-level test code.
    pub build: LayerState,
}

/// Whether a layer contributed to the snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LayerState {
    /// The layer was read.
    Present,
    /// The layer was not offered.
    Absent,
    /// The layer was offered and could not be used.
    Failed,
    /// The caller omitted this optional layer from its request.
    NotRequested,
    /// A value from a newer minor.
    #[serde(other)]
    Unknown,
}

/// The build whose files the base, syntax and build layers of a scope show.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Context {
    /// Target platform, as the adapter names it, for example `linux-amd64`.
    pub target: String,
    /// Features, tags or flags selected beyond the adapter's defaults, sorted, each once.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
}

impl Context {
    /// Whether an adapter's option can name this target.
    #[must_use]
    pub fn is_target(name: &str) -> bool {
        named(name, b"._-")
    }

    /// Whether a list of features can hold this name.
    #[must_use]
    pub fn is_feature(name: &str) -> bool {
        named(name.strip_prefix('_').unwrap_or(name), b"_.+/-")
    }

    /// Whether the names are ones the options can give, with the features in order, each once.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        Self::is_target(&self.target)
            && self.features.iter().all(|name| Self::is_feature(name))
            && self.features.windows(2).all(|pair| pair[0] < pair[1])
    }
}

/// ASCII letters, digits and `others`, with a letter or digit first.
fn named(name: &str, others: &[u8]) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || others.contains(&b))
}

impl std::fmt::Display for Context {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.target)?;
        if !self.features.is_empty() {
            write!(f, " with {}", self.features.join(","))?;
        }
        Ok(())
    }
}

/// What a piece of call evidence is true for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildContext {
    /// Unique within its scope; call evidence refers to it.
    pub id: String,
    /// Compiler name and version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toolchain: Option<String>,
    /// Target platform.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Build profile, for example `debug`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// Enabled features, tags or flags, sorted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub features: Option<Vec<String>>,
}

/// Row counts recorded in the manifest.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    /// Rows of `files.jsonl`.
    pub files: u64,
    /// Rows of `entities.jsonl`.
    pub entities: u64,
    /// Rows of `externals.jsonl`.
    pub externals: u64,
    /// Rows of `relations.jsonl`.
    pub relations: u64,
    /// Rows of `syntax.jsonl`.
    pub syntax: u64,
    /// Rows of `gaps.jsonl`.
    pub gaps: u64,
    /// Rows of `targets.jsonl`.
    pub targets: u64,
    /// References to local symbols, which are not recorded.
    pub dropped_local_references: u64,
}

/// A row of `files.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRow {
    /// Path relative to the project root.
    pub path: String,
    /// Scope ID of the adapter that supplied this file in a composite graph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// Language as the index names it, lower case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Length of the file in bytes.
    pub bytes: u64,
    /// Number of lines.
    pub lines: u64,
    /// SHA-256 of the file's bytes, 64 hex digits.
    pub sha256: String,
    /// Targets the build layer proved include the file, sorted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub targets: Option<Vec<String>>,
    /// The file is test code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test: Option<FileTest>,
    /// The file's build constraint as written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constraint: Option<String>,
}

/// What makes a file test code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FileTest {
    /// A test configuration of another target compiled it.
    Cfg,
    /// Every compilation that read it belongs to a test or bench target.
    Target,
    /// Its name makes it test code.
    File,
    /// A value from a newer minor.
    #[serde(other)]
    Unknown,
}

/// What makes an entity test code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EntityTest {
    /// The language's built-in test or benchmark.
    Attribute,
    /// A gate, its own or its file's.
    Cfg,
    /// Its file belongs only to test or bench targets.
    Target,
    /// Its file's name makes it test code.
    File,
    /// A value from a newer minor.
    #[serde(other)]
    Unknown,
}

impl From<FileTest> for EntityTest {
    fn from(test: FileTest) -> Self {
        match test {
            FileTest::Cfg => Self::Cfg,
            FileTest::Target => Self::Target,
            FileTest::File => Self::File,
            FileTest::Unknown => Self::Unknown,
        }
    }
}

impl From<crate::contract::ItemTest> for EntityTest {
    fn from(test: crate::contract::ItemTest) -> Self {
        match test {
            crate::contract::ItemTest::Attribute => Self::Attribute,
            crate::contract::ItemTest::Cfg => Self::Cfg,
            crate::contract::ItemTest::Unknown => Self::Unknown,
        }
    }
}

/// A target's root: a SCIP symbol, with an anchor when the symbol alone does not choose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetRoot {
    /// A global SCIP symbol.
    pub symbol: String,
    /// The root's declaration site.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<crate::contract::Anchor>,
}

/// A row of `targets.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetRow {
    /// The `path` of the scope whose build layer wrote the row.
    pub scope: String,
    /// Unique in the snapshot.
    pub key: String,
    /// Lower-case word from an open set.
    pub kind: String,
    /// The adapter's name for the target.
    pub name: String,
    /// The root, with its anchor in snapshot coordinates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<TargetRoot>,
    /// The entity the root resolved to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity: Option<String>,
    /// Features the target needs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_features: Option<Vec<String>>,
    /// Set when the target is built only for tests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test: Option<bool>,
    /// Provenance.
    pub src: String,
}

/// What a definition is, as far as the core distinguishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    /// Holds other entities: a package, module or namespace.
    Container,
    /// A type.
    Type,
    /// Something that can be called.
    Callable,
    /// A named value outside a type.
    Value,
    /// A named value inside a type: a field or a variant.
    Member,
    /// A value from a newer minor.
    #[serde(other)]
    Unknown,
}

/// Evidence that a definition's key can change when other declarations move.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KeyStability {
    /// The key depends on the declaration's position among other declarations.
    Positional,
    /// A value from a newer minor.
    #[serde(other)]
    Unknown,
}

/// A row of `entities.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityRow {
    /// Identity within the snapshot.
    pub key: String,
    /// The full SCIP symbol; absent on a container that no input names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    /// `<language>:<kind>` from the index; open set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Role; on a group row present only when all members agree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
    /// The adapter's source name when supplied, otherwise the last descriptor's name, unescaped.
    pub name: String,
    /// Provenance of a source name supplied by an adapter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_src: Option<String>,
    /// Evidence about the stability of this definition's key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_stability: Option<KeyStability>,
    /// The containing entity or group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Set on a container with no definition in the inputs.
    #[serde(default, skip_serializing_if = "is_false")]
    pub r#virtual: bool,
    /// Set on a collision group.
    #[serde(default, skip_serializing_if = "is_false")]
    pub group: bool,
    /// The group this definition belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member_of: Option<String>,
    /// Where the entity is defined; absent on virtual and group rows and on an entity
    /// declared at several sites.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub def: Option<Def>,
    /// The sites of an entity that an adapter declared at several sites, sorted by file and
    /// name range; present instead of `def`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decls: Option<Vec<Def>>,
    /// The entity is test code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test: Option<EntityTest>,
    /// Provenance.
    pub src: String,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde calls skip_serializing_if with a reference"
)]
const fn is_false(value: &bool) -> bool {
    !*value
}

impl EntityRow {
    /// Every site that defines or declares the entity: its `def`, or each of its `decls`.
    pub fn sites(&self) -> impl Iterator<Item = &Def> {
        self.def.iter().chain(self.decls.iter().flatten())
    }
}

/// Where an entity is defined, or one of the sites it is declared at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Def {
    /// A `files.jsonl` path.
    pub file: String,
    /// The name token.
    pub name: Range,
    /// The whole definition, or what the declaration at this site covers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Range>,
    /// Where `body` came from; present whenever `body` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_src: Option<String>,
}

/// A row of `externals.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalRow {
    /// Identity within the snapshot.
    pub key: String,
    /// The full SCIP symbol.
    pub symbol: String,
    /// The package the symbol belongs to.
    pub package: Package,
    /// Provenance.
    pub src: String,
}

/// The package part of a SCIP symbol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Package {
    pub manager: String,
    pub name: String,
    pub version: String,
}

/// Kind of a relation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Rel {
    /// The body of `from` refers to `to`.
    Ref,
    /// `from` calls `to`, with evidence.
    Call,
    /// `from` implements or overrides `to`.
    Implements,
    /// A virtual impl container's self type.
    ImplSelfType,
    /// A virtual impl container's implemented trait.
    ImplTrait,
    /// A value from a newer minor.
    #[serde(other)]
    Unknown,
}

/// A role supplied by base or syntax evidence for a reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RefRole {
    /// The reference is an import.
    Import,
    /// The reference writes the target.
    Write,
    /// The reference reads the target.
    Read,
    /// The reference names the component of a written element.
    Render,
    /// The reference is in generated code.
    Generated,
    /// The reference is in test code.
    Test,
    /// The reference is a forward definition.
    ForwardDefinition,
    /// A value from a newer minor.
    #[serde(other)]
    Unknown,
}

/// How control reaches a callee.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mechanism {
    /// Nothing is claimed.
    Unknown,
    /// Static dispatch.
    Static,
    /// Dispatch through an interface or trait object.
    Dynamic,
    /// A call through a function value.
    FunctionValue,
    /// A call of a closure.
    Closure,
    /// A destructor run when a value goes out of use.
    Drop,
    /// Only the scheduling of concurrent or deferred work is shown.
    Spawn,
    /// Only the resumption of suspended work is shown.
    Await,
    /// The call is in compiler-generated code.
    Generated,
    /// A value from a newer minor.
    #[serde(other, rename = "unknown-value")]
    Unrecognised,
}

/// How far the target of a call was established, weakest claim first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Resolution {
    /// The callee name is bound to this declaration; nothing is claimed about what runs.
    Declared,
    /// A target with this name exists; nothing else matched.
    NameOnly,
    /// The target is one of the implementations of the declared target.
    Hierarchy,
    /// As `Hierarchy`, and the implementing type is converted to the interface somewhere.
    CoercionFiltered,
    /// The target after generic instantiation.
    MonoInstantiated,
    /// Exactly this definition is called.
    Direct,
    /// A value from a newer minor.
    #[serde(other)]
    Unknown,
}

/// A row of `relations.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelationRow {
    /// The entity the relation starts from.
    pub from: String,
    /// An entity, a group or an external.
    pub to: String,
    /// Kind of relation.
    pub rel: Rel,
    /// Role bits; `ref` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roles: Option<Vec<RefRole>>,
    /// How control reaches the callee; `call` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mechanism: Option<Mechanism>,
    /// How far the target was established; `call` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<Resolution>,
    /// Where the relation was seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sites: Option<Vec<Site>>,
    /// Reference sites where syntax supplied the import role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syntax_import_sites: Option<Vec<Site>>,
    /// One entry per observation; `call` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<Vec<Evidence>>,
    /// Exact symbol observed in the producer's external table before cross-scope resolution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_symbol: Option<String>,
    /// Provenance.
    pub src: String,
}

/// One observation of a call.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Evidence {
    /// File the call was observed in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Zero-based line; present whenever `file` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// Start column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col: Option<u32>,
    /// `[endLine, endCol]`, when the producer gave a range.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<[u32; 2]>,
    /// Build context the observation is true for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<String>,
}

/// A row of `syntax.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyntaxRow {
    /// The entity described.
    pub key: String,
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
    /// Control-flow outline of the body; absent means not analysed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<Vec<OutlineNode>>,
    /// Provenance.
    pub src: String,
}

/// Kind of an outline node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OutlineKind {
    /// A construct that chooses between alternatives.
    Branch,
    /// One alternative of a branch.
    Arm,
    /// Any loop.
    Loop,
    /// Leaving the current flow.
    Exit,
    /// A suspension point.
    Await,
    /// Starting concurrent or deferred work.
    Spawn,
    /// A nested function body.
    Closure,
    /// A call expression.
    Call,
    /// A JSX element that renders a local closure.
    Jsx,
    /// A region the adapter could not read.
    Opaque,
    /// A value from a newer minor.
    #[serde(other)]
    Unknown,
}

/// A node of a control-flow outline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutlineNode {
    /// Node kind.
    pub k: OutlineKind,
    /// The construct in the language's own words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Extent of the construct.
    pub range: Range,
    /// The callee name token; `call` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub callee: Option<Range>,
    /// The opening tag name token; `jsx` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<Range>,
    /// The name bound to a nested function. Only closures carry this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<Range>,
    /// The name range of the local closure called or rendered within this outline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<Range>,
    /// Prologue directives of a nested function. Only closures carry this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directives: Option<Vec<String>>,
    /// Nested nodes in source order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<Self>>,
}

/// Which layer a gap concerns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Layer {
    /// Definitions, references and relationships.
    Base,
    /// Syntactic facts.
    Syntax,
    /// Call evidence.
    Calls,
    /// Build targets and file facts.
    Build,
    /// A value from a newer minor.
    #[serde(other)]
    Unknown,
}

/// What could not be established, or what an adapter noted about a layer it completed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GapKind {
    /// Several distinct definitions share one symbol.
    SymbolCollision,
    /// A document's position encoding is unspecified.
    UndecodableDocument,
    /// A document's path is not a valid path, or resolves outside the root.
    DocumentOutsideRoot,
    /// A document's file is missing or unreadable.
    SourceUnavailable,
    /// Positions fall outside their line or inside a multi-byte character.
    PositionOutOfRange,
    /// References in a file lie in no body.
    UnattributedReferences,
    /// Bodies of different entities overlap without nesting: those of one extent, or a pair.
    OverlappingBodies,
    /// The adapter does not offer an optional layer.
    MissingLayer,
    /// An optional layer failed or was malformed.
    FailedLayer,
    /// An anchor matched no definition or several.
    Unanchored,
    /// A reported call's callee token matches no reference.
    OpenCall,
    /// The syntax layer marked a region as unreadable.
    OpaqueRegion,
    /// Call evidence names a build context the adapter did not report.
    UnknownBuildContext,
    /// Rows were skipped under the compatibility rules.
    UnknownValue,
    /// A layer reported a file it could not process.
    SkippedFile,
    /// A target's root did not resolve to an entity.
    UnresolvedRoot,
    /// The build layer named a file that is not an admitted document.
    UnknownFile,
    /// Written impl tokens gave conflicting evidence about a container or target.
    AmbiguousImpl,
    /// An adapter reported a diagnostic about a layer that it completed; the code may name
    /// facts that are absent or be a warning under which nothing is missing.
    LayerDiagnostic,
    /// The base layer could not resolve a written module specifier.
    UnresolvedModule,
    /// A declared scope could not supply its base index.
    ScopeUnavailable,
    /// A reference names a symbol declared by more than one scope or definition.
    AmbiguousScopeReference,
    /// A value from a newer minor.
    #[serde(other)]
    Unrecognised,
}

/// Why an optional layer could not be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FailedDetail {
    /// The adapter reported the layer as failed.
    ReportedFailed,
    /// The adapter offered the layer and reported no status.
    NoStatus,
    /// The adapter reported success and wrote no file.
    FileMissing,
    /// A row of the layer failed its schema.
    RowInvalid,
    /// The optional layer could not be used because its scope had no admitted base.
    BaseUnavailable,
    /// A value from a newer minor.
    #[serde(other)]
    Unknown,
}

/// A row of `gaps.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GapRow {
    /// What is missing.
    pub gap: GapKind,
    /// File the gap concerns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Range the gap concerns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<Range>,
    /// How many items the gap stands for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    /// Rows the gap concerns, sorted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<Vec<String>>,
    /// Layer the gap concerns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<Layer>,
    /// The scope a build-layer outcome gap or a layer diagnostic belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// The target the gap concerns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// The anchor as the adapter gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<crate::contract::Anchor>,
    /// An adapter's diagnostic code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// A fixed phrase, never free text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<FailedDetail>,
    /// Provenance.
    pub src: String,
}

impl GapRow {
    /// A source path found beside the indexed inputs, without evidence that this
    /// build was meant to index it. It does not account for any lost facts.
    #[must_use]
    pub fn unobserved_source(&self) -> bool {
        self.gap == GapKind::SkippedFile
            && self.layer == Some(Layer::Base)
            && self.code.as_deref() == Some("unobserved-source")
    }

    /// Whether facts of the base layer were lost: a document, the position of a reference or a
    /// row. A relation that is absent from the named file or scope may then exist in the code.
    #[must_use]
    pub fn loses_base_facts(&self) -> bool {
        let base = matches!(self.layer, None | Some(Layer::Base));
        match self.gap {
            GapKind::SourceUnavailable
            | GapKind::UndecodableDocument
            | GapKind::DocumentOutsideRoot
            | GapKind::UnknownFile => true,
            GapKind::SkippedFile => self.layer == Some(Layer::Base) && !self.unobserved_source(),
            GapKind::PositionOutOfRange => base,
            GapKind::UnknownValue => base || self.layer == Some(Layer::Unknown),
            _ => false,
        }
    }

    /// Whether the row explains why the base index has no document for its file.
    #[must_use]
    pub fn explains_missing_document(&self) -> bool {
        match self.gap {
            GapKind::SourceUnavailable
            | GapKind::UndecodableDocument
            | GapKind::DocumentOutsideRoot
            | GapKind::UnknownFile => true,
            GapKind::SkippedFile => self.loses_base_facts(),
            _ => false,
        }
    }

    /// Whether this row says that syntax rows of a file, and with them the attributes written on
    /// its definitions, may be missing: the layer left out more than test rows, or could not place
    /// a row. A layer that is absent or failed and an unknown value have gap kinds of their own,
    /// which this does not judge.
    #[must_use]
    pub fn may_lose_written_attributes(&self) -> bool {
        self.layer == Some(Layer::Syntax)
            && match self.gap {
                GapKind::PositionOutOfRange => true,
                GapKind::SkippedFile => {
                    self.code.as_deref() != Some(crate::contract::TEST_ROWS_INCOMPLETE)
                }
                _ => false,
            }
    }

    /// A gap of the given kind with only its provenance set.
    #[must_use]
    pub fn new(gap: GapKind, src: impl Into<String>) -> Self {
        Self {
            gap,
            file: None,
            range: None,
            count: None,
            keys: None,
            layer: None,
            scope: None,
            target: None,
            anchor: None,
            code: None,
            detail: None,
            src: src.into(),
        }
    }
}
