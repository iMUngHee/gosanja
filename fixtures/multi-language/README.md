# Multiple producers in one source tree

The Rust crate lives at the root. Go and TypeScript share the `nested`
directory and contribute separate files. The sources come from this
repository's single-language fixtures, so all compiler facts can be checked
against public, small inputs.

The complete graph records the three producer IDs and four files. A second
run supplies a controlled TypeScript indexing failure. It retains the Go
file at the same scope path, a scoped failure and the blocked optional layer
outcomes. The scoped diff records the hold and has no entity, external or
relationship changes from that failure.

Run the installed pinned adapters with the following command from the
repository root. Use fresh output paths outside the fixture.

```sh
gosanja index --root fixtures/multi-language --out /tmp/gosanja-complete \
  --without-sources --scope rust=. --scope go=nested --scope typescript=nested
gosanja validate /tmp/gosanja-complete --root fixtures/multi-language
```

`expected`, `expected-partial` and `expected-diff` record the complete graph,
partial graph and scoped comparison. Pack the partial graph with
`--without-sources --config fixtures/multi-language/gosanja.toml` and compare
it to the complete graph with `diff --bundle` to reproduce the declarations
in `expected-transport`. The file policy is indeterminate when its TypeScript
scope is unavailable. The test suite reads the goldens without requiring
installed indexers.
