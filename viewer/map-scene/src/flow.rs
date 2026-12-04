use std::{cmp::Reverse, collections::BTreeMap};

use crate::{
    Card, EdgeInput, LayerDirection, LayoutError, NodeInput, READABLE_LANE_PITCH, Scene,
    layout::CARD_WIDTH,
    presentation::{MAX_CARD_WIDTH, same_rank_components},
};
use crate::{
    order::{self, MAX_OPTIMIZED_EDGES},
    scope_requires_groups,
};

const CARD_HEIGHT: f64 = 49.0;
const CARD_GAP: f64 = 24.0;
const TRANSIT_GAP: f64 = 32.0;
const MARGIN: f64 = 16.0;
const ARRIVAL_STEM: f64 = 24.0;
const ARRIVAL_PORT_OFFSET: f64 = 5.0 * READABLE_LANE_PITCH;

impl Scene {
    /// Lays out dependency ranks from top to bottom. Forward directions share
    /// the aisles and the transit lane between the two banks of cards.
    ///
    /// # Errors
    ///
    /// Rejects repeated IDs, overlapping slots and edges with missing endpoints.
    pub fn layout_top_down(
        nodes: Vec<NodeInput>,
        edges: Vec<EdgeInput>,
        widths: &BTreeMap<u32, f64>,
    ) -> Result<Self, LayoutError> {
        Ok(Self::fixed(nodes, edges)?.place_ranked_flow(widths, LayerDirection::Down))
    }

    // Geometry stays in [cross, flow] until the caller projects the scene.
    pub(crate) fn place_ranked_flow(
        mut self,
        widths: &BTreeMap<u32, f64>,
        direction: LayerDirection,
    ) -> Self {
        for card in &mut self.cards {
            let width = widths
                .get(&card.node.id)
                .copied()
                .filter(|width| width.is_finite())
                .unwrap_or(CARD_WIDTH)
                .clamp(CARD_WIDTH, MAX_CARD_WIDTH);
            card.size = match direction {
                LayerDirection::Down => [width, CARD_HEIGHT],
                LayerDirection::Right => [CARD_HEIGHT, width],
            };
        }
        let rows = dependency_rows(&self);
        let gap = if rows.len() <= 5 { 92.0 } else { 64.0 };
        let default_banks: Vec<_> = rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let (left, right) = row.split_at(left_bank_count(row.len(), i % 2 == 1));
                [left.to_vec(), right.to_vec()]
            })
            .collect();
        let grouped_banks = passage_banks(&self, &rows);
        route_rows(&mut self, &default_banks, gap, direction);
        if let Some(grouped_banks) = grouped_banks {
            let mut grouped = self.clone();
            route_rows(&mut grouped, &grouped_banks, gap, direction);
            if order::score(&grouped).crossings < order::score(&self).crossings {
                return grouped;
            }
        }
        self
    }
}

fn route_rows(scene: &mut Scene, rows: &[[Vec<usize>; 2]], gap: f64, direction: LayerDirection) {
    let mut band = vec![0; scene.cards.len()];
    for (level, banks) in rows.iter().enumerate() {
        for &index in banks.iter().flatten() {
            band[index] = level;
        }
    }
    let mut incoming = BTreeMap::<u32, Vec<u32>>::new();
    for connection in &scene.connections {
        let source = scene.indices[&connection.edge.source];
        let target = scene.indices[&connection.edge.target];
        if band[source] < band[target] {
            incoming
                .entry(connection.edge.target)
                .or_default()
                .push(connection.edge.id);
        }
    }

    if direction == LayerDirection::Right {
        for (&target, arrivals) in &incoming {
            if arrivals.len() > 1 {
                // The outer ports and the snapped center must fit the card face.
                scene.cards[scene.indices[&target]].size[0] =
                    2.0 * (ARRIVAL_PORT_OFFSET + READABLE_LANE_PITCH);
            }
        }
    }
    let (divider, far_faces) = place_rows(&mut scene.cards, rows, gap, direction);
    for connection in &mut scene.connections {
        let from = scene.indices[&connection.edge.source];
        let to = scene.indices[&connection.edge.target];
        let source = &scene.cards[from];
        let target = &scene.cards[to];
        let port = [
            lane(source.origin[0] + source.size[0] / 2.0),
            source.origin[1] + source.size[1],
        ];
        let cyclic = band[from] >= band[to];
        let target_x = lane(target.origin[0] + target.size[0] / 2.0);
        let offset = match incoming.get(&target.node.id).map(Vec::as_slice) {
            _ if cyclic => READABLE_LANE_PITCH,
            Some([first, .., _]) if *first == connection.edge.id => -ARRIVAL_PORT_OFFSET,
            Some([_, .., last]) if *last == connection.edge.id => ARRIVAL_PORT_OFFSET,
            _ => 0.0,
        };
        let end = [
            target_x + offset,
            target.origin[1] + if cyclic { target.size[1] } else { 0.0 },
        ];
        let departure = far_faces[band[from]] + gap / 2.0;
        let arrival = if cyclic {
            far_faces[band[to]] + gap / 2.0
        } else {
            end[1] - gap / 2.0
        };
        let mut points = vec![port, [port[0], departure]];
        if (arrival - departure).abs() > 1e-6 {
            points.extend([[divider, departure], [divider, arrival]]);
        }
        let terminal = if !cyclic && offset != 0.0 {
            let fork = end[1] - ARRIVAL_STEM;
            points.extend([[target_x, arrival], [target_x, fork]]);
            fork
        } else {
            arrival
        };
        points.extend([[end[0], terminal], end]);
        points.dedup();
        connection.label_at = [end[0], f64::midpoint(terminal, end[1])];
        connection.points = points;
    }
}

