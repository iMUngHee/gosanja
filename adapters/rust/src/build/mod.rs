//! Build targets and the compilation evidence for their files.

mod cache;
mod dep;
mod diagnostics;
mod scripts;
mod units;
pub use dep::{dep_info, dep_info_unbuilt};
pub(crate) use diagnostics::Failures;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Output;

use gosanja_schema::contract::{
    Anchor, BuildRow, Diagnostic, FileFact, LayerResult, LayerStatus, SkippedFile, TargetFact,
};
use gosanja_schema::snapshot::{FileTest, TargetRoot};
use scip::types::{Index, PositionEncoding, SymbolRole};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::path::canonical;
use crate::target::normalize_kind;

#[derive(Debug)]
struct Target {
    package: String,
    identity: Value,
    row: TargetFact,
}

fn key_component(value: &str) -> String {
    use std::fmt::Write as _;
    let mut key = String::new();
    for ch in value.chars() {
        if ch.is_whitespace() || ch.is_control() || matches!(ch, '%' | '\u{feff}') {
            for byte in ch.encode_utf8(&mut [0; 4]).as_bytes() {
                let _ = write!(key, "%{byte:02X}");
            }
        } else {
            key.push(ch);
        }
    }
    key
}

fn target_root(file: &str, target: &crate::target::Target, index: &Index) -> Option<TargetRoot> {
    let document = index
        .documents
        .iter()
        .find(|doc| doc.relative_path == file)?;
    if !valid_encoding(document) {
        return None;
    }
    let mut roots = document
        .occurrences
        .iter()
        .filter(|occurrence| {
            occurrence.symbol_roles & SymbolRole::Definition as i32 != 0
                && crate::syntax::convert(occurrence, Some)
                    .is_some_and(|(range, _)| range.0[..2] == [0, 0])
                && target.has_root(&occurrence.symbol)
        })
        .map(|occurrence| occurrence.symbol.as_str());
    let symbol = roots.next()?;
    roots
        .all(|candidate| candidate == symbol)
        .then(|| TargetRoot {
            symbol: symbol.into(),
            anchor: Some(Anchor {
                file: file.into(),
                line: 0,
                col: Some(0),
                name: None,
            }),
        })
}

fn targets(
    meta: &Value,
    root: &Path,
    index: &Index,
) -> (BTreeMap<String, Target>, Option<&'static str>) {
    let mut targets = BTreeMap::new();
    let mut diagnostic = None;
    for package in meta["packages"].as_array().into_iter().flatten() {
        if !meta["workspace_members"]
            .as_array()
            .is_some_and(|ids| ids.contains(&package["id"]))
        {
            continue;
        }
        let (Some(package_id), Some(package_name)) =
            (package["id"].as_str(), package["name"].as_str())
        else {
            continue;
        };
        for target in package["targets"].as_array().into_iter().flatten() {
            let (Some(src), Some(name), Some(kinds)) = (
                target["src_path"].as_str(),
                target["name"].as_str(),
                target["kind"].as_array(),
            ) else {
                continue;
            };
            let src = Path::new(src);
            let normal = units::lexical(src);
            let Ok(relative) = normal.strip_prefix(root) else {
                continue;
            };
            if canonical(src).is_ok_and(|path| !path.starts_with(root)) {
                continue;
            }
            let kinds: Option<Vec<_>> = kinds.iter().map(Value::as_str).collect();
            let Some(kind) = kinds.as_deref().and_then(normalize_kind) else {
                diagnostic = Some("target-kind-unknown");
                continue;
            };
            let key = format!(
                "cargo:{}:{kind}:{}",
                key_component(package_name),
                key_component(name)
            );
            if key.len() > 1024 {
                return (BTreeMap::new(), Some("target-key-invalid"));
            }
            let features: BTreeSet<_> = target["required-features"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            let row = TargetFact {
                key: key.clone(),
                kind: kind.into(),
                name: name.into(),
                root: relative.to_str().and_then(|file| {
                    let target = crate::target::Target::new(kind, name);
                    target_root(&file.replace('\\', "/"), &target, index)
                }),
                required_features: (!features.is_empty()).then(|| features.into_iter().collect()),
                test: matches!(kind, "test" | "bench").then_some(true),
            };
            if targets
                .insert(
                    key,
                    Target {
                        package: package_id.into(),
                        identity: target.clone(),
                        row,
                    },
                )
                .is_some()
            {
                return (BTreeMap::new(), Some("duplicate-target"));
            }
        }
    }
    (targets, diagnostic)
}

fn valid_encoding(doc: &scip::types::Document) -> bool {
    matches!(
        doc.position_encoding.enum_value(),
        Ok(PositionEncoding::UTF8CodeUnitOffsetFromLineStart
            | PositionEncoding::UTF16CodeUnitOffsetFromLineStart
            | PositionEncoding::UTF32CodeUnitOffsetFromLineStart)
    )
}

fn files(index: &Index, root: &Path) -> BTreeMap<String, PathBuf> {
    index
        .documents
        .iter()
        .filter(|doc| valid_encoding(doc))
        .filter_map(|doc| {
            let file = doc.relative_path.as_str();
            if file.contains('\\') || file.split('/').any(|s| matches!(s, "" | "." | "..")) {
                return None;
            }
            let canonical = canonical(root.join(file)).ok()?;
            (canonical.starts_with(root) && canonical.is_file() && fs::read(&canonical).is_ok())
                .then(|| (file.to_owned(), canonical))
        })
        .collect()
}

#[derive(Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts establish or veto test evidence"
)]
struct Evidence {
    targets: BTreeSet<String>,
    eligible: bool,
    production: bool,
    contradicts: bool,
    target_only: bool,
    unadmitted: bool,
    aliased: bool,
}

