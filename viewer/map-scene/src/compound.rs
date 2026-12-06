//! Layout for explicit nested items and stable, directed dependency IDs.

mod historical;
mod placement;
mod routing;
mod strokes;
mod view;

pub use routing::{BorderPort, RoutedDirection};
pub use strokes::{Arrival, LabelAnchor, Stroke};
pub use view::{CompoundView, DirectionEmphasis, Focus, ItemEmphasis, Overview, SceneHit};

use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fmt,
};

use crate::{LayerDirection, Point};

const ITEM_LIMIT: usize = 4_096;
const DIRECTION_LIMIT: usize = 32_768;
const DEPTH_LIMIT: usize = 32;
const COORDINATE_LIMIT: f64 = 1_000_000.0;
const CARD_WIDTH: f64 = 156.0;
const CARD_HEIGHT: f64 = 54.0;
const HEADER: f64 = 24.0;
const CLEARANCE: f64 = 20.0;

/// A closed, axis-aligned rectangle in world coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "transport", derive(serde::Serialize, serde::Deserialize))]
pub struct Rect {
    pub min: Point,
    pub max: Point,
}

impl Rect {
    #[must_use]
    pub fn at(origin: Point, size: Point) -> Self {
        Self {
            min: origin,
            max: add(origin, size),
        }
    }

    #[must_use]
    pub fn size(self) -> Point {
        sub(self.max, self.min)
    }

    #[must_use]
    pub fn contains(self, [x, y]: Point) -> bool {
        (self.min[0]..=self.max[0]).contains(&x) && (self.min[1]..=self.max[1]).contains(&y)
    }

    fn interior(self, [x, y]: Point) -> bool {
        self.min[0] < x && x < self.max[0] && self.min[1] < y && y < self.max[1]
    }

    fn shifted(self, delta: Point) -> Self {
        Self {
            min: add(self.min, delta),
            max: add(self.max, delta),
        }
    }

    fn include(self, other: Self) -> Self {
        Self {
            min: [self.min[0].min(other.min[0]), self.min[1].min(other.min[1])],
            max: [self.max[0].max(other.max[0]), self.max[1].max(other.max[1])],
        }
    }
}

/// The caller owns the identity, ancestry and display metadata of each visible item.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "transport", derive(serde::Serialize, serde::Deserialize))]
pub struct CompoundItem {
    pub id: u32,
    pub parent: Option<u32>,
    pub container: bool,
    pub rank: u32,
    pub ordinal: u32,
    pub label: String,
    pub kind: String,
    pub language: String,
    /// A measured upright width. The layout reserves at least a two-row card.
    pub width: Option<f64>,
    pub files: u32,
    pub definitions: u32,
}

/// An original dependency. Style groups with different values keep separate strokes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "transport", derive(serde::Serialize, serde::Deserialize))]
pub struct CompoundDirection {
    pub id: u32,
    pub from: u32,
    pub to: u32,
    pub count: u32,
    pub style_group: u32,
}

/// A fixed world origin for an item or container.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pin {
    pub id: u32,
    pub origin: Point,
}

/// All geometry inputs for one scope. Empty pins restore the computed layout.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompoundInput {
    pub items: Vec<CompoundItem>,
    pub directions: Vec<CompoundDirection>,
    pub pins: Vec<Pin>,
    pub flow: LayerDirection,
}

/// Removed items and directions overlaid after current geometry is fixed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HistoricalInput {
    pub items: Vec<CompoundItem>,
    pub directions: Vec<CompoundDirection>,
    pub labels: BTreeMap<u32, LabelSize>,
}

/// An outlined area holding removed items which could not fit inside their group.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "transport", derive(serde::Serialize, serde::Deserialize))]
pub struct HistoricalArea {
    pub group: u32,
    pub items: Vec<u32>,
    pub bounds: Rect,
}

/// Optional presentation constraints for compound layout.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompoundOptions {
    /// Put each root item in its own row in rank, ordinal and ID order.
    pub ordered_root: bool,
    /// Overrides by direction ID. Other directions use the numeric count size.
    pub labels: BTreeMap<u32, LabelSize>,
    /// Place labels on their route, preferring unshared sections.
    pub inline_labels: bool,
}