const MAX_EXACT_COMPONENT: usize = 12;
const COMPONENT_TIERS: usize = 4;

fn dependency_rows(scene: &Scene) -> Vec<Vec<usize>> {
    let (outgoing, components) = same_rank_components(scene);
    let mut tiers = vec![0; scene.cards.len()];
    for component in components
        .into_iter()
        .filter(|group| group.len() > COMPONENT_TIERS)
    {
        let mut order = component.clone();
        if order.len() <= MAX_EXACT_COMPONENT {
            order = minimum_feedback_order(&component, &outgoing);
        } else {
            let mask = component
                .iter()
                .fold(0_u32, |mask, &node| mask | (1 << node));
            order.sort_by_key(|&node| {
                let forward = (outgoing[node] & mask).count_ones();
                let back = component
                    .iter()
                    .filter(|&&other| outgoing[other] & (1 << node) != 0)
                    .count();
                Reverse(i64::from(forward) - i64::try_from(back).unwrap_or(0))
            });
        }
        for (tier, band) in best_bands(&order, &outgoing).into_iter().enumerate() {
            for &node in band {
                tiers[node] = tier;
            }
        }
    }
    let mut rows = BTreeMap::<_, Vec<_>>::new();
    for (index, card) in scene.cards.iter().enumerate() {
        rows.entry((card.node.rank, tiers[index]))
            .or_default()
            .push(index);
    }
    rows.into_values().collect()
}

fn minimum_feedback_order(component: &[usize], outgoing: &[u32]) -> Vec<usize> {
    let predecessors: Vec<usize> = component
        .iter()
        .map(|&node| {
            component.iter().enumerate().fold(0, |mask, (i, &other)| {
                mask | (usize::from(outgoing[other] & (1 << node) != 0) << i)
            })
        })
        .collect();
    // For each subset, keep the order with the most forward directions.
    // Appending a node contributes only incoming directions from that subset.
    let full = (1 << component.len()) - 1;
    let mut best = vec![(0, 0); full + 1];
    for mask in 1..=full {
        best[mask] = predecessors
            .iter()
            .enumerate()
            .filter(|(node, _)| mask & (1 << node) != 0)
            .map(|(node, incoming)| {
                let before = mask ^ (1 << node);
                (best[before].0 + (before & incoming).count_ones(), node)
            })
            .max()
            .unwrap_or_default();
    }
    let mut mask = full;
    let mut order = Vec::with_capacity(component.len());
    while mask != 0 {
        let node = best[mask].1;
        order.push(component[node]);
        mask ^= 1 << node;
    }
    order.reverse();
    order
}

fn best_bands<'a>(order: &'a [usize], outgoing: &[u32]) -> Vec<&'a [usize]> {
    // Try all four-row cuts in the component order. Directions within a row
    // stay loopbacks, so prefer cuts that put more directions between rows.
    let mut prefix = vec![0_u32; order.len() + 1];
    for (i, &node) in order.iter().enumerate() {
        prefix[i + 1] = prefix[i] | (1 << node);
    }
    let between = |start: usize, end: usize| {
        let targets = prefix[end] ^ prefix[start];
        order[..start]
            .iter()
            .map(|&node| (outgoing[node] & targets).count_ones())
            .sum::<u32>()
    };
    let mut best = None;
    for a in 1..order.len() - 2 {
        for b in a + 1..order.len() - 1 {
            for c in b + 1..order.len() {
                let score = between(a, b) + between(b, c) + between(c, order.len());
                let sizes = [a, b - a, c - b, order.len() - c];
                let candidate = (
                    score,
                    Reverse(sizes.iter().map(|size| size * size).sum::<usize>()),
                );
                if best.is_none_or(|(best, _)| candidate > best) {
                    best = Some((candidate, [a, b, c]));
                }
            }
        }
    }
    let (_, [a, b, c]) = best.expect("a component has more than four nodes");
    vec![&order[..a], &order[a..b], &order[b..c], &order[c..]]
}