fn hash(path: &Path) -> Option<[u8; 32]> {
    fs::read(path)
        .ok()
        .map(|bytes| Sha256::digest(bytes).into())
}

/// Positive item evidence and the build rows from one set of checks.
#[derive(Debug, Default)]
pub struct Build {
    rows: Vec<BuildRow>,
    skipped: Vec<SkippedFile>,
    diagnostics: Vec<&'static str>,
    failure: Option<&'static str>,
    /// Exact document names for which syntax may use a test gate.
    pub eligible: BTreeSet<String>,
    /// Exact document names whose item evidence could not be decided.
    pub withheld: BTreeSet<String>,
}

impl Build {
    fn failed(files: &BTreeMap<String, PathBuf>, code: &'static str) -> Self {
        Self {
            failure: Some(code),
            withheld: files.keys().cloned().collect(),
            ..Self::default()
        }
    }

    /// Write the build side-car and return its result entry.
    ///
    /// # Errors
    /// If the side-car could not be written.
    pub fn publish(self, out: &Path) -> io::Result<LayerResult> {
        if self.failure.is_none() {
            let mut file = io::BufWriter::new(fs::File::create(out.join("build.jsonl"))?);
            for row in self.rows {
                serde_json::to_writer(&mut file, &row)?;
                file.write_all(b"\n")?;
            }
            file.flush()?;
        }
        Ok(LayerResult {
            status: if self.failure.is_some() {
                LayerStatus::Failed
            } else {
                LayerStatus::Ok
            },
            diagnostics: (self.failure.is_some() || !self.diagnostics.is_empty()).then(|| {
                self.failure
                    .into_iter()
                    .chain(self.diagnostics)
                    .map(|code| Diagnostic {
                        code: code.into(),
                        message: None,
                    })
                    .collect()
            }),
            skipped: (!self.skipped.is_empty()).then_some(self.skipped),
            merged: None,
        })
    }
}

type Launch<'a> = dyn FnMut(&str, &[OsString], &[(&str, &OsStr)]) -> io::Result<Output> + 'a;

/// The start of every note the adapter prints on standard error.
const NOTE: &str = "gosanja-adapter-rust: ";

/// The checks' own options, in the order they run. The last takes Cargo's default targets, every
/// library and binary: `--lib` fails when no package of the workspace has a library.
const CHECKS: [&[&str]; 4] = [
    &["--all-targets"],
    &["--all-targets", "--profile", "test"],
    &["--all-targets", "--all-features"],
    &[],
];

/// Shared directories in the cache, and what this run learnt of the units there.
struct InCache<'a> {
    /// The generation is one an earlier run left: every check has to be explained by what
    /// that run recorded and this one observed.
    reused: bool,
    /// The dep-info files of recorded invocations whose files changed and that this run has
    /// not seen Cargo run yet.
    changed: BTreeSet<PathBuf>,
    hashes: cache::Hashes,
    sources: &'a cache::Sources,
}

