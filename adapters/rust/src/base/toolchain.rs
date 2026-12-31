//! The compiler Cargo runs for the project, and whether the analyser was checked against it.
//!
//! The analyser reads the standard library's sources from that compiler's sysroot and expands
//! procedural macros with the server it ships, whose protocol belongs to the release.

use super::capture;
use crate::project::Project;
use crate::result::Problem;
use std::path::PathBuf;

/// The lowest and the highest compiler release, as major and minor, on which the analyser was
/// seen to expand a procedural macro (`adapters/rust/analyser/pin.toml`).
pub(super) const LOWEST: (u32, u32) = (1, 90);
pub(super) const HIGHEST: (u32, u32) = (1, 101);

/// How a compiler stands to the releases the analyser was checked on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Standing {
    /// One of the releases checked, or one between them.
    Checked,
    /// Newer than any checked, or no release at all: a nightly, a beta, or a version that
    /// cannot be read.
    Untested,
    /// Older than the oldest whose macro server the analyser speaks to.
    Unsupported,
}

/// The standing of the compiler that answers `-vV` with `version`.
pub(super) fn standing(version: &str) -> Standing {
    let release = version
        .lines()
        .find_map(|line| line.strip_prefix("release: "))
        .unwrap_or_default();
    let mut numbers = release.split('.').map(str::parse::<u32>);
    let (Some(Ok(major)), Some(Ok(minor)), Some(Ok(_)), None) = (
        numbers.next(),
        numbers.next(),
        numbers.next(),
        numbers.next(),
    ) else {
        return Standing::Untested;
    };
    if (major, minor) < LOWEST {
        Standing::Unsupported
    } else if (major, minor) > HIGHEST {
        Standing::Untested
    } else {
        Standing::Checked
    }
}

/// The compiler of a project.
#[derive(Debug)]
pub(super) struct Toolchain {
    pub compiler: PathBuf,
    pub target: String,
    /// What it calls itself, for a message.
    pub release: String,
    pub standing: Standing,
    pub sysroot: PathBuf,
    /// Whether the sysroot holds the standard library's sources.
    pub sources: bool,
}

/// Asks Cargo which compiler it runs for the project, and that compiler for its sysroot.
pub(super) fn find(project: &Project<'_>, work: &std::path::Path) -> Result<Toolchain, Problem> {
    let missing = |detail: String| Problem::new("toolchain-missing", detail);
    let (compiler, version, targets) =
        capture::compiler(project, work).map_err(|error| missing(error.to_string()))?;
    let output = project
        .run(&compiler, &["--print", "sysroot"])
        .map_err(|error| missing(error.to_string()))?;
    if !output.status.success() {
        return Err(missing(format!(
            "{} does not print its sysroot",
            compiler.display()
        )));
    }
    let sysroot = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    let target = project
        .selected()
        .or_else(|| targets.first().map(String::as_str))
        .or_else(|| version.lines().find_map(|line| line.strip_prefix("host: ")))
        .ok_or_else(|| missing("rustc did not report its host".into()))?;
    if targets.len() > 1
        || targets.iter().any(|name| name != target)
        || !gosanja_schema::snapshot::Context::is_target(target)
    {
        return Err(Problem::new(
            "target-unsupported",
            "select one built-in Rust target with --target",
        ));
    }
    if project.selected().is_some() {
        let list = project
            .run(&compiler, &["--print", "target-list"])
            .map_err(|e| missing(e.to_string()))?;
        if !list.status.success()
            || !String::from_utf8_lossy(&list.stdout)
                .lines()
                .any(|name| name == target)
        {
            return Err(Problem::new(
                "target-unsupported",
                format!("unknown Rust target {target}"),
            ));
        }
    }
    Ok(Toolchain {
        target: target.to_owned(),
        release: version
            .lines()
            .find_map(|line| line.strip_prefix("release: "))
            .map_or_else(
                || "of no release it names".to_owned(),
                |release| format!("rustc {release}"),
            ),
        standing: standing(&version),
        sources: sysroot
            .join("lib/rustlib/src/rust/library/core/src/lib.rs")
            .is_file(),
        sysroot,
        compiler,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answering(release: &str) -> String {
        format!(
            "rustc {release} (0123456789 2026-01-01)\nbinary: rustc\nrelease: {release}\nhost: x86_64-unknown-linux-gnu\n"
        )
    }

    #[test]
    fn a_release_is_judged_by_its_major_and_minor_numbers() {
        for (release, expected) in [
            ("1.89.0", Standing::Unsupported),
            ("1.89.9", Standing::Unsupported),
            ("0.200.0", Standing::Unsupported),
            ("1.90.0", Standing::Checked),
            ("1.99.1", Standing::Checked),
            ("1.100.0", Standing::Checked),
            ("1.100.7", Standing::Checked),
            ("1.101.0", Standing::Checked),
            ("1.101.7", Standing::Checked),
            ("1.102.0", Standing::Untested),
            ("2.0.0", Standing::Untested),
        ] {
            assert_eq!(standing(&answering(release)), expected, "{release}");
        }
    }

    #[test]
    fn what_is_no_release_is_untested() {
        for release in [
            "1.95.0-nightly",
            "1.95.0-beta.3",
            "1.95",
            "1.95.0.1",
            "next",
            "",
        ] {
            assert_eq!(
                standing(&answering(release)),
                Standing::Untested,
                "{release}"
            );
        }
        assert_eq!(standing("rustc 1.95.0\n"), Standing::Untested);
    }
}
