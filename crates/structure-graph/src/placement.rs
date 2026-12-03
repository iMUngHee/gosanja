use std::collections::BTreeSet;

/// Assigns one file or a path prefix to a module within a cluster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleRule {
    pub path: String,
    pub prefix: bool,
    pub module: String,
    pub cluster: String,
}

/// A rule uses an invalid path, has an empty module or cluster, or duplicates a match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidRule;

/// Validated path rules in match order.
#[derive(Debug)]
pub struct Placement<'a> {
    rules: Vec<&'a ModuleRule>,
}

impl<'a> Placement<'a> {
    /// Prepares rules with more specific paths first and exact matches before prefixes.
    ///
    /// # Errors
    ///
    /// Returns `InvalidRule` when a rule is invalid or duplicates another rule's match.
    pub fn new(
        rules: &'a [ModuleRule],
        valid_path: impl Fn(&str) -> bool,
    ) -> Result<Self, InvalidRule> {
        let mut paths = BTreeSet::new();
        let mut rules: Vec<_> = rules.iter().collect();
        for rule in &rules {
            if (rule.path != "." && !valid_path(&rule.path))
                || rule.module.is_empty()
                || rule.cluster.is_empty()
                || !paths.insert((&rule.path, rule.prefix))
            {
                return Err(InvalidRule);
            }
        }
        rules.sort_unstable_by_key(|rule| {
            let length = if rule.path == "." { 0 } else { rule.path.len() };
            (std::cmp::Reverse(length), rule.prefix)
        });
        Ok(Self { rules })
    }

    /// Places a file in a `(cluster, module)` pair. The default module is its parent directory.
    #[must_use]
    pub fn module<'b>(&'b self, path: &'b str, default_cluster: &'b str) -> (&'b str, &'b str) {
        if let Some(rule) = self.rules.iter().find(|rule| {
            path == rule.path
                || (rule.prefix
                    && (rule.path == "."
                        || path
                            .strip_prefix(&rule.path)
                            .is_some_and(|rest| rest.starts_with('/'))))
        }) {
            (&rule.cluster, &rule.module)
        } else {
            let parent = path.rsplit_once('/').map_or(".", |(dir, _)| dir);
            (default_cluster, parent)
        }
    }
}
