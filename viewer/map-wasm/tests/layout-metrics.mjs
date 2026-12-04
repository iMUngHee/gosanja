function segments(points) {
  return points.slice(1).flatMap(([x, y], i) => {
    const [a, b] = points[i];
    if (x === a && y !== b)
      return [
        { vertical: true, axis: x, start: Math.min(y, b), end: Math.max(y, b) },
      ];
    if (y === b && x !== a)
      return [
        {
          vertical: false,
          axis: y,
          start: Math.min(x, a),
          end: Math.max(x, a),
        },
      ];
    return [];
  });
}

export function measure(routes) {
  const edges = routes.map((paths) => paths.flatMap(segments));
  let crossings = 0;
  let sharedLength = 0;
  let minimumParallelGap = Infinity;
  for (let i = 0; i < edges.length; i++) {
    for (let j = i + 1; j < edges.length; j++) {
      for (const a of edges[i]) {
        for (const b of edges[j]) {
          if (a.vertical === b.vertical) {
            const overlap = Math.min(a.end, b.end) - Math.max(a.start, b.start);
            if (overlap > 0) {
              const distance = Math.abs(a.axis - b.axis);
              minimumParallelGap = Math.min(minimumParallelGap, distance);
              if (distance < 1) sharedLength += overlap;
            }
          } else {
            const [column, row] = a.vertical ? [a, b] : [b, a];
            if (
              row.axis > column.start &&
              row.axis < column.end &&
              column.axis > row.start &&
              column.axis < row.end
            )
              crossings++;
          }
        }
      }
    }
  }
  return {
    crossings,
    sharedLength,
    minimumParallelGap: Number.isFinite(minimumParallelGap) ? minimumParallelGap : null,
    routedEdges: edges.filter((edge) => edge.length).length,
  };
}

export function geometry(open) {
  const startTime = performance.now();
  const map = open();
  const ms = performance.now() - startTime;
  const packed = map.take_packed();
  const edges = packed.edges;
  const coordinates = packed.points;
  const routes = [];
  for (let index = 0; index < edges.length; index += 5) {
    const start = edges[index + 3] * 2;
    const count = edges[index + 4];
    routes.push([
      Array.from({ length: count }, (_, i) => [
        coordinates[start + i * 2],
        coordinates[start + i * 2 + 1],
      ]),
    ]);
  }
  const geometry = packed.cards;
  const usesFixedOrder = packed.uses_fixed_order;
  const cards = packed.node_labels.map((label, index) => {
    const [x, y, width, height] = geometry.subarray(index * 4, index * 4 + 4);
    return { label, x, y, width, height };
  });
  packed.free();
  map.free();
  return { ms, cards, routes, usesFixedOrder };
}

export async function layered(elk, input) {
  const elkStart = performance.now();
  const arranged = await elk.layout({
    id: "root",
    layoutOptions: {
      "elk.algorithm": "layered",
      "elk.direction": "RIGHT",
      "elk.edgeRouting": "ORTHOGONAL",
      "elk.partitioning.activate": "true",
      "elk.spacing.nodeNode": "16",
      "elk.layered.spacing.nodeNodeBetweenLayers": "44",
    },
    children: input.nodes.map(({ id, rank }) => ({
      id: String(id),
      width: 132,
      height: 27,
      layoutOptions: { "elk.partitioning.partition": String(rank) },
    })),
    edges: input.edges.map(({ id, source, target }) => ({
      id: String(id),
      sources: [String(source)],
      targets: [String(target)],
    })),
  });
  const elkMs = performance.now() - elkStart;
  const elkRoutes = arranged.edges.map((edge) =>
    (edge.sections ?? []).map((path) =>
      [path.startPoint, ...(path.bendPoints ?? []), path.endPoint].map(
        ({ x, y }) => [x, y],
      ),
    ),
  );
  return { arranged, routes: elkRoutes, ms: elkMs };
}
