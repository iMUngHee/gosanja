use std::collections::{BTreeMap, BTreeSet};

use gosanja_schema::snapshot::{EntityRow, RefRole};
use gosanja_viewer_model::structure::summary::{
    DefinitionEndpoint, DefinitionExpansion, DefinitionMap, DefinitionMapItem, DefinitionMapQuery,
    DefinitionMapView, DefinitionReference, definition_identity,
};
use serde::Serialize;
use tsify::Tsify;

use super::{
    DependencyGrouping, Direction, FileMapView, Location, LocationKind, MapAction, MapCard,
    MapCounts, MapDependencyGroupKey, MapDependencyRequest, MapDirectionKey, MapDirectionRow,
    MapFilter, MapGroupRow, MapKey, MapReply, MapRequest, MapRoleCount, MapSelectionKey,
    MapSiteRow, SnapshotModel, SummaryError, SummaryView, page,
};

#[derive(Debug, Serialize, Tsify)]
pub struct MapDefinition {
    key: String,
    token: String,
    name: String,
    raw_kind: Option<String>,
    location: Location,
    parent: Option<String>,
    collapsed: bool,
    hidden_members: usize,
    internal_references: usize,
}

impl MapDefinition {
    fn new(row: &EntityRow) -> Option<Self> {
        Some(Self {
            key: row.key.clone(),
            token: definition_identity(&row.key),
            name: row.name.clone(),
            raw_kind: row.kind.as_ref().map(|kind| {
                kind.split_once(':')
                    .map_or(kind.as_str(), |(_, kind)| kind)
                    .into()
            }),
            location: location(row)?,
            parent: None,
            collapsed: false,
            hidden_members: 0,
            internal_references: 0,
        })
    }
}

fn location(row: &EntityRow) -> Option<Location> {
    let definition = row.def.as_ref()?;
    Some(
        Location::range(&definition.file, definition.body.unwrap_or(definition.name))
            .with_kind(LocationKind::Definition),
    )
}

fn definition(map: &DefinitionMap<'_>, row: &DefinitionMapItem<'_>) -> Option<MapDefinition> {
    Some(MapDefinition {
        parent: row.parent.map(definition_identity),
        collapsed: row.collapsed,
        hidden_members: row.hidden_members,
        internal_references: map.group_sites(&row.definition.key).count(),
        ..MapDefinition::new(row.definition)?
    })
}

#[derive(Debug, Serialize, Tsify)]
pub struct MapDefinitionFile {
    path: String,
    outline: Vec<MapDefinition>,
    anchor: Option<String>,
    expired_anchor: bool,
    hidden: bool,
    folded_peer_files: Vec<String>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct MapDefinitionSite {
    from_name: String,
    to_name: String,
    #[tsify(type = "string[]")]
    roles: Vec<RefRole>,
}

fn register<'a>(
    identities: &mut BTreeMap<String, &'a str>,
    key: &'a str,
) -> Result<(), SummaryError> {
    let token = definition_identity(key);
    if identities.insert(token, key).is_some_and(|old| old != key) {
        return Err(SummaryError::AmbiguousDefinition);
    }
    Ok(())
}

pub(super) fn identity(
    snapshot: &SnapshotModel,
    path: &str,
    key: &str,
) -> Result<MapReply, SummaryError> {
    let mut identities = BTreeMap::new();
    let mut selected = None;
    for row in snapshot.definitions_in_file(path) {
        register(&mut identities, &row.key)?;
        if row.key == key {
            selected = MapDefinition::new(row);
        }
    }
    selected
        .map(|definition| MapReply::DefinitionIdentity { definition })
        .ok_or(SummaryError::UnknownScope)
}

