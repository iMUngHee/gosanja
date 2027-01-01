# What a change can affect

`gosanja impact` answers, from one snapshot, what can depend on a definition or a file: the
lines that use it, the definitions that reach those, and the files whose tests do. Read it before
a change, or to choose the tests to run after one.

```sh
gosanja index --root . --out ../map
gosanja impact ../map Repository.Save          # a definition by its name
gosanja impact ../map src/store/save.go:120    # the definition around a line
gosanja impact ../map src/store/save.go        # a file as a whole
gosanja impact ../map src/a.ts:12 src/b.ts:40  # several at once
```

The snapshot is a directory or a bundle (`.gj`). The answer is as old as the snapshot:
`gosanja validate ../map --root .` says whether the sources still are the ones it was made from.

## Following a feature

`gosanja context SNAPSHOT TARGET...` takes the same targets as `impact`. A single
definition can show where a choice is made. Give several files together to look
at the work they share. No policy or source attachment is required.

For example, index the viewer workspace from the repository root and follow a map request.

```sh
gosanja index --root viewer --out ../viewer-map
gosanja context ../viewer-map web-wasm/src/map_view.rs
gosanja context ../viewer-map web-wasm/src/map_view.rs model/src/structure/summary/map.rs
```

The first file chooses a scope and a filter. The model groups the references and
counts the matching sites. Adding the second file moves that handoff inside the
selection. The browser sends the result to a separate layout engine. To understand
placement, follow `map-scene/src/compound.rs` in the same snapshot. Verify the
browser handoff in the host, which lies outside this Rust index.

**Related parts** groups directed links by the first module or workspace
package rule of the verified attachment. A file with no unique owner uses
its folder. Inside one part, the other file is named. Each row counts distinct target definitions and use lines per
definition pair. One line using two targets contributes twice. These are
the context links, independent of which relations the rule checks. Marked
test uses stay in their own list. The first five pairs per direction are
shown in order of target count, then use count.

**Paths to read** joins uses by definition key. It shows up to six examples
entering a function and continuing to another, preferring internal steps, with
one possible further step out. Each location is the use on the corresponding
arrow. A path can include a reference to a function passed as data. Different
steps can depend on incompatible conditions.

The four lists separate incoming, internal, outgoing and marked test uses.
They show up to ten pairs each, grouping repeated uses of the same kind
in a file by source and target definition. `--all` expands the lists to
individual lines and shows every pair of parts. A link identifies
the use line and the first recorded definition location, even for a name with
several declarations. A call takes precedence over a reference on the same
line of the same definition. Test classification follows the use site.
Imports, targets that are modules and targets without indexed definitions do
not appear. A missing link can also mean that the index lacks a build, a
generated binding, dynamic dispatch or code in another language.

Use `structure explain` to check declared responsibilities and `impact` to
follow indirect dependents and tests before changing a contract.

## Naming a definition

A name can carry the names around it, from the outside in, separated by `.`, `::`, `#` or `/`:
`Save`, `Repository.Save` and `store::Repository::save` are all names. Type arguments can be left
out: `Cache.get` finds a method written for `Cache<K, V>`. A private member of a JavaScript class
keeps its sign, as in `Cache.#store`. The `key` of a definition in the snapshot works as well.

When a name means several definitions, the command lists them with their places and exits with 2.
Name the one you mean by its file and line. A column after the line, as compilers print it, is
allowed and not used. When no definition has the names around it that you gave, the command also
exits with 2 and lists definitions with the same last name. When there are none, it lists those
whose name differs in the `#` of a private member. A module or package goes by its files.

## Reading the answer

```text
calls-lib/src/lib.rs:82  Square.Shape.area  rust:method
  implements Shape.area at calls-lib/src/lib.rs:76

Used at 1 line of 1 file
  calls-lib/src/lib.rs
    88  dyn_call  calls through Shape.area

1 definition of 1 file can depend on it through others, up to 2 steps away
  2 steps  1 definition of 1 file

No test that reaches it is recorded.

Not covered above
  No use is recorded of 1 function that can depend on it: use_dyn at calls-lib/src/lib.rs:91. An entry point or a function for other code looks like this.
  Syntax or build facts are incomplete in 2 files, such as calls-lib/src/bom.rs. Uses and test code there can be missing.
```

- **implements** names the declarations that the definition implements, with their place, or with
  their package when they are outside the snapshot.
- **Used at** lists the lines outside tests that use the definition or something written inside
  it, such as a field of a type. A call through an interface or trait counts as a use of every
  implementation, because the snapshot does not say which of them runs. A definition written
  inside a function or value counts with it: whatever calls the function uses both. Where code
  takes a whole module as a value, as `import * as tags` allows, it uses all that is in it. Above
  50 lines the list gives way to counts by file.
- **Through others** counts the definitions that use the users, step by step to the end. What uses
  a class uses its base classes too. Code outside every definition counts by its file, and is
  followed where other code takes the file as a value. The tag of a component does that: a
  component that renders `<Card>` depends on what the script and the markup of `Card` use.
  `--depth 2` lists those of 2 steps, `--depth 3` those of 2 and 3.
- **Tests** lists the files with tests that reach the definition, the nearest first. A source file
  with tests in it is one of them, and so is a test file that imports the file you ask about.
- **Not covered above** says where a use can be that the list lacks: functions at the end of the
  chain that nothing uses, such as `main` or what a framework calls, text that the adapter could
  not read, such as the arguments of a macro, lines where the name stands without a recorded use,
  files that belong to another build, and imports that did not resolve. When a part of the project
  did not compile or was not read in full, it says that uses and test code can be missing there,
  and gives the codes that the adapter reported. The adapter's own page, which
  [adapters.md](adapters.md) names, explains them.

`--all` lists everything that is cut otherwise.

## What it does not claim

- The definitions listed can depend on the target. Whether a change breaks one is not known, and
  neither is whether a test runs the line that you change.
- A method that implements an interface or trait from outside the snapshot, such as `io.Reader`,
  can be called by code that the snapshot does not hold. Whatever uses the method's type then
  counts as 2 steps away. Go's `error` is not recorded as such an interface.
- `tags[name]` reaches every definition of the module `tags`. Where `name` is one of its own
  exports, the snapshot does not tell this from `tags.name`, and only that export counts.
- A use by reflection, by a framework that finds a definition by its name, or from another
  repository is not recorded. An answer without a use is no proof that a definition can go.
- Code outside every definition, such as the top level of a module, is named, but what only
  imports its file is not followed. Neither is what starts a Go `init` function.
- Code that a macro writes counts by what stands in the source. A test whose body is in the macro
  is missing where only the macro names the definition. An example in a comment that the test
  runner compiles, such as a Rust doc test, is a comment here.

## Exit codes

| Exit | When |
| --- | --- |
| 0 | The answer was written, also when nothing uses the definition |
| 2 | Wrong usage, a name that means no or several definitions, or a snapshot of another version |
| 3 | The snapshot could not be read or is not valid |

The text is for people and agents to read. Its wording can change in any release. A program reads
the [snapshot](../spec/snapshot.md) itself, whose `relations.jsonl` has every use with its place.
