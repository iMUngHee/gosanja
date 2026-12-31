use crate::project::Project;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const RECORDS: &str = "GOSANJA_RUSTC_RECORDS";
const PROBE: &str = "GOSANJA_RUSTC_PROBE";
/// The extension of the file beside an invocation's record that holds how its compiler ended.
const EXIT: &str = "exit";

pub(crate) fn wrapper() -> Option<io::Result<ExitCode>> {
    if let Some(record) = env::var_os(PROBE) {
        return Some(probed(Path::new(&record)));
    }
    let records = PathBuf::from(env::var_os(RECORDS)?);
    Some(record_and_run(&records))
}

/// Runs the compiler as Cargo asked and, when Cargo asked for its version, writes which
/// compiler that is and what it answered to `record`.
fn probed(record: &Path) -> io::Result<ExitCode> {
    let mut invocation = env::args_os().skip(1);
    let compiler = invocation
        .next()
        .ok_or_else(|| io::Error::other("missing compiler path"))?;
    let args: Vec<OsString> = invocation.collect();
    let output = Command::new(&compiler)
        .args(&args)
        .env_remove(PROBE)
        .stderr(std::process::Stdio::inherit())
        .output()?;
    // Cargo asks for host cfgs too. Only its target probes have --target.
    if args.iter().any(|arg| arg == "--print=cfg")
        && let Some(target) = args.windows(2).find(|pair| pair[0] == "--target")
    {
        use std::io::Write as _;
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(record.with_extension("targets"))?;
        writeln!(file, "{}", target[1].to_string_lossy())?;
    }
    if args == ["-vV"] && output.status.success() {
        fs::write(
            record,
            serde_json::to_vec(&json!({
                "compiler": compiler.to_str(),
                "version": String::from_utf8_lossy(&output.stdout),
            }))?,
        )?;
    }
    io::Write::write_all(&mut io::stdout().lock(), &output.stdout)?;
    Ok(ExitCode::from(
        output
            .status
            .code()
            .and_then(|code| u8::try_from(code).ok())
            .unwrap_or(1),
    ))
}

/// The compiler Cargo runs for this project and what it answers `-vV` with: the one it
/// resolved from its configuration, the environment and the toolchain files, not the first
/// `rustc` on `PATH`. Cargo asks its compiler for its version before anything else, through
/// the wrapper, when the target directory is one it has not used; `cargo tree` makes it ask
/// and builds nothing.
pub(super) fn compiler(
    project: &Project<'_>,
    work: &Path,
) -> io::Result<(PathBuf, String, BTreeSet<String>)> {
    let record = work.join("compiler.json");
    let wrapper = env::current_exe()?;
    let output = project.run_with(
        "cargo",
        &["tree", "--locked"],
        &[
            (PROBE, record.as_os_str()),
            ("CARGO_TARGET_DIR", work.join("probe-target").as_os_str()),
            (
                "CARGO_BUILD_BUILD_DIR",
                work.join("probe-build").as_os_str(),
            ),
            ("RUSTC_WRAPPER", wrapper.as_os_str()),
            ("RUSTC_WORKSPACE_WRAPPER", OsStr::new("")),
        ],
    )?;
    let recorded: Value = fs::read(&record)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .ok_or_else(|| {
            io::Error::other(format!(
                "Cargo did not ask its compiler for a version: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ))
        })?;
    let compiler = recorded["compiler"]
        .as_str()
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("the compiler's path is not UTF-8"))?;
    let targets = match fs::read_to_string(record.with_extension("targets")) {
        Ok(text) => text.lines().map(str::to_owned).collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => BTreeSet::new(),
        Err(e) => return Err(e),
    };
    Ok((
        compiler,
        recorded["version"].as_str().unwrap_or_default().to_owned(),
        targets,
    ))
}

fn create_record(records: &Path) -> io::Result<(fs::File, PathBuf)> {
    // A long build can reuse a wrapper's process ID before the records are read.
    let pid = std::process::id();
    let mut sequence = 0_u64;
    loop {
        let path = records.join(format!("{pid}-{sequence}.json"));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(writer) => return Ok((writer, path.with_extension(EXIT))),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => sequence += 1,
            Err(error) => return Err(error),
        }
    }
}