/// A direction's label extent in world units, or its deliberate omission.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "transport", derive(serde::Serialize, serde::Deserialize))]
pub enum LabelSize {
    Measured(Point),
    Omit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompoundError {
    InvalidGraph(u32),
    InvalidPin(u32),
    PinConflict { first: u32, second: u32 },
    Capacity(&'static str),
    Unroutable { edge: u32 },
    HistoricalPlacement { item: u32 },
}

impl fmt::Display for CompoundError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::InvalidGraph(id) => write!(f, "invalid map graph record {id}"),
            Self::InvalidPin(id) => write!(f, "invalid pin for item {id}"),
            Self::PinConflict { first, second } => {
                write!(
                    f,
                    "the fixed positions of items {first} and {second} conflict"
                )
            }
            Self::Capacity(resource) => write!(f, "compound map exceeds its {resource} limit"),
            Self::Unroutable { edge } => write!(f, "no clearance path for direction {edge}"),
            Self::HistoricalPlacement { item } => write!(
                f,
                "no room for historical item {item} without moving current geometry"
            ),
        }
    }
}

impl Error for CompoundError {}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "transport", derive(serde::Serialize, serde::Deserialize))]
pub struct PlacedItem {
    pub item: CompoundItem,
    pub bounds: Rect,
    pub depth: usize,
    pub pinned: bool,
    pub rank: usize,
    pub ordinal: usize,
}

impl PlacedItem {
    /// Only the header of an expanded group covers its contents for picking.
    #[must_use]
    pub fn hit_box(&self) -> Rect {
        if self.item.container {
            Rect::at(self.bounds.min, [self.bounds.size()[0], HEADER])
        } else {
            self.bounds
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "transport", derive(serde::Serialize, serde::Deserialize))]
struct HistoricalLabels {
    directions: BTreeSet<u32>,
    current_obstacles: Vec<Rect>,
    current_strokes: usize,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "transport", derive(serde::Serialize, serde::Deserialize))]
pub struct CompoundScene {
    items: Vec<PlacedItem>,
    directions: Vec<CompoundDirection>,
    routes: Vec<RoutedDirection>,
    strokes: Vec<Stroke>,
    arrivals: Vec<Arrival>,
    labels: BTreeMap<u32, LabelSize>,
    inline_labels: bool,
    historical_areas: Vec<HistoricalArea>,
    historical_labels: Option<HistoricalLabels>,
    flow: LayerDirection,
    bounds: Rect,
}

impl CompoundScene {
    /// Computes a complete scene from admitted graph records and explicit pins.
    ///
    /// # Errors
    ///
    /// Rejects an invalid graph, out-of-range pins or conflicting fixed positions.
    pub fn layout(input: CompoundInput) -> Result<Self, CompoundError> {
        Self::layout_with(input, CompoundOptions::default())
    }

