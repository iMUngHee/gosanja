# Layered graph layout and readable dependency routes

Observed on 2026-12-04. This record covers published results, documented tool
behavior, one local probe and proposals for the Gosanja structure map. The
starting points were [code-graph tools](ai-era-code-graph-tools.md),
[code-graph engines](code-graph-engines.md) and
[visualization and conformance](visualization-history-conformance.md).
The repository observations below are from Gosanja commit
`6c3692011365d39d0c6a8886db0cbabb5a81d18b`.

## Published layout methods

Sugiyama, Tagawa and Toda (1981) introduced a method for organizing directed
hierarchies into layers. Modern implementations divide the work into passes.
ELK documents the following five phases and inserts additional processors between
them for features such as ports and long edges. [^sugiyama] [^elk-phases]

| Phase | Representative methods and consequences |
| --- | --- |
| Cycle breaking | Choose a feedback arc set, for example by a greedy ordering, and temporarily reverse those arcs for layout. Restore the input directions and arrowheads at output. Strongly connected components can instead be condensed for assignment of the outer ranks. That leaves the internal positions and routes to a separate policy. |
| Layer assignment | Give each forward edge a minimum integer span. Longest-path ranks give a straightforward starting solution. Network simplex can minimize the weighted sum of spans for the rank constraints. A shorter total span can reduce the number of intermediate vertices. This objective leaves crossings and pixel geometry to later phases. |
| Ordering within layers | Represent each long edge by a chain of dummy vertices through intermediate layers. During a two-layer sweep, sort the movable layer using a barycenter (mean neighbor position) or a median of neighbor positions in the fixed layer. A local adjacent swap can test whether the order improves. Repeat in both directions with a stable tie-break. This is a heuristic for the crossing objective. |
| Coordinate assignment | Brandes–Köpf aligns compatible vertices and long-edge dummies into blocks, compacts each of four directional variants and combines the results. Use the authors' erratum when implementing the algorithm. Actual card widths and clearances still determine feasible positions. |
| Routing | Convert the ranks, orders and port positions into paths. Orthogonal routes use horizontal and vertical segments and need channel space for the bends. Polyline or spline geometry gives a different balance of continuity and spacing. Ports specify attachment side, order or position at a card instead of forcing every incident direction through one point. |

Gansner, Koutsofios, North and Vo (1993) describe the DOT lineage in more
detail. Their rank objective sums weighted rank differences subject to minimum
edge spans. They use a weighted median plus local transpositions for crossing
reduction, another ranking problem on an auxiliary graph for coordinates, and
splines for routing. This separates a useful ranking optimality claim from
the rest of the drawing. Brandes–Köpf is a separate coordinate method and
the erratum describes two flaws in the original formulation. [^dot-paper] [^bk] [^bk-erratum]

### Layout engines and controls

The ELK reference reported the following Layered options. Defaults are from
the official reference on the observation date. The Eclipse Foundation lists
ELK 0.12.2, and the local JavaScript probe below uses elkjs 0.12.2. The option
names in the table use the short `elk.` prefix accepted by elkjs. [^elk] [^elk-release] [^elkjs]

| Purpose | Option and documented default |
| --- | --- |
| Algorithm and direction | Set `elk.algorithm=layered` and a definite `elk.direction` such as `RIGHT` or `DOWN` for the comparison. The Layered direction default is `UNDEFINED`. |
| Cycle breaking and ranks | `elk.layered.cycleBreaking.strategy=GREEDY`, `elk.layered.layering.strategy=NETWORK_SIMPLEX`. `elk.layered.feedbackEdges` defaults to `false` and can route feedback around nodes to emphasize it. |
| Ordering and coordinates | `elk.layered.crossingMinimization.strategy=LAYER_SWEEP` and `elk.layered.nodePlacement.strategy=BRANDES_KOEPF`. Model-order preferences are available through `elk.layered.considerModelOrder.strategy`. The default is `NONE`. A fixed model order or a preference changes the search space or cost and can change crossings. |
| Routing and separation | `elk.edgeRouting=ORTHOGONAL`. Also compare `POLYLINE` or `SPLINES` with the same card sizes where relevant. Inspect `elk.spacing.nodeNode`, `elk.layered.spacing.nodeNodeBetweenLayers` and `elk.layered.spacing.edgeEdgeBetweenLayers` separately. |
| Ports | `elk.portConstraints` defaults to `UNDEFINED`. Set explicit ports and choose `FIXED_SIDE`, `FIXED_ORDER` or `FIXED_POS` according to the constraint. Side and order are useful where the same card has separately selectable directions. |
| Shared attachment and hierarchy | `elk.layered.mergeEdges=false` is the default. When enabled it shares an implicit input or output port for edges without explicit ports. `elk.layered.mergeHierarchyEdges` is a separate option with default `true`. If a comparison uses compound layout, record that choice separately and keep cross-hierarchy semantics in the input. |
| Repeatability | The documented `elk.randomSeed` default is `1`. Pin the comparison tool version and input order as well as the seed. A seed does not establish geometry parity across versions or runtimes. |

