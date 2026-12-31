use std::collections::BTreeSet;

use gosanja_schema::position::{Range, Site};
use gosanja_structure_graph::{
    Counts, LayoutEdge, ModuleRule, Placement, Reference, ReferenceSite, SiteBasis, Split, order,
    project, splits,
};

#[test]
fn path_rules_match_components_and_prefer_exact_files() {
    let rule = |path: &str, prefix, name: &str| ModuleRule {
        path: path.into(),
        prefix,
        module: name.into(),
        cluster: "group".into(),
    };
    let mut rules = [
        rule(".", true, "root"),
        rule("a", true, "package"),
        rule("a/main", true, "main-directory"),
        rule("a/main", false, "main-file"),
    ];
    let check = |rules: &[ModuleRule]| {
        let placement = Placement::new(rules, |path| !path.is_empty()).unwrap();
        assert_eq!(placement.module("a/main", "."), ("group", "main-file"));
        assert_eq!(
            placement.module("a/main/child", "."),
            ("group", "main-directory")
        );
        assert_eq!(placement.module("a/helper", "."), ("group", "package"));
        assert_eq!(placement.module("another/file", "."), ("group", "root"));
    };
    check(&rules);
    rules.reverse();
    check(&rules);
    let defaults = Placement::new(&[], |_| true).unwrap();
    assert_eq!(defaults.module("single", "scope"), ("scope", "."));
    assert_eq!(defaults.module("dir/file", "scope"), ("scope", "dir"));
    Placement::new(&[rules[0].clone(), rules[0].clone()], |_| true).unwrap_err();
    Placement::new(&rules, |_| false).unwrap_err();
}

#[test]
fn projects_first_or_all_sites_with_explicit_exclusions() {
    let a = Site::new("a", Range::new(0, 0, 0, 1));
    let z = Site::new("z", Range::new(1, 0, 1, 1));
    let missing = Site::new("missing", Range::new(2, 0, 2, 1));
    let input = [z.clone(), a.clone(), missing];
    let main = Reference {
        target_module: Some(2),
        target_kind: None,
        sites: &input,
        endpoint_is_test: false,
    };
    let rows = [
        main,
        Reference {
            sites: std::slice::from_ref(&z),
            endpoint_is_test: true,
            ..main
        },
        Reference {
            target_kind: Some("example:module"),
            ..main
        },
        Reference {
            target_module: None,
            sites: std::slice::from_ref(&a),
            ..main
        },
        Reference { sites: &[], ..main },
    ];
    let locate = |site: &Site| match site.file() {
        "a" => (Some(0), true),
        "z" => (Some(1), false),
        _ => (None, false),
    };
    let compare = |basis| {
        let original = project(rows, basis, &["example:module"], true, locate);
        let mut reversed = rows;
        reversed.reverse();
        assert_eq!(
            original,
            project(reversed, basis, &["example:module"], true, locate)
        );
        original
    };

    let first = compare(SiteBasis::First);
    assert_eq!(first.edges.len(), 1);
    assert_eq!(
        first.edges[&(1, 2)].counts,
        Counts {
            recorded: 2,
            production: 1
        }
    );
    assert_eq!(
        first.unassigned,
        Counts {
            recorded: 2,
            production: 1
        }
    );

    let all = compare(SiteBasis::All);
    assert_eq!(all.edges.len(), 2);
    assert_eq!(
        all.edges[&(0, 2)].counts,
        Counts {
            recorded: 1,
            production: 0
        }
    );
    assert_eq!(
        all.edges[&(1, 2)].sites,
        [
            ReferenceSite {
                site: &z,
                test: false
            },
            ReferenceSite {
                site: &z,
                test: true
            },
        ]
    );
    assert_eq!(
        all.unassigned,
        Counts {
            recorded: 3,
            production: 2
        }
    );
}

#[test]
fn all_sites_keep_self_edges_and_can_skip_site_retention() {
    let early = Site::new("a", Range::new(0, 0, 0, 1));
    let late = Site::new("a", Range::new(1, 0, 1, 1));
    let sites = [late.clone(), early.clone()];
    let row = |sites| Reference {
        sites,
        target_module: Some(0),
        target_kind: None,
        endpoint_is_test: false,
    };
    let locate = |_: &Site| (Some(0), false);
    let kept = project([row(&sites)], SiteBasis::All, &[], true, locate);
    let edge = &kept.edges[&(0, 0)];
    assert_eq!(
        edge.sites.iter().map(|item| item.site).collect::<Vec<_>>(),
        [&early, &late]
    );
    let counts = edge.counts;
    assert_eq!(
        counts,
        Counts {
            recorded: 2,
            production: 2
        }
    );
    let reversed = [early, late];
    let counts_only = project([row(&reversed)], SiteBasis::All, &[], false, locate);
    assert_eq!(counts_only.edges[&(0, 0)].sites, []);
    assert_eq!(counts_only.edges[&(0, 0)].counts, counts);
}

