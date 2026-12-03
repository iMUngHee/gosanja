function groupByRank(nodes) {
  const byRank = new Map();
  for (const node of nodes) {
    if (!byRank.has(node.rank)) byRank.set(node.rank, []);
    byRank.get(node.rank).push(node);
  }
  return [...byRank.entries()]
    .toSorted(([a], [b]) => a - b)
    .map(([, group]) =>
      group.toSorted((a, b) => a.ordinal - b.ordinal || a.id - b.id),
    );
}

function withOrdinals(groups, slots) {
  return groups.flatMap((group) =>
    group.map((node, index) => ({
      ...node,
      ordinal: slots.get(node.rank)[index],
    })),
  );
}

function better(candidate, current) {
  return (
    candidate.crossings < current.crossings ||
    (candidate.crossings === current.crossings &&
      candidate.sharedLength < current.sharedLength)
  );
}

// Orders only within the input ranks. Every evaluated scene uses the same router.
export function optimizeOrder(input, evaluate) {
  const groups = groupByRank(input.nodes);
  const slots = new Map(
    groups.map((group) => [group[0].rank, group.map((node) => node.ordinal)]),
  );
  const nodes = new Map(input.nodes.map((node) => [node.id, node]));
  const neighbors = new Map(input.nodes.map((node) => [node.id, []]));
  for (const { source, target } of input.edges.toSorted(
    (a, b) => a.id - b.id,
  )) {
    const from = nodes.get(source);
    const to = nodes.get(target);
    neighbors.get(from.id).push(to);
    neighbors.get(to.id).push(from);
  }
  const rowCount = new Map(
    groups.map((group) => [group[0].rank, group.length]),
  );
  const position = new Map();
  const update = (group) => {
    group.forEach((node, ordinal) =>
      position.set(node.id, (ordinal + 0.5) / rowCount.get(node.rank)),
    );
  };
  groups.forEach(update);

  let trials = 0;
  let bestGroups = groups.map((group) => [...group]);
  let best;
  function consider(candidate) {
    const score = evaluate(withOrdinals(candidate, slots));
    trials++;
    if (best && !better(score, best)) return false;
    best = score;
    return true;
  }
  consider(groups);
  for (let pass = 0; pass < 8; pass++) {
    for (const group of pass % 2 ? groups.toReversed() : groups) {
      const ranks = new Map(
        group.map((node) => {
          const related = neighbors.get(node.id);
          const directional = related.filter((peer) =>
            pass % 2 ? peer.rank >= node.rank : peer.rank <= node.rank,
          );
          const active = directional.length ? directional : related;
          const positions = active.map((peer) => position.get(peer.id));
          const barycenter = positions.length
            ? positions.reduce((sum, value) => sum + value, 0) /
              positions.length
            : position.get(node.id);
          return [node.id, barycenter];
        }),
      );
      group.sort(
        (a, b) =>
          ranks.get(a.id) - ranks.get(b.id) ||
          position.get(a.id) - position.get(b.id) ||
          a.id - b.id,
      );
      update(group);
    }
    if (consider(groups)) bestGroups = groups.map((group) => [...group]);
  }

  // Score adjacent swaps by the actual centerline intersections, including long
  // and same-rank edges that the barycenter approximation sees only indirectly.
  for (let pass = 0; pass < 6; pass++) {
    let improved = false;
    for (const group of bestGroups) {
      const swaps = group.slice(1).map((_, index) => index);
      if (pass % 2) swaps.reverse();
      for (const a of swaps) {
        const b = a + 1;
        [group[a], group[b]] = [group[b], group[a]];
        if (consider(bestGroups)) improved = true;
        else [group[a], group[b]] = [group[b], group[a]];
      }
    }
    if (!improved) break;
  }
  return { nodes: withOrdinals(bestGroups, slots), trials };
}
