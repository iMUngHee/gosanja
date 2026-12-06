//! Identity shared by composite snapshot writers and readers.

/// Encodes a declared adapter and its project-relative root as one scope ID.
///
/// Adapter names cannot contain `@`, so the first `@` separates the
/// adapter name from the original path, including any `@` in that path.
#[must_use]
pub fn scope_id(path: &str, adapter: &str) -> String {
    format!("{adapter}@{path}")
}

/// Prefixes a producer-local entity, external or target key with its scope ID.
///
/// The length counts UTF-8 bytes and avoids ambiguity even if paths and local
/// keys contain colons. This encoding is used only in composite snapshots.
#[must_use]
pub fn scoped_key(scope: &str, local: &str) -> String {
    format!("scope:{}:{scope}:{local}", scope.len())
}

/// Returns the scope ID and untouched local key from a canonical composite key.
#[must_use]
pub fn split_scoped_key(key: &str) -> Option<(&str, &str)> {
    let (length, rest) = key.strip_prefix("scope:")?.split_once(':')?;
    if length.starts_with('0') || !length.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let length = length.parse::<usize>().ok()?;
    let (scope, local) = rest.split_at_checked(length)?;
    let local = local.strip_prefix(':')?;
    if scope.is_empty() || local.is_empty() {
        return None;
    }
    Some((scope, local))
}

/// Whether a project-relative file path is below a declared scope root.
#[must_use]
pub fn scope_contains_file(scope: &str, file: &str) -> bool {
    scope == "."
        || file
            .strip_prefix(scope)
            .and_then(|rest| rest.strip_prefix('/'))
            .is_some_and(|rest| !rest.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_keys_keep_producer_and_local_identity_when_paths_contain_delimiters() {
        let file_scope = scope_id("packages/타입@draw", "typescript");
        let local = "npm:draw:f().@version~2";
        let key = scoped_key(&file_scope, local);
        assert_eq!(split_scoped_key(&key), Some((file_scope.as_str(), local)));
        let other = scope_id("packages/타입@draw", "other");
        assert_ne!(key, scoped_key(&other, local));
        assert_eq!(file_scope, "typescript@packages/타입@draw");
    }

    #[test]
    fn only_canonical_nonempty_frames_are_admitted() {
        for key in [
            "npm:draw:f().",
            "scope:03:abc:local",
            "scope:+3:abc:local",
            "scope:1:값:local",
            "scope:3:abc:",
            "scope:3:abc",
            "scope:0::local",
            "scope:99999:abc:local",
        ] {
            assert_eq!(split_scoped_key(key), None, "{key}");
        }
    }

    #[test]
    fn file_membership_uses_a_directory_boundary() {
        assert!(scope_contains_file(".", "tool/a.go"));
        assert!(scope_contains_file("tool", "tool/nested/a.go"));
        assert!(!scope_contains_file("tool", "toolbox/a.go"));
        assert!(!scope_contains_file("tool", "tool"));
    }
}
