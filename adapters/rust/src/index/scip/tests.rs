use super::part::{IndexedDocument, ItemOccurrence};
use super::scoped::{rewrite, scoped_symbols};
use super::symbols::ScopeProposal;
use super::*;
use crate::index::files::{self, Files};
use crate::target::Target;
use protobuf::Message as _;
use ra_ap_ide::{FileRange, TextRange};
use ra_ap_load_cargo::{LoadCargoConfig, ProcMacroServerChoice, load_workspace_at};
use ra_ap_project_model::{CargoConfig, RustLibSource};
use ra_ap_vfs::AbsPathBuf;
use scip::types::{
    Document, Metadata, Occurrence, PositionEncoding, SymbolInformation, SymbolRole,
    symbol_information::Kind,
};
use std::fmt::Write as _;
use std::fs;

/// How many modules the project has: enough for more than three batches of two workers.
const MODULES: usize = 170;

/// A package `probe` on disk, loaded without a sysroot: `MODULES` modules of one function each,
/// every function calling the next module's and a function of `dep`, a path dependency that
/// lies outside the package, so that many parts refer to one symbol that none defines.
/// A documented function; a type with two inherent impls, which share a symbol; and two
/// functions that hold items of the same names, some of them within an inner function.
const COMMON: &str = "/// Shared by all.
pub fn shared() {}
pub struct Twice;
impl Twice {
    pub fn first() -> Self {
        Self
    }
}
impl Twice {
    pub fn second() -> Self {
        Self
    }
}
pub fn one() {
    struct Nested;
    let first = Nested;
    let second = first;
    let _ = second;
    const LIMIT: usize = 1;
    fn nested() -> usize {
        const DEEP: usize = 4;
        let here = DEEP;
        here
    }
    let _ = LIMIT + nested();
}
pub fn other() {
    struct Nested;
    let _ = Nested;
    const LIMIT: usize = 2;
    fn nested() -> usize {
        const DEEP: usize = 5;
        DEEP
    }
    let _ = LIMIT + nested();
}
";

/// A package on disk with the database it is loaded in.
pub(in crate::index) struct Project {
    pub(in crate::index) host: AnalysisHost,
    pub(in crate::index) vfs: Vfs,
    pub(in crate::index) root: AbsPathBuf,
    _dir: tempfile::TempDir,
    /// Released last, once the database above is gone.
    _alone: std::sync::MutexGuard<'static, ()>,
}

/// Two databases indexed at the same time in one process end in a segmentation fault, so the
/// tests, which libtest runs on threads of one process, take turns.
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn project() -> Project {
    project_source(COMMON, &CargoConfig::default())
}

fn project_source(source: &str, cargo: &CargoConfig) -> Project {
    let alone = ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = tempfile::tempdir().expect("a directory");
    let top = crate::path::canonical(dir.path()).expect("resolvable");
    let path = top.join("probe");
    fs::create_dir_all(path.join("src")).expect("mkdir");
    fs::create_dir_all(top.join("dep/src")).expect("mkdir");
    fs::write(
        top.join("dep/Cargo.toml"),
        "[package]\nname = \"dep\"\nversion = \"0.3.0\"\nedition = \"2024\"\n",
    )
    .expect("write");
    fs::write(top.join("dep/src/lib.rs"), "pub fn outside() {}\n").expect("write");
    fs::write(
        path.join("Cargo.toml"),
        "[package]\nname = \"probe\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\ndep = { path = \"../dep\" }\n",
    )
    .expect("write");
    let mut lib = String::from("pub mod common;\n");
    fs::write(path.join("src/common.rs"), source).expect("write");
    for n in 0..MODULES {
        writeln!(lib, "pub mod m{n:03};").expect("a string takes it");
        let next = (n + 1) % MODULES;
        let module = format!(
            "pub fn f{n:03}() {{\n    let local = 1;\n    let _ = local;\n    super::m{next:03}::f{next:03}();\n    dep::outside();\n    super::common::shared();\n}}\n"
        );
        fs::write(path.join(format!("src/m{n:03}.rs")), module).expect("write");
    }
    fs::write(path.join("src/lib.rs"), lib).expect("write");
    opened(alone, dir, path, cargo)
}

fn opened(
    alone: std::sync::MutexGuard<'static, ()>,
    dir: tempfile::TempDir,
    path: std::path::PathBuf,
    cargo: &CargoConfig,
) -> Project {
    let load = LoadCargoConfig {
        load_out_dirs_from_check: false,
        with_proc_macro_server: ProcMacroServerChoice::None,
        prefill_caches: false,
        num_worker_threads: 1,
        proc_macro_processes: 1,
    };
    let (db, vfs, _) = load_workspace_at(&path, cargo, &load, &|_| ()).expect("the project loads");
    Project {
        _alone: alone,
        root: AbsPathBuf::assert_utf8(path),
        host: AnalysisHost::with_database(db),
        vfs,
        _dir: dir,
    }
}

impl Project {
    fn files(&self) -> Vec<FileId> {
        Files::of(&self.host, &self.vfs, &self.root).modules
    }

    /// The index with parts of `size` files and `workers` threads, and what each batch showed.
    fn index(&mut self, size: usize, workers: usize) -> (Index, Vec<Batch>) {
        let files = Files::of(&self.host, &self.vfs, &self.root);
        let mut parts: Vec<Part> = files
            .modules
            .chunks(size)
            .map(|files| Part {
                view: View::Any,
                files: files.to_vec(),
                again: false,
                calls: Calls::default(),
            })
            .collect();
        for part in files.others {
            let view = View::Of(part.krate);
            parts.extend(crate_parts(&view, &self.vfs, &part));
        }
        let mut batches = Vec::new();
        let (index, _) = index(
            &mut self.host,
            &self.vfs,
            &self.root,
            &parts,
            workers,
            Options {
                metadata: Metadata {
                    project_root: "file:///the/root".into(),
                    ..Metadata::default()
                },
                split: &SplitScope::default(),
            },
            &mut |batch| batches.push(batch),
        );
        (index, batches)
    }
}

fn document<'a>(index: &'a Index, path: &str) -> &'a Document {
    index
        .documents
        .iter()
        .find(|document| document.relative_path == path)
        .unwrap_or_else(|| panic!("no document for {path}"))
}

fn roles(document: &Document, symbol: &str) -> Vec<i32> {
    document
        .occurrences
        .iter()
        .filter(|occurrence| occurrence.symbol == symbol)
        .map(|occurrence| occurrence.symbol_roles)
        .collect()
}

#[test]
fn the_index_holds_definitions_references_and_local_symbols() {
    let mut project = project();
    let (index, _) = project.index(PART, 1);
    assert_eq!(index.documents.len(), MODULES + 2);

    let callee = "rust-analyzer cargo probe 0.1.0 lib/m001/f001().";
    let defining = document(&index, "src/m001.rs");
    assert!(defining.occurrences.iter().any(|occurrence| {
        occurrence.symbol == callee
            && occurrence.symbol_roles == SymbolRole::Definition as i32
            && occurrence.range == [0, 7, 11]
            && occurrence.enclosing_range == [0, 0, 6, 1]
    }));
    let information = defining
        .symbols
        .iter()
        .find(|symbol| symbol.symbol == callee)
        .expect("the function's information");
    assert_eq!(information.display_name, "f001");
    assert_eq!(information.kind.enum_value(), Ok(Kind::Function));
    assert_eq!(information.signature_documentation.text, "pub fn f001()");

    // The reference from another file, which is in another part at any part size below 170.
    let calling = document(&index, "src/m000.rs");
    assert!(calling.occurrences.iter().any(|occurrence| {
        occurrence.symbol == callee
            && occurrence.symbol_roles == 0
            && occurrence.range == [3, 17, 21]
    }));
    // A local is numbered within its document and belongs to the function around it.
    let local = calling
        .symbols
        .iter()
        .find(|symbol| symbol.symbol == "local 0")
        .expect("the local's information");
    assert_eq!(
        local.enclosing_symbol,
        "rust-analyzer cargo probe 0.1.0 lib/m000/f000()."
    );
    // Its use on the next line refers to it and defines nothing.
    assert!(calling.occurrences.iter().any(|occurrence| {
        occurrence.symbol == "local 0"
            && occurrence.symbol_roles == 0
            && occurrence.range == [2, 12, 17]
    }));
    assert_eq!(calling.language, "rust");
    assert_eq!(
        calling.position_encoding.enum_value(),
        Ok(PositionEncoding::UTF8CodeUnitOffsetFromLineStart)
    );
    assert_eq!(information.signature_documentation.language, "rust");
    assert_eq!(index.metadata.project_root, "file:///the/root");

    let common = document(&index, "src/common.rs");
    let of = |symbol: &str| -> Vec<&SymbolInformation> {
        common
            .symbols
            .iter()
            .filter(|information| information.symbol == symbol)
            .collect()
    };
    assert_eq!(
        of("rust-analyzer cargo probe 0.1.0 lib/common/shared().")[0].documentation,
        ["Shared by all."]
    );
    // Two inherent impls of one type: the first one's information only. Two constants that
    // share a symbol: both kept.
    let impls: Vec<&str> = common
        .symbols
        .iter()
        .map(|information| information.symbol.as_str())
        .filter(|symbol| symbol.ends_with("impl#[Twice]"))
        .collect();
    assert_eq!(
        impls,
        ["rust-analyzer cargo probe 0.1.0 lib/common/impl#[Twice]"]
    );
    assert_eq!(
        of("rust-analyzer cargo probe 0.1.0 lib/common/DEEP.").len(),
        2
    );
    // Locals are numbered through the document.
    assert!(
        common
            .symbols
            .iter()
            .any(|information| information.symbol == "local 1")
    );
}

