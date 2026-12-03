use std::collections::BTreeSet;

use gosanja_core::graph::is_valid_path;
use gosanja_schema::snapshot::Rel;
use gosanja_structure_graph::SiteBasis;
use regex::Regex;
use serde::{Deserialize, Deserializer, de};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub(super) struct Policy {
    format_version: u32,
    pub scope: Scope,
    #[serde(default, rename = "module")]
    pub modules: Vec<Module>,
    #[serde(rename = "rule")]
    pub rules: Vec<Rule>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Scope {
    pub include: Vec<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Module {
    pub name: String,
    pub paths: Vec<String>,
    pub description: Option<String>,
    pub package: Option<Package>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Package {
    pub manager: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Kind {
    AllowedDependencies,
    NoCycleRegression,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum GroupBy {
    File,
    Module,
    WorkspacePackage,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum TargetPlacement {
    #[default]
    UniqueGroup,
    DirectDefinition,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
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
    #[serde(default)]
    pub reference_site: Sites,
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
    pub test_entity_and_ancestors: bool,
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
        self.include.iter().any(|prefix| matches_path(prefix, path))
            && !self.exclude.iter().any(|prefix| matches_path(prefix, path))
    }
}

impl Rule {
    pub fn test_site(&self, path: &str) -> bool {
        self.test_site_pattern
            .as_ref()
            .is_some_and(|pattern| pattern.is_match(path))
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
        let policy: Self = toml::from_str(input).map_err(|error| error.to_string())?;
        if policy.format_version != 1 {
            return Err(format!(
                "unsupported format-version {} (expected 1)",
                policy.format_version
            ));
        }
        if policy.scope.include.is_empty() || policy.rules.is_empty() {
            return Err("scope.include and rule must each contain at least one entry".to_owned());
        }
        validate_paths("scope.include", &policy.scope.include)?;
        validate_paths("scope.exclude", &policy.scope.exclude)?;
        let mut names = BTreeSet::new();
        let mut packages = BTreeSet::new();
        for module in &policy.modules {
            if !valid_name(&module.name) || !names.insert(module.name.as_str()) {
                return Err(format!(
                    "invalid or duplicate module name {:?}",
                    module.name
                ));
            }
            if module.paths.is_empty() {
                return Err(format!("module {:?}: paths is empty", module.name));
            }
            validate_paths(&format!("module {:?}", module.name), &module.paths)?;
            if let Some(package) = &module.package
                && (!valid_name(&package.manager)
                    || !valid_name(&package.name)
                    || !packages.insert((&package.manager, &package.name)))
            {
                return Err(format!(
                    "module {:?}: invalid or duplicate package",
                    module.name
                ));
            }
        }
        let mut rule_names = BTreeSet::new();
        for rule in &policy.rules {
            if !valid_name(&rule.name) || !rule_names.insert(&rule.name) {
                return Err(format!("invalid or duplicate rule name {:?}", rule.name));
            }
            rule.validate(&names, &policy)?;
        }
        Ok(policy)
    }
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && !name.chars().any(char::is_control)
}

impl Rule {
    fn validate(&self, module_names: &BTreeSet<&str>, policy: &Policy) -> Result<(), String> {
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
        if self.group_by == GroupBy::WorkspacePackage
            && policy.modules.iter().any(|module| module.package.is_none())
        {
            return Err(invalid(
                "workspace-package requires a package for each module",
            ));
        }
        match self.kind {
            Kind::AllowedDependencies => {
                if self.non_increasing.is_some() {
                    return Err(invalid("non-increasing belongs to no-cycle-regression"));
                }
                let allowed = self
                    .allowed
                    .as_ref()
                    .ok_or_else(|| invalid("allowed is required"))?;
                let mut seen = BTreeSet::new();
                for allow in allowed {
                    for endpoint in [&allow.from, &allow.to] {
                        let known = if self.group_by == GroupBy::File {
                            is_valid_path(endpoint) && policy.scope.contains(endpoint)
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
                if self.allowed.is_some() {
                    return Err(invalid("allowed belongs to allowed-dependencies"));
                }
                let metrics = self.non_increasing.as_deref().unwrap_or_default();
                if metrics.is_empty()
                    || metrics.iter().collect::<BTreeSet<_>>().len() != metrics.len()
                {
                    return Err(invalid("non-increasing must list distinct cycle metrics"));
                }
            }
        }
        Ok(())
    }
}
