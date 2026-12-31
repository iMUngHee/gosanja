use crate::base::capture::Capture;
use crate::build::{dep_info, dep_info_unbuilt};
use crate::path::canonical;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub(super) struct Unit<'a> {
    /// The Cargo target, as an artifact message or the metadata describes it.
    pub(super) target: &'a Value,
    pub(super) package: &'a Value,
    pub(super) source: PathBuf,
    pub(super) cwd: &'a Path,
    pub(super) args: Vec<&'a str>,
    pub(super) depfile: PathBuf,
    pub(super) outputs: Vec<PathBuf>,
    pub(super) vars: Value,
    /// The compiler rejected the unit: it has no outputs, and Cargo no artifact for it.
    pub(super) failed: bool,
}

/// What a recorded invocation is.
enum Recorded<'a> {
    Unit(Unit<'a>),
    /// A compiler that failed on something no one target of its package accounts for.
    Unnamed(String),
}

/// The artifact messages by the directories of their files, each with its number.
type Artifacts<'a> = BTreeMap<PathBuf, Vec<(usize, &'a Value)>>;

pub(super) fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

pub(super) fn text<'a>(object: &'a Value, field: &str) -> io::Result<&'a str> {
    object[field]
        .as_str()
        .ok_or_else(|| invalid(format!("missing Cargo field {field}")))
}

fn strings(value: &Value) -> io::Result<Vec<&str>> {
    value
        .as_array()
        .ok_or_else(|| invalid("expected a JSON array"))?
        .iter()
        .map(|value| value.as_str().ok_or_else(|| invalid("expected a string")))
        .collect()
}

pub(super) fn flag<'a, 'b>(
    args: &'b [&'a str],
    name: &'b str,
) -> impl Iterator<Item = &'a str> + 'b {
    args.iter().enumerate().filter_map(move |(index, arg)| {
        if *arg == name {
            args.get(index + 1).copied()
        } else {
            arg.strip_prefix(name)?.strip_prefix('=')
        }
    })
}

fn required_flag<'a>(args: &[&'a str], name: &str) -> io::Result<&'a str> {
    flag(args, name)
        .next()
        .ok_or_else(|| invalid(format!("missing rustc {name}")))
}

