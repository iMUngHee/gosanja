# Which Go references can be combined across builds?

On 2026-12-31 we indexed the same Go sources under several build
conditions. Two separate checks passed. Combining their documents made
the same rule report a cycle. In a second trial, forcing two function
bodies into one declaration list lost both outgoing calls.

These are local measurements with Gosanja v0.9.0 on Linux/amd64, Go
1.27.3, Go adapter 0.3.0 and embedded scip-go 0.2.10+gosanja.1.
The proposal at the end is not an implemented option.

## How we selected the inputs

We used a scratch copy of `adapters/go`. In `internal/env/env.go`,
`Child` passed the selected GOOS and GOARCH to Go and appended
`-tags=<list>` to GOFLAGS for a nonempty tag list. In
`internal/base/files.go`, `buildContext` set the same GOOS, GOARCH
and BuildTags on the build context. These overrides affected the
project being indexed. The adapter itself ran on Linux with cgo off
for the project. We did not run the resulting programs on other systems.

The commands used environment variables understood only by this copy.
Build the adapter in its module and use a fresh output directory for
each invocation. The project dependencies must already be available
offline.

```sh
(cd "$adapter_copy" && go build -mod=readonly -o "$scratch/adapter" ./cmd/gosanja-adapter-go)
mkdir "$out"
GOPROXY=off PROTO_GOOS="$os" PROTO_GOARCH="$arch" PROTO_TAGS="$tags" \
  "$scratch/adapter" index --root "$root" --out "$out" --layers "$layers"
```

## Coverage on restic

Source: https://github.com/restic/restic/tree/9c88ff768f10c192dc6a87619a65a16374080e33

We used the base layer. Count each document path once within a build.
The last column counts paths unseen in all preceding rows.

| GOOS/GOARCH | Extra tags | Documents | New paths |
| --- | --- | ---: | ---: |
| linux/amd64 | | 507 | 507 |
| windows/amd64 | debug,selfupdate | 490 | 40 |
| darwin/amd64 | | 506 | 6 |
| freebsd/amd64 | | 505 | 2 |
| solaris/amd64 | | 491 | 1 |
| aix/ppc64 | | 489 | 2 |
| openbsd/amd64 | | 489 | 0 |

Linux reported 52 files skipped for `build-constraint`. Across these
builds we found documents for 51 of them. The remaining file, `build.go`,
requires `ignore_build_go`. The first AIX attempt kept the host architecture
and returned zero documents. `go tool dist list` listed only `aix/ppc64`
for AIX. Selecting that pair covered both `internal/terminal/tcsetpgrp_aix.go`
and `internal/fs/node_noxattr.go`.

For each build separately, map global SCIP definitions to their files.
For each non-definition occurrence of a global symbol outside
`*_test.go`, look up the target files in that same build. Group paths
under `cmd/` together, `internal/<name>/` by name, and other paths at
the root. Count distinct directions between different groups. This
counts raw occurrences, including imports. A structure rule can select
different relations and sites.

The 103 Linux directions grew to 106 across the builds. All three
additional directions had witnesses in the Windows build with both tags.

| Direction | First site observed, one-based |
| --- | --- |
| cmd → selfupdate | `cmd/restic/cmd_self_update.go:12` |
| fs → test | `internal/fs/sd_windows_test_helpers.go:10` |
| selfupdate → errors | `internal/selfupdate/download_windows.go:10` |

A path already seen on Linux can also supply different facts. We compared
sets of (range, global reference symbol) for common paths. Three targets
changed in `internal/fs/stat_unix.go` on AIX. At line 29 the target of
`Unix` changed from `syscall/Timespec#Unix().` to
`syscall/StTimespec_t#Unix().`. Keeping only new files misses this change.

Taking the first document per path in the table order, 81 global symbols
had definitions in multiple files with at least one file absent on Linux.
Fourteen were package symbols. The other 67 had an enclosing range at
one or more sites, and 57 of those also had a Linux definition.

## Why the two function bodies matter

In a Go 1.26 module `example.com/sample`, create four files. Each file
declares the package named by its directory and imports the packages it uses.

| Path | Contents after package and imports |
| --- | --- |
| `run/main.go` | `func Run() int { return system.Value() }` |
| `system/value_linux.go` | `func Value() int { return util.One() }` |
| `system/value_windows.go` | `func Value() int { return util.Two() }` |
| `util/ops.go` | `func One() int { return 1 }` and `func Two() int { return 2 }` |

Index Linux and Windows on amd64 with `base,syntax` and no extra tags.
For a controlled replay, take the Linux adapter output and append the
Windows-only document and its syntax row. Remove that file's
`build-constraint` entry. Put the package symbol in `base.merged`.
Use a test adapter that answers `describe` like the original and copies
the three files into the requested output directory on `index`.

```sh
gosanja index --root "$root" --adapter "$replay" --layers base,syntax \
  --without-sources --out "$candidate"
gosanja validate "$candidate" --root "$root"
gosanja diff "$linux_snapshot" "$candidate" --out "$diff"
```

All three replays validated. The last two deliberately test the limits
of [the adapter contract](../../spec/adapter-contract.md#resultjson).
Only declarations without bodies qualify for merging.

| Treatment of Value | Outgoing declared calls | Entity diff (+/−) | Relation diff (+/−) |
| --- | --- | --- | --- |
| Keep both bodies | One and Two on separate members | 3/1 | 8/5 |
| Also list Value in merged | Same | 3/1 | 8/5 |
| List Value and erase both enclosing ranges and both syntax rows | Neither | 0/0 | 0/3 |

The first two snapshots were byte-identical. An incoming reference
from Run reached the collision group. The Linux body had moved to a
member key. In the last replay the two sites became `decls` and
unattributed references rose from one to three in each implementation
file. The diff reported no entity change in that replay.

## A cycle that no single build has

In another Go 1.26 module, `example.com/cycle`, give both packages
`a` and `b` a `base.go` defining `func Base() int { return 1 }`.
In `a/use_linux.go`, define `func UseB() int { return b.Base() }`.
In `b/use_windows.go`, define `func UseA() int { return a.Base() }`.
Put the package and import on lines 1 and 2 in each caller.

Index each system on amd64 with the base layer. For a third SCIP
index append only the Windows-specific document to the Linux index.
Read all three with `--scip` to isolate the reference graph from the
adapter's skipped-file reports. Use this policy in `cycle.toml`.

```toml
format-version = 1
[scope]
include = ["."]
[[module]]
name = "a"
paths = ["a/"]
[[module]]
name = "b"
paths = ["b/"]
[[rule]]
name = "cycles"
kind = "no-cycle-regression"
group-by = "module"
relations = ["ref"]
non-increasing = ["nodes-in-cycles", "edges-in-cycles"]
```

```sh
gosanja index --root cycle --scip "$index" --without-sources --out "$candidate"
gosanja validate "$candidate" --root cycle
gosanja structure review "$candidate" --config cycle.toml --previous case-linux --brief
```

With the Linux snapshot as the fixed baseline, both individual snapshots
exited 0. The combined snapshot exited 1 with one new mutually reachable
pair. Its two witnesses were `a/use_linux.go:3` and `b/use_windows.go:3`.
The experiment changed only the input graph, with no source edit.

## Proposed interpretation

Keep the native default. Let callers select additional build conditions
explicitly and retain each condition with its evidence, even for a base-only
run. Compare matching conditions across revisions and look for cycles
within each condition. A summary can list a forbidden direction witnessed
in any build and name that build. Failed runs and missing syntax still
need visible gaps. These trials did not measure a package-only indexing
strategy or establish coverage of arbitrary build tags.
