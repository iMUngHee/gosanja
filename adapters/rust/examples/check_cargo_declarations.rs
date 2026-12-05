//! Checks Cargo declarations, including unused and target-inactive edges.

use serde::Deserialize;
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(Deserialize)]
struct Workspace {
    workspace_root: PathBuf,
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    manifest_path: PathBuf,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    name: String,
    path: Option<PathBuf>,
    kind: Option<String>,
    target: Option<String>,
    source: Option<String>,
}

#[derive(Deserialize)]
struct Policy {
    #[serde(rename = "rule")]
    rules: Vec<Rule>,
}

#[derive(Deserialize)]
struct Rule {
    name: String,
    allowed: Vec<Permission>,
}

#[derive(Deserialize)]
struct Permission {
    from: String,
    to: String,
    scope: Option<Scope>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Scope {
    Test,
}

const CROSSINGS: &[(&str, &str, &str, &str, &str)] = &[
    (
        "viewer/model",
        "crates/schema",
        "gosanja-schema",
        "normal",
        "",
    ),
    (
        "viewer/model",
        "crates/structure-graph",
        "gosanja-structure-graph",
        "normal",
        "",
    ),
    (
        "viewer/model",
        "crates/core",
        "gosanja-core",
        "dev",
        "cfg(not(target_arch = \"wasm32\"))",
    ),
    (
        "viewer/web-wasm",
        "crates/schema",
        "gosanja-schema",
        "normal",
        "",
    ),
    (
        "viewer/commit-evidence",
        "crates/schema",
        "gosanja-schema",
        "normal",
        "",
    ),
];

fn repo_path(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn check(
    workspace: &Workspace,
    root: &Path,
    viewer: bool,
    permissions: &[Permission],
    crossings: &mut usize,
) -> bool {
    let mut passed = true;
    for package in &workspace.packages {
        let manifest = repo_path(&package.manifest_path, root);
        let from = manifest.strip_suffix("/Cargo.toml").unwrap_or(&manifest);
        for dep in &package.dependencies {
            let path = dep.path.as_deref();
            let to = path.map(|path| repo_path(path, root));
            let kind = dep.kind.as_deref().unwrap_or("normal");
            let target = dep.target.as_deref().unwrap_or("");
            let member = workspace.packages.iter().any(|candidate| {
                candidate.name == dep.name && candidate.manifest_path.parent() == path
            });
            let project_name = dep.name == "gosanja" || dep.name.starts_with("gosanja-");
            let crossing = if viewer {
                path.is_some_and(|path| !path.starts_with(&workspace.workspace_root))
            } else {
                path.is_some_and(|path| path.starts_with(root.join("viewer")))
            } || (project_name && !member);

            let allowed = if crossing {
                *crossings += 1;
                CROSSINGS.contains(&(from, to.as_deref().unwrap_or(""), &dep.name, kind, target))
            } else if member {
                // The viewer policy names each crate by its workspace-relative directory.
                let (from_group, to_group) = if viewer {
                    (
                        from.strip_prefix("viewer/"),
                        to.as_deref().and_then(|path| path.strip_prefix("viewer/")),
                    )
                } else {
                    (Some(package.name.as_str()), Some(dep.name.as_str()))
                };
                permissions.iter().any(|permission| {
                    Some(permission.from.as_str()) == from_group
                        && Some(permission.to.as_str()) == to_group
                        && match permission.scope {
                            Some(Scope::Test) => kind == "dev",
                            None => matches!(kind, "normal" | "dev"),
                        }
                })
            } else {
                true
            };

            if !allowed {
                let target = dep.target.as_deref().unwrap_or("all targets");
                let source = if path.is_some() {
                    "path"
                } else {
                    dep.source
                        .as_deref()
                        .unwrap_or("external")
                        .split('+')
                        .next()
                        .unwrap_or("external")
                };
                let to = to.as_deref().unwrap_or(&dep.name);
                eprintln!(
                    "forbidden Cargo dependency in {manifest}: {from} -> {to} ({kind}, {target}, {source})"
                );
                passed = false;
            }
        }
    }
    passed
}

fn read_permissions(path: &Path, name: &str) -> Result<Vec<Permission>, Box<dyn Error>> {
    let policy: Policy = toml::from_str(&fs::read_to_string(path)?)?;
    let rule = policy
        .rules
        .into_iter()
        .find(|rule| rule.name == name)
        .ok_or_else(|| format!("{} lacks {name}", path.display()))?;
    Ok(rule.allowed)
}

fn main() -> Result<ExitCode, Box<dyn Error>> {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let [engine, viewer] = arguments.as_slice() else {
        return Err("expected Cargo metadata files for the engine and viewer".into());
    };
    let engine: Workspace = serde_json::from_slice(&fs::read(engine)?)?;
    let viewer: Workspace = serde_json::from_slice(&fs::read(viewer)?)?;
    let root = &engine.workspace_root;
    let engine_permissions =
        read_permissions(&root.join("gosanja.toml"), "workspace-package-layering")?;
    let viewer_permissions = read_permissions(
        &viewer.workspace_root.join("gosanja.toml"),
        "module-layering",
    )?;
    let mut crossings = 0;
    let engine_ok = check(&engine, root, false, &engine_permissions, &mut crossings);
    let viewer_ok = check(&viewer, root, true, &viewer_permissions, &mut crossings);
    if engine_ok && viewer_ok {
        println!(
            "Cargo boundary passed: {crossings} declared cross-workspace directions and engine and viewer package layering"
        );
        Ok(ExitCode::SUCCESS)
    } else {
        Ok(ExitCode::FAILURE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restricts_the_test_edge_to_dev_declarations_and_workspace_paths() {
        let root = Path::new("probe");
        let permissions = [Permission {
            from: "gosanja-adapter-rust".into(),
            to: "gosanja-core".into(),
            scope: Some(Scope::Test),
        }];
        let mut workspace = Workspace {
            workspace_root: root.into(),
            packages: vec![
                Package {
                    name: "gosanja-adapter-rust".into(),
                    manifest_path: root.join("adapters/rust/Cargo.toml"),
                    dependencies: vec![Dependency {
                        name: "gosanja-core".into(),
                        path: Some(root.join("crates/core")),
                        kind: Some("dev".into()),
                        target: None,
                        source: None,
                    }],
                },
                Package {
                    name: "gosanja-core".into(),
                    manifest_path: root.join("crates/core/Cargo.toml"),
                    dependencies: vec![],
                },
            ],
        };
        let mut crossings = 0;
        assert!(check(&workspace, root, false, &permissions, &mut crossings));
        assert_eq!(crossings, 0);

        workspace.packages[0].dependencies[0].kind = None;
        assert!(!check(
            &workspace,
            root,
            false,
            &permissions,
            &mut crossings
        ));
        workspace.packages[0].dependencies[0].kind = Some("build".into());
        workspace.packages[0].dependencies[0].target = Some("cfg(target_os = \"macos\")".into());
        assert!(!check(
            &workspace,
            root,
            false,
            &permissions,
            &mut crossings
        ));

        let dependency = &mut workspace.packages[0].dependencies[0];
        dependency.kind = Some("dev".into());
        dependency.path = None;
        dependency.source = Some("registry+https://example.invalid/".into());
        assert!(!check(
            &workspace,
            root,
            false,
            &permissions,
            &mut crossings
        ));
        assert_eq!(crossings, 1);
    }
}
