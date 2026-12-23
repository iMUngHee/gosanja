//! Which outline calls name a local closure, as the analyser resolves the names.

use super::*;

const SOURCE: &str = r"macro_rules! bind {
    ($name:ident) => {
        let $name = |x: u32| x + 9;
    };
}

fn other(x: u32) -> u32 {
    x
}

pub fn linked() -> u32 {
    let direct = |x: u32| x;
    let outer = |x: u32| direct(x);
    let mut total = 0;
    let mut count = |x: u32| total += x;
    count(1);
    let typed: fn(u32) -> u32 = |x| x;
    /* é */ typed(2) + outer(3)
}

pub fn shadowed(flag: bool) -> u32 {
    let f = |x: u32| x;
    if flag {
        let f = other;
        return f(1);
    }
    let first = f(2);
    let f = |x: u32| f(x) + 1;
    first + f(3)
}

pub fn unproved(given: fn(u32) -> u32) -> u32 {
    let mut swapped: fn(u32) -> u32 = |x| x;
    let before = swapped(1);
    swapped = other;
    let late;
    late = |x: u32| x;
    let (paired, _) = (|x: u32| x, 0);
    bind!(made);
    let last = swapped(2);
    let sum = given(3)
        + late(4)
        + paired(5)
        + made(6);
    before + last + sum
}
";

/// Each call with a callee token: the token as `line:text`, and the line of its target.
fn calls(node: &Value, lines: &[&str], found: &mut Vec<(String, Option<u64>)>) {
    if node["k"] == "call"
        && let Some(callee) = node["callee"].as_array()
    {
        let at = |i: usize| usize::try_from(callee[i].as_u64().expect("a number")).expect("small");
        let name = &lines[at(0)][at(1)..at(3)];
        let target = node.get("target").map(|target| {
            let part = |i: usize| target[i].as_u64().expect("a number");
            let text = lines[usize::try_from(part(0)).expect("small")];
            let columns =
                usize::try_from(part(1)).expect("small")..usize::try_from(part(3)).expect("small");
            assert_eq!(&text[columns], name, "the target is the binding's name");
            part(0)
        });
        found.push((format!("{}:{name}", at(0)), target));
    }
    for child in node["children"].as_array().into_iter().flatten() {
        calls(child, lines, found);
    }
}

#[test]
fn a_call_links_to_the_closure_its_name_is_bound_to() {
    let case = project(&[
        (
            "Cargo.toml",
            "[package]\nname = \"local-closures\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        ),
        ("src/lib.rs", SOURCE),
    ]);
    let snapshot = snapshot(&case);
    let lines: Vec<_> = SOURCE.lines().collect();
    let line = |text: &str| {
        let mut at = lines.iter().enumerate().filter(|(_, l)| l.contains(text));
        let (line, _) = at.next().expect("a line of the source");
        assert!(at.next().is_none(), "{text} is on one line");
        line as u64
    };
    let of = |name: &str| {
        let rows = table(&snapshot, "syntax.jsonl");
        let row = rows
            .iter()
            .find(|row| {
                row["key"]
                    .as_str()
                    .is_some_and(|key| key.ends_with(&format!("lib/{name}().")))
            })
            .expect("a syntax row");
        let mut found = Vec::new();
        for node in row["outline"].as_array().expect("an outline") {
            calls(node, &lines, &mut found);
        }
        found.sort();
        found
    };
    let call = |site: &str, name: &str, target: Option<&str>| {
        (format!("{}:{name}", line(site)), target.map(line))
    };
    let sorted = |mut calls: Vec<(String, Option<u64>)>| {
        calls.sort();
        calls
    };

    assert_eq!(
        of("linked"),
        sorted(vec![
            call("let outer =", "direct", Some("let direct =")),
            call("count(1)", "count", Some("let mut count =")),
            call("typed(2)", "typed", Some("let typed:")),
            call("typed(2)", "outer", Some("let outer =")),
        ])
    );
    assert_eq!(
        of("shadowed"),
        sorted(vec![
            call("return f(1)", "f", None),
            call("let first =", "f", Some("    let f = |x: u32| x;")),
            call("f(x) + 1", "f", Some("    let f = |x: u32| x;")),
            call("first + f(3)", "f", Some("f(x) + 1")),
        ])
    );
    assert_eq!(
        of("unproved"),
        sorted(vec![
            call("let before =", "swapped", None),
            call("swapped(2)", "swapped", None),
            call("given(3)", "given", None),
            call("late(4)", "late", None),
            call("paired(5)", "paired", None),
            call("made(6)", "made", None),
        ])
    );

    // A linked call is no gap, and every other call of a local name is one.
    let open: BTreeSet<_> = table(&snapshot, "gaps.jsonl")
        .iter()
        .filter(|gap| gap["gap"] == "open-call")
        .map(|gap| gap["range"][0].as_u64().expect("a line"))
        .collect();
    assert_eq!(
        open,
        BTreeSet::from([
            line("return f(1)"),
            line("let before ="),
            line("swapped(2)"),
            line("given(3)"),
            line("late(4)"),
            line("paired(5)"),
            line("made(6)"),
        ])
    );
}
