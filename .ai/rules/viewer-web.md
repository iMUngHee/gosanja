---
paths:
  - "viewer/web/**"
---
# Viewer web

## Placement and names

- Put new Snapshot feature state and rendering in `viewer/web/src/snapshot/`, with Structure beside the snapshot query results it renders. [unchecked: inspect feature ownership and the snapshot query]
- Put new Compare view components in `viewer/web/src/compare/view/` and keep transport and shared-data owners at the existing Compare boundary. [unchecked: inspect Compare imports and lifetimes]
- Put application framing and navigation in `viewer/web/src/shell/`. [unchecked: inspect whether the app or a feature owns the state]
- Put reusable presentation in `viewer/web/src/ui/` when Snapshot and Compare already share the behavior. [unchecked: identify concrete callers in both features]
- Give shared UI components values and callbacks while keeping queries, feature state and gestures with their feature. [unchecked: read the component props and its callers]
- Put shared data and codecs in `viewer/web/src/shared/` and keep them independent of UI and worker lifetimes. [unchecked: inspect shared-data dependencies]
- Put new worker boundary code and transport in `viewer/web/src/worker/` with its request and reply ownership. See `src/browser-worker.ts` for the current client. [unchecked: follow the worker boundary and its callers]
- Use PascalCase for components and the `use` prefix for hooks. [unchecked: review names at the component entry point]
- Export only features or shared members with another caller. [unchecked: inspect component and helper imports across features]

## Interaction, styles and diagnostics

- Dispose listeners and workers through their owning component or client. See `BrowserWorker` in `src/browser-worker.ts`. [unchecked: verify cleanup during navigation and cancellation]
- Keep visible keyboard focus on new controls. [unchecked: verify focus in the browser]
- Show a worker error in the notice for the request that failed. [unchecked: replay the failure and a replaced request in the browser]
- Explain a non-obvious rendering or event-order invariant with a comment at its owner. [unchecked: compare the comment with the relevant interaction]
- Keep global reset, theme tokens and page primitives at the global style entry `viewer/web/src/styles.css`. [unchecked: check stylesheet scope and which features share the token]
- Keep feature selectors, layout and responsive rules with the feature and colocate common UI styles with the shared owner. See `viewer/web/src/compare/style.css` for feature styles. [unchecked: review styles against feature and shared owners]
- Preserve import and media-query ordering when moving existing styles. [unchecked: compare pixels, geometry and focus on the affected browser journeys]

## Tests and dependencies

- Put model-independent helper tests under `viewer/web/test/` in `*.test.ts`. [unchecked: inspect the helper API covered by the test]
- Put browser journeys under `viewer/web/test/` in `*.spec.ts`. [unchecked: compare Playwright case discovery before and after a move]
- Use outcome names tied to a visible action or to the model-independent helper contract. [unchecked: read the assertion and affected journey]
- Verify new or moved browser behavior with `scripts/check-live.sh viewer-browser`. [unchecked: inspect browser results and the affected layout or focus]
- Keep browser source free of explicit `any`. [check: viewer-web-lint]
- Use the pinned Preact and update the web package manifest and lock together for a necessary dependency. [unchecked: review the locked version, browser entry and bundle impact]