pub(super) fn project(
    snapshot: &SnapshotModel,
    view: &SummaryView<'_, '_>,
    tests_available: bool,
    rule: Option<&str>,
    path: &str,
    requested_view: &FileMapView,
    request: &MapRequest,
) -> Result<MapReply, SummaryError> {
    let mut identities = BTreeMap::new();
    for row in snapshot.definitions_in_file(path) {
        register(&mut identities, &row.key)?;
    }
    let wanted_anchor = match requested_view {
        FileMapView::Whole => None,
        FileMapView::Focused { anchor } => Some(anchor.as_str()),
    };
    let anchor = wanted_anchor.and_then(|token| identities.get(token).copied());
    let collapsed: Option<Vec<_>> = request.collapsed_definitions.as_ref().map(|tokens| {
        tokens
            .iter()
            .filter_map(|token| identities.get(token).copied())
            .collect()
    });
    let map = view.filtered_definition_map(
        path,
        DefinitionMapQuery {
            view: anchor.map_or(DefinitionMapView::Whole, |anchor| {
                DefinitionMapView::Focused { anchor }
            }),
            expansion: collapsed
                .as_deref()
                .map_or(DefinitionExpansion::Default, DefinitionExpansion::Collapsed),
            filter: MapFilter {
                roles: &request.roles,
                minimum_references: 1,
            },
        },
    )?;
    for item in &map.items {
        register(&mut identities, &item.definition.key)?;
    }
    let graph = FileGraph::new(
        snapshot,
        &map,
        request.collapsed_peer_files.as_deref().unwrap_or_default(),
    );
    match &request.action {
        MapAction::Scene => Ok(graph.scene(
            &map,
            rule,
            tests_available,
            wanted_anchor,
            anchor,
            request.minimum_references,
        )),
        MapAction::Dependencies(dependency) => dependencies(
            &map,
            &graph,
            &identities,
            anchor,
            request.minimum_references,
            dependency,
        ),
        _ => Err(SummaryError::UnknownScope),
    }
}

type DirectionKey = (MapKey, MapKey);

#[derive(Default)]
struct FileGraph<'a> {
    cards: Vec<MapCard>,
    directions: BTreeMap<DirectionKey, Vec<&'a DefinitionReference<'a>>>,
    folded_peer_files: Vec<String>,
    hidden_directions: [usize; 2],
}

impl<'a> FileGraph<'a> {
    fn new(snapshot: &SnapshotModel, map: &'a DefinitionMap<'a>, closed: &[String]) -> Self {
        let mut graph = Self::default();
        let parents: BTreeSet<_> = map.items.iter().filter_map(|item| item.parent).collect();
        let mut peer_files = BTreeMap::new();
        for item in &map.items {
            if let Some(def) = item
                .definition
                .def
                .as_ref()
                .filter(|def| def.file != map.file)
            {
                *peer_files.entry(def.file.as_str()).or_insert(0) += 1;
            }
        }
        for (&path, &count) in peer_files.iter().filter(|&(_, &count)| count > 1) {
            let expanded = !closed.iter().any(|file| file == path);
            if !expanded {
                graph.folded_peer_files.push(path.into());
            }
            graph.cards.push(MapCard {
                key: MapKey::File { path: path.into() },
                parent: None,
                expanded,
                counts: Some(MapCounts {
                    files: 1,
                    definitions: count,
                }),
                scope_gap: None,
                definition: None,
            });
        }
        let mut endpoints = BTreeMap::new();
        for item in &map.items {
            let Some(row) = definition(map, item) else {
                continue;
            };
            let group = peer_files
                .get(row.location.file.as_str())
                .filter(|&&count| count > 1)
                .map(|_| MapKey::File {
                    path: row.location.file.clone(),
                });
            let key = MapKey::Definition {
                token: row.token.clone(),
            };
            if graph.folded_peer_files.contains(&row.location.file) {
                if let Some(group) = group {
                    endpoints.insert(item.definition.key.as_str(), group);
                }
                continue;
            }
            endpoints.insert(item.definition.key.as_str(), key.clone());
            graph.cards.push(MapCard {
                key,
                parent: row
                    .parent
                    .as_ref()
                    .map(|token| MapKey::Definition {
                        token: token.clone(),
                    })
                    .or(group),
                expanded: parents.contains(item.definition.key.as_str()),
                counts: Some(MapCounts {
                    files: 0,
                    definitions: row.hidden_members,
                }),
                scope_gap: None,
                definition: Some(row),
            });
        }
        for direction in &map.directions {
            let pair = (
                endpoints[direction.from].clone(),
                endpoints[direction.to].clone(),
            );
            graph
                .directions
                .entry(pair)
                .or_default()
                .extend(map.direction_sites(direction));
        }
        graph.hidden_directions =
            visible_filter_impact(snapshot, map, &endpoints, &graph.folded_peer_files);
        graph
    }

