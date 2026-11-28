use super::capture::Capture;
use crate::build::{dep_info, dep_info_unbuilt};
use crate::ownership::Ownership;
use crate::project::Project;
use crate::syntax::declares_its_macros;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The crate graph written for the analyser: one crate for each compiler invocation, over
/// the sources where they lie.
pub(super) struct Graph {
    /// The directory that holds the graph's file.
    pub root: PathBuf,
    /// The project's units by label, each with the files the compiler read for it, by their
    /// real paths from the project's root. The analyser's documents for a unit carry its
    /// label, and only these files are the unit's.
    pub documents: BTreeMap<String, BTreeSet<PathBuf>>,
    pub package_names: BTreeMap<String, String>,
    /// The labels of the units of workspace members, their build scripts apart.
    pub members: BTreeSet<String>,
    /// The crate roots of the project's units, by their real paths from the project's root.
    pub roots: BTreeSet<PathBuf>,
    /// What the check that failed left out of the graph or put into it uncompiled; `None`
    /// when the check succeeded.
    pub failures: Option<Failures>,
}

/// The targets a failed check touched, each as its package, kind and name.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Failures {
    /// Did not compile; analysed from the compiler's invocation.
    pub analysed: Vec<String>,
    /// Did not compile, and the compiler left no usable account of the files it read.
    pub dropped: Vec<String>,
    /// Did not compile and are not the project's, so they are not analysed either way.
    pub outside: Vec<String>,
    /// Targets of workspace members that no compiler invocation was matched to.
    pub unmatched: Vec<String>,
}

/// The entry of a unit's crate environment that carries the unit's label. A unit's name does
/// not tell it apart from the others, and the analyser takes two crates that are equal in
/// everything it reads for one; the label does both.
pub(super) const UNIT: &str = "GOSANJA_UNIT";

struct Unit<'a> {
    /// The Cargo target, as an artifact message or the metadata describes it.
    target: &'a Value,
    package: &'a Value,
    source: PathBuf,
    cwd: &'a Path,
    args: Vec<&'a str>,
    depfile: PathBuf,
    outputs: Vec<PathBuf>,
    vars: Value,
    /// The compiler rejected the unit: it has no outputs, and Cargo no artifact for it.
    failed: bool,
}

/// What a recorded invocation is.
enum Recorded<'a> {
    Unit(Unit<'a>),
    /// A compiler that failed on something no one target of its package accounts for.
    Unnamed(String),
}

/// The artifact messages by the directories of their files, each with its number.
type Artifacts<'a> = BTreeMap<PathBuf, Vec<(usize, &'a Value)>>;

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn text<'a>(object: &'a Value, field: &str) -> io::Result<&'a str> {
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

