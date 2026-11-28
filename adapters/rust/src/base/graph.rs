use super::capture::Capture;
use crate::build::dep_info;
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
}

/// The entry of a unit's crate environment that carries the unit's label. A unit's name does
/// not tell it apart from the others, and the analyser takes two crates that are equal in
/// everything it reads for one; the label does both.
pub(super) const UNIT: &str = "GOSANJA_UNIT";

struct Unit<'a> {
    artifact: &'a Value,
    package: &'a Value,
    source: PathBuf,
    cwd: &'a Path,
    args: Vec<&'a str>,
    depfile: PathBuf,
    outputs: Vec<PathBuf>,
    vars: Value,
}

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
    fn read(
        record: &'a Value,
        artifacts: &BTreeMap<PathBuf, Vec<&'a Value>>,
        packages: &BTreeMap<&str, &'a Value>,
    ) -> io::Result<Self> {
        let args = strings(&record["args"])?;
        let cwd = Path::new(text(record, "cwd")?);
        let out = Path::new(required_flag(&args, "--out-dir")?);
        let name = required_flag(&args, "--crate-name")?;
        let suffix = flag(&args, "-C")
            .find_map(|option| option.strip_prefix("extra-filename="))
            .unwrap_or_default();
        let stem = format!("{name}{suffix}");
        let mut matches = Vec::new();
        for artifact in artifacts.get(out).into_iter().flatten() {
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
                matches.push((*artifact, source, outputs));
            }
        }
        let [(artifact, source, outputs)] = matches.as_mut_slice() else {
            return Err(invalid(format!(
                "cannot match rustc unit {stem} to one Cargo artifact"
            )));
        };
        let package = *packages
            .get(text(artifact, "package_id")?)
            .ok_or_else(|| invalid("Cargo artifact is missing package metadata"))?;
        Ok(Self {
            artifact,
            package,
            source: std::mem::take(source),
            cwd,
            args,
            depfile: out.join(format!("{stem}.d")),
            outputs: std::mem::take(outputs),
            vars: record["env"].clone(),
        })
    }

    fn is_proc_macro(&self) -> bool {
        self.artifact["target"]["kind"][0] == "proc-macro" && !self.args.contains(&"--test")
    }

    /// The macro library the indexer loads. Cargo also checks a proc-macro workspace member
    /// on its own, emitting only metadata; that unit has no library, and the members that use
    /// the macro depend on the unit that linked one.
    fn library(&self) -> io::Result<Option<&Path>> {
        let links =
            flag(&self.args, "--emit").any(|kinds| kinds.split(',').any(|kind| kind == "link"));
        if !self.is_proc_macro() || !links {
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
        let target = &self.artifact["target"];
        (
            self.args.contains(&"--test"),
            !(target["kind"][0] == "lib" || target["kind"][0] == "proc-macro"),
            target["name"].as_str().unwrap_or_default(),
        )
    }
}

fn cargo_units<'a>(capture: &'a Capture, metadata: &'a Value) -> io::Result<Vec<Unit<'a>>> {
    let mut artifacts = BTreeMap::<PathBuf, Vec<_>>::new();
    let mut count = 0;
    for artifact in capture
        .messages
        .iter()
        .filter(|item| item["reason"] == "compiler-artifact")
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
                    .push(artifact);
            }
        }
    }
    let packages = metadata["packages"]
        .as_array()
        .ok_or_else(|| invalid("Cargo metadata has no packages"))?
        .iter()
        .map(|package| Ok((text(package, "id")?, package)))
        .collect::<io::Result<BTreeMap<_, _>>>()?;
    let mut units = capture
        .records
        .iter()
        .map(|record| Unit::read(record, &artifacts, &packages))
        .collect::<io::Result<Vec<_>>>()?;
    if units.len() != count {
        return Err(invalid(format!(
            "captured {} of {count} Cargo units",
            units.len()
        )));
    }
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
    Ok(units)
}

/// The files of the project that the compiler read for `unit`, by their real paths from
/// `origin`: what the unit's dependency file lists.
fn sources(unit: &Unit<'_>, origin: &Path) -> io::Result<BTreeSet<PathBuf>> {
    let input = fs::read_to_string(&unit.depfile)?;
    let mut outputs = vec![unit.depfile.clone()];
    if unit.artifact["target"]["kind"][0] == "custom-build" {
        outputs.push(unit.depfile.with_extension(std::env::consts::EXE_EXTENSION));
    } else {
        outputs.extend_from_slice(&unit.outputs);
    }
    let prerequisites = dep_info(&input, &outputs).ok_or_else(|| {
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
    Ok(read)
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
        if script["package_id"] != unit.artifact["package_id"]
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

pub(super) fn write(
    project: &Project<'_>,
    work: &Path,
    metadata: &Value,
    capture: &Capture,
    compiler: Option<&Path>,
) -> io::Result<Graph> {
    let units = cargo_units(capture, metadata)?;
    let mut by_path = BTreeMap::new();
    for (index, unit) in units.iter().enumerate() {
        for path in &unit.outputs {
            if by_path.insert(path.as_path(), index).is_some() {
                return Err(invalid("artifact belongs to multiple units"));
            }
        }
    }
    let (sysroot, sysroot_src) = sysroot(project, capture, compiler)?;
    let root = work.join("rust-project");
    fs::create_dir(&root)?;
    let ownership = Ownership::new(project.root, metadata);
    let (names, package_names) = index_names(&units, &ownership)?;
    let mut graph = Graph {
        root,
        documents: BTreeMap::new(),
        package_names,
    };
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
            if !unit.source.canonicalize().is_ok_and(|root| {
                root.strip_prefix(origin)
                    .is_ok_and(|path| listed.contains(path))
            }) {
                return Err(invalid(
                    "compiled crate root missing from its dependency file",
                ));
            }
            vars[UNIT] = json!(label);
            graph.documents.insert(label, listed);
        }
        let library = unit.library()?;
        crates.push(json!({
            "root_module": unit.source, "edition": text(&unit.artifact["target"], "edition")?,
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
    use super::{Capture, Project, Unit};
    use serde_json::{Value, json};
    use std::path::{Path, PathBuf};

    fn unit<'a>(
        artifact: &'a Value,
        package: &'a Value,
        args: &[&'a str],
        outputs: &[PathBuf],
    ) -> Unit<'a> {
        Unit {
            artifact,
            package,
            source: PathBuf::from("/project/mac/src/lib.rs"),
            cwd: Path::new("/project"),
            args: args.to_vec(),
            depfile: PathBuf::from("/out/mac.d"),
            outputs: outputs.to_vec(),
            vars: json!({}),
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
        let artifact = json!({"target": {"kind": ["proc-macro"]}});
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
        let artifact = json!({"target": {"kind": ["proc-macro"]}});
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
    }

    #[test]
    fn a_proc_macro_test_harness_is_no_proc_macro() {
        let artifact = json!({"target": {"kind": ["proc-macro"]}});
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
}
