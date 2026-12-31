//! Cargo's JSON carries compiler diagnostics, but only stderr carries build script failures.
use serde_json::Value;
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::process::Output;

/// Several checks can fail on the same target. A later one can add an error of its own.
#[derive(Default)]
pub(crate) struct Failures {
    printed: BTreeSet<String>,
}

impl Failures {
    pub(crate) fn report(&mut self, output: &Output) {
        for text in errors(output) {
            if self.printed.insert(text.clone()) {
                eprintln!("{text}");
            }
        }
    }
}

/// What the compiler and Cargo said about a failure.
fn errors(output: &Output) -> Vec<String> {
    let mut errors: Vec<_> = output
        .stdout
        .split(|byte| *byte == b'\n')
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
        .filter(|message| message["message"]["level"] == "error")
        .filter_map(|message| {
            Some(
                message["message"]["rendered"]
                    .as_str()?
                    .trim_end()
                    .to_owned(),
            )
        })
        .collect();
    let log = String::from_utf8_lossy(&output.stderr);
    let said = cargo_errors(&log, !errors.is_empty());
    errors.push(said.trim_end().to_owned());
    errors.retain(|error| !error.is_empty());
    errors
}

// Cargo right-aligns progress labels in twelve columns. A build script's own
// "  Checking for ..." is part of the error, even when it sounds like progress.
fn progress(line: &str) -> bool {
    line.get(..12).is_some_and(|label| {
        label.starts_with(' ')
            && label.trim_start().bytes().all(|b| b.is_ascii_alphabetic())
            && !label.ends_with(' ')
    }) && line.as_bytes().get(12) == Some(&b' ')
}

/// The lines of Cargo's errors less what a failed build script told Cargo, such as
/// `cargo:rerun-if-changed=input`. Only its standard output holds instructions.
pub(crate) fn without_instructions(log: &str) -> impl Iterator<Item = &str> {
    let mut stdout = false;
    log.lines().filter(move |line| {
        let text = line.trim_start();
        // Cargo indents what a script printed, but not its empty lines.
        if !(line.is_empty() || line.starts_with(' ')) || text == "--- stderr" {
            stdout = false;
        } else if text == "--- stdout" {
            stdout = true;
        }
        !(stdout && instruction(text))
    })
}

fn instruction(text: &str) -> bool {
    text.strip_prefix("cargo::")
        .or_else(|| text.strip_prefix("cargo:"))
        .and_then(|told| told.split_once('='))
        .is_some_and(|(key, _)| {
            !matches!(key, "warning" | "error")
                && key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
}

// A project whose target has no standard library fails once for each of its dependencies. When
// the compiler's own errors are `explained`, Cargo's lines about the crates that rustc then
// rejected add only their names.
fn cargo_errors(log: &str, explained: bool) -> String {
    let mut errors = String::new();
    let mut rejected = BTreeSet::new();
    let said = paragraphs(log);
    for error in &said {
        let name = error[0]
            .strip_prefix("error: could not compile `")
            .and_then(|rest| rest.split_once('`'))
            .map(|(name, _)| name)
            .filter(|_| {
                explained
                    && error[1..].iter().all(|line| {
                        line == "Caused by:"
                            || line.starts_with("  process didn't exit successfully (")
                                && line.ends_with(": 1)")
                    })
            });
        // Cargo names a crate once for each of its targets.
        let shown = match name {
            Some(name) => {
                let first = rejected.is_empty();
                rejected.insert(name);
                usize::from(first)
            }
            None => error.len(),
        };
        for line in &error[..shown] {
            writeln!(errors, "{line}").unwrap();
        }
    }
    if rejected.len() > 1 {
        let more = rejected.len() - 1;
        let plural = if more == 1 { "" } else { "s" };
        writeln!(errors, "error: could not compile {more} more crate{plural}").unwrap();
    }
    errors
}

/// Cargo's errors, each with the lines that belong to it.
fn paragraphs(log: &str) -> Vec<Vec<String>> {
    let mut errors: Vec<Vec<String>> = Vec::new();
    let mut reporting = false;
    for line in without_instructions(log) {
        let text = line.trim_start();
        if text.starts_with("error:") || text.starts_with("Caused by:") {
            reporting = true;
        } else if !text.is_empty() && (!line.starts_with("  ") || progress(line)) {
            reporting = false;
        }
        if !reporting || text.is_empty() {
            continue;
        }
        let shown = if text.starts_with("process didn't exit successfully: `") {
            let status = text.rsplit_once('`').map_or("", |(_, status)| status);
            format!("  process didn't exit successfully{status}")
        } else {
            line.to_owned()
        };
        match errors.last_mut() {
            Some(error) if !line.starts_with("error:") => error.push(shown),
            _ => errors.push(vec![shown]),
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_exit_status_and_script_error_but_not_concurrent_build_progress() {
        let log = "    Checking other v0.1.0\nerror: failed to run custom build command\n\nCaused by:\n  process didn't exit successfully: `/tmp/build-script` (exit status: 7)\n  --- stdout\n  cargo:rerun-if-changed=input\n  cargo::metadata=root=/made\n  cargo:warning=old library\n\n  cargo:rustc-link-lib=made\n  cargo: no metadata\n  --- stderr\n  cargo:note=kept\n  Checking for a library ...\n  missing input\n     Running `rustc --crate-name other`\nwarning: build failed\n";
        assert_eq!(
            cargo_errors(log, false),
            "error: failed to run custom build command\nCaused by:\n  process didn't exit successfully (exit status: 7)\n  --- stdout\n  cargo:warning=old library\n  cargo: no metadata\n  --- stderr\n  cargo:note=kept\n  Checking for a library ...\n  missing input\n"
        );
    }

    #[test]
    fn crates_that_the_compiler_rejected_are_counted_once_its_errors_are_shown() {
        let rejected = |name: &str, status: &str| {
            format!(
                "error: could not compile `{name}` (lib) due to 1 previous error\n\nCaused by:\n  process didn't exit successfully: `rustc --crate-name {name}` ({status})\n"
            )
        };
        let one = rejected("one", "exit status: 1");
        let log = [
            one.clone(),
            rejected("one", "exit status: 1"),
            rejected("two", "exit code: 1"),
            rejected("killed", "signal: 9, SIGKILL: kill"),
            rejected("three", "exit status: 1"),
        ]
        .concat();
        assert_eq!(
            cargo_errors(&log, true),
            "error: could not compile `one` (lib) due to 1 previous error\n\
             error: could not compile `killed` (lib) due to 1 previous error\nCaused by:\n  \
             process didn't exit successfully (signal: 9, SIGKILL: kill)\n\
             error: could not compile 2 more crates\n"
        );
        assert_eq!(cargo_errors(&log, false).matches("Caused by").count(), 5);

        let failure = |stdout: &str| {
            errors(&Output {
                status: std::process::ExitStatus::default(),
                stdout: stdout.as_bytes().to_vec(),
                stderr: one.clone().into_bytes(),
            })
        };
        let error = r#"{"message":{"level":"error","rendered":"error[E0463]: no `core`\n"}}"#;
        assert_eq!(
            failure(error),
            [
                "error[E0463]: no `core`",
                "error: could not compile `one` (lib) due to 1 previous error"
            ]
        );
        assert!(failure("")[0].ends_with("(exit status: 1)"));
    }
}