    fn scene(
        self,
        map: &DefinitionMap<'_>,
        rule: Option<&str>,
        tests_available: bool,
        wanted_anchor: Option<&str>,
        anchor: Option<&str>,
        minimum: usize,
    ) -> MapReply {
        let impact = map.filter_impact;
        let mut hidden_minimum = 0;
        let mut largest = 1;
        let directions: Vec<_> = self
            .directions
            .into_iter()
            .filter_map(|((from, to), rows)| {
                let references = rows.len();
                largest = largest.max(references);
                if references < minimum {
                    hidden_minimum += 1;
                    return None;
                }
                Some(MapDirectionRow {
                    key: MapDirectionKey { from, to },
                    references,
                    policy: None,
                })
            })
            .collect();
        let [hidden_tests, hidden_roles] = self.hidden_directions;
        let hidden = hidden_tests + hidden_roles + hidden_minimum;
        MapReply::Scene {
            cards: self.cards,
            card_details: Vec::new(),
            eligible_directions: directions.len() + hidden,
            directions,
            counts: MapCounts {
                files: 1,
                definitions: map.definition_count,
            },
            scope_gap: None,
            gaps: map.gap_count,
            gap_kinds: vec![],
            depended_files: vec![],
            test_files_available: tests_available,
            hidden_test_files: impact.tests.files + usize::from(map.file_hidden),
            hidden_test_definitions: Some(impact.tests.definitions),
            hidden_snapshot_test_files: 0,
            hidden_test_directions: hidden_tests,
            hidden_role_directions: hidden_roles,
            hidden_minimum_directions: hidden_minimum,
            hidden_directions: hidden,
            maximum_references: largest,
            active_rule: rule.map(str::to_owned),
            policy_count_basis: None,
            expired_cycle: false,
            cycle_analysis: None,
            definition_file: Some(Box::new(MapDefinitionFile {
                path: map.file.into(),
                outline: map
                    .outline
                    .iter()
                    .filter_map(|row| definition(map, row))
                    .collect(),
                anchor: anchor.map(definition_identity),
                expired_anchor: wanted_anchor.is_some() && anchor.is_none(),
                hidden: map.file_hidden,
                folded_peer_files: self.folded_peer_files,
            })),
        }
    }
}
fn visible_filter_impact(
    snapshot: &SnapshotModel,
    map: &DefinitionMap<'_>,
    endpoints: &BTreeMap<&str, MapKey>,
    folded_peer_files: &[String],
) -> [usize; 2] {
    if folded_peer_files.is_empty() {
        [
            map.filter_impact.tests.dependencies,
            map.filter_impact.role_dependencies,
        ]
    } else {
        let key = |id: &str| {
            if let Some(placed) = endpoints.get(id) {
                return placed.clone();
            }
            snapshot
                .entity(id)
                .detail
                .and_then(|detail| detail.row.def.as_ref())
                .filter(|def| folded_peer_files.contains(&def.file))
                .map_or_else(
                    || MapKey::Definition {
                        token: definition_identity(id),
                    },
                    |def| MapKey::File {
                        path: def.file.clone(),
                    },
                )
        };
        map.dependency_filter_impact(|(from, to)| (key(from), key(to)))
    }
}

fn dependencies(
    map: &DefinitionMap<'_>,
    graph: &FileGraph<'_>,
    identities: &BTreeMap<String, &str>,
    anchor: Option<&str>,
    minimum: usize,
    request: &MapDependencyRequest,
) -> Result<MapReply, SummaryError> {
    let incoming = request.incoming;
    let direction = if incoming {
        Direction::Incoming
    } else {
        Direction::Outgoing
    };
    let drawn = matches!(request.selection, MapSelectionKey::Direction { .. });
    let rows: Vec<_> = match &request.selection {
        MapSelectionKey::Direction { direction } => graph
            .directions
            .get(&(direction.from.clone(), direction.to.clone()))
            .filter(|rows| rows.len() >= minimum)
            .ok_or(SummaryError::UnknownScope)?
            .clone(),
        MapSelectionKey::Definition { key } if identities.values().any(|&known| known == key) => {
            map.neighbors(key, direction).collect()
        }
        MapSelectionKey::DefinitionGroup { key }
            if identities.values().any(|&known| known == key) =>
        {
            map.group_sites(key).collect()
        }
        MapSelectionKey::Scope => {
            anchor.map_or_else(Vec::new, |key| map.neighbors(key, direction).collect())
        }
        _ => return Err(SummaryError::UnknownScope),
    };
    let default = if incoming || drawn {
        DependencyGrouping::DependingFile
    } else {
        DependencyGrouping::ReferencedDefinition
    };
    let grouping = request.grouping.map_or(default, DependencyGrouping::from);
    let mut groups = BTreeMap::new();
    let mut total = Group::default();
    for reference in rows {
        let peer = if incoming && !drawn {
            reference.from
        } else {
            reference.to
        };
        let placed = matches!(peer, DefinitionEndpoint::Entity(row) if row.def.is_some());
        let (item, label) = dependency_group(reference, grouping, peer, placed);
        total.observe(reference, placed);
        let group = groups.entry(item).or_insert_with(|| Group {
            label,
            ..Group::default()
        });
        group.observe(reference, placed);
    }
    if let Some(item) = &request.group {
        let group = groups.get(item).ok_or(SummaryError::UnknownScope)?;
        let (slice, next, total) = window(group.rows.len(), request.offset);
        return Ok(MapReply::Sites {
            rows: group.rows[slice].iter().map(|row| site(row)).collect(),
            roles: group.role_counts(),
            next,
            total,
        });
    }
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_unstable_by(|(a_key, a), (b_key, b)| {
        b.references.cmp(&a.references).then(a_key.cmp(b_key))
    });
    let (slice, next, count) = window(groups.len(), request.offset);
    Ok(MapReply::Dependencies {
        rows: groups
            .drain(slice)
            .map(|(key, row)| {
                let roles = row.role_counts();
                MapGroupRow {
                    counts_in_cycle: None,
                    key,
                    label: row.label,
                    references: row.references,
                    unlocated: row.unlocated,
                    unplaced_targets: row.unplaced,
                    roles,
                }
            })
            .collect(),
        references: total.references,
        unlocated: total.unlocated,
        unplaced_targets: total.unplaced,
        roles: total.role_counts(),
        next,
        total: count,
    })
}