/// A package `probe` of these files, loaded as [`project`] is.
pub(in crate::index) fn package(files: &[(&str, &str)]) -> Project {
    let alone = ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = tempfile::tempdir().expect("a directory");
    let path = crate::path::canonical(dir.path())
        .expect("resolvable")
        .join("probe");
    let manifest = "[package]\nname = \"probe\"\nversion = \"0.1.0\"\nedition = \"2024\"\n";
    for (file, text) in [("Cargo.toml", manifest)].iter().chain(files) {
        let file = path.join(file);
        fs::create_dir_all(file.parent().expect("a parent")).expect("mkdir");
        fs::write(file, text).expect("write");
    }
    opened(alone, dir, path, &CargoConfig::default())
}

#[test]
fn an_operator_is_referred_to_at_its_token_alone() {
    let source = "#![feature(lang_items, no_core)]
#![no_core]
#[lang = \"sized\"]
pub trait Sized {}
#[lang = \"add\"]
pub trait Add<Rhs = Self> {
    type Output;
    fn add(self, other: Rhs) -> Self::Output;
}
pub struct Sum;
impl Add for Sum {
    type Output = Sum;
    fn add(self, _: Sum) -> Sum {
        Sum
    }
}
pub fn total(left: Sum, right: Sum) -> Sum {
    left + right
}
";
    let (index, _) = package(&[("src/lib.rs", source)]).index(PART, 1);
    let sites: Vec<_> = document(&index, "src/lib.rs")
        .occurrences
        .iter()
        .filter(|occurrence| occurrence.range[0] == 17 && occurrence.symbol.ends_with("add()."))
        .map(|occurrence| occurrence.range.clone())
        .collect();
    assert_eq!(sites, [[17, 9, 10]]);
}

/// The symbol at a name, and whether it is defined there.
fn named(index: &Index, file: &str, start: [i32; 2]) -> (String, bool) {
    let occurrence = document(index, file)
        .occurrences
        .iter()
        .find(|occurrence| occurrence.range[..2] == start && occurrence.range[2] > start[1])
        .unwrap_or_else(|| panic!("no occurrence at {start:?} in {file}"));
    let symbol = occurrence
        .symbol
        .strip_prefix("rust-analyzer cargo probe 0.1.0 ")
        .expect("a symbol of the package");
    (
        symbol.to_owned(),
        occurrence.symbol_roles == SymbolRole::Definition as i32,
    )
}

/// A test target that calls `go` of its module `support`.
const CALLS_SUPPORT: &str = "mod support;\nfn run() { support::go() }\n";
const SUPPORT: &str = "pub fn go() {}\n";

#[test]
fn a_definition_is_named_with_the_one_target_that_compiles_it() {
    let other = "#[path = \"other.rs\"]\nmod support;\nfn run() { support::go() }\n";
    let (index, _) = package(&[
        ("src/lib.rs", "pub mod test;\n"),
        ("src/test.rs", "pub fn f() {}\n"),
        ("src/main.rs", "fn main() {}\n"),
        ("src/bin/two-words.rs", "fn main() {}\n"),
        ("src/bin/two_words.rs", "fn main() {}\n"),
        ("build.rs", "fn main() {}\n"),
        ("tests/first.rs", CALLS_SUPPORT),
        ("tests/support/mod.rs", SUPPORT),
        ("tests/second/main.rs", other),
        ("tests/second/other.rs", SUPPORT),
    ])
    .index(PART, 1);
    for (file, start, symbol) in [
        ("src/test.rs", [0, 7], "lib/test/f()."),
        ("src/main.rs", [0, 3], "bin/probe/main()."),
        ("src/bin/two-words.rs", [0, 3], "bin/two-words/main()."),
        ("src/bin/two_words.rs", [0, 3], "bin/two_words/main()."),
        ("build.rs", [0, 3], "build/main()."),
        ("tests/support/mod.rs", [0, 7], "test/first/support/go()."),
        ("tests/second/other.rs", [0, 7], "test/second/support/go()."),
    ] {
        assert_eq!(named(&index, file, start), (symbol.into(), true), "{file}");
    }
    for (file, line, symbol) in [
        ("tests/first.rs", 1, "test/first/support/go()."),
        ("tests/second/main.rs", 2, "test/second/support/go()."),
    ] {
        assert_eq!(
            named(&index, file, [line, 20]),
            (symbol.into(), false),
            "{file}"
        );
    }
    let roots: Vec<&str> = index
        .documents
        .iter()
        .flat_map(|document| &document.occurrences)
        .filter(|occurrence| occurrence.range[..2] == [0, 0] && occurrence.range.len() == 4)
        .filter_map(|occurrence| occurrence.symbol.rsplit(' ').next())
        .collect();
    for root in [
        "lib/",
        "bin/probe/",
        "bin/two-words/",
        "build/",
        "test/first/",
    ] {
        assert!(roots.contains(&root), "{root} in {roots:?}");
    }
}

#[test]
fn a_shared_definition_keeps_its_name_as_further_targets_come_to_share_it() {
    // The third sorts before the others.
    for (tests, target) in [
        (&["first"][..], "test/first"),
        (&["first", "second"], "shared"),
        (&["first", "second", "added"], "shared"),
    ] {
        let paths: Vec<String> = tests
            .iter()
            .map(|name| format!("tests/{name}.rs"))
            .collect();
        let mut files = vec![("src/lib.rs", ""), ("tests/support/mod.rs", SUPPORT)];
        files.extend(paths.iter().map(|path| (path.as_str(), CALLS_SUPPORT)));
        let (index, _) = package(&files).index(1, 2);
        let symbol = format!("{target}/support/go().");
        assert_eq!(
            named(&index, "tests/support/mod.rs", [0, 7]),
            (symbol.clone(), true)
        );
        for path in &paths {
            assert_eq!(named(&index, path, [1, 20]), (symbol.clone(), false));
        }
    }
}

#[test]
fn a_file_that_targets_mount_as_different_modules_has_the_names_of_one() {
    let mount = |name: &str| {
        format!("#[path = \"support/mod.rs\"]\nmod {name};\nfn run() {{ {name}::go() }}\n")
    };
    let (one, two) = (mount("one"), mount("two"));
    let (index, _) = package(&[
        ("src/lib.rs", ""),
        ("tests/first.rs", &one),
        ("tests/second.rs", &two),
        ("tests/support/mod.rs", SUPPORT),
    ])
    .index(PART, 1);
    for file in ["tests/first.rs", "tests/second.rs"] {
        assert_eq!(
            named(&index, file, [2, 16]),
            ("test/first/one/go().".into(), false)
        );
    }
    assert_eq!(
        named(&index, "tests/support/mod.rs", [0, 7]),
        ("test/first/one/go().".into(), true)
    );
}

