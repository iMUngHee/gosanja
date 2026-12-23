use super::*;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Stdio;
use std::sync::{Arc, Mutex};

#[test]
#[ignore = "runs real builds; run by scripts/check-live.sh"]
fn compiler_flags_from_the_projects_configuration_stay_in_force() {
    let temp = scratch();
    let root = temp.path().join("ws");
    let emitted = root.join("emitted.d");
    write(
        &root,
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"app\", \"mac\"]\nresolver = \"2\"\n",
            ),
            (
                "app/Cargo.toml",
                "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nmac = { path = \"../mac\" }\n",
            ),
            ("app/src/lib.rs", "#[mac::keep]\npub fn kept() {}\n"),
            (
                "mac/Cargo.toml",
                "[package]\nname = \"mac\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\nproc-macro = true\n",
            ),
            (
                "mac/src/lib.rs",
                "use proc_macro::TokenStream;\n\n#[proc_macro_attribute]\npub fn keep(_: TokenStream, item: TokenStream) -> TokenStream {\n    item\n}\n",
            ),
        ],
    );
    write(
        &root,
        &[(
            ".cargo/config.toml",
            &format!(
                "[build]\nrustflags = [\"--emit=dep-info={}\"]\n",
                emitted.display()
            ),
        )],
    );
    lock(&root);
    // A control: Cargo run directly, with fresh redirected build directories, creates the
    // file.
    let control = scratch();
    let status = Command::new("cargo")
        .args(["check", "--locked", "--offline"])
        .current_dir(&root)
        .env("CARGO_TARGET_DIR", control.path().join("target"))
        .env("CARGO_BUILD_BUILD_DIR", control.path().join("build"))
        .stderr(Stdio::null())
        .status()
        .expect("cargo runs");
    assert!(status.success());
    assert!(
        emitted.is_file(),
        "the control did not create {}",
        emitted.display()
    );
    fs::remove_file(&emitted).expect("rm");

    let before = listing(&root);
    let (result, _out) = adapter(&root, &[]);
    assert_eq!(base(&result)["status"], "ok", "{result}");
    assert_eq!(
        difference(&before, &listing(&root)),
        [PathBuf::from("emitted.d")]
    );
}

/// A local HTTP listener that answers 404 and counts the requests.
fn listener() -> (String, Arc<Mutex<Vec<String>>>) {
    let socket = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = format!("http://{}", socket.local_addr().expect("an address"));
    let requests = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&requests);
    std::thread::spawn(move || {
        for stream in socket.incoming().map_while(Result::ok) {
            let mut stream = stream;
            let mut head = [0; 4096];
            let n = stream.read(&mut head).unwrap_or(0);
            let line = String::from_utf8_lossy(&head[..n])
                .lines()
                .next()
                .unwrap_or("")
                .to_owned();
            sink.lock().expect("unpoisoned").push(line);
            let _ = stream.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    });
    (address, requests)
}

