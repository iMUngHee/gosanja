//! A first policy for a project: modules after its directories, and the directions between them
//! that a snapshot shows.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsString;
use std::fmt::{self, Display, Formatter};
use std::io::{self, Write as _};

use gosanja_core::validate::ReadSnapshot;
use gosanja_schema::snapshot::{Context, Layer, Role};
use gosanja_structure_graph::DEFAULT_EXCLUDED_KINDS;

use super::evaluate::evaluate;
use super::policy::{Policy, valid_name};
use super::projection::{self, Graph, Pair, constraint, layer_present};
use super::report::comparison::components;
use super::report::{Inputs, Status};
use crate::command::{Failure, Options, REFUSED, fail, tell, usage, written};
use crate::input::checked;

/// What one entry below an opened directory holds: its own files and, with a directory of the
/// same name, that directory.
#[derive(Debug, Default)]
struct Module<'a> {
    files: BTreeSet<&'a str>,
    directory: Option<&'a str>,
}

struct Direction<'a> {
    from: &'a str,
    to: &'a str,
    references: u64,
    back: u64,
}

/// The production files as modules: names in order, each with its paths.
struct Layout<'a> {
    files: usize,
    modules: Vec<(String, Vec<&'a str>)>,
    finer: Option<Finer<'a>>,
}

/// The largest directory in one module that gives several when it is opened.
struct Finer<'a> {
    directory: &'a str,
    files: usize,
    /// The directories to name for that.
    named: Vec<&'a str>,
}

/// The code of other builds, which a snapshot of one build leaves out.
#[derive(Default)]
struct LeftOut<'a> {
    builds: BTreeSet<&'a Context>,
    files: BTreeSet<&'a str>,
    /// Files of which only a part is left out.
    parts: BTreeSet<&'a str>,
}

struct Draft<'a> {
    snapshot_id: &'a str,
    left_out: LeftOut<'a>,
    layout: Layout<'a>,
    excluded_kinds: &'static [&'static str],
    /// The directions between crates that the exclusion hides.
    hidden: Vec<(&'a str, &'a str)>,
    circles: Vec<Vec<&'a str>>,
    directions: Vec<Direction<'a>>,
}

pub(super) fn run(args: &[OsString]) -> Result<(), Failure> {
    let options = Options::parse(args, &[])?;
    let [path, opened @ ..] = options.positional.as_slice() else {
        return Err(usage("expected structure draft SNAPSHOT [DIRECTORY]..."));
    };
    let opened = opened
        .iter()
        .map(|directory| directory.to_str())
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| usage("directories must be UTF-8"))?;
    let current = checked(path)?;
    let snapshot = &current.snapshot;
    can_tell_tests(snapshot)?;
    let files = production_files(snapshot);
    let mut draft = Draft {
        snapshot_id: &current.snapshot_id,
        left_out: left_out(snapshot),
        layout: layout(&files, &packaged(snapshot, &files), &opened)?,
        excluded_kinds: &[],
        hidden: Vec::new(),
        circles: Vec::new(),
        directions: Vec::new(),
    };
    // The check itself says which directions there are, so that the policy fits what it will say.
    let policy_of = |draft: &Draft<'_>| {
        Policy::parse(&draft.to_string())
            .map_err(|error| fail(REFUSED, format!("no policy fits these paths: {error}")))
    };
    let policy = policy_of(&draft)?;
    let mut graph = projection::build(snapshot.into(), &policy, &policy.rules[0], true, false);
    draft.excluded_kinds = DEFAULT_EXCLUDED_KINDS;
    let policy = policy_of(&draft)?;
    let without = projection::build(snapshot.into(), &policy, &policy.rules[0], true, false);
    let by_path = by_path(snapshot, &graph, &without);
    if by_path.inside {
        let names = by_path.between.into_iter();
        draft.hidden = names
            .map(|(from, to)| (graph.nodes[from], graph.nodes[to]))
            .collect();
        graph = without;
    } else {
        draft.excluded_kinds = &[];
    }
    let references = |pair| {
        let edge = graph.edges.get(&pair);
        edge.map_or(0, |edge| edge.counts.recorded as u64)
    };
    draft.directions = graph
        .edges
        .keys()
        .map(|&(from, to)| Direction {
            from: graph.nodes[from],
            to: graph.nodes[to],
            references: references((from, to)),
            back: references((to, from)),
        })
        .collect();
    draft.circles = components(&graph.nodes, graph.edges.keys().copied())
        .into_iter()
        .collect();
    let text = draft.to_string();
    let policy = policy_of(&draft)?;
    let inputs = Inputs {
        current: current.input(),
        previous: None,
    };
    let report = evaluate(&policy, snapshot.into(), None, None, inputs, None)?;
    let mut out = io::stdout().lock();
    written(out.write_all(text.as_bytes()).and_then(|()| out.flush()))?;
    drop(out);
    if report.status == Status::Indeterminate {
        tell(format_args!(
            "gosanja: this snapshot cannot settle every direction between the modules. `gosanja structure check` says why."
        ));
    }
    Ok(())
}

