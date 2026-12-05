---
paths:
  - "adapters/typescript/**"
---
# TypeScript adapter

## Placement and names

- Wire the Node process in `adapters/typescript/src/cli.ts`. [unchecked: inspect process stream and exit wiring]
- Keep request parsing in `src/main.ts` and wire types in `src/contract.ts`. [unchecked: follow the public adapter request]
- Keep compiler and syntax extraction in the existing indexer and `src/syntax/` owners. [unchecked: review the compiler fact boundary]
- Use PascalCase for types and camelCase for values and functions, as in `LayerName` and `compareBytes`. [unchecked: compare the identifier with the neighbouring declarations]
- Export a function or type only when another module or the test boundary calls it. [unchecked: inspect imports and call sites]

## Failures and documentation

- Narrow unknown data at ingress before passing it to the typed part of the adapter. [unchecked: inspect the parse-to-emission path]
- Use a discriminant for expected failure results, as in `ok` and `failed` in `src/contract.ts`. [unchecked: check all variants and their consumers]
- Return 2 for invalid usage and 1 for other command failures in `src/main.ts`. [unchecked: capture exit status for an invalid request]
- Write process diagnostics through the stderr callback in `src/cli.ts`. [unchecked: capture stderr separately from the result stream]
- Explain public data or helper contracts with a doc comment when the types leave an invariant implicit. [unchecked: review the invariant alongside the consumer]

## Tests and dependencies

- Keep Node-executed source erasable and checked with strict TypeScript. [check: adapter-ts-types]
- Keep explicit `any` out of `src/`. [check: adapter-ts-lint]
- Put integration tests under `adapters/typescript/test/` with outcome-oriented names in `*.test.ts` files. [unchecked: match the cases to the public result]
- Use the pinned compiler for real integration facts and put fabricated malformed or missing output in the existing `test/support/` harness. [unchecked: inspect the fixture and the tool it invokes]
- Set subprocess environments explicitly in tests that start the adapter or engine. [unchecked: inspect the child environment in the test]
- Read the installed type declarations for a dependency before changing its use. [unchecked: compare the declarations with the exact version in package-lock.json]
- Pin dependencies in `package.json` and update `package-lock.json` with lifecycle scripts disabled. [unchecked: review manifest and lock together]
- Record a new dependency's licence in `docs/research/typescript-adapter-measurements.md`. [unchecked: review the licence for the exact locked package]
