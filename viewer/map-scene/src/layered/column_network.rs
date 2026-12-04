use std::collections::BTreeSet;

const MAX_WORK: usize = 3_000_000;
const MAX_PIVOTS: usize = 1_200;

#[derive(Clone, Copy)]
struct Arc {
    tail: usize,
    head: usize,
    separation: i64,
    weight: i64,
}

struct Network {
    x: Vec<i64>,
    arcs: Vec<Arc>,
    work: usize,
}

impl Network {
    fn slack(&self, arc: Arc) -> i64 {
        self.x[arc.head] - self.x[arc.tail] - arc.separation
    }

    fn spend(&mut self, work: usize) -> bool {
        if self.work.saturating_add(work) > MAX_WORK {
            return false;
        }
        self.work += work;
        true
    }

    fn initial_tree(&mut self, anchor: usize) -> Option<BTreeSet<usize>> {
        let mut included = vec![false; self.x.len()];
        included[anchor] = true;
        let mut tree = BTreeSet::new();
        while tree.len() + 1 < self.x.len() {
            if !self.spend(self.arcs.len() + self.x.len()) {
                return None;
            }
            let (index, arc) = self
                .arcs
                .iter()
                .copied()
                .enumerate()
                .filter(|(_, arc)| included[arc.tail] != included[arc.head])
                .min_by_key(|&(index, arc)| (self.slack(arc), index))?;
            let slack = self.slack(arc);
            let (shift, newcomer) = if included[arc.tail] {
                (slack, arc.head)
            } else {
                (-slack, arc.tail)
            };
            for (index, coordinate) in self.x.iter_mut().enumerate() {
                if included[index] {
                    *coordinate += shift;
                }
            }
            included[newcomer] = true;
            tree.insert(index);
        }
        Some(tree)
    }

    fn optimise(&mut self, anchor: usize) -> bool {
        let Some(mut tree) = self.initial_tree(anchor) else {
            return false;
        };
        let mut balance = vec![0_i64; self.x.len()];
        for arc in &self.arcs {
            balance[arc.tail] -= arc.weight;
            balance[arc.head] += arc.weight;
        }

        let mut visited_trees = BTreeSet::new();
        for _ in 0..MAX_PIVOTS {
            if !self.spend(5 * self.x.len() + self.arcs.len()) {
                return false;
            }
            if !visited_trees.insert(tree.iter().copied().collect::<Vec<_>>()) {
                return false;
            }
            let cuts = TreeCuts::new(anchor, &tree, &self.arcs, &balance);
            let leaves = tree.iter().find_map(|&index| {
                let arc = self.arcs[index];
                let (child, head_is_child) = if cuts.parent[arc.head] == Some(arc.tail) {
                    (arc.head, true)
                } else {
                    (arc.tail, false)
                };
                let multiplier = if head_is_child { 1 } else { -1 };
                (multiplier * cuts.subtree_balance[child] < 0).then_some((
                    index,
                    child,
                    head_is_child,
                    multiplier,
                ))
            });
            let Some((leave, child, head_is_child, multiplier)) = leaves else {
                return true;
            };

            let entering = self
                .arcs
                .iter()
                .copied()
                .enumerate()
                .filter(|(_, arc)| {
                    let from_head = cuts.below(child, arc.tail) == head_is_child;
                    let to_head = cuts.below(child, arc.head) == head_is_child;
                    from_head && !to_head
                })
                .min_by_key(|&(index, arc)| (self.slack(arc), index));
            let Some((enter, arc)) = entering else {
                return false;
            };
            let delta = multiplier * self.slack(arc);
            for (index, position) in self.x.iter_mut().enumerate() {
                if cuts.below(child, index) {
                    *position += delta;
                }
            }
            tree.remove(&leave);
            tree.insert(enter);
        }
        false
    }
}

struct TreeCuts {
    parent: Vec<Option<usize>>,
    first: Vec<usize>,
    after: Vec<usize>,
    subtree_balance: Vec<i64>,
}