/// Without a layer that marks tests, their directions would look like those of other code.
fn can_tell_tests(snapshot: &ReadSnapshot) -> Result<(), Failure> {
    let manifest = snapshot
        .manifest
        .as_ref()
        .expect("checked snapshot has a manifest");
    for scope in &manifest.scopes {
        for layer in [Layer::Syntax, Layer::Build] {
            if !layer_present(scope, layer) {
                let name = serde_json::to_value(layer).unwrap_or_default();
                return Err(fail(
                    REFUSED,
                    format!(
                        "the {} layer of {} is missing, which says what is test code. Index again without --layers",
                        name.as_str().unwrap_or_default(),
                        scope.path
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// The directions between modules that only names on a path make.
#[derive(Default)]
struct ByPath {
    /// Whether one of them stays inside a crate.
    inside: bool,
    between: BTreeSet<Pair>,
}

/// Compares the graph of everything with the one without the kinds that a path names on the way.
fn by_path(snapshot: &ReadSnapshot, all: &Graph<'_>, without: &Graph<'_>) -> ByPath {
    let gone: HashMap<_, _> = all
        .edges
        .iter()
        .filter(|(pair, _)| !without.edges.contains_key(pair))
        .flat_map(|(&pair, edge)| edge.sites.iter().map(move |found| (found, pair)))
        .map(|(found, pair)| (std::ptr::from_ref(found.site), pair))
        .collect();
    let mut by_path = ByPath::default();
    if gone.is_empty() {
        return by_path;
    }
    let targets: HashMap<_, _> = snapshot
        .files
        .iter()
        .map(|(_, file)| (file.path.as_str(), file.targets.as_deref()))
        .collect();
    // Each target is a crate. A library and a binary can have files in common.
    let in_one_crate = |from: &str, to: &str| {
        let [from, to] = [from, to].map(|file| targets.get(file).copied().flatten());
        from.unwrap_or_default()
            .iter()
            .any(|target| to.unwrap_or_default().contains(target))
    };
    let homes: HashMap<_, _> = snapshot
        .entities
        .iter()
        .filter_map(|(_, entity)| Some((entity.key.as_str(), entity.def.as_ref()?.file.as_str())))
        .collect();
    for (_, relation) in &snapshot.relations {
        let home = homes.get(relation.to.as_str());
        for site in relation.sites.iter().flatten() {
            let Some(&pair) = gone.get(&std::ptr::from_ref(site)) else {
                continue;
            };
            if home.is_some_and(|home| in_one_crate(site.file(), home)) {
                by_path.inside = true;
            } else {
                by_path.between.insert(pair);
            }
        }
    }
    by_path
}

fn left_out(snapshot: &ReadSnapshot) -> LeftOut<'_> {
    let mut left_out = LeftOut::default();
    for (_, gap) in snapshot.gaps.iter().filter(|(_, gap)| constraint(gap)) {
        let files = match gap.range {
            Some(_) => &mut left_out.parts,
            None => &mut left_out.files,
        };
        files.extend(gap.file.as_deref());
    }
    let scopes = snapshot
        .manifest
        .iter()
        .flat_map(|manifest| &manifest.scopes);
    left_out.builds = scopes.filter_map(|scope| scope.context.as_ref()).collect();
    left_out
}

/// The files that make modules. A file without a language is only named by call evidence.
fn production_files(snapshot: &ReadSnapshot) -> BTreeSet<&str> {
    snapshot
        .files
        .iter()
        .filter(|(_, file)| file.language.is_some() && file.test.is_none())
        .map(|(_, file)| file.path.as_str())
        .collect()
}

/// The files that share their package with others, as in Go.
fn packaged<'a>(snapshot: &'a ReadSnapshot, files: &BTreeSet<&'a str>) -> BTreeSet<&'a str> {
    let mut packaged = BTreeSet::new();
    for (_, entity) in &snapshot.entities {
        if entity.role != Some(Role::Container) {
            continue;
        }
        let of_package: BTreeSet<_> = entity
            .sites()
            .filter_map(|site| files.get(site.file.as_str()).copied())
            .collect();
        if of_package.len() > 1 {
            packaged.extend(of_package);
        }
    }
    packaged
}

/// The directory above a path, with its slash, or nothing for the root.
fn parent(path: &str) -> &str {
    let path = path.strip_suffix('/').unwrap_or(path);
    &path[..path.rfind('/').map_or(0, |slash| slash + 1)]
}

/// A file, or a directory with its slash, whose parent is opened and which itself is not.
fn entry<'a>(file: &'a str, opened: &BTreeSet<&str>) -> &'a str {
    let mut entry = file;
    let mut at = file;
    while !at.is_empty() {
        at = parent(at);
        if !opened.contains(at) {
            entry = at;
        }
    }
    entry
}

fn layout<'a>(
    files: &BTreeSet<&'a str>,
    packaged: &BTreeSet<&'a str>,
    asked: &[&'a str],
) -> Result<Layout<'a>, Failure> {
    if files.is_empty() {
        return Err(fail(REFUSED, "the snapshot has no production code"));
    }
    let opened = opened(files, asked)?;
    let entries = entries(files, packaged, &opened);
    let finer = finer(files, packaged, &opened, &entries);
    let short = |path: &'a str| match &path[parent(path).len()..] {
        "" => "root",
        name => name,
    };
    let mut uses: BTreeMap<_, usize> = BTreeMap::new();
    for path in entries.keys() {
        *uses.entry(short(path)).or_default() += 1;
    }
    let mut modules: Vec<_> = entries
        .into_iter()
        .map(|(path, module)| {
            let name = match short(path) {
                name if uses[name] == 1 => name,
                _ if path.is_empty() => ".",
                _ => path,
            };
            (
                name.to_owned(),
                module.files.into_iter().chain(module.directory).collect(),
            )
        })
        .collect();
    modules.sort_unstable();
    if let Some((name, _)) = modules.iter().find(|(name, _)| !valid_name(name)) {
        let message = format!("a module cannot be called {name:?}, as a path of the snapshot is");
        return Err(fail(REFUSED, message));
    }
    Ok(Layout {
        files: files.len(),
        modules,
        finer,
    })
}

/// The modules by their paths without an extension or slash at the end.
fn entries<'a>(
    files: &BTreeSet<&'a str>,
    packaged: &BTreeSet<&'a str>,
    opened: &BTreeSet<&'a str>,
) -> BTreeMap<&'a str, Module<'a>> {
    let mut entries: BTreeMap<&str, Module<'_>> = BTreeMap::new();
    for &file in files {
        let entry = entry(file, opened);
        if entry != file {
            entries
                .entry(entry.trim_end_matches('/'))
                .or_default()
                .directory = Some(entry);
        } else if packaged.contains(file) {
            // The files of a package are one unit, called like their directory.
            let directory = parent(file).trim_end_matches('/');
            entries.entry(directory).or_default().files.insert(file);
        } else {
            let end = file.rfind('.').filter(|&dot| dot > parent(file).len());
            let stem = &file[..end.unwrap_or(file.len())];
            entries.entry(stem).or_default().files.insert(file);
        }
    }
    entries
}

fn finer<'a>(
    files: &BTreeSet<&'a str>,
    packaged: &BTreeSet<&'a str>,
    opened: &BTreeSet<&'a str>,
    modules: &BTreeMap<&'a str, Module<'a>>,
) -> Option<Finer<'a>> {
    let mut inside: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for &file in files {
        inside.entry(entry(file, opened)).or_default().insert(file);
    }
    let mut directories: Vec<_> = inside.into_iter().collect();
    directories.sort_by_key(|(_, files)| Reverse(files.len()));
    directories.into_iter().find_map(|(directory, files)| {
        let module = modules.get(directory.trim_end_matches('/'))?;
        let together = &files | &module.files;
        let mut opened = opened.clone();
        let mut at = directory;
        // Opening a package, or a directory with one entry, leaves one module.
        loop {
            opened.insert(at);
            let cut = entries(&together, packaged, &opened);
            if cut.len() > 1 {
                break;
            }
            at = cut.into_values().find_map(|module| module.directory)?;
        }
        // A directory opens those around it.
        let around = |outer: &str| {
            let mut others = opened.iter();
            others.any(|other| *other != outer && other.starts_with(outer))
        };
        let deepest = opened.iter().filter(|outer| !around(outer));
        Some(Finer {
            directory,
            files: files.len(),
            named: deepest.map(|path| path.trim_end_matches('/')).collect(),
        })
    })
}