#[test]
fn a_file_of_several_targets_says_what_it_means_in_each() {
    let root =
        |module: &str| format!("{module}\npub fn here() {{}}\nfn run() {{ support::go() }}\n");
    let elsewhere = "#[path = \"../tests/support/mod.rs\"]\npub mod support;";
    let (index, _) = package(&[
        ("src/lib.rs", ""),
        ("benches/early.rs", &root(elsewhere)),
        ("tests/first.rs", &root("mod support;")),
        ("tests/second.rs", &root("mod support;")),
        (
            "tests/support/mod.rs",
            "pub fn go() { crate::here(); own() }\nfn own() {}\n",
        ),
    ])
    .index(PART, 1);
    let file = "tests/support/mod.rs";
    assert_eq!(at(&index, file, &[0, 7, 9]), ["= shared/support/go()."]);
    assert_eq!(at(&index, file, &[0, 29, 32]), ["shared/support/own()."]);
    let mut here = at(&index, file, &[0, 21, 25]);
    here.sort();
    assert_eq!(
        here,
        [
            "bench/early/here().",
            "test/first/here().",
            "test/second/here()."
        ]
    );
}

#[test]
fn an_included_file_and_a_crate_root_can_be_shared() {
    let manifest = "[package]\nname = \"probe\"\nversion = \"0.1.0\"\nedition = \"2024\"
[[test]]\nname = \"left\"\npath = \"tests/root.rs\"
[[test]]\nname = \"right\"\npath = \"tests/root.rs\"
[[test]]\nname = \"first\"\npath = \"tests/first.rs\"
[[test]]\nname = \"second\"\npath = \"tests/second.rs\"
";
    let includes = "include!(\"parts/go.rs\");
fn run() { go() }
#[rustc_builtin_macro]
macro_rules! include { ($file:expr) => {}; }
";
    let (index, _) = package(&[
        ("Cargo.toml", manifest),
        ("src/lib.rs", ""),
        ("tests/root.rs", "fn run() {}\n"),
        ("tests/first.rs", includes),
        ("tests/second.rs", includes),
        ("tests/parts/go.rs", SUPPORT),
    ])
    .index(PART, 1);
    assert_eq!(
        named(&index, "tests/root.rs", [0, 0]),
        ("shared/crate/".into(), true)
    );
    assert_eq!(
        named(&index, "tests/root.rs", [0, 3]),
        ("shared/run().".into(), true)
    );
    for file in ["tests/first.rs", "tests/second.rs"] {
        assert_eq!(
            named(&index, file, [1, 11]),
            ("shared/go().".into(), false),
            "{file}"
        );
    }
}

pub(in crate::index) const PROBE: &str =
    "[package]\nname = \"probe\"\nversion = \"0.1.0\"\nedition = \"2024\"\n";

/// The compiler's `include!`, which these projects have no standard library for.
pub(in crate::index) const INCLUDE: &str = "#[rustc_builtin_macro]
macro_rules! include { ($file:expr) => {}; }
";

/// The descriptors of the symbols that `file` names at `range`, those it defines there marked.
fn at(index: &Index, file: &str, range: &[i32]) -> Vec<String> {
    let document = index
        .documents
        .iter()
        .find(|document| document.relative_path == file)
        .unwrap_or_else(|| panic!("no document {file}"));
    document
        .occurrences
        .iter()
        .filter(|occurrence| occurrence.range == range)
        .map(|occurrence| {
            let role = if occurrence.symbol_roles == 0 {
                ""
            } else {
                "= "
            };
            let name = occurrence
                .symbol
                .splitn(5, ' ')
                .last()
                .expect("descriptors");
            format!("{role}{name}")
        })
        .collect()
}

#[test]
fn an_included_file_is_indexed_as_the_module_that_takes_it_in_sees_it() {
    // The included file comes first in the order of paths.
    let (index, _) = package(&[
        ("Cargo.toml", PROBE),
        (
            "src/lib.rs",
            &format!("{INCLUDE}pub mod part;\npub mod whole;\n"),
        ),
        ("src/part.rs", "pub fn used() {}\n"),
        ("src/a.rs", "pub fn taken() { super::part::used() }\n"),
        (
            "src/whole.rs",
            "include !(\"a.rs\");\nfn user() { taken() }\n",
        ),
    ])
    .index(PART, 1);
    assert_eq!(index.documents.len(), 4);
    assert_eq!(
        at(&index, "src/a.rs", &[0, 7, 12]),
        ["= lib/whole/taken()."]
    );
    assert_eq!(at(&index, "src/a.rs", &[0, 30, 34]), ["lib/part/used()."]);
    assert_eq!(
        at(&index, "src/whole.rs", &[1, 12, 17]),
        ["lib/whole/taken()."]
    );
    // What it does not define is still named as before, and the file is no second module.
    assert_eq!(at(&index, "src/lib.rs", &[2, 8, 12]), ["lib/part/"]);
    assert_eq!(at(&index, "src/a.rs", &[0, 0, 1, 0]), [""; 0]);
}

#[test]
fn a_reference_outside_an_included_files_definitions_stands_at_the_call() {
    let (index, _) = package(&[
        ("Cargo.toml", PROBE),
        (
            "src/lib.rs",
            &format!("{INCLUDE}pub mod part;\ninclude!(\"outer.rs\");\n"),
        ),
        ("src/part.rs", "pub fn one() {}\npub fn two() {}\n"),
        (
            "src/outer.rs",
            "include!(\"inner.rs\");\nmod inline { include!(\"nested.rs\"); }\n",
        ),
        (
            "src/inner.rs",
            "use crate::part::one;\nfn calls() { one() }\n",
        ),
        ("src/nested.rs", "use crate::part::two;\n"),
    ])
    .index(PART, 1);
    // `inner.rs` is written into `outer.rs` and that into the crate's root.
    assert_eq!(
        at(&index, "src/lib.rs", &[3, 9, 19]),
        ["lib/", "lib/part/", "lib/part/one().", "lib/include!"]
    );
    assert_eq!(at(&index, "src/outer.rs", &[0, 9, 19]), [""; 0]);
    assert_eq!(at(&index, "src/inner.rs", &[0, 17, 20]), [""; 0]);
    assert_eq!(
        at(&index, "src/inner.rs", &[1, 13, 16]),
        ["lib/part/one()."]
    );
    // `nested.rs` is written into a module that a definition covers.
    assert_eq!(
        at(&index, "src/outer.rs", &[1, 22, 33]),
        ["lib/", "lib/part/", "lib/part/two()."]
    );
}

#[test]
fn a_file_included_in_several_places_says_what_it_means_in_each() {
    let module = "pub fn local() {}\ninclude!(\"outer.rs\");\nfn caller() { shared() }\n";
    let (index, _) = package(&[
        ("Cargo.toml", PROBE),
        ("src/lib.rs", &format!("{INCLUDE}pub mod a;\npub mod b;\n")),
        ("src/a.rs", module),
        ("src/b.rs", module),
        ("src/outer.rs", "include!(\"inner.rs\");\n"),
        (
            "src/inner.rs",
            "use self::local as other;\npub fn shared() { let here = local(); here }\n",
        ),
    ])
    .index(PART, 1);
    assert_eq!(index.documents.len(), 5);
    assert_eq!(
        at(&index, "src/inner.rs", &[1, 7, 13]),
        ["= lib/a/shared()."]
    );
    assert_eq!(
        at(&index, "src/inner.rs", &[1, 29, 34]),
        ["lib/a/local().", "lib/b/local()."]
    );
    // A variable is the same one in every place.
    assert_eq!(at(&index, "src/inner.rs", &[1, 38, 42]).len(), 1);
    for (file, local) in [
        ("src/a.rs", "lib/a/local()."),
        ("src/b.rs", "lib/b/local()."),
    ] {
        assert_eq!(at(&index, file, &[2, 14, 20]), ["lib/a/shared()."]);
        assert!(at(&index, file, &[1, 9, 19]).contains(&local.to_owned()));
    }
    let information = |document: &Document| document.symbols.len();
    let inner = document(&index, "src/inner.rs");
    let named: std::collections::BTreeSet<_> =
        inner.symbols.iter().map(|symbol| &symbol.symbol).collect();
    assert_eq!(information(inner), named.len());
}

#[test]
fn a_module_that_another_target_includes_keeps_its_names() {
    let targets = "[[test]]\nname = \"first\"\n[[test]]\nname = \"second\"\n";
    let (index, _) = package(&[
        ("Cargo.toml", &format!("{PROBE}{targets}")),
        ("src/lib.rs", "mod table;\nmod words;\n"),
        ("src/table.rs", "pub fn go() { crate::words::one() }\n"),
        ("src/words.rs", "pub fn one() {}\n"),
        (
            "tests/first.rs",
            &format!("{INCLUDE}include!(\"../src/table.rs\");\nmod words {{ pub fn one() {{}} }}\nfn run() {{ go() }}\n"),
        ),
        (
            "tests/second.rs",
            &format!("{INCLUDE}mod deep {{ include!(\"../src/table.rs\"); }}\nmod words {{ pub fn one() {{}} }}\nfn run() {{ deep::go() }}\n"),
        ),
    ])
    .index(PART, 1);
    let table = "src/table.rs";
    assert_eq!(at(&index, table, &[0, 7, 9]), ["= lib/table/go()."]);
    assert_eq!(
        at(&index, "tests/first.rs", &[4, 11, 13]),
        ["lib/table/go()."]
    );
    assert_eq!(
        at(&index, "tests/second.rs", &[4, 17, 19]),
        ["lib/table/go()."]
    );
    assert_eq!(
        at(&index, table, &[0, 28, 31]),
        [
            "lib/words/one().",
            "test/first/words/one().",
            "test/second/words/one()."
        ]
    );
}