fn toolchains() -> String {
    let output = Command::new("rustup")
        .args(["toolchain", "list"])
        .output()
        .expect("rustup runs");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
#[ignore = "runs real builds; run by scripts/check-live.sh"]
fn a_pinned_toolchain_that_is_not_installed_is_not_installed() {
    let temp = scratch();
    let root = temp.path().join("ws");
    plain_workspace(&root, None);
    write(
        &root,
        &[(
            "rust-toolchain.toml",
            "[toolchain]\nchannel = \"nightly-2001-01-01\"\n",
        )],
    );
    let (server, requests) = listener();
    // The rustup proxies come first; the pin takes effect without RUSTUP_TOOLCHAIN.
    let path = std::env::join_paths(
        ["/usr/bin".into(), "/usr/lib/rustup/bin".into()]
            .into_iter()
            .chain(std::env::split_paths(
                &std::env::var_os("PATH").unwrap_or_default(),
            )),
    )
    .expect("joinable");
    let listed = toolchains();
    // A control: the proxy with automatic installation left on reaches the listener.
    let control = Command::new("cargo")
        .arg("--version")
        .current_dir(&root)
        .env("PATH", &path)
        .env("RUSTUP_DIST_SERVER", &server)
        .env_remove("RUSTUP_TOOLCHAIN")
        .env_remove("RUSTUP_AUTO_INSTALL")
        .output()
        .expect("the proxy runs");
    assert!(!control.status.success());
    let reached = requests.lock().expect("unpoisoned").len();
    assert!(reached > 0, "the control made no request");

    let out = scratch();
    let output = Command::new(shipped_binary())
        .arg("index")
        .arg("--root")
        .arg(&root)
        .arg("--out")
        .arg(out.path())
        .env("PATH", &path)
        .env("RUSTUP_DIST_SERVER", &server)
        .env_remove("RUSTUP_TOOLCHAIN")
        .env_remove("RUSTUP_AUTO_INSTALL")
        .output()
        .expect("the adapter runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let result: Value =
        serde_json::from_slice(&fs::read(out.path().join("result.json")).expect("result.json"))
            .expect("JSON");
    assert_eq!(
        base(&result)["diagnostics"],
        serde_json::json!([{"code": "toolchain-missing"}])
    );
    assert_eq!(
        requests.lock().expect("unpoisoned").len(),
        reached,
        "the adapter reached the listener"
    );
    assert_eq!(toolchains(), listed);
}

const SPLIT_FEATURES: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        r#"[workspace]
resolver = "3"
[package]
name = "consumer"
version = "0.1.0"
edition = "2024"
[dependencies]
shared = { path = "shared", features = ["normal"] }
[build-dependencies]
shared = { path = "shared", features = ["build"] }"#,
    ),
    (
        "src/lib.rs",
        "pub fn run() { shared::normal_only(); shared::common(); }\n",
    ),
    (
        "build.rs",
        "fn main() { shared::build_only(); shared::common(); }\n",
    ),
    (
        "shared/Cargo.toml",
        r#"[package]
name = "shared"
version = "0.1.0"
edition = "2024"
[features]
normal = []
build = []"#,
    ),
    (
        "shared/build.rs",
        r#"fn main() {
    let mut generated = String::new();
    if cfg!(feature = "normal") {
        println!("cargo::rustc-cfg=normal_context");
        generated.push_str("fn generated_normal() {}");
    }
    if cfg!(feature = "build") {
        println!("cargo::rustc-cfg=build_context");
        generated.push_str("fn generated_build() {}");
    }
    let directory = std::env::var_os("OUT_DIR").unwrap();
    std::fs::write(std::path::Path::new(&directory).join("generated.rs"), generated).unwrap();
}"#,
    ),
    (
        "shared/src/lib.rs",
        r#"include!(concat!(env!("OUT_DIR"), "/generated.rs"));
#[cfg(normal_context)]
pub fn normal_only() { generated_normal(); }
#[cfg(build_context)]
pub fn build_only() { generated_build(); }
pub fn common() {}
"#,
    ),
];

#[test]
#[ignore = "runs real builds; run by scripts/check-live.sh"]
fn one_index_preserves_normal_and_build_dependency_contexts() {
    use protobuf::Message as _;
    use scip::types::{Index, SymbolRole};

    let root = scratch();
    write(root.path(), SPLIT_FEATURES);
    lock(root.path());
    read_only(root.path(), true);
    let before = listing(root.path());
    let (result, out) = adapter(root.path(), &[]);
    assert_eq!(base(&result)["status"], "ok", "{result}");
    let bytes = fs::read(out.path().join("index.scip")).expect("one published index");
    let index = Index::parse_from_bytes(&bytes).expect("SCIP");
    let document = |path: &str| {
        let mut matches = index
            .documents
            .iter()
            .filter(|doc| doc.relative_path == path);
        let doc = matches.next().unwrap_or_else(|| panic!("missing {path}"));
        assert!(matches.next().is_none(), "duplicated document {path}");
        doc
    };
    let reference = |path: &str, name: &str| {
        let suffix = format!(" lib/{name}().");
        let matches: std::collections::BTreeSet<_> = document(path)
            .occurrences
            .iter()
            .filter(|occ| {
                occ.symbol_roles & SymbolRole::Definition as i32 == 0
                    && occ.symbol.ends_with(&suffix)
            })
            .map(|occ| occ.symbol.as_str())
            .collect();
        assert_eq!(
            matches.len(),
            1,
            "{path} has references {matches:?} to {name}"
        );
        matches.into_iter().next().expect("one reference")
    };
    let normal = reference("src/lib.rs", "normal_only");
    let build = reference("build.rs", "build_only");
    // What both configurations have is one symbol, whichever of them refers to it.
    let normal_common = reference("src/lib.rs", "common");
    let build_common = reference("build.rs", "common");
    assert_eq!(normal_common, build_common);
    reference("shared/src/lib.rs", "generated_normal");
    reference("shared/src/lib.rs", "generated_build");
    for symbol in [normal, build, normal_common, build_common] {
        assert!(
            document("shared/src/lib.rs").occurrences.iter().any(|occ| {
                occ.symbol == symbol && occ.symbol_roles & SymbolRole::Definition as i32 != 0
            }),
            "missing definition of {symbol}"
        );
    }
    assert_eq!(
        difference(&before, &listing(root.path())),
        [] as [PathBuf; 0]
    );
    read_only(root.path(), false);
}

