use std::ffi::OsString;
use std::fmt::{self, Display, Formatter};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

pub(super) const USAGE: &str = "usage:
  gosanja --help | -h | help
  gosanja --version | -V | version
  gosanja index --root <dir> --out <dir> [--layers <names>] [--cache <dir>]
                [--target <platform>] [--features <names>]
  gosanja index --adapter <name or path> --root <dir> --out <dir> [--layers <names>]
                [--cache <dir>] [--target <platform>] [--features <names>]
  gosanja index --scip <file> --root <dir> --out <dir>
  gosanja index --root <dir> --out <dir> --scope <adapter>=<relative-directory>
                --scope <adapter>=<relative-directory> ... [--layers <names>] [--cache <dir>]
  gosanja pack <snapshot-dir> --out <file.gj> [--without-sources]
                [--config <path> | --without-structure-report]
  gosanja pack --comparison <comparison-dir> --out <file.gj>
  gosanja unpack <file.gj> --out <directory>
  gosanja adapter list
  gosanja adapter describe <name or path>
  gosanja llms
  gosanja validate <snapshot> [--root <dir>]
  gosanja validate <comparison.gj>
  gosanja diff <old> <new>
  gosanja diff <old> <new> --out <dir>
  gosanja diff <old> <new> --bundle --out <file.gj>
  gosanja context <snapshot> <name | file | file:line>... [--all]
  gosanja impact <snapshot> <name | file | file:line>... [--depth <steps>] [--all]
  gosanja structure draft <snapshot> [<directory>...]
  gosanja structure diagram <snapshot> [--config <path> | --snapshot-config] [--rule <name>]
  gosanja structure cycles <snapshot> [--rule <name>] [--config <path> | --snapshot-config] [--all]
  gosanja structure check <snapshot> [--previous <snapshot>]
                          [--config <path> | --snapshot-config] [--format text|json] [--timings]
  gosanja structure check <snapshot> --also <snapshot> [--also <snapshot>]...
                          [--previous <snapshot>]... [--config <path> | --snapshot-config]
  gosanja structure review <snapshot> [--previous <snapshot>]
                           [--config <path> | --snapshot-config]
                           [--previous-config <path> | --previous-snapshot-config]
                           [--require-file <path>]... [--brief]
  gosanja structure explain <snapshot> <module-or-file> [--previous <snapshot>]
                            [--config <path> | --snapshot-config] [--format text|json] [--timings]
  gosanja structure explain --config-only <path> [--config <path>] [--format text|json] [--timings]
Index includes original source by default. Sharing that output shares the source code.
Use --without-sources to omit source files, or --bundle --out <file.gj> to write one file.
Index and pack can include the policy and report. Use --without-structure-report to omit them.
Structure policy syntax is experimental. JSON reports and exit codes are specified in spec/structure.md.
An adapter argument that is absolute or holds a path separator is a program; any other is the
name of an installed adapter. To run a program found on PATH, give its path.";

pub(super) const VALIDATION_FAILED: u8 = 1;
pub(super) const REFUSED: u8 = 2;
pub(super) const INPUT_FAILED: u8 = 3;

/// A run that ended without success: the exit code and what to tell the user.
#[derive(Debug)]
pub(super) struct Failure {
    pub(super) code: u8,
    pub(super) message: String,
    /// Whether the arguments are at fault, so that the command's forms help.
    pub(super) usage: bool,
}

pub(super) fn fail(code: u8, message: impl Into<String>) -> Failure {
    Failure {
        code,
        message: message.into(),
        usage: false,
    }
}

pub(super) fn usage(problem: &str) -> Failure {
    Failure {
        usage: true,
        ..fail(REFUSED, problem)
    }
}

