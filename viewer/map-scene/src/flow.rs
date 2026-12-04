use std::collections::{BTreeMap, BinaryHeap};

use crate::{
    Branch, EdgeInput, LayoutError, NodeInput, Point, Scene, layout::label_position,
    presentation::MAX_CARD_WIDTH,
};

const CARD_HEIGHT: f64 = 49.0;

struct Axis {
    spans: Vec<(f64, f64, f64, f64)>,
}

impl Axis {
    fn new(spans: impl IntoIterator<Item = (f64, f64, f64)>) -> Self {
        let mut adjustment = 0.0;
        let spans = spans
            .into_iter()
            .map(|(start, end, scale)| {
                let before = adjustment;
                adjustment += (end - start) * (scale - 1.0);
                (start, end, scale, before)
            })
            .collect();
        Self { spans }
    }

    fn at(&self, value: f64) -> f64 {
        let previous = self.spans.partition_point(|span| span.0 < value);
        let Some(index) = previous.checked_sub(1) else {
            return value;
        };
        let (start, end, scale, before) = self.spans[index];
        value + before + (value.min(end) - start) * (scale - 1.0)
    }
}

impl Scene {
    /// Lays out forward dependencies from top to bottom with a fixed card height.
    /// The two axes remain monotone so the refined routes retain their crossings.
    ///
    /// # Errors
    ///
    /// Rejects repeated IDs, overlapping slots and edges with missing endpoints.
    pub fn layout_top_down(
        nodes: Vec<NodeInput>,
        edges: Vec<EdgeInput>,
        widths: &BTreeMap<u32, f64>,
        ring_arcs: bool,
        bundled: bool,
    ) -> Result<(Self, Vec<Branch>), LayoutError> {
        let mut scene = Self::readable(nodes, edges, &BTreeMap::new(), ring_arcs, false)?;
        let branches = if bundled {
            scene.bundle_readable_sources()
        } else {
            Vec::new()
        };
        let ranked = Axis::new(
            scene
                .cards
                .chunk_by(|a, b| a.origin[0].total_cmp(&b.origin[0]).is_eq())
                .map(|cards| {
                    let card = &cards[0];
                    let start = card.origin[0];
                    let width = card.size[0];
                    (start, start + width, CARD_HEIGHT / width)
                }),
        );
        let mut widths: Vec<_> = scene
            .cards
            .iter()
            .filter_map(|card| {
                let width = widths
                    .get(&card.node.id)
                    .copied()
                    .filter(|width| width.is_finite())?
                    .min(MAX_CARD_WIDTH);
                let start = card.origin[1];
                let placed = card.size[1];
                (width > placed).then_some((start, start + placed, width / placed))
            })
            .collect();
        widths.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut cuts: Vec<_> = widths
            .iter()
            .flat_map(|&(start, end, _)| [start, end])
            .collect();
        cuts.sort_unstable_by(f64::total_cmp);
        cuts.dedup();
        let mut pending = widths.iter().enumerate().peekable();
        let mut active = BinaryHeap::new();
        // The largest active width request sets the scale of each shared stripe.
        let across = Axis::new(cuts.array_windows().filter_map(|[start, end]| {
            while let Some((index, range)) = pending.next_if(|(_, range)| range.0 <= *start) {
                active.push((range.2.to_bits(), index));
            }
            while active
                .peek()
                .is_some_and(|&(_, index)| widths[index].1 <= *start)
            {
                active.pop();
            }
            let (scale, _) = active.peek()?;
            Some((*start, *end, f64::from_bits(*scale)))
        }));
        let orient = |[x, y]: Point| [across.at(y), ranked.at(x)];
        for card in &mut scene.cards {
            let [x, y] = card.origin;
            let [width, height] = card.size;
            card.origin = orient([x, y]);
            let end = orient([x + width, y + height]);
            card.size = [end[0] - card.origin[0], end[1] - card.origin[1]];
        }
        for connection in &mut scene.connections {
            for point in &mut connection.points {
                *point = orient(*point);
            }
        }
        scene.extend_downward_trunks(&branches);
        for connection in &mut scene.connections {
            let branch = branches
                .binary_search_by_key(&connection.edge.id, |branch| branch.edge)
                .ok()
                .map(|index| &branches[index]);
            let points = match branch {
                Some(branch) if branch.at_target => {
                    &connection.points[..connection.points.len() - 2]
                }
                Some(_) => &connection.points[2..],
                None => &connection.points,
            };
            connection.label_at = label_position(points);
        }
        Ok((scene, branches))
    }
}