The model-order and port behavior is documented separately. The ELK option
pages also specify what the two merge controls apply to. [^elk-order] [^elk-ports] [^elk-merge]

- **Graphviz dot.** A useful comparison for independent layered ranks and
  ordering. `rankdir`, `minlen`, `weight`, `nodesep` and `ranksep` make important
  constraints explicit. Use a spline or polyline comparison when endpoint
  attachment matters. The official `splines=ortho` documentation says that
  this router does not handle ports or dot edge labels. The local Graphviz
  executable reports 16.1.0. This record did not run a Graphviz layout.
  [^dot] [^dot-splines]
- **Dagre.** A client-side layered layout with node sizes supplied by the
  caller. The project wiki describes the `network-simplex` default ranker,
  `tight-tree` and `longest-path` alternatives, `acyclicer=greedy` and
  returned edge points. It credits the DOT and Brandes–Köpf methods.
  Use it as a rank and placement comparison. Its documented output points
  do not establish a fixed-port orthogonal routing contract. The rolling
  project wiki was read and no Dagre binary was run. [^dagre]

### Placement, shared routes and order within a channel

**Node Placement (phase 4).** Brandes–Köpf uses median neighbors to
choose compatible alignments, then compacts aligned blocks with clearance
constraints. Its four orientations vary the directions of layer and
within-layer traversal. The balanced result combines those runs. This
is different from placing every card at the mean of all its neighbors.
In ELK, compare the default `BRANDES_KOEPF` with
`elk.layered.nodePlacement.bk.fixedAlignment=BALANCED` and its documented
default `NONE`. `elk.layered.nodePlacement.bk.edgeStraightening` defaults
to `IMPROVE_STRAIGHTNESS` and trades drawing area for straighter edges.
`LINEAR_SEGMENTS` is a separate strategy following Sander's pendulum
placement. `NETWORK_SIMPLEX` at this stage operates on coordinates and
is separate from the phase 2 ranker of the same name. Preserve card sizes
in the first comparison. Use a consistent main flow direction and compare
both Fit and fixed-scale views. [^bk] [^bk-erratum] [^elk-phases] [^elk-bk-align] [^elk-bk-straight]

**Edge Routing (phase 5).** Sander introduced a hierarchical Manhattan
heuristic with controlled segment sharing, and later described routing
directed hyperedges with multiple sources and targets. Schulze, Spönemann
and von Hanxleden extend the layered approach to route edges with port
constraints and document how ports become more constrained between passes.
In ELK, `elk.edgeRouting=ORTHOGONAL` selects the orthogonal router.
`elk.layered.mergeEdges` determines whether edges without explicit ports
share an input or output attachment on each node. It is an attachment
policy. The shared port alone gives no rule for how many channels the
resulting common segment occupies. `elk.layered.mergeHierarchyEdges`
applies to a different, hierarchy-crossing case. For an explicit fan-out
or fan-in comparison, supply the same source or target port ID for that
group and retain the member edge IDs. Inspect the actual branch points
and rendered paths. [^sander-manhattan] [^sander-hyper] [^ports-paper] [^elk] [^elk-merge]

**Track order (within phase 5).** A top-down layout places horizontal
segments at different heights between two consecutive layers. Spönemann
et al. show that counting crossings of straight segments in phase 3
can either undercount or overcount the orthogonal crossings after routing.
Their orthogonal model counts crossings after assigning tracks to
hyperedges. In a left-to-right view, transpose the axes. Treat
`elk.layered.spacing.edgeEdgeBetweenLayers` as a clearance control and
`elk.layered.spacing.nodeNodeBetweenLayers` as a layer gap control.
Neither value specifies which of two routes goes first. [^crossings] [^elk]