/// The forms of the command `args` name, or the whole usage when they name none.
pub(super) fn usage_of(args: &[OsString]) -> String {
    let mut forms: Vec<Vec<&str>> = Vec::new();
    for line in USAGE.lines().skip(1).take_while(|l| l.starts_with(' ')) {
        match forms.last_mut() {
            Some(form) if !line.starts_with("  gosanja ") => form.push(line),
            _ => forms.push(vec![line]),
        }
    }
    let named = |words: &[OsString]| -> Vec<&str> {
        let is_named = |form: &&Vec<&str>| {
            let mut form = form[0].split_whitespace().skip(1);
            words
                .iter()
                .all(|word| form.next().is_some_and(|w| word == w))
        };
        forms.iter().filter(is_named).flatten().copied().collect()
    };
    // `structure check` has forms of its own. An option does not choose among the forms.
    let subcommand = args
        .get(..2)
        .filter(|words| !words[1].as_encoded_bytes().starts_with(b"-"));
    let mut lines = subcommand.map(named).unwrap_or_default();
    if lines.is_empty() {
        lines = args.get(..1).map(named).unwrap_or_default();
    }
    if lines.is_empty() {
        return USAGE.to_owned();
    }
    format!(
        "usage:\n{}\nRun gosanja --help for all commands.",
        lines.join("\n")
    )
}

/// Writes a line to stderr. A reader that has closed it, as after `2>&1 | head -1`, ends no command.
pub(super) fn tell(line: std::fmt::Arguments<'_>) {
    let _ = writeln!(io::stderr(), "{line}");
}

/// The outcome of writing to stdout. A reader that has closed it, as `head` does, has read what
/// it wants, and the command goes on to its own exit code.
pub(super) fn written(result: io::Result<()>) -> Result<(), Failure> {
    match result {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => {
            Err(fail(INPUT_FAILED, error.to_string()))
        }
        _ => Ok(()),
    }
}

/// Writes the whole output of a command.
pub(super) fn write_stdout(text: &str) -> Result<(), Failure> {
    let mut stdout = io::stdout().lock();
    written(
        stdout
            .write_all(text.as_bytes())
            .and_then(|()| stdout.flush()),
    )
}

/// A count with its noun, which takes an s for any number but one.
pub(super) struct Count<'a>(pub(super) usize, pub(super) &'a str);

impl Display for Count<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let plural = if self.0 == 1 { "" } else { "s" };
        write!(f, "{} {}{plural}", self.0, self.1)
    }
}

/// Named values, switches, and positional arguments.
#[derive(Debug, Default)]
pub(super) struct Options {
    named: Vec<(&'static str, PathBuf)>,
    switches: Vec<&'static str>,
    pub(super) positional: Vec<PathBuf>,
}

impl Options {
    pub(super) fn parse(args: &[OsString], known: &[&'static str]) -> Result<Self, Failure> {
        Self::parse_with_switches(args, known, &[])
    }

    pub(super) fn parse_with_switches(
        args: &[OsString],
        known: &[&'static str],
        switches: &[&'static str],
    ) -> Result<Self, Failure> {
        Self::parse_with_repeated(args, known, switches, &[])
    }

    pub(super) fn parse_with_repeated(
        args: &[OsString],
        known: &[&'static str],
        switches: &[&'static str],
        repeated: &[&'static str],
    ) -> Result<Self, Failure> {
        let mut out = Self::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let text = arg.to_string_lossy();
            if !text.starts_with("--") {
                out.positional.push(PathBuf::from(arg));
                continue;
            }
            if let Some(&name) = switches.iter().find(|name| **name == text) {
                if out.switches.contains(&name) {
                    return Err(usage(&format!("{name} given twice")));
                }
                out.switches.push(name);
                continue;
            }
            let name = known
                .iter()
                .chain(repeated)
                .find(|k| **k == text)
                .ok_or_else(|| usage(&format!("unknown option {text}")))?;
            if !repeated.contains(name) && out.get(name).is_some() {
                return Err(usage(&format!("{name} given twice")));
            }
            let value = args
                .next()
                .ok_or_else(|| usage(&format!("{name} needs a value")))?;
            out.named.push((name, PathBuf::from(value)));
        }
        Ok(out)
    }

    pub(super) fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Path> {
        self.named
            .iter()
            .filter(move |(option, _)| *option == name)
            .map(|(_, value)| value.as_path())
    }

    pub(super) fn get(&self, name: &str) -> Option<&Path> {
        self.named
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.as_path())
    }

    pub(super) fn has(&self, name: &str) -> bool {
        self.switches.contains(&name)
    }

    pub(super) fn require(&self, name: &str) -> Result<&Path, Failure> {
        self.get(name)
            .ok_or_else(|| usage(&format!("{name} is required")))
    }
}
