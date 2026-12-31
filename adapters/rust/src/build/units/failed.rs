//! Evidence from a completed --keep-going check. A failure can leave a compiler
//! diagnostic and dependency file even when there is no artifact.
use super::{Check, Invocation, Known, Recovery, TestMode, Unit, lexical, listings};
use crate::build::dep_info_unbuilt;
use serde_json::Value;
use std::fs;
use std::path::Path;

// A script that fails to run already has its compiler artifact. It can block
// dependent units without leaving a compiler error or an unmatched invocation.
fn failures(check: &Check<'_>) -> Option<(Recovery, usize, Vec<Value>)> {
    if check.reusing || check.output.status.code().is_none() {
        return None;
    }
    let log = std::str::from_utf8(&check.output.stderr).ok()?;
    let mut failures = 0;
    let mut script_failed = false;
    for line in log.lines().filter(|line| line.starts_with("error")) {
        if line.starts_with("error: failed to run custom build command for `") {
            script_failed = true;
        } else {
            line.strip_prefix("error: could not compile `")?;
            failures += 1;
        }
    }
    let mut script_built = false;
    let mut errors = Vec::new();
    let mut finished = false;
    for line in check
        .output
        .stdout
        .split(|b| *b == b'\n')
        .filter(|line| !line.is_empty())
    {
        let message: Value = serde_json::from_slice(line).ok()?;
        match message["reason"].as_str()? {
            "compiler-artifact" if message["target"]["kind"][0] == "custom-build" => {
                script_built = true;
            }
            "build-finished" => finished = message["success"] == false,
            "compiler-message" if message["message"]["level"] == "error" => errors.push(message),
            _ => (),
        }
    }
    if !finished {
        return None;
    }
    let recovery = match (script_failed, failures) {
        (true, 0) if script_built && errors.is_empty() => Recovery::Blocked,
        (false, 1..) => Recovery::Leaves,
        _ => return None,
    };
    Some((recovery, failures, errors))
}

/// Match each invocation without an artifact to a compiler error for that target.
pub(super) fn units<'a>(
    check: &Check<'_>,
    known: &Known,
    unmatched: impl Iterator<Item = &'a Path>,
) -> Option<(Recovery, Vec<Unit>)> {
    let (mut recovery, failures, errors) = failures(check)?;
    let mut units = Vec::new();
    for depfile in unmatched {
        let call = known.get(depfile)?;
        if call.opaque
            || call
                .target
                .as_ref()
                .is_some_and(|target| target != check.host)
        {
            return None;
        }
        let root = lexical(&check.root.join(call.root.as_ref()?));
        let mut matching = errors.iter().filter(|msg| {
            let target = &msg["target"];
            target["src_path"]
                .as_str()
                .is_some_and(|path| lexical(Path::new(path)) == root)
                && target["name"]
                    .as_str()
                    .is_some_and(|name| name.replace('-', "_") == call.name)
        });
        let error = matching.next()?;
        if matching
            .any(|msg| msg["package_id"] != error["package_id"] || msg["target"] != error["target"])
        {
            return None;
        }
        let kind = error["target"]["kind"]
            .as_array()?
            .iter()
            .map(Value::as_str)
            .collect::<Option<Vec<_>>>()?;
        let kind = crate::target::normalize_kind(&kind)?;
        let test = call.test == TestMode::Harness
            || (call.test == TestMode::Cfg && matches!(kind, "bench" | "test"));
        // Only a test compilation can lose its dep-info without hiding production reads.
        let files = files(call, check.root, depfile);
        if !test {
            if !files.as_ref()?.iter().any(|file| file.canonical == root) {
                return None;
            }
            match kind {
                "bin" | "example" => (),
                "lib" => recovery = Recovery::Blocked,
                _ => return None,
            }
        }
        units.push(Unit {
            package: error["package_id"].as_str()?.to_owned(),
            target: error["target"].clone(),
            test,
            opaque: files.is_none(),
            enables_test: call.test != TestMode::Off,
            files: files.unwrap_or_default(),
            depfile: depfile.to_owned(),
            fresh: false,
        });
    }
    (units.len() == failures).then_some((recovery, units))
}

fn files(call: &Invocation, root: &Path, depfile: &Path) -> Option<Vec<super::Listing>> {
    let relative = call.root.as_ref()?.is_relative();
    let paths = dep_info_unbuilt(&fs::read_to_string(depfile).ok()?, depfile)?;
    if !relative && paths.iter().any(|path| path.is_relative()) {
        return None;
    }
    let mut complete = true;
    let files = listings(paths.into_iter().map(|p| root.join(p)), &mut complete);
    complete.then_some(files)
}