    /// Computes a scene with optional root ordering and label extents.
    ///
    /// # Errors
    ///
    /// Also rejects label overrides for unknown directions and malformed extents.
    pub fn layout_with(
        input: CompoundInput,
        options: CompoundOptions,
    ) -> Result<Self, CompoundError> {
        let graph = Graph::new(input)?;
        for (&id, &label) in &options.labels {
            if graph
                .directions
                .binary_search_by_key(&id, |edge| edge.id)
                .is_err()
                || matches!(label, LabelSize::Measured(size) if !size.into_iter().all(|v| v > 0.0 && v <= 65_536.0))
            {
                return Err(CompoundError::InvalidGraph(id));
            }
        }
        let axis = usize::from(graph.flow == LayerDirection::Down);
        let label_extents = graph
            .directions
            .iter()
            .filter(|_| axis == 0 || (options.inline_labels && graph.directions.len() <= 12))
            .filter_map(|edge| {
                strokes::label_size(edge, &options.labels).map(|size| (edge.id, size[axis] + 4.0))
            })
            .collect();
        let mut spacing = 0.0;
        let mut expansions = [8.0, 16.0, 32.0, 64.0].into_iter();
        let (rects, slots, bounds, mut routes) = loop {
            let (rects, slots) =
                placement::place(&graph, spacing, options.ordered_root, &label_extents)?;
            let bounds = rects
                .iter()
                .copied()
                .reduce(Rect::include)
                .unwrap_or_else(|| Rect::at([0.0; 2], [0.0; 2]));
            match routing::route(&graph, &rects, &slots, bounds) {
                Ok(routes) => break (rects, slots, bounds, routes),
                Err(error @ CompoundError::Unroutable { .. }) => {
                    spacing = expansions.next().ok_or(error)?;
                }
                Err(error) => return Err(error),
            }
        };
        let obstacles = label_obstacles(
            graph
                .items
                .iter()
                .zip(&rects)
                .map(|(item, rect)| (item.container, *rect)),
        );
        let (strokes, arrivals) = strokes::build(&mut routes);
        if routes.len() <= 128 {
            let small_scope = routes.len() <= 12;
            strokes::place_labels(
                &mut routes,
                &strokes,
                &obstacles,
                &options.labels,
                small_scope,
                options.inline_labels,
            );
        }
        let bounds = if routes.len() <= 12 {
            routes
                .iter()
                .filter_map(|route| route.label)
                .fold(bounds, |bounds, label| bounds.include(label.bounds))
        } else {
            bounds
        };
        let bounds = routes
            .iter()
            .flat_map(|route| route.points.iter())
            .fold(bounds, |rect, &point| {
                rect.include(Rect::at(point, [0.0; 2]))
            });
        let items = graph
            .items
            .into_iter()
            .enumerate()
            .map(|(i, item)| {
                let [rank, ordinal] = slots[i];
                PlacedItem {
                    item,
                    bounds: rects[i],
                    depth: graph.depths[i],
                    pinned: graph.pins[i].is_some(),
                    rank,
                    ordinal,
                }
            })
            .collect();
        Ok(Self {
            items,
            directions: graph.directions,
            routes,
            strokes,
            arrivals,
            labels: options.labels,
            inline_labels: options.inline_labels,
            historical_areas: Vec::new(),
            historical_labels: None,
            flow: graph.flow,
            bounds,
        })
    }

    /// Lays out current records first, then adds the removed records at fixed current coordinates.
    ///
    /// # Errors
    ///
    /// Also rejects invalid historical records or an overlay that would cover current geometry.
    pub fn layout_with_history(
        input: CompoundInput,
        options: CompoundOptions,
        historical: HistoricalInput,
    ) -> Result<Self, CompoundError> {
        historical::include(Self::layout_with(input, options)?, historical)
    }

    /// Areas attached to groups without changing their current geometry.
    #[must_use]
    pub fn historical_areas(&self) -> &[HistoricalArea] {
        &self.historical_areas
    }

    fn displays_label(&self, id: u32) -> bool {
        self.labels.get(&id) != Some(&LabelSize::Omit)
    }

    /// Places counts only for the requested directions on the existing geometry.
    #[must_use]
    pub fn requested_labels(&self, ids: &[u32]) -> Vec<(u32, LabelAnchor)> {
        self.requested_labels_with_sizes(ids, &BTreeMap::new())
    }

