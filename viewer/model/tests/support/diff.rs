use gosanja_viewer_model::diff::{
    ClusterDependency, DiffBuilder, DiffModel, DiffOptions, DiffTable, ModuleProfile, ModuleRule,
    TestPath, VisibilityRule,
};
use gosanja_viewer_model::{Limits, SnapshotBuilder, SnapshotModel, Table};
use serde_json::{Value, json};

pub const DIGEST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

pub struct Packet<const N: usize> {
    pub manifest: Value,
    pub tables: [Vec<Value>; N],
}

pub fn jsonl(rows: &[Value]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for row in rows {
        serde_json::to_writer(&mut bytes, row).unwrap();
        bytes.push(b'\n');
    }
    bytes
}

pub fn snapshot(packet: &Packet<7>) -> SnapshotModel {
    let mut loader = SnapshotBuilder::begin(
        &serde_json::to_vec(&packet.manifest).unwrap(),
        Limits::default(),
    )
    .unwrap();
    for (table, rows) in Table::ALL.into_iter().zip(&packet.tables) {
        loader.read_table(table, &jsonl(rows)).unwrap();
    }
    loader.finish().unwrap()
}

pub fn load(packet: &Packet<4>, sides: [&SnapshotModel; 2], options: &DiffOptions) -> DiffModel {
    try_load(packet, sides, options).unwrap()
}

pub fn try_load(
    packet: &Packet<4>,
    sides: [&SnapshotModel; 2],
    options: &DiffOptions,
) -> Result<DiffModel, gosanja_viewer_model::LoadError> {
    let mut loader = DiffBuilder::begin(
        &serde_json::to_vec(&packet.manifest).unwrap(),
        Limits::default(),
    )?;
    for (table, rows) in DiffTable::ALL.into_iter().zip(&packet.tables) {
        loader.read_table(table, &jsonl(rows))?;
    }
    loader.finish(sides[0], sides[1], options)
}

pub fn entity(name: &str, kind: &str, role: &str, file: &str, line: u32, end: u32) -> Value {
    json!({"key":name,"name":name,"kind":kind,"role":role,
        "def":{"file":file,"name":[line,0,line,1],"body":[line,0,end,1],"body_src":"scip:test"},
        "src":"scip:test"})
}

fn relation(from: &str, to: &str, file: &str, line: u32, roles: &[&str]) -> Value {
    json!({"from":from,"to":to,"rel":"ref","roles":roles,"sites":[[file,line,0,line,1]],"src":"core:reference-in-body"})
}

fn side(new: bool) -> Packet<7> {
    let files = ["app/main", "core/middle", "schema/api", "tests/check"]
        .map(|path| json!({"path":path,"language":"example","bytes":40,"lines":20,"sha256":DIGEST}))
        .to_vec();
    let mut entities = vec![
        entity("root", "x:module", "container", "app/main", 0, 19),
        entity(
            "worker",
            "x:function",
            "callable",
            "app/main",
            2,
            if new { 6 } else { 4 },
        ),
        entity("middle", "x:function", "callable", "core/middle", 2, 5),
        entity("enum", "x:enum", "type", "schema/api", 1, 4),
        entity("check", "x:function", "callable", "tests/check", 0, 2),
        entity(
            "stable",
            "x:function",
            "callable",
            "core/middle",
            8,
            if new { 10 } else { 9 },
        ),
        entity("vanish", "x:function", "callable", "app/main", 12, 14),
    ];
    entities[1]["parent"] = json!("root");
    entities[4]["test"] = json!("cfg");
    let mut relations = vec![
        relation("root", "enum", "app/main", 1, &[]),
        relation("root", "middle", "app/main", 1, &[]),
        relation("middle", "enum", "core/middle", 3, &[]),
    ];
    if new {
        entities.pop();
        let mut option = entity("member", "x:variant", "member", "schema/api", 2, 2);
        option["parent"] = json!("enum");
        let mut unit = entity("unit", "x:function", "callable", "app/main", 8, 9);
        unit["test"] = json!("cfg");
        entities.extend([
            option,
            unit,
            entity("arrive", "x:function", "callable", "app/main", 15, 16),
            entity("alt", "x:function", "callable", "core/middle", 13, 14),
        ]);
        relations.retain(|row| row["from"] != "middle");
        relations.extend([
            relation("root", "enum", "app/main", 2, &["read"]),
            relation("enum", "root", "schema/api", 3, &[]),
            relation("check", "root", "tests/check", 1, &[]),
        ]);
    }
    let syntax = vec![
        json!({"key":"enum","visibility":"expose","src":"adapter:test/syntax"}),
        json!({"key":"worker","visibility":if new {"limited"} else {"closed"},"src":"adapter:test/syntax"}),
    ];
    let gaps = if new {
        vec![
            json!({"gap":"unattributed-references","file":"schema/api","range":[2,0,2,1],"src":"scip:test"}),
        ]
    } else {
        vec![]
    };
    Packet {
        manifest: json!({"format":"gosanja-snapshot","schema":"0.9","tool":{"name":"gosanja","version":"test"},
            "project":{"name":"diff-test"}, "scopes":[{"path":".","indexers":[],
                "layers":{"base":"present","syntax":"present","calls":"not-requested","build":"not-requested"},"builds":[]}],
            "counts":{"files":files.len(),"entities":entities.len(),"externals":0,"relations":relations.len(),
                "syntax":syntax.len(),"gaps":gaps.len(),"targets":0,"dropped_local_references":0}}),
        tables: [files, entities, vec![], vec![], relations, syntax, gaps],
    }
}

