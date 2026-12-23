use super::*;

// The toolchain rule. The compiler of these runs is a script that answers for the real one,
// with another release in its version or another sysroot where the case says so.

/// The compiler the harness put on `PATH`, resolved.
fn real_compiler(case: &Case) -> std::path::PathBuf {
    fs::canonicalize(case.bin.join("rustc")).expect("the compiler")
}

/// Writes a compiler at `path` that is the real one except in what it says of itself.
fn compiler_saying(case: &Case, path: &Path, release: Option<&str>, sysroot: Option<&Path>) {
    use std::fmt::Write as _;
    use std::os::unix::fs::PermissionsExt as _;
    let real = real_compiler(case);
    let mut script = String::from("#!/bin/sh\n");
    if let Some(release) = release {
        // What the real one answers, with the release replaced; the shell prints it itself.
        let answer = std::process::Command::new(&real)
            .arg("-vV")
            .output()
            .expect("the compiler runs");
        script.push_str("if [ \"$*\" = -vV ]; then\n");
        for line in String::from_utf8(answer.stdout).expect("UTF-8").lines() {
            let line = match line.strip_prefix("release: ") {
                Some(_) => format!("release: {release}"),
                None => line.to_owned(),
            };
            writeln!(script, "echo '{line}'").expect("a string takes it");
        }
        script.push_str("exit 0; fi\n");
    }
    if let Some(sysroot) = sysroot {
        writeln!(
            script,
            "if [ \"$*\" = '--print sysroot' ]; then echo '{}'; exit 0; fi",
            sysroot.display()
        )
        .expect("a string takes it");
    }
    writeln!(script, "exec '{}' \"$@\"", real.display()).expect("a string takes it");
    let _ = fs::remove_file(path);
    fs::write(path, script).expect("write");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("mode");
}

/// What the macro server of a made-up sysroot is.
#[derive(Clone, Copy)]
enum Server {
    Real,
    Absent,
    /// A program that answers nothing the analyser understands.
    Deaf,
}

/// A sysroot of links to the real one's parts, without the standard library's sources when
/// `sources` is false, and with the macro server `server` says.
fn sysroot(case: &Case, sources: bool, server: Server) -> std::path::PathBuf {
    use std::os::unix::fs::{PermissionsExt as _, symlink};
    let real = real_compiler(case);
    let real = real.parent().and_then(Path::parent).expect("a sysroot");
    let made = case.temp.path().join("sysroot");
    let link_all = |from: &Path, to: &Path, skip: &str| {
        fs::create_dir_all(to).expect("mkdir");
        for entry in fs::read_dir(from).expect("a directory") {
            let name = entry.expect("an entry").file_name();
            if name != skip {
                symlink(from.join(&name), to.join(&name)).expect("link");
            }
        }
    };
    link_all(real, &made, "lib");
    link_all(&real.join("lib"), &made.join("lib"), "rustlib");
    link_all(
        &real.join("lib/rustlib"),
        &made.join("lib/rustlib"),
        if sources { "" } else { "src" },
    );
    let program = made.join("libexec/rust-analyzer-proc-macro-srv");
    match server {
        Server::Real => {}
        Server::Absent | Server::Deaf => {
            fs::remove_file(made.join("libexec")).expect("unlink");
            link_all(
                &real.join("libexec"),
                &made.join("libexec"),
                "rust-analyzer-proc-macro-srv",
            );
        }
    }
    if matches!(server, Server::Deaf) {
        fs::write(&program, "#!/bin/sh\necho 'not a macro server'\n").expect("write");
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("mode");
    }
    made
}

#[test]
fn a_compiler_older_than_the_analyser_speaks_to_fails_the_layer() {
    let case = project(REPLAY);
    compiler_saying(&case, &case.bin.join("rustc"), Some("1.89.0"), None);
    let output = index(&case);
    assert!(output.status.success());
    let layer = base(&case);
    assert_eq!(layer["status"], "failed");
    assert_eq!(codes(&layer), ["toolchain-unsupported"]);
    assert!(String::from_utf8_lossy(&output.stderr).contains("is rustc 1.89.0"));
    assert!(!case.out.join("index.scip").exists());
    // Decided before the analyser is started.
    assert_eq!(result(&case)["tools"].as_array().map(Vec::len), Some(1));
}

#[test]
fn a_compiler_the_analyser_was_not_checked_on_is_noted_and_used() {
    for release in ["1.101.0", "1.99.1-nightly"] {
        let case = project(NATIVE);
        compiler_saying(&case, &case.bin.join("rustc"), Some(release), None);
        let output = index(&case);
        let log = String::from_utf8_lossy(&output.stderr);
        let layer = base(&case);
        assert_eq!(layer["status"], "ok", "{release}: {log}");
        assert_eq!(codes(&layer), ["toolchain-untested"], "{release}");
        assert!(
            log.contains(&format!(
                "toolchain-untested: the compiler, rustc {release}, "
            )),
            "{log}"
        );
        assert!(defines(
            &published(&case),
            "src/lib.rs",
            "rust-analyzer cargo plain 0.1.0 lib/made()."
        ));
    }
}