/// What one check came to.
enum Step {
    Done(Output, units::Run),
    /// In a generation an earlier run left, the check could not be accepted.
    Refused(String),
}

/// What the four checks came to.
enum Sequence {
    Done(Vec<units::Run>),
    Refused(usize, String),
    /// A check that the layer needs failed, with its output when it ran.
    Failed(usize, Option<Output>),
}

/// The four checks. They run in one pair of directories, so that each compiles only what the
/// earlier ones did not, until one cannot be explained by what the earlier ones left: that
/// check and every later one then run in directories of their own.
struct Checks<'a> {
    work: PathBuf,
    shared_dir: PathBuf,
    compiler: &'a Path,
    host: &'a str,
    root: &'a Path,
    known: units::Known,
    scripts: scripts::Scripts,
    shared: bool,
    /// Every check so far ran in the shared directories and was explained there.
    clean: bool,
    cached: Option<InCache<'a>>,
}

impl<'a> Checks<'a> {
    fn new(out: &Path, compiler: &'a Path, host: &'a str, root: &'a Path) -> Self {
        let work = out.join("work");
        Self {
            shared_dir: work.join("checks"),
            work,
            compiler,
            host,
            root,
            known: units::Known::new(),
            scripts: scripts::Scripts::default(),
            shared: true,
            clean: true,
            cached: None,
        }
    }

    /// Share the directories under `work` in the cache, starting from `reuse` when an earlier
    /// run left them.
    fn in_cache(&mut self, work: &Path, reuse: Option<cache::Reuse>, sources: &'a cache::Sources) {
        self.shared_dir = work.join("checks");
        let reused = reuse.is_some();
        let reuse = reuse.unwrap_or_default();
        self.known = reuse.known;
        self.scripts = reuse.scripts;
        self.cached = Some(InCache {
            reused,
            changed: reuse.changed,
            hashes: reuse.hashes,
            sources,
        });
    }

    fn reused(&self) -> bool {
        self.cached.as_ref().is_some_and(|cached| cached.reused)
    }

    fn cargo(&self, dir: &Path, extra: &[&str], launch: &mut Launch<'_>) -> io::Result<Output> {
        let target = dir.join("target");
        let build = dir.join("build");
        let env = [
            ("RUSTC", self.compiler.as_os_str()),
            ("RUSTC_WRAPPER", OsStr::new("")),
            ("RUSTC_WORKSPACE_WRAPPER", OsStr::new("")),
            ("CARGO_TARGET_DIR", target.as_os_str()),
            ("CARGO_BUILD_BUILD_DIR", build.as_os_str()),
        ];
        let args: Vec<_> = [
            "check",
            "--workspace",
            "--keep-going",
            "--locked",
            "--message-format=json",
            "-v",
        ]
        .into_iter()
        .chain(extra.iter().copied())
        .map(OsString::from)
        .collect();
        launch("cargo", &args, &env)
    }

    fn read(&self, dir: &Path, output: &Output, known: &mut units::Known) -> units::Run {
        units::read(
            &units::Check {
                output,
                compiler: self.compiler,
                host: self.host,
                root: self.root,
                target: &dir.join("target"),
                build: &dir.join("build"),
                reusing: self.reused() || !known.is_empty(),
            },
            known,
        )
    }

    /// Whether the shared directories explain check `i`'s output: the reason when they do not.
    fn explain(
        &mut self,
        dir: &Path,
        output: &Output,
        known: &mut units::Known,
    ) -> Result<units::Run, String> {
        self.scripts.verify(&output.stdout)?;
        let run = self.read(dir, output, known);
        if let Some(stale) = run.stale {
            return Err(stale.reason().into());
        }
        let Some(cached) = self.cached.as_mut().filter(|cached| cached.reused) else {
            return Ok(run);
        };
        for depfile in &run.live {
            cached.changed.remove(depfile);
        }
        let fresh: Vec<_> = run
            .units
            .iter()
            .filter(|unit| unit.fresh && cached.changed.contains(&unit.depfile))
            .map(|unit| unit.depfile.display().to_string())
            .chain(self.scripts.take_fresh_changed())
            .collect();
        if !fresh.is_empty() {
            return Err(format!(
                "{} changed units reported fresh: {}",
                fresh.len(),
                fresh.join(", ")
            ));
        }
        if !run.complete {
            return Err("the check's units are not all explained".into());
        }
        Ok(run)
    }