impl TreeCuts {
    fn new(anchor: usize, tree: &BTreeSet<usize>, arcs: &[Arc], balance: &[i64]) -> Self {
        let count = balance.len();
        let mut children = vec![Vec::new(); count];
        for &index in tree {
            let arc = arcs[index];
            children[arc.tail].push(arc.head);
            children[arc.head].push(arc.tail);
        }
        let mut result = Self {
            parent: vec![None; count],
            first: vec![0; count],
            after: vec![0; count],
            subtree_balance: balance.to_vec(),
        };
        let mut stack = vec![(anchor, false)];
        let mut clock = 0;
        while let Some((node, exit)) = stack.pop() {
            if exit {
                result.after[node] = clock;
                if let Some(parent) = result.parent[node] {
                    result.subtree_balance[parent] += result.subtree_balance[node];
                }
            } else {
                result.first[node] = clock;
                clock += 1;
                stack.push((node, true));
                for &child in children[node].iter().rev() {
                    if Some(child) != result.parent[node] {
                        result.parent[child] = Some(node);
                        stack.push((child, false));
                    }
                }
            }
        }
        result
    }

    fn below(&self, root: usize, vertex: usize) -> bool {
        (self.first[root]..self.after[root]).contains(&self.first[vertex])
    }
}

/// Minimize weighted lateral span with hard within-layer separation.
/// Coordinates and separations are quantized by the caller.
pub(super) fn solve(
    widths: &[i64],
    rows: &[Vec<usize>],
    links: &[(usize, usize)],
    card_gap: i64,
    dummy_gap: i64,
) -> (Vec<i64>, bool) {
    let visible = widths.len();
    let mut network = Network {
        x: vec![0; widths.len() + links.len() + 1],
        arcs: Vec::new(),
        work: 0,
    };
    let (x, arcs) = (&mut network.x, &mut network.arcs);
    let anchor = x.len() - 1;
    for row in rows {
        for &[a, b] in row.array_windows() {
            let gap = if widths[a] == 0 || widths[b] == 0 {
                dummy_gap
            } else {
                card_gap
            };
            let separation = (widths[a] + widths[b] + 1) / 2 + gap;
            x[b] = x[a] + separation;
            arcs.push(Arc {
                tail: a,
                head: b,
                separation,
                weight: 0,
            });
        }
    }
    for (i, &(a, b)) in links.iter().enumerate() {
        let aux = visible + i;
        x[aux] = x[a].min(x[b]);
        let weight = match (widths[a] == 0, widths[b] == 0) {
            (true, true) => 8,
            (false, false) => 1,
            _ => 2,
        };
        for head in [a, b] {
            arcs.push(Arc {
                tail: aux,
                head,
                separation: 0,
                weight,
            });
        }
    }
    for head in 0..anchor {
        arcs.push(Arc {
            tail: anchor,
            head,
            separation: 0,
            weight: 0,
        });
    }
    let optimal = network.optimise(anchor);
    debug_assert!(network.arcs.iter().all(|&arc| network.slack(arc) >= 0));
    network.x.truncate(visible);
    (network.x, optimal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weighted_span_joins_a_long_chain_and_preserves_clearance() {
        let result = solve(
            &[120, 120, 0, 100, 0],
            &[vec![0, 1], vec![2, 3], vec![4]],
            &[(0, 2), (2, 4), (1, 3)],
            20,
            10,
        );
        assert!(result.1);
        let x = &result.0;
        assert!(x[1] - x[0] >= 140 && x[3] - x[2] >= 60);
        assert_eq!(x[0], x[2]);
        assert_eq!(x[2], x[4]);
        assert_eq!(x[1], x[3]);
    }

    #[test]
    fn same_order_and_opposing_arcs_have_a_certified_minimum() {
        let rows = [vec![0, 1], vec![2, 3]];
        let links = [(0, 3), (1, 2)];
        let result = solve(&[20; 4], &rows, &links, 10, 8);
        assert!(result.1);
        let x = &result.0;
        assert_eq!((x[3] - x[0]).abs() + (x[2] - x[1]).abs(), 60);
        assert_eq!(result, solve(&[20; 4], &rows, &links, 10, 8));
    }
}
