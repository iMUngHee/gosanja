//! The names of definitions.
//!
//! A symbol names a definition's package, the Cargo target that compiles it and its path in
//! that target. rust-analyzer says what a definition's crate and path are; how a symbol
//! names the target is decided here.

use ra_ap_hir::{Crate, Module, attach_db};
use ra_ap_ide::{FileId, Moniker, MonikerDescriptorKind, MonikerIdentifier, RootDatabase};
use ra_ap_ide_db::base_db::CrateOrigin;
use rustc_hash::FxHashMap;
use scip::types::{Descriptor, Package, Symbol, descriptor::Suffix};

use super::scope::SplitScope;
use crate::target::{Target, namespace, normalize_kind, shared};

/// A package's name and version.
type PackageId = (String, Option<String>);

/// One crate's use of a file.
struct Place {
    package: PackageId,
    target: Target,
    /// The path from the crate's root of the module that the file is or is written into.
    module: Vec<String>,
    /// Whether the file is written into the module with `include!`.
    included: bool,
}

impl Place {
    /// Orders the uses of a file, whose definitions are named after the first.
    fn rank(&self) -> impl Ord + '_ {
        (self.included, self.target.rank(), &self.module)
    }

    fn holds(&self, path: &[Descriptor]) -> bool {
        self.module.len() <= path.len()
            && self
                .module
                .iter()
                .zip(path)
                .all(|(name, descriptor)| *descriptor == namespace(name))
    }
}

/// Names the definitions of one loaded project.
pub(super) struct Names<'a> {
    split: &'a SplitScope,
    /// The targets of the project's own crates, by their packages and by the names that
    /// monikers give them, which are the crates' and have `_` for `-`. Two targets of a
    /// package can differ in that alone.
    targets: FxHashMap<(PackageId, Target), Vec<Target>>,
    /// The files that the project's own crates compile.
    places: FxHashMap<FileId, Vec<Place>>,
}

impl<'a> Names<'a> {
    /// Reads which targets compile which file. That is asked of the crates and not of the
    /// references met while indexing, so that a definition's name does not depend on who
    /// uses it or on how the project is cut into parts.
    pub(super) fn read(db: &RootDatabase, split: &'a SplitScope) -> Self {
        let mut names = Self {
            split,
            targets: FxHashMap::default(),
            places: FxHashMap::default(),
        };
        attach_db(db, || {
            for krate in Crate::all(db) {
                names.enter(db, krate);
            }
        });
        names
    }

    fn enter(&mut self, db: &RootDatabase, krate: Crate) {
        let CrateOrigin::Local { name, .. } = krate.origin(db) else {
            return;
        };
        let Some(display) = krate.display_name(db) else {
            return;
        };
        let package = name.unwrap_or_else(|| display.canonical_name().to_owned());
        let Some(kind) = krate
            .target_kind(db)
            .as_cargo_target()
            .and_then(|kind| normalize_kind(&[kind]))
        else {
            return;
        };
        let (package, unit) = self.published(package.as_str());
        let target = unit
            .cloned()
            .unwrap_or_else(|| Target::new(kind, display.canonical_name().as_str()));
        let package = (package.to_owned(), krate.version(db));
        let written = Target::new(kind, &display.crate_name().to_string());
        let named = self.targets.entry((package.clone(), written)).or_default();
        if !named.contains(&target) {
            named.push(target.clone());
        }
        for module in krate.modules(db) {
            let own = module.as_source_file_id(db).map(|file| (file, false));
            let included = module.included_files(db).map(|file| (file, true));
            for (file, included) in own.into_iter().chain(included) {
                self.places
                    .entry(file.file_id(db))
                    .or_default()
                    .push(Place {
                        package: package.clone(),
                        target: target.clone(),
                        module: path(db, module),
                        included,
                    });
            }
        }
    }