#[test]
fn an_include_of_a_composed_path_is_where_its_argument_is() {
    let concat = "#[rustc_builtin_macro]\nmacro_rules! concat { ($($e:expr),*) => {}; }\n";
    let (index, _) = package(&[
        ("Cargo.toml", PROBE),
        (
            "src/lib.rs",
            &format!("{INCLUDE}{concat}mod part;\ninclude!( concat!(\"a\", \".rs\") );\n"),
        ),
        ("src/part.rs", "pub fn one() {}\n"),
        ("src/a.rs", "use crate::part::one;\n"),
    ])
    .index(PART, 1);
    assert_eq!(
        at(&index, "src/lib.rs", &[5, 10, 29]),
        ["lib/", "lib/part/", "lib/part/one()."]
    );
}

#[test]
fn an_item_of_an_extern_block_is_named_with_its_target() {
    let foreign = "unsafe extern \"C\" { fn outside(); }\nfn main() { unsafe { outside() } }\n";
    let (index, _) = package(&[("src/lib.rs", ""), ("src/bin/tool.rs", foreign)]).index(PART, 1);
    assert_eq!(
        named(&index, "src/bin/tool.rs", [0, 23]),
        ("bin/tool/outside().".into(), true)
    );
    assert_eq!(
        named(&index, "src/bin/tool.rs", [1, 21]),
        ("bin/tool/outside().".into(), false)
    );
}

#[test]
fn direct_function_items_follow_their_owners() {
    let mut project = project();
    let (index, _) = project.index(PART, WORKERS);
    let common = document(&index, "src/common.rs");
    let roles = |descriptor: &str| {
        roles(
            common,
            &format!("rust-analyzer cargo probe 0.1.0 lib/common/{descriptor}"),
        )
    };
    let definition = SymbolRole::Definition as i32;
    for owner in ["one().", "other()."] {
        assert_eq!(roles(&format!("{owner}LIMIT.")), [definition, 0]);
        assert_eq!(roles(&format!("{owner}nested().")), [definition, 0]);
    }
    assert_eq!(roles("LIMIT."), Vec::<i32>::new());
    assert_eq!(roles("nested()."), Vec::<i32>::new());
    assert_eq!(roles("DEEP."), [definition, 0, definition, 0]);
    let here = common
        .symbols
        .iter()
        .find(|information| information.display_name == "here")
        .expect("the local binding inside a qualified function");
    assert_eq!(
        here.enclosing_symbol,
        "rust-analyzer cargo probe 0.1.0 lib/common/one().nested()."
    );
}

/// Everything the body `$body` declares and names, in two functions and two methods.
const ITEMS_OF_BODIES: &str = "pub fn shared() {}
pub struct Owner;
impl Owner {
    pub fn first() { /*body*/ }
    pub fn second() { /*body*/ }
}
pub fn first() { /*body*/ }
pub async fn second() { /*body*/ }
";
const ITEMS_OF_A_BODY: &str = "
    static LIMIT: u8 = 1;
    enum Kind { One { size: u8 }, Two(u8) }
    struct Local { size: u8 }
    impl Local {
        const MAX: u8 = 3;
        fn new() -> Self { Self { size: Self::MAX } }
    }
    impl Local {
        fn size(&self) -> u8 { let here = self.size; here }
    }
    trait Act { type Out; fn act(&self) -> u8; }
    impl Act for Local { type Out = Kind; fn act(&self) -> u8 { self.size() + LIMIT } }
    union Bits { whole: u8 }
    type Alias = Local;
    struct Pair(u8, Local);
    impl Pair { fn sum(&self) -> u8 { self.0 + self.1.size } }
    let made: Alias = Local::new();
    made.act();
    Pair(1, made).sum();
    let _ = (Kind::One { size: 1 }, Kind::Two(2), Bits { whole: 1 });
";

#[test]
fn a_type_or_static_of_a_body_and_all_it_owns_follow_their_function() {
    let source = ITEMS_OF_BODIES.replace("/*body*/", ITEMS_OF_A_BODY);
    let mut project = project_source(&source, &CargoConfig::default());
    let (index, _) = project.index(PART, WORKERS);
    let common = document(&index, "src/common.rs");
    let owners = [
        "impl#[Owner]first().",
        "impl#[Owner]second().",
        "first().",
        "second().",
    ];
    let lines = i32::try_from(ITEMS_OF_A_BODY.lines().count()).expect("a small number");
    let mut bodies = Vec::new();
    for (at, owner) in owners.into_iter().enumerate() {
        let opening = source
            .lines()
            .enumerate()
            .filter(|(_, line)| line.contains("fn first() {") || line.contains("fn second() {"))
            .nth(at)
            .and_then(|(line, _)| i32::try_from(line).ok())
            .expect("the line of the owner");
        let prefix = format!("rust-analyzer cargo probe 0.1.0 lib/common/{owner}");
        let body: Vec<_> = common
            .occurrences
            .iter()
            .filter(|occurrence| (opening + 1..opening + lines).contains(&occurrence.range[0]))
            .filter(|occurrence| !occurrence.symbol.starts_with("local "))
            .map(|occurrence| {
                let symbol = occurrence.symbol.strip_prefix(&prefix);
                (
                    occurrence.range[0] - opening,
                    occurrence.range[1..].to_vec(),
                    symbol.unwrap_or(&occurrence.symbol).to_owned(),
                    occurrence.symbol_roles,
                )
            })
            .collect();
        bodies.push(body);
    }
    let defined: Vec<&str> = bodies[0]
        .iter()
        .filter(|(.., roles)| *roles == SymbolRole::Definition as i32)
        .map(|(_, _, symbol, _)| symbol.as_str())
        .collect();
    assert_eq!(
        defined,
        [
            "LIMIT.",
            "Kind#",
            "Kind#One#",
            "Kind#One#size.",
            "Kind#Two#",
            "Local#",
            "Local#size.",
            "impl#[Local]MAX.",
            "impl#[Local]new().",
            "impl#[Local]size().",
            "Act#",
            "Act#Out#",
            "Act#act().",
            "impl#[Local][Act]Out#",
            "impl#[Local][Act]act().",
            "Bits#",
            "Bits#whole.",
            "Alias#",
            "Pair#",
            "impl#[Pair]sum().",
            "Kind#Two#0.",
            "Pair#0.",
            "Pair#1.",
        ]
    );
    for body in &bodies {
        assert!(
            !body.iter().any(|(_, _, symbol, _)| symbol.contains(' ')),
            "every name in the body is under its owner: {body:?}"
        );
        assert_eq!(body, &bodies[0]);
    }
    let enclosing: Vec<_> = common
        .symbols
        .iter()
        .filter(|information| information.display_name == "here")
        .map(|information| information.enclosing_symbol.as_str())
        .collect();
    assert_eq!(
        enclosing,
        owners.map(|owner| format!(
            "rust-analyzer cargo probe 0.1.0 lib/common/{owner}impl#[Local]size()."
        ))
    );
}

