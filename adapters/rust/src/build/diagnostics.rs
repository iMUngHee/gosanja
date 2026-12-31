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
        for message in output
            .stdout
            .split(|byte| *byte == b'\n')
            .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
        {
            if message["message"]["level"] == "error"
                && let Some(rendered) = message["message"]["rendered"].as_str()
            {
                self.print(rendered.trim_end());
            }
        }
        self.print(cargo_errors(&String::from_utf8_lossy(&output.stderr)).trim_end());
    }

    fn print(&mut self, text: &str) {
        if !text.is_empty() && self.printed.insert(text.to_owned()) {
            eprintln!("{text}");
        }
    }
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

fn cargo_errors(log: &str) -> String {
    let mut errors = String::new();
    let mut reporting = false;
    for line in log.lines() {
        let text = line.trim_start();
        if text.starts_with("error:") || text.starts_with("Caused by:") {
            reporting = true;
        } else if !text.is_empty() && (!line.starts_with("  ") || progress(line)) {
            reporting = false;
        }
        if !reporting || text.is_empty() {
            continue;
        }
        if text.starts_with("process didn't exit successfully: `") {
            let status = text.rsplit_once('`').map_or("", |(_, status)| status);
            writeln!(errors, "  process didn't exit successfully{status}").unwrap();
        } else {
            writeln!(errors, "{line}").unwrap();
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_exit_status_and_script_error_but_not_concurrent_build_progress() {
        let log = "    Checking other v0.1.0\nerror: failed to run custom build command\n\nCaused by:\n  process didn't exit successfully: `/tmp/build-script` (exit status: 7)\n  --- stderr\n  Checking for a library ...\n  missing input\n     Running `rustc --crate-name other`\nwarning: build failed\n";
        assert_eq!(
            cargo_errors(log),
            "error: failed to run custom build command\nCaused by:\n  process didn't exit successfully (exit status: 7)\n  --- stderr\n  Checking for a library ...\n  missing input\n"
        );
    }
}