fn flag<'a, 'b>(args: &'b [&'a str], name: &'b str) -> impl Iterator<Item = &'a str> + 'b {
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
    fn described(&self) -> String {
        described(
            self.package,
            self.target,
            self.args.contains(&"--test")
                && !matches!(self.target["kind"][0].as_str(), Some("test" | "bench")),
        )
    }

    fn is_proc_macro(&self) -> bool {
        self.target["kind"][0] == "proc-macro" && !self.args.contains(&"--test")
    }

    /// The macro library the indexer loads. Cargo also checks a proc-macro workspace member
    /// on its own, emitting only metadata; that unit has no library, and the members that use
    /// the macro depend on the unit that linked one. A unit that failed linked nothing.
    fn library(&self) -> io::Result<Option<&Path>> {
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

    fn cfg(&self) -> BTreeSet<&str> {
        let mut flags: BTreeSet<_> = flag(&self.args, "--cfg").collect();
        if self.args.contains(&"--test") {
            flags.insert("test");
        }
        flags
    }

    fn priority(&self) -> (bool, bool, &str) {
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
fn cargo_units<'a>(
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
/// `units` compiled. Which of them Cargo meant to compile it does not say.
fn unmatched(units: &[Unit<'_>], metadata: &Value) -> Vec<String> {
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
    let mut found: Vec<String> = metadata["packages"]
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
        .map(|(package, target)| described(package, target, false))
        .collect();
    found.sort();
    found
}

/// The files of the project that the compiler read for `unit`, by their real paths from
/// `origin`: what the unit's dependency file lists.
fn sources(unit: &Unit<'_>, origin: &Path) -> io::Result<BTreeSet<PathBuf>> {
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
        let original = unit.cwd.join(path).canonicalize()?;
        if let Ok(relative) = original.strip_prefix(origin) {
            read.insert(relative.to_owned());
        }
    }
    if !unit.source.canonicalize().is_ok_and(|root| {
        root.strip_prefix(origin)
            .is_ok_and(|path| read.contains(path))
    }) {
        return Err(invalid(
            "compiled crate root missing from its dependency file",
        ));
    }
    Ok(read)
}

/// Each unit's outputs, which the units that depend on it name.
fn producers<'a>(units: &'a [Unit<'_>]) -> io::Result<BTreeMap<&'a Path, usize>> {
    let mut by_path = BTreeMap::new();
    for (index, unit) in units.iter().enumerate() {
        for path in &unit.outputs {
            if by_path.insert(path.as_path(), index).is_some() {
                return Err(invalid("artifact belongs to multiple units"));
            }
        }
    }
    Ok(by_path)
}

/// Sorts the units a failed check left into those the graph keeps and what is said of the
/// others. A failed unit of the project stays when the compiler's account of the files it
/// read is usable; one that is not the project's stays for the trimming to remove.
fn recovered<'a>(
    units: Vec<Unit<'a>>,
    unnamed: Vec<String>,
    ownership: &Ownership,
    root: &Path,
    metadata: &Value,
) -> (Vec<Unit<'a>>, Failures) {
    let mut failures = Failures {
        unmatched: unmatched(&units, metadata),
        dropped: unnamed,
        ..Failures::default()
    };
    let units = units
        .into_iter()
        .filter(|unit| {
            if !unit.failed {
                return true;
            }
            let (list, kept) = if !ownership.owns(&unit.source) {
                (&mut failures.outside, true)
            } else if sources(unit, root).is_ok() {
                (&mut failures.analysed, true)
            } else {
                (&mut failures.dropped, false)
            };
            list.push(unit.described());
            kept
        })
        .collect();
    (units, failures)
}

/// A unit's dependency edges: the depended-on unit and the name the unit knows it by.
type Edges<'a> = Vec<(usize, &'a str)>;

fn dependencies<'a>(unit: &Unit<'a>, by_path: &BTreeMap<&Path, usize>) -> io::Result<Edges<'a>> {
    flag(&unit.args, "--extern")
        .filter(|value| *value != "proc_macro")
        .map(|value| {
            let (name, file) = value
                .split_once('=')
                .ok_or_else(|| invalid("unqualified rustc dependency"))?;
            let name = name.rsplit(':').next().unwrap_or(name);
            let path = unit.cwd.join(file);
            let dependency = by_path
                .get(path.as_path())
                .ok_or_else(|| invalid(format!("no rustc unit for {}", path.display())))?;
            Ok((*dependency, name))
        })
        .collect()
}

/// Each unit's dependency edges, numbered as the units that stay in the graph, or `None` for a
/// unit that no workspace unit reaches. A procedural macro from outside the root needs none of
/// its own dependencies when the indexer loads its library to expand it and its root file
/// writes every macro it exports; whatever only it reached then leaves the graph.
fn trimmed<'a>(
    units: &[Unit<'a>],
    ownership: &Ownership,
    by_path: &BTreeMap<&Path, usize>,
) -> io::Result<Vec<Option<Edges<'a>>>> {
    let mut edges = units
        .iter()
        .map(|unit| dependencies(unit, by_path))
        .collect::<io::Result<Vec<_>>>()?;
    for (unit, edges) in units.iter().zip(&mut edges) {
        if !ownership.owns(&unit.source)
            && unit.library()?.is_some()
            && fs::read_to_string(&unit.source).is_ok_and(|text| declares_its_macros(&text))
        {
            edges.clear();
        }
    }
    let mut kept = vec![false; units.len()];
    let mut pending: Vec<usize> = (0..units.len())
        .filter(|&index| ownership.owns(&units[index].source))
        .collect();
    while let Some(index) = pending.pop() {
        if !std::mem::replace(&mut kept[index], true) {
            pending.extend(edges[index].iter().map(|(dependency, _)| *dependency));
        }
    }
    let mut position = vec![0; units.len()];
    let mut next = 0;
    for (index, kept) in kept.iter().enumerate() {
        if *kept {
            position[index] = next;
            next += 1;
        }
    }
    Ok(edges
        .into_iter()
        .zip(kept)
        .map(|(edges, kept)| {
            kept.then(|| {
                edges
                    .into_iter()
                    .map(|(dependency, name)| (position[dependency], name))
                    .collect()
            })
        })
        .collect())
}