    /// The package a crate's symbols are published under and, for a unit of a split index,
    /// its target, which the crate graph does not hold.
    fn published<'n>(&'n self, package: &'n str) -> (&'n str, Option<&'n Target>) {
        self.split
            .units
            .get(package)
            .map_or((package, None), |unit| (&unit.package, Some(&unit.target)))
    }

    /// The symbol of the definition `moniker` stands for, whose name is written in `file`.
    pub(super) fn symbol(&self, moniker: &Moniker, file: Option<FileId>) -> Symbol {
        let package = &moniker.package_information;
        let (published, unit) = self.published(&package.name);
        let written = descriptors(&moniker.identifier);
        let (compiled, path) = target_and_path(&written);
        let published = (published.to_owned(), package.version.clone());
        let places: Vec<&Place> = file
            .and_then(|file| self.places.get(&file))
            .into_iter()
            .flatten()
            .filter(|place| place.package == published)
            .collect();
        let mut module: &[String] = &[];
        let mut path = path;
        let target = if let Some(compiled) = compiled {
            let target = unit
                .or_else(|| {
                    let named = self.targets.get(&(published, compiled.clone()))?;
                    let in_file =
                        |target: &&Target| places.iter().any(|place| place.target == **target);
                    named.iter().find(in_file).or(named.first())
                })
                .cloned()
                .unwrap_or(compiled);
            let own = places
                .iter()
                .filter(|place| place.target == target && place.holds(path))
                .max_by_key(|place| place.module.len());
            let name = own.and_then(|own| {
                path = &path[own.module.len()..];
                places.iter().min_by_key(|place| place.rank())
            });
            name.map_or(Some(target), |name| {
                module = &name.module;
                places
                    .iter()
                    .all(|place| place.target == name.target || place.module != name.module)
                    .then(|| name.target.clone())
            })
        } else {
            // rust-analyzer names an item of an `extern` block by its own name alone, without
            // the target and the modules it is in, so only the file can tell.
            match places.split_first() {
                None => Some(unit.cloned().unwrap_or_else(|| Target::new("lib", ""))),
                Some((first, rest)) => rest
                    .iter()
                    .all(|place| place.target == first.target)
                    .then(|| first.target.clone()),
            }
        };
        let mut descriptors = target.map_or_else(
            || shared(module.is_empty() && path.is_empty()),
            |target| target.descriptors().collect(),
        );
        descriptors.extend(module.iter().map(|name| namespace(name)));
        descriptors.extend_from_slice(path);
        Symbol {
            scheme: "rust-analyzer".into(),
            package: Some(Package {
                manager: "cargo".to_owned(),
                name: package.name.clone(),
                version: package.version.clone().unwrap_or_else(|| ".".to_owned()),
                ..Package::default()
            })
            .into(),
            descriptors,
            ..Symbol::default()
        }
    }
}

/// The names of the modules from the crate's root to `module`, as monikers write them.
fn path(db: &RootDatabase, module: Module) -> Vec<String> {
    let edition = module.krate(db).edition(db);
    let mut path: Vec<_> = module
        .path_to_root(db)
        .into_iter()
        .filter_map(|module| module.name(db))
        .map(|name| name.display(db, edition).to_string())
        .collect();
    path.reverse();
    path
}

/// The target rust-analyzer puts in front of a definition's path, and the path.
fn target_and_path(description: &[Descriptor]) -> (Option<Target>, &[Descriptor]) {
    if let [kind, path @ ..] = description
        && kind.suffix == Suffix::Namespace.into()
        && let Some(word) = normalize_kind(&[&kind.name])
    {
        let unnamed = Target::new(word, "");
        if !unnamed.is_named() {
            return (Some(unnamed), path);
        }
        if let [name, path @ ..] = path {
            return (Some(Target::new(word, &name.name)), path);
        }
    }
    (None, description)
}

/// A definition's names from the outermost in, as rust-analyzer gives them.
fn descriptors(identifier: &MonikerIdentifier) -> Vec<Descriptor> {
    identifier
        .description
        .iter()
        .map(|descriptor| Descriptor {
            name: descriptor.name.clone(),
            suffix: match descriptor.desc {
                MonikerDescriptorKind::Namespace => Suffix::Namespace,
                MonikerDescriptorKind::Type => Suffix::Type,
                MonikerDescriptorKind::Term => Suffix::Term,
                MonikerDescriptorKind::Method => Suffix::Method,
                MonikerDescriptorKind::TypeParameter => Suffix::TypeParameter,
                MonikerDescriptorKind::Parameter => Suffix::Parameter,
                MonikerDescriptorKind::Macro => Suffix::Macro,
                MonikerDescriptorKind::Meta => Suffix::Meta,
            }
            .into(),
            ..Descriptor::default()
        })
        .collect()
}