fn record_and_run(records: &Path) -> io::Result<ExitCode> {
    let mut invocation = env::args_os().skip(1);
    let compiler = invocation
        .next()
        .ok_or_else(|| io::Error::other("missing compiler path"))?;
    let args: Vec<OsString> = invocation.collect();
    let mut recorded = None;
    // Cargo requests JSON diagnostics for its own compilations. A build script
    // can also invoke the wrapper through Cargo's RUSTC, for compiler probes.
    if args.iter().any(|arg| arg == "--error-format=json")
        && args.iter().any(|arg| {
            arg.to_str()
                .is_some_and(|arg| arg.starts_with("--emit=") && arg.contains("dep-info"))
        })
    {
        let dir = env::current_dir()?;
        let vars: BTreeMap<_, _> = env::vars_os()
            .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
            .filter(|(key, _)| {
                key.starts_with("CARGO_PKG_")
                    || matches!(
                        key.as_str(),
                        "OUT_DIR" | "CARGO_MANIFEST_DIR" | "CARGO_MANIFEST_PATH" | "CARGO_BIN_NAME"
                    )
            })
            .collect();
        let args = args
            .iter()
            .map(|arg| arg.to_str())
            .collect::<Option<Vec<_>>>();
        let (writer, exit) = create_record(records)?;
        serde_json::to_writer(
            writer,
            &json!({ "cwd": dir, "compiler": compiler.to_str(),
                    "args": args, "env": vars }),
        )?;
        recorded = Some(exit);
    }
    let status = Command::new(compiler)
        .args(args)
        .env_remove(RECORDS)
        .status()?;
    if let Some(path) = recorded {
        // A compiler ended by a signal has no code: it did not judge what it was given.
        fs::write(path, json!({ "code": status.code() }).to_string())?;
    }
    Ok(ExitCode::from(
        status
            .code()
            .and_then(|code| u8::try_from(code).ok())
            .unwrap_or(1),
    ))
}

pub(super) struct Capture {
    pub messages: Vec<Value>,
    /// One for each compiler invocation, with how the compiler ended under `exit` when the
    /// wrapper lived to write it: `{"code": <number>}`, or `{"code": null}` after a signal.
    pub records: Vec<Value>,
    /// Whether the check failed. It ran to its end either way.
    pub failed: bool,
}

/// Whether Cargo ran the check to its end and said that it failed, which it says in its last
/// message. A check that was interrupted leaves a prefix that looks like a smaller build.
fn completed_as_failed(messages: &[Value]) -> bool {
    messages
        .iter()
        .any(|message| message["reason"] == "build-finished" && message["success"] == false)
}

/// The invocation records under `dir`, each with its exit file's content under `exit`.
fn records(dir: &Path) -> io::Result<Vec<Value>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|extension| extension == EXIT) {
            continue;
        }
        let mut record: Value = serde_json::from_reader(fs::File::open(&path)?)?;
        // Without the file, the record says nothing of how its compiler ended, which the
        // reader of the records takes for the fault it is.
        if let Ok(exit) = fs::read(path.with_extension(EXIT)) {
            record["exit"] = serde_json::from_slice(&exit)?;
        }
        found.push(record);
    }
    Ok(found)
}

fn split_contexts(messages: &[Value]) -> bool {
    let mut packages = BTreeSet::new();
    let mut outputs = BTreeSet::new();
    let mut features = BTreeMap::new();
    for message in messages {
        if message["reason"] == "compiler-artifact" {
            let target = &message["target"];
            if let (Some(package), Some(source), Some(name)) = (
                message["package_id"].as_str(),
                target["src_path"].as_str(),
                target["name"].as_str(),
            ) {
                let current = &message["features"];
                if features
                    .insert((package, source, name), current)
                    .is_some_and(|prior| prior != current)
                {
                    return true;
                }
            }
            continue;
        }
        if message["reason"] != "build-script-executed" {
            continue;
        }
        if let (Some(package), Some(out)) =
            (message["package_id"].as_str(), message["out_dir"].as_str())
            && outputs.insert((package, out))
            && !packages.insert(package)
        {
            return true;
        }
    }
    false
}

pub(super) enum Build {
    Native,
    Replay(PathBuf),
    Split(Capture),
}

