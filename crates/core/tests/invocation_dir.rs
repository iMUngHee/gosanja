//! A process-local working directory change must not change the described adapter.
mod support;
use gosanja_core::{
    adapter::{self, Invocation, RunOptions},
    sidecar::index_scope,
    write::FsSource,
};
use gosanja_schema::contract::LayerRequest;
use std::{env, fs};

#[test]
fn described_adapter_can_index_two_roots_without_changing_its_invocation() {
    let temp = tempfile::tempdir().unwrap();
    let first = temp.path().join("first");
    let other = temp.path().join("other");
    let fake = support::fixture("fake-adapter/adapter.sh");
    for dir in [&first, &other] {
        fs::create_dir(dir).unwrap();
        fs::write(dir.join("record"), "").unwrap();
        fs::write(
            dir.join("adapter.sh"),
            "echo \"$3\" >> record\nGOSANJA_FAKE_MODE=good exec \"$@\"\n",
        )
        .unwrap();
    }
    let source = support::fixture("rust-basic/src/lib.rs");
    let bytes = fs::read(source).unwrap();
    for dir in [&first, &other] {
        fs::create_dir(dir.join("src")).unwrap();
    }
    fs::write(first.join("src/lib.rs"), &bytes).unwrap();
    let mut changed = bytes.clone();
    changed.extend(b"\n// second root\n");
    fs::write(other.join("src/lib.rs"), changed).unwrap();

    let initial = env::current_dir().unwrap();
    env::set_current_dir(&first).unwrap();
    let invocation = Invocation::new(
        support::shell(),
        vec!["adapter.sh".into(), support::shell().into(), fake.into()],
    )
    .unwrap();
    let described = adapter::describe(invocation.clone()).unwrap();
    assert_eq!(described.invocation(), &invocation);
    env::set_current_dir(&other).unwrap();
    let options = RunOptions::new(LayerRequest::ALL);
    let sources = FsSource::new(&first).unwrap();
    let refused = index_scope(&described, &sources, &first, &options, "example").unwrap_err();
    let results = [&first, &other].map(|root| {
        let sources = FsSource::new(root).unwrap();
        index_scope(&described, &sources, temp.path(), &options, "example")
    });
    env::set_current_dir(initial).unwrap();
    let message = "adapter output would be inside source tree";
    assert_eq!(refused.to_string(), message);
    assert_eq!(
        std::error::Error::source(&refused).unwrap().to_string(),
        message
    );

    let [left, right] = results.map(Result::unwrap);
    let [left, right] = [&left, &right].map(|snapshot| {
        snapshot
            .files
            .iter()
            .find(|file| file.path == "src/lib.rs")
            .unwrap()
    });
    assert_eq!(left.bytes, bytes.len() as u64);
    assert_eq!(
        right.bytes,
        bytes.len() as u64 + b"\n// second root\n".len() as u64
    );
    assert_ne!(left.sha256, right.sha256);
    assert_eq!(
        fs::read_to_string(first.join("record")).unwrap(),
        "describe\nindex\nindex\n"
    );
    assert_eq!(fs::read_to_string(other.join("record")).unwrap(), "");
}
