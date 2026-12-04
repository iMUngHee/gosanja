use std::{collections::BTreeMap, error::Error, fmt};

use crate::Point;

pub(crate) const CARD_WIDTH: f64 = 132.0;
pub(crate) const CARD_HEIGHT: f64 = 27.0;
const RANK_STEP: f64 = 176.0;
pub(crate) const ROW_STEP: f64 = 43.0;
const MARGIN: Point = [14.0, 16.0];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeInput {
    pub id: u32,
    pub rank: u32,
    pub ordinal: u32,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeInput {
    pub id: u32,
    pub source: u32,
    pub target: u32,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub node: NodeInput,
    pub origin: Point,
    pub size: Point,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Connection {
    pub edge: EdgeInput,
    pub points: Vec<Point>,
    pub label_at: Point,
}

#[derive(Debug, PartialEq, Eq)]
pub enum LayoutError {
    DuplicateNode(u32),
    DuplicateSlot { rank: u32, ordinal: u32 },
    DuplicateEdge(u32),
    MissingEndpoint { edge: u32, node: u32 },
}

impl fmt::Display for LayoutError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateNode(id) => write!(formatter, "duplicate node {id}"),
            Self::DuplicateSlot { rank, ordinal } => {
                write!(formatter, "duplicate node slot {rank}:{ordinal}")
            }
            Self::DuplicateEdge(id) => write!(formatter, "duplicate edge {id}"),
            Self::MissingEndpoint { edge, node } => {
                write!(formatter, "edge {edge} refers to missing node {node}")
            }
        }
    }
}

impl Error for LayoutError {}

#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub(crate) cards: Vec<Card>,
    pub(crate) connections: Vec<Connection>,
    pub(crate) indices: BTreeMap<u32, usize>,
    pub(crate) uses_fixed_order: bool,
}

impl Scene {
    /// Computes a deterministic scene from projection-local IDs and supplied ranks.
    /// A bounded search may reorder cards within the occupied slots of each rank.
    ///
    /// # Errors
    ///
    /// Rejects repeated IDs, overlapping node slots and edges with missing endpoints.
    pub fn layout(nodes: Vec<NodeInput>, edges: Vec<EdgeInput>) -> Result<Self, LayoutError> {
        let mut scene = crate::order::refine(Self::fixed(nodes, edges)?);
        crate::spacing::expand(&mut scene);
        Ok(scene)
    }

    /// Computes geometry in the supplied rank and ordinal order.
    ///
    /// # Errors
    ///
    /// Rejects repeated IDs, overlapping node slots and edges with missing endpoints.
    pub fn layout_fixed(nodes: Vec<NodeInput>, edges: Vec<EdgeInput>) -> Result<Self, LayoutError> {
        let mut scene = Self::fixed(nodes, edges)?;
        crate::spacing::expand(&mut scene);
        Ok(scene)
    }

    pub(crate) fn fixed(
        mut nodes: Vec<NodeInput>,
        mut edges: Vec<EdgeInput>,
    ) -> Result<Self, LayoutError> {
        nodes.sort_unstable_by_key(|node| (node.rank, node.ordinal, node.id));
        edges.sort_unstable_by_key(|edge| edge.id);

        for pair in nodes.windows(2) {
            if pair[0].rank == pair[1].rank && pair[0].ordinal == pair[1].ordinal {
                return Err(LayoutError::DuplicateSlot {
                    rank: pair[0].rank,
                    ordinal: pair[0].ordinal,
                });
            }
        }
        let mut indices = BTreeMap::new();
        let mut cards = Vec::with_capacity(nodes.len());
        for node in nodes {
            if indices.insert(node.id, cards.len()).is_some() {
                return Err(LayoutError::DuplicateNode(node.id));
            }
            let origin = [
                column_x(node.rank),
                MARGIN[1] + f64::from(node.ordinal) * ROW_STEP,
            ];
            cards.push(Card {
                node,
                origin,
                size: [CARD_WIDTH, CARD_HEIGHT],
            });
        }

        for [first, second] in edges.array_windows() {
            if first.id == second.id {
                return Err(LayoutError::DuplicateEdge(first.id));
            }
        }
        let mut lane_counts = BTreeMap::new();
        let mut aisle_counts = BTreeMap::new();
        let mut endpoints = Vec::with_capacity(edges.len());
        for edge in edges {
            let endpoint = |node| {
                indices
                    .get(&node)
                    .map(|&index| &cards[index])
                    .ok_or(LayoutError::MissingEndpoint {
                        edge: edge.id,
                        node,
                    })
            };
            let (source, target) = (endpoint(edge.source)?, endpoint(edge.target)?);
            let [depart, arrive] = corridors(source.node.rank, target.node.rank);
            *lane_counts.entry(depart).or_insert(0u32) += 1;
            if depart != arrive {
                *lane_counts.entry(arrive).or_insert(0u32) += 1;
                *aisle_counts.entry(source.node.ordinal).or_insert(0u32) += 1;
            }
            endpoints.push((edge, source, target));
        }
        // Keep shorter spans nearer the cards so nested spans cross fewer ports.
        endpoints.sort_unstable_by_key(|(edge, source, target)| {
            (source.node.ordinal.abs_diff(target.node.ordinal), edge.id)
        });
        let mut used_lanes = BTreeMap::new();
        let mut used_aisles = BTreeMap::new();
        let mut lane = |corridor| {
            let used = used_lanes.entry(corridor).or_insert(0u32);
            *used += 1;
            f64::from(*used) / (f64::from(lane_counts[&corridor]) + 1.0)
        };
        let mut connections = Vec::with_capacity(endpoints.len());
        for (edge, source, target) in endpoints {
            let [depart, arrive] = corridors(source.node.rank, target.node.rank);
            let departing_lane = lane(depart);
            let arriving_lane = if arrive == depart {
                departing_lane
            } else {
                lane(arrive)
            };
            let aisle = (depart != arrive).then(|| {
                let row = source.node.ordinal;
                let used = used_aisles.entry(row).or_insert(0u32);
                *used += 1;
                let spacing =
                    (ROW_STEP - CARD_HEIGHT - 8.0) / (f64::from(aisle_counts[&row]) + 1.0);
                source.origin[1] - 4.0 - f64::from(*used) * spacing
            });
            let points = route(source, target, departing_lane, arriving_lane, aisle);
            let label_at = label_position(&points);
            connections.push(Connection {
                edge,
                points,
                label_at,
            });
        }
        connections.sort_unstable_by_key(|connection| connection.edge.id);

        Ok(Self {
            cards,
            connections,
            indices,
            uses_fixed_order: true,
        })
    }

