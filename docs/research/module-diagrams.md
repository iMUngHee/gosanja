# What should a picture of a codebase show?

Observed 2026-12-31. Recent tools draw a codebase for people who no longer
write all of it themselves. In the one controlled study among the sources, a
picture hardly changed how much people understood overall. On seven projects
an allowed direction between modules could be left out of the picture in 33
% to 65 % of the cases, because other arrows already led there. Of 40
commits to the Rust sources of this repository, 32 changed no direction
between modules.

## What people are building

The pages below were read on the date above. The tools were not installed
and their authors' claims were not checked.

| Source | What the authors describe | For Gosanja |
| --- | --- | --- |
| Wakemap, https://github.com/AlexShavkuta/wakemap | A map of what changed between two revisions and of the files that depend on it. Each change is linked to the prompt of the agent session that made it. | The session belongs to the program that runs the agent. A snapshot does not know who wrote a line. |
| Archify, https://github.com/tt-a1i/archify | Architecture pictures that a coding agent writes from a description. | The arrows are what the agent believes. Ours come from compiler facts. |
| pr-diff-graph, https://github.com/jbheber/pr-diff-graph | A graph of the files in a pull request. | See the commit measurements below. |
| CodeAtlas, https://www.codeatlas.live/ | An interactive map of a repository with explanations. Another project of this name is in [the cycle record](cycle-review.md). | The viewer covers the map. |
| Graphide, https://www.sota2.com/blog/graphide | A graph of the code as the main surface of an editor. | An editor is out of scope. |
| repowise, https://repowise.dev/blog/comparisons/best-codebase-visualization-tools | A comparison of tools. The median of 195 public repositories has 513 production files, and the article advises against a flat graph of that size. The one it shows, 147 files with 505 imports, has labels that cannot be read at page width. It asks that a picture is regenerated from the repository, takes its edges from parsed code, moves between levels and points to a next action. | The first three hold for the viewer. The fourth is why the new command names the directions that close circles. |
| GitDiagram, https://gitdiagram.com/best-codebase-visualization-tools | A list of tools, and a service whose language model draws a repository as a Mermaid flowchart. | Mermaid reaches readers where they already are. The text needs no viewer. |
| Discussion, https://news.ycombinator.com/item?id=50843876 | Readers ask for levels of zoom, callers of a definition, collapsing and the same picture on every run. They complain about dense crossing lines and vague boxes from a language model. | The same picture on every run is the property to keep. |

Unverified: Sonar sells a comparable architecture view. Its page refused the
request, so only a search result supports this.

## What studies measured

| Source | Participants and task | Result |
| --- | --- | --- |
| Vibe-GUIDE, https://arxiv.org/abs/2609.23859 | 16 people build with an agent, 8 of them with a graph beside it whose first view aims at no more than 8 modules. | Median comprehension 6.0 against 5.5 of 16 points, no clear difference (δ = 0.03). Questions about relationships went better (δ = 0.45, 95 % interval −0.15 to 0.81) and exact code locations worse by as much (δ = −0.45, −0.80 to 0.12). Mental demand was slightly higher (δ = 0.14) and trust lower (δ = −0.55). People used the graph mainly to inspect. |
| Rasoi, https://arxiv.org/html/2611.16293v1 | Informal conversations with 8 developers before the design. Then 12 people used the tool for 7 days of their own work with an agent. | A mark for a deletion showed one of the 12 that the agent had removed an audio warning, which the request had not asked for. The 8 wanted something that fits code review and pull requests. Continuous integration is a suggestion of the authors. |
| Code Currents, https://arxiv.org/pdf/2612.11109 | Repositories drawn as a disc against 34 repositories written by people. | In 15 of 16 repositories built by agents the median commit was larger than in any of the 34. In one planned case an alarm computed at commit 32 split a repository into two branches. One was told to restructure and to stay within a complexity limit, the other was told nothing. At commit 172, 2.1 % and 80.6 % of their code files were over that limit. Two vision models told apart all 24 repositories on a sheet of discs, written by people or built by agents, in 18 of 21 sessions. |