    /// Take what check `i` in the shared directories observed.
    fn accepted(&mut self, i: usize, run: &units::Run) {
        let observed = self.scripts.take_observed();
        if let Some(cached) = &mut self.cached {
            cached
                .hashes
                .observe(run, observed, self.scripts.first_runs(), cached.sources);
            let reused = run.units.iter().filter(|unit| unit.fresh).count();
            eprintln!(
                "{NOTE}build check {i} in the cache: {reused} reused, {} compiled",
                run.live.len()
            );
        }
    }

    /// Check `i` and the units it compiled.
    fn run(&mut self, i: usize, extra: &[&str], launch: &mut Launch<'_>) -> io::Result<Step> {
        let reused = self.reused();
        if self.shared {
            let dir = self.shared_dir.clone();
            let attempt = self.cargo(&dir, extra, launch);
            if reused && i < 2 && !attempt.as_ref().is_ok_and(|output| output.status.success()) {
                return attempt.map(|output| Step::Done(output, units::Run::incomplete()));
            }
            let mut known = std::mem::take(&mut self.known);
            let explained = match &attempt {
                Ok(output) if output.status.success() => self.explain(&dir, output, &mut known),
                _ => Err("the check did not succeed".into()),
            };
            match explained {
                Ok(run) => {
                    self.known = known;
                    self.accepted(i, &run);
                    return attempt.map(|output| Step::Done(output, run));
                }
                Err(reason) if reused => return Ok(Step::Refused(reason)),
                // The first check found the directories empty: it is a check on its own.
                Err(_) if i == 0 => {
                    self.clean = false;
                    self.shared = false;
                    return attempt.map(|output| {
                        let run = self.read(&dir, &output, &mut units::Known::new());
                        self.accepted(i, &run);
                        Step::Done(output, run)
                    });
                }
                Err(reason) => {
                    eprintln!(
                        "{NOTE}build check {i} runs again in directories of its own: {reason}"
                    );
                    self.shared = false;
                }
            }
        }
        self.clean = false;
        self.scripts.take_observed();
        let dir = self.work.join(format!("check-{i}"));
        let output = self.cargo(&dir, extra, launch)?;
        let run = self.read(&dir, &output, &mut units::Known::new());
        Ok(Step::Done(output, run))
    }

    /// Run the four checks, and record in `unstable` every file of the root that changed
    /// while they ran.
    fn sequence(
        &mut self,
        launch: &mut Launch<'_>,
        documents: &BTreeMap<String, PathBuf>,
        before: &BTreeMap<PathBuf, [u8; 32]>,
        unstable: &mut BTreeSet<PathBuf>,
    ) -> Sequence {
        let mut runs = Vec::new();
        let mut failures = Failures::default();
        for (i, extra) in CHECKS.into_iter().enumerate() {
            let (result, mut run) = match self.run(i, extra, launch) {
                Ok(Step::Done(result, run)) => (result, run),
                Ok(Step::Refused(reason)) => return Sequence::Refused(i, reason),
                Err(_) if i < 2 => return Sequence::Failed(i, None),
                Err(_) => {
                    self.clean = false;
                    runs.push(units::Run::incomplete());
                    continue;
                }
            };
            if !result.status.success() {
                // Only the supplemental feature check may lose dependants of a library.
                let accepted = match run.recovery {
                    Some(units::Recovery::Leaves) => true,
                    Some(units::Recovery::Library) => i == 2,
                    None => false,
                };
                if !accepted && i < 2 {
                    return Sequence::Failed(i, Some(result));
                }
                run.complete &= accepted;
                if accepted {
                    failures.report(&result);
                }
            }
            for path in run
                .units
                .iter()
                .flat_map(|unit| &unit.files)
                .map(|listing| listing.canonical.clone())
                .filter(|path| path.starts_with(self.root))
                .chain(documents.values().cloned())
            {
                if hash(&path).as_ref() != before.get(&path) || !before.contains_key(&path) {
                    unstable.insert(path);
                }
            }
            runs.push(run);
        }
        Sequence::Done(runs)
    }
}