    /// Places alternate counts without editing any card or route.
    #[must_use]
    pub fn requested_labels_with_sizes(
        &self,
        ids: &[u32],
        sizes: &BTreeMap<u32, LabelSize>,
    ) -> Vec<(u32, LabelAnchor)> {
        let wanted: BTreeSet<_> = ids.iter().copied().collect();
        let mut current = Vec::new();
        let mut historical = Vec::new();
        for route in &self.routes {
            let id = route.direction.id;
            if !wanted.contains(&id) {
                continue;
            }
            let mut route = route.clone();
            route.label = None;
            if self
                .historical_labels
                .as_ref()
                .is_some_and(|layout| layout.directions.contains(&id))
            {
                historical.push(route);
            } else {
                current.push(route);
            }
        }
        let mut obstacles = label_obstacles(
            self.items
                .iter()
                .map(|placed| (placed.item.container, placed.bounds)),
        );
        obstacles.extend(
            self.historical_areas
                .iter()
                .map(|area| Rect::at(area.bounds.min, [area.bounds.size()[0], HEADER])),
        );
        let frozen_obstacles = self
            .historical_labels
            .as_ref()
            .map_or(obstacles.as_slice(), |layout| &layout.current_obstacles);
        let current_strokes = self
            .historical_labels
            .as_ref()
            .map_or(self.strokes.len(), |layout| layout.current_strokes);
        let history_count = self
            .historical_labels
            .as_ref()
            .map_or(0, |layout| layout.directions.len());
        let adjusted = if sizes.is_empty() {
            None
        } else {
            let mut labels = self.labels.clone();
            labels.extend(sizes);
            Some(labels)
        };
        let labels = adjusted.as_ref().unwrap_or(&self.labels);
        strokes::place_labels(
            &mut current,
            if sizes.is_empty() {
                &self.strokes[..current_strokes]
            } else {
                &self.strokes
            },
            if sizes.is_empty() {
                frozen_obstacles
            } else {
                &obstacles
            },
            labels,
            self.routes.len() - history_count <= 12,
            self.inline_labels,
        );
        if !historical.is_empty() {
            if !sizes.is_empty() {
                obstacles.extend(
                    current
                        .iter()
                        .filter_map(|route| route.label.map(|label| label.bounds)),
                );
            }
            strokes::place_labels(
                &mut historical,
                &self.strokes,
                &obstacles,
                labels,
                history_count <= 12,
                true,
            );
        }
        current.extend(historical);
        current.sort_unstable_by_key(|route| route.direction.id);
        current
            .into_iter()
            .filter_map(|route| route.label.map(|label| (route.direction.id, label)))
            .collect()
    }

    #[must_use]
    pub fn items(&self) -> &[PlacedItem] {
        &self.items
    }

    #[must_use]
    pub fn directions(&self) -> &[CompoundDirection] {
        &self.directions
    }

    #[must_use]
    pub fn routes(&self) -> &[RoutedDirection] {
        &self.routes
    }

    #[must_use]
    pub fn strokes(&self) -> &[Stroke] {
        &self.strokes
    }

    #[must_use]
    pub fn arrivals(&self) -> &[Arrival] {
        &self.arrivals
    }

    #[must_use]
    pub const fn bounds(&self) -> Rect {
        self.bounds
    }

    /// Finds the closest origin that clears the visible sibling rectangles.
    ///
    /// The caller can preview the proposal and use it as a pin in a new layout.
    /// The current scene is immutable.
    ///
    /// # Errors
    ///
    /// Rejects unknown items or nonfinite/out-of-range coordinates.
    pub fn nearest_pin(&self, id: u32, requested: Point) -> Result<Pin, CompoundError> {
        let item = self
            .item(id)
            .filter(|_| valid_point(requested))
            .ok_or(CompoundError::InvalidPin(id))?;
        let others = self
            .items
            .iter()
            .filter(|other| other.item.id != id && other.item.parent == item.item.parent)
            .map(|other| other.bounds);
        let minimum = item
            .item
            .parent
            .and_then(|parent| self.item(parent))
            .filter(|parent| parent.pinned)
            .map(|parent| add(parent.bounds.min, [CLEARANCE, HEADER + CLEARANCE]));
        let origin = placement::nearest(requested, item.bounds.size(), others, minimum);
        if !valid_point(origin) {
            return Err(CompoundError::InvalidPin(id));
        }
        Ok(Pin { id, origin })
    }

    fn item(&self, id: u32) -> Option<&PlacedItem> {
        self.items
            .binary_search_by_key(&id, |placed| placed.item.id)
            .ok()
            .map(|index| &self.items[index])
    }
}

fn label_obstacles(items: impl Iterator<Item = (bool, Rect)>) -> Vec<Rect> {
    let mut obstacles = Vec::new();
    for (container, rect) in items {
        if !container {
            obstacles.push(rect);
            continue;
        }
        let [x, y] = rect.min;
        let [right, bottom] = rect.max;
        let [width, height] = rect.size();
        obstacles.extend([
            Rect::at([x - 1.0, y - 1.0], [width + 2.0, HEADER + 1.0]),
            Rect::at([x - 1.0, y], [2.0, height]),
            Rect::at([right - 1.0, y], [2.0, height]),
            Rect::at([x - 1.0, bottom - 1.0], [width + 2.0, 2.0]),
        ]);
    }
    obstacles
}