Two readings shaped the trial, and neither is proven by these studies. The
graphs that people worked with had fewer than ten boxes at a time, as far as
the papers show, so the picture has to be of modules and has to be thinned.
In the planned case a computed limit and an instruction changed the code,
and no picture was needed for it. The picture explains a verdict and does
not replace the check.

## How many arrows a picture needs

An allowed direction from A to C is implied when other allowed arrows lead
from A to C. Without circles there is exactly one smallest set of arrows
that keeps every way (the transitive reduction). With circles, the arrows
that open all of them have to be set aside first. Which ones is a choice.
The trial took the set with the fewest references, found exactly over all
orders of the modules in a circle.

| Project | Modules | Directions | Solid | Closing a circle |
| --- | ---: | ---: | ---: | ---: |
| Gosanja, command line | 13 | 30 | 15 | 0 |
| Gosanja, Rust adapter | 17 | 48 | 18 | 0 |
| Gosanja, Go adapter | 10 | 18 | 12 | 0 |
| Gosanja, TypeScript adapter | 12 | 25 | 14 | 0 |
| ripgrep at `496a9db8afad` | 11 | 19 | 10 | 0 |
| restic at `9c88ff768f10` | 28 | 103 | 44 | 0 |
| Hono at `62afa2ad9d61` | 18 | 80 | 19 | 9 |

The policies of the four Gosanja rows are those of the repository at
`b1f1b32`. The other three are the unchanged output of `gosanja structure
draft`. Test code is left out in every row. The TypeScript adapter's policy
has a module for its tests, which is therefore drawn without an arrow.

Fifteen of Hono's 18 modules depend on each other in one circle. The nine
directions that open it hold 181 of 2,955 references.

- They are the same nine in all 32 orders with that least total.
- Removing all nine leaves no circle. Removing any one of seven of them
  changes no group of modules that reach each other.
- Five directions do split the large circle when removed alone, and only
  two of these are among the nine. A list of what to edit first is therefore
  a different list, and [the cycle record](cycle-review.md) covers it.
- Effects of a removal have to be computed on all 80 directions. On the
  thinned picture they come out wrong.
- The edit in the cycle record removes 94 pairs of files that reach each
  other. The picture of the modules stays the same.

The exact search doubles with each module. It covers circles of up to 18
modules here. A common shortcut starts from some order and moves one module
at a time to its best place until nothing improves. It was tried on 200
made-up graphs of 15 modules for each of three densities. The modules got a
hidden random order. A direction along it was present with probability 0.15,
0.30 or 0.60, one against it with a quarter of that. Each had a weight
between 2 and 148, roughly evenly spread on a logarithmic scale.

| Share of all directions present | Least total found, unsorted start | Least total found, greedy start |
| ---: | ---: | ---: |
| 9 % | 58.5 % | 86.5 % |
| 19 % | 43.5 % | 56.0 % |
| 38 % | 44.5 % | 53.5 % |

The greedy start takes a module that no remaining one leads to, or else the
one whose outgoing weight exceeds its incoming weight the most.

One arrow misled. In ripgrep only an example file of `searcher` uses `regex`
outside tests. That arrow hides the direct one from `grep` to `regex`. A
draft counts examples as production code. A policy leaves them out by path,
here with `exclude = ["crates/searcher/examples/", "crates/grep/examples/"]`
under `[scope]`. Then 11 of 14 directions are drawn and the misleading arrow
is gone.

