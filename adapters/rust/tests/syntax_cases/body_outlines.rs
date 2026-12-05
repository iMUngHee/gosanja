use super::*;

// The outline.

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the hand-derived tree of the function is one literal"
)]
fn the_function_with_every_construct_has_the_literal_outline() {
    let layer = flow_layer();
    let expected = json!([
        leaf("opaque", Some("item!"), 19, 4, 12),
        node(
            "branch",
            Some("let-else"),
            20,
            4,
            43,
            None,
            vec![node(
                "arm",
                Some("else"),
                20,
                27,
                42,
                None,
                vec![leaf("exit", Some("return"), 20, 29, 40),]
            )]
        ),
        node(
            "branch",
            Some("if"),
            21,
            4,
            44,
            None,
            vec![node(
                "arm",
                Some("else"),
                21,
                21,
                44,
                None,
                vec![leaf("branch", Some("if"), 21, 21, 44),]
            )]
        ),
        node(
            "branch",
            Some("match"),
            22,
            4,
            41,
            None,
            vec![leaf("arm", None, 22, 14, 31), leaf("arm", None, 22, 32, 39),]
        ),
        node(
            "loop",
            Some("loop"),
            23,
            4,
            19,
            None,
            vec![leaf("exit", Some("break"), 23, 11, 16)]
        ),
        node(
            "loop",
            Some("while"),
            24,
            4,
            29,
            None,
            vec![leaf("exit", Some("continue"), 24, 18, 26)]
        ),
        node(
            "loop",
            Some("while"),
            25,
            4,
            46,
            None,
            vec![leaf("exit", Some("break"), 25, 38, 43)]
        ),
        leaf("loop", Some("for"), 26, 4, 19),
        leaf("exit", Some("?"), 27, 12, 16),
        named(
            node(
                "closure",
                Some("closure"),
                28,
                12,
                24,
                None,
                vec![call(28, 16, 24, Some((16, 21)), vec![])]
            ),
            [28, 8, 28, 9]
        ),
        node(
            "await",
            None,
            29,
            12,
            29,
            None,
            vec![leaf("closure", Some("async"), 29, 12, 23)]
        ),
        node(
            "await",
            None,
            30,
            12,
            34,
            None,
            vec![leaf("closure", Some("async"), 30, 12, 28)]
        ),
        // After `/*é*/`: the callee `step` starts at character 28 (byte 29).
        call(31, 18, 35, Some((28, 32)), vec![]),
        call(32, 4, 15, Some((7, 12)), vec![]),
        call(33, 4, 22, Some((4, 9)), vec![]),
        // `make()(x)`: the outer call has no callee token, the inner one has `make`.
        call(34, 4, 13, None, vec![call(34, 4, 10, Some((4, 8)), vec![])]),
        call(35, 4, 13, None, vec![]),
        leaf("opaque", Some("stringify!"), 36, 12, 25),
        leaf("opaque", Some("assert!"), 37, 4, 17),
        // Type position, then pattern position.
        leaf("opaque", Some("flow_kit::int!"), 37, 26, 42),
        node(
            "branch",
            Some("match"),
            37,
            45,
            86,
            None,
            vec![
                node(
                    "arm",
                    None,
                    37,
                    55,
                    77,
                    None,
                    vec![leaf("opaque", Some("flow_kit::one!"), 37, 55, 71)]
                ),
                leaf("arm", None, 37, 78, 84),
            ]
        ),
        call(
            38,
            4,
            14,
            Some((4, 8)),
            vec![call(38, 9, 13, Some((9, 10)), vec![])]
        ),
    ]);
    assert_eq!(outline(at(&layer.rows, APP, 16, 9)), expected);
    // The nested function and the nested macro definition have rows of their own, and the
    // call inside `nested` is in its outline, not in `flow`'s.
    assert_eq!(
        outline(at(&layer.rows, APP, 17, 7)),
        json!([call(17, 18, 26, Some((18, 23)), vec![])])
    );
    assert_eq!(at(&layer.rows, APP, 18, 17).outline, None);
}

#[test]
fn macros_in_item_position_go_to_the_innermost_outlined_owner() {
    let layer = flow_layer();
    assert_eq!(
        outline(at(&layer.rows, APP, 0, 0)),
        json!([
            leaf("opaque", Some("marker!"), 6, 0, 10),
            leaf("opaque", Some("marker!"), 10, 4, 14)
        ])
    );
    assert_eq!(
        outline(at(&layer.rows, KIT, 0, 0)),
        json!([leaf("opaque", Some("slot!"), 3, 0, 8)])
    );
    assert_eq!(
        outline(at(&layer.rows, KIT, 12, 10)),
        json!([leaf("opaque", Some("slot!"), 16, 4, 12)])
    );
    let file_module = at(&layer.rows, APP, 0, 0);
    assert_eq!(
        (
            &file_module.visibility,
            &file_module.qualifiers,
            &file_module.attributes
        ),
        (&None, &None, &None)
    );
}

#[test]
fn raw_token_syntax_is_one_verbatim_node_and_an_empty_statement_is_nothing() {
    assert_eq!(
        outline(&only_row("fn forward() { become f(); }")),
        json!([leaf("opaque", Some("verbatim"), 0, 15, 25)])
    );
    assert_eq!(
        outline(&only_row("fn forward() { ; f(); }")),
        json!([call(0, 17, 20, Some((17, 18)), vec![])])
    );
}

#[test]
fn short_circuit_operators_keep_the_parser_tree_and_arm_of_each_right_operand() {
    let row = only_row("fn f() { a() & b(); a() && b() && c() || d(); }");
    let arm = |start, end| {
        node(
            "arm",
            None,
            0,
            start,
            end,
            None,
            vec![call(0, start, end, Some((start, start + 1)), vec![])],
        )
    };
    let first = node(
        "branch",
        Some("&&"),
        0,
        20,
        30,
        None,
        vec![call(0, 20, 23, Some((20, 21)), vec![]), arm(27, 30)],
    );
    let chain = node(
        "branch",
        Some("&&"),
        0,
        20,
        37,
        None,
        vec![first, arm(34, 37)],
    );
    assert_eq!(
        outline(&row),
        json!([
            call(0, 9, 12, Some((9, 10)), vec![]),
            call(0, 15, 18, Some((15, 16)), vec![]),
            node(
                "branch",
                Some("||"),
                0,
                20,
                44,
                None,
                vec![chain, arm(41, 44)]
            ),
        ])
    );
}