pub fn example() -> (Packet<7>, Packet<7>, Packet<4>) {
    let old = side(false);
    let new = side(true);
    let manifest_side = |packet: &Packet<7>| {
        json!({
            "schema":"0.9","project":packet.manifest["project"],"layers":packet.manifest["scopes"][0]["layers"],
            "builds":[],"counts":packet.manifest["counts"],
            "gaps":if packet.tables[6].is_empty() {json!({})} else {json!({"unattributed-references":1})}
        })
    };
    let row = |from: &str, to: &str, score: u32, rank: u32| {
        json!({"old":from,"new":to,"score":score,"rank":rank,"name":900_000,
            "file":950_000,"parents":1_000_000,"size":950_000,"outgoing":0,"incoming":0})
    };
    let mut diff = Packet {
        manifest: json!({"format":"gosanja-diff","schema":"0.10","tool":{"name":"gosanja","version":"test"},
            "weights":{"name":30,"file":18,"parents":18,"size":12,"outgoing":13,"incoming":9,"threshold":440_000},
            "old":manifest_side(&old),"new":manifest_side(&new),
            "counts":{"entities":{"added":4,"removed":1,"changed":2,"rekeyed":0},
                "externals":{"added":0,"removed":0,"rekeyed":0},"relations":{"added":3,"removed":1},"candidates":2},
            "packages_added":[],"packages_removed":[],"not_compared":["calls","test"]}),
        tables: [
            vec![
                json!({"change":"removed","old":"vanish","name":"vanish","file":"app/main"}),
                json!({"change":"added","new":"member","name":"member","file":"schema/api"}),
                json!({"change":"added","new":"unit","name":"unit","file":"app/main"}),
                json!({"change":"added","new":"arrive","name":"arrive","file":"app/main"}),
                json!({"change":"added","new":"alt","name":"alt","file":"core/middle"}),
                json!({"change":"changed","old":"worker","new":"worker","properties":{"lines":{"old":3,"new":5},"visibility":{"old":"closed","new":"limited"}}}),
                json!({"change":"changed","old":"stable","new":"stable","properties":{"lines":{"old":2,"new":3}}}),
            ],
            vec![],
            vec![
                json!({"change":"added","from":{"old":"root","new":"root"},"to":{"old":"enum","new":"enum"},"rel":"ref","roles":["read"]}),
                json!({"change":"added","from":{"old":"enum","new":"enum"},"to":{"old":"root","new":"root"},"rel":"ref","roles":[]}),
                json!({"change":"added","from":{"old":"check","new":"check"},"to":{"old":"root","new":"root"},"rel":"ref","roles":[]}),
                json!({"change":"removed","from":{"old":"middle","new":"middle"},"to":{"old":"enum","new":"enum"},"rel":"ref","roles":[]}),
            ],
            vec![
                row("vanish", "arrive", 600_000, 1),
                row("vanish", "alt", 600_000, 2),
            ],
        ],
    };
    diff.tables[0].sort_unstable_by_key(|row| {
        (
            row["old"].is_null(),
            row["old"].as_str().unwrap_or_default().to_owned(),
            row["new"].as_str().unwrap_or_default().to_owned(),
        )
    });
    (old, new, diff)
}

pub fn options() -> DiffOptions {
    let rule = |file: &str, cluster: &str| ModuleRule {
        path: file.to_owned(),
        prefix: false,
        module: file.to_owned(),
        cluster: cluster.to_owned(),
    };
    let dependency = |from: &str, to: &str, test_only: bool| ClusterDependency {
        from: from.to_owned(),
        to: to.to_owned(),
        test_only,
    };
    DiffOptions {
        modules: ModuleProfile {
            rules: vec![
                rule("app/main", "CLI"),
                rule("core/middle", "Core"),
                rule("schema/api", "Schema"),
                rule("tests/check", "Tests"),
            ],
            allowed_dependencies: Some(vec![
                dependency("CLI", "Core", false),
                dependency("Core", "Schema", false),
                dependency("CLI", "Schema", false),
                dependency("Tests", "CLI", true),
            ]),
        },
        visibility: vec![VisibilityRule::Inherited {
            child_kind: "x:variant".into(),
            parent_kind: "x:enum".into(),
            parent_token: "expose".into(),
            public: true,
        }],
        test_paths: vec![TestPath::DirectoryComponent("tests".into())],
    }
}
