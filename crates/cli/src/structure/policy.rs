use std::collections::BTreeSet;
use std::ops::Range;

use gosanja_core::graph::is_valid_path;
use gosanja_schema::snapshot::{Layer, Rel};
use gosanja_structure_graph::SiteBasis;
use regex::Regex;
use serde::{Deserialize, Deserializer, Serialize, de};
use toml::Spanned;

#[derive(Debug)]
pub(super) struct Policy {
    pub scope: Scope,
    pub modules: Vec<Module>,
    pub rules: Vec<Rule>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Declaration {
    format_version: Spanned<u32>,
    scope: Spanned<Scope>,
    #[serde(default, rename = "module")]
    modules: Vec<Spanned<Module>>,
    #[serde(rename = "rule")]
    rules: Vec<Spanned<Rule>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Scope {
    pub include: Vec<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default, rename = "selected-builds-only")]
    pub selected_builds_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum PathScope {
    Included,
    Excluded,
    NotIncluded,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Module {
    pub name: String,
    pub paths: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package: Option<Package>,
}

#[derive(Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Package {
    pub manager: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Kind {
    AllowedDependencies,
    NoCycleRegression,
    NoCycles,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum GroupBy {
    File,
    Module,
    WorkspacePackage,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum TargetPlacement {
    #[default]
    UniqueGroup,
    DirectDefinition,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Sites {
    #[default]
    First,
    All,
}

impl From<Sites> for SiteBasis {
    fn from(sites: Sites) -> Self {
        match sites {
            Sites::First => Self::First,
            Sites::All => Self::All,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Metric {
    NodesInCycles,
    EdgesInCycles,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum AllowScope {
    Test,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Allowed {
    pub from: String,
    pub to: String,
    pub scope: Option<AllowScope>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub(super) struct Rule {
    pub name: String,
    pub kind: Kind,
    pub group_by: GroupBy,
    #[serde(default = "refs")]
    pub relations: Vec<Rel>,
    reference_site: Option<Sites>,
    #[serde(default)]
    pub target_placement: TargetPlacement,
    #[serde(default)]
    pub exclude_target_kinds: Vec<String>,
    #[serde(default)]
    pub exclude_tests: bool,
    #[serde(default, deserialize_with = "pattern")]
    pub test_site_pattern: Option<Regex>,
    #[serde(default, deserialize_with = "pattern")]
    pub test_attribute_pattern: Option<Regex>,
    #[serde(default)]
    test_entity_and_ancestors: bool,
    pub allowed: Option<Vec<Allowed>>,
    pub non_increasing: Option<Vec<Metric>>,
}

fn refs() -> Vec<Rel> {
    vec![Rel::Ref]
}

fn pattern<'de, D: Deserializer<'de>>(input: D) -> Result<Option<Regex>, D::Error> {
    let pattern = String::deserialize(input)?;
    Regex::new(&pattern).map(Some).map_err(de::Error::custom)
}

pub(super) fn matches_path(pattern: &str, path: &str) -> bool {
    pattern == "."
        || pattern
            .strip_suffix('/')
            .map_or(pattern == path, |_| path.starts_with(pattern))
}

impl Scope {
    pub fn contains(&self, path: &str) -> bool {
        self.classify(path) == PathScope::Included
    }

    pub fn classify(&self, path: &str) -> PathScope {
        if !self.include.iter().any(|prefix| matches_path(prefix, path)) {
            PathScope::NotIncluded
        } else if self.exclude.iter().any(|prefix| matches_path(prefix, path)) {
            PathScope::Excluded
        } else {
            PathScope::Included
        }
    }
}

impl Module {
    pub fn contains(&self, path: &str) -> bool {
        self.paths.iter().any(|prefix| matches_path(prefix, path))
    }
}

impl Rule {
    /// Whether test code is what the snapshot marks. A pattern of the rule's own replaces that.
    pub fn reads_test_marks(&self) -> bool {
        self.test_site_pattern.is_none() && self.test_attribute_pattern.is_none()
    }

    /// Whether the verdict can depend on what is test code.
    pub fn separates_tests(&self) -> bool {
        self.exclude_tests
            || self
                .allowed
                .iter()
                .flatten()
                .any(|allow| allow.scope.is_some())
    }

    /// The layers besides the base that the rule needs to tell tests from other code.
    pub fn test_layers(&self) -> &'static [Layer] {
        if !self.reads_test_marks() {
            match self.test_attribute_pattern {
                Some(_) => &[Layer::Syntax],
                None => &[],
            }
        } else if self.separates_tests() {
            &[Layer::Syntax, Layer::Build]
        } else {
            &[]
        }
    }

    pub fn test_entity_and_ancestors(&self) -> bool {
        self.test_entity_and_ancestors || self.reads_test_marks()
    }

    /// A relation can have its first site in a test and others in production code, as an import
    /// in two files of a Go package. The first one stands for all only in a rule that says so or
    /// describes its tests with patterns.
    pub fn reference_site(&self) -> Sites {
        self.reference_site.unwrap_or(if self.reads_test_marks() {
            Sites::All
        } else {
            Sites::First
        })
    }

    /// Leaves the groups and what counts as a reference, and drops the verdict. All sites count,
    /// because a direction is gone only with its last reference.
    pub fn ask_for_directions(&mut self) {
        self.kind = Kind::AllowedDependencies;
        self.allowed = None;
        self.reference_site = Some(Sites::All);
    }

    pub fn permits(&self, from: &str, to: &str, test: bool) -> bool {
        self.allowed
            .iter()
            .flatten()
            .any(|allow| allow.from == from && allow.to == to && (allow.scope.is_none() || test))
    }
}

fn validate_paths(context: &str, paths: &[String]) -> Result<(), String> {
    for path in paths {
        if path != "." && !is_valid_path(path.strip_suffix('/').unwrap_or(path)) {
            return Err(format!(
                "{context}: invalid repository-relative path {path:?}"
            ));
        }
    }
    Ok(())
}

impl Policy {
    pub fn parse(input: &str) -> Result<Self, String> {
        let declaration: Declaration = toml::from_str(input).map_err(|error| error.to_string())?;
        let at = |span: Range<usize>, message: String| {
            let prefix = &input[..span.start];
            let line = prefix.bytes().filter(|&byte| byte == b'\n').count() + 1;
            let column = prefix
                .rsplit('\n')
                .next()
                .unwrap_or_default()
                .chars()
                .count()
                + 1;
            format!("line {line}, column {column}: {message}")
        };
        let version = declaration.format_version.get_ref();
        if *version != 1 {
            return Err(at(
                declaration.format_version.span(),
                format!("unsupported format-version {version} (expected 1)"),
            ));
        }
        let scope = declaration.scope.get_ref();
        let scope_error = |message| at(declaration.scope.span(), message);
        if scope.include.is_empty() || declaration.rules.is_empty() {
            return Err(scope_error(
                "scope.include and rule must each contain at least one entry".to_owned(),
            ));
        }
        validate_paths("scope.include", &scope.include).map_err(scope_error)?;
        validate_paths("scope.exclude", &scope.exclude).map_err(scope_error)?;
        let mut names = BTreeSet::new();
        let mut packages = BTreeSet::new();
        for entry in &declaration.modules {
            let module = entry.get_ref();
            let module_error = |message| at(entry.span(), message);
            if !valid_name(&module.name) || !names.insert(module.name.as_str()) {
                return Err(module_error(format!(
                    "invalid or duplicate module name {:?}",
                    module.name
                )));
            }
            if module.paths.is_empty() {
                return Err(module_error(format!(
                    "module {:?}: paths is empty",
                    module.name
                )));
            }
            validate_paths(&format!("module {:?}", module.name), &module.paths)
                .map_err(module_error)?;
            if let Some(package) = &module.package
                && (!valid_name(&package.manager)
                    || !valid_name(&package.name)
                    || !packages.insert((&package.manager, &package.name)))
            {
                return Err(module_error(format!(
                    "module {:?}: invalid or duplicate package",
                    module.name
                )));
            }
        }
        let mut rule_names = BTreeSet::new();
        let all_packages = packages.len() == names.len();
        for entry in &declaration.rules {
            let rule = entry.get_ref();
            let rule_error = |message| at(entry.span(), message);
            if !valid_name(&rule.name) || !rule_names.insert(&rule.name) {
                return Err(rule_error(format!(
                    "invalid or duplicate rule name {:?}",
                    rule.name
                )));
            }
            rule.validate(&names, scope, all_packages)
                .map_err(rule_error)?;
        }
        Ok(Self {
            scope: declaration.scope.into_inner(),
            modules: declaration
                .modules
                .into_iter()
                .map(Spanned::into_inner)
                .collect(),
            rules: declaration
                .rules
                .into_iter()
                .map(Spanned::into_inner)
                .collect(),
        })
    }
}

pub(super) fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && !name.chars().any(char::is_control)
}

impl Rule {
    fn validate(
        &self,
        module_names: &BTreeSet<&str>,
        scope: &Scope,
        all_packages: bool,
    ) -> Result<(), String> {
        let invalid = |message: &str| format!("rule {:?}: {message}", self.name);
        if self.relations.is_empty()
            || self
                .relations
                .iter()
                .any(|kind| !matches!(kind, Rel::Ref | Rel::Implements))
        {
            return Err(invalid("relations must select ref or implements"));
        }
        if self.group_by != GroupBy::File && module_names.is_empty() {
            return Err(invalid("group-by requires declared modules"));
        }
        if self.group_by == GroupBy::WorkspacePackage && !all_packages {
            return Err(invalid(
                "workspace-package requires a package for each module",
            ));
        }
        if self.kind != Kind::NoCycleRegression && self.non_increasing.is_some() {
            return Err(invalid("non-increasing belongs to no-cycle-regression"));
        }
        if self.kind != Kind::AllowedDependencies && self.allowed.is_some() {
            return Err(invalid("allowed belongs to allowed-dependencies"));
        }
        match self.kind {
            Kind::AllowedDependencies => {
                let allowed = self
                    .allowed
                    .as_ref()
                    .ok_or_else(|| invalid("allowed is required"))?;
                let mut seen = BTreeSet::new();
                for allow in allowed {
                    for endpoint in [&allow.from, &allow.to] {
                        let known = if self.group_by == GroupBy::File {
                            is_valid_path(endpoint) && scope.contains(endpoint)
                        } else {
                            module_names.contains(endpoint.as_str())
                        };
                        if !known {
                            return Err(invalid(&format!("unknown endpoint {endpoint:?}")));
                        }
                    }
                    if !seen.insert((&allow.from, &allow.to, allow.scope)) {
                        return Err(invalid("duplicate allowed edge"));
                    }
                }
            }
            Kind::NoCycleRegression => {
                let metrics = self.non_increasing.as_deref().unwrap_or_default();
                if metrics.is_empty()
                    || metrics.iter().collect::<BTreeSet<_>>().len() != metrics.len()
                {
                    return Err(invalid("non-increasing must list distinct cycle metrics"));
                }
            }
            Kind::NoCycles => {}
        }
        Ok(())
    }
}
