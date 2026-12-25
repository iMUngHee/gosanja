use super::*;
use serde_json::json;

const REGISTRY: &str = "registry+https://github.com/rust-lang/crates.io-index";

fn package(name: &str, dir: &str, registry: bool, dependencies: &[Value]) -> Value {
    json!({
        "name": name,
        "id": format!("id:{name}"),
        "source": if registry { json!(REGISTRY) } else { Value::Null },
        "manifest_path": format!("{dir}/Cargo.toml"),
        "dependencies": dependencies,
    })
}

fn by_registry(name: &str) -> Value {
    json!({"name": name, "source": REGISTRY, "path": null})
}

fn by_path(name: &str, dir: &str) -> Value {
    json!({"name": name, "source": null, "path": dir})
}

/// A workspace at `/w` whose member `app` depends on each of `others`.
fn metadata(app: &[Value], others: &[Value], members: &[&str]) -> Value {
    let mut packages = vec![package("app", "/w/app", false, app)];
    packages.extend_from_slice(others);
    let deps: Vec<Value> = others
        .iter()
        .map(|other| json!({"pkg": other["id"]}))
        .collect();
    json!({
        "packages": packages,
        "workspace_members": members.iter().map(|name| format!("id:{name}")).collect::<Vec<_>>(),
        "resolve": {"nodes": [{"id": "id:app", "deps": deps}]},
    })
}

#[test]
fn a_path_package_resolved_for_a_registry_declaration_is_not_the_projects() {
    let meta = metadata(
        &[by_registry("copy")],
        &[package("copy", "/w/vendor/copy", false, &[])],
        &["app"],
    );
    let ownership = Ownership::new(Path::new("/w"), &meta);
    assert!(!ownership.owns(Path::new("/w/vendor/copy/src/lib.rs")));
    assert!(ownership.owns(Path::new("/w/app/src/lib.rs")));
    assert!(ownership.owns(Path::new("/w/build.rs")));
    assert!(!ownership.owns(Path::new("/elsewhere/src/lib.rs")));
}

#[test]
fn a_member_resolved_for_a_registry_declaration_stays_the_projects() {
    let meta = metadata(
        &[by_registry("member")],
        &[package("member", "/w/member", false, &[])],
        &["app", "member"],
    );
    assert!(Ownership::new(Path::new("/w"), &meta).owns(Path::new("/w/member/src/lib.rs")));
}

#[test]
fn a_package_the_project_reaches_by_path_stays_the_projects() {
    let direct = metadata(
        &[by_path("near", "/w/near")],
        &[package("near", "/w/near", false, &[])],
        &["app"],
    );
    assert!(Ownership::new(Path::new("/w"), &direct).owns(Path::new("/w/near/src/lib.rs")));

    // Reached from the member through a package the member declares by path.
    let chain = metadata(
        &[by_path("near", "/w/near")],
        &[
            package("near", "/w/near", false, &[by_path("far", "/w/far")]),
            package("far", "/w/far", false, &[]),
        ],
        &["app"],
    );
    assert!(Ownership::new(Path::new("/w"), &chain).owns(Path::new("/w/far/src/lib.rs")));
}

#[test]
fn a_path_declaration_inside_a_stand_in_keeps_nothing() {
    // A vendored copy that names a second vendored copy by path.
    let meta = metadata(
        &[by_registry("copy"), by_registry("other")],
        &[
            package("copy", "/w/vendor/copy", false, &[]),
            package(
                "other",
                "/w/vendor/other",
                false,
                &[by_path("copy", "/w/vendor/copy")],
            ),
        ],
        &["app"],
    );
    let ownership = Ownership::new(Path::new("/w"), &meta);
    assert!(!ownership.owns(Path::new("/w/vendor/copy/src/lib.rs")));
    assert!(!ownership.owns(Path::new("/w/vendor/other/src/lib.rs")));
}

/// What `cargo metadata` 1.100 printed for a member that depends on `cfg-if = "1"`, reduced to
/// the fields read here and with the workspace at `/w`: once with `paths = ["vendor/cfg-if"]`
/// in `.cargo/config.toml`, once with `[replace] "cfg-if:1.0.5" = { path = "vendor/cfg-if" }`.
const PATHS_OVERRIDE: &str = r#"{"packages":[{"name":"app","id":"path+file:///w/app#0.1.0","source":null,"manifest_path":"/w/app/Cargo.toml","dependencies":[{"name":"cfg-if","source":"registry+https://github.com/rust-lang/crates.io-index","path":null}]},{"name":"cfg-if","id":"path+file:///w/vendor/cfg-if#1.0.4","source":null,"manifest_path":"/w/vendor/cfg-if/Cargo.toml","dependencies":[]}],"workspace_members":["path+file:///w/app#0.1.0"],"resolve":{"nodes":[{"id":"path+file:///w/app#0.1.0","deps":[{"pkg":"path+file:///w/vendor/cfg-if#1.0.4"}]},{"id":"path+file:///w/vendor/cfg-if#1.0.4","deps":[]}]}}"#;
const REPLACE: &str = r#"{"packages":[{"name":"app","id":"path+file:///w/app#0.1.0","source":null,"manifest_path":"/w/app/Cargo.toml","dependencies":[{"name":"cfg-if","source":"registry+https://github.com/rust-lang/crates.io-index","path":null}]},{"name":"cfg-if","id":"path+file:///w/vendor/cfg-if#1.0.5","source":null,"manifest_path":"/w/vendor/cfg-if/Cargo.toml","dependencies":[]}],"workspace_members":["path+file:///w/app#0.1.0"],"resolve":{"nodes":[{"id":"path+file:///w/app#0.1.0","deps":[{"pkg":"path+file:///w/vendor/cfg-if#1.0.5"}]},{"id":"path+file:///w/vendor/cfg-if#1.0.5","deps":[]}]}}"#;

