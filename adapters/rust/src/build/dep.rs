use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn paths(text: &str) -> Option<Vec<String>> {
    let mut paths = Vec::new();
    let mut path = String::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            ':' => return None,
            ch if ch.is_control() => return None,
            '\\' if chars.peek() == Some(&' ') => {
                chars.next();
                path.push(' ');
            }
            ' ' if !path.is_empty() => paths.push(std::mem::take(&mut path)),
            ' ' => (),
            ch => path.push(ch),
        }
    }
    if !path.is_empty() {
        paths.push(path);
    }
    Some(paths)
}

/// Parse rustc's dep-info format. Check the ordered phony rules before deduplication:
/// a newline in a path is written verbatim by rustc and can otherwise look like two paths.
#[must_use]
pub fn dep_info(text: &str, outputs: &[PathBuf]) -> Option<Vec<PathBuf>> {
    let mut lines = text.split('\n').filter(|line| !line.is_empty());
    let mut remaining: BTreeSet<_> = outputs.iter().cloned().collect();
    let mut prerequisites = None;
    for _ in outputs {
        let (output, listed) = lines.next()?.split_once(':')?;
        let [output] = paths(output)?.try_into().ok()?;
        if !remaining.remove(&PathBuf::from(output)) {
            return None;
        }
        let listed = paths(listed.strip_prefix(' ')?)?;
        if listed.iter().collect::<BTreeSet<_>>().len() != listed.len()
            || prerequisites.as_ref().is_some_and(|prior| *prior != listed)
        {
            return None;
        }
        prerequisites = Some(listed);
    }
    let prerequisites = prerequisites?;
    for expected in &prerequisites {
        let [actual] = paths(lines.next()?.strip_suffix(':')?)?.try_into().ok()?;
        if &actual != expected {
            return None;
        }
    }
    if !lines.all(|line| line.starts_with("# env-dep:") || line.starts_with("# checksum:")) {
        return None;
    }
    Some(prerequisites.into_iter().map(PathBuf::from).collect())
}

/// The prerequisites of the dependency file `depfile` of a compiler that failed.
///
/// Cargo lists no outputs for such a compiler to check the file's rules against. The rules
/// are then the file's own: `depfile`'s must be among them and each must name a file beside
/// it, and the rest of the file is held to what [`dep_info`] checks.
#[must_use]
pub fn dep_info_unbuilt(text: &str, depfile: &Path) -> Option<Vec<PathBuf>> {
    let mut outputs = Vec::new();
    for line in text.split('\n').filter(|line| !line.is_empty()) {
        let Some((output, listed)) = line.split_once(':') else {
            break;
        };
        if listed.is_empty() {
            break;
        }
        let [output] = paths(output)?.try_into().ok()?;
        let output = PathBuf::from(output);
        if output.parent() != depfile.parent() {
            return None;
        }
        outputs.push(output);
    }
    if !outputs.iter().any(|output| output == depfile) {
        return None;
    }
    dep_info(text, &outputs)
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNBUILT: &str = "/out/broken-1.d: tests/broken.rs tests/common/mod.rs\n\n/out/libbroken-1.rmeta: tests/broken.rs tests/common/mod.rs\n\ntests/broken.rs:\ntests/common/mod.rs:\n";

    #[test]
    fn a_failed_compilers_file_is_read_by_its_own_rules() {
        assert_eq!(
            dep_info_unbuilt(UNBUILT, Path::new("/out/broken-1.d")),
            Some(vec![
                PathBuf::from("tests/broken.rs"),
                PathBuf::from("tests/common/mod.rs")
            ])
        );
    }

    #[test]
    fn a_failed_compilers_file_must_be_the_invocations_and_whole() {
        let depfile = Path::new("/out/broken-1.d");
        // Another invocation's file.
        assert_eq!(dep_info_unbuilt(UNBUILT, Path::new("/out/other-2.d")), None);
        // A rule for a file that is not beside the dependency file.
        let elsewhere = UNBUILT.replace("/out/libbroken-1.rmeta", "/elsewhere/libbroken-1.rmeta");
        assert_eq!(dep_info_unbuilt(&elsewhere, depfile), None);
        // Rules that disagree about what was read.
        let differing = UNBUILT.replacen(" tests/common/mod.rs\n\n/out/lib", "\n\n/out/lib", 1);
        assert_eq!(dep_info_unbuilt(&differing, depfile), None);
        // A phony rule missing.
        let short = UNBUILT.replace("tests/common/mod.rs:\n", "");
        assert_eq!(dep_info_unbuilt(&short, depfile), None);
        // No rule at all.
        assert_eq!(dep_info_unbuilt("tests/broken.rs:\n", depfile), None);
    }
}
