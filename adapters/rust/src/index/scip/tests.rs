use super::*;
use protobuf::Message as _;
use ra_ap_load_cargo::{LoadCargoConfig, ProcMacroServerChoice, load_workspace_at};
use ra_ap_project_model::CargoConfig;
use ra_ap_vfs::AbsPathBuf;
use std::fmt::Write as _;
use std::fs;

/// How many modules the project has: enough for more than three batches of two workers.
const MODULES: usize = 170;

/// A package `probe` on disk, loaded without a sysroot: `MODULES` modules of one function each,
/// every function calling the next module's and a function of `dep`, a path dependency that
/// lies outside the package, so that many parts refer to one symbol that none defines.
/// A documented function; a type with two inherent impls, which share a symbol; and two
/// functions that each hold a type of one name, which rust-analyzer gives one symbol.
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
}
pub fn other() {
    struct Nested;
    let _ = Nested;
}
";

struct Project {
    host: AnalysisHost,
    vfs: Vfs,
    root: AbsPathBuf,
    _dir: tempfile::TempDir,
    /// Released last, once the database above is gone.
    _alone: std::sync::MutexGuard<'static, ()>,
}

/// Two databases indexed at the same time in one process end in a segmentation fault, so the
/// tests, which libtest runs on threads of one process, take turns.
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn project() -> Project {
    let alone = ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = tempfile::tempdir().expect("a directory");
    let top = dir.path().canonicalize().expect("resolvable");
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
    fs::write(path.join("src/common.rs"), COMMON).expect("write");
    for n in 0..MODULES {
        writeln!(lib, "pub mod m{n:03};").expect("a string takes it");
        let next = (n + 1) % MODULES;
        let module = format!(
            "pub fn f{n:03}() {{\n    let local = 1;\n    let _ = local;\n    super::m{next:03}::f{next:03}();\n    dep::outside();\n    super::common::shared();\n}}\n"
        );
        fs::write(path.join(format!("src/m{n:03}.rs")), module).expect("write");
    }
    fs::write(path.join("src/lib.rs"), lib).expect("write");
    let cargo = CargoConfig {
        sysroot: None,
        ..CargoConfig::default()
    };
    let load = LoadCargoConfig {
        load_out_dirs_from_check: false,
        with_proc_macro_server: ProcMacroServerChoice::None,
        prefill_caches: false,
        num_worker_threads: 1,
        proc_macro_processes: 1,
    };
    let (db, vfs, _) = load_workspace_at(&path, &cargo, &load, &|_| ()).expect("the project loads");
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
        let analysis = self.host.analysis();
        StaticIndex::files_to_index(
            &analysis,
            ra_ap_ide::VendoredLibrariesConfig::Included {
                workspace_root: &self.root.clone().into(),
            },
        )
    }

    /// The index with parts of `size` files and `workers` threads, and what each batch showed.
    fn index(&mut self, size: usize, workers: usize) -> (Index, Vec<Batch>) {
        let parts: Vec<Part> = self
            .files()
            .chunks(size)
            .map(|files| Part {
                unit: None,
                files: files.to_vec(),
            })
            .collect();
        let mut batches = Vec::new();
        let index = index(
            &mut self.host,
            &self.vfs,
            &self.root,
            &parts,
            workers,
            Metadata {
                project_root: "file:///the/root".into(),
                ..Metadata::default()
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

#[test]
fn the_index_holds_definitions_references_and_local_symbols() {
    let mut project = project();
    let (index, _) = project.index(PART, 1);
    assert_eq!(index.documents.len(), MODULES + 2);

    let callee = "rust-analyzer cargo probe 0.1.0 m001/f001().";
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
        "rust-analyzer cargo probe 0.1.0 m000/f000()."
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
        of("rust-analyzer cargo probe 0.1.0 common/shared().")[0].documentation,
        ["Shared by all."]
    );
    // Two inherent impls of one type: the first one's information only. Two types that share
    // a symbol: both kept.
    let impls: Vec<&str> = common
        .symbols
        .iter()
        .map(|information| information.symbol.as_str())
        .filter(|symbol| symbol.ends_with("impl#[Twice]"))
        .collect();
    assert_eq!(
        impls,
        ["rust-analyzer cargo probe 0.1.0 common/impl#[Twice]"]
    );
    assert_eq!(
        of("rust-analyzer cargo probe 0.1.0 common/Nested#").len(),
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

#[test]
fn what_the_parts_refer_to_and_do_not_define_is_an_external_symbol_once() {
    let mut project = project();
    // Everything but two modules, each a definition of its own, whose functions others call.
    let files: Vec<FileId> = project
        .files()
        .into_iter()
        .filter(|file| {
            let path = project.vfs.file_path(*file).to_string();
            !path.ends_with("src/common.rs") && !path.ends_with("src/m001.rs")
        })
        .collect();
    let mut seen = Vec::new();
    for size in [1, PART] {
        let parts: Vec<Part> = files
            .chunks(size)
            .map(|files| Part {
                unit: None,
                files: files.to_vec(),
            })
            .collect();
        let index = index(
            &mut project.host,
            &project.vfs,
            &project.root,
            &parts,
            2,
            Metadata::default(),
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
            ("rust-analyzer cargo probe 0.1.0 common/", "common"),
            ("rust-analyzer cargo probe 0.1.0 common/shared().", "shared"),
            ("rust-analyzer cargo probe 0.1.0 m001/", "m001"),
            ("rust-analyzer cargo probe 0.1.0 m001/f001().", "f001"),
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
            .any(|occurrence| occurrence.symbol == "rust-analyzer cargo dep 0.3.0 outside().")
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

#[test]
fn files_are_cut_into_parts_of_twenty_five_in_order() {
    let project = project();
    let files = project.files();
    let cut = parts(None, &files);
    assert_eq!(cut.len(), files.len().div_ceil(PART));
    assert!(
        cut.iter()
            .all(|part| part.unit.is_none() && part.files.len() <= PART)
    );
    let joined: Vec<FileId> = cut.into_iter().flat_map(|part| part.files).collect();
    assert_eq!(joined, files);
}

#[test]
fn a_crates_view_of_its_files_carries_the_units_label() {
    let mut project = project();
    let files = project.files();
    let krate = {
        let db = project.host.raw_database();
        ra_ap_hir::attach_db(db, || {
            Crate::all(db)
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
    let mut cut = parts(Some(&(krate, "unit-3".to_owned())), &files);
    cut.extend(parts(Some(&(krate, "unit-10".to_owned())), &files));
    let index = index(
        &mut project.host,
        &project.vfs,
        &project.root,
        &cut,
        2,
        Metadata::default(),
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
    let mut cut = parts(None, &files);
    cut.extend(parts(None, &files));
    index(
        &mut project.host,
        &project.vfs,
        &project.root,
        &cut,
        1,
        Metadata::default(),
        &mut |_| (),
    );
}