The four arrows that lead from `grep` are gone as well, and that is wrong.
The library of `grep` only re-exports other crates with lines such as
`pub extern crate grep_regex as regex;`. The snapshot has no reference for
these lines and no gap either, so it knows these directions from the
examples alone. The Rust adapter was corrected after the trial. With
`rust-analyzer 0.0.373+gosanja.6` each of these lines that the build compiles
has a reference, and the same policy shows five directions from `grep`. The
line for `grep_pcre2` needs a feature that was off, and it still has neither
a reference nor a gap.

## How often a commit changes the picture

40 commits to the Rust sources of this repository were each compared with
their parent, from `f489764` (2026-11-28) to `8da5fca` (2026-12-31). A
module is an entry directly under a crate's `src`, or a directory of tests
outside it. At the last commit that makes 71 modules with 468 directions and
1,516 directions between files.

| For one commit | Median | 9 of 10 commits at most | Most | Commits with none |
| --- | ---: | ---: | ---: | ---: |
| Rust files changed | 7 | 29 | 51 | 0 |
| File directions added | 1 | 18 | 35 | 15 |
| File directions removed | 0 | 0 | 4 | 36 |
| Module directions added | 0 | 2 | 16 | 32 |
| Module directions removed | 0 | 0 | 1 | 39 |

32 of the 40 commits changed no direction between modules. In the commit
with 16 new ones, 12 lead to or from a module that it added.

In 31 of the 40 pairs the thinned picture is the same before and after. In
one commit without a new direction a dotted arrow and its solid reverse
swapped places, two other solid arrows went and two came. The number of
references decides which set of arrows opens the circles. `gosanja diff`
already lists the directions between files that a change adds and removes,
with their source lines. A picture kept in the repository therefore changes
mostly in the commits in which the structure does. This only works when the
text holds nothing else that changes, so it carries neither counts of
references nor the name of the snapshot.

## What went into Gosanja and what did not

| Idea | Decision |
| --- | --- |
| Thinned picture of a policy's modules as Mermaid text | Added as `gosanja structure diagram`. |
| Violations in the picture | Always drawn, also when other arrows lead there. A direction that the check holds looks different from both. |
| Naming the directions that close circles | On standard error with counts. Together they open every circle. They are no list of what to edit first. |
| Picture or comment on each pull request | Not added. A step of a build can post the output of `gosanja diff`. |
| Prompts and sessions on the map | Not added. They belong to the program that runs the agent. |
| Boxes and arrows from a language model | Not added. The same input has to give the same picture. |
| Size of commits as an alarm | Not added. It needs the history and no compiler facts. |
| Hiding implied arrows in the viewer | Open. The viewer would have to say how many are hidden. |

## Repeating the measurements

Each project was indexed with the engine and adapters 0.11.1 (TypeScript
0.4.2, Go 0.4.0) and all layers that a policy about tests needs. The
pictures were drawn with a build of this repository at `e8d9528`, since no
release has the command yet.

```sh
gosanja index --root <project> --layers base,syntax,build --out <snapshot>
gosanja structure draft <snapshot> > draft.toml
gosanja structure diagram <snapshot> --config draft.toml > modules.mmd
```

The title counts what is drawn when an implied direction is left out, and
the remaining directions are listed at the end. The pictures were read in
Chromium with Mermaid 10.9.3, 11.4.1 and 13.0.0. The renderers place most
solid arrows downward but do not promise it, so the meaning of an arrow is
in its style alone.

The 40 commits are the newest on the first-parent line of `main` at
`8da5fca` that touch `crates/*/src/` or `adapters/rust/src/`. Both sides of
a pair were indexed with one version and the base layer alone. That version
was 0.11.1 for 38 pairs and 0.12.0 for the two oldest. The directions are
the references between files, lifted to the modules described above. Code in
tests counts there. For the comparison of the pictures each snapshot got a
policy of its own with these modules, which allows all directions that it
shows.

**Limits.** Seven projects are no sample of anything. Nobody but the author
judged whether a thinned picture is easier to read. The studies above are
small, and none of them tested this kind of picture. The made-up graphs need
not resemble real ones.