    #[must_use]
    pub fn cards(&self) -> &[Card] {
        &self.cards
    }

    #[must_use]
    pub fn connections(&self) -> &[Connection] {
        &self.connections
    }

    /// The supplied order was used, including when refinement exceeded its budget.
    #[must_use]
    pub const fn uses_fixed_order(&self) -> bool {
        self.uses_fixed_order
    }

    pub(crate) fn card(&self, id: u32) -> Option<&Card> {
        self.indices.get(&id).map(|&index| &self.cards[index])
    }

    pub(crate) fn contains_edge(&self, id: u32) -> bool {
        self.connections
            .binary_search_by_key(&id, |connection| connection.edge.id)
            .is_ok()
    }
}

fn corridors(from: u32, to: u32) -> [u32; 2] {
    match from.cmp(&to) {
        std::cmp::Ordering::Less => [from, to - 1],
        std::cmp::Ordering::Greater => [from - 1, to],
        std::cmp::Ordering::Equal => [from, from],
    }
}

pub(crate) fn column_x(rank: u32) -> f64 {
    MARGIN[0] + f64::from(rank) * RANK_STEP
}

pub(crate) fn channel(rank: u32, lane: f64) -> f64 {
    column_x(rank) + CARD_WIDTH + 6.0 + lane * (RANK_STEP - CARD_WIDTH - 12.0)
}

fn route(
    source: &Card,
    target: &Card,
    departing_lane: f64,
    arriving_lane: f64,
    aisle: Option<f64>,
) -> Vec<Point> {
    let [x, y] = source.origin;
    let [target_x, target_y] = target.origin;
    let [depart, arrive] = corridors(source.node.rank, target.node.rank);
    let depart_x = channel(depart, departing_lane);
    let port = |lane| 7.0 + lane * (CARD_HEIGHT - 12.0);

    if source.node.id == target.node.id {
        let right = x + CARD_WIDTH;
        let upper = y + 2.0 + departing_lane * 4.0;
        let lower = y + port(departing_lane);
        return vec![
            [right, lower],
            [depart_x, lower],
            [depart_x, upper],
            [right, upper],
        ];
    }
    if source.node.rank == target.node.rank {
        let right = x + CARD_WIDTH;
        let from_y = y + port(departing_lane);
        let to_y = target_y + port(arriving_lane);
        return vec![
            [right, from_y],
            [depart_x, from_y],
            [depart_x, to_y],
            [right, to_y],
        ];
    }

    let (exit, enter) = if source.node.rank < target.node.rank {
        (x + CARD_WIDTH, target_x)
    } else {
        (x, target_x + CARD_WIDTH)
    };
    let from = [exit, y + port(departing_lane)];
    let to = [enter, target_y + port(arriving_lane)];
    let Some(aisle) = aisle else {
        return vec![from, [depart_x, from[1]], [depart_x, to[1]], to];
    };

    // Long connections cross intermediate columns between card rows.
    let arrive_x = channel(arrive, arriving_lane);
    vec![
        from,
        [depart_x, from[1]],
        [depart_x, aisle],
        [arrive_x, aisle],
        [arrive_x, to[1]],
        to,
    ]
}

fn length(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).abs() + (a[1] - b[1]).abs()
}

pub(crate) fn label_position(points: &[Point]) -> Point {
    let [start, end] = points
        .windows(2)
        .map(|pair| [pair[0], pair[1]])
        .max_by(|[a, b], [c, d]| length(*a, *b).total_cmp(&length(*c, *d)))
        .expect("each connection has two endpoints");
    [
        f64::midpoint(start[0], end[0]),
        f64::midpoint(start[1], end[1]),
    ]
}
