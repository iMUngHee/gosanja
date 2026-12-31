# Which dependency should a maintainer inspect first?

Observed 2026-12-31. On Hono v5.0.7, removing each of the four most frequent
reference directions in the largest cycle from a scratch graph left the same
30 files mutually reachable. In a separate 17-file cycle, one type import
led to a testable edit. Re-indexing after that edit found 94 fewer mutually
reachable file pairs. Both type checks passed.

## Ideas from structure checks and coding agents

These are descriptions from project documentation, read on the date above.
I did not install these tools or compare their accuracy. The last two
columns are proposals for Gosanja.

| Source | What the authors describe | Borrow | Avoid and why |
| --- | --- | --- | --- |
| code-constraints, https://github.com/fleskovar/code-constraints | An explicit `cdec check -A rules` accepts existing violations of a rule. Exceptions have stable keys and reasons in the review diff. | Show both sides of a change and preserve the policy used to judge it. | Gosanja should require a deliberate baseline choice to avoid accepting accidental dependencies. |
| archagent, https://github.com/BenedatLLC/archagent | The agent always gets a small set of rules and can retrieve subsystem notes and decisions separately. Diagnostics state limits of observation. | Start with the rule, verdict and scope. Fetch the witness on demand. | Inferring enforced boundaries from prose would make the result depend on interpretation. |
| CodeAtlas, https://github.com/Dinesh-Das/CodeAtlas | Bounded graph queries, evidence per relationship and freshness checks before MCP reads. | Tie evidence to a snapshot and cap the initial list. Require an explicit re-index to verify an edit. | A freshness indicator alone cannot establish that the intended build included the edited file. |
| Knossos, https://github.com/AraneaDev/knossos | The map and agent can follow a relationship to a source location and inspect the impact of edits. | Give the person and the agent the same file, line and direction. | A high fan-in file can be a stable interface. Its popularity alone gives no reason to edit it. |
| Sonargraph, https://blog.hello2morrow.com/2015/02/identifying-dependencies-for-cycle-removal/ | Preferences for keeping or removing a dependency guide the search. A dependency marked for keeping may still be selected. | Let a maintainer test a direction without modifying source. | A low weight cannot establish that a dependency is cheap or even possible to remove. |

The Sonargraph article is an older algorithmic precedent. The experiment
below tests one directed file pair at a time. It never searches for a
minimum set of changes.

## What the viewer shows

In the Korean web viewer at `b6feacc`, open Hono's Summary, then the
30-file cycle. Chromium at 1366 × 768 showed four directions in the first
panel, ranked by reference count. At 390 × 844 the map opened first.
Several cards share the basename `index.ts`. A useful candidate needs both
paths and the reference site, even when the diagram abbreviates a label.

| Group size | Internal directions | Directions whose individual removal split the group | Four largest site counts | Splits among those four |
| ---: | ---: | ---: | --- | ---: |
| 30 | 156 | 16 | 75, 72, 70, 44 | 0 |
| 17 | 68 | 6 | 102, 58, 54, 31 | 0 |

These groups are strongly connected components of the non-test file reference
graph. Every two members can reach each other through directed paths. Count
each unordered pair once. A group of size *n* contributes *n(n−1)/2* pairs.
A single direction comprises **all** recorded sites from one file to the other.
One remaining site can preserve the direction.

## A prediction checked against a real edit

I ranked directions by how many pairs disappeared when that direction alone
was suppressed, then by fewer sites and finally by the two paths. In the
17-file group the first result was `src/jsx/context.ts:3:44` pointing to
`src/jsx/index.ts`. The position is one-based. This was a type import through
the directory entry point. The two imported types already had references
to their defining files. In a disposable checkout I changed only that import
to import the same two types directly, from `./base` and `./types`.

| Observation | Before | After |
| --- | ---: | ---: |
| Files at the ends of inter-file references | 157 | 157 |
| Directed file pairs | 620 | 619 |
| Sizes of groups of at least two files | 30, 17, 2, 2 | 30, 9, 4, 2, 2 |
| Files in those groups | 51 | 47 |
| Mutually reachable pairs | 573 | 479 |

The number of groups **rose** from four to five. Nine files remained together
and another four remained together. Four left the 17-file group and belonged
to no other cycle. The loss of 94 pairs is 136 − 36 − 6. There were zero new
pairs. Reversing the comparison reported 94 new pairs and exited 1.
The independent calculation below agreed with the actual re-index.
After the edit, 68 tests passed across the two files selected by
`node_modules/.bin/vp test --run src/jsx/context-isolation.test.ts src/jsx/streaming.test.tsx`
from the Hono root (test runner 5.1.2).

## Reproduction

