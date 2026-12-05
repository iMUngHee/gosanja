# Reusing Rust index parts after a function body edit

Local trial on 2026-12-05 on Linux x86-64. The compiler and Cargo were
1.99.1 with `rust-src`. The whole-index control built Gosanja and its Rust
adapter from `cb9718db724a1accc4d17f70b12de80b3e101327`, with embedded
rust-analyzer `0.0.358+gosanja.2` based on upstream
`2ad81e72b7e978cb800dffe1bcce5c9f98032acf`.

The public input fell short of the preflight requirement of five eligible
edits across three files. The investigation stopped before implementing
persistent parts or measuring warm reuse. The cases below show where a
reuse rule would need stronger evidence.

## Public input and sample

Use the following crates.io archives. All Rust source bytes were preserved.

| Crate version | Archive SHA-256 |
| --- | --- |
| `regex 1.13.2` | `9807af0e638c12e753aa1b4e601791bf2a8f71274023c8bbeec12fc149950857` |
| `regex-automata 0.4.19` | `41d60ef07df457506a0a1a2073112eb4aae5733dbd2813c3da77d1b0fd441158` |
| `regex-syntax 0.8.12` | `d902046e6a28a1e4c3cab97258a0ce11e994903f01c2d97a9447a0b3df85f4f6` |
| `aho-corasick 1.1.5` | `c982642fa9e8606056828ee9a8505737230110bb1099153c79efe865c59d12ba` |
| `memchr 2.8.3` | `cf8baf1c55e62ffcace7a9f06f4bd9cd3f0c4beb022d3b367256b91b87513d98` |

Put the five libraries in a workspace with resolver 3. Point dependencies
between members to their local paths and preserve their feature settings.
Remove dev dependencies and binary, example, integration test and
benchmark targets. Disable library tests, benches and doctests. The
resulting `Cargo.lock` had SHA-256
`17703e0d96e33d3351e0e92c2b228b7f8ebcb1a37e94627e8968bf231c749310`.
The archive source was https://static.crates.io/crates/ with paths of
the form `<crate>/<crate>-<version>.crate`.

Build the two binaries from the research revision with
`cargo +1.99.1 build --locked -p gosanja -p gosanja-adapter-rust`.
Set `GOSANJA_ADAPTER_PATH` to the directory containing that adapter and
use a destination outside the workspace. The base and syntax snapshot
validated with 179 source files. The embedded adapter's successful base
Cargo capture recorded five library artifacts, zero procedural or
custom-build artifacts, and zero build-script runs. The independent
syntax-layer test check encountered missing dev dependencies under the
library-only manifests. Test-harness compilation was therefore outside
the successful base capture.

```sh
gosanja index --root "$input" --layers base,syntax --out "$scratch/baseline"
gosanja validate "$scratch/baseline" --root "$input"
```

Parse the indexed Rust files with the pinned parser. Order free functions
with bodies by path and then by source position. This gives 899 owners,
including owners that fail the syntax screen. Take zero-based ranks
`floor(i * 898 / 19)` for integer `i` from 0 through 19. For each rank, use a fresh copy and
insert one line immediately after the body's opening brace. Cycle through
`::core::hint::black_box(());`,
`if false { let _gosanja_branch_preflight = (); }` and
`let _gosanja_preflight = ();`. Insert a newline and four spaces before
each statement. The earlier lexical exclusions in the table are applied
before proofs about types, positions and index parts.

| Ordinal | Function | First exclusion in the original screen |
| --- | --- | --- |
| 1 | `enforce_anchored_consistency` | Passed this screen |
| 2 | `vector_and` | Owner attribute |
| 3 | `byte_classes` | Owner attribute |
| 4 | `rev_byte_by_byte` | Qualifier |
| 5 | `memrchr2_raw` | Qualifier |
| 6 | `naive3_iter` | Generic signature |
| 7 | `minimum_cache_capacity` | Body macro |
| 8 | `repetition` | Owner attribute |
| 9 | `reverse_suffix_rejects_auto_prefilter_disabled` | Owner attribute |
| 10 | `compile_no_unanchored_prefix_with_start_anchor` | Owner attribute |
| 11 | `skip_splits_rev` | Generic signature |
| 12 | `memrchr` | Owner attribute |
| 13 | `write_version` | Generic signature |
| 14 | `concat_with` | Enclosing attribute |
| 15 | `repeat_char` | Passed this screen |
| 16 | `bcasefold` | Enclosing attribute |
| 17 | `props_bytes` | Enclosing attribute |
| 18 | `class_unicode_script` | Owner attribute |
| 19 | `perl_word` | Nested item |
| 20 | `no_expansion` | Generic signature |

