use super::*;
use crate::index::scip::tests::{INCLUDE, PROBE, package};

#[test]
fn an_included_file_that_is_not_indexed_is_named_when_it_can_refer_to_something() {
    let project = package(&[
        ("Cargo.toml", PROBE),
        (
            "src/lib.rs",
            &format!(
                "{INCLUDE}#[rustc_builtin_macro]\nmacro_rules! include_str {{ ($file:expr) => {{}}; }}
fn used() -> u8 {{ 1 }}
fn body() {{ let _ = include/**/!(\"expression.rs\"); let _ = include!(\"table.rs\"); }}
const TEXT: &str = include_str!(\"text.rs\");
macro_rules! take {{ () => {{ include!(\"by_macro.rs\"); }}; }}
take!();
include!(\"items.rs\");
"
            ),
        ),
        ("src/expression.rs", "used()"),
        ("src/table.rs", "[1, 2, \"three\"]"),
        ("src/text.rs", "pub fn text() {}"),
        ("src/by_macro.rs", "fn written() {}\n"),
        ("src/items.rs", "fn item() {}\n"),
        ("src/unused.rs", "fn nowhere() {}\n"),
    ]);
    let files = Files::of(&project.host, &project.vfs, &project.root);
    assert_eq!(files.modules.len(), 1);
    assert_eq!(files.others.len(), 1);
    assert_eq!(files.others[0].files.len(), 1);
    assert_eq!(
        files.unread.into_iter().collect::<Vec<_>>(),
        ["src/by_macro.rs", "src/expression.rs"]
    );
}

#[test]
fn an_include_is_found_wherever_the_compiler_expands_one() {
    let root = format!(
        "{INCLUDE}#[rustc_builtin_macro]
macro_rules! concat {{ ($($e:expr),*) => {{}}; }}
macro_rules! pass {{ ($($t:tt)*) => {{ $($t)* }}; }}
macro_rules! take {{ ($file:literal) => {{ include!($file) }}; }}
struct S;
fn argument() -> u8 {{ pass!(include!(\"argument.rs\")) }}
fn written() -> u8 {{ take!(\"written.rs\") }}
fn length(_: [u8; include!(\"length.rs\")]) {{}}
struct Field([u8; include!(\"field.rs\")]);
enum Kind {{ One = include!(\"variant.rs\") }}
impl S {{ include!(\"methods.rs\"); }}
trait T {{ include!(\"provided.rs\"); }}
fn block() {{ mod inner {{ include!(\"in_block.rs\"); fn deep() {{ include!(\"deep.rs\"); }} }} }}
const _: u8 = include!(\"unnamed.rs\");
mod again {{ include!(\"twice.rs\"); }}
mod by_macro {{ take!(\"twice.rs\"); }}
mod outer {{ take!(\"outer.rs\"); }}
"
    );
    let value = "crate::block()";
    let project = package(&[
        ("Cargo.toml", PROBE),
        ("src/lib.rs", &root),
        ("src/argument.rs", value),
        ("src/written.rs", value),
        ("src/length.rs", value),
        ("src/field.rs", value),
        ("src/variant.rs", value),
        ("src/methods.rs", "fn method() {}"),
        ("src/provided.rs", "fn provided() {}"),
        ("src/in_block.rs", "fn in_block() {}"),
        ("src/deep.rs", "fn deepest() {}"),
        ("src/unnamed.rs", value),
        ("src/twice.rs", "fn twice() {}"),
        ("src/outer.rs", "include!(\"nested.rs\");"),
        ("src/nested.rs", "fn nested() {}"),
    ]);
    let files = Files::of(&project.host, &project.vfs, &project.root);
    assert_eq!(
        files.unread.into_iter().collect::<Vec<_>>(),
        [
            "src/argument.rs",
            "src/deep.rs",
            "src/field.rs",
            "src/in_block.rs",
            "src/length.rs",
            "src/methods.rs",
            "src/nested.rs",
            "src/outer.rs",
            "src/provided.rs",
            "src/twice.rs",
            "src/unnamed.rs",
            "src/variant.rs",
            "src/written.rs",
        ]
    );
    // One call takes in `twice.rs` as what a module holds.
    assert_eq!(files.others.len(), 1);
    assert_eq!(files.others[0].files.len(), 1);
}

#[test]
fn an_included_file_that_the_analyser_does_not_load_is_named() {
    let project = package(&[
        ("Cargo.toml", PROBE),
        (
            "src/lib.rs",
            &format!(
                "{INCLUDE}mod low;
include!(\"items.in\");
fn body() {{ let _ = include!(r\"in/value.inc\"); let _ = include!(\"table.in\"); }}
include!(\"../../dep/Cargo.lock\");
include!(\"nowhere.rs\");
"
            ),
        ),
        ("src/low.rs", "include!(\"../common/shared.rs\");\n"),
        ("src/items.in", "fn item() {}\n"),
        ("src/in/value.inc", "crate::body()\n"),
        ("src/table.in", "[1, 2]\n"),
        ("common/shared.rs", "fn shared() {}\n"),
    ]);
    let files = Files::of(&project.host, &project.vfs, &project.root);
    assert_eq!(
        files.unread.into_iter().collect::<Vec<_>>(),
        ["src/in/value.inc", "src/items.in"]
    );
}