const BODY_AND_ATTRIBUTE_SCOPES: &str = "
        pub fn shared() {}
        struct Outside;
        macro_rules! make_item {
            ($definition:ident, $reference:ident) => {
                const $definition: u8 = 3;
                let _ = $reference;
            };
        }
        macro_rules! make_type {
            ($name:ident, $value:expr) => {
                struct $name { part: u8 }
                let _ = $name { part: $value };
            };
        }
        #[test]
        fn tested() {
            const YES: u8 = 1;
            let _ = YES;
            static TEST_STATIC: u8 = 1;
            let _ = TEST_STATIC;
            struct Pair<A,  B> { one: A, two: B }
            impl<A, B> Pair<A,  B> { fn made(one: A, two: B) -> Self { Self { one, two } } }
            let _ = Pair::made(1, 2).one;
            make_item!(GENERATED, GENERATED);
            make_type!(MadeType, 1);
        }
        #[test_case]
        fn custom() {
            const CASE: u8 = 1;
            let _ = CASE;
        }
        #[bench]
        fn benchmark() {
            const BENCH: u8 = 2;
            let _ = BENCH;
        }
        #[cfg_attr(all(), bench)]
        fn configured_benchmark() {
            const CFG_BENCH: u8 = 2;
            let _ = CFG_BENCH;
        }
        #[cfg_attr(all(), cfg_attr(test, test_case))]
        fn configured_case() {
            const CFG_CASE: u8 = 2;
            let _ = CFG_CASE;
        }
        fn outer() {
            #[test]
            fn inner_test() {
                const NESTED_TEST: u8 = 8;
                let _ = NESTED_TEST;
            }
        }
        async fn async_owner() -> u8 {
            const ASYNC_ITEM: u8 = 1;
            ASYNC_ITEM
        }
        macro_rules! make_test {
            ($name:ident, $definition:ident, $reference:ident) => {
                #[test]
                fn $name() {
                    const $definition: u8 = 3;
                    let _ = $reference;
                }
            };
        }
        make_test!(macro_test, MACRO_TEST, MACRO_TEST);
        #[inline]
        fn ordinary() {
            #[cfg(all())]
            const VALUE: u8 = 4;
            #[inline]
            fn written() -> u8 { VALUE }
            let _ = written();
            static STATIC: u8 = 5;
            let _ = STATIC;
            { const BLOCK: u8 = 6; let _ = BLOCK; }
            { const BLOCK: u8 = 7; let _ = BLOCK; }
            { struct InBlock { part: u8 } let _ = InBlock { part: 1 }; }
            let _ = || { const CLOSURE: u8 = 7; CLOSURE };
            let _ = async { const ASYNC: u8 = 7; ASYNC };
            let _ = const { const CONST_BLOCK: u8 = 7; CONST_BLOCK };
            if true { const CONDITIONAL: u8 = 7; let _ = CONDITIONAL; }
            match 0 {
                _ => { const ARM: u8 = 7; let _ = ARM; }
            }
            const INIT: u8 = { const INSIDE: u8 = 8; INSIDE };
            let _ = INIT;
            static STATIC_INIT: u8 = { const STATIC_INSIDE: u8 = 8; STATIC_INSIDE };
            let _ = STATIC_INIT;
            struct Local;
            impl Local {
                const ITEM: u8 = 9;
                fn method() -> u8 { const METHOD: u8 = 10; METHOD }
            }
            let _ = Local::method() + Local::ITEM;
            impl Outside { fn inside() {} }
            trait LocalTrait {
                fn method() -> u8 { const TRAIT_BODY: u8 = 11; TRAIT_BODY }
            }
        }
    ";

const TUPLES: &str = "
pub fn shared() {}
pub struct Unread(pub u8);
pub struct Read<T>(
    /// The first.
    pub(crate) T,
    #[allow(unused)] Vec<(T, u8)>,
);
pub enum Choice { Empty, Both(u8, Unread) }
#[cfg(any())]
pub struct Absent(u8);
#[derive(Clone)]
pub struct Derived(u8);
#[cfg(test)]
pub mod gated { pub struct Bare(
    // A comment, no part of the field's name.
    #[allow(unused)] pub u8, #[cfg(any())] u16, /* another */ Vec<u8>,
); }
macro_rules! make { ($name:ident, $kind:ty) => { pub struct $name($kind); }; }
make!(Made, u8);
pub fn read(r: &Read<u8>, d: &Derived, m: &Made) -> u8 { r.0 + r.0 + d.0 + m.0 }
pub fn both() -> Choice { Choice::Both(1, Unread(2)) }
";

#[test]
fn a_written_field_of_a_tuple_is_defined_where_it_is_declared() {
    let cargo = CargoConfig {
        set_test: true,
        ..CargoConfig::default()
    };
    let mut project = project_source(TUPLES, &cargo);
    let (index, _) = project.index(PART, WORKERS);
    let common = document(&index, "src/common.rs");
    let lines: Vec<_> = TUPLES.lines().collect();
    let text = |range: &[i32]| {
        let at = |i: usize| usize::try_from(range[i]).expect("a position");
        assert_eq!(range.len(), 3, "a range on one line");
        lines[at(0)][at(1)..at(2)].to_owned()
    };
    let prefix = "rust-analyzer cargo probe 0.1.0 lib/common/";
    let fields: Vec<_> = common
        .occurrences
        .iter()
        .filter_map(|o| Some((o, o.symbol.strip_prefix(prefix)?)))
        .filter(|(_, symbol)| symbol.ends_with("#0.") || symbol.ends_with("#1."))
        .map(|(o, symbol)| (symbol, o.symbol_roles, text(&o.range)))
        .collect();
    let of = |role: i32| -> Vec<_> {
        fields
            .iter()
            .filter(|(_, roles, _)| *roles == role)
            .map(|(symbol, _, text)| (*symbol, text.as_str()))
            .collect()
    };
    assert_eq!(
        of(SymbolRole::Definition as i32),
        [
            ("Unread#0.", "u8"),
            ("Read#0.", "T"),
            ("Read#1.", "Vec<(T, u8)>"),
            ("Choice#Both#0.", "u8"),
            ("Choice#Both#1.", "Unread"),
            ("Derived#0.", "u8"),
            ("gated/Bare#0.", "u8"),
            ("gated/Bare#1.", "Vec<u8>"),
        ]
    );
    assert_eq!(
        of(0),
        [
            ("Read#0.", "0"),
            ("Read#0.", "0"),
            ("Derived#0.", "0"),
            ("Made#0.", "0")
        ],
        "a field that a macro writes is defined nowhere"
    );
    // The syntax layer marks each definition in a test gate at its position.
    let ranges = crate::syntax::cfg_test_ranges(TUPLES);
    let is_gated = |place: (u32, u32)| {
        let mut around = ranges.iter();
        around.any(|range| (range.start()..range.end()).contains(&place))
    };
    let gated: Vec<_> = common
        .occurrences
        .iter()
        .filter(|occurrence| occurrence.symbol_roles == SymbolRole::Definition as i32)
        .map(|occurrence| [0, 1].map(|at| occurrence.range[at].cast_unsigned()))
        .filter(|place| is_gated((place[0], place[1])))
        .map(|[line, col]| {
            let line = TUPLES.lines().nth(line as usize).unwrap();
            let name = line[col as usize..].split(|c: char| !c.is_alphanumeric());
            name.map(str::to_owned).next().unwrap()
        })
        .collect();
    // An unnamed field is defined at its type.
    assert_eq!(gated, ["gated", "Bare", "u8", "Vec"]);
    let described: Vec<_> = common
        .symbols
        .iter()
        .filter(|information| information.kind.enum_value() == Ok(Kind::Field))
        .map(|information| information.display_name.as_str())
        .collect();
    assert_eq!(described.len(), 9, "{described:?}");
}

const EXTERN_CRATES: &str = "\
pub extern crate dep as other;
extern crate dep;
extern crate self as me;
use dep as used;
pub fn calls() { other::outside(); dep::outside(); me::common::calls(); }
#[cfg(feature = \"off\")]
extern crate dep as off;
";

#[test]
fn an_extern_crate_line_refers_to_the_root_of_the_crate() {
    let mut project = project_source(EXTERN_CRATES, &CargoConfig::default());
    let (index, _) = project.index(PART, WORKERS);
    let common = document(&index, "src/common.rs");
    let at = |line: i32| -> Vec<_> {
        let on_line = common.occurrences.iter().filter(|o| o.range[0] == line);
        on_line
            .map(|o| (o.range[1], o.symbol.as_str(), o.symbol_roles))
            .collect()
    };
    let definition = SymbolRole::Definition as i32;
    let dep = "rust-analyzer cargo dep 0.3.0 lib/";
    let module = (0, "rust-analyzer cargo probe 0.1.0 lib/common/", definition);
    assert_eq!(
        at(0),
        [
            module,
            (17, dep, 0),
            (
                24,
                "rust-analyzer cargo probe 0.1.0 lib/common/other/",
                definition
            )
        ]
    );
    assert_eq!(
        at(1),
        [
            (
                13,
                "rust-analyzer cargo probe 0.1.0 lib/common/dep/",
                definition
            ),
            (13, dep, 0)
        ]
    );
    assert_eq!(
        at(2),
        [
            (13, "rust-analyzer cargo probe 0.1.0 lib/", 0),
            (
                21,
                "rust-analyzer cargo probe 0.1.0 lib/common/me/",
                definition
            )
        ]
    );
    // The same symbol as in a `use`.
    assert_eq!(at(3)[0], (4, dep, 0));
    // The build does not compile this one.
    assert_eq!(at(6), []);
}

