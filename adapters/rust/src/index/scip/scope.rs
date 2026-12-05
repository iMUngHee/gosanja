use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ra_ap_vfs::AbsPath;
use scip::types::Metadata;

/// The names and files that retain their identities when the split index is restored.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SplitScope {
    pub package_names: BTreeMap<String, String>,
    pub documents: BTreeMap<String, BTreeSet<PathBuf>>,
}

impl SplitScope {
    pub(super) fn canonical<'a>(&self, raw: &'a str) -> Cow<'a, str> {
        let mut fields = raw.splitn(4, ' ');
        if let (Some("rust-analyzer"), Some("cargo"), Some(name), Some(tail)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
            && let Some(package) = self.package_names.get(name)
        {
            return Cow::Owned(format!("rust-analyzer cargo {package} {tail}"));
        }
        Cow::Borrowed(raw)
    }

    pub(super) fn publishes(&self, root: &AbsPath, path: &str) -> bool {
        if self.documents.is_empty() {
            return true;
        }
        let Some((unit, written)) = path.split_once('/') else {
            return false;
        };
        let root = Path::new(root.as_str());
        self.documents.get(unit).is_some_and(|files| {
            root.join(written).canonicalize().is_ok_and(|path| {
                path.strip_prefix(root)
                    .is_ok_and(|path| files.contains(path))
            })
        })
    }
}

#[derive(Debug)]
pub struct Options<'a> {
    pub metadata: Metadata,
    pub split: &'a SplitScope,
}
