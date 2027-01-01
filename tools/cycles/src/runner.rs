//! Cargo integration tests. The repository supplies names, never shell fragments.
use serde::Deserialize;
use std::{collections::BTreeSet, process::Command};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Runner {
    package: String,
    test: String,
}

pub fn name(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl Runner {
    pub fn valid(&self) -> bool {
        name(&self.package)
            && !self.test.is_empty()
            && self
                .test
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    }
    fn cargo(&self) -> Command {
        let mut cmd = Command::new("cargo");
        cmd.args([
            "test",
            "--locked",
            "--manifest-path",
            "viewer/Cargo.toml",
            "--package",
            &self.package,
            "--test",
            &self.test,
            "--",
        ]);
        cmd
    }
    pub fn run(&self, cases: &[&str]) -> Result<BTreeSet<String>, String> {
        // libtest succeeds for an empty filter and for ignored cases. Require a named pass.
        let mut cmd = self.cargo();
        cmd.env_remove("RUST_TEST_NOCAPTURE");
        cmd.args(["--format", "pretty", "--color", "never", "--exact"]);
        for case in cases {
            cmd.arg(case);
        }
        let output = cmd
            .output()
            .map_err(|e| format!("could not start cargo: {e}"))?;
        let text = String::from_utf8_lossy(&output.stdout);
        eprint!("{}{}", String::from_utf8_lossy(&output.stderr), text);
        if !text.lines().any(|s| s.starts_with("test result: ")) || output.status.code().is_none() {
            return Err(format!("{}: cargo gave no test verdict", self.test));
        }
        let mut failed = BTreeSet::new();
        for case in cases {
            let prefix = format!("test {case} ... ");
            let panic_prefix = format!("test {case} - should panic ... ");
            match text.lines().find_map(|line| {
                line.strip_prefix(&prefix)
                    .or_else(|| line.strip_prefix(&panic_prefix))
            }) {
                Some("ok") => {}
                Some("FAILED") => {
                    failed.insert((*case).to_owned());
                }
                _ => return Err(format!("{}: {case} did not run", self.test)),
            }
        }
        if output.status.success() != failed.is_empty() {
            return Err(format!("{}: inconsistent test result", self.test));
        }
        Ok(failed)
    }
}
