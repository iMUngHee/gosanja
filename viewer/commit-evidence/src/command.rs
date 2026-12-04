use std::ffi::OsString;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use crate::{evidence, git, input};

pub(crate) type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "usage: gosanja-commit-evidence --old-snapshot DIR --new-snapshot DIR --diff DIR --repo DIR --old-rev REV --new-rev REV [--reference-sites | --reference-site-counts]";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum OutputMode {
    Definitions,
    ReferenceSites,
    ReferenceSiteCounts,
}

pub(crate) fn execute(
    args: impl ExactSizeIterator<Item = OsString>,
    reference_limit: usize,
) -> ExitCode {
    match run(args, reference_limit) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("gosanja-commit-evidence: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(mut args: impl ExactSizeIterator<Item = OsString>, reference_limit: usize) -> Result<()> {
    let flags = [
        "--old-snapshot",
        "--new-snapshot",
        "--diff",
        "--repo",
        "--old-rev",
        "--new-rev",
    ];
    let mut values: [Option<OsString>; 6] = std::array::from_fn(|_| None);
    let mut mode = OutputMode::Definitions;
    while let Some(arg) = args.next() {
        if arg == "--help"
            && mode == OutputMode::Definitions
            && values.iter().all(Option::is_none)
            && args.len() == 0
        {
            println!("{USAGE}");
            return Ok(());
        }
        let reference_mode = match arg.to_str() {
            Some("--reference-sites") => Some(OutputMode::ReferenceSites),
            Some("--reference-site-counts") => Some(OutputMode::ReferenceSiteCounts),
            _ => None,
        };
        if let Some(reference_mode) = reference_mode {
            if mode != OutputMode::Definitions {
                return Err(USAGE.into());
            }
            mode = reference_mode;
            continue;
        }
        let index = flags.iter().position(|flag| arg == *flag).ok_or(USAGE)?;
        if values[index].is_some() {
            return Err(USAGE.into());
        }
        values[index] = Some(args.next().ok_or(USAGE)?);
    }
    let [
        Some(old),
        Some(new),
        Some(diff),
        Some(repo),
        Some(old_rev),
        Some(new_rev),
    ] = values
    else {
        return Err(USAGE.into());
    };
    let inputs = input::load(Path::new(&old), Path::new(&new), Path::new(&diff), mode)?;
    let mut git = git::Git::open(Path::new(&repo))?;
    let old = git.revision(&old_rev).map_err(|error| {
        format!(
            "could not resolve --old-rev {}: {error}",
            old_rev.to_string_lossy().escape_debug()
        )
    })?;
    let new = git.revision(&new_rev).map_err(|error| {
        format!(
            "could not resolve --new-rev {}: {error}",
            new_rev.to_string_lossy().escape_debug()
        )
    })?;
    let attachment = evidence::produce(inputs, &mut git, old, new, reference_limit)?;
    let mut bytes = Output(Vec::new());
    serde_json::to_writer(&mut bytes, &attachment)?;
    bytes.write_all(b"\n")?;
    io::stdout().lock().write_all(&bytes.0)?;
    Ok(())
}

struct Output(Vec<u8>);

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.0.len().saturating_add(bytes.len()) > evidence::MAX_BYTES {
            return Err(io::Error::other(
                "attachment exceeds the 64 MiB output limit",
            ));
        }
        self.0.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_admission_checks_the_byte_at_the_boundary() {
        let mut output = Output(vec![0; evidence::MAX_BYTES - 1]);
        assert_eq!(output.write(b"x").unwrap(), 1);
        assert!(output.write(b"y").is_err());
        assert_eq!(output.0.len(), evidence::MAX_BYTES);
    }
}
