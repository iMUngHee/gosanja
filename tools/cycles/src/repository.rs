use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path, PathBuf},
};

use crate::runner::Runner;
use time::Date;

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct Paths {
    features: Option<PathBuf>,
    pending: Option<PathBuf>,
    exceptions: Option<PathBuf>,
}
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Config {
    version: u8,
    #[serde(default)]
    paths: Paths,
    #[serde(default)]
    runners: BTreeMap<String, Runner>,
    exception_max_days: Option<u16>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    features: Vec<Entry>,
}
#[derive(Deserialize)]
#[serde(try_from = "toml::Table")]
enum Entry {
    Full(Box<Feature>),
    Marker(Marker),
}

impl TryFrom<toml::Table> for Entry {
    type Error = String;
    fn try_from(table: toml::Table) -> Result<Self, Self::Error> {
        let id = table
            .get("id")
            .and_then(toml::Value::as_str)
            .unwrap_or("<missing id>")
            .to_owned();
        if table.keys().all(|k| k == "id" || k == "pending") {
            table.try_into().map(Self::Marker)
        } else {
            table.try_into().map(Self::Full)
        }
        .map_err(|error| format!("{id}: {error}"))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Marker {
    id: String,
    pending: bool,
}
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct Pending {
    features: Vec<Feature>,
    retire: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feature {
    pub id: String,
    pending: Option<bool>,
    pub title: String,
    rfc: Vec<u64>,
    pub description: String,
    #[serde(default)]
    pub scope: Vec<String>,
    #[serde(default)]
    pub related: Vec<String>,
    pub expectations: Vec<Case>,
    #[serde(default, rename = "links")]
    _links: Vec<String>,
    #[serde(default, rename = "notes")]
    _notes: Option<String>,
    #[serde(default, rename = "examples")]
    _examples: Vec<toml::Value>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub case: String,
    pub runner: String,
    pub input: String,
    pub output: String,
}
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct Exceptions {
    exceptions: Vec<Exception>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Exception {
    feature: String,
    cases: Vec<String>,
    issue: Issue,
    until: String,
    why: String,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Issue {
    Number(u64),
    Url(String),
}

pub struct Repo {
    pub entries: BTreeMap<String, Option<Feature>>,
    pub targets: BTreeMap<String, Feature>,
    pub retiring: BTreeSet<String>,
    pub runners: BTreeMap<String, Runner>,
    pub exceptions: BTreeMap<String, Date>,
    pub max_days: Option<u16>,
    pub problems: Vec<String>,
}
fn valid_id(id: &str) -> bool {
    let Some((area, number)) = id.strip_prefix("F-").and_then(|s| s.rsplit_once('-')) else {
        return false;
    };
    number.len() >= 3
        && number.bytes().all(|b| b.is_ascii_digit())
        && area.split('-').all(|part| {
            part.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
                && part
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        })
}

fn unique<T: Ord>(a: &[T]) -> bool {
    a.iter().collect::<BTreeSet<_>>().len() == a.len()
}
impl Feature {
    fn check(&self, errors: &mut Vec<String>) {
        if self.title.trim().is_empty()
            || self.title.contains(['\n', '\r'])
            || self.description.trim().is_empty()
            || self.rfc.is_empty()
            || !unique(&self.rfc)
            || self.scope.iter().any(|s| s.trim().is_empty())
            || self.expectations.is_empty()
        {
            errors.push(format!(
                "{}: invalid title, description, rfc, scope or expectations",
                self.id
            ));
        }
        if !unique(&self.related) || self.related.iter().any(|i| i == &self.id || !valid_id(i)) {
            errors.push(format!("{}: invalid related IDs", self.id));
        }
        for c in &self.expectations {
            if c.input.trim().is_empty()
                || c.output.trim().is_empty()
                || !c
                    .case
                    .as_bytes()
                    .first()
                    .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
                || !c
                    .case
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.:/-".contains(&b))
                || !crate::runner::name(&c.runner)
            {
                errors.push(format!("{}: invalid case {}", self.id, c.case));
            }
        }
    }
}
fn load<T: serde::de::DeserializeOwned>(p: &Path) -> Result<T, String> {
    let text = fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
    toml::from_str(&text).map_err(|e| format!("{}: {e}", p.display()))
}
fn path(p: Option<PathBuf>, default: &str) -> Result<PathBuf, String> {
    let p = p.unwrap_or_else(|| default.into());
    if p.as_os_str().is_empty() || p.components().any(|x| !matches!(x, Component::Normal(_))) {
        return Err(format!("expected relative path: {}", p.display()));
    }
    let mut parent = PathBuf::new();
    for part in p.components() {
        parent.push(part);
        if parent.is_symlink() {
            return Err(format!("symbolic link: {}", parent.display()));
        }
    }
    Ok(p)
}
fn collect(dir: &Path, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for item in fs::read_dir(dir)? {
        let item = item?;
        let kind = item.file_type()?;
        let p = item.path();
        if kind.is_symlink() {
            return Err(std::io::Error::other(format!(
                "symbolic link: {}",
                p.display()
            )));
        }
        if kind.is_dir() {
            collect(&p, files)?
        } else if kind.is_file() && p.extension().is_some_and(|x| x == "toml") {
            files.push(p)
        } else if p.extension().is_some_and(|x| x == "yaml" || x == "yml") {
            return Err(std::io::Error::other(format!(
                "expected TOML: {}",
                p.display()
            )));
        }
    }
    Ok(())
}
fn optional<T: serde::de::DeserializeOwned + Default>(p: &Path) -> Result<T, String> {
    if !p.try_exists().map_err(|e| e.to_string())? {
        return Ok(T::default());
    }
    load(p)
}
impl Repo {
    pub fn read() -> Result<Self, String> {
        let file = Path::new("cycles.toml");
        let cfg: Config = if file.try_exists().map_err(|e| e.to_string())? {
            load(file)?
        } else {
            Config {
                version: 1,
                ..Config::default()
            }
        };
        if cfg.version != 1 || cfg.exception_max_days.is_some_and(|n| n == 0 || n > 3650) {
            return Err(
                "cycles.toml: expected version 1 and exception_max_days in 1..=3650".into(),
            );
        }
        for (k, v) in &cfg.runners {
            if !crate::runner::name(k) || !v.valid() {
                return Err(format!("invalid runner {k}"));
            }
        }
        let root = path(cfg.paths.features, "spec/features")?;
        let mut paths = vec![];
        collect(&root, &mut paths).map_err(|e| format!("{}: {e}", root.display()))?;
        paths.sort();
        let mut repo = Self {
            entries: BTreeMap::new(),
            targets: BTreeMap::new(),
            retiring: BTreeSet::new(),
            runners: cfg.runners,
            exceptions: BTreeMap::new(),
            max_days: cfg.exception_max_days,
            problems: vec![],
        };
        let mut marked = BTreeSet::new();
        for p in paths {
            let f = match load::<File>(&p) {
                Ok(f) => f,
                Err(e) => {
                    repo.problems.push(e);
                    continue;
                }
            };
            if f.features.is_empty() {
                repo.problems.push(format!("{}: no features", p.display()))
            }
            for row in f.features {
                let (id, flag, feature) = match row {
                    Entry::Full(f) => (f.id.clone(), f.pending, Some(*f)),
                    Entry::Marker(m) => (m.id, Some(m.pending), None),
                };
                if flag == Some(true) {
                    marked.insert(id.clone());
                }
                if !valid_id(&id)
                    || flag == Some(false)
                    || repo.entries.insert(id.clone(), feature).is_some()
                {
                    repo.problems
                        .push(format!("{}: invalid or repeated {id}", p.display()))
                }
            }
        }
        let pending: Pending = optional(&path(cfg.paths.pending, "spec/pending.toml")?)?;
        let except: Exceptions = optional(&path(cfg.paths.exceptions, "spec/exceptions.toml")?)?;
        for f in pending.features {
            let id = f.id.clone();
            if f.pending.is_some()
                || !marked.remove(&id)
                || repo.targets.insert(id.clone(), f).is_some()
            {
                repo.problems.push(format!("invalid target {id}"))
            }
        }
        for id in pending.retire {
            if !marked.remove(&id)
                || !matches!(repo.entries.get(&id), Some(Some(_)))
                || !repo.retiring.insert(id.clone())
            {
                repo.problems.push(format!("invalid retirement {id}"))
            }
        }
        for id in marked {
            repo.problems.push(format!("{id}: pending entry missing"))
        }
        repo.validate(except);
        Ok(repo)
    }
    pub fn state(&self, id: &str) -> &'static str {
        if self.retiring.contains(id) {
            "retiring"
        } else if self.entries[id].is_none() {
            "approved"
        } else if self.targets.contains_key(id) {
            "gap"
        } else {
            "applied"
        }
    }
    fn validate(&mut self, exceptions: Exceptions) {
        for f in self.entries.values().flatten().chain(self.targets.values()) {
            f.check(&mut self.problems)
        }
        if !self.problems.is_empty() {
            return;
        }
        let mut now = BTreeMap::new();
        let mut future = BTreeSet::new();
        for (id, item) in &self.entries {
            let target = self.targets.get(id);
            if let Some(f) = item {
                if target.is_some_and(|t| t.hash() == f.hash()) {
                    self.problems.push(format!("{id}: unchanged target"))
                }
                for other in &f.related {
                    if !self.entries.contains_key(other) {
                        self.problems.push(format!("{id}: unknown related {other}"))
                    }
                }
                for c in &f.expectations {
                    if !self.runners.contains_key(&c.runner) {
                        self.problems
                            .push(format!("{id}: unknown runner {}", c.runner))
                    }
                    if now.insert(&c.case, id).is_some() {
                        self.problems.push(format!("duplicate case {}", c.case))
                    }
                }
            }
            if !self.retiring.contains(id)
                && let Some(f) = target.or(item.as_ref())
            {
                for c in &f.expectations {
                    if !future.insert(&c.case) {
                        self.problems
                            .push(format!("duplicate future case {}", c.case))
                    }
                }
            }
        }
        for e in exceptions.exceptions {
            let date = crate::day(&e.until);
            if date.is_err()
                || e.cases.is_empty()
                || e.why.trim().is_empty()
                || match e.issue {
                    Issue::Number(n) => n == 0,
                    Issue::Url(url) => url.trim().is_empty(),
                }
            {
                self.problems
                    .push(format!("{}: invalid exception", e.feature));
                continue;
            }
            let end = date.unwrap();
            for c in e.cases {
                if now.get(&c) != Some(&&e.feature)
                    || self.exceptions.insert(c.clone(), end).is_some()
                {
                    self.problems
                        .push(format!("{}: invalid exception for {c}", e.feature))
                }
            }
        }
    }
}
