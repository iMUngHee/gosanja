use crate::fixture::{check, check_with_root, golden, with};

#[test]
fn the_golden_is_valid_with_and_without_its_sources() {
    assert_eq!(check(&golden()), []);
    assert_eq!(check_with_root(&golden()), []);
}

// Sources.

#[test]
fn each_recorded_property_of_a_file_is_compared_with_the_source() {
    let views =
        r#""path":"src/views.rs","language":"rust","bytes":630,"lines":33,"sha256":"d6a8125b"#;
    for wrong in [
        r#""path":"src/views.rs","language":"rust","bytes":631,"lines":33,"sha256":"d6a8125b"#,
        r#""path":"src/views.rs","language":"rust","bytes":630,"lines":34,"sha256":"d6a8125b"#,
        r#""path":"src/views.rs","language":"rust","bytes":630,"lines":33,"sha256":"e6a8125b"#,
    ] {
        let files = with(golden(), "files.jsonl", |t| t.replace(views, wrong));
        assert_eq!(
            check_with_root(&files),
            [("files.jsonl", "source-mismatch")],
            "{wrong}"
        );
    }
    let upper = with(golden(), "files.jsonl", |t| {
        t.replace(
            "d6a8125b599ff2ac0dfbfaa4297a9e23",
            "D6A8125B599FF2AC0DFBFAA4297A9E23",
        )
    });
    assert_eq!(check_with_root(&upper), []);
}

// Positions.

#[test]
fn a_position_must_lie_in_its_file() {
    let site = r#"["src/views.rs",4,8,4,13]"#;
    let at = |range: &str| {
        with(golden(), "relations.jsonl", |t| {
            t.replace(site, &format!(r#"["src/views.rs",{range}]"#))
        })
    };
    // views.rs has 33 lines, so line 33 exists only as the position after the last newline.
    assert_eq!(check(&at("32,0,33,0")), []);
    for outside in [
        "33,1,33,1",
        "34,0,34,0",
        "4,13,4,8",
        "4,8,40,0",
        "40,0,40,1",
    ] {
        assert_eq!(
            check(&at(outside)),
            [("relations.jsonl", "position-outside-file")],
            "{outside}"
        );
    }
    let inside_a_character = at("15,6,15,7");
    assert_eq!(check(&inside_a_character), []);
    assert_eq!(
        check_with_root(&inside_a_character),
        [("relations.jsonl", "position-outside-file")]
    );
}