For a Gosanja trial with fixed endpoint ports, compare the two height
orders of each pair of candidate horizontal spans. With A above B,
A's horizontal span can cross B's downward leg from its source, and
B's span can cross A's downward leg to its target. The opposite height
order swaps those tests. Count strict interior intersections, then
record endpoint contacts and shared length separately. A group can use
the same height as another when their visible spans are disjoint with
clearance. Use the lower-crossing order as a preference, with stable
IDs to break ties. Where preferences conflict, compare a bounded set
of deterministic orders, or split a troublesome span and reroute it.
This is a proposed scoring rule for the trial. It leaves the full
orthogonal geometry and click behavior to the final evaluation.

### Local probe of implicit ELK ports

On Linux x86-64 with Node 26.14.0, npm 11.21.3 and elkjs 0.12.2, run
`npm install --ignore-scripts --save-exact elkjs@0.12.2` in an empty scratch
directory. Save the snippet as `trial.cjs` and run `node trial.cjs`. The two
inputs differ only in `mergeEdges`. No explicit ports or drawing interaction
are part of this probe.

```js
const ELK = require("elkjs/lib/elk.bundled.js");
const elk = new ELK();
(async () => {
  for (const mergeEdges of [false, true]) {
    const result = await elk.layout({
      id: "root",
      layoutOptions: {
        "elk.algorithm": "layered",
        "elk.direction": "RIGHT",
        "elk.edgeRouting": "ORTHOGONAL",
        "elk.randomSeed": "1",
        "elk.layered.mergeEdges": String(mergeEdges),
      },
      children: ["a", "b", "c"].map(id => ({id, width: 80, height: 40})),
      edges: ["b", "c"].map(id => ({id: "a" + id, sources: ["a"], targets: [id]})),
    });
    console.log(mergeEdges, result.edges.map(
      ({id, sections}) => [id, sections[0].startPoint]
    ));
  }
})();
```

With merging off, the starts of `ab` and `ac` were `(92, 32)` and
`(92, 45.333333333333336)`. With merging on, both started at `(92, 32)`.
Both edge IDs were present in both outputs. This three-node probe
establishes a difference in rendered attachment positions. It leaves
readability, full-path overlap, runtime at workload scale and fixed-port
behavior unmeasured.

## Bundling and reading evidence

Holten (2006) routes adjacency edges toward their paths through a separate
containment hierarchy, using those paths to guide splines. This can reveal
aggregate relationships between groups. Section 3 and Figure 4 show that
strong bundling can also make distinct endpoint pairs look interchangeable.
The paper reports an informal evaluation. Its bundling strength examples
illustrate the trade-off and do not establish a general threshold. [^holten]

Confluent drawings encode adjacency by smooth traversability of tracks.
Their junction rules are intended to preserve the adjacency represented
by the drawing. Ordinary orthogonal trunks do not inherit that guarantee.
Edge-path bundling (Wallinger et al., 2021 preprint) constrains candidate
paths using the graph and discusses misleading connections in ordinary
bundling. Its claim is about a particular class of ambiguity.
Power-confluent work distinguishes further node-split and short-circuit
problems. None of these sources establishes performance for selecting a
directed reference in a code map. [^confluent] [^edge-path] [^power]

Selassie, Heller and Heer (2011) separate opposing flows in directional
bundles and use topology to decide which edges can share a bundle.
This preserves more information about aggregate direction. A directional
lane alone still leaves the member edges to disambiguate. [^divided]

Telea et al. (2009) compared several node-link views with an enhanced
hierarchical bundling tool on large C/C++ call graphs. Five developers
favored bundling for their compound-graph exploration, where hundreds of
nodes competed for screen space. They also reported that paths were easier
to follow in the node-link views. The authors describe the timing as
informal and compare only selected tools. The evidence supports separate
overview and path tasks in our evaluation. [^telea]

For example, if the independent directions `A → X` and `B → Y` merge into
a common middle segment and then fork, following the visible trunk may
suggest `A → Y` or `B → X`. Even if metadata keeps all directions, an
unselected line may have no visually unique continuation. A terminal
fan-out from one source can avoid that particular false pairing and still
leave a common stem with several possible click targets. Aggregate views
and individual evidence selection therefore test different things.