impl<'a> Unit<'a> {
    /// Reads one recorded invocation. One whose compiler succeeded takes the one artifact
    /// that is its own, which no other invocation may take; one whose compiler failed, which
    /// only a failed check may hold, is the unit of the target it compiled.
    fn read(
        record: &'a Value,
        artifacts: &Artifacts<'a>,
        packages: &BTreeMap<&str, &'a Value>,
        failed_check: bool,
        taken: &mut BTreeSet<usize>,
    ) -> io::Result<Recorded<'a>> {
        let args = strings(&record["args"])?;
        let cwd = Path::new(text(record, "cwd")?);
        let out = Path::new(required_flag(&args, "--out-dir")?);
        let name = required_flag(&args, "--crate-name")?;
        let suffix = flag(&args, "-C")
            .find_map(|option| option.strip_prefix("extra-filename="))
            .unwrap_or_default();
        let stem = format!("{name}{suffix}");
        let code = record
            .get("exit")
            .ok_or_else(|| invalid(format!("no exit status was recorded for rustc unit {stem}")))?
            ["code"]
            .as_i64()
            .ok_or_else(|| {
                invalid(format!(
                    "the compiler of rustc unit {stem} ended without an exit code, as after a signal"
                ))
            })?;
        let depfile = out.join(format!("{stem}.d"));
        if code != 0 {
            if !failed_check {
                return Err(invalid(format!(
                    "the compiler of rustc unit {stem} failed in a check Cargo reported as successful"
                )));
            }
            return Self::rejected(record, packages, args, cwd, name, depfile).map(|unit| {
                unit.map_or(
                    Recorded::Unnamed(format!("rustc unit {stem}")),
                    Recorded::Unit,
                )
            });
        }
        let mut matches = Vec::new();
        for (number, artifact) in artifacts.get(out).into_iter().flatten() {
            let target = &artifact["target"];
            let source = PathBuf::from(text(target, "src_path")?);
            if !args.iter().any(|arg| cwd.join(arg) == source) {
                continue;
            }
            let script = target["kind"][0] == "custom-build";
            let outputs: Vec<PathBuf> = strings(&artifact["filenames"])?
                .into_iter()
                .map(PathBuf::from)
                .filter(|path| {
                    path.parent() == Some(out)
                        && (script
                            || path.file_stem().and_then(|part| part.to_str()).is_some_and(
                                |part| part == stem || part.strip_prefix("lib") == Some(&stem),
                            ))
                })
                .collect();
            if !outputs.is_empty() {
                matches.push((*number, *artifact, source, outputs));
            }
        }
        let [(number, artifact, source, outputs)] = matches.as_mut_slice() else {
            return Err(invalid(format!(
                "cannot match rustc unit {stem} to one Cargo artifact"
            )));
        };
        if !taken.insert(*number) {
            return Err(invalid(format!(
                "rustc unit {stem} matches a Cargo artifact another unit took"
            )));
        }
        let package = *packages
            .get(text(artifact, "package_id")?)
            .ok_or_else(|| invalid("Cargo artifact is missing package metadata"))?;
        Ok(Recorded::Unit(Self {
            target: &artifact["target"],
            package,
            source: std::mem::take(source),
            cwd,
            args,
            depfile,
            outputs: std::mem::take(outputs),
            vars: record["env"].clone(),
            failed: false,
        }))
    }

    /// The unit of an invocation whose compiler failed: that of the one target of the
    /// invocation's package with its source file and crate name, or `None` when there is not
    /// exactly one.
    fn rejected(
        record: &'a Value,
        packages: &BTreeMap<&str, &'a Value>,
        args: Vec<&'a str>,
        cwd: &'a Path,
        name: &str,
        depfile: PathBuf,
    ) -> io::Result<Option<Self>> {
        let directory = record["env"]["CARGO_MANIFEST_DIR"].as_str();
        let mut targets = packages
            .values()
            .filter(|package| {
                package["manifest_path"]
                    .as_str()
                    .and_then(|manifest| Path::new(manifest).parent())
                    .is_some_and(|parent| Some(parent) == directory.map(Path::new))
            })
            .flat_map(|package| {
                package["targets"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(move |target| (*package, target))
            })
            .filter(|(_, target)| {
                target["name"]
                    .as_str()
                    .is_some_and(|target| target.replace('-', "_") == name)
                    && target["src_path"].as_str().is_some_and(|source| {
                        args.iter().any(|arg| cwd.join(arg) == Path::new(source))
                    })
            });
        let (Some((package, target)), None) = (targets.next(), targets.next()) else {
            return Ok(None);
        };
        Ok(Some(Self {
            target,
            package,
            source: PathBuf::from(text(target, "src_path")?),
            cwd,
            args,
            depfile,
            outputs: Vec::new(),
            vars: record["env"].clone(),
            failed: true,
        }))
    }

    /// The unit as a reader knows it: its package, the kind and name of its target, and
    /// whether it is the target's test harness.
    pub(super) fn described(&self) -> String {
        described(
            self.package,
            self.target,
            self.args.contains(&"--test")
                && !matches!(self.target["kind"][0].as_str(), Some("test" | "bench")),
        )
    }

    pub(super) fn is_proc_macro(&self) -> bool {
        self.target["kind"][0] == "proc-macro" && !self.args.contains(&"--test")
    }

    /// The macro library the indexer loads. Cargo also checks a proc-macro workspace member
    /// on its own, emitting only metadata; that unit has no library, and the members that use
    /// the macro depend on the unit that linked one. A unit that failed linked nothing.
    pub(super) fn library(&self) -> io::Result<Option<&Path>> {
        let links =
            flag(&self.args, "--emit").any(|kinds| kinds.split(',').any(|kind| kind == "link"));
        if !self.is_proc_macro() || !links || self.failed {
            return Ok(None);
        }
        self.outputs
            .iter()
            .find(|path| {
                path.extension()
                    .is_some_and(|ext| matches!(ext.to_str(), Some("so" | "dll" | "dylib")))
                    && path.is_file()
            })
            .map(|path| Some(path.as_path()))
            .ok_or_else(|| invalid("missing proc-macro library"))
    }

    pub(super) fn cfg(&self) -> BTreeSet<&str> {
        let mut flags: BTreeSet<_> = flag(&self.args, "--cfg").collect();
        if self.args.contains(&"--test") {
            flags.insert("test");
        }
        flags
    }

    pub(super) fn priority(&self) -> (bool, bool, &str) {
        let target = self.target;
        (
            self.args.contains(&"--test"),
            !(target["kind"][0] == "lib" || target["kind"][0] == "proc-macro"),
            target["name"].as_str().unwrap_or_default(),
        )
    }
}

fn described(package: &Value, target: &Value, harness: bool) -> String {
    format!(
        "{} {} {:?}{}",
        package["name"].as_str().unwrap_or_default(),
        target["kind"][0].as_str().unwrap_or_default(),
        target["name"].as_str().unwrap_or_default(),
        if harness { " as a test harness" } else { "" }
    )
}

