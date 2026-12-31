use gosanja_adapter_rust::build::dep_info;
use gosanja_adapter_rust::target::normalize_kind;

#[test]
fn build_targets_normalize_cargo_kinds() {
    assert_eq!(normalize_kind(&["lib", "cdylib"]), Some("lib"));
    assert_eq!(normalize_kind(&["custom-build"]), Some("build"));
    assert_eq!(normalize_kind(&["example"]), Some("example"));
    assert_eq!(normalize_kind(&["lib", "bin"]), None);
    assert_eq!(normalize_kind(&["future"]), None);
    assert_eq!(normalize_kind(&[]), None);
}

#[test]
fn build_units_depfile_consistency() {
    let outputs = ["/work/demo.d".into(), "/work/libdemo.rmeta".into()];
    let valid = "/work/demo.d: src/lib.rs src/with\\ space.rs\n\n/work/libdemo.rmeta: src/lib.rs src/with\\ space.rs\n\nsrc/lib.rs:\nsrc/with\\ space.rs:\n# env-dep:FOO=bar\n";
    assert_eq!(
        dep_info(valid, &outputs),
        Some(vec!["src/lib.rs".into(), "src/with space.rs".into()])
    );
    for invalid in [
        valid.replace("src/lib.rs:\n", "src/lib.rs:\nsrc/lib.rs:\n"),
        valid.replace("src/lib.rs:\n", "src/lib.rs:\nother.rs:\n"),
        valid.replace("src/lib.rs src/", "src/lib.rs src/lib.rs src/"),
        valid.replace("src/lib.rs", "src/evil:\nlib.rs"),
        valid.replace("# env-dep", "unexpected\n# env-dep"),
        valid
            .replace("src/lib.rs src/", "src/lib.rs src/lib.rs src/")
            .replace("src/lib.rs:\n", "src/lib.rs:\nsrc/lib.rs:\n"),
        valid.replacen("src/lib.rs src/", "src/other.rs src/", 1),
    ] {
        assert_eq!(dep_info(&invalid, &outputs), None, "{invalid}");
    }
}

/// The first line of each part that only a build with tests has.
fn gated(code: &str) -> Vec<u32> {
    let ranges = gosanja_adapter_rust::syntax::cfg_test_ranges(code);
    ranges.iter().map(|range| range.start().0).collect()
}

#[test]
fn test_marks_cfg_gates_in_the_file() {
    let code = r"#[cfg(not(not(test)))] fn double_negative() {}
#[cfg(test)] mod child { pub fn inherited() {} }
#[cfg(any(all(), test))] fn production_too() {}
#[cfg(any())] fn never_built() {}
#[cfg(test)] #[test] fn gate_and_attribute() {}
#[cfg(any(test, not(test)))] fn always_built() {}
#[cfg(all(test, not(test)))] fn contradiction() {}
#[cfg(all(all(), test))] fn all_with_true() {}
#[cfg(all(any(), test))] fn all_with_false() {}
mod part {
#[cfg(test)] fn gated() {}
fn built() {}
}
struct Host { built: u8,
#[cfg(test)] gated: u8 }
#[cfg(test)] thread_local!(static STATE: u8 = 0);";
    assert_eq!(gated(code), [0, 1, 4, 7, 10, 14, 15]);
}

#[test]
fn test_marks_whatever_cannot_be_built_without_tests() {
    let marked = r#"#[cfg(all(test, unix))] fn a() {}
#[cfg(all(feature = "x", test))] mod b {}
#[cfg(test)] #[cfg(target_has_atomic = "8")] fn c() {}
#[cfg(any(all(test, unix), all(windows, test)))] fn d() {}
#[cfg(not(any(not(test), unix)))] fn e() {}
#[cfg(test)] #[cfg_attr(docsrs, cfg(unix))] fn f() {}
#[cfg(test)] #[retype] mod g {}
#[cfg(any(test, all(test, unix)))] fn h() {}"#;
    assert_eq!(gated(marked), [0, 1, 2, 3, 4, 5, 6, 7]);
    let open = r#"#[cfg(any(test, unix))] fn a() {}
#[cfg(not(all(test, unix)))] fn b() {}
#[cfg(all(not(test), unix))] fn c() {}
#[cfg(unix)] mod d { fn inside() {} }
#[cfg(any(test, feature = "x"))] mod e { #[cfg(unix)] fn inside() {} }
#[cfg(all(any(test, unix), any(test, not(unix))))] fn f() {}
#[retype] mod g { #[cfg(all(test, unix))] fn inside() {} }"#;
    assert_eq!(gated(open), [0; 0]);
}

#[test]
fn test_marks_none_for_open_predicates() {
    let code = r"#[cfg(other(test))] fn unknown() {}
#[cfg(not())] fn missing_operand() {}
#[cfg(not(test, not(test)))] fn extra_operand() {}
#[cfg_attr(test, cfg(test))] fn nested() {}
#[test] fn bare() {}";
    assert_eq!(gated(code), [0; 0]);
}

#[test]
fn test_marks_enclosing_rewriting_attribute() {
    let code = r"#[cfg(test)] mod outer { #[tokio::test] fn kept() {} }
#[retype(u8)] impl Host<u16> { #[cfg(test)] fn hidden() {} }
#[cfg_attr(test, allow(dead_code))] impl Host<u16> { #[cfg(any(test))] fn kept() {} }";
    assert_eq!(gated(code), [0, 2]);
}

#[test]
fn test_marks_follow_a_gate_inside_its_item() {
    let code = r"mod open {
mod gated { #![cfg(test)] fn inside() {} }
fn beside() {}
}
impl Host { #![cfg(all(test, unix))] fn inside() {} }";
    assert_eq!(gated(code), [1, 4]);
    let file = "//! A file of tests.\n#![cfg(test)]\nfn first() {}\nfn last() {}\n";
    let ranges = gosanja_adapter_rust::syntax::cfg_test_ranges(file);
    assert_eq!(ranges.len(), 1);
    assert_eq!((ranges[0].start(), ranges[0].end()), ((0, 0), (3, 12)));
}
