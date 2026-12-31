//! A test harness has no dependants. If only harnesses failed, the other units of a
//! completed --keep-going check still account for every production compilation.
use super::{Check, Invocation, Known, Unit, lexical, listings};
use crate::build::dep_info_unbuilt;
use serde_json::Value;
use std::fs;
use std::path::Path;

/// Match each invocation without an artifact to a compiler error for that target.
/// An error from Cargo itself (for instance a build script) can hide an entire subtree.
pub(super) fn harnesses<'a>(
    check: &Check<'_>,
    known: &Known,
    unmatched: impl Iterator<Item = &'a Path>,
) -> Option<Vec<Unit>> {
    let log = std::str::from_utf8(&check.output.stderr).ok()?;
    let mut failures = 0;
    for line in log.lines().filter(|line| line.starts_with("error")) {
        line.strip_prefix("error: could not compile `")?;
        failures += 1;
    }
    if failures == 0 || check.reusing || check.output.status.code().is_none() {
        return None;
    }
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
            "build-finished" => finished = message["success"] == false,
            "compiler-message" if message["message"]["level"] == "error" => errors.push(message),
            _ => (),
        }
    }
    if !finished {
        return None;
    }
    let mut units = Vec::new();
    for depfile in unmatched {
        let call = known.get(depfile)?;
        if call.test != super::TestMode::Harness
            || call.opaque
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
        // A syntax error can stop rustc before it writes dep-info. In that case the harness
        // is accounted for but proves no file membership.
        let files = files(call, check.root, depfile);
        units.push(Unit {
            package: error["package_id"].as_str()?.to_owned(),
            target: error["target"].clone(),
            test: true,
            opaque: files.is_none(),
            enables_test: true,
            files: files.unwrap_or_default(),
            depfile: depfile.to_owned(),
            fresh: false,
        });
    }
    (units.len() == failures).then_some(units)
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