Use a disposable checkout of https://github.com/honojs/hono at
`62afa2ad9d617db720ba97a1bec20aa75116f615` with dependencies installed from
its lock. The trial used Linux, Node 26.14.0, TypeScript 6.0.3, Gosanja
source `b6feacc` (the binary still says 0.11.1), adapter 0.4.2 and
scip-typescript 0.6.2+gosanja.21. For the two counts in one review, use
`181bafc` or its successor. Put the binaries on the search path.
Run in a scratch directory containing the checkout as `hono/`.

```toml
# cycles.toml
format-version = 1
[scope]
include = ["."]
[[rule]]
name = "file-cycles"
kind = "no-cycle-regression"
group-by = "file"
relations = ["ref"]
reference-site = "all"
target-placement = "direct-definition"
exclude-tests = true
non-increasing = ["nodes-in-cycles", "edges-in-cycles"]
```

```sh
set -e
for stage in before after
do
  if [ "$stage" = after ]; then
    sed -i "3cimport type { FC } from './base'\nimport type { PropsWithChildren } from './types'" hono/src/jsx/context.ts
  fi
  (cd hono && node_modules/.bin/tsc -p tsconfig.build.json --noEmit)
  gosanja index --adapter typescript --root hono --layers base,syntax,build --out "$stage"
  gosanja validate "$stage" --root hono
  python3 pairs.py "$stage"
done
gosanja structure review after --previous before --config cycles.toml --brief \
  --require-file src/jsx/context.ts
```

The review confirmed placement of the edited file and exited 0. Its cycle
line read as follows.

```text
file-cycles · 0 new mutually reachable pairs · 94 pairs no longer observed
```

Save the following as `pairs.py`. This independent probe uses Python 3.14.10
and assumes this fixture's direct definitions and test markers. It prints the
best individual candidate for each group that split. It uses explicit
reachability sets and repeats a traversal per direction, so use it only on
small inputs.

```python
from collections import defaultdict
from pathlib import Path
import json, sys

def rows(table):
    with (Path(sys.argv[1]) / (table + ".jsonl")).open(encoding="utf8") as stream:
        yield from map(json.loads, stream)

tests = {f["path"] for f in rows("files") if f.get("test") == "file"}
targets = {e["key"]: e["def"]["file"] for e in rows("entities") if e.get("def")}
sites = defaultdict(list)
for r in rows("relations"):
    dst = targets.get(r["to"])
    if r["rel"] == "ref" and dst and dst not in tests:
        for src, line, col, *_ in r["sites"]:
            if src != dst and src not in tests:
                sites[src, dst].append((line + 1, col + 1))

def groups(edges):
    graph = defaultdict(set)
    for a, b in edges:
        graph[a].add(b)
    reach = {}
    for a in list(graph):
        seen, todo = set(), [a]
        while todo:
            b = todo.pop()
            if b not in seen:
                seen.add(b)
                todo.extend(graph[b])
        reach[a] = seen
    parts = {frozenset(b for b in reach[a] if a in reach.get(b, ())) for a in reach}
    return [s for s in parts if len(s) > 1]

def pairs(parts):
    return sum(len(s) * (len(s) - 1) // 2 for s in parts)

parts = groups(sites)
print(len(sites), sorted(map(len, parts), reverse=True), pairs(parts))
for group in sorted(parts, key=lambda g: (-len(g), sorted(g))):
    edges = {(a, b) for a, b in sites if a in group and b in group}
    scores = []
    for edge in edges:
        drop = pairs([group]) - pairs(groups(edges - {edge}))
        if drop:
            scores.append((-drop, len(sites[edge]), edge))
    if scores:
        score, count, edge = min(scores)
        print(len(group), len(edges), len(scores), -score, count, edge, min(sites[edge]))
```

## What to expose to a coding agent

**Implemented in review.** Show any pairs no longer observed next to new
pairs, also in `--brief`. Keep the two counts separate. A drop never cancels
a new violation. Renames and deletions can also cause a drop. Suppress both
figures when pair comparison is held.

**Implemented as `gosanja structure cycles`.** It lists the directions that
would split each group with the source lines, the number of sites, what they
refer to, and the predicted sizes of the remaining groups. The output ends
with the identity of the snapshot. If no individual removal splits a group,
it says so. The four-file group after this edit was such a case.

**Implemented in the viewer.** Open a cycle from Summary to see which
directions would split it and how many pairs of files would lose mutual
reachability. Select a direction to inspect the sites used for the estimate.
The viewer refers readers to the command when the number of files times
the number of directions exceeds 1,048,576. The command also gives the
sizes of the groups that would remain.

**Limits.** The simulation assumes no replacement edges. A real edit may
introduce some. Thirty previously unobserved paths remained in review.
The trial did not run Hono's full tests, measure runtime loading or establish
a preferable public API. The candidate in the 30-file group was simulated
only. Neither the project nor its upstream repository was modified outside
the scratch copy.
