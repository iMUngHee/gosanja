use super::*;
use std::io::{BufRead, BufReader};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[test]
#[ignore = "runs real builds; run by scripts/check-live.sh"]
fn the_real_indexer_gives_the_golden_snapshot_on_a_relocated_read_only_copy() {
    let temp = scratch();
    let root = temp.path().join("rust-flow");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/rust-flow");
    copy(&fixture, &root);
    read_only(&root, true);
    let before = listing(&root);
    let snap = snapshot_with_options(&root, temp.path(), &["--without-sources"]);
    let after = listing(&root);
    read_only(&root, false);
    assert_eq!(difference(&before, &after), Vec::<PathBuf>::new());
    let golden = fixture.join("expected");
    for entry in fs::read_dir(&golden).expect("the golden") {
        let name = entry.expect("an entry").file_name();
        assert_eq!(
            fs::read(snap.join(&name)).expect("written"),
            fs::read(golden.join(&name)).expect("checked in"),
            "{}",
            name.to_string_lossy()
        );
    }
    assert_eq!(
        fs::read_dir(&snap).expect("a snapshot").count(),
        fs::read_dir(&golden).expect("the golden").count()
    );
}

/// The sources of the fixture, without its index and its golden.
fn copy(fixture: &Path, root: &Path) {
    for path in walk(fixture) {
        let relative = path.strip_prefix(fixture).expect("inside");
        let first = relative
            .components()
            .next()
            .map(|c| c.as_os_str().to_owned());
        if first
            .as_deref()
            .is_some_and(|f| f == "expected" || f == "index.scip")
        {
            continue;
        }
        let to = root.join(relative);
        if path.is_dir() {
            fs::create_dir_all(&to).expect("mkdir");
        } else {
            fs::copy(&path, &to).expect("copy");
        }
    }
}

#[test]
#[ignore = "runs real builds; run by scripts/check-live.sh"]
fn a_build_script_that_writes_into_its_source_is_the_only_change() {
    let temp = scratch();
    let root = temp.path().join("ws");
    write(
        &root,
        &[
            (
                "Cargo.toml",
                "[workspace]\n\n[package]\nname = \"scripted\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
            ),
            (
                "build.rs",
                "fn main() {\n    std::fs::write(\"src/from_build.txt\", \"written by build.rs\\n\").unwrap();\n}\n",
            ),
            ("src/lib.rs", "pub fn f() {}\n"),
        ],
    );
    lock(&root);
    let before = listing(&root);
    let (result, _out) = adapter(&root, &[]);
    assert_eq!(base(&result)["status"], "ok", "{result}");
    assert_eq!(
        difference(&before, &listing(&root)),
        [PathBuf::from("src/from_build.txt")]
    );
}

/// Build directories configured beneath the workspace root.
const BUILD_DIRS: &str = "[build]\ntarget-dir = \"inner-target\"\nbuild-dir = \"inner-build\"\n";

#[test]
#[ignore = "runs real builds; run by scripts/check-live.sh"]
fn build_directories_configured_in_the_tree_stay_out_of_it() {
    let temp = scratch();
    let root = temp.path().join("ws");
    plain_workspace(&root, Some(BUILD_DIRS));
    let before = listing(&root);
    let (result, _out) = adapter(&root, &[]);
    assert_eq!(base(&result)["status"], "ok", "{result}");
    assert_eq!(difference(&before, &listing(&root)), Vec::<PathBuf>::new());
}

/// `inotifywait` watching `root` recursively; the events it reported when stopped.
struct Watch(Child, Arc<Mutex<Vec<String>>>);

impl Watch {
    fn start(root: &Path) -> Self {
        Self::start_for(root, "create,modify,delete,move")
    }

