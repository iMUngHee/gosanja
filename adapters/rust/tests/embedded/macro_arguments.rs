//! What the outline holds of a macro's arguments, as the analyser resolves the macro's name.

use super::*;

const SOURCE: &str = r#"use std::fmt::Write as _;
use std::vec as list;

macro_rules! own { ($($t:tt)*) => { 0 }; }
fn f() -> u32 { 1 }
fn g(x: u32) -> u32 { x }
fn yes() -> bool { true }

pub fn texts(out: &mut String, n: u32) {
    let _ = format!("{} {n}", g(f()), n = f());
    println!("{}", if yes() { f() } else { g(2) });
    eprint!("{0}{1}", f() == 1, n == f());
    let _ = write!(out, "{}", f());
    let _ = writeln!(out);
    let _ = std::format!(concat!("{}", "!"), format!("{}", f()));
}

pub fn checks() {
    assert!(yes() && f() > 0, "{}", g(1));
    assert_eq!(f(), g(1), "{type}", type = f());
    debug_assert_ne!(f(), 2,);
    if f() > 9 { unreachable!("{}", f()) }
    if f() > 8 { todo!() }
    if f() > 7 { panic!("{}", f()) }
}

pub fn lists() {
    let _: Vec<u32> = vec![];
    let _ = vec![f(), g(1),];
    let _ = vec![f(); g(3) as usize];
    let _ = list!{f()};
}

pub fn patterns() -> bool {
    matches!(f(), 1 | 2 if yes()) || matches!(Some(f()), | Some(3),)
}

pub fn closures() {
    let twice = |x: u32| x * 2;
    let _ = format!("{:?}", [1, 2].map(|x| twice(x)));
}

pub fn swapped() {
    let _ = vec![{
        let kept = |x: u32| x;
        let mut other: fn(u32) -> u32 = |x| x + 1;
        other = g;
        kept(1) + other(1)
    }];
}

pub fn unread() {
    let _ = own!(f());
    dbg!(f());
    {
        macro_rules! format { ($($t:tt)*) => { 0 }; }
        let _ = format!("{}", f());
    }
}
"#;

/// A node as `kind detail`, a call as its callee and a macro as its name, with the children in
/// brackets.
fn drawn(node: &Value, lines: &[&str]) -> String {
    let kind = node["k"].as_str().expect("a kind");
    let text = match (node["callee"].as_array(), node["detail"].as_str()) {
        (Some(callee), _) => {
            let at =
                |i: usize| usize::try_from(callee[i].as_u64().expect("a number")).expect("small");
            lines[at(0)][at(1)..at(3)].to_owned()
        }
        (None, Some(detail)) if kind == "opaque" => detail.to_owned(),
        (None, Some(detail)) => format!("{kind} {detail}"),
        (None, None) => kind.to_owned(),
    };
    let Some(children) = node["children"].as_array() else {
        return text;
    };
    let children: Vec<_> = children.iter().map(|child| drawn(child, lines)).collect();
    format!("{text}[{}]", children.join(", "))
}

fn outline<'a>(rows: &'a [Value], function: &str) -> &'a [Value] {
    let end = format!("lib/{function}().");
    let row = rows
        .iter()
        .find(|row| row["key"].as_str().is_some_and(|key| key.ends_with(&end)))
        .expect("a syntax row");
    row["outline"].as_array().expect("an outline")
}

#[test]
fn the_written_arguments_of_a_standard_macro_are_outlined_under_it() {
    let case = project(&[
        (
            "Cargo.toml",
            "[package]\nname = \"macro-arguments\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        ),
        ("src/lib.rs", SOURCE),
    ]);
    let snapshot = snapshot(&case);
    let lines: Vec<_> = SOURCE.lines().collect();
    let rows = table(&snapshot, "syntax.jsonl");
    let of = |name: &str| -> Vec<String> {
        let nodes = outline(&rows, name).iter();
        nodes.map(|node| drawn(node, &lines)).collect()
    };

    assert_eq!(
        of("texts"),
        [
            "format![g[f], f]",
            "println![branch if[yes, f, arm else[g]]]",
            "eprint![f, f]",
            "write![f]",
            "writeln!",
            "std::format![concat!, format![f]]",
        ]
    );
    assert_eq!(
        of("checks"),
        [
            "assert![branch &&[yes, arm[f]], g]",
            "assert_eq![f, g, f]",
            "debug_assert_ne![f]",
            "branch if[f, unreachable![f]]",
            "branch if[f, todo!]",
            "branch if[f, panic![f]]",
        ]
    );
    assert_eq!(
        of("lists"),
        ["vec!", "vec![f, g]", "vec![f, g]", "list![f]"]
    );
    assert_eq!(
        of("patterns"),
        ["branch ||[matches![f, yes], arm[matches![Some[f]]]]"]
    );
    assert_eq!(
        of("closures"),
        ["closure closure", "format![map[closure closure[twice]]]"]
    );
    // The type of `other` lets it hold another function by the time of its call.
    let argument = &outline(&rows, "swapped")[0]["children"];
    let targets: Vec<_> = argument
        .as_array()
        .expect("nodes")
        .iter()
        .filter(|node| node["k"] == "call")
        .map(|node| (drawn(node, &lines), !node["target"].is_null()))
        .collect();
    assert_eq!(
        targets,
        [("kept".to_owned(), true), ("other".to_owned(), false)]
    );
    assert_eq!(of("unread"), ["own!", "dbg!", "format!"]);
    assert_evidence(&snapshot);
}

/// An argument's call is evidence like any other, and the macro is still a gap.
fn assert_evidence(snapshot: &Path) {
    let calls = table(snapshot, "relations.jsonl");
    let calls: BTreeSet<_> = calls
        .iter()
        .filter(|row| row["rel"] == "call" && row["src"] == "adapter:rust/syntax")
        .filter(|row| {
            row["from"]
                .as_str()
                .is_some_and(|k| k.ends_with("lib/lists()."))
        })
        .map(|row| row["to"].as_str().expect("a key"))
        .collect();
    assert_eq!(
        calls,
        BTreeSet::from([
            "cargo:macro-arguments:lib/f().",
            "cargo:macro-arguments:lib/g().",
        ])
    );
    let gaps = table(snapshot, "gaps.jsonl");
    let regions = gaps
        .iter()
        .filter(|gap| gap["gap"] == "opaque-region")
        .filter(|gap| {
            gap["keys"][0]
                .as_str()
                .is_some_and(|k| k.ends_with("lib/lists()."))
        });
    assert_eq!(regions.count(), 4);
}