/// A workspace whose procedural-macro member another member uses, beside a dependency that
/// Cargo builds twice so that the adapter writes its split graph. `cargo check --workspace`
/// checks the macro member on its own, emitting only metadata, and also links it for the
/// member that expands it.
const PROC_MACRO_MEMBER: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        r#"[workspace]
members = ["mac", "shared"]
resolver = "3"
[package]
name = "consumer"
version = "0.1.0"
edition = "2024"
[dependencies]
mac = { path = "mac" }
shared = { path = "shared", features = ["normal"] }
[build-dependencies]
shared = { path = "shared", features = ["build"] }"#,
    ),
    (
        "src/lib.rs",
        "mac::make!();\npub fn run() { made(); shared::common(); }\n",
    ),
    ("build.rs", "fn main() { shared::common(); }\n"),
    (
        "mac/Cargo.toml",
        r#"[package]
name = "mac"
version = "0.1.0"
edition = "2024"
[lib]
proc-macro = true"#,
    ),
    (
        "mac/src/lib.rs",
        "use proc_macro::TokenStream;\n\n#[proc_macro]\npub fn make(_: TokenStream) -> TokenStream {\n    \"pub fn made() {}\".parse().unwrap()\n}\n",
    ),
    (
        "shared/Cargo.toml",
        r#"[package]
name = "shared"
version = "0.1.0"
edition = "2024"
[features]
normal = []
build = []"#,
    ),
    ("shared/src/lib.rs", "pub fn common() {}\n"),
];

#[test]
#[ignore = "runs real builds; run by scripts/check-live.sh"]
fn a_proc_macro_member_checked_on_its_own_keeps_the_split_index() {
    use protobuf::Message as _;
    use scip::types::{Index, SymbolRole};

    let root = scratch();
    write(root.path(), PROC_MACRO_MEMBER);
    lock(root.path());
    let (result, out) = adapter(root.path(), &[]);
    assert_eq!(base(&result)["status"], "ok", "{result}");

    let graph: Value = serde_json::from_slice(
        &fs::read(out.path().join("work/rust-project/rust-project.json")).expect("the split graph"),
    )
    .expect("JSON");
    let mut units: Vec<&Value> = graph["crates"]
        .as_array()
        .expect("crates")
        .iter()
        .filter(|unit| {
            unit["display_name"]
                .as_str()
                .is_some_and(|name| name.starts_with("mac__gosanja_unit_"))
        })
        .collect();
    // `--all-targets` also builds the macro's test harness, which is no procedural macro.
    let harnesses = units
        .iter()
        .filter(|unit| {
            unit["cfg"]
                .as_array()
                .is_some_and(|cfg| cfg.iter().any(|c| c == "test"))
        })
        .inspect(|unit| assert_eq!(unit["is_proc_macro"], false, "{unit}"))
        .count();
    assert_eq!(harnesses, 1, "{units:?}");
    units.retain(|unit| {
        !unit["cfg"]
            .as_array()
            .is_some_and(|cfg| cfg.iter().any(|c| c == "test"))
    });
    assert_eq!(
        units.len(),
        2,
        "the checked and the linked macro unit: {units:?}"
    );
    assert!(
        units.iter().all(|unit| unit["is_proc_macro"] == true),
        "{units:?}"
    );
    let libraries: Vec<&str> = units
        .iter()
        .filter_map(|unit| unit["proc_macro_dylib_path"].as_str())
        .collect();
    assert_eq!(
        libraries.len(),
        1,
        "only the linked unit has a library: {units:?}"
    );
    assert!(Path::new(libraries[0]).is_file(), "{}", libraries[0]);

    let bytes = fs::read(out.path().join("index.scip")).expect("one published index");
    let index = Index::parse_from_bytes(&bytes).expect("SCIP");
    let consumer = index
        .documents
        .iter()
        .find(|doc| doc.relative_path == "src/lib.rs")
        .expect("the consumer's document");
    assert!(
        consumer.occurrences.iter().any(|occ| {
            occ.symbol_roles & SymbolRole::Definition as i32 == 0
                && occ.symbol.ends_with(" lib/made().")
        }),
        "the call into the expanded function has no reference"
    );
}