fn passage_banks(scene: &Scene, rows: &[Vec<usize>]) -> Option<Vec<[Vec<usize>; 2]>> {
    if scope_requires_groups(scene.cards.len()) || scene.connections.len() > MAX_OPTIMIZED_EDGES {
        return None;
    }
    let mut levels = vec![0; scene.cards.len()];
    for (level, row) in rows.iter().enumerate() {
        for &node in row {
            levels[node] = level;
        }
    }
    let mut through = vec![false; rows.len()];
    let mut local = Vec::new();
    for path in &scene.connections {
        let a = scene.indices[&path.edge.source];
        let b = scene.indices[&path.edge.target];
        let start = levels[a];
        let mut end = levels[b];
        if end > start {
            end -= 1;
        }
        if start == end {
            local.push((a, b, start));
        } else {
            through[start.min(end) + 1..start.max(end)].fill(true);
        }
    }
    if !through.contains(&true) {
        return None;
    }
    // A route across the divider interleaves with every direction passing
    // through that aisle. Keep those endpoints on the same side where possible.
    let mut component: Vec<_> = (0..scene.cards.len()).collect();
    for (a, b, level) in local {
        if !through[level] {
            continue;
        }
        let source = component[a];
        let target = component[b];
        for group in &mut component {
            if *group == target {
                *group = source;
            }
        }
    }
    let mut grouped = BTreeMap::<usize, Vec<usize>>::new();
    for (node, group) in component.into_iter().enumerate() {
        grouped.entry(group).or_default().push(node);
    }
    if grouped.len() < 2 {
        return None;
    }
    let mut groups: Vec<_> = grouped.into_values().collect();
    groups.sort_by_key(|group| Reverse(group.len()));
    let mut bank = vec![0; scene.cards.len()];
    let mut totals = [0, 0];
    for group in groups {
        let side = usize::from(totals[0] > totals[1]);
        totals[side] += group.len();
        for node in group {
            bank[node] = side;
        }
    }
    Some(
        rows.iter()
            .map(|row| {
                let mut sides = [Vec::new(), Vec::new()];
                for &node in row {
                    sides[bank[node]].push(node);
                }
                sides
            })
            .collect(),
    )
}

fn place_rows(
    cards: &mut [Card],
    rows: &[[Vec<usize>; 2]],
    gap: f64,
    direction: LayerDirection,
) -> (f64, Vec<f64>) {
    let mut width = [0.0_f64; 2];
    for [left, right] in rows {
        width[0] = width[0].max(bank_width(left, cards));
        width[1] = width[1].max(bank_width(right, cards));
    }
    let floor = if direction == LayerDirection::Down {
        (f64::from(u32::try_from(rows.len().min(20)).unwrap_or(20)) * (CARD_HEIGHT + gap) * 1.55)
            .min(2_200.0)
    } else {
        0.0
    };
    let bonus = (floor - (width[0] + width[1] + TRANSIT_GAP)).max(0.0) / 2.0;
    let right_start = MARGIN + width[0] + bonus + TRANSIT_GAP;
    let mut y = MARGIN;
    let mut far_faces = Vec::with_capacity(rows.len());
    for [left, right] in rows {
        place_bank(left, cards, MARGIN, width[0] + bonus, y);
        place_bank(right, cards, right_start, width[1] + bonus, y);
        let extent = match direction {
            LayerDirection::Down => CARD_HEIGHT,
            LayerDirection::Right => left
                .iter()
                .chain(right)
                .map(|&index| cards[index].size[1])
                .fold(0.0, f64::max),
        };
        far_faces.push(y + extent);
        y += extent + gap;
    }
    (lane(right_start - TRANSIT_GAP / 2.0), far_faces)
}

fn left_bank_count(cards: usize, alternate: bool) -> usize {
    if cards == 1 && alternate {
        0
    } else {
        cards.div_ceil(2)
    }
}

fn lane(x: f64) -> f64 {
    (x / READABLE_LANE_PITCH).round() * READABLE_LANE_PITCH
}

fn bank_width(row: &[usize], cards: &[Card]) -> f64 {
    row.iter().map(|&index| cards[index].size[0]).sum::<f64>()
        + CARD_GAP * f64::from(u32::try_from(row.len().saturating_sub(1)).unwrap_or(u32::MAX))
}