#[test]
fn layout_keeps_cycles_and_uses_allowed_weights_for_stable_ties() {
    let clusters = ["app", "app", "domain", "schema", "schema"];
    let edge = |from, to, weight| LayoutEdge {
        from,
        to,
        layer_constraint: true,
        weight: Some(weight),
    };
    let mut edges = [
        edge(0, 2, 3),
        edge(2, 0, 3),
        edge(0, 4, 10),
        edge(1, 3, 11),
        LayoutEdge {
            from: 4,
            to: 0,
            layer_constraint: false,
            weight: None,
        },
    ];
    let layout = order(&clusters, &edges, false);
    let grouped = order(&clusters, &edges, true);
    assert_eq!(
        layout.iter().map(|node| node.layer).collect::<Vec<_>>(),
        [0, 0, 0, 1, 1]
    );
    assert_eq!(
        layout.iter().map(|node| node.ordinal).collect::<Vec<_>>(),
        [1, 0, 2, 0, 1]
    );
    assert_eq!(layout[0].component, layout[2].component);
    assert_ne!(layout[0].component, layout[1].component);
    assert_ne!(layout[3].component, layout[4].component);
    assert_eq!(grouped[0].component, grouped[1].component);
    assert_eq!(grouped[0].component, grouped[2].component);
    assert_eq!(grouped[3].component, grouped[4].component);
    assert_ne!(grouped[0].component, grouped[3].component);
    edges.reverse();
    assert_eq!(order(&clusters, &edges, false), layout);
    assert_eq!(order(&clusters, &edges, true), grouped);
}

#[test]
fn an_edge_splits_a_cycle_when_nothing_else_leads_the_same_way() {
    // Two triangles, 0 1 2 and 3 4 5, that reach each other over 2 -> 3 and over 5 -> 0 or 5 -> 1.
    let triangles = [
        (0, 1),
        (1, 2),
        (2, 0),
        (3, 4),
        (4, 5),
        (5, 3),
        (2, 3),
        (5, 0),
        (5, 1),
    ];
    let split = |edge, rest: &[&[usize]]| Split {
        edge,
        rest: rest.iter().map(|group| group.to_vec()).collect(),
    };
    assert_eq!(
        splits(triangles),
        [
            split((0, 1), &[&[1, 2, 3, 4, 5]]),
            split((1, 2), &[&[3, 4, 5]]),
            split((2, 3), &[&[0, 1, 2], &[3, 4, 5]]),
            split((3, 4), &[&[0, 1, 2]]),
            split((4, 5), &[&[0, 1, 2]]),
        ]
    );
    assert_eq!(splits(triangles)[2].pairs(), 6);

    // Each vertex reaches the others in two ways.
    let both_ways = (0..4).flat_map(|from| {
        (0..4)
            .filter(move |&to| to != from)
            .map(move |to| (from, to))
    });
    assert_eq!(splits(both_ways), []);
    assert_eq!(
        splits([(7, 9), (9, 7)]),
        [split((7, 9), &[]), split((9, 7), &[])]
    );
    assert_eq!(splits([]), []);
}

#[test]
fn splits_agree_with_removing_every_edge_in_turn() {
    let mut seed = 7_u64;
    let mut next = |below: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        usize::try_from((seed >> 33) % below).expect("a small number")
    };
    let groups = |edges: &BTreeSet<(usize, usize)>, count: usize| {
        let mut reach: Vec<Vec<bool>> = (0..count)
            .map(|from| (0..count).map(|to| edges.contains(&(from, to))).collect())
            .collect();
        for over in 0..count {
            for from in 0..count {
                for to in 0..count {
                    reach[from][to] |= reach[from][over] && reach[over][to];
                }
            }
        }
        let mut groups: Vec<Vec<usize>> = (0..count)
            .map(|from| {
                (0..count)
                    .filter(|&to| to == from || reach[from][to] && reach[to][from])
                    .collect()
            })
            .collect();
        groups.retain(|group| group.len() > 1);
        groups.sort_unstable_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        groups.dedup();
        groups
    };
    let mut found = 0;
    for _ in 0..400 {
        let count = 2 + next(7);
        let mut edges: BTreeSet<_> = (0..count).map(|from| (from, (from + 1) % count)).collect();
        for _ in 0..next(12) {
            let (from, to) = (next(count as u64), next(count as u64));
            if from != to {
                edges.insert((from, to));
            }
        }
        let expected: Vec<_> = edges
            .iter()
            .filter_map(|&edge| {
                let mut left = edges.clone();
                left.remove(&edge);
                let rest = groups(&left, count);
                (rest.first().map(Vec::len) != Some(count)).then_some(Split { edge, rest })
            })
            .collect();
        found += expected.len();
        assert_eq!(splits(edges.iter().copied()), expected, "{edges:?}");
    }
    assert!(found > 500, "{found}");
}
