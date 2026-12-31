//! Projects below a root that other installed adapters than the chosen one would read.
//!
//! This is advice for whoever asked for the map. It decides nothing, so what cannot be read is
//! passed over.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path};

use gosanja_core::graph::is_valid_path;
use ignore::{DirEntry, WalkBuilder};

/// Directories that package managers fill with the projects of others.
const DEPENDENCIES: [&str; 2] = ["node_modules", "vendor"];

/// The most bytes of a `.gitignore` that is read. The ones that people write are far smaller.
const IGNORE_FILE: u64 = 1 << 20;

/// An adapter and the names of the files that mark its projects.
#[derive(Debug)]
pub struct Marked {
    pub name: String,
    pub markers: Vec<String>,
}

/// The projects of one adapter below a root.
#[derive(Debug, PartialEq, Eq)]
pub struct Nested {
    pub adapter: String,
    /// Their directories from the root, the least deep first. There is at least one.
    pub folders: Vec<String>,
}

/// Looks for the adapters' markers below `root`, in the order of `adapters`. A project inside
/// another one of the same adapter is part of it. Hidden directories, the ones that the tree's
/// `.gitignore` files name, caches with a tag and dependencies are left out.
pub fn nested(root: &Path, adapters: &[Marked]) -> Vec<Nested> {
    let mut found: Vec<BTreeSet<(usize, String)>> = vec![BTreeSet::new(); adapters.len()];
    if adapters.iter().all(|adapter| adapter.markers.is_empty()) || !ignores_can_be_read(root) {
        return Vec::new();
    }
    let walk = WalkBuilder::new(root)
        .standard_filters(false)
        .git_ignore(true)
        .require_git(false)
        .filter_entry(|entry| entry.depth() == 0 || !is_directory(entry) || is_own(entry))
        .build();
    for entry in walk.flatten().filter(|entry| entry.depth() > 1) {
        for (adapter, folders) in adapters.iter().zip(&mut found) {
            let mut markers = adapter.markers.iter();
            if markers.any(|marker| entry.file_name() == marker.as_str())
                && entry.file_type().is_some_and(|kind| kind.is_file())
                && let Some(folder) = entry.path().parent()
                && let Some(folder) = scope_path(folder, root)
            {
                folders.insert((entry.depth(), folder));
            }
        }
    }
    let outermost = |folders: BTreeSet<(usize, String)>| {
        let mut kept: Vec<String> = Vec::new();
        for (_, folder) in folders {
            if !kept
                .iter()
                .any(|outer| Path::new(&folder).starts_with(outer))
            {
                kept.push(folder);
            }
        }
        kept
    };
    adapters
        .iter()
        .zip(found)
        .filter(|(_, folders)| !folders.is_empty())
        .map(|(adapter, folders)| Nested {
            adapter: adapter.name.clone(),
            folders: outermost(folders),
        })
        .collect()
}

fn is_directory(entry: &DirEntry) -> bool {
    entry.file_type().is_some_and(|kind| kind.is_dir())
}

fn is_own(directory: &DirEntry) -> bool {
    let name = directory.file_name();
    !name.as_encoded_bytes().starts_with(b".")
        && !DEPENDENCIES
            .iter()
            .any(|dependencies| name == *dependencies)
        && !directory.path().join("CACHEDIR.TAG").is_file()
        && ignores_can_be_read(directory.path())
}

/// Whether the walk can open the directory's `.gitignore`. It opens whatever has the name, and a
/// tree can hold a pipe that nobody writes to or a link to a file without an end, which the system
/// can show as an empty ordinary one. Git does not follow such a link either.
fn ignores_can_be_read(directory: &Path) -> bool {
    match fs::symlink_metadata(directory.join(".gitignore")) {
        Ok(file) => file.is_file() && file.len() <= IGNORE_FILE,
        Err(_) => true,
    }
}

/// The path of a directory as `--scope` takes it.
fn scope_path(folder: &Path, root: &Path) -> Option<String> {
    let parts: Option<Vec<_>> = folder
        .strip_prefix(root)
        .ok()?
        .components()
        .map(|part| match part {
            Component::Normal(name) => name.to_str(),
            _ => None,
        })
        .collect();
    let path = parts?.join("/");
    is_valid_path(&path).then_some(path)
}

/// Whether a shell reads the path as one word and as nothing else. A tree can come from
/// anywhere, and people copy commands.
pub fn is_plain(path: &str) -> bool {
    path.chars()
        .all(|c| c.is_alphanumeric() || "/._-+@".contains(c))
}

