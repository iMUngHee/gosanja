use std::collections::BTreeMap;

use crate::{
    Card, EdgeInput, LayoutError, NodeInput, READABLE_LANE_PITCH, Scene, layout::CARD_WIDTH,
    presentation::MAX_CARD_WIDTH,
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
        let mut scene = Self::fixed(nodes, edges)?;
        for card in &mut scene.cards {
            let width = widths
                .get(&card.node.id)
                .copied()
                .filter(|width| width.is_finite())
                .unwrap_or(CARD_WIDTH)
                .clamp(CARD_WIDTH, MAX_CARD_WIDTH);
            card.size = [width, CARD_HEIGHT];
        }
        let same_rank = |left: &Card, right: &Card| left.node.rank == right.node.rank;
        let row_count = scene.cards.chunk_by(same_rank).count();
        if row_count == 0 {
            return Ok(scene);
        }
        let gap = if row_count <= 5 { 92.0 } else { 64.0 };
        let row_step = CARD_HEIGHT + gap;
        let mut left_width: f64 = 0.0;
        let mut right_width: f64 = 0.0;
        for (row_number, row) in scene.cards.chunk_by(same_rank).enumerate() {
            let (left, right) = row.split_at(left_bank_count(row.len(), row_number % 2 == 1));
            left_width = left_width.max(bank_width(left));
            right_width = right_width.max(bank_width(right));
        }
        let natural_width = left_width + right_width + TRANSIT_GAP;
        let floor_width =
            (f64::from(u32::try_from(row_count.min(20)).unwrap_or(20)) * row_step * 1.55)
                .min(2_200.0);
        let bonus = (floor_width - natural_width).max(0.0) / 2.0;
        left_width += bonus;
        right_width += bonus;
        let divider = lane(MARGIN + left_width + TRANSIT_GAP / 2.0);
        let mut y = MARGIN;
        for (row_number, row) in scene.cards.chunk_by_mut(same_rank).enumerate() {
            let right_start = MARGIN + left_width + TRANSIT_GAP;
            let left_count = left_bank_count(row.len(), row_number % 2 == 1);
            let (left, right) = row.split_at_mut(left_count);
            place_bank(left, MARGIN, left_width, y);
            place_bank(right, right_start, right_width, y);
            y += row_step;
        }

        let mut incoming = BTreeMap::<u32, Vec<u32>>::new();
        for connection in &scene.connections {
            let source = &scene.cards[scene.indices[&connection.edge.source]];
            let target = &scene.cards[scene.indices[&connection.edge.target]];
            if source.node.rank < target.node.rank {
                incoming
                    .entry(target.node.id)
                    .or_default()
                    .push(connection.edge.id);
            }
        }

        for connection in &mut scene.connections {
            let source = &scene.cards[scene.indices[&connection.edge.source]];
            let target = &scene.cards[scene.indices[&connection.edge.target]];
            let port = [
                lane(source.origin[0] + source.size[0] / 2.0),
                source.origin[1] + CARD_HEIGHT,
            ];
            let cyclic = source.node.rank >= target.node.rank;
            let target_x = lane(target.origin[0] + target.size[0] / 2.0);
            let offset = match incoming.get(&target.node.id).map(Vec::as_slice) {
                _ if cyclic => READABLE_LANE_PITCH,
                Some([first, .., _]) if *first == connection.edge.id => -ARRIVAL_PORT_OFFSET,
                Some([_, .., last]) if *last == connection.edge.id => ARRIVAL_PORT_OFFSET,
                _ => 0.0,
            };
            let end = [
                target_x + offset,
                target.origin[1] + if cyclic { CARD_HEIGHT } else { 0.0 },
            ];
            let departure = port[1] + gap / 2.0;
            let arrival = end[1] + if cyclic { gap / 2.0 } else { -gap / 2.0 };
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
        Ok(scene)
    }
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

fn bank_width(cards: &[Card]) -> f64 {
    cards.iter().map(|card| card.size[0]).sum::<f64>()
        + CARD_GAP * f64::from(u32::try_from(cards.len().saturating_sub(1)).unwrap_or(u32::MAX))
}

fn place_bank(cards: &mut [Card], start: f64, width: f64, y: f64) {
    let extra = (width - bank_width(cards)).max(0.0);
    let mut x = start + if cards.len() == 1 { extra / 2.0 } else { 0.0 };
    let gap = CARD_GAP
        + extra
            / f64::from(u32::try_from(cards.len().saturating_sub(1).max(1)).unwrap_or(u32::MAX));
    for card in cards {
        card.origin = [x, y];
        x += card.size[0] + gap;
    }
}
