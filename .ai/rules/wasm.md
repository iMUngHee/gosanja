---
paths:
  - "viewer/web-wasm/**"
  - "viewer/map-wasm/**"
  - "viewer/web/**"
---
# WASM boundary

## Placement and types

- Define public model result types in `viewer/web-wasm/` and public scene types in `viewer/map-wasm/` at their Rust-to-JavaScript boundary. [unchecked: review the exported type and its consumer]
- Use a name that describes the public operation or wire value, as in `Session`, `CompareSession` and `MapSelection`. [unchecked: compare Rust exports and resulting TypeScript declarations]
- Mark a Rust type or operation with wasm-bindgen only when browser code uses that API. [unchecked: inspect the worker or presentation caller]
- Keep runtime data bindings in the snapshot and Compare loader workers. See `viewer/web/src/data/worker.ts` and `viewer/web/src/data/compare/worker.ts`. [unchecked: review runtime imports and the self-check binding report]
- Keep runtime map bindings in Structure and Compare map presentation. See `viewer/web/src/map/structure-map.tsx` and `viewer/web/src/map/compare-map.tsx`. [unchecked: inspect value imports and literal dynamic imports]
- Use `import type` to consume generated declarations in shared TypeScript. [unchecked: run the binding checks in scripts/self-check.sh]
- Keep worker implementation values behind the worker boundary and use Vite's literal worker construction in the client. [unchecked: inspect the worker client and runtime import direction]

## Errors, lifetime and tests

- Translate export failures to the existing typed outcome at the WASM boundary. [unchecked: verify the error consumed by the worker]
- Keep typed worker error replies stable for the active request. [unchecked: replay the browser request and its error path]
- Release or replace the worker's session handle when its owning request or session changes. [unchecked: follow cancellation and handle ownership]
- Document handle ownership or resource lifetime at the exported operation when it is implicit in the type. [unchecked: inspect the exported contract and its caller]
- Put private Rust unit tests near their owners and native or generated boundary contract tests under the owning crate's `tests/`. [unchecked: distinguish native rules from generated API behavior]
- Keep the map enums’ generated float comparison exception scoped to their enum-only module. [check: rust-authored-attributes]
- Apply the workspace unsafe prohibition to WebAssembly exporters. [check: viewer-clippy-wasm]
- Generate bindings with pinned wasm-bindgen and test both browser modules with the generated smoke cases. [check: viewer-bindings]
- Review a new Rust/WASM dependency against the viewer lock, target features, generated bindings and `viewer/deny.toml`. [unchecked: inspect the change against the native and WASM targets]