/// A workspace at `ws/` using two procedural macros from outside it: `direct-mac` writes its
/// declaration and takes its output from `pm-helper`; `gen-mac` has its declaration written by
/// a macro of `decl-helper`. `shared` is built twice so that the adapter writes its split graph.
const OUTSIDE_PROC_MACROS: &[(&str, &str)] = &[
    (
        "ws/Cargo.toml",
        r#"[workspace]
resolver = "3"
[package]
name = "consumer"
version = "0.1.0"
edition = "2024"
[dependencies]
direct-mac = { path = "../direct-mac" }
gen-mac = { path = "../gen-mac" }
shared = { path = "../shared", features = ["normal"] }
[build-dependencies]
shared = { path = "../shared", features = ["build"] }"#,
    ),
    (
        "ws/src/lib.rs",
        "direct_mac::make_direct!();\ngen_mac::make_gen!();\npub fn run() { direct_made(); gen_made(); shared::common(); }\n",
    ),
    ("ws/build.rs", "fn main() { shared::common(); }\n"),
    (
        "direct-mac/Cargo.toml",
        r#"[package]
name = "direct-mac"
version = "0.1.0"
edition = "2024"
[lib]
proc-macro = true
[dependencies]
pm-helper = { path = "../pm-helper" }"#,
    ),
    (
        "direct-mac/src/lib.rs",
        "use proc_macro::TokenStream;\n\n#[proc_macro]\npub fn make_direct(_: TokenStream) -> TokenStream {\n    pm_helper::text().parse().unwrap()\n}\n",
    ),
    (
        "pm-helper/Cargo.toml",
        "[package]\nname = \"pm-helper\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    ),
    (
        "pm-helper/src/lib.rs",
        "pub fn text() -> &'static str {\n    \"pub fn direct_made() {}\"\n}\n",
    ),
    (
        "gen-mac/Cargo.toml",
        r#"[package]
name = "gen-mac"
version = "0.1.0"
edition = "2024"
[lib]
proc-macro = true
[dependencies]
decl-helper = { path = "../decl-helper" }"#,
    ),
    (
        "gen-mac/src/lib.rs",
        "extern crate proc_macro;\n\ndecl_helper::declare!(make_gen, \"pub fn gen_made() {}\");\n",
    ),
    (
        "decl-helper/Cargo.toml",
        "[package]\nname = \"decl-helper\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    ),
    (
        "decl-helper/src/lib.rs",
        "#[macro_export]\nmacro_rules! declare {\n    ($name:ident, $out:literal) => {\n        #[proc_macro]\n        pub fn $name(_: proc_macro::TokenStream) -> proc_macro::TokenStream {\n            $out.parse().unwrap()\n        }\n    };\n}\n",
    ),
    (
        "shared/Cargo.toml",
        "[package]\nname = \"shared\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[features]\nnormal = []\nbuild = []\n",
    ),
    ("shared/src/lib.rs", "pub fn common() {}\n"),
];

#[test]
#[ignore = "runs real builds; run by scripts/check-live.sh"]
fn an_outside_proc_macro_loses_only_the_dependencies_it_cannot_use() {
    use protobuf::Message as _;
    use scip::types::{Index, SymbolRole};

    let temp = scratch();
    write(temp.path(), OUTSIDE_PROC_MACROS);
    let root = temp.path().join("ws");
    lock(&root);
    let (result, out) = adapter(&root, &[]);
    assert_eq!(base(&result)["status"], "ok", "{result}");

    let graph: Value = serde_json::from_slice(
        &fs::read(out.path().join("work/rust-project/rust-project.json")).expect("the split graph"),
    )
    .expect("JSON");
    let crates = graph["crates"].as_array().expect("crates");
    let named = |package: &str| -> Vec<&Value> {
        crates
            .iter()
            .filter(|unit| {
                unit["display_name"]
                    .as_str()
                    .is_some_and(|name| name.starts_with(&format!("{package}__gosanja_unit_")))
            })
            .collect()
    };
    let [direct] = named("direct-mac")[..] else {
        panic!("one direct-mac unit: {crates:?}")
    };
    assert_eq!(direct["deps"], serde_json::json!([]), "{direct}");
    assert!(named("pm-helper").is_empty(), "pm-helper left the graph");
    let [generated] = named("gen-mac")[..] else {
        panic!("one gen-mac unit: {crates:?}")
    };
    assert_eq!(
        generated["deps"].as_array().map(Vec::len),
        Some(1),
        "{generated}"
    );
    assert_eq!(named("decl-helper").len(), 1, "decl-helper stays");

    let bytes = fs::read(out.path().join("index.scip")).expect("one published index");
    let index = Index::parse_from_bytes(&bytes).expect("SCIP");
    let consumer = index
        .documents
        .iter()
        .find(|doc| doc.relative_path == "src/lib.rs")
        .expect("the consumer's document");
    for name in ["direct_made", "gen_made"] {
        let suffix = format!(" lib/{name}().");
        assert!(
            consumer.occurrences.iter().any(|occ| {
                occ.symbol_roles & SymbolRole::Definition as i32 == 0
                    && occ.symbol.ends_with(&suffix)
            }),
            "the call into {name} has no reference"
        );
    }
}

/// A member whose only function comes from a procedural macro's expansion of the tokens it is
/// given, so that the reference inside exists only when the macro was expanded.
const EXPANDED: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[workspace]\nmembers = [\"mac\"]\nresolver = \"2\"\n[package]\nname = \"user\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\nmac = { path = \"mac\" }\n",
    ),
    (
        "src/lib.rs",
        "pub fn helper() {}\nmac::same! {\n    pub fn caller() {\n        helper();\n    }\n}\n",
    ),
    (
        "mac/Cargo.toml",
        "[package]\nname = \"mac\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[lib]\nproc-macro = true\n",
    ),
    (
        "mac/src/lib.rs",
        "use proc_macro::TokenStream;\n\n#[proc_macro]\npub fn same(input: TokenStream) -> TokenStream {\n    input\n}\n",
    ),
];

/// The oldest and the newest release the analyser is said to be checked on, which must both
/// be installed toolchains: their macro servers expand a macro for it.
#[test]
#[ignore = "needs the toolchains 1.90.0 and 1.100.0; run by scripts/check-live.sh"]
fn a_macro_is_expanded_at_both_ends_of_the_checked_releases() {
    use protobuf::Message as _;
    use scip::types::Index;

    for toolchain in ["1.90.0", "1.100.0"] {
        let root = scratch();
        write(root.path(), EXPANDED);
        lock(root.path());
        let (result, out) = adapter(root.path(), &[("RUSTUP_TOOLCHAIN", OsStr::new(toolchain))]);
        assert_eq!(base(&result)["status"], "ok", "{toolchain}: {result}");
        let untested = base(&result)["diagnostics"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|diagnostic| diagnostic["code"] == "toolchain-untested");
        assert!(!untested, "{toolchain}: {result}");
        let index =
            Index::parse_from_bytes(&fs::read(out.path().join("index.scip")).expect("an index"))
                .expect("SCIP");
        let helper = "rust-analyzer cargo user 0.1.0 lib/helper().";
        let called = index.documents.iter().any(|document| {
            document.relative_path == "src/lib.rs"
                && document
                    .occurrences
                    .iter()
                    .any(|occurrence| occurrence.symbol == helper && occurrence.range == [3, 8, 14])
        });
        assert!(
            called,
            "{toolchain}: no reference to helper inside the macro's input"
        );
    }
}
