# Experimental structure policy

Run a policy against a Gosanja snapshot from the root that contains `gosanja.toml`.
The commands use the recorded facts and do not need the indexed source tree. Use
`--config` to select a declaration at another path. Paths within the declaration
are relative to the indexed root.

```sh
gosanja structure check snapshot --format json
gosanja structure check snapshot --previous previous-snapshot
gosanja structure explain snapshot gosanja-core
gosanja structure explain --config-only crates/core/src/graph.rs
```

## Starting from the structure you have

```sh
gosanja index --root . --out ../map
gosanja structure draft ../map > gosanja.draft.toml
gosanja structure check ../map --config gosanja.draft.toml
```

`draft` prints a policy that allows the directions the snapshot shows. The check of the same snapshot
finds no violation, and later a new direction between two modules is one, apart from the exceptions
listed below. Read the draft, change it and keep it as `gosanja.toml`. Each line says how many
references stand behind a direction. Modules that depend on each other in a circle are named above the
rule.

```text
# These 2 modules depend on each other in a circle: helper, jsx.
allowed = [
  { from = "helper", to = "jsx" }, # 9 references, 51 the other way
  { from = "jsx", to = "helper" }, # 51 references, 9 the other way
  { from = "jsx", to = "utils" }, # 249 references
]
```

The draft is what the code is, not what it should be. Remove the lines that you do not want, starting
with the direction that has fewer references, and the check lists the places to change. Rename or
join modules as you like, and add a `description` that says what each one is for.

Modules come from the directories. The command opens each directory that holds more than half of the
production files, and takes the entries of the opened ones as modules: a directory, a file, or both
when they share a name, as `router.ts` and `router/` do. The files of one Go package are one module.
The check does not look inside a module, so a draft can be too coarse for what you want to hold.
Its first lines name the largest directory that can be cut further and the command that cuts it.
Directories that you name, as in `gosanja structure draft ../map crates/core`, are opened with those
around them and no others.

Some things a check under the draft does not say:

