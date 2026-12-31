//! The definitions that no build without tests has are marked, whoever wrote them, and those
//! beside them are not.

use super::*;

const MANIFEST: &str =
    "[package]\nname = \"user\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[features]\nmore = []\n";
const LIBRARY: &str = r#"mod first;

macro_rules! define {
    ($name:ident) => {
        pub fn $name() {}
    };
}

define!(written_in_every_build);

#[cfg(all(test, not(feature = "more")))]
fn helper() {}

#[cfg(test)]
mod tests {
    define!(written_for_tests);

    macro_rules! case {
        ($name:ident) => {
            #[test]
            fn $name() {
                super::helper();
            }
        };
    }

    case!(written_test);
}
"#;
/// The file's first definition begins where the file's own module does.
const FIRST: &str = "#[cfg(test)]\npub fn gated() {}\n\npub fn open() {}\n";

#[test]
fn what_a_macro_writes_in_a_test_module_is_test_code() {
    let case = project(&[
        ("Cargo.toml", MANIFEST),
        ("src/lib.rs", LIBRARY),
        ("src/first.rs", FIRST),
    ]);
    let entities = table(&snapshot(&case), "entities.jsonl");
    let marked = |is_marked: bool| -> BTreeSet<&str> {
        let written = entities.iter().filter(|row| row.get("def").is_some());
        written
            .filter(|row| row.get("test").is_some() == is_marked)
            .map(|row| row["name"].as_str().expect("a name"))
            .collect()
    };
    assert_eq!(
        marked(true),
        BTreeSet::from([
            "case",
            "gated",
            "helper",
            "tests",
            "written_for_tests",
            "written_test"
        ])
    );
    assert_eq!(
        marked(false),
        BTreeSet::from(["define", "first", "lib", "open", "written_in_every_build"])
    );
}