### Published user studies

| Study and task | Result and limits |
| --- | --- |
| Purchase (1997), abstract relational graph questions | Crossing count was the strongest effect among the aesthetics tested. Bends and symmetry gave weaker effects in that experiment. The participants and graph tasks differ from maintainers reading directional references. [^purchase] |
| Ware, Purchase, Colpoys and McGill (2002), shortest-path search on generated graphs | After the number of edges on the path, continuity and crossings on that path were the strongest predictors. In their regression, 100 degrees of angular deviation contributed about 1.7 seconds and each path crossing about 0.65 seconds. Total graph crossing count was not significant in their comparison. Geometric edge length and hop count are different variables. The reported weights describe the study's graphs and tasks. [^ware] |
| Huang (2007 conference paper and 2008 preprint), eye-tracked graph tasks | Small crossing angles slowed path search and induced extra eye movements. Crossings had little impact on the node-location task in that study. A zero-crossing score can therefore miss the difficulty of tracing a single visually ambiguous route. [^huang] |
| Purchase, Allder and Carrington (2002), UML diagram preference | The study reports preferences for fewer crossings and bends, shorter connections and orthogonal structure. These are preference judgments in a domain-specific notation. They cannot rank accuracy or time for Gosanja. [^uml] |

Keep crossings, bends, route length, symmetry and screen footprint in the
evaluation. Give priority to direction and endpoint correctness and the
evidence task. Place a separate measure on the tested path or direction.
A layout can have fewer global crossings and perform worse at that task.

## Non-code editors and diagram tools

The table records documented features. Each right-hand column is a possible
application for the structure map. For rolling documentation without a
version label, the observation date identifies the page consulted. The editor
products were not installed or timed.

| Product | Documented behavior | Transfer to the structure map |
| --- | --- | --- |
| Blender 5.0 | Nodes have sockets and links. Inserting an eligible node on a link can offset surrounding nodes. A reroute node can carry links through an explicit intermediate point. [^blender] | Keep local changes local where possible. A transit point should preserve a direction's identity and remain distinct from a module. |
| Unreal Engine 5.9 Blueprints | Input and output pins have opposite sides. Execution pins and typed data pins denote different connections. Moving nodes is an editor operation. [^unreal] | Align incoming and outgoing ports with the reading direction. Preserve cycle and direction cues as well as position. |
| Houdini 22.0 | The editor can arrange all nodes, a selection, or upstream or downstream branches. The documentation warns that global rearrangement can radically change positions. Users can steer wires with dots. [^houdini-layout] [^houdini-wire] | Compare relayout of a changed neighborhood against full relayout. Transit control points can improve path continuity while stable card IDs anchor the view. |
| n8n and Node-RED | n8n exposes Tidy Up as an explicit workflow action. The Node-RED editor describes aligning or distributing selected nodes and connects nodes through ports. [^n8n] [^nodered-arrange] [^nodered-nodes] | Keep filter changes and evidence selection separate from a deliberate layout change. Preserve selected edge and card identity through any reordering. |
| yEd and draw.io | yEd has a hierarchical layout and a separate orthogonal router that can keep node positions fixed and route selected edges. draw.io exposes automatic layout, connector-only orthogonal routing and an option to retain manual waypoints. [^yed] [^yed-router] [^drawio] | Keep layer and port assignment separate from route generation so the baseline can be compared with a route-only variant on identical cards. |
| D2 and TALA | D2 exposes different engine capabilities. Its layout documentation lists container sizing for ELK and TALA, and relative placement next to an object for TALA. [^d2] | Treat compound groups, port constraints and preferred alignment as explicit fixtures. Compare where the engines can express the same constraints. |
| Mermaid | The versioned documentation distinguishes Dagre and ELK using the `layout` setting. The Mermaid 12 docs describe ELK as bundled and default for flowcharts and several other diagrams. [^mermaid] | Record the exact engine and renderer version and configuration with comparison images. The diagram syntax alone does not identify the layout algorithm. |

## Implications for Gosanja

### Observed constraints