#[test]
fn only_written_body_items_and_the_builtin_test_owner_qualify() {
    let cargo = CargoConfig {
        set_test: true,
        sysroot: Some(RustLibSource::Discover),
        ..CargoConfig::default()
    };
    let mut project = project_source(BODY_AND_ATTRIBUTE_SCOPES, &cargo);
    let (index, _) = project.index(PART, 2);
    let common = document(&index, "src/common.rs");
    let symbols = |descriptor: &str| {
        roles(
            common,
            &format!("rust-analyzer cargo probe 0.1.0 lib/common/{descriptor}"),
        )
    };
    let definition = SymbolRole::Definition as i32;
    assert_eq!(symbols("tested().YES."), [definition, 0]);
    assert_eq!(symbols("async_owner().ASYNC_ITEM."), [definition, 0]);
    assert_eq!(symbols("ordinary().VALUE."), [definition, 0]);
    assert_eq!(symbols("ordinary().written()."), [definition, 0]);
    assert_eq!(symbols("ordinary().INIT."), [definition, 0]);
    assert_eq!(symbols("ordinary().STATIC."), [definition, 0]);
    assert_eq!(symbols("ordinary().STATIC_INIT."), [definition, 0]);
    assert_eq!(symbols("ordinary().impl#[Local]ITEM."), [definition, 0]);
    // The block is in the body and its type is not.
    assert_eq!(symbols("ordinary().impl#[Outside]inside()."), [definition]);
    assert_eq!(symbols("tested().TEST_STATIC."), [definition, 0]);
    assert_eq!(symbols("tested().Pair#"), [definition, 0, 0]);
    assert_eq!(symbols("tested().Pair#one."), [definition, 0, 0]);
    let generic = "tested().impl#[`Pair<A, B>`]";
    assert_eq!(symbols(&format!("{generic}made().")), [definition, 0]);
    assert_eq!(symbols(generic), [0, 0], "Self, as a type and as a value");
    assert_eq!(symbols("BLOCK."), [definition, 0, definition, 0]);
    // The one written name is the definition; the use is in the expansion.
    assert_eq!(symbols("MadeType#"), [definition]);
    for item in [
        "CASE.",
        "BENCH.",
        "CFG_BENCH.",
        "CFG_CASE.",
        "NESTED_TEST.",
        "GENERATED.",
        "MACRO_TEST.",
        "InBlock#",
        "InBlock#part.",
        "CLOSURE.",
        "ASYNC.",
        "CONST_BLOCK.",
        "CONDITIONAL.",
        "ARM.",
        "INSIDE.",
        "STATIC_INSIDE.",
        "METHOD.",
        "TRAIT_BODY.",
    ] {
        assert_eq!(symbols(item), [definition, 0], "{item}");
    }
}

#[test]
fn builtin_test_expansion_without_test_cfg_emits_no_body() {
    let cargo = CargoConfig {
        sysroot: Some(RustLibSource::Discover),
        ..CargoConfig::default()
    };
    let source = "
        pub fn shared() {}
        #[test]
        fn tested() { const TEST_ONLY: u8 = 1; let _ = TEST_ONLY; }
        fn ordinary() { const CONTROL: u8 = 2; let _ = CONTROL; }
    ";
    let mut project = project_source(source, &cargo);
    let (index, _) = project.index(PART, 1);
    let common = document(&index, "src/common.rs");
    assert!(
        !common
            .occurrences
            .iter()
            .any(|occ| occ.symbol.ends_with("TEST_ONLY."))
    );
    assert_eq!(
        roles(
            common,
            "rust-analyzer cargo probe 0.1.0 lib/common/ordinary().CONTROL."
        ),
        [SymbolRole::Definition as i32, 0]
    );
}

const PROC_MACROS: &str = r#"
use proc_macro::TokenStream;

fn append(marker: TokenStream, mut item: TokenStream) -> TokenStream {
    item.extend(format!("fn {marker}() {{}}").parse::<TokenStream>().unwrap());
    item
}

#[proc_macro_attribute]
pub fn test(marker: TokenStream, item: TokenStream) -> TokenStream {
    append(marker, item)
}

#[proc_macro_attribute]
pub fn preserve(marker: TokenStream, item: TokenStream) -> TokenStream {
    append(marker, item)
}

#[proc_macro_derive(GeneratedMethod)]
pub fn generate_method(_: TokenStream) -> TokenStream {
    "impl Derived { fn generated() -> u8 { const DERIVED: u8 = 4; DERIVED } }"
        .parse().unwrap()
}
"#;

const PROC_USERS: &str = r"
#[fixture_attrs::test(test_marker)]
fn wrapped() -> u8 {
    const WRAPPED: u8 = 1;
    WRAPPED
}

#[fixture_attrs::test(first_test)]
#[fixture_attrs::preserve(second_preserve)]
fn test_first() -> u8 {
    const TEST_FIRST: u8 = 2;
    TEST_FIRST
}

#[fixture_attrs::preserve(first_preserve)]
#[fixture_attrs::test(second_test)]
fn preserve_first() -> u8 {
    const PRESERVE_FIRST: u8 = 3;
    PRESERVE_FIRST
}

#[derive(fixture_attrs::GeneratedMethod)]
struct Derived;

fn calls_expansions() -> u8 {
    test_marker();
    first_test();
    second_preserve();
    first_preserve();
    second_test();
    Derived::generated()
}

fn written() -> u8 {
    const CONTROL: u8 = 5;
    CONTROL
}
";

#[test]
fn real_procedural_attributes_keep_the_legacy_symbols() {
    let alone = ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = tempfile::tempdir().expect("a directory");
    let path = crate::path::canonical(dir.path()).expect("resolvable");
    for (name, contents) in [
        (
            "Cargo.toml",
            "[package]\nname='fixture_user'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nfixture_attrs={path='attrs'}\n",
        ),
        ("src/lib.rs", PROC_USERS),
        (
            "attrs/Cargo.toml",
            "[package]\nname='fixture_attrs'\nversion='0.1.0'\nedition='2024'\n[lib]\nproc-macro=true\n",
        ),
        ("attrs/src/lib.rs", PROC_MACROS),
    ] {
        let file = path.join(name);
        fs::create_dir_all(file.parent().expect("a file in the project")).expect("mkdir");
        fs::write(file, contents).expect("write");
    }
    let cargo = CargoConfig {
        sysroot: Some(RustLibSource::Discover),
        ..CargoConfig::default()
    };
    let load = LoadCargoConfig {
        load_out_dirs_from_check: true,
        with_proc_macro_server: ProcMacroServerChoice::Sysroot,
        prefill_caches: false,
        num_worker_threads: 1,
        proc_macro_processes: 1,
    };
    let (db, vfs, server) =
        load_workspace_at(&path, &cargo, &load, &|_| ()).expect("the project loads");
    assert!(server.is_some(), "the procedural macro server started");
    let mut project = Project {
        host: AnalysisHost::with_database(db),
        vfs,
        root: AbsPathBuf::assert_utf8(path),
        _dir: dir,
        _alone: alone,
    };
    let (index, _) = project.index(PART, 1);
    let source = document(&index, "src/lib.rs");
    let symbols = |descriptor: &str| {
        roles(
            source,
            &format!("rust-analyzer cargo fixture_user 0.1.0 lib/{descriptor}"),
        )
    };
    for descriptor in [
        "test_marker().",
        "first_test().",
        "second_preserve().",
        "first_preserve().",
        "second_test().",
        "impl#[Derived]generated().",
    ] {
        assert_eq!(
            symbols(descriptor),
            [0],
            "expanded reference to {descriptor}"
        );
    }
    let definition = SymbolRole::Definition as i32;
    for descriptor in ["WRAPPED.", "TEST_FIRST.", "PRESERVE_FIRST."] {
        assert_eq!(symbols(descriptor), [definition, 0], "{descriptor}");
    }
    assert!(
        source
            .occurrences
            .iter()
            .all(|occ| !occ.symbol.ends_with("DERIVED.")),
        "the derive's generated constant has no written occurrence"
    );
    assert_eq!(symbols("written().CONTROL."), [definition, 0]);
}

fn library(package: &str) -> Published {
    Published {
        package: package.into(),
        target: Target::new("lib", package),
    }
}

