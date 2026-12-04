# Experimental structure policy

Run a policy against a Gosanja snapshot from the root that contains `gosanja.toml`.
The commands use the recorded facts and do not need the indexed source tree. Use
`--config` to select a declaration at another path. Paths within the declaration
are relative to the indexed root.

```sh
gosanja structure check snapshot --format json
gosanja structure check snapshot --previous previous-snapshot
gosanja structure explain snapshot gosanja-core
```

`explain` accepts a declared module or a repository-relative file. It prints the
module's description, declared paths, resolved files, allowed directions, observed
violations, and relevant evidence gaps. For a file, it names every matching module.
Both commands accept `--format text` (default) and
`--format json`. The snapshot, diff and adapter contract versions are independent
of this experimental TOML and JSON format version.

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
`reference-site = "first"` counts the first site of each relation and
`reference-site = "all"` counts all recorded sites. `test-site-pattern` matches
repository-relative paths. `test-attribute-pattern` matches syntax attributes
after whitespace removal and requires the syntax layer. With
`test-entity-and-ancestors = true` that classification also checks both endpoint
definitions and their ancestors. `exclude-tests` removes classified test sites
and endpoints. `exclude-target-kinds` takes literal snapshot kinds. Use
`target-placement = "direct-definition"` to count only targets with `def.file`.
The default `unique-group` also accepts multiple declarations that resolve to one
group. For a virtual container, it checks the child definitions for agreement.
Both rules examine internal edges between different groups.

## Rules and verdicts

`kind = "allowed-dependencies"` takes `allowed` entries with `from` and `to`.
An entry with `scope = "test"` permits that direction only at test sites. See
the [repository declaration](../gosanja.toml) for an example.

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
reference-site = "all"
target-placement = "direct-definition"
exclude-target-kinds = ["rust:module"]
exclude-tests = true
test-site-pattern = '(^|/)tests/'
test-attribute-pattern = '^#\[(test|cfg\(test\))\]$|^#\[tokio::test'
test-entity-and-ancestors = true
non-increasing = ["nodes-in-cycles", "edges-in-cycles"]
```

`check` exits 0 when no violations are observed in the checked scope and 1 when
a violation is confirmed. Exit 4 means missing or incomparable evidence could
change a required result. A confirmed violation takes precedence over a held
direction. The report still contains both. An invalid declaration or an
unsupported version exits 2. Unreadable or invalid inputs exit 3. `explain`
exits 0 when it can produce the requested report.

Each report includes the scope, observed file and direction counts, and known
gaps. The checks use the internal relations that the snapshot established.
An unresolved import or unattributed reference can represent a missing source
dependency, but the snapshot gives no resolved direction for either. Such gaps
are reported as limits to observation. Missing scoped documents or unavailable
required layers can hold the affected directions. Violations report the recorded
reference file and one-based line with a count of additional sites.

The JSON output includes `format-version`, `status`, `inputs` and `rules`. Each
rule reports `coverage`, `violations` and, for cycle rules, `comparison`. A
release script can keep the machine-readable report alongside its decision on an
indeterminate result.

An allowed-dependencies rule grouped by `workspace-package` also reports `workspace`.
`internal` and `unresolved-external` list counts by direction and test or production
scope, with a representative site. An external target contributes to this report
when its recorded SCIP manager and package match a declaration. The report also
lists `undeclared-packages` with a representative definition and `holds` with
their source locations or the snapshot record that reports the missing evidence.
The repository's self-check fails on a forbidden internal or unresolved direction,
an undeclared package, or a held judgment. A workspace relation with no site holds
the package check because its source scope cannot be classified.

The dependency result's `coverage.held.count` counts distinct ordered directions.
`scope` holds all directions between different groups. `incident` holds directions
touching any listed group and `outgoing` holds directions from the listed groups.
`pairs` adds individual directions. `except` removes fully permitted directions.
`test-permitted` and `only-production` limit affected directions to production
references. An `explain` report restricts the result to directions that touch
its `touching` groups. Cycle metrics compare the whole rule scope.

## Repository checks

`scripts/self-check.sh` validates and checks a candidate snapshot from each of these
index roots on every run. Select the listed config when running `structure check` or
`structure explain` by hand.

| Index root | Declaration | Groups |
| --- | --- | --- |
| Repository root | [gosanja.toml](../gosanja.toml) | Cargo packages in the engine and Rust adapter workspace |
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
`viewer/map-scene/proof` prototype and generated browser bindings. The Rust snapshots
can omit test support loaded through `include!` under `crates/*/tests/`. The Go
snapshot uses the default build tags. The browser's separate tests run with the viewer
gate. Tests present in a snapshot are checked with the exceptions in its declaration.

Cargo metadata checks dependencies crossing the two Rust workspaces, including the
native-only development dependency from the viewer model to the engine core. A
Git or registry dependency using a Gosanja package name must satisfy the same
workspace boundary. The allowed cross-workspace dependencies point to local paths.

The web check includes the declarations generated by `web-wasm` and `map-wasm`
in its temporary TypeScript project. This lets the policy resolve browser references
to the two separate APIs. The script also checks that references from `web-shared`
do not emit runtime imports of a binding. The viewer gate verifies both APIs with
the browser type check, bundle and binding smoke tests.