fn dependency_group(
    reference: &DefinitionReference<'_>,
    grouping: DependencyGrouping,
    peer: DefinitionEndpoint<'_>,
    placed: bool,
) -> (MapDependencyGroupKey, Option<String>) {
    if grouping == DependencyGrouping::DependingFile {
        let path = reference.site.map(|site| site.file().to_owned());
        return (MapDependencyGroupKey::File { path: path.clone() }, path);
    }
    let label = match peer {
        DefinitionEndpoint::Entity(row) => row.name.clone(),
        DefinitionEndpoint::External(row) => row.symbol.clone(),
    };
    let key = peer.key().to_owned();
    let item = if placed {
        MapDependencyGroupKey::Definition { key }
    } else {
        MapDependencyGroupKey::UnplacedTarget { key }
    };
    (item, Some(label))
}

#[derive(Default)]
struct Group<'a> {
    label: Option<String>,
    rows: Vec<&'a DefinitionReference<'a>>,
    roles: BTreeMap<Option<RefRole>, [usize; 2]>,
    references: usize,
    unlocated: usize,
    unplaced: usize,
}

impl<'a> Group<'a> {
    fn observe(&mut self, row: &'a DefinitionReference<'a>, placed: bool) {
        self.rows.push(row);
        let unlocated = usize::from(row.site.is_none());
        let located = placed && unlocated == 0;
        self.references += usize::from(located);
        self.unlocated += unlocated;
        self.unplaced += usize::from(!placed);
        for role in row
            .roles
            .iter()
            .copied()
            .map(Some)
            .chain(row.roles.is_empty().then_some(None))
        {
            let counts = self.roles.entry(role).or_default();
            counts[0] += usize::from(located);
            counts[1] += unlocated;
        }
    }

    fn role_counts(&self) -> Vec<MapRoleCount> {
        self.roles
            .iter()
            .map(|(&role, &[references, unlocated])| MapRoleCount {
                role,
                references,
                unlocated,
            })
            .collect()
    }
}

fn window(len: usize, offset: usize) -> (std::ops::Range<usize>, Option<usize>, usize) {
    let start = offset.min(len);
    let end = start + page(offset).limit.min(len - start);
    (start..end, (end < len).then_some(end), len)
}

fn site(row: &DefinitionReference<'_>) -> MapSiteRow {
    let target = match row.to {
        DefinitionEndpoint::Entity(entity) => location(entity),
        DefinitionEndpoint::External(_) => None,
    };
    let target_identity = target.as_ref().map(|_| definition_identity(row.to.key()));
    let name = |endpoint: DefinitionEndpoint<'_>| match endpoint {
        DefinitionEndpoint::Entity(entity) => entity.name.clone(),
        DefinitionEndpoint::External(external) => external.symbol.clone(),
    };
    MapSiteRow {
        counts_in_cycle: None,
        location: row.site.map(|site| {
            Location::range(site.file(), site.range()).with_kind(LocationKind::Reference)
        }),
        target,
        from: row.from.key().into(),
        to: row.to.key().into(),
        provenance: row
            .provenance
            .iter()
            .copied()
            .collect::<Vec<_>>()
            .join(", "),
        target_identity,
        definition: Some(MapDefinitionSite {
            from_name: name(row.from),
            to_name: name(row.to),
            roles: row.roles.iter().copied().collect(),
        }),
    }
}