fn scoped_item_document(package: &str, proves_owner: bool) -> IndexedDocument {
    let file = FileId::from_raw(1);
    let owner = FileRange {
        file_id: file,
        range: TextRange::new(1.into(), 6.into()),
    };
    let item = FileRange {
        file_id: file,
        range: TextRange::new(10.into(), 15.into()),
    };
    let original = format!("rust-analyzer cargo {package} 1 owner().");
    let legacy = format!("rust-analyzer cargo {package} 1 VALUE.");
    let qualified = format!("rust-analyzer cargo {package} 1 owner().VALUE.");
    IndexedDocument {
        again: false,
        file,
        label: None,
        included: None,
        document: Document {
            occurrences: vec![
                Occurrence {
                    symbol: original.clone(),
                    symbol_roles: SymbolRole::Definition as i32,
                    ..Occurrence::default()
                },
                Occurrence {
                    symbol: legacy,
                    symbol_roles: SymbolRole::Definition as i32,
                    ..Occurrence::default()
                },
            ],
            ..Document::default()
        },
        pending: Vec::new(),
        items: vec![
            ItemOccurrence {
                occurrence: 0,
                definition: owner,
                proposal: None,
            },
            ItemOccurrence {
                occurrence: 1,
                definition: item,
                proposal: proves_owner.then_some(ScopeProposal {
                    owner,
                    owner_symbol: original,
                    item,
                    is_impl: false,
                    symbol: qualified,
                }),
            },
        ],
    }
}

#[test]
fn observations_fall_back_only_in_the_disagreeing_cargo_package() {
    let split = SplitScope {
        units: [("a-first", "a"), ("a-second", "a"), ("b", "other")]
            .map(|(name, package)| (name.into(), library(package)))
            .into(),
        ..SplitScope::default()
    };
    let mut documents = vec![
        scoped_item_document("a-first", true),
        scoped_item_document("a-second", false),
        scoped_item_document("b", true),
    ];
    let item = documents[2].items[1].definition;
    let expected = [(
        ("rust-analyzer cargo other 1 VALUE.".to_owned(), item),
        "rust-analyzer cargo other 1 owner().VALUE.".to_owned(),
    )]
    .into_iter()
    .collect();
    let accepted = scoped_symbols(&documents, &[true, true, true], &split);
    assert_eq!(accepted, expected);
    assert_eq!(
        scoped_symbols(&documents, &[false, true, true], &split),
        expected
    );
    documents.reverse();
    assert_eq!(
        scoped_symbols(&documents, &[true, true, true], &split),
        expected
    );

    let mut raw = String::from("rust-analyzer cargo b 1 VALUE.");
    rewrite(&accepted, &split, &mut raw, Some(item));
    assert_eq!(raw, "rust-analyzer cargo b 1 owner().VALUE.");
    let mut raw = String::from("rust-analyzer cargo a-first 1 VALUE.");
    rewrite(&accepted, &split, &mut raw, Some(item));
    assert_eq!(raw, "rust-analyzer cargo a-first 1 VALUE.");

    assert_eq!(
        scoped_symbols(
            &[
                scoped_item_document("b", true),
                scoped_item_document("b", true)
            ],
            &[true, true],
            &split,
        ),
        expected
    );
}

#[test]
fn an_item_is_renamed_with_all_that_belongs_to_it_or_not_at_all() {
    let split = SplitScope::default();
    let (defined, named) = (SymbolRole::Definition as i32, 0);
    // Beside `VALUE`, the item of the document, `VALUE#part.`, a member it owns.
    let with_member = |occupied: bool, item_roles: i32, member_roles: i32, is_impl: bool| {
        let mut document = scoped_item_document("b", true);
        let site = |start: u32| FileRange {
            file_id: document.file,
            range: TextRange::new(start.into(), (start + 4).into()),
        };
        document.document.occurrences[1].symbol_roles = item_roles;
        let item = document.items[1].proposal.as_mut().expect("a proposal");
        item.is_impl = is_impl;
        let item = item.clone();
        let renamed = "rust-analyzer cargo b 1 owner().VALUE#part.";
        let member = "rust-analyzer cargo b 1 VALUE#part.";
        let mut others = vec![(member, site(20), true, member_roles)];
        if occupied {
            others.push((renamed, site(30), false, defined));
        }
        for (symbol, definition, proposed, symbol_roles) in others {
            document.items.push(ItemOccurrence {
                occurrence: document.document.occurrences.len(),
                definition,
                proposal: proposed.then(|| ScopeProposal {
                    symbol: renamed.to_owned(),
                    is_impl: false,
                    ..item.clone()
                }),
            });
            document.document.occurrences.push(Occurrence {
                symbol: symbol.to_owned(),
                symbol_roles,
                ..Occurrence::default()
            });
        }
        document
    };
    let renamed = |document| scoped_symbols(&[document], &[true], &split).len();
    assert_eq!(renamed(with_member(false, defined, defined, false)), 2);
    assert_eq!(renamed(with_member(true, defined, defined, false)), 0);
    // A member can be named and defined nowhere, when a macro in the item writes it. An item
    // cannot, unless it is an impl.
    assert_eq!(renamed(with_member(false, defined, named, false)), 2);
    assert_eq!(renamed(with_member(false, named, defined, false)), 0);
    assert_eq!(renamed(with_member(false, named, defined, true)), 2);
    assert_eq!(renamed(with_member(true, named, defined, true)), 0);
}

#[test]
fn a_proposal_requires_one_published_owner_and_one_unclaimed_symbol() {
    let unit = || scoped_item_document("b", true);
    let split = SplitScope::default();
    let mut occupied = unit();
    occupied.items.push(ItemOccurrence {
        occurrence: 2,
        definition: FileRange {
            file_id: occupied.file,
            range: TextRange::new(20.into(), 25.into()),
        },
        proposal: None,
    });
    occupied.document.occurrences.push(Occurrence {
        symbol: "rust-analyzer cargo b 1 owner().VALUE.".into(),
        symbol_roles: SymbolRole::Definition as i32,
        ..Occurrence::default()
    });
    assert!(scoped_symbols(&[occupied], &[true], &split).is_empty());

    let mut unrecorded_owner = unit();
    unrecorded_owner.document.occurrences[0].symbol_roles = 0;
    assert!(scoped_symbols(&[unrecorded_owner], &[true], &split).is_empty());

    let mut alternate = unit();
    alternate.items[1].definition.range = TextRange::new(30.into(), 35.into());
    assert!(scoped_symbols(&[unit(), alternate], &[true, true], &split).is_empty());

    let mut duplicate_owner = unit();
    duplicate_owner.items[0].definition.range = TextRange::new(40.into(), 45.into());
    duplicate_owner.items.truncate(1);
    duplicate_owner.document.occurrences.truncate(1);
    assert!(scoped_symbols(&[unit(), duplicate_owner], &[true, true], &split).is_empty());
}

#[test]
fn a_shared_source_keeps_legacy_symbols_only_in_the_ambiguous_package() {
    let _alone = ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = tempfile::tempdir().expect("a directory");
    let path = crate::path::canonical(dir.path()).expect("resolvable");
    fs::write(
        path.join("shared.rs"),
        "pub fn owner() -> u8 { const VALUE: u8 = 1; VALUE }\n",
    )
    .expect("write");
    fs::write(path.join("alternate.rs"), "pub fn owner() {}\n").expect("write");
    let units = [
        ("first", "package_a", "shared.rs"),
        ("second", "package_a", "alternate.rs"),
        ("third", "package_b", "shared.rs"),
    ];
    let crates = units.map(|(name, _, source)| {
        serde_json::json!({
            "root_module": source, "edition": "2024", "display_name": name,
            "version": "0.1.0", "deps": [], "is_workspace_member": true,
            "source": { "include_dirs": ["."], "exclude_dirs": [] },
        })
    });
    fs::write(
        path.join("rust-project.json"),
        serde_json::json!({ "crates": crates }).to_string(),
    )
    .expect("write");
    let load = LoadCargoConfig {
        load_out_dirs_from_check: false,
        with_proc_macro_server: ProcMacroServerChoice::None,
        prefill_caches: false,
        num_worker_threads: 1,
        proc_macro_processes: 1,
    };
    let (db, vfs, _) = load_workspace_at(&path, &CargoConfig::default(), &load, &|_| ())
        .expect("the project loads");
    let root = AbsPathBuf::assert_utf8(path);
    let mut host = AnalysisHost::with_database(db);
    let mut cut = Vec::new();
    for compiled in files::by_crate(&host, &vfs, &root).0 {
        let krate = compiled.krate;
        let db = host.raw_database();
        let label = ra_ap_hir::attach_db(db, || {
            krate.display_name(db).expect("the unit name").to_string()
        });
        cut.extend(crate_parts(&View::Unit(krate, label), &vfs, &compiled));
    }
    let split = SplitScope {
        units: units
            .map(|(name, package, _)| (name.into(), library(package)))
            .into(),
        documents: units
            .map(|(name, _, source)| (name.into(), [source.into()].into()))
            .into(),
    };
    let (index, _) = index(
        &mut host,
        &vfs,
        &root,
        &cut,
        2,
        Options {
            metadata: Metadata::default(),
            split: &split,
        },
        &mut |_| (),
    );
    let definition = SymbolRole::Definition as i32;
    assert_eq!(
        roles(
            document(&index, "first/shared.rs"),
            "rust-analyzer cargo first 0.1.0 lib/VALUE."
        ),
        [definition, 0]
    );
    assert_eq!(
        roles(
            document(&index, "third/shared.rs"),
            "rust-analyzer cargo third 0.1.0 lib/owner().VALUE."
        ),
        [definition, 0]
    );
}

