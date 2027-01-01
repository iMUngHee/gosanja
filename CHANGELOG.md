# Changelog

Changes to gosanja and to its interfaces. The interfaces are versioned separately from the
release; see [spec/README.md](spec/README.md). While an interface's major version is 0, a minor
change may break compatibility, and an entry here says so when it does.

## Unreleased

- The viewer opens Map and direct comparisons without classified tests.
  Links with an explicit test setting retain it.
- With a verified module policy, Layer map lets readers select a group
  of modules and inspect references across its boundary.

## 0.17.0

Start a question at a file, follow the responsibilities around it with
`gosanja context`, and open the supporting source in the viewer. Existing
snapshots still work. A verified structure report adds module names and
descriptions. See [the feature workflow](docs/impact.md#following-a-feature)
and [sharing a discussion](viewer/README.md#discuss-a-feature).

Gosanja and the Rust adapter are 0.17.0, the Go adapter 0.5.0 and the
TypeScript adapter 0.6.0. The adapter contract remains 0.9. The snapshot,
source set, bundle, diff and structure report formats are unchanged.

- `gosanja context` follows a feature across one or more definitions or files.
  It shows paths to read and separates uses within the selection from its
  users, dependencies and tests. It groups them by verified module when
  available and by folder otherwise, keeping files visible within a group.

- The web viewer opens a bundled Rust example directly on the dependency
  between two files, with the selected file's source beside the map.
  On narrow screens the map and the source each use the full panel width.

- The viewer can follow a question through a sequence of source locations.
  Use `npm run discussion` in the built web viewer to export the notes,
  a packed snapshot and the viewer together. The notes belong to that
  exact snapshot. The export can contain the original source files.

- The map no longer starts as one closed card when a folder holds everything. It opens that
  folder, as does the small map in Summary, and a bookmark keeps it closed once you collapse
  it. With nothing selected, the panel beside the map lists the largest dependencies and the
  files most others depend on, counted under the test and role filters. The whole snapshot
  has no empty Definitions, Incoming and Outgoing tabs.

- A folder or module in the web viewer opens on Overview, with its role, the modules or
  folders that use it and the ones it depends on. Each opens onto the definitions used and
  their lines. A file links up to the module that owns it, or to its folder when no module
  does. The source of a selected folder or module is now the second tab. A map of modules
  starts with the list of them and their roles.

## 0.16.0

`gosanja index` maps Svelte and Astro components with the TypeScript
adapter, and the calls that the Go compiler made direct with the Go
adapter. `gosanja impact` follows a function through the components that
use it, and the viewer colors their source.

Components are new files of the map. Index a project that has some again
before comparing its snapshots, and see whether its structure policy
covers them. Other projects have nothing to change. A Go module takes
longer to index, because the new layer compiles it;
`--layers base,syntax,build` leaves the layer out.

Gosanja and the Rust adapter are 0.16.0, the Go adapter 0.5.0 and the
TypeScript adapter 0.6.0. The adapter contract remains 0.9. The
snapshot, source set, bundle, diff and structure report formats are
unchanged.

### What a change can affect

- `gosanja impact` follows code outside every definition where other code takes its file as a
  value, as `<Card>` does with a component. It then reaches the components that render the
  ones that use a function, and counts them by file beside the definitions of each step. Before,
  such a file was named and nothing was followed from it. See
  [reading the answer](docs/impact.md#reading-the-answer).

### Adapters

- The TypeScript adapter maps `.svelte` components: definitions and references of the script
  and of the markup, each at its place in the component. An import and a tag refer to the
  component, and an attribute to the prop it sets, so `gosanja impact` on a function finds the
  components that use it. Before, each component was a `skipped-file` gap with the code
  `unsupported-document`. Markup that holds code is an `opaque-region` gap of the syntax
  layer, since calls in it are not read. A component that does not transform is a gap with
  the code `component-transform-failed`, and one with a place that cannot be told apart from
  another has the code `component-mapping-ambiguous`. See
  [components](docs/adapters/typescript.md#components). Index a project with Svelte again
  before comparing snapshots, since its components are new files of the map.
- The adapter maps `.astro` components in the same way: the frontmatter, the expressions of
  the template and the `<script>` tags that Astro bundles. A page that renders a Svelte
  component refers to that component and its props. Before, the files that a configuration
  selects as `.astro` were not read and left no gap. See
  [components](docs/adapters/typescript.md#components).
- An import that a component cannot resolve is an `unresolved-module` gap, as in other files.
- References to Svelte in a project with components go to the Svelte that the project has
  installed. Without one, `import … from "svelte"` is an `unresolved-module` gap. Before, it
  went to the copy that the adapter brings.
- The adapter reports scip-typescript `0.6.2+gosanja.23`, and names `svelte2tsx` or `astro2tsx`
  among the tools of a project with components.
- The Go adapter has a calls layer. It compiles the module's packages without their tests and
  reports each call that the Go compiler made direct, where a written call on the same line
  confirms it. Calls through an interface or a function value, and of a function that the
  runtime starts for `go f()` or `defer f()`, get a `skipped-file` gap with the code
  `indirect-call` and no target. The snapshot names the build that the calls were seen in.
  See [what the calls layer reports](docs/adapters/go.md#what-the-calls-layer-reports).
- A run of `gosanja index` on a Go module without `--layers` asks for that layer too, and takes
  longer because it compiles: 22.5 seconds instead of 3.4 for hugo with 8 processors.
  `--layers base,syntax,build` leaves it out, and `--cache <dir>` keeps the compiled packages for
  the next run. `gosanja diff` compares direct calls only between snapshots that both have the
  layer, so index the older version of a module again before comparing them.

### Viewer

- The source of `.svelte` and `.astro` components is colored: scripts, expressions, element and
  component names, attribute values and comments.

## 0.15.0

`gosanja index` now says how many parts of a mixed project its adapter
did not read, and how to map them together. A check of cycles between
packages names the reference that it could not resolve.

A Rust project whose index failed with `proc-macro-server-unavailable`
because of a macro crate that Cargo does not build can now be mapped.
A project that uses Gosanja has nothing to change. Index a TypeScript
project again to correct references through a default held in a
constant.

Gosanja and the Rust adapter are 0.15.0, the Go adapter 0.4.1 and the
TypeScript adapter 0.5.1. The adapter contract remains 0.9. The
snapshot, source set, bundle, diff and structure report formats are
unchanged.

### Mixed projects

- `gosanja index --root <project>` says how many projects below the root other
  installed adapters would read, where one of them is, and which `--scope`
  options map several together. Before, a repository with a `Cargo.toml` at its
  root and a web application in a folder gave a map of the Rust part and did not
  mention the other. See [one adapter](docs/adapters.md#one-adapter).
- The refusal for a root without a marker file says the same about the folders
  that have one. The refusal for a root that several adapters recognise shows
  the `--scope` options for it.

### Checks of cycles

- The report of a `no-cycles` rule for workspace packages names references to
  another package that could not be resolved, with the reason
  `unresolved-external-reference`, the first place in the source and their
  number. It does so for each direction that is not observed, also when the
  check passes. Before, a report could say that such a direction is held and
  not why.
- `held.pairs` in the report of a `no-cycles` rule leaves out the directions
  that are already observed. They hid the ones that could close a cycle.

### Adapters

- The TypeScript adapter keeps the property of a supplied object separate from
  the same property of a default held in a constant. A nested pattern reads
  both. A later read of the assignment result no longer points to the default.
  The adapter reports scip-typescript `0.6.2+gosanja.22`.
- The Rust adapter maps a project that has a macro crate among its packages
  which Cargo does not build, and names the crate on stderr. A dependency whose
  feature names an optional dependency as `name?/feature`, with a macro crate
  below it, was enough for the base layer to fail with
  `proc-macro-server-unavailable`.
- The Rust adapter no longer waits forever when a `.gitignore` in the project is
  a named pipe, or runs out of memory when it is a link to an endless device.
  When it looks for source files that the index does not cover, it passes over a
  directory whose `.gitignore` is a link, no ordinary file or larger than 1 MiB,
  and leaves a `source-inventory-incomplete` diagnostic.
- Rust 1.101 is now among the releases on which the Rust adapter's analyser was
  checked, so an index made with it has no `toolchain-untested` diagnostic. The
  adapter reports `rust-analyzer 0.0.374+gosanja.1`. The Go adapter reports
  `scip-go 0.2.10+gosanja.3` with `golang.org/x/tools` 0.54.0.

### Working on Gosanja

- To build the viewer, install `wasm-bindgen-cli` 0.2.132 and refresh its npm
  dependencies. The browser tests use the Chromium build that Playwright 1.66.1
  installs. The viewer uses TypeScript 7.1.2. The TypeScript adapter still uses
  6.0.3 for the compiler API.
- The instructions for contributors name the steps that fill the caches of
  crates and Go modules. Four of them were missing. The gate also runs on
  GitHub for each push to `main`.

## 0.14.0

Add a `kind = "no-cycles"` rule to refuse every cycle in a structure
policy without a previous snapshot. `gosanja index` now says what it
wrote and what the snapshot lacks.

A script that expects no standard output from `gosanja index` has to
discard it. A structure check that passed can now be indeterminate
when the base index lost a position in a file. Install the new version
everywhere a policy, report or bundle is read before adding a
`no-cycles` rule.

Gosanja and the Rust adapter are 0.14.0. The TypeScript adapter remains
at 0.5.0, the Go adapter at 0.4.0 and the adapter contract at 0.9. The
structure report schema 0.4 covers reports with a `no-cycles` rule. The
snapshot, source set, bundle and diff formats are unchanged.

### Refusing cycles

- A structure policy can have a rule of `kind = "no-cycles"`. It refuses every
  group of modules, files or packages that all reach each other, needs no
  previous snapshot and lets every other direction pass. A violation has the
  kind `cycle` and names the `members` and one way around. See
  [refusing cycles](docs/structure-policy.md#refusing-cycles).
- The viewer's summary lists the members of a refused cycle. It says what a
  rule about cycles refuses instead of showing an empty table of permissions.
- `gosanja structure explain --config-only` says for a rule about cycles what
  it refuses.
- Structure reports with such a rule have `format-version` 4 and schema 0.4,
  and a structure attachment with one declares `report-version` 4. Other
  reports are unchanged. Gosanja 0.13.0 and its viewer refuse a policy, report
  or attachment with the new rule, so add it once every reader is updated. A
  reader of reports has to accept revision 4, the rule kind `no-cycles` and the
  violation kind `cycle`.

### What an index run prints

- `gosanja index` prints what it wrote: the number of files, definitions and
  relations, the adapters and, for one scope, the build. It then names what the
  snapshot lacks: scopes and layers that gave nothing, files left out or
  unreadable, code that the build leaves out, and unresolved imports. Until now
  it was silent, also when a layer had failed. The snapshot and the exit status
  are unchanged. See [what a run prints](docs/adapters.md#what-a-run-prints).
- `gosanja adapter list` and the messages about adapters and scopes escape
  characters that reverse the direction of text, as they do control characters.

### Files with a lost position

- A structure check holds the directions from and to a file with a
  `position-out-of-range` gap of the base index. It held only those from the
  file, although the lost position can be that of a definition which other files
  use. A check that passed with such a gap can now be indeterminate.
- `gosanja structure explain` also names the missing evidence at the other end
  of a held direction. It said that the direction is held and not why.
- The snapshot specification says that a `document-outside-root` gap with a
  `count` stands for documents whose path is not valid, such as `./src/lib.rs`,
  and the viewer's help on this gap says so too. What the engine records is the
  same.

### Rust API

- In `gosanja-schema`, `SnapshotBundleProfile::structure_descriptor` takes the
  revision of the report and returns an `Option`, and
  `SnapshotBundleProfile::report_version` is gone. Pass the report's
  `format-version` to the first. This is an incompatible change.
- `gosanja-schema` has `GapRow::explains_missing_document` and
  `NO_CYCLES_STRUCTURE_DESCRIPTOR`.
- In `gosanja-core`, `graph::CompositeSnapshot` has `scopes`, `entities`,
  `relations` and `gaps`.

## 0.13.0

Use `gosanja structure cycles` to find which dependencies could split
a cycle. The viewer links each candidate to its source locations.
Use `gosanja structure diagram` to draw the modules in a policy.

Re-index Rust sources on both sides of a comparison to include
`extern crate` references. Review changes in the recorded directions
before updating a structure baseline.

Gosanja and the Rust adapter are 0.13.0. The TypeScript adapter remains
at 0.5.0, the Go adapter at 0.4.0 and the adapter contract at 0.9.
The snapshot, source set, bundle, diff and structure report formats
are unchanged.

### Reviewing a file cycle in the viewer

- Summary and Compare exclude references to `rust:module` from cycle
  membership and counts. Map arrows, fan-in and reference lists retain
  those sites. A saved cycle may have different members. Reopen it from
  Summary if its old link no longer resolves.
- Cycles now count references to overloads and other symbols with
  multiple declarations when all declarations share a file.
- When the snapshot identifies tests, cycle counts and the selected
  cycle map also ignore marked test code inside production files.
  Explicit test path patterns still take precedence.
- Open a cycle to see which single directions could split it and how
  many file pairs would lose mutual reachability. Select a direction
  to inspect the recorded sites.

### `extern crate` in Rust

- Re-index Rust projects. A `structure check` that passed can fail on a
  direction that was missing before.
- The Rust adapter records what an `extern crate` line refers to when the
  build compiles it. Before, `pub extern crate grep_regex as regex;` left
  neither a reference nor a gap, so a library that only re-exports others
  this way seemed to depend on none of them.
  `rust-analyzer 0.0.373+gosanja.6` is the analyser's new patch set.

### Drafts of Rust projects

- `gosanja structure draft` no longer counts `mod name;`, `pub(crate)` and the
  names on a path such as `crate::order::Id` when they alone make a direction
  between two parts of one crate. They made 20 to 37 % of the directions in
  the drafts of four of Gosanja's own crates. A dependency between crates that
  only such names show goes with them, and the draft names each one. A check
  under such a draft does not see `use order::*` or the use of a module that
  only re-exports an item.
- An existing policy keeps its meaning. To get the same in one, add
  `exclude-target-kinds = ["rust:module"]` to its rule.

### What splits a cycle

- Add `gosanja structure cycles <snapshot>`. It lists the files that all reach
  each other and the dependencies that each split such a group when it alone is
  removed, with the lines to change and what is left. It needs no policy.
  `--rule` asks the same about the modules of a policy. See the
  [structure policy guide](docs/structure-policy.md#splitting-a-cycle).

### A picture of the modules

- Add `gosanja structure diagram <snapshot>`. It writes the modules of a
  policy and the directions between them as a Mermaid flowchart. The picture
  leaves out allowed directions that its solid arrows already lead along,
  marks the ones that close circles, and always shows the forbidden ones. See
  the [structure policy guide](docs/structure-policy.md#drawing-the-modules).

### Files of one name in a cycle

- The viewer adds the folders that tell files of one name apart, as in
  `client/index.ts` and `helper/index.ts`. It does so on a cycle's map and in
  its lists, in the list of a cycle's files when you compare two snapshots, and
  for the two files that the Summary names for a cycle.

## 0.12.0

Re-index Rust and TypeScript projects to see source files outside the
index. Rust files brought into a module by `include!` can now reveal
dependencies that a structure check missed. Review the new findings
before updating any baseline.

Gosanja and the Rust adapter are 0.12.0. The TypeScript adapter is
0.5.0. The Go adapter stays at 0.4.0. The adapter contract stays at 0.9.
The snapshot, source set, bundle, diff and structure report formats
are unchanged.

### Reviewing cycles

- With a previous snapshot, `gosanja structure review` now also counts
  mutually reachable pairs no longer observed under a comparable cycle rule.
  A rename or deletion can account for a drop. Verdicts and JSON reports
  are unchanged.

### Source files outside the index

- Re-index TypeScript and Rust projects to find source paths that the
  selected projects or the workspace's packages did not account for.
  `gosanja structure review` lists each such file in policy scope unless
  another scope accounts for it. With both `--brief` and `--previous`, only
  newly listed paths appear by name. An import can still use the file, and a
  Rust module can be behind a feature that this build leaves off. Use
  `--require-file` to require indexing of a path.
- The new base `skipped-file` code `unobserved-source` is advisory. Earlier
  readers may hold a check on that code as they do for an unknown base skip.
  The adapter contract and snapshot and structure report schemas are unchanged.

### Rust files taken in with `include!`

Re-index Rust projects. A forbidden reference in a file that `include!`
takes in used to pass `gosanja structure check`, because the file was not in
the index and nothing said so.

- A `.rs` file whose items `include!` writes into a module is indexed. Its
  definitions and references stand in that file, so a structure policy judges
  them by the file's own path. A reference outside its definitions, such as a
  `use` at its top, stands at the call. A file that several places take in is
  analysed for each.
- A file that `include!` takes in inside an item, such as an expression in a
  function, or through a macro, gets a base `skipped-file` gap with the new
  code `included-source` when it names anything. So does an included file with
  another extension, such as `items.in`, or from outside the package. A check
  that depends on it is held.
- Code in a file that several targets compile, such as `tests/support/mod.rs`,
  refers to what it names in each of them. Only the first target's
  `crate::` items were recorded before.
- A file at several module paths has one name for each definition, and
  references from every path reach it. They used to end in an external symbol
  for all paths but one. Keys of such definitions can change from one path to
  another. A diff against an earlier snapshot shows them as removed and added.
- `rust-analyzer 0.0.373+gosanja.5` is the analyser's new patch set. The
  adapter now builds with the `ignore` crate, which reads `.gitignore` files.

## 0.11.1

Re-index TypeScript projects. `gosanja impact` now follows objects and
JSX attributes written for a union type to the members that they set.
A structure check that is held says how to resolve it.

Gosanja and its Rust adapter are 0.11.1. The TypeScript adapter is
0.4.2. The Go adapter stays at 0.4.0. The adapter contract stays at
0.9 and the snapshot, diff, bundle and structure report versions are
unchanged.

### TypeScript objects and unions

Re-index with the adapter's pinned `scip-typescript 0.6.2+gosanja.21`.
An object literal or a JSX attribute written for a union refers to the
members of the types that it can have. `send({ type: "add", tag })` now
uses the `tag` of the `"add"` type, where it used to define a `tag` of
its own, and it no longer uses the `type` of the other types. Reads of
a literal checked with `satisfies` reach all members that the literal
was written for, its methods included.

### Held structure checks

- `gosanja structure check`, `review` and `explain` now say how to
  resolve a held judgment. For code that this build leaves out, such as
  `#[cfg(windows)]` code on Linux, they name `--also` and
  `selected-builds-only`. When a rule about tests lacks its layers, they
  name the layers and the snapshot to index again. For a cycle rule
  without an earlier snapshot, they name `--previous`. JSON reports and
  exit codes are as before.

### Rust projects that do not compile

- When the compiler rejects many crates, such as every dependency on a
  `--target` whose standard library is not installed, `gosanja index`
  prints each compiler error once and counts the crates. It used to
  print three lines for every crate. The `cargo:rerun-if-changed=…`
  lines of a build script that failed are left out as well.

## 0.11.0

Start a structure policy with `gosanja structure draft` and use test
marks from the snapshot in your rules. Re-index for the TypeScript
property fixes and the Rust build evidence described below.

Gosanja and its Rust adapter are 0.11.0. The TypeScript adapter is
0.4.1. The Go adapter stays at 0.4.0. The adapter contract stays at
0.9 and the snapshot, diff, bundle and structure report versions are
unchanged.

### TypeScript property references

Re-index with the adapter's pinned `scip-typescript 0.6.2+gosanja.20`.
For a paired getter and setter, `gosanja impact` now shows reads for the
getter, writes for the setter and updates such as `+=` for both.
In an object binding, renaming a property no longer adds a reference to
a second property that happens to share the local name.
Object assignments such as `({ size: n } = box)` now refer to the property
they read. The assignment key no longer creates a property definition.
Quoted keys and constant computed keys in object bindings also record
the property read.

Projects that share a file now agree on the symbols for properties in
object and type literals. A read of a property initialized with
`satisfies` can now reach the declared member. A computed string key
such as `["max-age"]` can define a member. This also fixes reads that
pointed at a different property with the same name in a shared file.
Members of inline types in unions, arrays, parameters and assertions
now have definitions that `gosanja impact` can find. This includes
numeric keys and keys declared with a `unique symbol`.
Re-index both sides of a comparison because literal numbers can change.

### A first structure policy

- `gosanja structure draft <snapshot> [<directory>...]` prints a policy that allows the directions the
  snapshot shows: modules after the directories, the references behind each direction and behind the
  opposite one, and the modules that depend on each other in a circle. Remove what you do not want
  and keep the rest as `gosanja.toml`. See
  [Starting from the structure you have](docs/structure-policy.md#starting-from-the-structure-you-have).

### Structure rules and test code

- `exclude-tests` and `scope = "test"` need no description of the project's tests any more. A rule
  without `test-site-pattern` and `test-attribute-pattern` takes as test code what the snapshot
  marks. See [test code](docs/structure-policy.md#test-code). Rules with a pattern work as before,
  and a project can drop patterns that only described what the adapter already finds.
- Such a rule holds just the references that may be a test without a mark, because a layer is missing
  or its gaps name the file. `review --require-file` refuses a file that every rule leaves out as a
  marked test.

For rules without a pattern this changes three results:

- Marked code is test code for `exclude-tests`, which used to leave out nothing, and for a permission
  with `scope = "test"`, which used to cover nothing. Such rules now need the syntax and build layers.
  Without them, a reference that the policy does not allow and whose test status is unknown is
  indeterminate (exit 4), and so is every comparison of cycles with `exclude-tests`.
- `reference-site` keeps the value that a rule sets. Its default is now `all`, so a direction that only
  a later site of a relation shows is seen. Set `first` for the former count.
- References from and to marked code appear under the scope `test`. In reports
  `test-entity-and-ancestors` is `true`. No field or report version changed.

### Names in `gosanja impact`

- When no definition has the name that you asked for, the answer offers the ones that differ in the
  `#` of a private TypeScript or JavaScript name: `Gauge.#unit` offers `unit`, and `Gauge.secret`
  offers `#secret`.

### Rust test marks

- A Rust file that a test build reads through a symbolic link still gets no test mark, and the
  snapshot now says so with a `test-rows-incomplete` gap. Before, such a test file looked like
  production code. The gap also names production files that a test build reads through a link, and
  a structure rule that leaves tests out can then answer that it cannot tell (exit 4).

### Viewer

- On the Source tab, the side panel no longer cuts off the end of a structure rule's evidence and of
  the counts of an unplaced direction.

## 0.10.0

Gosanja and its Rust adapter are 0.10.0. The Go and TypeScript adapters are
both 0.4.0. Install the engine and adapters together for adapter contract 0.9.
Use `gosanja impact` to find the code and tests that can depend on a change.
Index the same source for several builds to check a policy across platforms.
See [Upgrading](#upgrading) for snapshot and diff compatibility.

### Rust build checks

- Re-index to keep Cargo targets and test marks when a test, benchmark, example
  or binary fails to compile and the adapter can account for production reads.
  The build layer records `targets-not-compiled`. A library or build script failure
  limited to `--all-features` can leave the default checks usable, with the diagnostic
  `all-features-check-failed`. A missing target or unverified production input
  can still prevent test marks. The build cache starts empty after this update.
- Cargo check errors include compiler locations and failure causes without the
  verbose compiler commands and progress lines. Later checks report new errors.

### Asking what a change can affect

- `gosanja impact <snapshot> <name | file | file:line>...` lists the lines that use a definition or
  a file, counts the definitions that reach those and names the files whose tests do, the nearest
  first. A call through an interface or trait counts for every implementation, and a definition in a
  function counts with the function. A last section says where a use can be that the snapshot
  lacks, such as text inside a macro. See [docs/impact.md](docs/impact.md).
- Rust callers read the sources stored with a snapshot through `bundle::Input::read_sources`.

### Viewer

- Summary shows the recorded target and features. Summary and Compare flag
  different builds of the same scope so you can tell when a change in build
  settings might explain a difference.
- For a package declared across several files, use Ctrl+K to find it and
  Definitions to open a particular declaration. Incoming and Outgoing show
  the references recorded for that package.

### Rust test marks

Re-index to mark more of a Rust project's test code. No definition loses a mark.

- An item under `#[cfg(all(test, unix))]`, or with another condition such as a feature beside
  `#[cfg(test)]`, is test code.
- What a macro defines in a `#[cfg(test)]` module is test code, such as tests that a table of
  cases writes.
- In the Rust library `gosanja_adapter_rust`, `syntax::cfg_test_ranges` replaces
  `syntax::cfg_test_positions`. It returns the `Range` of each part that only a build with tests
  has, in place of the positions of names. A name at `place` is test code when
  `range.start() < place && place < range.end()` holds for one of them.

### TypeScript constructors and automatic JSX runtime

Re-index with the adapter's pinned scip-typescript `0.6.2+gosanja.16` to pick up
these dependencies in structure checks and comparisons.

- `super(…)` and `new` on a class with no constructor of its own can reach the
  base constructor. Without a constructor declaration they name the class or
  constructor value. A class passed as an argument of `new` keeps its own reference.
- Constructors after `public`, `protected` and `private` have definitions at the
  constructor keyword. References in their bodies belong to those definitions.
  An inherited constructor of an anonymous class expression can also resolve
  to the variable that holds the class.
- JSX elements and fragments reference the compiler-selected runtime factory
  at the opening `<`. The `>` of `<>` references the runtime's `Fragment` value.
  The component's render reference stays at its tag name.

### Rust platform coverage

- `gosanja index --target x86_64-pc-windows-gnu` selects a Rust platform. The Rust
  adapter records the target even when Cargo chose it. Base indexes omit references
  inside inactive platform conditions and report excluded files and regions.
- In adapter contract 0.9, a new optional `inactive` site list requires a build
  context when nonempty. Rust callers initialize `AdapterResult.inactive` and
  `AdapterOutput.inactive`. In snapshot schemas 0.11 and 0.12 a base `skipped-file`
  with code `build-constraint` may carry a range. Readers must distinguish ranges
  within one file. These additions use the versions listed under Upgrading.
- Structure checks hold affected directions until a supplied build covers the region.
  Set `selected-builds-only = true` in `[scope]` to report other builds' exclusions
  as notes. This repository uses that option for its platform-specific Rust checks.

### Maps of another platform and of build tags

A Go module can hold files for platforms and build tags other than those of the machine it is
indexed on. `gosanja index` now takes the build to show, without that machine:

```sh
gosanja index --root <project> --out <dir> --target windows-amd64 --features debug
```

- The snapshot's manifest records the build in a scope's new `context`, also when no option chose
  it. The Go and Rust adapters report it. `gosanja diff` says so when both of its
  sides record their build and the two differ, since what only one build has is then among the
  differences.
- One snapshot shows one build. restic (https://github.com/restic/restic), for example, needs
  snapshots of six platforms to have all of its files but one, which only `go run` uses.
- An adapter says in its manifest what can be chosen, and `gosanja adapter describe <name>` lists
  it under `selects`. The Go adapter offers both options. A choice that an adapter does not offer is
  refused with exit code 2.
- `GOOS`, `GOARCH` and `GOFLAGS` of your shell do not choose the build.
- The Go adapter's failure codes gain `target-unsupported` and `features-unsupported`.

### Upgrading

- Install the adapters of this release with the engine. The adapter contract is 0.9, and an engine
  and an adapter of different versions refuse each other. Adapter authors update their contract
  stamp; [the guide](docs/adapters.md#upgrading-to-adapter-contract-09) has the optional fields.
- The snapshot schemas are 0.11, and 0.12 for an index of several scopes. Snapshots with 0.9 and
  0.10 are read as before, and have no `context`. A program that reads snapshots has to accept the
  new versions.
- The diff schemas are 0.12 and 0.13. Run `gosanja diff` again for diffs and comparison bundles
  written by an older release.
- Rust callers set the new optional `context` on `Scope`, a diff's `Side`, `AdapterResult` and
  `AdapterOutput` and `selects` on `AdapterManifest`, and handle `AdapterError::NotSelectable`.
  `RunOptions` gains `build`, and `bundle::write_comparison` returns the manifest of its diff.
  `EntityRow::decls` holds `Def` values and the type `Decl` is gone, `EntityRow::sites` gives the
  places of either field, and `EntityBody::of` returns an iterator.

### Structure checks across builds

- `structure check --also` lists files in scope that match no module, grouped
  by rule and by the builds that indexed them. This leaves exit codes unchanged.

- Repeat `--also SNAPSHOT` on `structure check` to check several builds of
  one revision with one policy. Text output identifies the build behind
  each violation. Matching previous builds can be supplied in any order.
  JSON report formats are unchanged.
- Text reports now count multiple reference sites on the same line alongside
  the location instead of repeating the line.
- A structure comparison now refuses different recorded build contexts
  with exit 3. Re-index the baseline with the same target and features.

### Structure rules on Go packages with tests

A rule with `test-entity-and-ancestors = true` took a Go package for a test as soon as one of its
files matched `test-site-pattern`, and with `exclude-tests` left out everything the package
defines. The check could pass without looking at that code. An entity declared in several files is
now a test only when all of them match. Policies for Rust and TypeScript give the same results.

### Go adapter: imports belong to their package

References outside every declaration of a Go file, such as its imports and the value of
`var _ = f()`, had no owner. They were counted in `unattributed-references` gaps and gave no
relation, so a structure rule did not see `import _ "example.com/driver"`. They are now references
from the package, each at its own line. For restic that is 3,643 references in 480 files.

- An index gives a package an extent in each of its files. An entry of an entity's `decls` in the
  snapshot can have a `body` and `body_src`, as `def` has, and a package in a single file has them
  in its `def`.
- A rule that forbids a dependency can report an import that it passed over before. A diff with a
  snapshot of an older release shows these references as added, and one of two new snapshots shows
  a package in a single file as changed when the length of that file's declarations changed.
- Adapter authors: a symbol in `merged` is one entity also when the index gives its sites an
  enclosing range. Before, it stayed a collision group.

### Go adapter: implementations next to tests

An interface in a package with `_test.go` files of the same package lost its implementations in
other packages, and a type of such a package the interfaces of others. Go checks such a package
twice, and the indexer took the two results for different types. Of the implementations between
types outside test files that Go's type checker finds, a snapshot of restic held 70 of 134 and one
of Hugo 1,731 of 2,065. They now hold all of them.

- A type in one package implements an interface of another one that has an unexported method, when
  it embeds a type with that method. Servers generated by gRPC are written this way.
- A type implements a generic interface, and a generic type an interface, when it does so for some
  type arguments that the constraints admit.
- A type that a test declares no longer implements an interface that no program of that test
  contains, such as one that only another package's test declares.
- A method with a type that could not be resolved, as in code that does not compile, no longer
  matches every other such method.
- A type that embeds an interface no longer makes that interface's methods implement themselves.
- A diff with a snapshot of an older release shows these relations as added and removed.

### Large files and faster validation

- `gosanja validate --root`, and an index of several scopes, split a file into lines again for
  each position in it. They now find a line directly. On three public projects of 100 to 500
  files, validation takes 0.2 to 0.3 seconds instead of 0.6 to 1.8, in the same memory.
- Indexing a file with tens of thousands of positions on one line, such as generated or minified
  code, no longer takes time in proportion to the square of the line's length.

### Go adapter: no compilation of dependencies

The adapter made the go command compile every dependency, the standard library included, on each
run. It now reads their types from their sources. On seven public modules the base layer takes
0.7 to 3.8 seconds instead of 6 to 191, and its temporary files take 12 to 36 MB instead of 0.4
to 15 GB. No interface changes.

- A call or reference whose package the project does not import itself, such as a field promoted
  from a type of an indirect dependency, can gain a target that was missing.
- An `implements` relation to a type of an indirect dependency is left out when no exported
  declaration of a directly imported package leads to that type.
- An error in the project that only the compiler finds, such as a function without a body or an
  assembly file that does not assemble, no longer holds back the syntax of the whole package with
  `package-error` gaps. A snapshot of such a project has more syntax and fewer gaps.
- The embedded indexer reports itself as `scip-go 0.2.10+gosanja.2`.

### Go adapter: a field of a type another one is declared as

With `type Real struct{ Size int }` and `type Alike Real` in a dependency, the use of a field of
`Real` was recorded as a reference to `Alike#Size`, the first of the two names in the alphabet. It
is now one to `Real#Size`, the type that writes the field. In snapshots of two public servers, 484
uses of the option fields of one metrics library had the wrong type.

### Go adapter: a Go newer than the adapter's

Before, with a Go of a later language version than the one that built the adapter, such as 1.28
and 1.27, the adapter reported a complete base layer that lacked references. With Go 1.28rc1
the snapshot of one public module had 33,481 relations instead of 59,019. The run now fails with
the code `toolchain-too-new`. Build the adapter again with the Go on `PATH`. Index a project
again if its snapshot was made that way: `go version -m` on the adapter names the Go that built
it, and `go version` the one on `PATH`.

### TypeScript adapter: large sources

- A file with more than about 120,000 references or calls, or 60,000 definitions, made the whole
  run fail with `Maximum call stack size exceeded`. It is now indexed like any other below the
  size limit.
- A property name written with half of a surrogate pair, such as `"\ud800"`, removed the syntax
  layer of the whole project. The name is now the one the index gives it.
- An object literal with thousands of members no longer takes time in proportion to the square of
  their number. With `scip-typescript 0.6.2+gosanja.13`, a table of 4,000 records took
  0.5 seconds instead of 19 and gave the same index.

### TypeScript adapter: JSON files a project includes

A `.json` file that a tsconfig includes is now a file of the map, with a definition for the file
and for each property name, and references to them end there. Before, the adapter dropped it with
an `unsupported-document` gap, the references reached externals, and a structure rule stayed
indeterminate for the module that holds the file. No interface changes. A comparison with a
snapshot made before lists the dependencies on such files as possibly added; index both sides
again to compare them.

### Structure rules on a project whose tests or benchmarks do not all build

A rule with `test-attribute-pattern` held every file for which the Rust adapter could not
confirm test marks. One benchmark that needs a nightly compiler left a whole project
indeterminate. Such a rule reads the attributes written on definitions, and a target that does
not build takes none of them away, so the file is judged now. A file that does not parse, or
whose syntax rows are missing for another reason, is held as before.

A project that was indeterminate can now pass or have violations. As in a project that builds, a
rule sees no attribute on something without a syntax row, such as the gate of
`#[cfg(test)] mod checks;`. Name such test files in `test-site-pattern`.

- The Rust adapter reports these files under the syntax layer's code `test-rows-incomplete`
  instead of `test-unknown`. A program that looks for `test-unknown` in `gaps.jsonl` has to look
  for both.
- [The adapter contract](spec/adapter-contract.md#test-rows) defines the code: test rows are
  missing, and other omissions have codes of their own. Using it is optional.
- A snapshot made before this release keeps `test-unknown` and is held as before. Index the
  project again to have it judged. `gosanja diff` takes the two codes for different gaps, so
  compare snapshots of one release.
- The Rust API gains `GapRow::may_lose_written_attributes` and
  `contract::TEST_ROWS_INCOMPLETE`.

### Command line

- An argument error shows the forms of the command it belongs to, not those of every command.
  `gosanja --help` prints all of them as before.
- A reader that closes stdout early, as `gosanja structure check SNAPSHOT | head` does, no
  longer causes `Broken pipe` and exit 3. The command ends with the exit code of its result.
  A script that took exit 3 of a closed pipe for a failure sees the verdict instead.
- A closed stderr, as after `gosanja frobnicate 2>&1 | head -1`, no longer ends the command
  with a panic and exit 101.

## 0.9.0

Gosanja and its Rust adapter are 0.9.0. This release includes the Go adapter
0.3.0 and the TypeScript adapter 0.3.0. The file formats and adapter contract
keep their versions.

### Upgrading from 0.8.0

- For TypeScript projects without a named package, reindex both sides of a
  comparison. Update saved definition and external keys and any links or rules
  that use them. See the TypeScript adapter notes below.
- Keep using `diff OLD NEW --out DIR` for a machine-readable diff. Calling
  `diff OLD NEW` without an output now succeeds and prints a summary.

### Checking a received snapshot

- Add `--snapshot-config` to `structure check`, `structure review` or snapshot
  `structure explain` to verify and use the attached policy. The default policy
  remains the working directory's `gosanja.toml`. The Rust API exposes
  `bundle::Input::attached_policy` for readers that need the same verified text.
- With `structure review --previous BASE`, add `--previous-snapshot-config`
  to compare permissions using the policy attached to BASE.
- Text checks place violations and their source locations before the inventory.
  JSON output and exit codes are unchanged.

### Structure review

`gosanja structure review SNAPSHOT` adds a text-only release check. It checks
module assignment, compares mutual reachability under cycle rules with
`--previous`, and detects newly permitted dependencies with `--previous-config`.
Repeat `--require-file PATH` to catch files missing from the index or outside
the rules. A file listed only as a call site cannot confirm indexing.
Add `--brief` for findings without the full inventory.
Existing check and explain commands, JSON profiles and exit codes stay the same.
See [reviewing a release](docs/structure-policy.md#reviewing-a-release).

### Comparison summary

- `gosanja diff OLD NEW` without `--out` prints which files gained or lost a dependency on
  another file, with the first line of each, and writes no file. It lists dependencies of tests
  apart, and marks a dependency as possibly added or removed when the other snapshot may have
  missed it. Previously, the command needed `--out`. With `--out` it writes the same files and
  prints nothing, as before. See [the summary](docs/diff.md#the-summary).
- `gosanja_core::diff::compare_snapshots` returns the comparison together with the two snapshots
  it read. `gosanja_schema::snapshot::GapRow::loses_base_facts` tells whether a gap can hide a
  relation of the base layer.

### Viewer navigation and recovery

- Compare can open the first changed file under the current map level.
- On compact screens the comparison explorer and changes panel now open
  over the map instead of collapsing to a one-pixel border.
- When the map shrinks around a selected definition, it keeps its zoom and
  brings the definition into view.
- When a structure report cannot be verified, Summary offers to open another
  snapshot bundle and identifies missing files or a mismatch when known.

### Rust adapter: projects without a library

A Cargo project whose packages have no library, such as an application with only `src/main.rs`,
now gets its test marks and complete targets, except on Windows. Before, one of the build layer's
four `cargo check` runs asked for a library and failed, so the adapter withheld every test mark,
reported `test-unknown` and `targets-incomplete` gaps, and the viewer had no tests to hide. That
run now takes Cargo's default targets, which are the same libraries and binaries where there is a
library. Index such a project again before comparing it with a later snapshot.

### The engine and the Rust adapter on Windows

- `gosanja index` runs with the Rust adapter on Windows and gives the base, syntax, calls and
  build layers. Before, writing a snapshot ended in `The parameter is incorrect. (os error 87)`,
  and a project whose build links a program ended in `proc-macro-server-unavailable` or lost the
  files of some packages. The engine passes `--root` and `--out` to an adapter, and the adapter
  resolves every path, in the spelling Cargo and the compiler use, `C:\dir`. No interface changes.
- The Rust adapter keeps each compiler invocation and its exit status when Windows reuses a
  process ID during a build. Previously, indexing could fail with `The file exists. (os error 80)`.
- On Windows a snapshot of `fixtures/rust-flow` has the entities, relations, syntax rows and
  targets it has on Linux. Test marks and the targets of each file stay withheld there, with
  `test-unknown` and `target-unknown` gaps. The Go and TypeScript adapters do not run there.

### Publications that compete for one output

A command that writes a snapshot, diff or structure output no longer refuses it, or fails, because
another one is replacing it at that moment. Each checks and replaces the output in its turn.

### TypeScript adapter: references between files without a named package.json

A reference could reach the wrong file of the same name when no `package.json` with a
`name` stood above the files. The adapter's indexer is `scip-typescript 0.6.2+gosanja.12`.

- A reference out of the root, such as an import of `../shared/other`, reached the root's own
  `other.ts`, with no gap. It now reaches an external of the package `..`, for example
  `` npm:..:`other.ts`/helper(). ``.
- A project named in `references` that has no `package.json` of its own had its files named
  from its own directory. They are now named from the root, so references and calls between
  the projects are joined, and a file no longer shares its symbols with a file of the same
  relative path in another project. The `identity-split` code is gone.
- Imports and calls from a project with explicit references now reach the indexed
  file when a relative import and the referenced project use different spellings of
  the same directory through a symbolic link inside the root. This also covers
  projects without a named package.
- A `package.json` that is not valid JSON names no package. Before, its files were named
  like files at the root.

Definitions keep their keys when each project's directory has a `package.json` with a `name`.
The keys of the other files described here change, and so do those of externals for unnamed
files outside the root. Index both revisions again before comparing them, and update saved links
and policies that name such keys.

In a snapshot of several scopes, a reference to a file directly in another scope's directory was
joined to it by its file name alone, which could also be the wrong scope's file. Without a named
`package.json` such a reference is now an external. Give the other scope a `package.json` with a
`name` to join it.

### Viewer evidence for a structure rule violation

- The source links beside a violation on the map name and open the line the report gives.
  Previously, they named and opened the line after it.
- When several sites share a line, or the report counts sites it does not locate, a note under
  the links says how many.

### Viewer Summary

- Files in a structure rule's scope that the report places in no module are counted beside the
  violations, listed with the rule and opened on the map with their dependencies in both
  directions. The figures are no longer green while there are any. Previously, a dependency
  that passed through such a file left zero violations with nothing to show for it.
- A figure opens the first item of its kind after you page through the lists. Previously, it
  opened the first item of the page they showed.
- The report's and the map's reference counts each name the sites and tests they cover, because
  they can differ for one dependency.
- The figure for files in cycles says that it is out of the files linked by references.
- On a narrow screen, **Check first** above the figures opens the first new or reported
  violation, unassigned file, held verdict, cycle or unindexed place.

### Viewer search and test filters

- **Ctrl+K** and **Command+K** list every match. Previously, only the first 24 could be
  selected, whatever the count above them said. **Page Up** and **Page Down** move by a page.
- In Compare, **Ctrl+K** and **Command+K** find commands only. Previously, a
  result from a separately opened snapshot could take you out of Compare.
- When you open a test file through search with tests hidden, the Definitions
  tab shows the number of hidden definitions and lets you include tests.
  Previously, definitions in a file excluded by a structure rule could appear
  with zero references.

## 0.8.0

Gosanja and its Rust adapter are 0.8.0. This release includes the Go adapter
0.3.0 and the TypeScript adapter 0.2.0. The snapshot schemas and the adapter
contract keep their versions, and snapshots written by 0.7 still open.

### Upgrading

- Index both revisions again before you compare them. Every Rust key changes,
  and the adapters record facts that older snapshots lack.
- Run `gosanja diff` again for diffs and comparison bundles written by an
  older release. This release refuses their schemas, 0.8 and 0.9.
- Update stored Rust keys, bookmarked viewer links to a Rust definition, and
  structure policies or scripts that name Rust keys.
- Rust callers of `gosanja-schema` replace `overlapping_bodies` with
  `owning_bodies`.

The sections below give the details of each change.

### Command line

- `gosanja --help`, `-h` and `help` print usage. A command or subcommand followed by
  `--help` or `-h` prints the same guide. `--version`, `-V` and `version` print the
  workspace release. These requests write to stdout and exit 0.

### Snapshot viewer

- In Map, selecting a folder shows incoming and outgoing reference counts beyond
  the current scope with the same role and test filters as a file selection.
- The added and removed definitions of a Summary comparison no longer list a
  collision-group member because its file was edited. As in a diff, it matches when
  the file has one member of its kind on each side.
- The filter in Map and Compare keeps its width and its controls stay in place
  when it is opened while a scope is loading.

### Go adapter: calls of local closures

The Go adapter links calls to local closures in the same outline when the
binding is unambiguous. These calls no longer appear as `open-call` gaps.

### Diff schemas 0.10 and 0.11: collision-group members in a changed file

A member of a collision group pairs with the other side's member in the same
file also after the file changed, when the group has exactly one member of its
kind there on each side. Such a member was reported as removed and added with
all its relations after any edit to the file; it now has a row only for what
changed. Files with several members of a kind, and members that move to another
file, are reported as before.

The diff schema goes from 0.8 to 0.10, and from 0.9 to 0.11 for a comparison
with composite input. No field changes. Readers derive the pairs again to check
a comparison bundle, so this release refuses diffs and comparison bundles
written with 0.8 or 0.9, and an older reader refuses these. To migrate, run
`gosanja diff` again on the two snapshots; the snapshots need no new index for
this change.

### Rust keys name the Cargo target

Every Rust symbol and snapshot key changes. After the package, a key now
names the Cargo target that compiles the definition: `cargo:app:main().`
becomes `cargo:app:bin/server/main().`, and `cargo:app:config/load().`
becomes `cargo:app:lib/config/load().`. The snapshot schema and the adapter
contract stay the same. `docs/adapters/rust.md` has the full rule.

- `main` functions, helpers and crate roots of different targets are
  separate definitions with their own references and parents. Before, they
  shared one key and formed a collision group.
- Code that two or more targets compile from one file at one module path is
  under `shared/`, for example `shared/support/setup().`, and stays one
  definition. Its key changes when a second target starts or stops
  compiling the file.
- A crate root is `lib/` or `bin/<name>/` where it was `crate/`, and it is
  the parent of the items at the top of the crate. A root file that two
  targets share is `shared/crate/`. `bin/`, `test/`, `shared/` and the like
  are virtual containers.
- Dependencies and the standard library follow the same rule:
  `cargo:core:mem/` becomes `cargo:core:lib/mem/`.

To migrate, index again. A diff against a snapshot of an older release
reports every Rust definition as removed and added, so index both sources
with this release. Stored keys, bookmarked viewer links to a definition and
structure policies or scripts that name Rust keys need the new form.

### Rust adapter: calls of local closures

An outline `call` of a closure now has the name the closure is bound to as its
`target` and no `open-call` gap, as in TypeScript snapshots. The closure must be
the written initializer of a single `let` name in the same function, and a
`let mut` binding with a written type is left out. The link follows the index's
own resolution of the name. No key, relation or schema changes; a reader that
counts `open-call` gaps sees fewer.

### Rust adapter: arguments of standard macros

The outline now holds what is written in the arguments of the standard format,
print, write, panic and assert macros, `vec!` and `matches!`, as children of
the macro's `opaque` node. A call in `assert_eq!(f(), 1)` is a call of the
function like any other. The `opaque-region` gap of the macro stays, and what
the macro itself does, such as the `match` of `matches!`, is not described.
Other macros, and a macro of the project with one of these names, are not read.

A fresh index has more `call` relations and evidence from `adapter:rust/syntax`,
most of them in tests, higher outline counts, an `opaque-region` gap for each
macro written inside such an argument and an `open-call` gap for each call there
whose callee the index does not refer to. References and keys do not change. A
diff against an older snapshot shows the outline counts as changed, so index
both sides with this release. Readers of the outline that treat an `opaque` node
as a leaf have to descend into it.

### Rust adapter: items declared in a function body

A static, struct, enum, union, type alias, trait or impl declared directly in a
function's body is now named under that function, as constants and free
functions already were, together with its variants, fields and associated
items. A `static CACHE` in `fn load` of the library `kit` was
`cargo:kit:lib/CACHE.` and is `cargo:kit:lib/load().CACHE.`.

Two functions of a module that each declare a type or static of the same name
no longer share one `symbol-collision` group, and references to either name
the right one. Keys of these items and their parents change with the target
names above, so the same fresh index migrates them.

### Rust adapter: fields of tuples

The fields of a tuple struct or tuple variant are now entities, as named fields
are. `Pair.0` in the library `kit` is `cargo:kit:lib/Pair#0.` with the parent
`cargo:kit:lib/Pair#`, named at the field's type, with the whole written field
as its extent. References to it already used that name and listed it as an
external symbol; they now name the entity. A field of an item inside a macro is
still an external symbol. A type named in the field is referred to from the
field and no longer from the struct or variant, as in a named field. Entity,
field and external counts of a fresh index change accordingly.

### Rust adapter: rust-analyzer 0.0.373

The embedded analyser moves from `0.0.358+gosanja.3` to `rust-analyzer
0.0.373+gosanja.4`, and an index and `result.json` name it so.

- An overloaded operator is one reference, at the operator. The older
  analyser also recorded the white space on either side, so `a + b` gave
  three. A fresh index of a Rust project loses those extra reference
  sites, and its reference counts drop accordingly.
- The adapter writes the package and target part of a symbol itself and no
  longer patches rust-analyzer for it.

### References of a file that is one declaration

An index can give a module and its only declaration the same extent, as
scip-typescript does for a file that is one top-level statement without a
final newline. The engine left both out as `overlapping-bodies`, and every
reference in the file was unattributed. The declaration now owns them and the
pair has no gap. The snapshot schema's shape is the same; `spec/snapshot.md`
states the rule.

- Index again to get the missing references. A diff of an older snapshot
  against a new one reports them as added, so index both sources with this
  release.
- A composite snapshot is checked by the new rule. Gosanja 0.7 refuses a new
  one with `cross-scope-reference` when such a declaration refers to another
  scope, though both have schema 0.10; read it with this release. This release
  reads the composite snapshots of 0.7.
- `gosanja-schema` replaces the public function `overlapping_bodies` with
  `owning_bodies`, which takes `EntityBody` values and gives both the bodies
  that own references and the overlapping sets.

### TypeScript adapter: calls of globals and merged names

A call, tag or `new` of a name with several declarations is now bound to the one
the TypeScript checker resolves. `String(x)`, `new Map()`, `Object.keys(x)`,
`Array.from(x)` and `Promise.all(x)` were `open-call` gaps and are `declared`
calls. `new` of a variable, property or function is a call of that value.

At such a call the index refers to that one declaration alone. `String(x)` no
longer counts as a reference to each interface named `String`, so the reference
counts of those external symbols drop in a fresh index. The adapter's indexer is
`scip-typescript 0.6.2+gosanja.10`.

### Rust adapter: calls to what the index does not define

A file with a compiled call to a body is now marked `callee-not-indexed`
instead of `uncorroborated` when the index has no definition of the callee's
name in the callee's file, as for a closure or most derived methods.
`uncorroborated` is left for calls to a function that the index may have and
the adapter could not prove. A file can carry both. The rows of the calls
layer are the same; a reader that looks for `uncorroborated` alone finds fewer
files.

## 0.7.1

Gosanja and its Rust adapter are 0.7.1. The Go adapter remains at 0.2.1
and the TypeScript adapter at 0.1.1.

### Snapshot viewer

- Open larger folders in Map. When a map cannot be drawn, the viewer explains
  the failure and offers a retry. Clicking empty map space clears the selected
  card or direction.
- The source reader keeps evidence markers in their own column beside aligned
  line numbers. On macOS, the viewer uses and displays Command in shortcuts
  that use Control elsewhere.
- The viewer uses consistent spacing and type across panels and shows loading,
  empty and error states consistently. The map legend lists the markings
  drawn in the current view.
- Map, Summary, Compare, and the status bar explain each kind of unindexed
  place and show diagnostic codes when available. Gap locations show each
  file path once, with recorded coordinates and excerpts from verified
  source. The source reader can display inline explanations beneath the
  affected lines and underline the recorded ranges. Compare puts the counts
  from both snapshots on one row per kind.

## 0.7.0

Gosanja and its Rust adapter are 0.7.0. The Go adapter remains at 0.2.1
and the TypeScript adapter at 0.1.1 because their changes were limited to
tests.

### Upgrading

- `index` writes original source into its output by default. Sharing a
  snapshot or `.gj` shares the indexed files' contents. Use
  `--without-sources` to omit those contents and
  `--without-structure-report` to omit the attached policy text.
- Existing 0.9 directory snapshots and 0.8 diffs still open. To produce
  those graph and diff profiles for older consumers, index each input
  with the ordinary single-adapter or direct SCIP commands and diff the
  resulting 0.9 snapshots. Use a 0.7.0 reader for composite graphs,
  scoped diffs and their 1.1 bundles.
- For a reader that consumes JSON structure reports, select the decoder by
  `format-version`. Checks of ordinary snapshots use revision 2. Checks
  and explanations that include a composite snapshot use revision 3.
  For graph-only exports, pass `--without-structure-report` and
  `--without-sources` to omit those attachments.
- Rust callers that construct snapshot or diff rows with struct literals
  must supply the new fields. For legacy rows use `None` for
  `Scope::id`, `Scope::requested_adapter`, `FileRow::scope`,
  `RelationRow::observed_symbol`, `diff::Manifest::coverage` and
  `diff::Side::scopes`. Diff sides now expose optional `layers` and
  `builds`; read `scopes` for composite inputs. Include
  `ScopeUnavailable`, `AmbiguousScopeReference` and `BaseUnavailable`
  when matching the corresponding schema enums exhaustively.
- The flat map scene API is retired. Use `CompoundScene` for native
  layout and `CompoundMapScene` from the generated browser bindings.
  Supply the visible items, their parent IDs and dependency directions
  as described in [Compound map scene](viewer/docs/map-scene.md).

### Multi-language snapshots

- Repeat `gosanja index --scope ADAPTER=RELATIVE_ROOT` to index several
  adapter scopes into one directory or `.gj`. Snapshot schema 0.10 records
  each requested producer, the owner of each file, and the reason for any
  unavailable scope. Graph keys are scoped. References between scopes use
  only exact, unambiguous compiler identities. Existing single-adapter and
  direct-index commands continue to write 0.9 and their snapshots still open.
- Diff schema 0.9 records coverage by scope and reports changes where both
  sides supply the required evidence. Update diff readers to accept the
  coverage map and scoped keys. Two legacy snapshots still produce a 0.8 diff.
- Snapshot and comparison bundles use profile 1.1 when they carry a 0.10
  graph. Source sets remain at 1.0. Structure reports for scoped snapshots
  use schema 0.3 (wire revision 3); their coverage records unavailable
  scopes. Existing bundle and report profiles still open.
- Map, Summary, and Compare identify the recorded adapters and show why a
  requested scope could not be indexed. Compare calculates partial totals
  over scopes with base evidence on both sides and names the scopes it omitted.

### Snapshot bundles and sources

- Introduce source-set 1.0 and bundle 1.0. Single-adapter snapshots
  keep the eight graph files at snapshot schema 0.9. Existing directory
  graphs still open.
- `index` now includes original source by default. Sharing that output
  shares the indexed files' contents. Pass `--without-sources` to skip
  source capture and its limits.
- Use `index --bundle` or `pack` for a single `.gj` file, and `unpack` to
  restore a directory. `pack --without-sources` omits original source files.
  `validate`, `diff` and `structure` can read either form.
- Bundle 1.0 and snapshot directories can carry `structure.json`,
  `structure-report.json`, and the exact `gosanja.toml` used for the check.
  Index attaches them by default when the indexed root has a policy.
  Pack validates and preserves the attachment, or evaluates a bare input
  policy or explicit `--config FILE`. Sharing an attachment shares the
  policy text. Use `--without-structure-report` for a graph-only export
  together with `--without-sources`, or to export for development
  readers that predate the expanded bundle 1.0 allowlist.
- Core callers can use `bundle::write_archive_with_options` to preserve,
  omit, or supply a checked attachment. The existing `write_archive`
  signature preserves any complete valid attachment.
- Bundle 1.0 has a comparison profile for two ordered snapshots, their
  attachments and the diff. Use `diff OLD NEW --bundle --out FILE.gj`
  to export it. Shared originals occupy one ZIP member. Validation
  recomputes the diff. Unpack restores `old/`, `new/` and `diff/`, and
  `pack --comparison` restores their canonical ZIP. Native readers can use
  `gosanja_core::bundle::open_comparison`.
- The Snapshot viewer opens local and hosted `.gj` bundles and automatically
  shows verified originals from a bundle or a sourceful directory. Choose
  **Open snapshot URL** from the command field to open either hosted format.

### Structure reports

- `structure check --format json` moves from structure report schema 0.1
  (wire 1) to 0.2 (wire 2). Update check readers to accept the new revision
  and its required snapshot and policy IDs, rule filters, membership and
  direction counts. Current and previous inputs carry graph IDs. Each
  rule enumerates declared permissions, observed directions and violations.
  Archived wire-1 checks still validate. Both explain forms and the
  timing stream retain wire 1, and command exit codes are unchanged.

### Snapshot viewer

- Open **Summary** to inspect cycles, verified structure rules, the most
  depended-on files and unresolved places. Choose a previous snapshot to
  compare those figures directly without a diff. Figures link to the evidence
  in the appropriate snapshot's Map.
- Open a snapshot directly into Map. The command field (`Ctrl+K`) finds files
  and definitions and offers commands to open or compare snapshots.
- Map keeps the previous drawing visible while it lays out a new scope,
  filter, or orientation. Selection and dragging update on the canvas
  independently of inspector evidence. When a snapshot has no verified
  policy, its root opens with directories collapsed. Use the existing
  expand control or enter a directory to see its files. Dependency counts
  on a selected group include lines crossing the group's boundary.
- Open Settings (`Ctrl+,`) to change language, map direction and card counts
  or to edit, import and export a custom colour scheme. The browser address
  carries the current scheme, language and map preferences.
- Compare opens a single `.gj` by file, drop or address, or compares the two
  snapshots selected in Summary. Dependency and cycle changes in Summary open
  their evidence in Compare. The shared Map workspace preserves the current
  layout and adds change marks, removed items and routes, and a paired source
  reader. A checked diff supplies definition and rename changes, with commit
  evidence available in the selection panel.
- Compare explains which figures cannot be compared when capture tools or
  layers differ. Reference location changes have their own count and expose
  both sets of source evidence. The cycle tile states its test-file basis,
  and dependency counts prefer their own segment of a shared route.
- Map opens folders and files in a nested scene with an expandable file
  tree, verified source and grouped reference evidence. Test, role and
  minimum-count filters use the same projected directions as the map.
  Verified structure reports add module groups and rule verdicts. Move a
  card to save that position for the snapshot and scope, or reset the
  automatic layout. Settings can show reference counts on the map
  independently of card counts.
- Enter a file in Map to see its definitions, contained members and reference
  sites. Select a definition to see its callers and dependencies inside and
  outside the file. A highlighted reference links to its target when the
  snapshot records the target's source location. File scopes and focused
  definitions can be bookmarked.
- Open definition maps from Summary file rankings and definition changes.
  Compare can open an earlier or later definition using the source from the
  corresponding verified snapshot. Browser Back restores the comparison.

## 0.6.0

If you are upgrading from 0.5.0, existing snapshot schema 0.9 and diff
schema 0.8 bundles still open, and adapters still use contract 0.8.
Gosanja and its Rust adapter are 0.6.0. This release includes the Go
adapter 0.2.1 and TypeScript adapter 0.1.1. To compare Rust revisions
that contain named functions or constants inside function bodies, reindex
both revisions with the 0.6.0 adapter and the same toolchain, layers and
configuration. Older keys can differ even when the source did not change.

### Command line and structure reports

- Print the shipped usage guide with `gosanja llms`. It includes tested
  examples and links to the versioned specifications.
- `structure explain` identifies the input snapshots and shows recorded
  incoming dependencies. Use `explain --config-only FILE` for the policy
  scope, owner and allowed directions before indexing a file. Structure
  commands can write a separate JSON timing record on stderr with
  `--timings`.
- Gosanja 0.6.0 is the first normative writer of
  [structure report schema 0.1](spec/structure.md) for JSON reports and
  exit codes of `structure check` and `structure explain`. Reports still
  encode `format-version: 1`. Validate the shape of archived experimental
  reports before using them. The 0.5.0 explanation lacks required fields.
  Regenerate it with 0.6.0 for consumers of the normative schema.

### Snapshot viewer

- Give the Structure map the workspace, with collapsible file and
  reference drawers and an on-demand source reader. Size cards for their
  names and spread crowded layers.
- Lay out dependencies in layers with shared corridors and separate
  arrival ports. Hover or select a card to highlight its recorded
  directions, or hover a shared line to highlight the directions that
  use it. The default is top-to-bottom. Bookmarks can also preserve a
  left-to-right direction.
- Filter reference sites by recorded role and include the selection in
  bookmarks. Inspect raw provenance at each site and role and provenance
  totals for the selected direction. Call and implementation counts are
  separate recorded rows and can overlap references. The model also
  exposes call coverage and its layer evidence, external target pages,
  directions without a visible edge, and rows with unknown placement.
- Compare two snapshots and their structural diff by module. Inspect
  rename candidates and read verified source side by side. Attach Git
  evidence for definition spans and exact reference sites. Directions
  without site attribution can show counts from file history.
- Keep the navigation rail, Overview tiles and folder paths readable on
  narrow screens. Show why unavailable screens are disabled and give
  recorded gaps room to show their full titles.

### Rust snapshot keys

The embedded `rust-analyzer 0.0.358+gosanja.3` qualifies written constants
and free functions in direct named function bodies when their enclosing
owner is unique. This can change keys, parents and reference targets in
a fresh index. Apply the re-indexing guidance above when comparing such
snapshots.

### Git commit evidence

- Evidence 1.0 and 1.1 now count lines added to a New definition by a pure
  insertion when the lines agree across Git alignments, remain stable
  under same-size hunk shifts and appear in Git's range trace. This
  recovered one definition in the 0.3.0 to 0.4.0 comparison.
- Use `--reference-site-counts` to produce evidence 1.2. Compare can show
  omitted and unchanged reference-site counts for the selected direction
  and test filter. Readers that accept only 1.0 and 1.1 reject 1.2. Use
  `--reference-sites` for those readers.

### Adapter maintenance and repository checks

- Go 0.2.1 separates preflight, source admission and destination handling.
  TypeScript 0.1.1 separates source admission and project configuration
  responsibilities. Both retain their adapter contract and pinned indexers.
- The repository checks declared Cargo dependencies and observed module
  directions for the CLI, Rust adapter, Go and TypeScript adapters,
  viewer Rust and viewer web. The guidance and ownership checks are in
  [the contributor conventions](docs/CONVENTIONS.md).

## 0.5.0

When upgrading from 0.4.0, keep using snapshot schema 0.9, diff schema 0.8,
and adapters implementing contract 0.8. Existing bundles at those versions
can be opened without re-indexing. The Rust adapter follows the workspace
version. The Go and TypeScript adapters are 0.2.0 and 0.1.0.

### Snapshot viewer

The static web viewer opens a snapshot from local files or a URL. Open
**Structure** to explore files and directories in a layered map. Select a
directed arrow to see its recorded reference sites, then attach the indexed
source to read the original lines. Use **Open target** where the snapshot
records an exact definition. The viewer checks each attached file's size and
SHA-256 before displaying its source. It also shows snapshot gaps and coverage.

Build and host the viewer using the instructions in [viewer/README.md](viewer/README.md).
Keep the static asset directory together and serve it over HTTP(S). To load a
snapshot from a different origin, allow the viewer's origin to read the bundle
through CORS. The viewer follows the browser's display language preference,
supports English and Korean, and includes explicit language choices in the URL.

The in-tree Rust model supports native and WebAssembly hosts. It reads the
complete snapshot bundle and exposes coverage with query results. Structure
queries group files, suggest groupings and page through definition neighbors,
dependencies and reference sites. Edges expose original keys, roles and
provenance. The browser reuses the projection across queries for the same
grouping. For large scopes, the viewer computes only the requested page of
structure references. Existing filtering, ordering and results are preserved.
Comparison queries read a diff plus its input snapshots and provide review
groups, coverage and source anchors.

### Structure policy

Add experimental `gosanja structure check` and `gosanja structure explain`.
Checks read a validated snapshot and a `gosanja.toml` policy to report
dependency directions, cycle regressions and the coverage supporting each
finding. Supply a previous snapshot from the same engine and snapshot schema
for regression checks. Use `structure explain` to inspect a module or file.
The experimental policy and JSON report start at version 1. The repository's
self-check uses the report to check workspace package directions with source
evidence, including unresolved targets. See [docs/structure-policy.md](docs/structure-policy.md)
for policy and exit codes.

### Rust validation API

Consumers can call `gosanja_core::validate::read_checked` to obtain parsed rows
and diagnostics from the same validation pass. Check the returned diagnostics
before using the rows. Callers that only need diagnostics can keep using
`validate`.

### Git commit evidence

The native `gosanja-commit-evidence` producer writes a JSON attachment for two
snapshots and their diff. Use Git 2.45 or later and pass the exact comparison
bundles and their source revisions. The producer follows the New revision's
first-parent history and verifies source identity before using line evidence.

The default attachment is version 1.0 and carries definition evidence. Use
`--reference-sites` to emit version 1.1 with evidence for recorded reference
locations. Readers of 1.1 can join each site and its status to the exact
comparison bundles.

Attribution checks unindented Myers, indented Myers and indented Histogram
patch alignments. For Old evidence,
the check uses both patch directions. For New evidence, the contributing
edits must agree across the three forward alignments. If a relevant line or
edit maps differently, the producer withholds attribution. When regenerating
1.0 attachments, some formerly attributed entries now report
`line_mapping_ambiguous`. The 1.0 JSON layout stays compatible. See
[viewer/docs/commit-evidence.md](viewer/docs/commit-evidence.md) for the
attachment and coverage rules.

### Documentation

The README opening explains how maintainers of agent-written code can use
snapshots to understand dependencies and check release candidates.

## 0.4.0

Released on 2026-12-03. When upgrading from 0.3.0:

- **Snapshots and diffs.** This release reads and writes snapshot schema 0.9 and diff
  schema 0.8. Re-index both revisions with 0.4.0 before comparing them and regenerate
  stored diffs from those snapshots.
- **Adapter contract.** Use adapters that report contract 0.8 in `describe` and
  `result.json`. The entries below describe the new optional syntax and result fields
  and record the format versions at the time of each change.
- **Go.** The Go adapter embeds scip-go. Keep Go on `PATH` and remove `SCIP_GO` from
  fixture regeneration commands.
- **TypeScript and JavaScript.** Install the new adapter with Node 22.23.4 or later,
  `npm ci`, and `node indexer/pin.ts apply` in `adapters/typescript`. Link its launcher
  into a directory the engine searches.
- **Rust API.** Update public row and outline constructors for the optional fields
  described below. Handle the new variants in exhaustive matches.

### Local JSX targets in TypeScript outlines

Snapshot 0.9 and adapter contract 0.8 add a `jsx` outline node spanning an element whose
opening tag resolves to a local closure in the same outline. The node records the tag token
and the closure's binding name. The adapter follows the lexically resolved binding and
excludes bindings with additional writes. The graph's keys, references and calls stay
the same. Diff 0.8 requires snapshot 0.9 inputs and includes `jsx` in the outline counts.
Re-index both source revisions with the new engine before comparing them. Adapter authors
should stamp 0.8 in their manifest and result. Rust callers constructing `OutlineNode` can
set `tag` to `None` for other kinds and handle `OutlineKind::Jsx` in exhaustive matches.

### Unresolved TypeScript and JavaScript modules

An unresolved written module specifier is recorded as an `unresolved-module` gap, with
the literal's source range. The TypeScript adapter reads the pinned indexer's existing
resolution results; the base layer can still succeed. Adapter contract 0.7 accepts
optional `unresolved_modules` sites and snapshot 0.8 includes the new gap kind. Diff 0.7
counts the kind on each side. Snapshot readers can use the gap's `file` and `range` to
locate the literal. Adapter authors can omit the field or supply distinct sites in files
admitted by their base index. Rust callers can set `AdapterResult::unresolved_modules`
to `None` when they have no sites and account for `GapKind::UnresolvedModule` in exhaustive
matches.

### TypeScript and JavaScript directive prologues

The TypeScript adapter preserves the written prologue strings of files and function bodies,
including `use client` and `use server`. Snapshot syntax rows and nested closure nodes can
carry `directives`. Paired entity diffs report `directives` and `closure_directives` as
ordered values. These fields describe the source and carry no framework-specific behavior.
This change uses adapter contract 0.7, snapshot 0.8 and diff 0.7. Rust consumers
constructing `SyntaxFact`, `SyntaxRow` or `OutlineNode` can set `directives: None` when
the fact is absent.

### Patched TypeScript indexer

The TypeScript adapter records `scip-typescript 0.6.2+gosanja.9` in its SCIP metadata and
snapshot manifests. After installing its npm lock, apply and verify the patches with
`node indexer/pin.ts apply` from `adapters/typescript`. The adapter contract and snapshot
and diff formats are unchanged.

Compound property assignments, named value re-exports through namespaces, call results
exported as default, and module-level const destructuring now have indexed value bindings
where the TypeScript checker resolves them. CommonJS require destructuring keeps its
existing import resolution. JSX references to the indexed value bindings can carry
`render`.
Direct calls and tags at bare or dotted names shared by a function and a namespace
refer to the function the TypeScript checker resolves, including when an interface or a
type alias shares the name. Other references to the merged name can retain multiple symbols.
A local value that shares its name with an import bringing no value, such as a type-only
import of an interface, is read as itself: calls, JSX tags, property accesses, `typeof` and
shorthand properties refer to the local declaration instead of the imported type, and its
JSX tags carry `render`. Type positions still refer to the import, and a default export of
the name refers to both.
A property or method from an inline intersection type literal has a symbol, including a
computed name that resolves to a literal property key. Parentheses around the literal or
intersection are transparent. When several declarations contribute to a JSX tag member,
its `render` follows the declaration identified by the resolved signature. A JSX tag without
that evidence has no `render` to any of those declarations.
Same-name JSX-callable members use a disambiguator derived from a unique written signature.
When the written signatures do not distinguish the declarations, their keys use an ordinal
and the snapshot marks them as `positional`.

The indexer follows explicit TypeScript project references to source, including when the
declaration outputs are absent. In an initial measurement of unbuilt typescript-eslint,
resolving those imports reduced property definitions from 106,284 to 24,600 and brought
the total entity count from 114,033 to 32,349, close to the built baseline's 32,817.
References spelled only through symbolic links also reach the indexed source. A source
file selected under both its link and its physical path is indexed once.

Type-literal member keys can change once because type literals and lexical locals now
have separate counters and JSX-callable siblings use new disambiguators. Re-index both
revisions with the same patched indexer when comparing snapshots across this upgrade.

### Equal-score diff candidates

Candidates with equal scores prefer the closest definition name line, with byte order
of the new key breaking remaining ties. The scores and row layout stay the same.
The order and membership of the first three candidates can change under diff 0.7.

### Collision-group diff candidates

Removed collision groups with one member kind can now suggest added groups of the
same kind. Their name and parents come from the group, and member definitions and
relations contribute the remaining evidence. The six features and diff 0.7 row
layout stay the same. Consumers can use the group keys in the old and new entity
tables to show the member declarations.

### TypeScript configuration discovery

The TypeScript adapter indexes roots with `jsconfig.json` and configured packages in
pnpm, Yarn and npm workspaces. It reads the original configs and names them as build
targets. A root `tsconfig.json` still takes precedence. The adapter also advertises
`jsconfig.json` and `pnpm-workspace.yaml` as discovery markers. Use `--adapter typescript`
for Yarn and npm workspaces declared only by `package.json`.

### JSX component references

The TypeScript adapter reports the name range and exact indexed value symbol for opening
and self-closing JSX component tags. The value reference carries the `render` role,
including references to classes. Type-only references at the same range and closing
tag references retain their ordinary roles. Intrinsic elements and fragment
delimiters add no render evidence. Hand-written runtime calls keep their ordinary evidence.
The role is available in snapshot 0.8 and diff 0.7. Adapter contract 0.7 accepts optional
`renders` rows whose sites contain `range` and `symbol`. Rust consumers can handle the new
`RefRole::Render` and `SyntaxLine::Renders` variants in exhaustive matches and use
`RenderSite` when constructing those rows.

### Local calls in TypeScript outlines

A call to a proven local function can carry `target`, the name range of one closure in its
own outline. The snapshot preserves the link and omits the corresponding `open-call` gap.
The snapshot schema stays 0.8, the adapter contract 0.7 and the diff schema 0.7. Go and Rust
leave the field unset. Rust callers constructing `gosanja_schema::snapshot::OutlineNode`
can set `target: None` for other nodes.

### Object property names and positional keys

The TypeScript adapter reports source names for numbered object-literal properties with
matching indexed definitions. A snapshot can show `page` with `name_src` pointing to
the syntax adapter, while the symbol and key retain `page0:`. Added and removed diff
entities carry `key_stability: "positional"` when a change in declaration order can shift
their keys.

- **Adapter contract 0.7** accepts optional identity rows in `syntax.jsonl`.
- **Snapshot schema 0.8** adds optional `name_src` and `key_stability`. Consumers that
  need the SCIP descriptor can read `symbol`; `name` can now come from the source.
- **Diff schema 0.7** adds the optional mark to added and removed entity rows. Pairing uses
  the existing rules.
- **Rust API.** Set the new optional fields on `EntityRow` and diff `Description` to
  `None` when the evidence is absent. Exhaustive matches on `SyntaxLine` account for
  the `Identity` variant.

### Closure names in outlines

TypeScript, JavaScript, Go and Rust outlines include the source range of a closure's name
when a declaration directly binds it to one name. This lets a consumer identify the closure
from its source.

- **Snapshot schema 0.7 → 0.8** and **adapter contract 0.6 → 0.7.** The optional `name` range
  appears only on `closure` nodes in `syntax.jsonl`. Rebuild older snapshots to use the new
  reader. Adapter authors must update the version in `describe` and `result.json`; writing the
  field is optional.
- **Diff schema 0.6 → 0.7.** The diff records snapshot 0.8 on each side. Regenerate older
  diffs from snapshots rebuilt with the new engine.
- **Rust API.** `gosanja_schema::snapshot::OutlineNode` gains `name: Option<Range>`. Set it to
  `None` when constructing unnamed nodes.

### Short-circuit operators in outlines

The Rust, Go and TypeScript adapters now record `&&` and `||` as `branch` nodes.
TypeScript and JavaScript also get branches for `??`, `&&=`, `||=` and `??=`.
The left operand's nodes are followed by one `arm` over the right operand, and chains nest
as parsed. Each operator uses an existing node kind and the open string `detail`.

### A TypeScript adapter

`gosanja-adapter-typescript`, in `adapters/typescript`, indexes TypeScript and JavaScript
projects (`.ts`, `.tsx`, `.mts`, `.cts`, `.js`, `.jsx`, `.mjs`, `.cjs`) whose root holds a
`tsconfig.json`, which is its marker. It gives three layers: the base layer from the
scip-typescript 0.6.2 its lock pins, run in an environment of its own; the syntax layer from
TypeScript 6.0.3's parser, in UTF-16 columns, with a row for each file's module, whose outline
is its top-level code, and one for each declaration with its decorators, qualifiers and
outline, whose calls the engine closes over the index's references as `declared`; and the build
layer, one `project` target per tsconfig of the root's reference graph. It has no calls layer.
It needs Node 22.23.4 or later and `npm ci` in its directory, and is installed by linking its
launcher, `bin/gosanja-adapter-typescript`, where the engine finds adapters.
`docs/adapters/typescript.md` says what it does to a project, what it reports and what it
cannot see; Svelte, Vue and Astro components are not indexed.

- **Import roles.** The syntax layer marks indexed names in static imports and named
  re-exports, including TypeScript `import = require(…)` and JavaScript object destructuring
  from CommonJS `require(…)`. The engine adds the `import` role at those sites.
- **Test files.** The build layer marks indexed files with `.test` or `.spec` suffixes
  before a TypeScript or JavaScript extension, and files under `__tests__/`. Entities inherit
  the mark from their file. Runner configuration is outside this rule.
- **Fixtures.** `fixtures/ts-flow` is new, with its snapshot. `fixtures/regenerate.sh` makes
  the TypeScript indexes with the adapter's pinned scip-typescript, so `SCIP_TYPESCRIPT` is
  gone; `ts-basic`'s index is unchanged.
- **The gate.** `scripts/check.sh` runs the adapter's checks offline and needs Node, npm and
  a primed npm cache; `CONTRIBUTING.md` gives the one command that fills it.

### The Go indexer is built in

`gosanja-adapter-go` embeds scip-go and reports it as `0.2.10+gosanja.1` in
index metadata. A host installation of scip-go is no longer needed. Go
still needs to be on `PATH` and is the sole requirement shown by
`gosanja adapter list` for the Go adapter. Go fixture regeneration uses the
adapter's embedded indexer and drops the `SCIP_GO` override.

## 0.3.0

Released on 2026-11-29. What a user of 0.2.0 has to know before the sections below:

- **Snapshots.** The snapshot schema is 0.7 and the diff schema 0.6. This release reads and
  writes only those, so a snapshot made by 0.2.0 has to be made again. Beyond the schema, a
  snapshot of a Rust project differs from 0.2.0's for the same sources: the analyser is
  another, names written inside format strings are references, the cfgs `miri` and
  `rust_analyzer` are no longer taken as set, and a package compiled in several
  configurations has one name. To compare two revisions of a project, index both with this
  release; `docs/diff.md` says why.
- **The Rust adapter's needs.** No `rust-analyzer` on the host; `cargo`, a toolchain from
  1.90 on, and that toolchain's `rust-src` component. `docs/adapters/rust.md`, "What it
  needs".
- **The command line.** `gosanja index --cache <dir>` is new. Nothing was removed.
- **The Rust API.** `gosanja_schema::snapshot::GapKind` has a new variant,
  `LayerDiagnostic`, so a `match` over it without a wildcard needs an arm.
  `gosanja_core::adapter::RunOptions` and `Described::run_with_options` are new;
  `run_with_layers` is unchanged.
- **The adapter contract** stays 0.6. An adapter needs no change.

### A cache that the user names: `gosanja index --cache`

`gosanja index --cache <dir>` lets the adapter keep work between runs in `<dir>/<adapter
name>`, which the engine names to it in the environment variable `GOSANJA_CACHE_DIR`. The
engine refuses, with exit code 2 and before anything is written, a cache that lies inside the
root or at or beneath `--out`, links followed, and `--cache` together with `--scip`. Without
`--cache` it removes `GOSANJA_CACHE_DIR` from the adapter's environment, so a value set in the
user's does not change what the command does.

- **Adapter contract**, still 0.6. Under `index` the contract gains `GOSANJA_CACHE_DIR`: set
  only when the user named a cache, to a directory of that adapter's own outside `--root` and
  `--out`, it is the one place outside `--out` an adapter may write; without it an adapter
  writes nothing outside `--out`. No file the engine or an adapter writes or reads changes,
  an adapter that ignores the variable conforms as it is, and the engine reads results as
  before, so the version does not change. Adapter authors have nothing to change; the Go
  adapter ignores the variable.
- **Rust API.** `adapter::RunOptions` and `Described::run_with_options` are new: they run the
  adapter with the variable set to `RunOptions::cache` or removed. The variable's name is
  `gosanja_schema::contract::CACHE_VARIABLE`. `run_with_layers` keeps its
  signature and still passes the engine's environment to the adapter, the variable included.
- **A mixed install.** An engine of an earlier release passes its environment to the adapter,
  so with it a user who sets `GOSANJA_CACHE_DIR` by hand makes this release's Rust adapter use
  that cache without `--cache`. The adapter refuses a value inside the root or its scratch
  output, but it cannot see the snapshot destination: a value equal to it fills the
  destination, and the engine's publication then refuses that directory, visibly, with
  nothing under the root touched. Engine and adapter ship together and the engine looks
  beside itself first, so this needs an adapter of this release found before the engine's own
  and a variable set by hand.

The Rust adapter keeps its build layer's four `cargo check` runs' directories there, with
what the checks recorded, and uses them again in a later run only for the same adapter, root,
`Cargo.lock`, compiler, Cargo, Cargo configuration and environment, after checking the
content of every file a recorded unit read and of every input a recorded build script
declared; times are not trusted. A unit whose inputs changed has to be built again in the run;
a check that cannot be explained starts the directories empty and runs the four checks from
the first, and stderr says why. Without the cache its checks run as before, byte for byte.
With it, the build layer equals a run without it under the condition Cargo's own incremental
builds rest on: build scripts and procedural macros depend only on inputs declared to Cargo,
not on what a script's earlier run left in its `OUT_DIR` or on the build directories' paths,
and the sources Cargo unpacked are not edited. Since Cargo runs the build scripts and
loads the procedural macros it finds fresh there, the adapter ignores a cache that another
user, anyone, or a group other than the user's own can write. A build script that reads `settings.json` but
declares only `rerun-if-changed=build.rs` keeps the `cfg` it printed for the old file, and a
script that writes a generated file only when its `OUT_DIR` holds none keeps the old file;
`docs/adapters/rust.md` says what else to know.

### Rust adapter: build units, procedural macros and peak memory

This changes neither interface. It changes what a snapshot of some Rust projects holds and
how much memory indexing them takes:

- A compiler invocation that carries `-l`, which Cargo passes for every
  `cargo::rustc-link-lib` a build script prints, no longer makes build membership unknown
  for the whole workspace. Such a workspace, for example one that depends on `aws-lc-sys` or
  `libsqlite3-sys`, now gets file targets and test marks where every file was a
  `targets-incomplete` and `test-unknown` skip before
  (https://github.com/iMUngHee/gosanja/issues/7).
- A workspace with a procedural-macro member no longer fails the base layer with
  `indexer-failed` when Cargo reports split build configurations. Cargo checks such a member
  on its own and emits only metadata for it; that unit now reaches rust-analyzer as a
  procedural macro without a library, and the members that expand the macro use the unit
  that linked one (https://github.com/iMUngHee/gosanja/issues/11).
- On the split path, a procedural macro from outside the project whose root file declares
  every macro it exports reaches rust-analyzer without its own dependencies, and crates only
  it needed leave the graph. The index does not change.
- The build layer's four `cargo check` runs share one pair of build directories, so a later
  check compiles only what the earlier ones did not. A check the earlier ones cannot explain
  runs again in directories of its own, and the adapter says why on stderr.
- The calls layer's build asks for `-C debuginfo=line-tables-only` instead of
  `-C debuginfo=2`, and the IR reader keeps only the metadata fields it reads and reads a
  module in two passes over its file instead of holding its text.

On a 3-member workspace with 388 packages, on 4 CPUs, the medians of three runs went from
6,414 to 5,667 MiB for rust-analyzer, 3,349 to 2,660 MiB for the calls build's compiler,
2,710 to 881 MiB for the adapter itself, 115 to 46 s for the build layer's checks and 358 to
281 s for the whole run, with every snapshot row unchanged.

The snapshots and the diff checked in under `fixtures/` and `spec/examples/` do not change.

### Rust adapter: the analyser is built in

The Rust adapter no longer runs the `rust-analyzer` program of the host. It is built with
rust-analyzer's libraries at one pinned version, 0.0.358, two of them patched in three places
(`adapters/rust/analyser`), and makes the base layer's index in a child process of its own.
Neither interface changes. What changes for a user:

- No `rust-analyzer` is needed on `PATH`, and one that is there is not run. The adapter's
  manifest requires `cargo` alone, so `gosanja adapter list` no longer shows a
  `rust-analyzer` line for it.
- A snapshot names the indexer `rust-analyzer 0.0.358+gosanja.2` where it named the host's
  version, and `result.json` lists that tool only when the analyser was started. The last
  number counts the patch sets applied to the libraries.
- The standard library's sources and the procedural-macro server come from the sysroot of
  the compiler Cargo runs for the project, not of the first `rustc` on `PATH`.
- The base layer judges the compiler Cargo runs for the project. Older than 1.90, it fails
  with the new code `toolchain-unsupported`. Newer than 1.100, a nightly or a beta, it is
  `ok` with the new diagnostic `toolchain-untested`. When the sysroot lacks the standard
  library's sources it is `ok` with the new diagnostic `sysroot-sources-missing`, where
  `rust-analyzer scip` asked rustup to install them. A layer that is `ok` can now carry
  diagnostics, which the adapter contract already allowed.
- A procedural macro that a crate of the build depends on and that cannot be loaded fails
  the base layer with the new code `proc-macro-server-unavailable`. `rust-analyzer scip` went on
  without the macro's expansions and gave an index that looked whole; this is stricter on
  purpose.
- A `rust-project.json` in the analysed root, or above it, is no longer read: the project is
  the root's Cargo workspace. `rust-analyzer scip` preferred such a file to `Cargo.toml`.
- Building the adapter takes rust-analyzer's libraries and their dependencies, about 190
  packages more in `Cargo.lock`.

A project that Cargo builds in more than one configuration (see "Cargo build configurations"
in `docs/adapters/rust.md`) is no longer copied, unit by unit, into the output directory:
each compiler unit is analysed as a crate of its own over the sources where they lie. Two
things follow in a snapshot of such a project:

- A source directory reached through a symbolic link is indexed. The copies were laid out
  by real path, so a module declared through the link found no file there, and its whole
  tree was missing; `serde_derive_internals/src` in serde is such a link. The files behind
  the link then belong to two packages, and the engine treats them as it treats any file
  two packages compile. In serde 1.0.229 that is 379 definitions and 260 externals of
  `serde_derive_internals` where one unresolved module was, 672 `overlapping-bodies` gaps, and the two test functions of `internals/case.rs` lose
  their 23 reference rows and their outlines.
- A `mod` item that the analyser's configuration enables and the compiler's does not (the
  analyser sets `debug_assertions` on every crate, also where a project's dev profile turns
  it off) and whose file the compiler therefore never read was recorded as a definition of its own; it is now a reference to a
  module that is an external.

One patch changes what an index holds on purpose: a name written inside a format string,
as `NAME` in `format!("{NAME}")`, is a reference to its definition
(https://github.com/rust-lang/rust-analyzer/pull/23717, not merged upstream at this
version). Snapshots gain those references and nothing else changes by it: on this
repository 887 occurrences in 54 files, none removed. Of the fixtures only `rust-calls`
has such names, ten of them, all of local variables in `calls-derive/src/lib.rs`, so its
manifest's `dropped_local_references` goes from 128 to 138 and its rows stay as they were.

Apart from that, the index is the one `rust-analyzer scip` 0.0.358 writes, which on the
fixtures and on this repository is the one 0.3.3049 wrote: every checked-in Rust
`index.scip` changes in the indexer version in its header, and every Rust snapshot under
`fixtures/` and `spec/examples/rust-basic` in the indexer version in its manifest.

On a 3-member workspace with 388 packages, on 4 CPUs, the medians of three runs went from
5,661 to 2,488 MiB for the analyser, from 136 to 88 s for its stage and from 283 to 235 s
for the whole run. Building the adapter in release went from 9 to 47 s on 12 CPUs, and its
binary from 6.2 to 33.1 MiB. `docs/research/rust-adapter-measurements.md` has the runs on
seven inputs under "rust-analyzer as libraries inside the adapter".

### Rust adapter: one name for a package in every configuration

This changes neither interface. It changes the snapshot of a project that Cargo builds in
more than one configuration (see "Cargo build configurations" in `docs/adapters/rust.md`),
and for such a project a snapshot made before this change cannot be compared with one made
after it.

A package compiled twice, with other features for a build script or as the dependency of
another target, used to give its second and later units a package name of their own in the
index. Every item of such a package was then two entities over one piece of source, and the
engine, which cannot say which of two bodies over one range a reference belongs to,
attributed the references in them to neither: in three of four such projects measured, more
references were missing from the snapshot than were in it. Every unit now publishes its symbols under the package's name. An item
that is the same in two configurations is one entity with the references of both; a name the
configurations define at different places is a `symbol-collision` group; and a snapshot no
longer says which configuration a definition or a reference comes from. Entity keys that held
`__gosanja_unit_` are gone.

On four public projects built in several configurations, snapshots before and after: serde
1.0.229 went from 10,075 to 25,441 relations and from 38,066 to 6,004 references the engine
could attribute to nothing; clap 4.6.10 from 37,256 to 62,688 and from 43,282 to 606; tokio
1.54.1 from 71,353 to 118,232 and from 78,311 to 0; typst 0.15.1 from 151,197 to 155,032 and
from 7,018 to 0. No definition, reference site or call of the earlier snapshots is missing
from the later ones. `docs/research/rust-adapter-measurements.md` has the comparison.

### Rust adapter: the cfg `rust_analyzer` is no longer taken as set

This changes neither interface. rust-analyzer's libraries set the cfg `rust_analyzer` on the
project's own crates, so an item under `#[cfg(rust_analyzer)]` was indexed although it is
not compiled, and one under `#[cfg(not(rust_analyzer))]`, which is compiled, was not. The
adapter now takes the cfg off again wherever the compiler was not given it. A snapshot
changes where the project's code names `rust_analyzer` in a cfg; nothing checked in under
`fixtures/` or `spec/examples/` does. The rule is in `docs/adapters/rust.md` under "Which
cfgs the analyser takes as set".

### Limiting a run

No interface changes. `docs/adapters.md` has a section, "Limiting a run's memory and time",
with a tested way to stop a run that would take a host into swap or run without end: the
run is started as a transient systemd unit with a memory limit, no swap and a deadline, the
kernel stops every process of it, and `systemd-run` says which limit ended it
(https://github.com/iMUngHee/gosanja/issues/10). The engine itself still has no limit.

### Rust adapter: code is no longer indexed as if built under Miri

This changes neither interface. The adapter's analyser set the cfg `miri` on every crate,
as rust-analyzer's own defaults do, although the compiler sets none in the builds the
adapter observes. A module under `#[cfg(miri)]` was therefore part of the index and one
under `#[cfg(not(miri))]` was not. `miri` is now set only where the compiler was given it.
A snapshot changes where the project's code, or code of a dependency that it refers to,
names `miri` in a cfg: of
seven inputs only tokio 1.54.1 changed, gaining three files, 429 entities and 4,688
relations (tests and the `parking_lot` wrappers that are compiled and were hidden), and
losing the reference to a module that exists only under Miri. `debug_assertions` stays set,
as in the dev profile. `docs/adapters/rust.md` lists, under "Which cfgs the analyser takes
as set", how the analyser's cfgs still differ from the compiler's; the measurement is in
`docs/research/rust-adapter-measurements.md`.

### Rust adapter: a target that does not compile no longer fails the index

This changes neither interface. When Cargo builds a project in more than one configuration
and a target does not compile, the base layer failed with `indexer-failed` and nothing was
published (https://github.com/iMUngHee/gosanja/issues/8). Now the check goes on past the
failure, the target that failed is analysed from its compiler invocation when the compiler
left its dependency file, and the base layer is `ok` with the new diagnostic
`targets-not-compiled`; stderr names each target and what became of it. The layer still
fails when nothing of the workspace's members could be analysed, and when the capture of the
build does not add up. A project whose build succeeds is indexed as before. The rules are in
`docs/adapters/rust.md` under "A target that does not compile".

### Rust adapter: a patched-in copy of a registry package is a dependency

This changes neither interface. It changes the snapshot of a project that keeps, inside the
analysed tree, a path package that Cargo resolves in place of a registry or git package
(`[patch]`, `[replace]` or a `paths` override) and that no workspace member reaches through
dependencies declared by `path`. Such a package was mapped as project code because it lies
under the root. It is now what the package it stands for would be: its files have no rows,
its definitions that project code refers to are externals, and its code compiled into a
member gives no call facts and no `uncorroborated` gap. A workspace member that is also
patched in, and a path dependency kept out of the workspace, are unchanged. Nothing checked
in under `fixtures/` or `spec/examples/` changes. `docs/adapters/rust.md` has the rule under
"Which files are the project's".

### Snapshot schema 0.7

This breaks readers: a 0.7 reader requires a 0.7 snapshot, and `gosanja validate` and
`gosanja diff` refuse a 0.6 one. Index again with this engine.

An adapter can report a layer as `ok` and still give diagnostics in `result.json`; the Rust
adapter's base layer does with `toolchain-untested`, `sysroot-sources-missing` and
`targets-not-compiled`. The engine printed them and stored nothing, so a snapshot made
without the standard library's sources looked like any other. Each distinct code of a layer
the engine keeps is now a row of `gaps.jsonl` of the new kind `layer-diagnostic`, with
`layer`, `scope`, `code` and a `src` naming the adapter and the layer. The message is not
stored. A layer that failed, was discarded or was not requested gives none; a failed layer's
first code stays on its `failed-layer` gap.

A reader of gaps should know that this kind holds every code an adapter gave, including
warnings under which nothing is missing; the adapter's documentation says what a code means.
`validate` refuses such a row whose `scope` does not name exactly one scope entry, whose
entry was not made by the adapter in `src`, or whose layer is not `present` there.

In the Rust API, `gosanja_schema::snapshot::GapKind` gains the variant `LayerDiagnostic`; an
exhaustive `match` needs a new arm.

An `overlapping-bodies` gap named exactly two entities, one row for each pair of bodies that
overlap without nesting. A macro call that produces n items at its own extent gave
n(n-1)/2 rows for one fact. The engine now writes one row for each distinct set of entities
in a file: all the entities whose bodies share an extent in one row, and a row of two for a
pair whose extents differ. A reader has to take every key of `keys`, which holds two or
more. Which bodies own references does not change, so no other row of a snapshot does; the
count of the kind falls wherever several bodies share an extent, in snapshots of unchanged
code as well. A snapshot written by a build of `main` from before this change is still a
0.7 snapshot with rows of two; a `validate` or `diff` of that build refuses a row of three.

### Diff schema 0.6

A diff reads snapshot 0.7 inputs only and records `0.7` as each side's `schema`; a side's
`gaps` counts `layer-diagnostic` rows like any other kind. A 0.6 reader refuses a 0.5 diff.
The files are otherwise as in 0.5.

### Adapter contract 0.6: codes of an `ok` layer are stored

The contract's version and shapes do not change and an adapter has nothing to do. What
changes is what becomes of a diagnostic on a layer whose status is `ok`: its code now
appears in snapshots. An adapter author should give such a code only for a condition a
reader of the snapshot should know of, keep the code stable, and document it.

## 0.2.0 and earlier

### CLI

- `gosanja index` and `gosanja diff` resolve `--out` paths ending in `.` or `..` to an existing
  directory before checking for overlap and deciding whether the output can be replaced.

### Adapter contract 0.6

Declare 0.6 in both the adapter manifest and its result. Adapters can emit tagged import
token rows and impl header and member token rows in the syntax layer.

### Snapshot schema 0.6

The Rust adapter supplies exact written token ranges. The engine marks indexed Rust
imports and re-exports and records their syntax evidence in `syntax_import_sites`.
Existing virtual impl containers gain `impl-self-type` and `impl-trait` links when the
indexed members and header tokens establish those endpoints. Conflicts are recorded as
`ambiguous-impl` gaps. Consumers need a 0.6 reader.

### Diff schema 0.5

Reads snapshot 0.6. Compares impl header links and import roles when syntax is comparable.
When syntax is excluded, restores base reference role buckets and their contribution to
candidate features and package reachability.

### Adapter contract 0.5

Requires 0.5 in both the adapter manifest and its result. The optional build layer can
report targets and file facts in `build.jsonl`. A syntax sidecar can include separate rows
that report test evidence for an item.

### Snapshot schema 0.5

Requires readers of 0.5 and adds `targets.jsonl`, `counts.targets` and `layers.build`.
Files can report target membership, applicable test evidence and Go build constraints.
Entities can carry a test mark derived from item or file evidence.

### Diff schema 0.4

Reads snapshot schema 0.5. The manifest lists `build` when either input has the build layer present
and `test` when either input holds any test mark. These facts are excluded from comparisons.

### Adapter contract 0.4

Breaks 0.3. An engine of 0.4 refuses an adapter that declares 0.3. An adapter has to declare
`0.4` in its manifest and in `result.json`, and may list in the `base` entry's new `merged` the
global SCIP symbols whose definitions at several sites declare one entity, sorted by bytes,
each once. The engine checks the list whatever the base layer's status, and a malformed list
fails the run (exit 3, no snapshot). A global symbol follows the SCIP grammar in full: a scheme
that starts with `local`, such as `locality`, is not one, in `merged` and in an index alike,
where such a symbol is no longer read as a definition or reference. A listed symbol is folded only when its kept sites are two
or more, none has a body and no syntax row is published at any of them; a symbol that is two
distinct things, such as two functions of one name, must not be listed.

### Snapshot schema 0.4

Breaks 0.3. A reader of 0.3 refuses a 0.4 snapshot. An entity may now carry `decls`, its
declaration sites `{file, name}`, sorted and two or more, instead of `def`: one entity declared
at several sites, with the symbol's key and no collision group, members or `symbol-collision`
gap. A reader has to accept a definition without `def`: such an entity has no body and owns no
references, its sites are where it is declared, and relations, `parent`s and `implements` name
it by its key. The validator checks the new form, including that no syntax row is keyed to it.

### Diff schema 0.3

Breaks 0.2. A reader of 0.3 refuses a 0.2 diff, and the diff reads snapshot 0.4 inputs only.
An `added` or `removed` row for an entity declared at several sites has no `file`, as a
group's has none; a collision member's row keeps `file`. An entity with `decls` pairs with a
plain definition of the same symbol, compares `file` and `lines` only when both sides have
`def`, and is never a rename candidate. `fixtures/diff-public` keeps its frozen 0.2 snapshots,
which are refused.

### Go adapter: packages declared in several files

A Go package declared in several files is now one entity with a `decls` entry per file, where
it was a collision group with one member per file and a `symbol-collision` gap: the adapter
lists such packages in `merged`. The package-clause syntax row of a file whose package has
several files is no longer sent, so the `//go:build` lines of those files are not recorded; a
package of one file keeps its row and its tag. Two `init` functions of one package stay a
collision group. `fixtures/go-flow/expected` changes accordingly: `example.com/goflow` has four
`decls`, the snapshot one gap fewer, and tagged.go no package-clause row.

### Go adapter

`gosanja-adapter-go`, a Go program in `adapters/go`, gives the base layer from `scip-go` and
the syntax layer from `go/packages` and `go/types` for one Go module; it changes neither
interface. It has no calls layer, so a snapshot of a Go module made without `--layers`
records the calls layer `absent` with a `missing-layer` gap, and one made with
`--layers base,syntax` records it `not-requested`. What such a snapshot holds that a reader
should know, which [docs/adapters/go.md](docs/adapters/go.md) explains:

- `implements` rows in scip-go's two forms, type to interface and method to interface method;
  `T implements I` is also written when only `*T` has the methods;
- `overlapping-bodies` gaps for the names of one multi-name declaration such as
  `var A, B = f(), g()`, which scip-go gives one shared extent; references inside it belong to
  neither name;
- no `call` node, and so no `open-call` gap, at a conversion or a builtin call;
- `skipped-file` gaps of the base layer with the code `build-constraint` for the files the
  build context leaves out: the host's `GOOS` and `GOARCH`, cgo disabled, tests included.

The adapter runs on Linux and macOS and fails on Windows with `platform-unsupported`. The gate
now needs Go 1.27.3 and a module cache that holds the adapter's build list (`go mod download`
in `adapters/go` once); `scripts/check.sh` checks the Go version and runs `gofmt -l`,
`go vet`, `go test` and `go mod verify` offline, with the module cache and `GOPATH` it reads
once and none of the caller's other Go settings, so a `GOPRIVATE` or `GONOPROXY` cannot send
the go command to the network. `fixtures/go-flow` gains `expected/`, the
snapshot of the fixture through the Go adapter, which `fixtures/regenerate.sh` now rebuilds;
it builds `gosanja-adapter-go` beside the engine, and a `GOSANJA_BIN` directory has to hold
it too.

`spec/adapter-contract.md` gains a worked example, "A conversion in Go". It states the Go
adapter's reporting policy and changes no rule: `call` keeps its meaning for every adapter.

### Adapter contract 0.3

Breaks 0.2. An engine of 0.3 refuses an adapter that declares 0.2. An adapter has to:

- declare `0.3` in its manifest and in `result.json`;
- accept `index --root <dir> --out <dir> [--layers <names>]` with the options in any order.
  `<names>` is a comma-separated list of the layers the run is asked for, `base` always among
  them and only layers the manifest lists; without the option the run is asked for every layer
  the manifest lists. A list it cannot accept makes it exit 2 and write nothing;
- do no work for a layer it was not asked for, write no file of it, and give `result.json` an
  entry for each layer it was asked for and none for another;
- report `builds` only when it was asked for `calls`; then, as before, whether the calls layer
  succeeded or failed.

The engine always passes `--layers`, with the layers the user asked for that the manifest
lists. It compares the contract of `result.json` with the manifest's before it reads anything
else, and refuses a different one with exit 3. It then removes the entries of the layers it
did not pass, and `builds` unless it passed `calls`, before it checks the file against its
schema. Two results that 0.2 handled otherwise: build contexts reported by an adapter that
does not offer the calls layer are no longer copied into the snapshot, and a malformed entry
for a layer the adapter does not offer is dropped unread instead of failing the run.

### Snapshot schema 0.3

Breaks 0.2. A reader of 0.2 refuses a 0.3 snapshot, and `gosanja validate` and `gosanja diff`
refuse a 0.2 snapshot, which has to be indexed again. A reader of 0.3 has to:

- accept `not-requested` as the state of `layers.syntax` and `layers.calls`, never of
  `layers.base`, and read it as a layer that was not asked for: it says nothing about whether
  the adapter offers the layer, and it is not `absent`, which still means asked for and not
  offered, with a `missing-layer` gap, or, in a snapshot made from an index given with `--scip`,
  that there was no adapter to ask, with no gap. A `not-requested` layer has no gap;
- read `builds` as the build contexts the adapter reported in a run that asked for `calls`,
  whether its calls layer succeeded or failed; a snapshot whose run did not ask for `calls`
  has none.

### Diff schema 0.2

Breaks 0.1. A reader of diff 0.2 refuses a diff 0.1, and `gosanja diff` takes inputs of
snapshot schema 0.3 only. A reader of a diff has to accept `not-requested` in each side's
`layers`, and read `not_compared` with one more reason: a layer is left out when either side
did not ask for it. Every pair of states that diff 0.1 could meet keeps its result. An earlier
diff 0.1 at `--out` is replaced like any earlier diff.

Two snapshots made with and without a syntax layer that supplies bodies can differ in compared
rows, because bodies decide which definition owns a reference; `spec/diff.md` and
[docs/diff.md](docs/diff.md) say how. The Rust adapter's syntax layer supplies no bodies.

### Rust adapter: which attributes and compilers the calls layer accepts

This change itself changes neither interface. The calls layer judges attributes in more places and accepts fewer
compilers, and that changes which call rows a snapshot of a Rust project holds:

- An inner attribute at the top of a file no longer withholds every row of the file when it
  is one of the crate-level attributes `no_std`, `no_main`, `no_implicit_prelude`,
  `recursion_limit`, `type_length_limit`, `crate_name`, `crate_type` and `windows_subsystem`,
  or a `feature` that names only rustdoc's documentation gates (`doc_cfg`,
  `doc_notable_trait`, `doc_auto_cfg`). A crate root holding `#![no_std]` now keeps its rows:
  on regex-syntax 0.8.12 the layer gives 1 736 rows, eight more than before, and loses none.
  Any other `feature`, and these names written as outer attributes, still withhold them.
- Every attribute written in a file is now judged, not only those on items. An attribute
  outside the inert list on a statement, an expression, a match arm, a field, a variant, a
  parameter or a generic parameter withholds the calls on that node's lines, and an inner
  attribute in a function body or a block those of its owner. So does syntax the parser keeps
  as unparsed tokens, as `become`. Rows that a snapshot held before can therefore go.
- A module whose compiler is not a stable release, as `1.102.0-nightly` or `1.100.0-beta.3`,
  makes the calls layer fail with `build-unsupported`. A project built with a nightly or beta
  toolchain gets the base and syntax layers and no calls layer.

The snapshots and the diff checked in under `fixtures/` and `spec/examples/` do not change.

[docs/adapters/rust.md](docs/adapters/rust.md) gives the rule, which node owns which lines,
and why the admitted inner attributes cannot make a row false. It also names a path the rule
cannot close: a stable compiler unlocked with `RUSTC_BOOTSTRAP`, from the environment or
Cargo's `[env]`, with features injected by flags such as `-Z crate-attr`, is outside what the
layer trusts and can produce false rows.

### Rust adapter: the calls layer

`gosanja-adapter-rust` now gives the calls layer. The calls layer itself changes neither
interface. The versions above move for the choice of layers, which lets a run leave out the
calls layer and its build, so an adapter or a reader of this release follows them. What a
snapshot of a Rust project now holds:

- `call` relations with `src: adapter:rust/calls`, `mechanism: static` and
  `resolution: direct`, one evidence entry per call instruction that passes the layer's five
  checks (49 on ryu 1.0.23), each with its site and the build context it
  was observed in;
- one build context per compiled library and binary target under `scopes[].builds`, and
  `layers.calls` `present`, or `failed` with a code when the build or its IR cannot be used;
- `skipped-file` gaps of the calls layer, with one of the codes `indirect-call`,
  `no-debug-location`, `callee-unresolved`, `parse-failed` and `uncorroborated`.

Indexing a Rust project now compiles it, so it needs a linker and the time and disk of a debug
build: on ryu 1.0.23, 7 to 8 seconds and 92 MiB under the adapter's output directory. When
the build fails, only the calls layer fails. [docs/adapters/rust.md](docs/adapters/rust.md)
says what a call relation claims, what is withheld and why.

The snapshots checked in under `fixtures/` that hold the Rust adapter's output now carry the
calls layer. `diff-basic`'s new side builds one binary more than its old side, so their build
contexts differ, and the diff of the two (`fixtures/diff-basic/expected` and
`spec/examples/diff-basic`) now has `not_compared: ["calls"]`; its other rows are unchanged.

`fixtures/regenerate.sh` now indexes the Rust fixtures in an environment it makes:

- the pinned toolchain;
- a home and a Cargo home that hold no configuration;
- of the caller's environment, only `PATH` (with the indexer's directory first) and rustup's
  home, `RUSTUP_HOME` or the one under `HOME`.

It takes `--out <dir>` to write elsewhere. It refuses a snapshot whose calls layer is not
present or lacks the fixture's control relation, which `fixtures/README.md` names.
`scripts/check-live.sh` compares a fresh run with the checked-in files and no longer writes
them, and checks ryu 1.0.23's call counts.

### Diff schema 0.1

A new interface, specified in [spec/diff.md](spec/diff.md): the directory `gosanja diff`
writes, five files marked by `format: "gosanja-diff"` in its manifest. A reader of a diff
has to:

- read a row as a difference between two recorded snapshots, not as a change of the code,
  and weigh it with each side's gap counts and layer states in the manifest;
- take identity across the two sides from the pairing rules alone: a row names an entity by
  `old` and `new`, and two keys that are equal as text are not the same thing unless they are
  paired;
- read `candidates.jsonl` as suggestions with their evidence, never as renames or moves;
- treat a comparison named in `not_compared` as not made: the absence of rows of that kind
  says nothing.

A diff of snapshot schema 0.2 only: both inputs are refused unless they are 0.2.

### Snapshot schema 0.2

Breaks 0.1. A reader written for 0.1 must refuse a 0.2 snapshot until it is upgraded. An
upgraded reader has to:

- know the gap `skipped-file` (`file`, `layer`, `code`), whose provenance may name the base
  layer of an adapter, as in `adapter:rust/base`;
- accept a `call` node of an outline without `callee`, and read the `range` of an `open-call`
  gap as the whole call node when the node had no callee token.

### Adapter contract 0.2

Breaks 0.1. A 0.2 engine refuses an adapter that declares 0.1; an adapter has to declare
`0.2`. New for adapters, all optional:

- `markers` in the manifest: file names whose presence in a project root lets the engine
  choose the adapter when the user names none;
- `skipped` on a layer of `result.json`: files the layer could not process, in whole or in part;
- a `call` node may leave out `callee` when the callee is not a name. An adapter must no
  longer put anything but a name token there.

The rule that an adapter and its tools write nothing under the root now states its scope:
it does not cover code of the analysed project that the project's own build runs, nor a
destination that the project's or the user's configuration gives a tool. An adapter
documents which of these it runs or leaves in force.

### gosanja 0.2.0

- `gosanja index --root <dir> --out <dir>` finds the installed adapters, executables named
  `gosanja-adapter-<name>`, and runs the one whose marker file is in the root.
- `gosanja-adapter-rust`, the first language adapter: a base layer from `rust-analyzer scip`
  and a syntax layer read with `syn`. What it needs, reports and cannot see is in
  [docs/adapters/rust.md](docs/adapters/rust.md).
- `gosanja adapter list` shows the installed adapters and whether the tools they require are
  on `PATH`.
- `--adapter` and `adapter describe` take an adapter name or a path. **Changed:** a bare word
  is now an adapter name and is no longer run as a program found on `PATH`; to run a program,
  give its path.
- `gosanja index --layers <names>` asks the adapter for some of its layers, for example
  `--layers base,syntax` to leave out the calls layer and, with the Rust adapter, the build it
  needs; the base indexer may still build the project's build scripts and procedural macros.
  Without the option all layers are asked for and the snapshot is as before, apart from the
  versions and the two cases under Adapter contract 0.3. An invalid list, and `--layers`
  with `--scip`, exit 2 before any adapter runs. The adapter is chosen as before; the list
  plays no part. How to choose and what changes between snapshots of different lists is in
  [docs/adapters.md](docs/adapters.md#choosing-layers).
- `gosanja-adapter-rust index` takes `--layers`: without `calls` it runs no calls build,
  without `syntax` it does not read the sources for the syntax layer, and the base layer's
  status no longer depends on the syntax layer's.
- When an adapter's base layer fails, the error names the adapter's first diagnostic code.
- The adapter cache directory may not lie in the output directory.
- `gosanja diff <old> <new> --out <dir>` compares two snapshots and writes a diff (diff schema
  0.2). It exits 2 for an input of another schema or with no scope or several, and for an
  output that is, contains or lies inside an input, or that is a non-empty directory other
  than an earlier diff; it exits 3 for an input that fails validation. How to read a diff is
  in [docs/diff.md](docs/diff.md).
- `gosanja validate` also reports `parent-cycle`, a chain of `parent` or `member_of` that
  returns to itself, and `invalid-symbol`, a `symbol` that is not a global SCIP symbol. A
  snapshot that holds either now fails validation; the engine writes neither.
- `gosanja validate` also reports `package-mismatch`, an `externals.jsonl` row whose
  `package` manager, name or version is not the one its `symbol` states, as
  `spec/snapshot.md` requires. A snapshot that holds one now fails validation, and
  `gosanja diff` refuses it; the engine writes none.
- Rust API: `AdapterManifest` and `LayerResult` have new fields that a struct literal must
  give; `GapKind` has a new variant that an exhaustive `match` must handle;
  `adapter::describe` takes an `Invocation` and returns a `Described`, and running the adapter
  is `Described::run`. New: `publish::publish_guarded` publishes to a path that may not
  overlap any of a list of protected directories and replaces only an earlier output with a
  given `format` marker (`publish::publish` is unchanged); `diff::compare` takes two
  snapshot directories, refuses either by its manifest's schema before any table is read, and
  then validates and compares them; `write::write_diff` and `write::serialise_diff` write the
  result. `LayerState` has the variant `NotRequested`, which an exhaustive `match` must
  handle. `Described::run` keeps its signature and asks for every known layer;
  `Described::run_with_layers` takes a `contract::LayerRequest`, which parses a `--layers`
  list.

### Snapshot schema 0.1

First version. A snapshot is a directory of `manifest.json`, `files.jsonl`, `entities.jsonl`,
`externals.jsonl`, `relations.jsonl`, `syntax.jsonl` and `gaps.jsonl`, specified in
[spec/snapshot.md](spec/snapshot.md).

### Adapter contract 0.1

First version. An adapter answers `describe` and `index`, and writes `result.json`,
`index.scip` and optionally `syntax.jsonl` and `calls.jsonl`, specified in
[spec/adapter-contract.md](spec/adapter-contract.md).

### gosanja 0.1.0

- `gosanja index` builds a snapshot from a SCIP index or from an adapter.
- `gosanja validate` checks a snapshot against the specification.
- `gosanja adapter describe` prints an adapter's manifest.