The investigation brief describes views with 16–42 modules and 50–200
directed module pairs, including cycles. The current source supplies useful
boundaries to test. The structure map delegates scene geometry to Rust, with a
Wasm boundary for the viewer. At the inspected commit, the map's top-down
routing puts cards into two banks and can route through a common central
transit column. The arrangement can pick a bank split by crossing count.
Separately, bounded order refinement uses a cap of 96 directions, 144
candidates and 72,000,000 estimated work units. The current grouping
threshold is more than 24 cards. These are code observations, not latency
measurements. [^gosanja]

### Decisions to carry into the layout plan

| Decision | Starting point and comparison |
| --- | --- |
| Layer assignment | Keep recorded rank and display rank separate. Use feasible existing ranks or stable longest-path ranks first. Compare network simplex if shrinking spans would reduce dummy vertices. A reversed feedback edge is temporary. Preserve its original direction for evidence and reserve separate space for it. [^elk-phases] [^dot-paper] |
| Order within layers | Split long directions at intermediate layers for ordering. Run bounded two-sided sweeps over node or port order with stable ID ties. Advance a candidate using routed crossings and overlap as well as the phase 3 estimate. [^elk-phases] [^crossings] |
| Coordinates | Compare Brandes–Köpf block alignment and compaction against the current coordinates and a balanced variant, using identical card dimensions. Check whether cards align with their actual connections and whether they still fit at readable scale. [^bk] [^bk-erratum] [^elk-bk-align] |
| Ports | Assign opposite sides to incoming and outgoing forward directions, with stable order on each side. Give reciprocal and same-layer routes distinct attachments where possible. Verify each ID, arrow direction and hit target at the minimum zoom. [^ports-paper] [^elk-ports] |
| Paths | Use channels between adjacent layers and keep long legs visibly continuous through their transit points. Compare track heights using horizontal-to-vertical intersections after port placement. Provide a deterministic effort limit and a separate feedback route. [^sander-hyper] [^crossings] |
| Sharing | Compare a distinct-route control with two independent variants. One can share a departure through one adjacent channel for the same source port. The other can share a short final approach at the same target port. For each variant retain branch IDs, keep arrows on real targets and verify that joining two branches cannot suggest an absent endpoint pair. If a shared portion has several actual hit targets, present them explicitly. [^elk-merge] [^confluent] [^telea] |
| Evaluation | Compare the landed scene, a distinct-route candidate, both sharing variants and a pinned elkjs reference on identical inputs. Keep exact direction and evidence selection as gates. Use route-relative overlap and task performance alongside global crossings and Fit. Keep elkjs outside the Rust/Wasm runtime. [^telea] [^ware] |

### Proposed evaluation

- **Inputs.** Pin a public Gosanja workspace snapshot and a public
  TypeScript workspace snapshot. Export stable node IDs, module-pair IDs,
  dimensions, scope, test filter and weights before laying out any variant.
  Add public synthetic graphs around 16/50, 24/96 and 42/200
  (modules/directions) and around the existing grouping and refinement
  boundaries. Cover a fan-in, fan-out, same-layer and feedback edges, a
  reciprocal pair, a long edge passing intermediate ranks, a dense
  strongly connected component and a disconnected component. For a
  cross-hierarchy case, keep containment and directed adjacency distinct.
- **Hard gates.** Assert a bijection of visual directions to input IDs and
  one retrievable evidence target per ID. Arrow direction must match the
  input. Paths must avoid unrelated card interiors and labels. A shared
  stretch must not imply an absent endpoint pair. Hit tests must distinguish
  the right direction at the stated zoom and DPR or offer an explicit list
  of actual choices. Test selected-edge continuity and keyboard traversal.
  Repeat with shuffled inputs and compare canonical output across native
  and Wasm under identical dimensions and quantized coordinates.
- **Geometry.** Compare proper crossings and crossings per selected route,
  collinear overlap length, and near-parallel length below a stated screen
  spacing. Count route bends, direction changes through successive legs,
  the length and share of routes using the most crowded channel, arrow
  separation, card area and fitted zoom. Report median and tail values or
  worst examples. Keep pairwise crossings and overlapping segment length
  separate. A long shared segment can erase crossings from a counter while
  making endpoints harder to read.