#[test]
fn what_the_parts_refer_to_and_do_not_define_is_an_external_symbol_once() {
    let mut project = project();
    // Everything but two modules, each a definition of its own, whose functions others call.
    let files: Vec<FileId> = project
        .files()
        .into_iter()
        .filter(|file| {
            let path = project.vfs.file_path(*file).to_string().replace('\\', "/");
            !path.ends_with("src/common.rs") && !path.ends_with("src/m001.rs")
        })
        .collect();
    let mut seen = Vec::new();
    for size in [1, PART] {
        let parts: Vec<Part> = files
            .chunks(size)
            .map(|files| Part {
                view: View::Any,
                files: files.to_vec(),
                again: false,
                calls: Calls::default(),
            })
            .collect();
        let (index, _) = index(
            &mut project.host,
            &project.vfs,
            &project.root,
            &parts,
            2,
            Options {
                metadata: Metadata::default(),
                split: &SplitScope::default(),
            },
            &mut |_| (),
        );
        seen.push(index.external_symbols);
    }
    // In the order of their names, however the files were cut.
    assert_eq!(seen[0], seen[1]);
    let externals: Vec<(&str, &str)> = seen[0]
        .iter()
        .map(|symbol| (symbol.symbol.as_str(), symbol.display_name.as_str()))
        .collect();
    assert_eq!(
        externals,
        [
            ("rust-analyzer cargo probe 0.1.0 lib/common/", "common"),
            (
                "rust-analyzer cargo probe 0.1.0 lib/common/shared().",
                "shared"
            ),
            ("rust-analyzer cargo probe 0.1.0 lib/m001/", "m001"),
            ("rust-analyzer cargo probe 0.1.0 lib/m001/f001().", "f001"),
        ]
    );
}

#[test]
fn a_file_outside_the_root_gives_no_document_and_no_external_symbol() {
    let mut project = project();
    let (index, _) = project.index(PART, 2);
    assert_eq!(index.external_symbols, []);
    assert!(
        index
            .documents
            .iter()
            .all(|document| document.relative_path.starts_with("src/"))
    );
    // The reference to the dependency's function stays where it is written.
    assert!(
        document(&index, "src/m000.rs")
            .occurrences
            .iter()
            .any(|occurrence| occurrence.symbol == "rust-analyzer cargo dep 0.3.0 lib/outside().")
    );
}

#[test]
fn the_bytes_do_not_depend_on_the_part_size_or_the_workers() {
    let mut project = project();
    let bytes = |index: &Index| index.write_to_bytes().expect("encodable");
    let (reference, _) = project.index(MODULES + 2, 1);
    let reference = bytes(&reference);
    for (size, workers) in [(1, 1), (2, 2), (PART, 4), (1, 4), (7, 3)] {
        let (index, _) = project.index(size, workers);
        assert!(
            bytes(&index) == reference,
            "parts of {size} with {workers} workers give another index"
        );
    }
}

#[test]
fn batches_stay_within_their_bounds_and_leave_nothing_behind() {
    let mut project = project();
    let (_, batches) = project.index(1, 2);
    assert!(batches.len() > 3, "{batches:?}");
    assert!(
        batches.iter().any(|batch| batch.workers == 2),
        "{batches:?}"
    );
    for batch in &batches {
        assert!((1..=2).contains(&batch.workers), "{batch:?}");
        assert!((1..=2).contains(&batch.in_flight), "{batch:?}");
        assert_eq!(batch.alive, 0, "{batch:?}");
    }

    // A batch is as many parts as hold 25 files for each worker, and no more.
    let (last, full) = batches.split_last().expect("batches");
    assert!(
        full.iter().all(|batch| batch.files == PART * 2),
        "{batches:?}"
    );
    let all = project.files().len();
    assert_eq!(last.files, all % (PART * 2));

    // Parts as large as they get.
    let (_, batches) = project.index(PART, 2);
    assert_eq!(batches.len(), all.div_ceil(PART * 2), "{batches:?}");
    for batch in &batches {
        assert!(batch.files <= PART * 2, "{batch:?}");
        assert!((1..=PART * 2).contains(&batch.in_flight), "{batch:?}");
    }

    // Parts of seven with three workers: ten parts fit seventy-five files, eleven do not.
    let (_, batches) = project.index(7, 3);
    assert!(
        batches[..batches.len() - 1]
            .iter()
            .all(|batch| batch.files == 70),
        "{batches:?}"
    );

    // More workers than the cap are not started.
    let (_, batches) = project.index(1, 64);
    assert!(
        batches.iter().all(|batch| batch.workers <= WORKERS),
        "{batches:?}"
    );
}

/// The analyser lists the modules of a crate in an order that differs between runs.
#[test]
fn files_are_cut_into_parts_of_twenty_five_in_path_order() {
    let project = project();
    let mut files = project.files();
    let cut = parts(&View::Any, &project.vfs, &files);
    assert_eq!(cut.len(), files.len().div_ceil(PART));
    assert!(
        cut.iter()
            .all(|part| matches!(part.view, View::Any) && part.files.len() <= PART)
    );
    let joined: Vec<FileId> = cut.into_iter().flat_map(|part| part.files).collect();
    files.sort_by_key(|file| project.vfs.file_path(*file));
    assert_eq!(joined, files);
}

#[test]
fn a_crates_view_of_its_files_carries_the_units_label() {
    let mut project = project();
    let files = project.files();
    let krate = {
        let db = project.host.raw_database();
        ra_ap_hir::attach_db(db, || {
            ra_ap_hir::Crate::all(db)
                .into_iter()
                .find(|krate| {
                    krate
                        .display_name(db)
                        .is_some_and(|name| name.to_string() == "probe")
                })
                .expect("the package's crate")
        })
    };
    // The same files twice, as two units of one crate would give them.
    let mut cut = parts(
        &View::Unit(krate, "unit-3".to_owned()),
        &project.vfs,
        &files,
    );
    cut.extend(parts(
        &View::Unit(krate, "unit-10".to_owned()),
        &project.vfs,
        &files,
    ));
    let (index, _) = index(
        &mut project.host,
        &project.vfs,
        &project.root,
        &cut,
        2,
        Options {
            metadata: Metadata::default(),
            split: &SplitScope::default(),
        },
        &mut |_| (),
    );
    let paths: Vec<&str> = index
        .documents
        .iter()
        .map(|document| document.relative_path.as_str())
        .collect();
    assert_eq!(paths.len(), (MODULES + 2) * 2);
    assert!(paths.contains(&"unit-3/src/m000.rs") && paths.contains(&"unit-10/src/m000.rs"));
    assert!(
        paths
            .iter()
            .all(|path| path.starts_with("unit-3/src/") || path.starts_with("unit-10/src/"))
    );
}

#[test]
#[should_panic(expected = "a file is indexed once")]
fn a_file_given_twice_outside_a_crates_view_is_refused() {
    let mut project = project();
    let files = project.files();
    let mut cut = parts(&View::Any, &project.vfs, &files);
    cut.extend(parts(&View::Any, &project.vfs, &files));
    index(
        &mut project.host,
        &project.vfs,
        &project.root,
        &cut,
        1,
        Options {
            metadata: Metadata::default(),
            split: &SplitScope::default(),
        },
        &mut |_| (),
    );
}