#[derive(Debug)]
struct Graph {
    items: Vec<CompoundItem>,
    directions: Vec<CompoundDirection>,
    indices: BTreeMap<u32, usize>,
    parents: Vec<usize>,
    children: Vec<Vec<usize>>,
    depths: Vec<usize>,
    pins: Vec<Option<Point>>,
    flow: LayerDirection,
}

impl Graph {
    fn new(mut input: CompoundInput) -> Result<Self, CompoundError> {
        let root = input.items.len();
        if root > ITEM_LIMIT {
            return Err(CompoundError::Capacity("item count"));
        }
        if input.directions.len() > DIRECTION_LIMIT {
            return Err(CompoundError::Capacity("direction count"));
        }
        input.items.sort_unstable_by_key(|item| item.id);
        input
            .directions
            .sort_unstable_by_key(|direction| direction.id);
        input.pins.sort_unstable_by_key(|pin| pin.id);
        let indices: BTreeMap<_, _> = input
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| (item.id, i))
            .collect();
        let mut children = vec![Vec::new(); root + 1];
        let mut parents = Vec::with_capacity(root);
        for (i, item) in input.items.iter().enumerate() {
            if indices[&item.id] != i
                || item
                    .width
                    .is_some_and(|width| !width.is_finite() || width <= 0.0 || width > 65_536.0)
            {
                return Err(CompoundError::InvalidGraph(item.id));
            }
            let parent = if let Some(id) = item.parent {
                indices
                    .get(&id)
                    .copied()
                    .filter(|&parent| input.items[parent].container)
                    .ok_or(CompoundError::InvalidGraph(item.id))?
            } else {
                root
            };
            parents.push(parent);
            children[parent].push(i);
        }
        let mut depths = vec![0; root];
        let mut pending = children[root].clone();
        let mut visited = 0;
        while let Some(index) = pending.pop() {
            depths[index] = if parents[index] == root {
                0
            } else {
                depths[parents[index]] + 1
            };
            if depths[index] > DEPTH_LIMIT {
                return Err(CompoundError::Capacity("nesting depth"));
            }
            visited += 1;
            pending.extend(&children[index]);
        }
        if visited != root {
            let index = (0..root)
                .find(|&i| parents[i] != root && depths[i] == 0)
                .unwrap();
            return Err(CompoundError::InvalidGraph(input.items[index].id));
        }
        if let Some(direction) = input.directions.iter().enumerate().find_map(|(i, edge)| {
            let duplicate = i > 0 && input.directions[i - 1].id == edge.id;
            (duplicate || !indices.contains_key(&edge.from) || !indices.contains_key(&edge.to))
                .then_some(edge)
        }) {
            return Err(CompoundError::InvalidGraph(direction.id));
        }
        let mut pins = vec![None; root];
        for pin in input.pins {
            let index = indices
                .get(&pin.id)
                .copied()
                .ok_or(CompoundError::InvalidPin(pin.id))?;
            if !valid_point(pin.origin) || pins[index].replace(canonical(pin.origin)).is_some() {
                return Err(CompoundError::InvalidPin(pin.id));
            }
        }
        Ok(Self {
            items: input.items,
            directions: input.directions,
            indices,
            parents,
            children,
            depths,
            pins,
            flow: input.flow,
        })
    }

    fn root(&self) -> usize {
        self.items.len()
    }

    /// Returns siblings at the first common compartment. When an endpoint is
    /// itself that compartment, it has no sibling representative there.
    fn sibling_pair(&self, mut a: usize, mut b: usize) -> Option<(usize, usize, usize)> {
        while self.depths[a] > self.depths[b] {
            a = self.parents[a];
        }
        while self.depths[b] > self.depths[a] {
            b = self.parents[b];
        }
        if a == b {
            return None;
        }
        while self.parents[a] != self.parents[b] {
            a = self.parents[a];
            b = self.parents[b];
        }
        Some((self.parents[a], a, b))
    }
}

fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1]]
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}

fn valid_point(point: Point) -> bool {
    point
        .iter()
        .all(|v| (-COORDINATE_LIMIT..=COORDINATE_LIMIT).contains(v))
}

fn canonical(point: Point) -> Point {
    point.map(|value| if value == 0.0 { 0.0 } else { value })
}