pub(super) fn collect(project: &Project<'_>, work: &Path, metadata: &Value) -> io::Result<Build> {
    let no_dependencies = metadata["resolve"]["nodes"]
        .as_array()
        .is_some_and(|nodes| {
            nodes
                .iter()
                .all(|node| node["deps"].as_array().is_some_and(Vec::is_empty))
        });
    let no_build_targets = metadata["packages"].as_array().is_some_and(|packages| {
        packages.iter().all(|package| {
            package["targets"].as_array().is_some_and(|targets| {
                targets.iter().all(|target| {
                    target["kind"][0] != "custom-build" && target["kind"][0] != "proc-macro"
                })
            })
        })
    });
    if no_dependencies && no_build_targets {
        return Ok(Build::Native);
    }
    let records = work.join("rustc-records");
    fs::create_dir(&records)?;
    let wrapper = env::current_exe()?;
    let target = work.join("unit-target");
    let build = work.join("unit-build");
    let output = project.run_with(
        "cargo",
        &[
            "check",
            "--workspace",
            "--all-targets",
            "--locked",
            // What does not depend on a target that fails is still compiled.
            "--keep-going",
            "--message-format=json",
        ],
        &[
            (RECORDS, records.as_os_str()),
            ("CARGO_TARGET_DIR", target.as_os_str()),
            ("CARGO_BUILD_BUILD_DIR", build.as_os_str()),
            ("RUSTC_WRAPPER", wrapper.as_os_str()),
            ("RUSTC_WORKSPACE_WRAPPER", OsStr::new("")),
        ],
    )?;
    let messages: Vec<Value> = output
        .stdout
        .split(|byte| *byte == b'\n')
        .filter_map(|line| serde_json::from_slice(line).ok())
        .collect();
    if !split_contexts(&messages) {
        if output.status.success()
            && messages
                .iter()
                .any(|message| message["reason"] == "build-finished" && message["success"] == true)
        {
            let path = work.join("cargo-build-messages.jsonl");
            fs::write(&path, &output.stdout)?;
            return Ok(Build::Replay(path));
        }
        return Ok(Build::Native);
    }
    let failed = !output.status.success();
    if failed {
        if !completed_as_failed(&messages) {
            return Err(io::Error::other(
                "Cargo check did not complete after reporting multiple build contexts",
            ));
        }
        // Cargo's own account of what failed, which no compiler invocation need show.
        for message in &messages {
            if let Some(rendered) = message["message"]["rendered"].as_str() {
                eprint!("{rendered}");
            }
        }
        eprint!("{}", String::from_utf8_lossy(&output.stderr));
    }
    Ok(Build::Split(Capture {
        messages,
        records: self::records(&records)?,
        failed,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_check_cargo_ran_to_its_end_counts_as_failed() {
        let split =
            json!({"reason":"build-script-executed","package_id":"shared","out_dir":"/out/host"});
        let finished = |success: bool| json!({"reason":"build-finished","success":success});
        assert!(completed_as_failed(&[split.clone(), finished(false)]));
        assert!(!completed_as_failed(std::slice::from_ref(&split)));
        assert!(!completed_as_failed(&[split, finished(true)]));
    }

    #[test]
    fn a_reused_process_id_keeps_both_compiler_records_and_their_exits() {
        let dir = tempfile::tempdir().unwrap();
        for code in [0, 1] {
            let (writer, exit) = create_record(dir.path()).unwrap();
            serde_json::to_writer(writer, &json!({"invocation":code})).unwrap();
            fs::write(exit, json!({"code":code}).to_string()).unwrap();
        }
        let found = records(dir.path()).unwrap();
        assert_eq!(found.len(), 2);
        for code in [0, 1] {
            assert!(found.contains(&json!({"invocation":code,"exit":{"code":code}})));
        }
    }

    #[test]
    fn a_missing_record_directory_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let error = create_record(&dir.path().join("missing")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_record_carries_how_its_compiler_ended_when_that_was_written() {
        let dir = tempfile::tempdir().unwrap();
        for (name, exit) in [
            ("1", Some(r#"{"code":0}"#)),
            ("2", Some(r#"{"code":null}"#)),
            ("3", None),
        ] {
            fs::write(
                dir.path().join(format!("{name}.json")),
                format!(r#"{{"cwd":"{name}"}}"#),
            )
            .unwrap();
            if let Some(exit) = exit {
                fs::write(dir.path().join(format!("{name}.exit")), exit).unwrap();
            }
        }
        let mut found = records(dir.path()).unwrap();
        found.sort_by_key(|record| record["cwd"].as_str().map(str::to_owned));
        assert_eq!(
            found,
            [
                json!({"cwd":"1","exit":{"code":0}}),
                json!({"cwd":"2","exit":{"code":null}}),
                json!({"cwd":"3"}),
            ]
        );
    }

    #[test]
    fn distinct_build_script_outputs_are_order_independent() {
        let mut messages = [
            json!({"reason":"build-script-executed","package_id":"shared","out_dir":"/out/host"}),
            json!({"reason":"build-script-executed","package_id":"shared","out_dir":"/out/target"}),
        ];
        assert!(split_contexts(&messages));
        messages.reverse();
        assert!(split_contexts(&messages));
        messages[1] = messages[0].clone();
        assert!(!split_contexts(&messages));
    }

    #[test]
    fn different_features_are_detected_without_a_build_script() {
        let build = |feature| {
            json!({
                "reason":"compiler-artifact", "package_id":"shared",
                "target":{"name":"shared","src_path":"/shared/src/lib.rs"}, "features":[feature]
            })
        };
        let first = build("host");
        let second = build("target");
        assert!(split_contexts(&[first.clone(), second]));
        assert!(!split_contexts(&[first.clone(), first]));
    }
}