fn crate_vars(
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

/// The sysroot of the compiler the captured invocations ran and its standard library
/// sources. `probed` is the compiler Cargo named when asked; the build must have used it.
fn sysroot(
    project: &Project<'_>,
    capture: &Capture,
    probed: Option<&Path>,
) -> io::Result<(PathBuf, PathBuf)> {
    let compilers = capture
        .records
        .iter()
        .map(|record| text(record, "compiler"))
        .collect::<io::Result<BTreeSet<_>>>()?;
    if compilers.len() != 1 {
        return Err(invalid(
            "Cargo used more than one compiler for split contexts",
        ));
    }
    let compiler = compilers
        .first()
        .ok_or_else(|| invalid("Cargo did not report a compiler"))?;
    let same = |one: &Path, other: &Path| {
        one == other
            || one
                .canonicalize()
                .is_ok_and(|one| other.canonicalize().is_ok_and(|other| other == one))
    };
    if probed.is_some_and(|probed| !same(probed, Path::new(compiler))) {
        return Err(invalid(
            "Cargo compiled with another compiler than the one it named",
        ));
    }
    let output = project.run(compiler, &["--print", "sysroot"])?;
    if !output.status.success() {
        return Err(invalid("could not read the Cargo toolchain sysroot"));
    }
    let sysroot = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    let sysroot_src = sysroot.join("lib/rustlib/src/rust/library");
    if !sysroot_src.is_dir() {
        return Err(invalid(
            "the Cargo toolchain needs rust-src to index split contexts",
        ));
    }
    Ok((sysroot, sysroot_src))
}

fn index_names(
    units: &[Unit<'_>],
    ownership: &Ownership,
) -> io::Result<(Vec<String>, BTreeMap<String, String>)> {
    let mut names = Vec::new();
    let mut published = BTreeMap::new();
    let mut primary = BTreeSet::new();
    let mut regular = BTreeMap::<_, String>::new();
    for unit in units {
        let package = text(unit.package, "name")?;
        let version = text(unit.package, "version")?;
        let stem = unit
            .depfile
            .file_stem()
            .and_then(|part| part.to_str())
            .ok_or_else(|| invalid("missing compiler artifact stem"))?;
        let name = format!("{package}__gosanja_unit_{}", stem.replace('-', "_"));
        let member = ownership.owns(&unit.source);
        let test = unit.args.contains(&"--test");
        let mut cfg = unit.cfg();
        if test {
            cfg.remove("test");
        }
        let config = (
            text(unit.package, "id")?,
            &unit.source,
            cfg,
            flag(&unit.args, "--target").next(),
            unit.vars["OUT_DIR"].as_str(),
        );
        let public_name = if test
            && member
            && let Some(other) = regular.get(&config)
        {
            other.clone()
        } else if primary.insert((package, version, member.then_some(&unit.source))) {
            package.to_owned()
        } else {
            name.clone()
        };
        if !test && member {
            regular.entry(config).or_insert_with(|| public_name.clone());
        }
        if public_name != name {
            published.insert(name.clone(), public_name);
        }
        names.push(name);
    }
    Ok((names, published))
}

/// The units the graph is made of and, after a check that failed, what became of the targets
/// it touched.
fn selected<'a>(
    capture: &'a Capture,
    metadata: &'a Value,
    ownership: &Ownership,
    root: &Path,
) -> io::Result<(Vec<Unit<'a>>, Option<Failures>)> {
    let (units, unnamed) = cargo_units(capture, metadata)?;
    // Every invocation's dependencies are checked before a failed unit is let go, so that a
    // unit Cargo started on a dependency that then failed is a fault of the capture and not
    // one more target that did not compile.
    let by_path = producers(&units)?;
    for unit in &units {
        dependencies(unit, &by_path)?;
    }
    if !capture.failed {
        return Ok((units, None));
    }
    let (units, failures) = recovered(units, unnamed, ownership, root, metadata);
    Ok((units, Some(failures)))
}

pub(super) fn write(
    project: &Project<'_>,
    work: &Path,
    metadata: &Value,
    capture: &Capture,
    compiler: Option<&Path>,
) -> io::Result<Graph> {
    let ownership = Ownership::new(project.root, metadata);
    let (units, failures) = selected(capture, metadata, &ownership, project.root)?;
    let by_path = producers(&units)?;
    let (sysroot, sysroot_src) = sysroot(project, capture, compiler)?;
    let root = work.join("rust-project");
    fs::create_dir(&root)?;
    let (names, package_names) = index_names(&units, &ownership)?;
    let mut graph = Graph {
        root,
        documents: BTreeMap::new(),
        package_names,
        members: BTreeSet::new(),
        roots: BTreeSet::new(),
        failures,
    };
    let members = metadata["workspace_members"].as_array();
    let mut crates = Vec::new();
    let edges = trimmed(&units, &ownership, &by_path)?;
    let build_scripts = capture
        .messages
        .iter()
        .filter(|message| message["reason"] == "build-script-executed")
        .filter_map(|message| Some((message["out_dir"].as_str()?, message)))
        .collect();
    for (index, (unit, edges)) in units.iter().zip(edges).enumerate() {
        let Some(edges) = edges else {
            continue;
        };
        let deps: Vec<Value> = edges
            .into_iter()
            .map(|(dependency, name)| json!({"crate": dependency, "name": name}))
            .collect();
        let version = text(unit.package, "version")?;
        let workspace = ownership.owns(&unit.source);
        let origin = if workspace {
            project.root
        } else {
            Path::new(text(unit.package, "manifest_path")?)
                .parent()
                .ok_or_else(|| invalid("missing Cargo package directory"))?
        };
        let label = format!("unit-{index}");
        if !unit.source.is_file() || !unit.source.starts_with(origin) {
            return Err(invalid("compiled crate root missing from its package"));
        }
        let name = &names[index];
        let cfg = unit.cfg();
        let mut vars = crate_vars(unit, &cfg, &build_scripts)?;
        let mut dirs = vec![origin.to_owned()];
        if let Some(out_dir) = vars["OUT_DIR"].as_str() {
            dirs.push(out_dir.into());
        }
        if workspace {
            let listed = sources(unit, origin)?;
            vars[UNIT] = json!(label);
            if let Ok(root) = unit.source.canonicalize()
                && let Ok(root) = root.strip_prefix(origin)
            {
                graph.roots.insert(root.to_owned());
            }
            if unit.target["kind"][0] != "custom-build"
                && members.is_some_and(|members| members.contains(&unit.package["id"]))
            {
                graph.members.insert(label.clone());
            }
            graph.documents.insert(label, listed);
        }
        let library = unit.library()?;
        crates.push(json!({
            "root_module": unit.source, "edition": text(unit.target, "edition")?,
            "display_name": name, "version": version, "deps": deps,
            "cfg": cfg, "env": vars, "target": flag(&unit.args, "--target").next(),
            "is_workspace_member": workspace, "is_proc_macro": unit.is_proc_macro(),
            "proc_macro_dylib_path": library, "proc_macro_cwd": unit.cwd,
            "source": {"include_dirs": dirs, "exclude_dirs": [origin.join("target"), origin.join(".git")]}
        }));
    }
    serde_json::to_writer(
        fs::File::create(graph.root.join("rust-project.json"))?,
        &json!({
            "sysroot": sysroot, "sysroot_src": sysroot_src, "crates": crates,
        }),
    )?;
    Ok(graph)
}

#[cfg(test)]
mod tests {
    use super::{Capture, Failures, Ownership, Project, Unit, cargo_units, selected};
    use serde_json::{Value, json};
    use std::path::{Path, PathBuf};

    fn unit<'a>(
        target: &'a Value,
        package: &'a Value,
        args: &[&'a str],
        outputs: &[PathBuf],
    ) -> Unit<'a> {
        Unit {
            target,
            package,
            source: PathBuf::from("/project/mac/src/lib.rs"),
            cwd: Path::new("/project"),
            args: args.to_vec(),
            depfile: PathBuf::from("/out/mac.d"),
            outputs: outputs.to_vec(),
            vars: json!({}),
            failed: false,
        }
    }

    /// A compiler that answers `--print sysroot` with `sysroot`, which holds the standard
    /// library's sources.
    #[cfg(unix)]
    fn compiler(dir: &Path) -> (PathBuf, PathBuf) {
        use std::os::unix::fs::PermissionsExt as _;
        let sysroot = dir.join("sysroot");
        std::fs::create_dir_all(sysroot.join("lib/rustlib/src/rust/library")).unwrap();
        let program = dir.join("rustc");
        std::fs::write(
            &program,
            format!("#!/bin/sh\necho '{}'\n", sysroot.display()),
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        (program, sysroot)
    }

    #[cfg(unix)]
    #[test]
    fn the_build_must_have_used_the_compiler_cargo_named() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().canonicalize().unwrap();
        let (program, sysroot) = compiler(&dir);
        let out = dir.join("out");
        std::fs::create_dir(&out).unwrap();
        let Ok(project) = Project::new(&dir, &out) else {
            panic!("the project's environment");
        };
        let capture = Capture {
            messages: Vec::new(),
            records: vec![json!({"compiler": program})],
            failed: false,
        };

        let other = dir.join("other-rustc");
        std::fs::copy(&program, &other).unwrap();
        let refused = super::sysroot(&project, &capture, Some(&other)).unwrap_err();
        assert_eq!(
            refused.to_string(),
            "Cargo compiled with another compiler than the one it named"
        );

        // Another name for the same file is the same compiler.
        let link = dir.join("linked-rustc");
        std::os::unix::fs::symlink(&program, &link).unwrap();
        for named in [Some(link.as_path()), Some(program.as_path()), None] {
            let (found, sources) = super::sysroot(&project, &capture, named).unwrap();
            assert_eq!(found, sysroot);
            assert_eq!(sources, sysroot.join("lib/rustlib/src/rust/library"));
        }
    }

    #[test]
    fn a_proc_macro_checked_on_its_own_is_a_proc_macro_without_a_library() {
        let artifact = json!({"kind": ["proc-macro"]});
        let package = json!({});
        let checked = unit(
            &artifact,
            &package,
            &["--crate-type", "proc-macro", "--emit=dep-info,metadata"],
            &[],
        );
        assert!(checked.is_proc_macro());
        assert_eq!(checked.library().unwrap(), None);
    }

    #[test]
    fn a_linked_proc_macro_names_its_library_and_needs_one() {
        let artifact = json!({"kind": ["proc-macro"]});
        let package = json!({});
        let dir = tempfile::tempdir().unwrap();
        let dylib = dir.path().join("libmac.so");
        std::fs::write(&dylib, b"").unwrap();
        let linked = unit(
            &artifact,
            &package,
            &["--crate-type", "proc-macro", "--emit", "dep-info,link"],
            std::slice::from_ref(&dylib),
        );
        assert!(linked.is_proc_macro());
        assert_eq!(linked.library().unwrap(), Some(dylib.as_path()));
        let missing = unit(
            &artifact,
            &package,
            &["--crate-type", "proc-macro", "--emit=dep-info,link"],
            &[],
        );
        missing.library().unwrap_err();
        // A unit whose compiler failed linked nothing and is asked for nothing.
        let failed = Unit {
            failed: true,
            ..unit(
                &artifact,
                &package,
                &["--crate-type", "proc-macro", "--emit=dep-info,link"],
                &[],
            )
        };
        assert_eq!(failed.library().unwrap(), None);
    }

    #[test]
    fn units_of_a_package_are_ordered_libraries_first_and_test_harnesses_last() {
        let package = json!({});
        let library = json!({"kind": ["lib"], "name": "p"});
        let binary = json!({"kind": ["bin"], "name": "b"});
        let units = [
            unit(&library, &package, &["--test"], &[]),
            unit(&binary, &package, &[], &[]),
            unit(&library, &package, &[], &[]),
        ];
        let mut order = units.each_ref().map(Unit::priority);
        order.sort_unstable();
        assert_eq!(
            order,
            [(false, false, "p"), (false, true, "b"), (true, false, "p")]
        );
    }

    #[test]
    fn a_proc_macro_test_harness_is_no_proc_macro() {
        let artifact = json!({"kind": ["proc-macro"]});
        let package = json!({});
        let harness = unit(
            &artifact,
            &package,
            &["--test", "--emit=dep-info,link"],
            &[],
        );
        assert!(!harness.is_proc_macro());
        assert_eq!(harness.library().unwrap(), None);
    }

    /// A project of one package, `p`, with a library, and what a check of it left: invocation
    /// records and artifact messages over the out-dir `<root>/out`.
    struct Checked {
        dir: tempfile::TempDir,
        metadata: Value,
    }

    impl Checked {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().canonicalize().unwrap();
            std::fs::create_dir_all(root.join("src")).unwrap();
            std::fs::create_dir_all(root.join("out")).unwrap();
            std::fs::write(root.join("src/lib.rs"), "").unwrap();
            let metadata = json!({
                "workspace_members": ["p"],
                "packages": [{
                    "id": "p", "name": "p", "version": "0.1.0", "source": null,
                    "manifest_path": root.join("Cargo.toml"),
                    "targets": [Self::target(&root)],
                }],
            });
            Self { dir, metadata }
        }

        fn target(root: &Path) -> Value {
            json!({"name": "p", "kind": ["lib"], "src_path": root.join("src/lib.rs"), "edition": "2024"})
        }

        fn root(&self) -> PathBuf {
            self.dir.path().canonicalize().unwrap()
        }

        /// The invocation with `suffix` in its file names; `exit` is what the wrapper wrote of
        /// how the compiler ended, if it wrote anything.
        fn record(&self, suffix: &str, exit: Option<Value>, more: &[&str]) -> Value {
            let root = self.root();
            let mut args = vec![
                json!("--crate-name"),
                json!("p"),
                json!("src/lib.rs"),
                json!("--out-dir"),
                json!(root.join("out")),
                json!("-C"),
                json!(format!("extra-filename=-{suffix}")),
            ];
            args.extend(more.iter().map(|arg| json!(arg)));
            let mut record = json!({
                "cwd": root, "compiler": "rustc", "args": args,
                "env": {"CARGO_MANIFEST_DIR": root},
            });
            if let Some(exit) = exit {
                record["exit"] = exit;
            }
            record
        }

        fn artifact(&self, suffix: &str) -> Value {
            let root = self.root();
            json!({
                "reason": "compiler-artifact", "package_id": "p",
                "target": Self::target(&root),
                "filenames": [root.join(format!("out/libp-{suffix}.rmeta"))],
            })
        }

        /// The dependency file a failed compiler left for the invocation with `suffix`.
        fn left(&self, suffix: &str, read: &str) {
            let out = self.root().join("out");
            std::fs::write(
                out.join(format!("p-{suffix}.d")),
                format!(
                    "{0}/p-{suffix}.d: {read}\n\n{0}/libp-{suffix}.rmeta: {read}\n\n{read}:\n",
                    out.display()
                ),
            )
            .unwrap();
        }
    }

    fn ok() -> Value {
        json!({"code": 0})
    }

    fn rejected() -> Value {
        json!({"code": 1})
    }

    fn capture(records: Vec<Value>, messages: Vec<Value>, failed: bool) -> Capture {
        Capture {
            messages,
            records,
            failed,
        }
    }

    fn fault(capture: &Capture, metadata: &Value) -> String {
        match cargo_units(capture, metadata) {
            Ok(_) => panic!("the capture was taken as sound"),
            Err(error) => error.to_string(),
        }
    }

    #[test]
    fn a_capture_that_does_not_add_up_is_a_fault_whether_or_not_the_check_failed() {
        let case = Checked::new();
        for failed in [false, true] {
            // A compiler that succeeded and no artifact of it.
            let lone = capture(vec![case.record("1", Some(ok()), &[])], Vec::new(), failed);
            assert_eq!(
                fault(&lone, &case.metadata),
                "cannot match rustc unit p-1 to one Cargo artifact"
            );
            // A wrapper that did not live to say how its compiler ended.
            let cut = capture(vec![case.record("1", None, &[])], Vec::new(), failed);
            assert_eq!(
                fault(&cut, &case.metadata),
                "no exit status was recorded for rustc unit p-1"
            );
            // A compiler something ended: it did not judge the code.
            let killed = capture(
                vec![case.record("1", Some(json!({"code": null})), &[])],
                Vec::new(),
                failed,
            );
            assert_eq!(
                fault(&killed, &case.metadata),
                "the compiler of rustc unit p-1 ended without an exit code, as after a signal"
            );
            // An artifact Cargo reported and compiled nothing for.
            let fresh = capture(Vec::new(), vec![case.artifact("1")], failed);
            assert_eq!(
                fault(&fresh, &case.metadata),
                "captured the compiler for 0 of 1 Cargo artifacts"
            );
            // Two invocations for one artifact, while another artifact has none.
            let doubled = capture(
                vec![
                    case.record("1", Some(ok()), &[]),
                    case.record("1", Some(ok()), &[]),
                ],
                vec![case.artifact("1"), case.artifact("2")],
                failed,
            );
            assert_eq!(
                fault(&doubled, &case.metadata),
                "rustc unit p-1 matches a Cargo artifact another unit took"
            );
        }
        // A compiler that failed in a check that succeeded.
        let odd = capture(
            vec![case.record("1", Some(rejected()), &[])],
            Vec::new(),
            false,
        );
        assert_eq!(
            fault(&odd, &case.metadata),
            "the compiler of rustc unit p-1 failed in a check Cargo reported as successful"
        );
        // Two failed invocations that would write one dependency file.
        let twice = capture(
            vec![
                case.record("1", Some(rejected()), &[]),
                case.record("1", Some(rejected()), &["--test"]),
            ],
            Vec::new(),
            true,
        );
        assert_eq!(
            fault(&twice, &case.metadata),
            format!(
                "two rustc units write {}",
                case.root().join("out/p-1.d").display()
            )
        );
    }

    #[test]
    fn a_target_that_builds_as_a_library_and_fails_as_its_harness_is_two_units() {
        let case = Checked::new();
        let capture = capture(
            vec![
                case.record("1", Some(ok()), &[]),
                case.record("2", Some(rejected()), &["--test"]),
            ],
            vec![case.artifact("1")],
            true,
        );
        // A binary of the same name is another target: the source file tells them apart.
        let mut metadata = case.metadata.clone();
        metadata["packages"][0]["targets"]
            .as_array_mut()
            .unwrap()
            .push(
                json!({"name": "p", "kind": ["bin"], "src_path": case.root().join("src/main.rs")}),
            );
        let (units, unnamed) = cargo_units(&capture, &metadata).unwrap();
        assert_eq!(unnamed, Vec::<String>::new());
        let seen: Vec<_> = units
            .iter()
            .map(|unit| (unit.failed, unit.cfg().contains("test"), unit.outputs.len()))
            .collect();
        assert_eq!(seen, [(false, false, 1), (true, true, 0)]);
        assert_eq!(units[1].described(), "p lib \"p\" as a test harness");
    }

    #[test]
    fn a_failed_invocation_no_target_accounts_for_is_named_and_is_no_unit() {
        let case = Checked::new();
        let mut record = case.record("1", Some(rejected()), &[]);
        record["args"][1] = json!("q");
        let capture = capture(vec![record], Vec::new(), true);
        let (units, unnamed) = cargo_units(&capture, &case.metadata).unwrap();
        assert!(units.is_empty());
        assert_eq!(unnamed, ["rustc unit q-1"]);
        // It is said among what could not be analysed, and the target nothing compiled too.
        let root = case.root();
        let ownership = Ownership::new(&root, &case.metadata);
        let (_, failures) = selected(&capture, &case.metadata, &ownership, &root).unwrap();
        assert_eq!(
            failures.unwrap(),
            Failures {
                dropped: vec!["rustc unit q-1".to_owned()],
                unmatched: vec!["p lib \"p\"".to_owned()],
                ..Failures::default()
            }
        );
    }

    #[test]
    fn a_failed_unit_is_kept_when_what_it_read_is_known_and_dropped_alone_when_not() {
        let case = Checked::new();
        let root = case.root();
        let ownership = Ownership::new(&root, &case.metadata);
        let capture = capture(
            vec![
                case.record("1", Some(ok()), &[]),
                case.record("2", Some(rejected()), &["--test"]),
            ],
            vec![case.artifact("1")],
            true,
        );
        let select = || {
            let (units, failures) = selected(&capture, &case.metadata, &ownership, &root).unwrap();
            let failed: Vec<bool> = units.iter().map(|unit| unit.failed).collect();
            (failed, failures.unwrap())
        };
        let harness = || vec!["p lib \"p\" as a test harness".to_owned()];

        // No dependency file: the compiler stopped before it wrote one.
        let (failed, failures) = select();
        assert_eq!(failed, [false]);
        assert_eq!(
            failures,
            Failures {
                dropped: harness(),
                ..Failures::default()
            }
        );
        // One that names a file that is not there.
        case.left("2", "src/gone.rs");
        assert_eq!(select().1.dropped, harness());
        // One that does not name the unit's own root.
        std::fs::write(root.join("src/other.rs"), "").unwrap();
        case.left("2", "src/other.rs");
        assert_eq!(select().1.dropped, harness());
        // The compiler's account of the unit.
        case.left("2", "src/lib.rs");
        let (failed, failures) = select();
        assert_eq!(failed, [false, true]);
        assert_eq!(
            failures,
            Failures {
                analysed: harness(),
                ..Failures::default()
            }
        );
    }

    #[test]
    fn a_failed_unit_that_is_not_the_projects_is_named_and_left_to_the_trimming() {
        let case = Checked::new();
        // The analysed root is another directory: the package is a dependency of it.
        let elsewhere = case.root().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        let ownership = Ownership::new(&elsewhere, &case.metadata);
        let capture = capture(
            vec![case.record("1", Some(rejected()), &[])],
            Vec::new(),
            true,
        );
        let (units, failures) = selected(&capture, &case.metadata, &ownership, &elsewhere).unwrap();
        assert_eq!(units.len(), 1);
        assert_eq!(
            failures.unwrap(),
            Failures {
                outside: vec!["p lib \"p\"".to_owned()],
                // Its package is a member by the metadata, and it was compiled.
                ..Failures::default()
            }
        );
    }

    #[test]
    fn a_unit_started_on_a_dependency_that_then_failed_is_a_fault_before_anything_is_dropped() {
        let case = Checked::new();
        let root = case.root();
        let ownership = Ownership::new(&root, &case.metadata);
        let missing = root.join("out/libgone-9.rmeta");
        let extern_arg = format!("gone={}", missing.display());
        for failed in [false, true] {
            // The consumer failed too and left no dependency file: still the fault.
            let exit = Some(if failed { rejected() } else { ok() });
            let messages = if failed {
                Vec::new()
            } else {
                vec![case.artifact("1")]
            };
            let capture = capture(
                vec![case.record("1", exit, &["--extern", &extern_arg])],
                messages,
                failed,
            );
            let Err(error) = selected(&capture, &case.metadata, &ownership, &root) else {
                panic!("a missing producer was let through");
            };
            assert_eq!(
                error.to_string(),
                format!("no rustc unit for {}", missing.display())
            );
        }
    }

    #[test]
    fn member_targets_nothing_compiled_are_listed_and_those_needing_features_are_not() {
        let case = Checked::new();
        let root = case.root();
        let mut metadata = case.metadata.clone();
        let targets = metadata["packages"][0]["targets"].as_array_mut().unwrap();
        targets.push(
            json!({"name": "waits", "kind": ["test"], "src_path": root.join("tests/waits.rs")}),
        );
        targets.push(json!({"name": "gated", "kind": ["bin"], "src_path": root.join("src/gated.rs"), "required-features": ["extra"]}));
        metadata["packages"].as_array_mut().unwrap().push(json!({
            "id": "outsider", "name": "outsider", "version": "1.0.0",
            "manifest_path": "/registry/outsider/Cargo.toml",
            "targets": [{"name": "outsider", "kind": ["lib"], "src_path": "/registry/outsider/src/lib.rs"}],
        }));
        let ownership = Ownership::new(&root, &metadata);
        case.left("1", "src/lib.rs");
        let capture = capture(
            vec![case.record("1", Some(rejected()), &[])],
            Vec::new(),
            true,
        );
        let (_, failures) = selected(&capture, &metadata, &ownership, &root).unwrap();
        assert_eq!(
            failures.unwrap(),
            Failures {
                analysed: vec!["p lib \"p\"".to_owned()],
                unmatched: vec!["p test \"waits\"".to_owned()],
                ..Failures::default()
            }
        );
    }
}