The original screen left an upper bound of 2 of 20 edits across two
files. Allowing unchanged `inline`, `must_use` and documentation forms
rescued zero cases. The seven owner attribute exclusions involved test
registration, feature cfgs or a `cfg_attr` that could produce `inline`.
Allowing simple named lifetime or type parameters admitted cases 13 and
20 to the preliminary screen. Case 6 also had an owner cfg and an opaque
return type. Case 11 also had `#[cold]`, outside this trial's attribute
allowance. Allowing a helper in an enclosing `#[cfg(test)]` module with
matching successful test compilation rescued zero cases. The three
sampled helpers had no matching owner harness in the capture.

This gave an upper bound of 4 of 20 across four files before the position
and part-dependency checks. The same patches moved published macro sites
in cases 13 and 15. In `regex-automata/src/util/wire.rs`
`assert_eq!` moved from line 937 to 938. In `regex-syntax/src/error.rs`
`assert!` moved from line 295 to 296. The position condition left cases
1 and 20 across two files, still before proofs about affected parts.
Ordinary whole base indexing and validation succeeded on all four
patched inputs. The 20 cases describe this input and sampling method.

## Cross-file effects

Use scratch workspaces with resolver 3, packages at 0.1.0, edition 2024
and local path dependencies only. In each case `consumer` depends on
`api`, and `api` depends on `owner`. The three roots below reproduce the
constant-evaluation case. The comments identify files and are excluded
from the source.

```rust
// owner/src/lib.rs
pub const fn length() -> usize { 1 }

// api/src/lib.rs
pub type Selected = [u8; owner::length()];
pub trait First { fn tag(&self) -> u32; }
pub trait Second { fn tag(&self) -> u32; }
impl First for [u8; 1] { fn tag(&self) -> u32 { 1 } }
impl Second for [u8; 2] { fn tag(&self) -> u32 { 2 } }

// consumer/src/lib.rs
use api::{First, Second, Selected};
pub fn read(value: Selected) -> u32 {
    value.tag()
}
#[test]
fn expected() {
    let want = std::env::var("EXPECTED").unwrap().parse::<u32>().unwrap();
    assert_eq!(read(Selected::default()), want);
}
```

The padded trial added 51 small declared modules to each package root
with one `pub const VALUE: usize` per file. With the original file-based
partitioning, the consumer, API and edited roots occupied parts 0, 2
and 4 respectively. Generate the lock once. Run each side with a fresh
whole-index destination and the same analyzer and workspace path, changing
only `length`'s body from `{ 1 }` to `{ 2 }` between runs.

```sh
cargo +1.99.1 generate-lockfile --offline
EXPECTED=1 cargo +1.99.1 test --locked --offline -p consumer
gosanja index --root "$PWD" --out "$scratch/before" --layers base
gosanja validate "$scratch/before" --root "$PWD"
# Change the selected function body.
EXPECTED=2 cargo +1.99.1 test --locked --offline -p consumer
gosanja index --root "$PWD" --out "$scratch/after" --layers base
gosanja validate "$scratch/after" --root "$PWD"
```

Both compiler tests passed. In `relations.jsonl` the target at the
unchanged `tag` site changed from the trait implementation on `[u8; 1]`
to the other on `[u8; 2]`. The direct old reference to `length` came
from the API alone. A temporary emitter reading the same pinned analyzer's
parts also observed the new target in the consumer's part. Retaining the
old consumer part while refreshing only the edited and direct-referrer
parts would keep the old target.

Additional cases used the same whole-index and compiler procedure. The
table describes the sole body change unless it names a control.