- **Human tasks.** Counterbalance variants and prompts with identical
  labels, sizes and evidence. Ask a reader to locate a named module,
  follow a specified direct arrow to its source and target, reject an absent
  pair near a shared segment, trace a short multi-hop path, and open a
  reference in an SCC. Record accuracy, wrong directions, time to evidence,
  zoom and pan actions and misses. Separate preference from performance.
  Report paired results per graph and task. First use these trials to
  discard misleading variants. Derive any cross-project performance target
  only after establishing the workload.
- **Budget.** Record cold and warm median/p95 layout time on the supported
  browser and hardware, native and Wasm results separately, peak memory
  and fallback frequency. Time ordering, routing and paint independently.
  Scale the work limit by deterministic counts of candidates, dummy
  vertices or segment comparisons. Keep elapsed time as a measured
  regression metric. A wall-clock early exit would select different
  geometry at different speeds.

## Source notes

[^sugiyama]: Sugiyama, Tagawa and Toda, *Methods for Visual Understanding of Hierarchical System Structures* (1981). Bibliographic record. https://oamonitor.ireland.openaire.eu/rpo/tcd/search/publication?pid=10.1109%2Ftsmc.1981.4308636

[^elk-phases]: Eclipse Layout Kernel, Layered overview. https://eclipse.dev/elk/blog/posts/2025/25-08-21-layered.html

[^dot-paper]: Gansner, Koutsofios, North and Vo, *A Technique for Drawing Directed Graphs* (1993). https://graphviz.org/documentation/TSE93.pdf

[^bk]: Brandes and Köpf, *Fast and Simple Horizontal Coordinate Assignment* (GD 2001 proceedings). https://kim246.wwwdns.kim.uni-konstanz.de/publications/bk-fshca-01.pdf

[^bk-erratum]: Brandes and Köpf, erratum (2020). https://arxiv.org/abs/2008.01252

[^elk]: Eclipse Layout Kernel, Layered algorithm and option defaults. https://eclipse.dev/elk/reference/algorithms/org-eclipse-elk-layered.html

[^elk-release]: Eclipse Foundation, ELK 0.12.2 release. https://projects.eclipse.org/projects/modeling.elk/releases/0.12.2

[^elkjs]: elkjs, package and usage. https://www.npmjs.com/package/elkjs

[^elk-order]: Eclipse Layout Kernel, Layered model ordering and constraints. https://eclipse.dev/elk/blog/posts/2023/23-01-09-constraining-the-model.html

[^elk-ports]: Eclipse Layout Kernel, port constraints. https://eclipse.dev/elk/reference/options/org-eclipse-elk-portConstraints.html

[^elk-merge]: Eclipse Layout Kernel, two independent merge controls. https://eclipse.dev/elk/reference/options/org-eclipse-elk-layered-mergeEdges.html and https://eclipse.dev/elk/reference/options/org-eclipse-elk-layered-mergeHierarchyEdges.html

[^elk-bk-align]: Eclipse Layout Kernel, Brandes–Köpf alignment options. https://eclipse.dev/elk/reference/options/org-eclipse-elk-layered-nodePlacement-bk-fixedAlignment.html

[^elk-bk-straight]: Eclipse Layout Kernel, Brandes–Köpf edge straightening. https://eclipse.dev/elk/reference/options/org-eclipse-elk-layered-nodePlacement-bk-edgeStraightening.html

[^sander-manhattan]: Sander, *A fast heuristic for hierarchical Manhattan layout* (1996), publisher abstract. https://link.springer.com/chapter/10.1007/BFb0021828

[^sander-hyper]: Sander, *Layout of Directed Hypergraphs with Orthogonal Hyperedges* (GD 2003), publisher abstract. https://link.springer.com/chapter/10.1007/978-3-540-24595-7_35

[^ports-paper]: Schulze, Spönemann and von Hanxleden, *Drawing Layered Graphs with Port Constraints* (2014), Sections 2 and 4. https://rtsys.informatik.uni-kiel.de/~biblio/downloads/papers/jvlc13.pdf

[^crossings]: Spönemann, Schulze, Rüegg and von Hanxleden, *Counting Crossings for Layered Hypergraphs* (2014), Sections 1–4. https://rtsys.informatik.uni-kiel.de/~biblio/downloads/papers/diagrams14b.pdf

[^dot]: Graphviz, dot layout documentation. https://graphviz.org/docs/layouts/dot/

[^dot-splines]: Graphviz, routing styles and orthogonal restrictions. https://graphviz.org/docs/attrs/splines/