#[test]
fn the_compiler_judged_is_the_one_cargo_is_configured_with_on_every_path() {
    for (name, files) in [("native", NATIVE), ("replay", REPLAY), ("split", SPLIT)] {
        let case = project(files);
        // `PATH` keeps the real compiler; the project's configuration names another.
        let configured = case.temp.path().join("configured-rustc");
        compiler_saying(&case, &configured, Some("1.101.0"), None);
        fs::create_dir(case.root.join(".cargo")).expect("mkdir");
        fs::write(
            case.root.join(".cargo/config.toml"),
            format!(
                "[build]\nrustc = {:?}\n",
                configured.to_str().expect("UTF-8")
            ),
        )
        .expect("write");
        let output = index(&case);
        let log = String::from_utf8_lossy(&output.stderr);
        let layer = base(&case);
        assert_eq!(layer["status"], "ok", "{name}: {log}");
        assert_eq!(codes(&layer), ["toolchain-untested"], "{name}");
    }
}

/// A `rustup` that records what it is asked and does nothing.
fn rustup_sentinel(case: &Case) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    let record = case.temp.path().join("rustup-calls");
    let home = case.temp.path().join("cargo-home/bin");
    fs::create_dir_all(&home).expect("mkdir");
    for dir in [case.bin.as_path(), home.as_path()] {
        let program = dir.join("rustup");
        fs::write(
            &program,
            format!("#!/bin/sh\necho \"$@\" >> '{}'\nexit 1\n", record.display()),
        )
        .expect("write");
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("mode");
    }
    record
}

#[test]
fn a_sysroot_without_sources_is_noted_or_refused_and_nothing_is_installed() {
    for (name, files, package) in [("native", NATIVE, "plain"), ("replay", REPLAY, "user")] {
        let case = project(files);
        let calls = rustup_sentinel(&case);
        let bare = sysroot(&case, false, Server::Real);
        compiler_saying(&case, &case.bin.join("rustc"), None, Some(&bare));
        let output = index(&case);
        let log = String::from_utf8_lossy(&output.stderr);
        let layer = base(&case);
        assert_eq!(layer["status"], "ok", "{name}: {log}");
        assert_eq!(codes(&layer), ["sysroot-sources-missing"], "{name}");
        let index = published(&case);
        let made = format!("rust-analyzer cargo {package} 0.1.0 lib/made().");
        assert!(defines(&index, "src/lib.rs", &made), "{name}");
        assert!(!refers(&index, "src/lib.rs", STRING_NEW), "{name}");
        let asked = fs::read_to_string(&calls).unwrap_or_default();
        assert!(
            !asked.contains("component") && !asked.contains("install"),
            "{asked}"
        );
    }

    // A build in several configurations cannot be described without them.
    let case = project(SPLIT);
    let calls = rustup_sentinel(&case);
    let bare = sysroot(&case, false, Server::Real);
    compiler_saying(&case, &case.bin.join("rustc"), None, Some(&bare));
    let output = index(&case);
    assert!(output.status.success());
    let layer = base(&case);
    assert_eq!(layer["status"], "failed");
    assert_eq!(codes(&layer), ["indexer-failed"]);
    assert!(String::from_utf8_lossy(&output.stderr).contains("rust-src"));
    assert!(!case.out.join("index.scip").exists());
    let asked = fs::read_to_string(&calls).unwrap_or_default();
    assert!(
        !asked.contains("component") && !asked.contains("install"),
        "{asked}"
    );
}

#[test]
fn macros_that_cannot_be_loaded_fail_the_layer_whatever_else_holds() {
    for (server, release) in [
        (Server::Absent, None),
        (Server::Deaf, None),
        (Server::Absent, Some("1.101.0")),
    ] {
        let case = project(MACRO);
        let made = sysroot(&case, true, server);
        compiler_saying(&case, &case.bin.join("rustc"), release, Some(&made));
        let output = index(&case);
        let log = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{log}");
        let layer = base(&case);
        assert_eq!(layer["status"], "failed", "{log}");
        assert_eq!(codes(&layer), ["proc-macro-server-unavailable"], "{log}");
        assert!(
            log.contains("procedural macros could not be loaded: mac"),
            "{log}"
        );
        assert!(!case.out.join("index.scip").exists());
    }

    // The same sysroot with its server: the macro is expanded.
    let case = project(MACRO);
    let made = sysroot(&case, true, Server::Real);
    compiler_saying(&case, &case.bin.join("rustc"), None, Some(&made));
    let output = index(&case);
    assert_eq!(
        base(&case)["status"],
        "ok",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(refers(
        &published(&case),
        "src/lib.rs",
        "rust-analyzer cargo user 0.1.0 lib/unset()."
    ));
}
