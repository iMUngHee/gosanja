---
paths:
  - "adapters/go/**"
---
# Go adapter

## Placement and names

- Keep the command entry point and process wiring in `adapters/go/cmd/gosanja-adapter-go/`. [unchecked: inspect the command-to-package call path]
- Keep the syntax loader responsible for its inputs and assemble requested layers from the base outcome at the command. [unchecked: trace the command and syntax loader]
- Put environment, paths, admission, build, package loading, syntax and SCIP ingestion in the corresponding existing `internal/` package. See `internal/env`, `internal/paths`, `internal/base`, `internal/build`, `internal/load`, `internal/syntax` and `internal/scipindex`. [unchecked: review the package owner's responsibilities]
- Preserve the dependency directions in `adapters/go/gosanja.toml` when splitting files inside a package. [unchecked: run self-check and verify that removing base to env in a scratch policy rejects the observed edge]
- Name packages with short words and use standard initialisms such as URL and ID. [unchecked: compare identifiers with neighbouring names]
- Export an identifier only for a package caller, as `ParseRequest` is exported by `internal/contract`. [unchecked: inspect callers before widening the package API]

## Failures and documentation

- Wrap an error with `%w` when its caller needs the cause. [unchecked: inspect the cause and message at the package boundary]
- Translate failures to the adapter contract's entry and diagnostic types at the process boundary. See `internal/contract/contract.go`. [unchecked: check the emitted result and status together]
- Return 2 for invalid usage and 1 for other command failures in `cmd/gosanja-adapter-go/main.go`. [unchecked: assert the process status for both failures]
- Send process diagnostics to stderr and preserve the contract-defined stdout. [unchecked: capture both streams and the exit status in the command test]
- Pass cancellation to the code that owns the subprocess. See `internal/base/preflight.go`. [unchecked: verify the actual subprocess lifetime]
- Start an exported declaration's comment with its name and explain its responsibility. [unchecked: inspect exported names and comments together]

## Tests and dependencies

- Put package tests in neighbouring `*_test.go` files and name entry points `Test<Behaviour>`. See `internal/syntax/outline_test.go`. [unchecked: inspect the package and its assertions]
- Exercise public command behavior in `cmd/gosanja-adapter-go/*_test.go`. [unchecked: verify the real command and result contract]
- Set subprocess environments explicitly in tests. [unchecked: check test process wiring and isolation]
- Use the installed adapter for compiler facts and inject fabricated index output only in cases that need it. See `fixtures/stub-tools/scip-go`. [unchecked: inspect which indexer each case invokes]
- Use the live build tag for compiler-facing tests that need installed prerequisites. [unchecked: run the relevant Go live section]
- Format with gofmt. [check: go-format]
- Keep vet passing for both the adapter and embedded indexer. [check: go-vet]
- Use the pinned Go version and the gate's isolated offline environment. [check: go-environment]
- Read the dependency API at the version reported by `go list -m`. [unchecked: compare the locked module and its documentation]
- Record a new module’s licence in `docs/research/go-adapter-measurements.md`. [unchecked: review the licence for the locked module]
- Preserve the scip-go pin under `adapters/go/indexer`. [check: go-pin]
- Keep the embedded Go indexer exercised by the named concurrent-index race case. [check: go-race]
