use super::units::{Unit, cargo_units, crate_vars, flag, invalid, sources, text, unmatched};
use super::{Failures, Graph, UNIT};
use crate::base::capture::Capture;
use crate::index::scip::Published;
use crate::ownership::Ownership;
use crate::path::canonical;
use crate::project::Project;
use crate::syntax::declares_its_macros;
use crate::target::{Target, normalize_kind};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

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
    let (unmatched, roots) = unmatched(&units, metadata).into_iter().unzip();
    let mut failures = Failures {
        unmatched,
        roots,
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
                failures.roots.insert(unit.source.clone());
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

/// The sysroot of the compiler the captured invocations ran and its standard library
/// sources. `probed` is the compiler Cargo named when asked; the build must have used it.
pub(super) fn sysroot(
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
            || canonical(one).is_ok_and(|one| canonical(other).is_ok_and(|other| other == one))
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

/// A name for each unit that no other unit of the graph has, and what each is published as.
fn index_names(units: &[Unit<'_>]) -> io::Result<(Vec<String>, BTreeMap<String, Published>)> {
    let mut names = Vec::new();
    let mut published = BTreeMap::new();
    for unit in units {
        let package = text(unit.package, "name")?;
        let stem = unit
            .depfile
            .file_stem()
            .and_then(|part| part.to_str())
            .ok_or_else(|| invalid("missing compiler artifact stem"))?;
        let name = format!("{package}__gosanja_unit_{}", stem.replace('-', "_"));
        let kinds: Vec<_> = unit.target["kind"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        published.insert(
            name.clone(),
            Published {
                package: package.to_owned(),
                target: Target::new(
                    normalize_kind(&kinds).unwrap_or("other"),
                    text(unit.target, "name")?,
                ),
            },
        );
        names.push(name);
    }
    Ok((names, published))
}

/// The units the graph is made of and, after a check that failed, what became of the targets
/// it touched.
pub(super) fn selected<'a>(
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

pub(in crate::base) fn write(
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
    let (names, published) = index_names(&units)?;
    let mut graph = Graph {
        root,
        documents: BTreeMap::new(),
        units: published,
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
            if let Ok(root) = canonical(&unit.source)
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
