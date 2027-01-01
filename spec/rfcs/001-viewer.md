# RFC 1. Record existing viewer behavior

The viewer already checks source identity, compares partial captures and lays out nested maps. A reviewer should be able to trace a claim about one of those actions to a named example and to the module responsible for it.

## Baseline

These are the first contracts for these IDs. They document the checked-in behavior. They do not alter the viewer or its file formats.

| Feature | Observable boundary | Scope |
| --- | --- | --- |
| F-SOURCE-001 | A file that fails source verification cannot be opened as snapshot evidence. | model |
| F-SOURCE-002 | The same position survives changes of column encoding. | model |
| F-COMPARE-001 | Comparing shared captures separates unavailable TypeScript from removed Rust directions. | model |
| F-MAP-001 | A stricter line threshold preserves the sites around the focused definition. | model |
| F-MAP-002 | Connections cross the separating container boundaries. Invalid graphs fail before layout. | map-scene |
| F-MAP-003 | Pins use their exact position or report a conflict. | map-scene |

The scopes use [the viewer's module names](../../viewer/gosanja.toml). The directional links in [the feature files](../features/) identify related behavior to read during review. A new pinning or filtering algorithm remains an implementation choice if it preserves the stated behavior.

The example set is intentionally limited to existing Rust integration cases. Browser interactions, indexing, and CLI behavior require their own evidence.