    fn start_for(root: &Path, events: &str) -> Self {
        let mut child = Command::new("inotifywait")
            .args(["-m", "-r", "-e", events, "--format", "%w%f %e"])
            .arg(root)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("inotifywait runs; scripts/check-live.sh requires it");
        // Wait until the watches are in place.
        let mut stderr = BufReader::new(child.stderr.take().expect("stderr"));
        let mut line = String::new();
        while stderr.read_line(&mut line).expect("readable") > 0
            && !line.contains("Watches established")
        {
            line.clear();
        }
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        let stdout = child.stdout.take().expect("stdout");
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                sink.lock().expect("unpoisoned").push(line);
            }
        });
        Self(child, events)
    }

    fn stop(mut self) -> Vec<String> {
        std::thread::sleep(Duration::from_millis(500));
        self.0.kill().expect("stopped");
        self.0.wait().expect("reaped");
        std::thread::sleep(Duration::from_millis(100));
        self.1.lock().expect("unpoisoned").clone()
    }
}

#[test]
#[ignore = "runs real builds; run by scripts/check-live.sh"]
fn destinations_in_the_callers_environment_stay_out_of_the_tree() {
    let temp = scratch();
    let root = temp.path().join("ws");
    // The same workspace as with the configured build directories.
    plain_workspace(&root, Some(BUILD_DIRS));
    // A control: the watch sees a file created and removed in the tree.
    let watch = Watch::start(&root);
    fs::write(root.join("src/control.txt"), "x").expect("write");
    fs::remove_file(root.join("src/control.txt")).expect("rm");
    let control = watch.stop();
    assert!(
        control.iter().any(|e| e.ends_with("control.txt CREATE")),
        "{control:?}"
    );
    assert!(
        control.iter().any(|e| e.ends_with("control.txt DELETE")),
        "{control:?}"
    );

    let before = listing(&root);
    let watch = Watch::start(&root);
    let inside = |name: &str| root.join(name).into_os_string();
    let (log_file, tmp_dir, target_dir) = (inside("ra.log"), inside("tmp"), inside("target"));
    let (result, _out) = adapter(
        &root,
        &[
            ("RA_LOG_FILE", log_file.as_os_str()),
            ("RA_LOG", OsStr::new("info")),
            ("TMPDIR", tmp_dir.as_os_str()),
            ("CARGO_TARGET_DIR", target_dir.as_os_str()),
        ],
    );
    let events = watch.stop();
    assert_eq!(base(&result)["status"], "ok", "{result}");
    assert_eq!(events, Vec::<String>::new());
    assert_eq!(difference(&before, &listing(&root)), Vec::<PathBuf>::new());
}

#[test]
#[ignore = "needs inotifywait; run by scripts/check-live.sh"]
fn omitted_syntax_does_not_open_its_indexed_source() {
    use protobuf::Message;
    use scip::types::{Document, Index};
    for (request, reads_syntax) in [
        ("base,calls", false),
        ("base", false),
        ("base,syntax", true),
    ] {
        let c = support::Case::new();
        let file = c.root.join("probed.rs");
        fs::write(&file, "fn probed() {}\n").unwrap();
        let index_path = c.root.join("index.scip");
        let mut index = Index::parse_from_bytes(&fs::read(&index_path).unwrap()).unwrap();
        let mut document = Document::new();
        document.relative_path = "probed.rs".into();
        index.documents.push(document);
        fs::write(index_path, index.write_to_bytes().unwrap()).unwrap();
        let watch = Watch::start_for(&c.root, "open");
        let result = c.run(c.index().args(["--layers", request]));
        let events = watch.stop();
        assert_eq!(result["layers"]["base"]["status"], "ok", "{result}");
        assert_eq!(
            result["layers"].get("syntax").is_some(),
            reads_syntax,
            "{result}"
        );
        if request.contains("calls") {
            assert_eq!(result["layers"]["calls"]["status"], "ok", "{result}");
        }
        assert_eq!(
            events
                .iter()
                .filter(|event| event.ends_with("/probed.rs OPEN"))
                .count(),
            usize::from(reads_syntax),
            "{events:?}"
        );
    }
}
