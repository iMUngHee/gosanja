//! How the adapter spells a path.
//!
//! Whether a file is the project's, a tool's home lies inside it or the compiler read it is
//! decided by comparing paths. So the root, the output and every path a tool names are
//! resolved by [`canonical`] and by nothing else.

use gosanja_schema::contract::plain_path;
use std::io;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};

/// `path` with links resolved, spelled as Cargo and the compiler spell it.
pub fn canonical(path: impl AsRef<Path>) -> io::Result<PathBuf> {
    path.as_ref().canonicalize().map(plain_path)
}

/// `relative` as a document names a file, with `/` between components on every platform.
/// None when it is not UTF-8.
pub fn document(relative: &Path) -> Option<String> {
    Some(relative.to_str()?.replace(MAIN_SEPARATOR, "/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resolved_root_is_spelled_as_cargo_spells_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = canonical(dir.path()).unwrap();
        std::fs::create_dir(root.join("src")).unwrap();
        std::fs::write(root.join("src/lib.rs"), "").unwrap();
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"spelled\"\nedition = \"2024\"\n",
        )
        .unwrap();
        let output = std::process::Command::new(env!("CARGO"))
            .args(["metadata", "--no-deps", "--offline", "--format-version=1"])
            .current_dir(&root)
            .output()
            .unwrap();
        let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(metadata["workspace_root"].as_str(), root.to_str());
        let source = metadata["packages"][0]["targets"][0]["src_path"].as_str();
        assert_eq!(
            document(Path::new(source.unwrap()).strip_prefix(&root).unwrap()).unwrap(),
            "src/lib.rs"
        );
    }
}