| Case | Setup and observation |
| --- | --- |
| Named generic `const fn` | Define `trait Width { const OFFSET: usize; }` with `OFFSET = 0` for `u8`. Replace the function with `value<T: Width, const N: usize>() -> usize` and use `value::<u8, 1>()` in the API array width. Change `N + T::OFFSET` to `N + T::OFFSET + 1`. The same array method target switched in both compiler and whole index. This exercises const parameters and an associated constant together with body evaluation. |
| Opaque return type | Define `pub fn value<T: std::fmt::Debug>(_: &T) -> impl std::fmt::Debug` in the owner, with body `{ 1u32 }`. The API exports `bridge() -> impl std::fmt::Debug` returning `owner::value(&())`. Define competing by-value `tag(self)` methods, one for `T: Send` and one for `&T`, returning 1 and 2 respectively. The consumer calls `bridge().tag()` with both traits in scope. Change the owner to `{ std::rc::Rc::new(1u32) }`. The compiler and whole index switched from the `T: Send` method to the `&T` method at the unchanged call. In a standalone emitter probe, loading without the pinned sysroot obscured this change. The probe agreed with the whole index when loaded with the same sysroot. |
| Procedural attribute | In an additional proc-macro crate, define `#[proc_macro_attribute] pub fn select(_: TokenStream, item: TokenStream) -> TokenStream`. Return the item followed by `pub const SIZE: usize = 2;` when a top-level group in the item has token text `2`, otherwise append the same declaration with `1`. Apply it to `pub fn marker() -> usize { 1 }` in the owner. The API uses `[u8; owner::SIZE]` with the same trait setup as above. Change `marker` to return `2`. The compiler and whole index switched targets even though the attribute itself stayed byte-identical. |
| Documented and attributed function | Keep a doc comment, `#[inline(always)]`, and a literal `#[must_use = "…"]` above a synchronous function. Change its body to call a second ordinary function with the same signature. The body reference changed and the outside function reference held in both validated whole snapshots. Repeat with explicit `<'a, T: Measure>` and return type `u32`. Both tests also passed and the outside reference held. |
| Enclosing test cfg | An ordinary helper and its observer lived in separate files below `#[cfg(test)] mod exercised`. Both versions compiled under the owner harness, and the observer's whole-index target held. With library testing disabled for the owner, the Cargo artifact with `profile.test = true` disappeared for that package. Another package's test artifact and the two test-only source files in the whole index remained. The stock analyzer's non-split `set_test` setting can make those files visible without a matching compiler unit. |
| Target feature control | Adding `#[target_feature(enable = "sse2")]` above a function with the same body made rustc reject a caller requiring `Fn(u32)` with `E0277`. Both whole snapshots validated. This control changed the attribute, so it establishes the calling-rule boundary. |
| Nested declaration and shifted macro controls | An inherent `impl` inserted inside a function changed the compiler-selected method in another file; the pinned analyzer retained the earlier target in that fixture. In a separate trial, inserting a line before an unchanged later `line!()` changed a constant array width and the compiler-selected method. The pinned analyzer substituted a dummy value and did not report either method target. Both are compiler effects, with known limits in the indexed evidence. |
| Signature change control | In a single-file `view_item_tree` debugger probe, changing a declared `u32` type to `i32` produced equal debug output. The probe measured that projection without checking compiler or whole-index parity for this control. |

## What the evidence supports

The analyzer's file-level `ItemTree` can remain equal across a body edit.
At the pin, item lowering records a function's name, visibility and AST
identity separately from body inference. The single-file `view_item_tree`
debug output was equal in the const, nested-declaration and
signature-change controls. This
property bounds some recomputation inside the analyzer. A saved consumer
index may still depend on an inferred type, constant value, generated item
or source position. A rule based on previous direct references misses
indirect dependencies through an unchanged API.

The positive controls support investigating a limited profile of
synchronous free functions with a stable explicit signature, an allowlist
of built-in attributes and positive compiler evidence for each loaded
view. They leave open exact input and expansion provenance, stability of
raw parts across fresh analyzer loads, and equality after ordered merge.
The public input did not qualify for warm timing. Whole-run validation
therefore supplies neither a selective-output parity result nor evidence
for the proposed 10% end-to-end saving.

## Sources

- https://rust-analyzer.github.io/book/contributing/architecture.html
- https://github.com/rust-lang/rust-analyzer/blob/2ad81e72b7e978cb800dffe1bcce5c9f98032acf/crates/hir-def/src/item_tree/lower.rs
- https://github.com/rust-lang/rust-analyzer/blob/2ad81e72b7e978cb800dffe1bcce5c9f98032acf/crates/hir-ty/src/lower.rs
- https://github.com/rust-lang/rust-analyzer/blob/2ad81e72b7e978cb800dffe1bcce5c9f98032acf/crates/hir-expand/src/builtin/fn_macro.rs
- https://doc.rust-lang.org/reference/const_eval.html
- https://doc.rust-lang.org/reference/types/impl-trait.html
- https://doc.rust-lang.org/reference/procedural-macros.html#attribute-macros
- https://doc.rust-lang.org/reference/conditional-compilation.html
- https://doc.rust-lang.org/reference/attributes/codegen.html
- https://doc.rust-lang.org/reference/attributes/diagnostics.html#the-must_use-attribute