/// The options that map a project of each adapter together with the one that `chosen` reads at
/// the root: at least two scopes, or none when too few folders are plain words.
pub fn scopes(chosen: Option<&str>, nested: &[Nested]) -> Option<String> {
    let plain: Vec<Vec<_>> = nested
        .iter()
        .map(|one| one.folders.iter().filter(|path| is_plain(path)).collect())
        .collect();
    let most = plain.iter().map(Vec::len).max().unwrap_or(0);
    let below = (0..most).flat_map(|turn| {
        let turns = nested.iter().zip(&plain);
        turns.filter_map(move |(one, folders)| {
            Some((one.adapter.as_str(), folders.get(turn)?.as_str()))
        })
    });
    let wanted = (nested.len() + usize::from(chosen.is_some())).max(2);
    let scopes: Vec<_> = chosen
        .map(|name| (name, "."))
        .into_iter()
        .chain(below)
        .take(wanted)
        .map(|(adapter, path)| format!("--scope {adapter}={path}"))
        .collect();
    (scopes.len() > 1).then(|| scopes.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(name: &str, markers: &[&str]) -> Marked {
        Marked {
            name: name.to_owned(),
            markers: markers.iter().map(|&marker| marker.to_owned()).collect(),
        }
    }

    fn below(adapter: &str, folders: &[&str]) -> Nested {
        Nested {
            adapter: adapter.to_owned(),
            folders: folders.iter().map(|&folder| folder.to_owned()).collect(),
        }
    }

    #[test]
    fn the_outermost_projects_are_found_and_the_least_deep_come_first() {
        let tree = tempfile::tempdir().expect("scratch");
        let root = tree.path();
        for file in [
            "a.mod",
            "z/a.mod",
            "a/b/a.mod",
            "a/b/c/a.mod",
            "a/bc/b.mod",
            "a/bc/a.mod",
            "dir/a.mod/b.mod",
        ] {
            let path = root.join(file);
            fs::create_dir_all(path.parent().expect("inside")).expect("mkdir");
            fs::write(path, "").expect("write");
        }
        let adapters = [
            marked("one", &["a.mod", "b.mod"]),
            marked("two", &["b.mod"]),
            marked("none", &[]),
        ];
        assert_eq!(
            nested(root, &adapters),
            [
                below("one", &["z", "a/b", "a/bc", "dir/a.mod"]),
                below("two", &["a/bc", "dir/a.mod"]),
            ]
        );
    }

    #[test]
    fn a_folder_with_an_ignore_file_that_is_no_file_is_passed_over() {
        let tree = tempfile::tempdir().expect("scratch");
        let root = tree.path();
        for folder in ["whole", "odd/.gitignore", "odd/below", "long"] {
            fs::create_dir_all(root.join(folder)).expect("mkdir");
        }
        for folder in ["whole", "odd", "odd/below", "long"] {
            fs::write(root.join(folder).join("a.mod"), "").expect("write");
        }
        fs::write(root.join("whole/.gitignore"), "*.log\n").expect("write");
        let long = fs::File::create(root.join("long/.gitignore")).expect("create");
        long.set_len(IGNORE_FILE + 1).expect("length");
        let adapters = [marked("one", &["a.mod"])];
        assert_eq!(nested(root, &adapters), [below("one", &["whole"])]);
        fs::create_dir(root.join(".gitignore")).expect("mkdir");
        assert_eq!(nested(root, &adapters), []);
    }

    #[test]
    fn hidden_folders_are_passed_over_whatever_an_ignore_file_says() {
        let tree = tempfile::tempdir().expect("scratch");
        let root = tree.path();
        for folder in [".conf/x", "app"] {
            fs::create_dir_all(root.join(folder)).expect("mkdir");
            fs::write(root.join(folder).join(".marker"), "").expect("write");
        }
        fs::write(root.join(".gitignore"), "!.conf/\n").expect("write");
        assert_eq!(
            nested(root, &[marked("one", &[".marker"])]),
            [below("one", &["app"])]
        );
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed_and_a_name_that_is_no_text_is_not_offered() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::symlink;

        let tree = tempfile::tempdir().expect("scratch");
        let root = tree.path();
        fs::create_dir(root.join("app")).expect("mkdir");
        fs::write(root.join("app/a.mod"), "").expect("write");
        symlink(root, root.join("app/around")).expect("link");
        symlink(root.join("app"), root.join("again")).expect("link");
        fs::create_dir(root.join("linked")).expect("mkdir");
        symlink(root.join("app/a.mod"), root.join("linked/a.mod")).expect("link");
        fs::create_dir(root.join("ignoring")).expect("mkdir");
        fs::write(root.join("ignoring/a.mod"), "").expect("write");
        symlink(root.join("app/a.mod"), root.join("ignoring/.gitignore")).expect("link");
        // A file system can refuse such a name.
        let odd = root.join(OsStr::from_bytes(b"\xff"));
        if fs::create_dir(&odd).is_ok() {
            fs::write(odd.join("a.mod"), "").expect("write");
        }
        assert_eq!(
            nested(root, &[marked("one", &["a.mod"])]),
            [below("one", &["app"])]
        );
    }

    #[test]
    fn the_scopes_take_one_project_of_each_adapter_and_two_at_least() {
        let (go, ts) = (below("go", &["a", "b", "c"]), below("ts", &["w x", "w"]));
        let scopes = |chosen, nested: &[Nested]| super::scopes(chosen, nested);
        assert_eq!(
            scopes(Some("rust"), &[go]).as_deref(),
            Some("--scope rust=. --scope go=a")
        );
        assert_eq!(
            scopes(None, &[below("go", &["a", "b", "c"])]).as_deref(),
            Some("--scope go=a --scope go=b")
        );
        assert_eq!(
            scopes(None, &[below("go", &["a", "b"]), ts]).as_deref(),
            Some("--scope go=a --scope ts=w")
        );
        assert_eq!(scopes(None, &[below("go", &["a"])]), None);
        assert_eq!(scopes(Some("rust"), &[below("go", &["a;b"])]), None);
    }
}