- **New files.** One outside every module passes the check and fails
  [`gosanja structure review`](#reviewing-a-release).
- **Other builds.** Files and parts of files for another platform or feature are not in the snapshot.
  The draft counts them and sets `selected-builds-only`, so the check passes without them. To cover
  them, [check several builds](#checking-several-builds-of-one-revision) together.
- **Tests.** They are left out by the marks of the [syntax and build layers](#test-code). Without
  those layers the command refuses the snapshot.
- **Rust modules.** `mod order;`, `pub(crate)` and the names on a path such as `crate::order::Id` refer to
  modules. When nothing else makes a direction between two parts of one crate, the draft leaves these
  references out with `exclude-target-kinds`, because `Id` has one of its own. This holds for the whole
  rule. The use of a module or a crate that only re-exports `Id` is lost with them, and so is
  `use order::*`. The draft names the directions between crates that go this way. When it cuts no
  crate into parts, it leaves nothing out.

When the snapshot cannot judge a direction, such as one whose code may be a test, the draft leaves it
out, the command says so on standard error, and the check exits with 4.

## Drawing the modules

```sh
gosanja structure diagram ../map > modules.mmd
```

`diagram` prints the modules of a rule and the directions that the snapshot shows between them as a
[Mermaid](https://mermaid.js.org/) flowchart, which GitHub and other hosts render in a Markdown file
inside a `mermaid` code block. It takes the first rule of the policy that groups by module or
workspace package. Choose another one with `--rule <name>`.

```mermaid
---
title: "modules: 6 of 8 directions drawn, solid arrows lead along the rest; dotted arrows close circles"
---
%% Written by `gosanja structure diagram`. Tests are left out.
flowchart TD
  web
  jobs
  orders
  billing
  store
  web --> orders
  jobs --> billing
  orders --> billing
  billing --> store
  billing -.-> orders
  web ==>|not allowed| jobs
  linkStyle 5 stroke:#d1242f,color:#d1242f
  %% Not drawn, because solid arrows lead there:
  %% web --> store
  %% orders --> store
```

The picture leaves out an allowed direction when solid arrows already lead from the one module to the
other. Here `web` uses `store` directly, and the way over `orders` and `billing` stands for it. The
title counts what is drawn, and comments at the end of the text list the rest.

| In the picture | Meaning |
| --- | --- |
| solid arrow | An allowed direction. |
| dotted arrow | An allowed direction that closes a circle with solid arrows. |
| dotted arrow, "not settled" | The check holds its judgment. Or the rule does not allow the direction, and its only references are to a package without a definition in the snapshot. |
| thick arrow, "not allowed" | A violation. It is always drawn, and so is one that only tests commit. |
| module with a dashed border | It may have more directions than the picture shows, and the check holds its judgment of them. |

Every direction in a circle depends on the others, so which of them are dotted is a choice. The
command takes those that open every circle with the fewest references and prints them on standard
error with their counts. This makes them the first ones to look at. It does not make them wrong. A
circle of more than 18 modules is drawn with solid arrows only, together with the directions that only
such a circle leads along. A comment and standard error say so.

Under a rule with `exclude-tests`, as in a draft, the picture is without test code. Under another rule
that allows directions, a comment lists those that only tests have, and a rule about cycles counts tests
like other code. Such a rule names no direction to allow, so every direction is drawn as an allowed one,
and those that close a circle are dotted.

The text holds no counts of references and no snapshot name. It changes when a direction between two
modules does, when the references in a circle shift so far that other arrows close it, and when the
snapshot can judge more or less than before. When you keep the text in the repository, most commits
leave it as it is.

The command exits with 0 when there are violations. Use [`gosanja structure
check`](#rules-and-verdicts) to fail a build. It refuses a policy without a rule between modules or
workspace packages, and a snapshot without the layers that the rule needs.

## Splitting a cycle

```sh
gosanja structure cycles ../map
```

`cycles` lists the groups of files that all reach each other by references, the largest first, and the
directions that each split a group when it alone is gone. It needs no policy.

```text
1 cycle with 4 of 6 files. Tests are left out.

4 files with 5 directions between them
  src/cart.ts
  src/orders.ts
  src/price.ts
  src/store.ts
  Removing any one of 5 directions splits it. The most effective first:
    src/cart.ts -> src/orders.ts
      1 reference to submit at src/cart.ts:21
      leaves a cycle of 2 files, and 2 files in none
    src/price.ts -> src/cart.ts
      2 references to Cart at src/price.ts:3,9
      leaves a cycle of 2 files, and 2 files in none
    ...
```

The first direction leaves the fewest pairs of files that reach each other. Where two leave the same
number, the one with fewer references comes first. Removing a direction means that all its references go
and that nothing takes their place, neither directly nor through other files. This is computed from
the snapshot. Edit the code, index again and run the command on the new snapshot to see what happened.
A frequent direction often splits nothing, because other files lead the same way. When no single
direction splits a group, the command says so.

Which of the directions should go is your decision. The names after `to` are what the one file uses
of the other. When there are few of them, moving them to a file of their own can be enough.

- **Rust.** A path such as `crate::order::Id` counts for the file of `Id` and not for those of the modules
  on the way. `mod order;` and `pub(crate)` do not count either. The use of a module that only re-exports
  `Id` is lost with them. The first line says that references to `rust:module` are left out.
- **Go.** The compiler refuses cycles between packages, so each group is inside one package. References to
  a package itself (`go:package`), such as an import, cannot be part of a group and are left out.
- **Tests** are left out by the marks of the [syntax and build layers](#test-code). When a part of the
  snapshot lacks them, tests count like other code, and the first line says so.

`--rule <name>` takes the groups, the scope and the other settings of a rule in `gosanja.toml`, or in
the policy that `--config` or `--snapshot-config` selects. With a rule that has `group-by = "module"`
the command lists the modules in a circle. It lists every reference of a direction, also under a rule
with `reference-site = "first"`, because a direction is gone only with its last one. `--all` lists
everything that is cut otherwise.

A section "Not covered above" follows when the snapshot does not settle every reference. A file
can be missing from the index, a reference can have more than one possible place, or an adapter can
have failed. The section says how many files or modules this concerns, or that it can be any of them.
A listed direction that can have more references because of a certain file or module says so. With
`--rule` the command refuses a snapshot without a layer that the rule needs.

The command exits with 0 whether or not there are cycles. To fail a build when there is one, or when
they grow, use a [rule about cycles](#refusing-cycles).

## Reading a policy

`explain` accepts a declared module or a repository-relative file. It prints the
module's description, declared paths, resolved files, allowed directions, observed
violations, incoming dependency evidence, and relevant evidence gaps. For a
file, it names every matching module. Use `--config-only` for a declaration
explanation without a snapshot.
Single-build `check` and `explain` accept `--format text` (default) and `--format json`. The
[structure report specification](../spec/structure.md) defines the JSON
reports and exit codes. The policy's TOML `format-version` is independent of
the report version.

If you receive a snapshot with an attached structure report, you can check it
outside the original project. The same commands accept a directory or a
snapshot bundle.

```sh
gosanja structure check candidate.gj --snapshot-config
gosanja structure explain candidate.gj src/lib.rs --snapshot-config
gosanja structure review candidate.gj --snapshot-config --previous baseline.gj --previous-snapshot-config
```

`--snapshot-config` verifies the attachment and applies the candidate's
policy to the recorded facts. It recomputes the result, even when the
attachment already contains a verdict. By default, the previous snapshot
supplies only facts. To compare permissions as well, add
`--previous-snapshot-config` to read its verified policy, or supply
`--previous-config FILE` to read a separate policy.
A missing, partial or inconsistent attachment fails with exit 3. For a bare
policy in a directory, pass its path with `--config`. Without either option
the command continues to read `gosanja.toml` in the working directory.

The text check lists violations and their locations before the inventory.
Check reports identify the snapshot and the exact policy, count each
declared permission, and show observed directions and violation sites.
Counts follow the rule's filters and carry any evidence holds. See the
[direction fields](../spec/structure.md#rules-and-directions) for their
scope and meaning.

`gosanja index` automatically evaluates a `gosanja.toml` in the indexed
root and includes the report and original policy in the snapshot or
`.gj`. `pack` preserves a validated attachment or evaluates a bare
directory policy. Use `pack --config FILE` where there are no reserved
attachment files. Sharing an attached export shares the policy text,
including comments. Use `--without-structure-report` on index or pack
to omit it and its report. Source capture is controlled separately by
`--without-sources`. A reported violation or indeterminate rule still
produces an export. An attached cycle check has a single snapshot, so its
comparison is indeterminate until a separate check supplies a baseline.
See [snapshot bundles and attachments](../spec/snapshot-bundle.md).

## Checking several builds of one revision

Index the same checkout once for each build you ship. A file excluded on
Linux can be checked on Windows. The command checks cycles separately
so edges exclusive to different builds cannot form a false cycle.

```sh
gosanja index --root . --target linux-amd64 --out ../linux
gosanja index --root . --target windows-amd64 --features debug,selfupdate --out ../windows
gosanja structure check ../linux --also ../windows
gosanja structure check ../linux --also ../windows --previous ../old-windows --previous ../old-linux
```

Repeat `--also` for each additional snapshot. Use a single policy for all
builds. With `--snapshot-config`, the first snapshot supplies it. Output is
text only. Identical violations and holds appear once per rule, with the
builds that share them. Site lists or counts that differ appear separately.
The summary names each target and its features. For module rules,
`unassigned-file` identifies each indexed path outside all declared modules and
the builds that saw it. The check reports this as a note. Use `review` on the
individual snapshot to enforce module assignment. A permission appears as
unused only when every build has complete evidence for that direction. Exit 1 takes precedence over 4. Exit 0
covers only the builds you supplied.

Each snapshot must record one adapter scope and a distinct build context.
All snapshots of a revision must agree on their tools and SHA-256 wherever a
path was indexed more than once. If the inventories of indexed and base-skipped
files differ, the check requires at least one indexed file common to all builds.
It then warns about each path a build neither indexed nor reported skipping.
The warning leaves the verdict on observed dependencies intact. A discrepancy
among current builds suppresses suggestions to remove unused permissions.
Verify that the builds used the same source before acting on the verdict.
Skipped files lack hashes, so the check cannot establish whether a file seen
in only one build was identical in the others.

Only a base `build-constraint` skip can be covered by a document in
another build. A module made entirely of such files can therefore be
absent on one target. Files skipped everywhere, unreadable files and
missing layers still follow the ordinary coverage rules.

A [Rust platform condition](adapters/rust.md#choosing-a-platform) can exclude just
one function in a shared file. The notice then points to its starting line. To cover
the gap, another build must include the whole region. For example, Linux and Windows
can cover opposite functions in the same file, while a third function under
`cfg(target_arch = "aarch64")` still needs a build for that architecture.

If a project checks only the platforms supplied to each run, set
`selected-builds-only = true` in `[scope]`. Uncovered build constraints then
appear as observation notes. An observed violation still fails the check, as does
missing evidence for reasons such as a read error. The default holds judgment
on dependencies that may be missing in other builds. The text of a held check
counts those places, names the first and repeats the ways out.

For `no-cycle-regression` rules, pass one `--previous` per build. The command pairs
builds by target and features, regardless of argument order. Each
revision supplies its own coverage. Single-build comparisons also
reject conflicting recorded contexts. When only one side records a
context, check the older build settings before trusting the comparison.
The command warns on standard error unless you request `--timings`,
which records the available context in the JSON timing report.

## Reviewing a release

Use `review` for a stricter check with human-readable output. It prints its
decision and the extra findings first, then the ordinary check so you can
see the evidence and tell which judgment changed.

```sh
gosanja structure review candidate --config gosanja.toml
gosanja structure review candidate --previous baseline \
  --config gosanja.toml --previous-config baseline.toml
```

- **Source files outside the index.** Review lists each in-scope file with
  the base code `unobserved-source` unless a scope recorded the file or
  explained why it was skipped. With `--brief --previous BASELINE`, review
  names newly listed paths and counts those already listed. Omit `--brief`
  to see every path. Check the project configuration or try another build.
  The TypeScript and Rust adapters report such files. The file may still be
  imported, or be a Rust module behind a feature that is off. A
  listing alone has no effect on the verdict. To require that a file be
  indexed and placed, use [`--require-file`](#check-the-files-you-edited).
- **Module assignment.** Each indexed file in scope must match exactly one
  module in each `group-by = "module"` rule. The rule's test-file exclusions
  still apply. If a dependency moves behind an unassigned file, the file
  itself is the finding. Review does not infer a transitive violation.
  With `--previous`, the finding says whether the same path was indexed
  before. A path alone cannot establish a rename. File and workspace-package
  rules keep their own placement semantics.
- **New mutual reachability.** With a `no-cycle-regression` rule, supply
  `--previous` as for `check`. Review also counts unordered pairs of distinct
  nodes that can now reach each other through the graph but could not before.
  Replacing an a ↔ b cycle with c ↔ d creates one new pair even if both
  totals stay constant. When pairs are no longer observed, review prints
  that count separately, including with `--brief`. Splitting a four-file
  cycle into two two-file cycles loses four pairs and creates none. Lost
  pairs never offset new ones. File rules compare paths, so renaming a
  file in a cycle can make one pair disappear and another appear.
  Use stable module names to compare across file moves. One
  example round trip per affected component has the check's usual limits on
  edges and source sites. Missing baselines, incomparable inputs, evidence
  holds and paths without an owner under module rules prevent a definitive
  pair comparison. A `no-cycles` rule needs no baseline: the ordinary check
  that review includes names each cycle.
- **Policy changes.** Review compares permissions on the *same candidate facts*.
  Supplying `--previous-config FILE` works independently of `--previous`,
  which compares graphs under the current rules. A newly permitted observed
  dependency requires review even when gaps may hide other sites. The output
  includes up to three source sites per newly permitted direction under the
  previous rule, so you can inspect the uses that stopped failing. Widening a test-only permission affects just
  production references. When a layer that tells tests apart is missing, the comparison
  holds if it cannot distinguish production from test use. A new permission with no observed use is informational.
  Unresolved or held evidence cannot establish that the permission is unused.
  Rule names must match. Removing a rule or changing its observation basis
  (including scope, grouping, relevant module declarations, filters or
  comparison metrics) holds the comparison. A new rule runs normally.

A violation, including an extra review finding that requires action, exits
1. A held judgment without a violation exits 4. Exit 0 means neither was
found in the observed scope. The [exit contract](../spec/structure.md#invocation-and-exit-codes)
covers errors. To get machine-readable evidence use `check --format json`;
review leaves all stored reports and their versions unchanged.

### Check the files you edited

A successful policy check can leave files outside its scope. For example,
if `include` lists four files by name, a new fifth file can go unnoticed.
Use directory prefixes when the policy should cover future files. Before
creating a file, inspect how the policy would treat its path. After editing,
index again and validate the result against the checkout.

```sh
gosanja structure explain --config-only src/bridge.ts
gosanja index --root . --layers base,syntax,build --out ../candidate
gosanja validate ../candidate --root .
gosanja structure review ../candidate --brief --require-file src/bridge.ts --require-file src/client.ts
```

The last command checks the whole policy and requires both files. Use the
current names of added, modified or moved source files. Omit deletions.
Pass each path relative to the indexed root with forward slashes. Keep the
same layers as the baseline and add `--previous BASE` for `no-cycle-regression` rules.

| Required file | Consequence |
| --- | --- |
| Outside `include`, explicitly excluded, or indexed but excluded as a test by every rule | Violation (1). Check the scope and what the rules take as [test code](#test-code). |
| In scope but missing, or listed without a language, definition or declaration | Indeterminate (4). Check the index root, selected adapters and gaps. |
| Indexed but no applicable rule places it | Indeterminate (4) unless there is a violation. A missing owner under a module rule remains a violation. |
| Placed by at least one applicable rule | The other checks still decide the outcome. A file that may be a test counts as placed, and its references that the policy does not allow are held (4). |

Package rules use compiler evidence for placement. Membership does not prove
that every reference was resolved or that the snapshot is current.
`--brief` keeps review findings, ordinary violations and counts. Drop it to
inspect coverage notices, observed directions and input identities. For
automation, use the exit code. A held check needs investigation even when
there are zero confirmed violations.

## Scope and groups

Set `format-version = 1` and `[scope].include`. Use `.` for the whole indexed
root, `dir/` for a directory tree and `dir/file.rs` for a single file. The optional
`exclude` list takes the same forms. A named `[[module]]` declares `name`, `paths`
and an optional `description`. Rules choose groups with `group-by`:

- `file` uses individual source files.
- `module` uses the declared paths. Empty groups and overlapping matches can hold
  the affected directions. Unassigned files are reported as advisories.
- `workspace-package` uses the declared `package = { manager = "…", name = "…" }`
  and the SCIP package identities of the endpoints. `paths` also describes the
  files in scope for coverage and guidance.

Use both an exact file and a directory prefix to declare one module for an
entry file and its supporting files. Add this module to the policy.

    [[module]]
    name = "foo"
    paths = ["src/foo.rs", "src/foo/"]

A rule with `group-by = "module"` treats their mutual references as internal to
`foo`. A rule with `group-by = "file"` can report a cycle between the files.

Each rule chooses `relations` from `ref` and `implements` (default `ref`).
A `ref` covers an interface or trait that the code names. In Go a type
implements an interface without naming it, so with `implements` a package
depends on every package whose interface its types happen to satisfy, such as
a small one that a caller declares for itself. Leave it out there unless you
want that.
`reference-site = "all"` counts all recorded sites and
`reference-site = "first"` the first one of each relation. The default is `all`, and `first` for a
rule that describes its [tests](#test-code) with patterns. `exclude-target-kinds` takes
literal snapshot kinds. Use `target-placement = "direct-definition"` to count only targets with
`def.file`. The default `unique-group` also accepts multiple declarations that
resolve to one group. For a virtual container, it checks the child definitions for
agreement.
Both rules examine internal edges between different groups.

### Test code

`exclude-tests = true` leaves out references from and to test code, and a permission with
`scope = "test"` covers only those. Neither needs a description of the project's tests: the
snapshot [marks the files and definitions](../spec/snapshot.md#test-code) that its adapter found to
be test code. In Rust these are test and bench targets, files that only a test configuration
compiles and items that only `cfg(test)` keeps, but not a `#[test]` function in other code. In Go
they are `_test.go` files, and in TypeScript and JavaScript `*.test.*` and `*.spec.*` files and
those under `__tests__/`.

- The marks come from the build and syntax layers, which `gosanja index` includes unless
  `--layers` leaves them out. A reference that may be a test although nothing marks it is held as
  `test-classification-unavailable`, because the layer is missing or its gaps name the file.
  Other references are judged. A comparison of cycles is held as a whole when a layer is missing.
- With `reference-site = "first"`, a relation whose first site is a test counts as a test with its
  production sites, such as an import that a Go package has both in `aaa_test.go` and in `main.go`.
- A file that the selected build leaves out, such as `pipe_windows_test.go` on Linux, has no mark.
  Index the other build too, or set `selected-builds-only = true` in `[scope]`.

Declare a pattern when the project calls something else a test, such as helpers in `testutil/`. A
rule with `test-site-pattern` or `test-attribute-pattern` does not read the marks, so the patterns
have to describe all of its tests:

- `test-site-pattern` matches repository-relative paths.
- `test-attribute-pattern` matches syntax attributes after whitespace removal and requires the
  syntax layer. An attribute written elsewhere, such as the gate of Rust's
  `#[cfg(test)] mod checks;`, belongs to no definition in `checks.rs`: add that file to
  `test-site-pattern`.
- With `test-entity-and-ancestors = true` both endpoint definitions and their ancestors are
  checked too. An entity declared in several files, such as a Go package, is a test only when
  `test-site-pattern` matches all of them.
- `reference-site` is `first` unless the rule says `all`.

## Rules and verdicts

`kind = "allowed-dependencies"` takes `allowed` entries with `from` and `to`.
An entry with `scope = "test"` permits that direction only at test sites. See
the [repository declaration](../gosanja.toml) for an example.

### Refusing cycles

Two kinds of rule judge cycles. Use `no-cycles` where there is none, such as between modules that
form layers. Use `no-cycle-regression` where there are some, to keep them from growing. A policy can
have both, for example one between modules and one between files.

`kind = "no-cycles"` refuses every group of modules, files or packages that all reach each other. It
needs no previous snapshot and no list of allowed directions, so a new direction passes as long as it
closes no cycle:

```toml
format-version = 1
[scope]
include = ["src/"]

[[module]]
name = "orders"
paths = ["src/orders.ts", "src/orders/"]

[[module]]
name = "store"
paths = ["src/store/"]

[[rule]]
name = "layers"
kind = "no-cycles"
group-by = "module"
exclude-tests = true
```

For modules inside one Rust crate add `exclude-target-kinds = ["rust:module"]`, because `mod orders;` and
the names on a path refer to modules, which closes a cycle with nearly every child.

A violation names the members and one way around, with the places in the source:

```text
cycle of 2: orders, store
```

It is one violation however many cycles run through these members. `gosanja structure cycles <snapshot>
--rule layers` lists the directions that each split it.

When something is missing from the index, the rule holds its judgment (4) only if what is missing
could close a cycle. For example, a reference that can mean a definition in either of two modules
changes nothing when neither of them leads back. A file that could not be read can refer to
everything and be referred to by everything, so one in a module that the rule judges holds it, unless
the rule leaves the file out as a test. The report says which directions are still open (`held`) and
what is missing.

Releases before 0.14 do not know this kind. They refuse such a policy, and they refuse a bundle that
carries the report of one.

`kind = "no-cycle-regression"` compares candidate and previous snapshots using
`non-increasing = ["nodes-in-cycles", "edges-in-cycles"]`. It compares the
metrics in declaration order. For this order, reducing the number of cyclic
nodes passes even when the number of internal cycle edges grows. Added and
removed component member lists are reported independently of the totals. Provide
the previous snapshot explicitly and use comparable indexing scopes and tools.

```toml
format-version = 1
[scope]
include = ["."]

[[rule]]
name = "release-file-cycles"
kind = "no-cycle-regression"
group-by = "file"
relations = ["ref"]
target-placement = "direct-definition"
exclude-target-kinds = ["rust:module"]
exclude-tests = true
non-increasing = ["nodes-in-cycles", "edges-in-cycles"]
```

### Reading the verdict

Use [the check exit code](../spec/structure.md#invocation-and-exit-codes) to
distinguish a passing check, a confirmed violation and an indeterminate
result. A check uses internal relations established by the snapshot. Missing
in-scope documents or unavailable required layers can hold affected directions.
Read coverage and the reported sites to see what the snapshot established.
A gap such as an unresolved import can limit observation without identifying a
dependency direction. A workspace relation without a site holds the
repository's package self-check because the site is needed to classify its
scope.

## Read an explanation as JSON

An explanation combines declared membership and permissions with recorded
incoming directions and representative sites. Inspect the snapshot ID in
`inputs` to identify the artifact read for the answer. See the
[snapshot report fields](../spec/structure.md#snapshot-reports) for grouping,
selection, evidence limits and provenance.

For a human-readable report, use `--format text` or omit `--format`.
Text shows representative sites with one-based line numbers and counts
omitted directions or sites. An empty incoming list is shown as `none`.

```sh
gosanja structure explain snapshot src/catalog.rs --format json |
    jq '{modules, inputs, rules: [.rules[] | {name, allowed, incoming}]}'
```

### Declaration-only output

```sh
gosanja structure explain --config-only src/catalog/new.rs --format json
```

Supply a repository-relative file path, including a path that does not
exist yet. Omit positional arguments and `--previous`. Use this form to
read declared scope and permissions before indexing. The
[declaration report](../spec/structure.md#declaration-only-reports) covers
the policy's three path-scope results and how rule grouping affects membership.

## Command timings

Add `--timings` to `check` or `explain` to write a JSON record to
standard error when a report is produced. When both streams are writable,
standard output and the verdict's exit code are unchanged.

```sh
gosanja structure check snapshot --format json --timings >check.json 2>timings.json
gosanja structure explain snapshot src/catalog.rs --format json --timings \
    >explain.json 2>explain-timings.json
gosanja structure explain --config-only src/catalog.rs --timings 2>config-timings.json
```

Timing format 1 includes `policy-us` (read and parse), `evaluate-us`,
`write-report-us` (including flushing stdout), and `total-us` (through report
writing). For each loaded snapshot, `current` or `previous` contains `input`
with the snapshot identity and provenance, `read-us`, `validate-us`, and
`hash-us`. All durations are elapsed microseconds. Declaration-only
explanations have no snapshot stages. A command that fails before producing
its report writes its normal error instead.

## Compare a permitted change

This example uses the installed Rust adapter to build two snapshots of a
disposable project. It adds one permitted reference from `client` to
`service`. Both checks pass. The observed pair count goes from 0 to 1, and
the new explanation shows the incoming direction and its source line.
Both snapshots use the base layer. The diff records one added reference
from `run` to `answer` by entity keys.

```sh
set -eu
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
mkdir -p "$scratch/project/src"
cat >"$scratch/project/Cargo.toml" <<'TOML'
[package]
name = "policy-example"
version = "0.1.0"
edition = "2024"
TOML
cat >"$scratch/project/Cargo.lock" <<'TOML'
version = 4

[[package]]
name = "policy-example"
version = "0.1.0"
TOML
cat >"$scratch/policy.toml" <<'TOML'
format-version = 1
[scope]
include = ["src/client.rs", "src/service.rs"]

[[module]]
name = "client"
paths = ["src/client.rs"]

[[module]]
name = "service"
paths = ["src/service.rs"]

[[rule]]
name = "directions"
kind = "allowed-dependencies"
group-by = "module"
allowed = [{ from = "client", to = "service" }]
TOML
printf '%s\n' 'pub mod client;' 'pub mod service;' \
    'pub type Number = u32;' 'pub use service::answer;' >"$scratch/project/src/lib.rs"
printf '%s\n' 'use super::*;' 'pub fn run() -> Number { 0 }' >"$scratch/project/src/client.rs"
printf 'pub fn answer() -> u32 { 42 }\n' >"$scratch/project/src/service.rs"
gosanja index --root "$scratch/project" --out "$scratch/old" --layers base
gosanja validate "$scratch/old" --root "$scratch/project"
printf '%s\n' 'use super::*;' 'pub fn run() -> Number { answer() }' >"$scratch/project/src/client.rs"
gosanja index --root "$scratch/project" --out "$scratch/new" --layers base
gosanja validate "$scratch/new" --root "$scratch/project"

gosanja diff "$scratch/old" "$scratch/new" --out "$scratch/diff"
jq '.' "$scratch/diff/relations.jsonl"
jq '{old: .old.layers, new: .new.layers}' "$scratch/diff/manifest.json"

for snapshot in old new; do
    check=$(gosanja structure check "$scratch/$snapshot" \
        --config "$scratch/policy.toml" --format json)
    printf '%s\n' "$check" | jq '.rules[0].coverage."observed-pairs"'
    gosanja structure explain "$scratch/$snapshot" service \
        --config "$scratch/policy.toml" --format json |
        jq '.rules[0].incoming'
done
```

## Repository checks

`scripts/self-check.sh` validates and checks a candidate snapshot from each of these
index roots on every run. Select the listed config when running `structure check` or
`structure explain` by hand.

| Index root | Declaration | Groups |
| --- | --- | --- |
| Repository root | [gosanja.toml](../gosanja.toml) | Cargo packages in the engine and Rust adapter workspace |
| Repository root | [crates/core/gosanja.toml](../crates/core/gosanja.toml) | Modules of the core |
| Repository root | [crates/cli/gosanja.toml](../crates/cli/gosanja.toml) | Command-line modules |
| Repository root | [adapters/rust/gosanja.toml](../adapters/rust/gosanja.toml) | Rust adapter modules |
| `viewer/` | [viewer/gosanja.toml](../viewer/gosanja.toml) | Rust viewer crates |
| `viewer/web/` | [viewer/web/gosanja.toml](../viewer/web/gosanja.toml) | Browser source, worker, shared code, Vite configuration and the two generated WASM APIs |
| `adapters/go/` | [adapters/go/gosanja.toml](../adapters/go/gosanja.toml) | Go adapter packages |
| `adapters/typescript/` | [adapters/typescript/gosanja.toml](../adapters/typescript/gosanja.toml) | TypeScript adapter modules |

In addition to the policy verdict, self-check requires each observed file in scope to
belong to one group. It compares production files in the working tree with snapshot
coverage, using Cargo workspace membership for Rust and the application source trees
for Go and TypeScript. A missing file fails even if excluding it from the declaration
would give the policy a passing verdict.

The coverage inventory excludes vendored indexers, the separate
`viewer/map-scene/proof` prototype and generated browser bindings. The Go snapshot uses
the default build tags. The browser's separate tests run with the viewer gate. Tests
present in a snapshot are checked with the exceptions in its declaration.

Cargo metadata checks dependencies crossing the two Rust workspaces, including the
native-only development dependency from the viewer model to the engine core. A
Git or registry dependency using a Gosanja package name must satisfy the same
workspace boundary. The allowed cross-workspace dependencies point to local paths.

The web check includes the declarations generated by `web-wasm` and `map-wasm`
in its temporary TypeScript project. This lets the policy resolve browser references
to the two separate APIs. The script also checks that references from `web-shared`
do not emit runtime imports of a binding. The viewer gate verifies both APIs with
the browser type check, bundle and binding smoke tests.