/// The directories whose entries become modules. A path is in the set with the slash at its end,
/// the root as nothing.
fn opened<'a>(files: &BTreeSet<&'a str>, asked: &[&'a str]) -> Result<BTreeSet<&'a str>, Failure> {
    let mut opened = BTreeSet::from([""]);
    for &directory in asked {
        let path = directory.strip_prefix("./").unwrap_or(directory);
        let path = path.trim_end_matches('/');
        let inside = files.iter().find_map(|file| {
            let rest = file.strip_prefix(path)?;
            rest.starts_with('/').then(|| &file[..=path.len()])
        });
        let mut at = match inside {
            Some(inside) => inside,
            None if path.is_empty() || path == "." => continue,
            None => {
                return Err(fail(
                    REFUSED,
                    format!("no production code of the snapshot is in {directory}"),
                ));
            }
        };
        while !at.is_empty() {
            opened.insert(at);
            at = parent(at);
        }
    }
    while asked.is_empty() {
        let mut sizes: BTreeMap<&str, usize> = BTreeMap::new();
        for &file in files {
            *sizes.entry(entry(file, &opened)).or_default() += 1;
        }
        let largest = sizes
            .into_iter()
            .find(|&(entry, size)| entry.ends_with('/') && size * 2 > files.len());
        match largest {
            Some((entry, _)) => opened.insert(entry),
            None => break,
        };
    }
    Ok(opened)
}

/// A TOML string. The escapes of JSON are among those of TOML, which also wants one for DEL.
fn quoted(text: &str) -> String {
    serde_json::Value::from(text)
        .to_string()
        .replace('\u{7f}', "\\u007f")
}

/// A character that needs no quotes, neither in a comment nor in a shell.
fn usual(c: char) -> bool {
    c.is_alphanumeric() || "_-./@+".contains(c)
}

/// A name or path in a comment, where it must not end the line.
fn plain(text: &str) -> String {
    if text.chars().all(usual) {
        text.to_owned()
    } else {
        quoted(text)
    }
}

/// A path as an argument that every POSIX shell passes on unchanged, or nothing for one that
/// cannot stand on a line.
fn argument(path: &str) -> Option<String> {
    if path.chars().any(char::is_control) {
        return None;
    }
    let option = if path.starts_with('-') { "./" } else { "" };
    Some(if path.chars().all(usual) {
        format!("{option}{path}")
    } else {
        format!("'{option}{}'", path.replace('\'', r"'\''"))
    })
}

fn listed<T>(items: impl IntoIterator<Item = T>, text: impl Fn(T) -> String, by: &str) -> String {
    items.into_iter().map(text).collect::<Vec<_>>().join(by)
}

fn counted(number: u64, thing: &str) -> String {
    match number {
        1 => format!("1 {thing}"),
        _ => format!("{number} {thing}s"),
    }
}

impl Display for LeftOut<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let whole = self.files.len() as u64;
        let parts = self.parts.len() as u64;
        let what = match (whole, parts) {
            (0, 0) => return Ok(()),
            (_, 0) => counted(whole, "file"),
            (0, _) => format!("parts of {}", counted(parts, "file")),
            _ => format!("{} and parts of {parts} more", counted(whole, "file")),
        };
        if !self.builds.is_empty() {
            let builds = listed(&self.builds, ToString::to_string, "; ");
            writeln!(f, "# The snapshot is of this build: {builds}.")?;
        }
        write!(
            f,
            "# Left out for other builds, tests included: {what}. The check does not see a direction\n\
             # that only they have.\n\
             selected-builds-only = true\n"
        )
    }
}