fn probe(launch: &mut Launch<'_>, tool: &str, args: &[&str]) -> Option<String> {
    let output = launch(
        tool,
        &args.iter().map(OsString::from).collect::<Vec<_>>(),
        &[],
    )
    .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8(output.stdout).ok())
        .flatten()
}

fn compiler_version(launch: &mut Launch<'_>) -> Option<(PathBuf, String)> {
    let sysroot = probe(launch, "rustc", &["--print", "sysroot"])?;
    let compiler = Path::new(sysroot.trim()).join(if cfg!(windows) {
        "bin/rustc.exe"
    } else {
        "bin/rustc"
    });
    let path = compiler.to_str().filter(|_| compiler.is_absolute())?;
    let version = probe(launch, path, &["-vV"])?;
    Some((compiler, version))
}

/// Run the four checks needed by build or syntax.
///
/// The launcher supplies the project environment before applying the check's overrides. With
/// `cache`, the checks share directories kept there between runs, when an earlier run's are
/// trusted.
pub(crate) fn collect(
    project: &crate::project::Project<'_>,
    out: &Path,
    meta: &Value,
    index: &Index,
    syntax_hashes: Option<&BTreeMap<String, [u8; 32]>>,
    cache: Option<&Path>,
    platform: Option<&str>,
) -> Build {
    let launch: &mut Launch<'_> = &mut |tool, args, vars| project.run_with(tool, args, vars);
    let root = project.root;
    let documents = files(index, root);
    let (targets, diagnostic) = targets(meta, root, index);
    if let Some(code @ ("duplicate-target" | "target-key-invalid")) = diagnostic {
        return Build::failed(&documents, code);
    }
    let Some((compiler, version)) = compiler_version(launch) else {
        return Build::failed(&documents, "check-failed");
    };
    let Some(host) =
        platform.or_else(|| version.lines().find_map(|line| line.strip_prefix("host: ")))
    else {
        return Build::failed(&documents, "check-failed");
    };
    let before: BTreeMap<_, _> = documents
        .values()
        .filter_map(|path| hash(path).map(|sum| (path.clone(), sum)))
        .collect();
    let parsed_unstable: BTreeSet<_> = documents
        .iter()
        .filter_map(|(file, path)| {
            let parsed = syntax_hashes.and_then(|hashes| hashes.get(file));
            parsed
                .filter(|parsed| Some(*parsed) != before.get(path))
                .map(|_| path.clone())
        })
        .collect();
    let sources = cache::Sources::new(meta);
    let mut cache = cache.and_then(|dir| {
        cache::Cache::open(dir, root, out, || {
            cache::identity(project, meta, &compiler, &version, launch)
        })
    });
    let (runs, unstable) = loop {
        // A refused sequence's runs are discarded, and so is what they found unstable.
        let mut unstable = parsed_unstable.clone();
        let mut checks = Checks::new(out, &compiler, host, root);
        if let Some(open) = &mut cache {
            checks.in_cache(&open.work(), open.take_reuse(), &sources);
        }
        match checks.sequence(launch, &documents, &before, &mut unstable) {
            Sequence::Done(runs) => {
                let Checks {
                    known,
                    scripts,
                    clean,
                    cached,
                    ..
                } = checks;
                if let (Some(open), Some(mut cached), true) = (&cache, cached, clean)
                    && let Err(e) = open.save(known, scripts, &mut cached.hashes)
                {
                    eprintln!("{NOTE}build cache state cannot be written: {e}");
                }
                break (runs, unstable);
            }
            Sequence::Refused(i, reason) => {
                eprintln!("{NOTE}build check {i} in the cache: {reason}");
                let renewed = cache
                    .as_mut()
                    .map(|open| open.renew(format!("build check {i} was refused")));
                if let Some(Err(e)) = renewed {
                    eprintln!(
                        "{NOTE}build cache cannot start a new generation: {e}; the checks run again without it"
                    );
                    cache = None;
                }
            }
            Sequence::Failed(i, _) if cache.is_some() => {
                eprintln!(
                    "{NOTE}build check {i} failed in the cache; the checks run again without it"
                );
                cache = None;
            }
            Sequence::Failed(_, result) => {
                if let Some(result) = result {
                    Failures::default().report(&result);
                }
                return Build::failed(&documents, "check-failed");
            }
        }
    };
    summarise(root, documents, targets, diagnostic, &runs, &unstable)
}