[^dagre]: Dagre, design references and configuration. https://github.com/dagrejs/dagre/wiki

[^holten]: Holten, *Hierarchical Edge Bundles* (2006), Sections 3–4. https://www.cs.jhu.edu/`misha/ReadingSeminar/Papers/Holten06.pdf

[^confluent]: Dickerson, Eppstein, Goodrich and Meng, *Confluent Drawings* (2002 preprint). https://arxiv.org/abs/cs/0212046

[^edge-path]: Wallinger et al., *Edge-Path Bundling* (2021 preprint). https://arxiv.org/abs/2108.05467

[^power]: Zheng, Pawar and Goodman, *Further Towards Unambiguous Edge Bundling* (2018 preprint). https://arxiv.org/abs/1810.09948

[^divided]: Selassie, Heller and Heer, *Divided Edge Bundling for Directional Network Data* (2011). https://vis.stanford.edu/papers/divided-edge-bundling.html

[^telea]: Telea, Ersoy, Hoogendorp and Reniers, *Comparison of Node-Link and Hierarchical Edge Bundling Layouts* (2009), Sections 3 and 4.5. https://drops.dagstuhl.de/storage/16dagstuhl-seminar-proceedings/dsp-vol09211/DagSemProc.09211.4/DagSemProc.09211.4.pdf

[^purchase]: Purchase, *Which aesthetic has the greatest effect on human understanding?* (1997), author manuscript Section 3. https://www.academia.edu/640504/Which_aesthetic_has_the_greatest_effect_on_human_understanding

[^ware]: Ware, Purchase, Colpoys and McGill, *Cognitive Measurements of Graph Aesthetics* (2002), regression and discussion. https://www.cs.kent.edu/`jmaletic/cs63903/papers/Ware02.pdf

[^huang]: Huang, *Using Eye Tracking to Investigate Graph Layout Effects* (2007) and preprint (2008). https://ieeexplore.ieee.org/abstract/document/4126225 and https://arxiv.org/abs/0810.4431

[^uml]: Purchase, Allder and Carrington, *Graph Layout Aesthetics in UML Diagrams: User Preferences* (2002). https://www.jgaa.info/index.php/jgaa/article/view/paper54

[^blender]: Blender 5.0 Manual, editing nodes and links. https://docs.blender.org/manual/en/5.0/interface/controls/nodes/editing.html

[^unreal]: Unreal Engine 5.9 documentation, Blueprint nodes and pins. https://dev.epicgames.com/documentation/unreal-engine/nodes-in-unreal-engine

[^houdini-layout]: Houdini 22.0 documentation, selection and branch layout. https://www.sidefx.com/docs/houdini/network/layout.html

[^houdini-wire]: Houdini 22.0 documentation, wire routing with dots. https://www.sidefx.com/docs/houdini/network/wire

[^n8n]: n8n documentation, workflow actions in the command bar. https://docs.n8n.io/build/keyboard-shortcuts

[^nodered-arrange]: Node-RED documentation, arranging workspace nodes. https://nodered.org/docs/user-guide/editor/workspace/arrange

[^nodered-nodes]: Node-RED documentation, nodes, ports and wires. https://nodered.org/docs/user-guide/editor/workspace/nodes

[^yed]: yEd manual, layout algorithms. https://yed.yworks.com/support/manual/layout.html

[^yed-router]: yEd manual, orthogonal edge router. https://yed.yworks.com/support/manual/layout/router_orthogonal.html

[^drawio]: draw.io manual, automatic layout dialogs. https://www.drawio.com/docs/manual/layouts/

[^d2]: D2 documentation, layout engine capabilities. https://d2lang.com/tour/layouts/

[^mermaid]: Mermaid 12 documentation, layout engines. https://mermaid.js.org/config/layouts.html

[^gosanja]: Repository sources for the inspected commit. https://github.com/iMUngHee/gosanja/blob/6c3692011365d39d0c6a8886db0cbabb5a81d18b/viewer/map-scene/src/flow.rs and https://github.com/iMUngHee/gosanja/blob/6c3692011365d39d0c6a8886db0cbabb5a81d18b/viewer/map-scene/src/order.rs and https://github.com/iMUngHee/gosanja/blob/6c3692011365d39d0c6a8886db0cbabb5a81d18b/viewer/map-scene/src/lib.rs
