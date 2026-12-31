//! Cargo targets and how the symbols of their definitions name them.

use scip::types::{Descriptor, descriptor::Suffix};

/// What stands in a symbol for the targets when several compile the definition. No kind of
/// Cargo target is called so.
const SHARED: &str = "shared";

/// The root module that several targets share. It is not named by [`SHARED`] alone, which
/// would make it the container of every shared module, those of other targets too.
const ROOT: &str = "crate";

/// A Cargo target of a package, as a symbol names it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Target {
    kind: String,
    /// The name Cargo gives it; absent for a library, a procedural macro and a build script,
    /// of which a package has one.
    name: Option<String>,
}

impl Target {
    /// `kind` is a word of [`normalize_kind`].
    #[must_use]
    pub fn new(kind: &str, name: &str) -> Self {
        Self {
            kind: kind.to_owned(),
            name: (!matches!(kind, "lib" | "proc-macro" | "build")).then(|| name.to_owned()),
        }
    }

    /// Orders the targets that have a file, the one it is most likely written for first.
    pub(crate) fn rank(&self) -> impl Ord + '_ {
        let kinds = [
            "lib",
            "proc-macro",
            "bin",
            "test",
            "bench",
            "example",
            "build",
        ];
        (kinds.iter().position(|kind| *kind == self.kind), &self.name)
    }

    /// Whether a package can have several targets of the kind, told apart by their names.
    pub(crate) fn is_named(&self) -> bool {
        self.name.is_some()
    }

    /// What a symbol of the target starts with. Alone it is the symbol of the root module.
    pub(crate) fn descriptors(&self) -> impl Iterator<Item = Descriptor> {
        std::iter::once(&self.kind)
            .chain(&self.name)
            .map(|name| namespace(name))
    }

    /// Whether `symbol` is the root module of this target or one it shares.
    #[must_use]
    pub fn has_root(&self, symbol: &str) -> bool {
        scip::symbol::parse_symbol(symbol).is_ok_and(|symbol| {
            symbol.descriptors.iter().cloned().eq(self.descriptors())
                || symbol.descriptors == shared(true)
        })
    }
}

/// What the symbol of a definition starts with that several targets compile; for their common
/// root module, the whole symbol.
pub(crate) fn shared(root: bool) -> Vec<Descriptor> {
    let mut descriptors = vec![namespace(SHARED)];
    if root {
        descriptors.push(namespace(ROOT));
    }
    descriptors
}

pub(crate) fn namespace(name: &str) -> Descriptor {
    Descriptor {
        name: name.to_owned(),
        suffix: Suffix::Namespace.into(),
        ..Descriptor::default()
    }
}

/// Cargo may report several library crate types for one target.
#[must_use]
pub fn normalize_kind(kinds: &[&str]) -> Option<&'static str> {
    match kinds {
        ["custom-build"] => Some("build"),
        ["proc-macro"] => Some("proc-macro"),
        ["bin"] => Some("bin"),
        ["test"] => Some("test"),
        ["bench"] => Some("bench"),
        ["example"] => Some("example"),
        _ if !kinds.is_empty()
            && kinds
                .iter()
                .all(|kind| matches!(*kind, "lib" | "rlib" | "dylib" | "cdylib" | "staticlib")) =>
        {
            Some("lib")
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_library_comes_first_and_a_build_script_last() {
        let ordered = [
            ("lib", "z"),
            ("proc-macro", "z"),
            ("bin", "a"),
            ("bin", "b"),
            ("test", "a"),
            ("bench", "a"),
            ("example", "a"),
            ("build", "a"),
        ]
        .map(|(kind, name)| Target::new(kind, name));
        assert!(ordered.is_sorted_by(|one, next| one.rank() < next.rank()));
    }
}
