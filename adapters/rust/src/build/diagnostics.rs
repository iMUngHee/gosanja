//! Cargo's JSON carries compiler diagnostics, but only stderr carries build script failures.
use serde_json::Value;
use std::fmt::Write as _;
use std::process::Output;

/// Keep the failure and its causes without forwarding Cargo's verbose compiler invocations.
pub(crate) fn report_failure(output: &Output) {
    for message in output
        .stdout
        .split(|byte| *byte == b'\n')
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
    {
        if message["message"]["level"] == "error"
            && let Some(rendered) = message["message"]["rendered"].as_str()
        {
            eprintln!("{}", rendered.trim_end());
        }
    }
    eprint!("{}", cargo_errors(&String::from_utf8_lossy(&output.stderr)));
}

fn cargo_errors(log: &str) -> String {
    let mut errors = String::new();
    let mut reporting = false;
    for line in log.lines() {
        let text = line.trim_start();
        if text.starts_with("error:") || text.starts_with("Caused by:") {
            reporting = true;
        } else if !text.is_empty()
            && (!line.starts_with("  ")
                || [
                    "Running `",
                    "Checking ",
                    "Compiling ",
                    "Fresh ",
                    "Dirty ",
                    "Finished ",
                ]
                .iter()
                .any(|prefix| text.starts_with(prefix)))
        {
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
        let log = "    Checking other v0.1.0\nerror: failed to run custom build command\n\nCaused by:\n  process didn't exit successfully: `/tmp/build-script` (exit status: 7)\n  --- stderr\n  missing input\n     Running `rustc --crate-name other`\nwarning: build failed\n";
        assert_eq!(
            cargo_errors(log),
            "error: failed to run custom build command\nCaused by:\n  process didn't exit successfully (exit status: 7)\n  --- stderr\n  missing input\n"
        );
    }
}
