---
paths:
  - "viewer/web/**"
---
# Viewer web

## Placement and names

- Put app framing, shortcut dispatch and address/history in `viewer/web/src/app/`. [unchecked: inspect app ownership and feature inputs]
- Put screen orchestration in `viewer/web/src/screens/{map,summary,compare}/`. Screens may use panels, map, UI, data, theme, i18n and icons. [unchecked: inspect screen imports and lifetimes]
- Put explorer, selection, source, commands and settings in `viewer/web/src/panels/`. Panels may use UI, data, theme, i18n and icons. [unchecked: check panel inputs and callbacks]
- Put canvas hosts, painting and map gestures in `viewer/web/src/map/`. Map may use data and theme and receives localized labels and icons from the screen. [unchecked: follow rendering inputs]
- Put reusable presentation in `viewer/web/src/ui/`, where the only other source owner it may use is theme. [unchecked: identify concrete callers and value inputs]
- Keep `viewer/web/src/data/`, `viewer/web/src/theme/`, `viewer/web/src/i18n/` and `viewer/web/src/icons/` independent. Worker transport and entry code belong in data. [unchecked: inspect imports and worker ownership]
- Use generated declarations for types where needed. The runtime WASM and worker rules still apply. [unchecked: inspect the self-check binding report]
- Use PascalCase for components and the `use` prefix for hooks. [unchecked: review names at the component entry point]
- Export only features or shared members with another caller. [unchecked: inspect component and helper imports across features]

## Interaction, styles and diagnostics

- Dispose listeners and workers through their owning component or client. See `BrowserWorker` in `src/data/browser-worker.ts`. [unchecked: verify cleanup during navigation and cancellation]
- Keep visible keyboard focus on new controls. [unchecked: verify focus in the browser]
- Show a worker error in the notice for the request that failed. [unchecked: replay the failure and a replaced request in the browser]
- Explain a non-obvious rendering or event-order invariant with a comment at its owner. [unchecked: compare the comment with the relevant interaction]
- Keep theme tokens in `viewer/web/src/theme/` and the global reset and style entry in `viewer/web/src/app/`. [unchecked: check stylesheet scope and which features share the token]
- Keep feature selectors, layout and responsive rules with the feature and colocate common UI styles with the shared owner. See `viewer/web/src/screens/compare/style.css` for feature styles. [unchecked: review styles against feature and shared owners]
- Preserve import and media-query ordering when moving existing styles. [unchecked: compare pixels, geometry and focus on the affected browser journeys]

## Tests and dependencies

- Put model-independent helper tests under `viewer/web/test/` in `*.test.ts`. [unchecked: inspect the helper API covered by the test]
- Put browser journeys under `viewer/web/test/` in `*.spec.ts`. [unchecked: compare Playwright case discovery before and after a move]
- Use outcome names tied to a visible action or to the model-independent helper contract. [unchecked: read the assertion and affected journey]
- Verify new or moved browser behavior with `scripts/check-live.sh viewer-browser`. [unchecked: inspect browser results and the affected layout or focus]
- Keep browser source free of explicit `any`. [check: viewer-web-lint]
- Use the pinned React and update the web package manifest and lock together for a necessary dependency. [unchecked: review the locked version, browser entry and bundle impact]