/// The units of the capture, and the failed invocations that name no target. Every artifact
/// Cargo reported has its invocation, and no two invocations write one dependency file.
pub(super) fn cargo_units<'a>(
    capture: &'a Capture,
    metadata: &'a Value,
) -> io::Result<(Vec<Unit<'a>>, Vec<String>)> {
    let mut artifacts = Artifacts::new();
    let mut count = 0;
    for (number, artifact) in capture
        .messages
        .iter()
        .filter(|item| item["reason"] == "compiler-artifact")
        .enumerate()
    {
        count += 1;
        let mut parents = BTreeSet::new();
        for filename in strings(&artifact["filenames"])? {
            if let Some(parent) = Path::new(filename).parent()
                && parents.insert(parent)
            {
                artifacts
                    .entry(parent.to_owned())
                    .or_default()
                    .push((number, artifact));
            }
        }
    }
    let packages = metadata["packages"]
        .as_array()
        .ok_or_else(|| invalid("Cargo metadata has no packages"))?
        .iter()
        .map(|package| Ok((text(package, "id")?, package)))
        .collect::<io::Result<BTreeMap<_, _>>>()?;
    let mut taken = BTreeSet::new();
    let mut units = Vec::new();
    let mut unnamed = Vec::new();
    for record in &capture.records {
        match Unit::read(record, &artifacts, &packages, capture.failed, &mut taken)? {
            Recorded::Unit(unit) => units.push(unit),
            Recorded::Unnamed(name) => unnamed.push(name),
        }
    }
    if taken.len() != count {
        return Err(invalid(format!(
            "captured the compiler for {} of {count} Cargo artifacts",
            taken.len()
        )));
    }
    let mut written = BTreeSet::new();
    if let Some(unit) = units.iter().find(|unit| !written.insert(&unit.depfile)) {
        return Err(invalid(format!(
            "two rustc units write {}",
            unit.depfile.display()
        )));
    }
    unnamed.sort();
    units.sort_by(|a, b| {
        (
            a.package["name"].as_str(),
            a.package["version"].as_str(),
            a.package["id"].as_str(),
            a.priority(),
            &a.source,
            a.cfg(),
            &a.depfile,
        )
            .cmp(&(
                b.package["name"].as_str(),
                b.package["version"].as_str(),
                b.package["id"].as_str(),
                b.priority(),
                &b.source,
                b.cfg(),
                &b.depfile,
            ))
    });
    Ok((units, unnamed))
}

/// The targets of workspace members, those that need features asked for apart, that none of
/// `units` compiled, each with its root file. Which of them Cargo meant to compile it does
/// not say.
pub(super) fn unmatched(units: &[Unit<'_>], metadata: &Value) -> Vec<(String, PathBuf)> {
    let compiled: BTreeSet<_> = units
        .iter()
        .map(|unit| {
            (
                unit.package["id"].as_str(),
                unit.target["src_path"].as_str(),
                unit.target["name"].as_str(),
            )
        })
        .collect();
    let members = metadata["workspace_members"].as_array();
    let mut found: Vec<_> = metadata["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|package| members.is_some_and(|members| members.contains(&package["id"])))
        .flat_map(|package| {
            package["targets"]
                .as_array()
                .into_iter()
                .flatten()
                .map(move |target| (package, target))
        })
        .filter(|(package, target)| {
            target["required-features"]
                .as_array()
                .is_none_or(Vec::is_empty)
                && !compiled.contains(&(
                    package["id"].as_str(),
                    target["src_path"].as_str(),
                    target["name"].as_str(),
                ))
        })
        .map(|(package, target)| {
            let root = target["src_path"].as_str().unwrap_or_default();
            (described(package, target, false), PathBuf::from(root))
        })
        .collect();
    found.sort();
    found
}

/// The files of the project that the compiler read for `unit`, by their real paths from
/// `origin`: what the unit's dependency file lists.
pub(super) fn sources(unit: &Unit<'_>, origin: &Path) -> io::Result<BTreeSet<PathBuf>> {
    let input = fs::read_to_string(&unit.depfile)?;
    let prerequisites = if unit.failed {
        dep_info_unbuilt(&input, &unit.depfile)
    } else {
        let mut outputs = vec![unit.depfile.clone()];
        if unit.target["kind"][0] == "custom-build" {
            outputs.push(unit.depfile.with_extension(std::env::consts::EXE_EXTENSION));
        } else {
            outputs.extend_from_slice(&unit.outputs);
        }
        dep_info(&input, &outputs)
    };
    let prerequisites = prerequisites.ok_or_else(|| {
        invalid(format!(
            "cannot read rustc source inputs for {}",
            unit.source.display()
        ))
    })?;
    let mut read = BTreeSet::new();
    for path in prerequisites {
        let original = canonical(unit.cwd.join(path))?;
        if let Ok(relative) = original.strip_prefix(origin) {
            read.insert(relative.to_owned());
        }
    }
    if !canonical(&unit.source).is_ok_and(|root| {
        root.strip_prefix(origin)
            .is_ok_and(|path| read.contains(path))
    }) {
        return Err(invalid(
            "compiled crate root missing from its dependency file",
        ));
    }
    Ok(read)
}

pub(super) fn crate_vars(
    unit: &Unit<'_>,
    cfg: &BTreeSet<&str>,
    build_scripts: &BTreeMap<&str, &Value>,
) -> io::Result<Value> {
    let mut vars = unit.vars.clone();
    if let Some(script) = vars["OUT_DIR"]
        .as_str()
        .and_then(|out| build_scripts.get(out))
    {
        if script["package_id"] != unit.package["id"]
            || strings(&script["cfgs"])?
                .iter()
                .any(|flag| !cfg.contains(flag))
        {
            return Err(invalid(
                "Cargo build-script output does not match rustc unit",
            ));
        }
        for entry in script["env"].as_array().into_iter().flatten() {
            let parts = strings(entry)?;
            let [key, value] = parts.as_slice() else {
                return Err(invalid("invalid build-script environment entry"));
            };
            vars[*key] = json!(value);
        }
    }
    Ok(vars)
}
