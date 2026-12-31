//! The Rust files that lie in the project's packages and that the index says nothing about.

use crate::ownership::Ownership;
use crate::path::document;
use ignore::{DirEntry, WalkBuilder};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// What was found beside the files that are accounted for.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Inventory {
    /// The files' paths from the root, in order.
    pub(super) unobserved: Vec<String>,
    /// Whether some directory could not be read or an ignore pattern is not valid.
    pub(super) incomplete: bool,
}

/// Looks for source files by name in the project's packages under the root. A package that is
/// not the project's, a directory that a tool marks as its cache, hidden files and what the
/// tree's `.gitignore` files name are left out, and links are not followed. `accounted` holds
/// real paths.
pub(super) fn take(ownership: &Ownership, accounted: &HashSet<PathBuf>) -> Inventory {
    let root = ownership.root();
    let packages: HashSet<PathBuf> = ownership.own_packages().map(Path::to_owned).collect();
    let around: HashSet<PathBuf> = packages
        .iter()
        .flat_map(|package| package.ancestors().skip(1))
        .map(Path::to_owned)
        .collect();
    let own = packages.clone();
    let mut inventory = Inventory::default();
    let walk = WalkBuilder::new(root)
        .standard_filters(false)
        .hidden(true)
        .git_ignore(true)
        .require_git(false)
        .sort_by_file_name(Ord::cmp)
        .filter_entry(move |entry| {
            !is_directory(entry)
                || own.contains(entry.path())
                || around.contains(entry.path())
                // Cargo adds no tag to a target directory that it did not make.
                || !["Cargo.toml", "CACHEDIR.TAG", ".rustc_info.json"]
                    .iter()
                    .any(|name| entry.path().join(name).is_file())
        })
        .build();
    for entry in walk {
        let Ok(entry) = entry else {
            inventory.incomplete = true;
            continue;
        };
        inventory.incomplete |= entry.error().is_some();
        let path = entry.path();
        if is_directory(&entry)
            || entry.path_is_symlink()
            || path.extension().is_none_or(|extension| extension != "rs")
            || accounted.contains(path)
            || !in_package(path, root, &packages)
        {
            continue;
        }
        let relative = path.strip_prefix(root).expect("a file under the root");
        inventory.unobserved.extend(document(relative));
    }
    inventory
}

fn is_directory(entry: &DirEntry) -> bool {
    entry.file_type().is_some_and(|kind| kind.is_dir())
}

/// Whether the nearest directory around `file` that holds a manifest is one of `packages`.
fn in_package(file: &Path, root: &Path, packages: &HashSet<PathBuf>) -> bool {
    file.ancestors()
        .skip(1)
        .take_while(|dir| dir.starts_with(root))
        .find(|dir| packages.contains(*dir) || dir.join("Cargo.toml").is_file())
        .is_some_and(|dir| packages.contains(dir))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::path::canonical;
    use serde_json::json;
    use std::fs;

    #[test]
    fn only_unaccounted_sources_of_the_projects_packages_are_listed() {
        let dir = tempfile::tempdir().expect("a directory");
        let root = canonical(dir.path()).expect("resolvable");
        for (file, text) in [
            (".gitignore", "/scratch/\n*.bak.rs\n"),
            ("Cargo.toml", ""),
            ("loose.rs", ""),
            ("app/Cargo.toml", ""),
            ("app/src/lib.rs", ""),
            ("app/src/feature.rs", ""),
            ("app/src/old.bak.rs", ""),
            ("app/src/target/mod.rs", ""),
            ("app/src/.hidden.rs", ""),
            ("app/src/notes.md", ""),
            ("app/generated/.gitignore", "*\n!kept.rs\n"),
            ("app/generated/kept.rs", ""),
            ("app/generated/made.rs", ""),
            ("app/built/CACHEDIR.TAG", ""),
            ("app/built/out.rs", ""),
            ("app/target/.rustc_info.json", ""),
            ("app/target/made.rs", ""),
            ("app/fuzz/Cargo.toml", ""),
            ("app/fuzz/main.rs", ""),
            ("scratch/Cargo.toml", ""),
            ("scratch/lost.rs", ""),
            ("vendor/copy/Cargo.toml", ""),
            ("vendor/copy/src/lib.rs", ""),
            ("tools/Cargo.toml", ""),
            ("tools/main.rs", ""),
            ("tools/inner/Cargo.toml", ""),
            ("tools/inner/lost.rs", ""),
        ] {
            let path = root.join(file);
            fs::create_dir_all(path.parent().expect("a parent")).expect("mkdir");
            fs::write(path, text).expect("write");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink("lib.rs", root.join("app/src/link.rs")).expect("a link");
        let package = |id: &str, source: Option<&str>| json!({"id": id, "source": source, "manifest_path": root.join(id).join("Cargo.toml")});
        let ownership = Ownership::new(
            &root,
            &json!({
                "packages": [
                    package("app", None),
                    package("tools/inner", None),
                    package("vendor/copy", Some("registry")),
                ],
                "workspace_members": ["app", "tools/inner"],
            }),
        );
        assert_eq!(
            take(&ownership, &HashSet::from([root.join("app/src/lib.rs")])),
            Inventory {
                unobserved: [
                    "app/generated/kept.rs",
                    "app/src/feature.rs",
                    "app/src/target/mod.rs",
                    "tools/inner/lost.rs",
                ]
                .map(str::to_owned)
                .to_vec(),
                incomplete: false,
            }
        );
    }

    /// A package at `root` with one source file.
    fn lone(root: &Path) -> Ownership {
        fs::write(root.join("lost.rs"), "").expect("write");
        Ownership::new(
            root,
            &json!({
                "packages": [{"id": "it", "source": null, "manifest_path": root.join("Cargo.toml")}],
                "workspace_members": ["it"],
            }),
        )
    }

    #[cfg(unix)]
    #[test]
    fn a_directory_that_cannot_be_read_leaves_the_inventory_incomplete() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("a directory");
        let root = canonical(dir.path()).expect("resolvable");
        let ownership = lone(&root);
        let closed = root.join("closed");
        fs::create_dir(&closed).expect("mkdir");
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).expect("chmod");
        // The superuser reads it all the same.
        let readable = fs::read_dir(&closed).is_ok();
        let inventory = take(&ownership, &HashSet::new());
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o755)).expect("chmod");
        assert_eq!(inventory.unobserved, ["lost.rs"]);
        assert_eq!(inventory.incomplete, !readable);
    }

    #[test]
    fn an_ignore_pattern_that_is_not_valid_leaves_the_inventory_incomplete() {
        let dir = tempfile::tempdir().expect("a directory");
        let root = canonical(dir.path()).expect("resolvable");
        let ownership = lone(&root);
        fs::write(root.join(".gitignore"), "[z-a]\n").expect("write");
        let inventory = take(&ownership, &HashSet::new());
        assert_eq!(inventory.unobserved, ["lost.rs"]);
        assert!(inventory.incomplete);
    }
}
