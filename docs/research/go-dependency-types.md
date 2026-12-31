# Can the Go adapter type a project without compiling its dependencies?

Yes. On seven public modules, reading the dependencies' declarations from their sources gave the
same snapshots but for 32 relations of 870,544, and the base layer took 0.7 to 3.8 seconds
instead of 6 to 191. A second trial found that an adapter built with an older Go language version
than the one on `PATH` lost 43% of a project's relations and reported a complete layer.

Local measurements on 2026-12-31, Linux/amd64, 16 hardware threads (AMD Ryzen 7 9850X3D), Go
1.27.3, cgo off. The old adapter is the one of Gosanja v0.9.0 with scip-go 0.2.10+gosanja.1. The
new one reports scip-go 0.2.10+gosanja.2. Both ran under the v0.9.0 engine.

## Where the time went

scip-go and the syntax layer load packages with `golang.org/x/tools/go/packages`. For the
packages a pattern names, the loader takes the types of every dependency from export data, which
it asks `go list -export` for (https://pkg.go.dev/golang.org/x/tools/go/packages,
https://pkg.go.dev/cmd/go#hdr-List_packages_or_modules). The go command compiles each package to
write that data. The adapter gives every run a build cache of its own, which starts empty, so
each run compiled the standard library and all modules in the import graph.

The adapter now asks the go command for the files and imports only. It parses each package once
and type-checks in dependency order, several packages at a time. Function bodies are checked in
the project's own packages and skipped elsewhere. Syntax trees of dependencies are dropped after
their check.

## Time, memory and disk

Base layer alone, on an otherwise idle machine, with the module cache filled. Old: one run. New:
the slowest of three. Memory is the peak resident size of the adapter process without the go
command's children. Disk is what the run left in its work directory.

| Module | Commit | Old | New | Old memory | New memory | Old disk | New disk |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| github.com/restic/restic | 9c88ff768f10 | 12.7 s | 1.0 s | 460 MiB | 423 MiB | 755 MB | 18 MB |
| github.com/cli/cli | fea3a83c6647 | 11.8 s | 1.4 s | 637 MiB | 732 MiB | 873 MB | 24 MB |
| golang.org/x/tools | d3fd47c1e4b7 | 6.3 s | 1.0 s | 374 MiB | 429 MiB | 356 MB | 13 MB |
| golang.org/x/tools/gopls | d3fd47c1e4b7 | 10.8 s | 1.0 s | 418 MiB | 440 MiB | 700 MB | 14 MB |
| go.etcd.io/etcd/server | ebc79446e22b | 7.5 s | 0.7 s | 281 MiB | 299 MiB | 407 MB | 12 MB |
| github.com/gohugoio/hugo | d08855cd6650 | 190.6 s | 2.0 s | 1,083 MiB | 960 MiB | 14,915 MB | 27 MB |
| github.com/prometheus/prometheus | 4b63a2068d41 | 55.9 s | 3.8 s | 2,621 MiB | 1,731 MiB | 3,687 MB | 36 MB |

Keeping the go command's cache between runs would also have saved the compilation. It would have
left gigabytes in a directory the user did not ask for, and the first run would have stayed slow.

A first trial kept the syntax trees and the complete types of all dependencies. It needed 3.8 GiB
on hugo.

## What changed in the snapshots

Each module was indexed by both adapters with the base, syntax and build layers, and the rows of
the two snapshots were compared as sets. All 14 snapshots validated against their sources. The
entities, files, gaps, syntax rows and targets were identical in all seven.

| Module | Relations | Only old | Only new |
| --- | ---: | ---: | ---: |
| restic | 59,019 | 0 | 1 |
| cli | 160,417 | 1 | 0 |
| tools | 101,197 | 0 | 0 |
| gopls | 100,160 | 0 | 0 |
| etcd/server | 65,157 | 0 | 15 |
| hugo | 135,913 | 0 | 0 |
| prometheus | 248,681 | 15 | 0 |

The added rows are references to fields promoted from a type of a package that the project does
not import itself. In restic it is one in `internal/backend/azure/azure.go`; in etcd they are
fields such as `Header` and `Kvs`.

The rows lost are all `implements` relations to an interface of an indirect dependency that no
exported declaration of a directly imported package leads to. In prometheus, 13 of the 15 say
that types with a `MarshalYAML` method implement `Renderable` of an OpenAPI library.

An earlier version compared the project's types with every interface of every package in the
import graph, which added more matches of that kind. The adapter therefore shows of a dependency
what export data would lead a reader to: the scope of a directly imported package, and of other
packages the types reachable from the exported declarations of those.

`k8s.io/kubernetes` could not be compared. Its `vendor/modules.txt` belongs to a Go workspace, so
both adapters stop with `vendor-inconsistent`.

## Fields of a type another one is declared as

The new adapter also differs in 326 relations of etcd/server and 158 of prometheus that the table
leaves out. All are uses of the fields of `Opts` in the Prometheus client library, which also
declares `type CounterOpts Opts`. scip-go looked for the first type name of the package, in
alphabetical order, whose struct has the field, and gave `CounterOpts#Name` and the like. The
embedded copy now takes the type whose declaration writes the field, `Opts`. The error did not
depend on how the types were loaded. The complete scopes of the new loader would have spread it to
packages that the project does not import itself.

## A Go newer than the adapter's

Go 1.28rc1 (https://go.dev/dl/) was put first on `PATH` for the old adapter, which Go 1.27.3 had
built.

| Go on `PATH` | Base layer | Relations in restic | Gap codes under base |
| --- | --- | ---: | --- |
| 1.27.3 | present | 59,019 | `build-constraint` 52 |
| 1.28rc1 | present | 33,481 | `build-constraint` 52 |

Nothing in the second snapshot's base layer says that references are missing. With the syntax
layer the same run reported `package-error` for 505 files and `type-error` for 298. Read from its
sources, the standard library failed in the parser first: `net/url/url.go:973:37: expected
operand, found '{'`. Go 1.28 uses syntax there that `go/parser` of Go 1.27 does not know.

The go command refuses a module that asks for a later Go than its own. Nothing protected the
adapter from a go command later than itself. It now compares the two language versions and fails
with `toolchain-too-new`. Go 1.27.4 on `PATH` worked with the adapter that 1.27.3 had built.

## Reproduce

Build each adapter in its checkout with `go build -o <file> ./cmd/gosanja-adapter-go` in
`adapters/go`, fill the module cache with `go mod download`, and use a new output directory for
each run.

```sh
GOPROXY=off <file> index --root <module> --out <new directory> --layers base
GOSANJA_ADAPTER_PATH=<directory of the adapter> gosanja index --adapter go --root <module> \
  --out <new directory> --without-sources --without-structure-report
```