fn place_bank(row: &[usize], cards: &mut [Card], start: f64, width: f64, y: f64) {
    let extra = (width - bank_width(row, cards)).max(0.0);
    let mut x = start + if row.len() == 1 { extra / 2.0 } else { 0.0 };
    let gap = CARD_GAP
        + extra / f64::from(u32::try_from(row.len().saturating_sub(1).max(1)).unwrap_or(u32::MAX));
    for &index in row {
        cards[index].origin = [x, y];
        x += cards[index].size[0] + gap;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LABEL_MINIMUM_ZOOM;

    fn layout(ranks: &[u32], pairs: &[(u32, u32)]) -> Scene {
        let nodes = (0_u32..)
            .zip(ranks)
            .map(|(id, &rank)| NodeInput {
                id,
                rank,
                ordinal: id,
                label: String::new(),
            })
            .collect();
        let edges = (0_u32..)
            .zip(pairs)
            .map(|(id, &(source, target))| EdgeInput {
                id,
                source,
                target,
                label: String::new(),
            })
            .collect();
        Scene::layout_top_down(nodes, edges, &BTreeMap::new()).unwrap()
    }

    #[test]
    fn feedback_order_keeps_four_directions_of_a_permuted_five_cycle() {
        let cycle = [1 << 2, 1 << 3, 1 << 4, 1, 1 << 1];
        let order = minimum_feedback_order(&[0, 1, 2, 3, 4], &cycle);
        let forward: u32 = order
            .iter()
            .enumerate()
            .map(|(i, &node)| {
                let later = order[i + 1..].iter().fold(0, |mask, &v| mask | (1 << v));
                (cycle[node] & later).count_ones()
            })
            .sum();
        assert_eq!(forward, 4);
    }

    #[test]
    fn band_cuts_retain_the_most_forward_directions() {
        let ordered = [0, 1, 2, 3, 4, 5, 6, 7];
        let outgoing = [254, 252, 248, 240, 224, 192, 128, 0];
        let bands = best_bands(&ordered, &outgoing);
        assert_eq!(
            bands.iter().map(|band| band.len()).collect::<Vec<_>>(),
            [2; 4]
        );
    }

    #[test]
    fn grouped_banks_remove_a_crossing_with_a_through_direction() {
        // The short edge would cross the divider between opposite default
        // banks while the long edge travels vertically through the aisle.
        let scene = layout(&[0, 1, 2, 3, 4, 5], &[(0, 5), (1, 2)]);
        assert_eq!(order::score(&scene).crossings, 0);
    }

    #[test]
    fn horizontal_fallback_keeps_ports_inside_faces_and_returns_past_the_widest_card() {
        let nodes = (0..6)
            .map(|id| NodeInput {
                id,
                rank: u32::from(id >= 3),
                ordinal: id,
                label: String::new(),
            })
            .collect();
        let edges = [(0, 3), (1, 3), (2, 3), (3, 5)]
            .into_iter()
            .enumerate()
            .map(|(id, (source, target))| EdgeInput {
                id: u32::try_from(id).unwrap(),
                source,
                target,
                label: String::new(),
            })
            .collect();
        let scene = Scene::fixed(nodes, edges)
            .unwrap()
            .place_ranked_flow(&BTreeMap::from([(4, 320.0)]), LayerDirection::Right);
        let receiving = &scene.cards[3];
        let mut ports: Vec<_> = scene.connections[..3]
            .iter()
            .map(|connection| {
                let port = connection.points.last().unwrap();
                assert!((port[1] - receiving.origin[1]).abs() < f64::EPSILON);
                assert!(
                    port[0] > receiving.origin[0]
                        && port[0] < receiving.origin[0] + receiving.size[0]
                );
                port[0]
            })
            .collect();
        ports.sort_unstable_by(f64::total_cmp);
        for &[first, second] in ports.array_windows() {
            assert!((second - first) * LABEL_MINIMUM_ZOOM >= 4.0);
        }
        let wide = &scene.cards[4];
        let returned = &scene.connections[3];
        let target = &scene.cards[5];
        let [.., approach, arrival] = returned.points.as_slice() else {
            panic!("expected a return route");
        };
        assert!((arrival[1] - target.origin[1] - target.size[1]).abs() < f64::EPSILON);
        assert!(approach[1] > wide.origin[1] + wide.size[1]);
        for route in returned.points.array_windows::<2>() {
            let [a, b] = route;
            if (a[1] - b[1]).abs() < f64::EPSILON {
                assert!(a[1] > wide.origin[1] + wide.size[1]);
            }
        }
    }

    #[test]
    fn arrival_forks_keep_independent_stems_apart_at_the_label_floor() {
        let scene = layout(&[0, 0, 0, 1], &[(0, 3), (1, 3), (2, 3)]);
        let mut ports: Vec<_> = scene
            .connections()
            .iter()
            .map(|connection| connection.points.last().unwrap()[0])
            .collect();
        ports.sort_unstable_by(f64::total_cmp);
        for &[left, right] in ports.array_windows() {
            assert!((right - left) * LABEL_MINIMUM_ZOOM >= 4.0);
        }
    }
}