impl Display for Draft<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "# Drafted by gosanja {} from snapshot {}.",
            env!("CARGO_PKG_VERSION"),
            self.snapshot_id
        )?;
        f.write_str(
            "# The rule allows the directions that the snapshot shows. Remove a line to forbid one.\n\
             # A direction without a line fails `gosanja structure check`, and a new file outside every\n\
             # module fails `gosanja structure review`. Tests are left out.\n",
        )?;
        if let Some(finer) = &self.layout.finer {
            write!(
                f,
                "# {} has {} of the {} files and is not cut into modules.",
                plain(finer.directory),
                finer.files,
                self.layout.files
            )?;
            let named = finer.named.iter().map(|path| argument(path));
            if let Some(named) = named.collect::<Option<Vec<_>>>() {
                write!(
                    f,
                    " This cuts it:\n#   gosanja structure draft SNAPSHOT {}",
                    named.join(" ")
                )?;
            }
            writeln!(f)?;
        }
        f.write_str("format-version = 1\n\n[scope]\ninclude = [\".\"]\n")?;
        self.left_out.fmt(f)?;
        for (name, paths) in &self.layout.modules {
            write!(
                f,
                "\n[[module]]\nname = {}\npaths = [{}]\n",
                quoted(name),
                listed(paths, |path| quoted(path), ", ")
            )?;
        }
        f.write_str("\n[[rule]]\n")?;
        for circle in &self.circles {
            writeln!(
                f,
                "# These {} modules depend on each other in a circle: {}.",
                circle.len(),
                listed(circle, |name| plain(name), ", ")
            )?;
        }
        f.write_str(
            "name = \"directions\"\nkind = \"allowed-dependencies\"\ngroup-by = \"module\"\n\
             exclude-tests = true\n",
        )?;
        if !self.excluded_kinds.is_empty() {
            writeln!(
                f,
                "# The names on the path to an item make no direction. The item itself does. The check does not see\n\
                 # `use order::*` or the use of a module that only re-exports the item.\n\
                 exclude-target-kinds = [{}]",
                listed(self.excluded_kinds, |kind| quoted(kind), ", ")
            )?;
        }
        if !self.hidden.is_empty() {
            let arrow = |(from, to): &(&str, &str)| format!("{} -> {}", plain(from), plain(to));
            writeln!(
                f,
                "# Nor does it see these directions between crates, which only such names show:\n\
                 # {}.",
                listed(&self.hidden, arrow, ", ")
            )?;
        }
        f.write_str("allowed = [\n")?;
        for direction in &self.directions {
            write!(
                f,
                "  {{ from = {}, to = {} }}, # {}",
                quoted(direction.from),
                quoted(direction.to),
                counted(direction.references, "reference")
            )?;
            match direction.back {
                0 => writeln!(f)?,
                back => writeln!(f, ", {back} the other way")?,
            }
        }
        f.write_str("]\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut<'a>(files: &[&'a str], asked: &[&'a str]) -> Layout<'a> {
        let files = files.iter().copied().collect();
        layout(&files, &BTreeSet::new(), asked).unwrap_or_else(|_| panic!("no layout"))
    }

    fn told<'a>(finer: Option<&Finer<'a>>) -> Option<(&'a str, usize, Vec<&'a str>)> {
        finer.map(|finer| (finer.directory, finer.files, finer.named.clone()))
    }

    fn names<'a>(layout: &'a Layout<'_>) -> Vec<&'a str> {
        layout
            .modules
            .iter()
            .map(|(name, _)| name.as_str())
            .collect()
    }

    #[test]
    fn a_directory_is_opened_from_the_first_file_above_half() {
        let mut files = vec!["a/1.rs", "a/2.rs", "b/3.rs", "b/4.rs"];
        let half = cut(&files, &[]);
        assert_eq!(names(&half), ["a", "b"]);
        assert_eq!(told(half.finer.as_ref()), Some(("a/", 2, vec!["a"])));
        files.push("a/5.rs");
        let more = cut(&files, &[]);
        assert_eq!(names(&more), ["1", "2", "5", "b"]);
        assert_eq!(told(more.finer.as_ref()), Some(("b/", 2, vec!["a", "b"])));
    }

    #[test]
    fn named_directories_replace_the_choice() {
        let files = ["a/1.rs", "a/2.rs", "a/3.rs", "b/c/4.rs", "b/5.rs"];
        let named = cut(&files, &["./b/"]);
        assert_eq!(names(&named), ["5", "a", "c"]);
        assert_eq!(told(named.finer.as_ref()), Some(("a/", 3, vec!["a", "b"])));
        assert_eq!(names(&cut(&files, &["."])), ["a", "b"]);
    }

    #[test]
    fn one_file_is_one_module() {
        let one = cut(&["src/deep/only.rs"], &[]);
        assert_eq!(names(&one), ["only"]);
        assert_eq!(told(one.finer.as_ref()), None);
    }

    #[test]
    fn the_finer_cut_has_more_modules() {
        let few = ["z/1.rs", "z/2.rs"];
        for (whole, named) in [
            // One entry leads on to what is in it.
            (&["a/b/c/1.rs", "a/b/c/2.rs", "a/b/c/3.rs"][..], "a/b/c"),
            (&["a/b/1.rs", "a/b/x/2.rs", "a/b/x/3.rs"], "a/b"),
            (&["a/x.ts", "a/x/1.ts", "a/x/2.ts"], "a/x"),
            // The file beside the directory is no longer in one module with it.
            (&["a.ts", "a/x.ts", "a/x.tsx", "a/x.css"], "a"),
            // Nothing in the larger directory can be told apart.
            (&["a/x.ts", "a/x.tsx", "a/x.css"], "z"),
            (&["a/b/x.ts", "a/b/x.tsx", "a/b/x.css"], "z"),
        ] {
            let files = [whole, &few, &["1.rs", "2.rs", "3.rs"]].concat();
            let first = cut(&files, &[]);
            let finer = first.finer.as_ref().expect("a finer cut");
            assert_eq!(finer.named, [named]);
            assert!(cut(&files, &finer.named).modules.len() > first.modules.len());
        }
        let files = BTreeSet::from(["a/1.go", "a/2.go", "a/3.go", "b/1.go", "b/c/2.go"]);
        let package = BTreeSet::from(["a/1.go", "a/2.go", "a/3.go"]);
        let root = BTreeSet::from([""]);
        let finer = |files| super::finer(files, &package, &root, &entries(files, &package, &root));
        let beside = finer(&files);
        assert_eq!(told(beside.as_ref()), Some(("b/", 2, vec!["b"])));
        assert_eq!(told(finer(&package).as_ref()), None);
    }

    #[test]
    fn what_other_builds_have_is_counted() {
        for (files, parts, what) in [
            (
                &["a", "b"][..],
                &[][..],
                "# Left out for other builds, tests included: 2 files.",
            ),
            (
                &[],
                &["c"],
                "# Left out for other builds, tests included: parts of 1 file.",
            ),
            (
                &["a"],
                &["c", "d"],
                "# Left out for other builds, tests included: 1 file and parts of 2 more.",
            ),
        ] {
            let left_out = LeftOut {
                files: files.iter().copied().collect(),
                parts: parts.iter().copied().collect(),
                ..LeftOut::default()
            };
            let text = left_out.to_string();
            assert!(text.starts_with(what), "{text}");
        }
        assert_eq!(LeftOut::default().to_string(), "");
    }

    #[test]
    fn no_name_ends_a_line() {
        assert_eq!(plain("src/한글.rs"), "src/한글.rs");
        assert_eq!(plain("a b"), "\"a b\"");
        assert_eq!(quoted("a\n\u{7f}\""), "\"a\\n\\u007f\\\"\"");
    }
}