#[test]
fn a_paths_override_and_a_replacement_stand_in_as_a_patch_does() {
    for recorded in [PATHS_OVERRIDE, REPLACE] {
        let meta: Value = serde_json::from_str(recorded).expect("JSON");
        let ownership = Ownership::new(Path::new("/w"), &meta);
        assert!(!ownership.owns(Path::new("/w/vendor/cfg-if/src/lib.rs")));
        assert!(ownership.owns(Path::new("/w/app/src/lib.rs")));
    }
}

#[test]
fn the_nearest_package_directory_decides() {
    // A project package kept inside a stand-in's directory, and a stand-in inside a member's.
    let meta = metadata(
        &[
            by_registry("copy"),
            by_path("inner", "/w/vendor/copy/inner"),
            by_registry("deep"),
        ],
        &[
            package("copy", "/w/vendor/copy", false, &[]),
            package("inner", "/w/vendor/copy/inner", false, &[]),
            package("deep", "/w/app/deep", false, &[]),
        ],
        &["app"],
    );
    let ownership = Ownership::new(Path::new("/w"), &meta);
    assert!(!ownership.owns(Path::new("/w/vendor/copy/src/lib.rs")));
    assert!(ownership.owns(Path::new("/w/vendor/copy/inner/src/lib.rs")));
    assert!(!ownership.owns(Path::new("/w/app/deep/src/lib.rs")));
    assert!(ownership.owns(Path::new("/w/app/src/lib.rs")));
}

#[test]
fn a_registry_package_is_outside_the_root_and_changes_nothing() {
    let meta = metadata(
        &[by_registry("far")],
        &[package("far", "/home/registry/far-1.0.0", true, &[])],
        &["app"],
    );
    let ownership = Ownership::new(Path::new("/w"), &meta);
    assert!(!ownership.owns(Path::new("/home/registry/far-1.0.0/src/lib.rs")));
    assert!(ownership.owns(Path::new("/w/app/src/lib.rs")));
}

/// A root on disk with a member and a stand-in, each with one source file.
fn on_disk() -> (tempfile::TempDir, PathBuf, Ownership) {
    let dir = tempfile::tempdir().expect("a directory");
    let root = crate::path::canonical(dir.path()).expect("resolvable");
    for package in ["app", "vendor/copy"] {
        std::fs::create_dir_all(root.join(package).join("src")).expect("mkdir");
        std::fs::write(root.join(package).join("src/lib.rs"), "").expect("write");
    }
    let at = |path: &str| root.join(path).to_str().expect("UTF-8").to_owned();
    let meta = json!({
        "packages": [
            package("app", &at("app"), false, &[by_registry("copy")]),
            package("copy", &at("vendor/copy"), false, &[]),
        ],
        "workspace_members": ["id:app"],
        "resolve": {"nodes": [{"id": "id:app", "deps": [{"pkg": "id:copy"}]}]},
    });
    let ownership = Ownership::new(&root, &meta);
    (dir, root, ownership)
}

#[test]
fn a_document_path_is_judged_from_the_root() {
    let (_dir, _root, ownership) = on_disk();
    assert!(ownership.stands_in(Path::new("vendor/copy/src/lib.rs")));
    assert!(!ownership.stands_in(Path::new("app/src/lib.rs")));
    // A path that names no file is nobody's, whatever directories it passes through.
    assert!(!ownership.stands_in(Path::new("vendor/copy/src/missing.rs")));
    assert!(!ownership.stands_in(Path::new("vendor/copy/../../app/src/missing.rs")));
    assert!(!ownership.stands_in(Path::new("vendor/copy/../../app/src/lib.rs")));
}

#[cfg(unix)]
#[test]
fn a_file_reached_through_a_link_is_judged_where_it_is() {
    let (_dir, root, ownership) = on_disk();
    std::os::unix::fs::symlink(root.join("vendor/copy"), root.join("app/linked")).expect("link");
    assert!(ownership.stands_in(Path::new("app/linked/src/lib.rs")));
    assert!(!ownership.owns(&root.join("app/linked/src/lib.rs")));
    assert!(ownership.owns(&root.join("app/src/lib.rs")));
}