#[expect(
    clippy::too_many_lines,
    reason = "membership and test marks share the same accounting of compiler evidence"
)]
fn summarise(
    root: &Path,
    documents: BTreeMap<String, PathBuf>,
    targets: BTreeMap<String, Target>,
    diagnostic: Option<&'static str>,
    runs: &[units::Run],
    unstable: &BTreeSet<PathBuf>,
) -> Build {
    let admitted: BTreeSet<_> = documents.values().cloned().collect();
    let mut seen = BTreeSet::new();
    let mut evidence = BTreeMap::<PathBuf, Evidence>::new();
    let mut membership_incomplete = false;
    for (run, data) in runs.iter().enumerate() {
        for unit in &data.units {
            let target = targets.iter().find(|(_, target)| {
                target.package == unit.package
                    && ["name", "kind", "src_path"]
                        .iter()
                        .all(|field| target.identity[field] == unit.target[field])
            });
            if let Some((key, _)) = target {
                seen.insert(key);
            }
            if unit.opaque {
                membership_incomplete = true;
                continue;
            }
            let root_admitted = unit.target["src_path"]
                .as_str()
                .is_some_and(|path| admitted.contains(&units::lexical(Path::new(path))));
            for listing in &unit.files {
                if !admitted.contains(&listing.canonical) {
                    continue;
                }
                let ev = evidence
                    .entry(listing.canonical.clone())
                    .or_insert_with(|| Evidence {
                        target_only: true,
                        ..Evidence::default()
                    });
                ev.aliased |= listing.aliased;
                if let Some((key, _)) = target {
                    ev.targets.insert(key.clone());
                }
                if unit.test && run >= 2 {
                    continue;
                }
                ev.unadmitted |= !root_admitted;
                if unit.test {
                    ev.eligible |= target.is_some();
                    ev.target_only &= target
                        .is_some_and(|(_, t)| matches!(t.row.kind.as_str(), "bench" | "test"));
                } else {
                    ev.production = true;
                    ev.contradicts |= unit.enables_test;
                }
            }
        }
    }
    for (file, path) in &documents {
        if units::lexical(&root.join(file)) != *path
            && let Some(ev) = evidence.get_mut(path)
        {
            ev.aliased = true;
        }
    }
    let complete = runs.iter().all(|run| run.complete) && seen.len() == targets.len();
    let blocked = runs[2].recovery == Some(units::Recovery::Library);
    membership_incomplete |= !complete || blocked;
    let mut layer = Build {
        rows: targets
            .into_values()
            .map(|target| BuildRow::Target(target.row))
            .collect(),
        diagnostics: diagnostic
            .into_iter()
            .chain(
                runs.iter()
                    .any(|run| run.recovery == Some(units::Recovery::Leaves))
                    .then_some("targets-not-compiled"),
            )
            .chain(blocked.then_some("all-features-check-failed"))
            .collect(),
        ..Build::default()
    };
    for (file, path) in documents {
        let ev = evidence.get(&path);
        if !complete
            || unstable.contains(&path)
            || ev.is_some_and(|ev| ev.contradicts || (ev.unadmitted && ev.eligible))
        {
            layer.withheld.insert(file.clone());
        }
        let eligible =
            !layer.withheld.contains(&file) && ev.is_some_and(|ev| ev.eligible && !ev.aliased);
        if eligible {
            layer.eligible.insert(file.clone());
        }
        let code = if let Some(ev) = ev.filter(|ev| !ev.targets.is_empty()) {
            let test = (eligible && !ev.production).then_some(if ev.target_only {
                FileTest::Target
            } else {
                FileTest::Cfg
            });
            layer.rows.push(BuildRow::File(FileFact {
                file: file.clone(),
                targets: Some(ev.targets.iter().cloned().collect()),
                test,
                constraint: None,
            }));
            membership_incomplete.then_some("targets-incomplete")
        } else {
            Some("target-unknown")
        };
        if let Some(code) = code {
            layer.skipped.push(SkippedFile {
                file,
                code: code.into(),
            });
        }
    }
    layer
}
