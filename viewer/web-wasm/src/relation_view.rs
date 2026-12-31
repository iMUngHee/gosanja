use crate::dto::DisplayMessage as M;
use std::collections::{BTreeMap, BTreeSet};

use gosanja_viewer_model::{
    Coverage, Direction, PageRequest, QueryError, RelationSelection, Relationship, SnapshotModel,
    TestVisibility,
};

use crate::dto::{DisplayText, Location, RelationshipLabel, Route, Row, View, word};
use crate::query::site_row;

type Sites = BTreeMap<(Option<Location>, Option<DisplayText>), (Row, bool)>;

#[derive(Default)]
struct Peer {
    kinds: BTreeSet<String>,
    provenance: BTreeSet<String>,
    sites: Sites,
}

fn each_relation<'a>(
    model: &'a SnapshotModel,
    key: &str,
    incoming: bool,
    mut visit: impl FnMut(Relationship<'a>) -> Result<(), QueryError>,
) -> Result<Coverage<'a>, QueryError> {
    let selection = RelationSelection {
        direction: if incoming {
            Direction::Incoming
        } else {
            Direction::Outgoing
        },
        kind: None,
        scope: None,
    };
    let mut offset = 0;
    loop {
        let slice = model.relationships(key, selection, PageRequest { offset, limit: 200 })?;
        for relation in slice.items {
            visit(relation)?;
        }
        let Some(next) = slice.next_offset else {
            return Ok(slice.coverage);
        };
        offset = next;
    }
}

pub(crate) fn peer_count(
    model: &SnapshotModel,
    key: &str,
    incoming: bool,
    visibility: &TestVisibility<'_>,
) -> Result<usize, QueryError> {
    let mut peers = BTreeSet::new();
    each_relation(model, key, incoming, |relation| {
        if visibility.includes_relation(relation.id) {
            peers.insert(if incoming { relation.from } else { relation.to });
        }
        Ok(())
    })?;
    Ok(peers.len())
}

pub(crate) fn related(
    model: &SnapshotModel,
    key: &str,
    incoming: bool,
    visibility: &TestVisibility<'_>,
    page: PageRequest,
    sites: bool,
) -> Result<View, QueryError> {
    let title = if incoming {
        M::IncomingRelationships
    } else {
        M::OutgoingRelationships
    };
    let route = Route::RelatedSites {
        key: key.to_owned(),
        incoming,
    };
    let mut rows = BTreeMap::<&str, Peer>::new();
    let coverage = each_relation(model, key, incoming, |relation| {
        let visible = visibility.includes_relation(relation.id);
        let peer = rows
            .entry(if incoming { relation.from } else { relation.to })
            .or_default();
        if visible {
            peer.kinds.insert(word(relation.kind));
            peer.provenance.insert(relation.provenance.into());
        }
        extend_sites(
            model,
            relation.id,
            relation.provenance,
            visibility,
            visible,
            &mut peer.sites,
        )
    })?;

    let mut groups = Vec::with_capacity(rows.len());
    let mut sequence = Vec::new();
    let recorded_groups = rows.len();
    let recorded_sites: usize = rows.values().map(|peer| peer.sites.len()).sum();
    let (selected, selected_path) = display(model, key);
    for (other, peer) in rows {
        if peer.kinds.is_empty() {
            continue;
        }
        let (name, path) = display(model, other);
        let caption = if incoming {
            format!("{name} → {selected}")
        } else {
            format!("{selected} → {name}")
        };
        let mut group = Row::new(DisplayText::recorded(&caption)).with_badge(M::RelationKinds {
            kinds: peer.kinds.into_iter().collect(),
        });
        group.offset = Some(sequence.len());
        group.provenance = peer.provenance.into_iter().collect();
        let count = peer.sites.values().filter(|(_, visible)| *visible).count();
        let (source, target, from_path, to_path) = if incoming {
            (&name, &selected, &path, &selected_path)
        } else {
            (&selected, &name, &selected_path, &path)
        };
        group.relationship = Some(RelationshipLabel {
            source: source.clone(),
            target: target.clone(),
            source_file: from_path.clone(),
            target_file: to_path.clone(),
        });
        group.count = Some(count);
        if count > 0 {
            group.route = Some(route.clone());
        }
        groups.push(group);
        let holder = holder(model, if incoming { other } else { key });
        for (_, (mut site, visible)) in peer.sites {
            if visible {
                site.detail = Some(DisplayText::recorded(&caption));
                site.container = Some(holder.clone());
                sequence.push(site);
            }
        }
    }

    let mut view = View::new(if sites { M::RelationshipSites } else { title });
    view.fact(M::Sites, M::number(&sequence.len()));
    let items = if sites { sequence } else { groups };
    let end = page.offset.saturating_add(page.limit);
    view.total = Some(items.len());
    if visibility.hides_tests() {
        view.excluded = Some(
            (if sites {
                recorded_sites
            } else {
                recorded_groups
            }) - items.len(),
        );
    }
    view.next = (end < items.len()).then_some(end);
    view.coverage = Some(coverage.into());
    view.rows = items
        .into_iter()
        .skip(page.offset)
        .take(page.limit)
        .collect();
    Ok(view)
}

fn extend_sites(
    model: &SnapshotModel,
    id: gosanja_viewer_model::RelationId,
    provenance: &str,
    visibility: &TestVisibility<'_>,
    visible_relation: bool,
    output: &mut Sites,
) -> Result<(), QueryError> {
    let mut offset = 0;
    loop {
        let slice = model.relationship_sites(id, PageRequest { offset, limit: 200 })?;
        for site in slice.items {
            let visible = visible_relation && visibility.includes_site(site);
            let row = site_row(site);
            let kind = row.location.is_none().then(|| row.label.clone());
            let (record, included) = output
                .entry((row.location.clone(), kind))
                .or_insert_with(|| (row.clone(), false));
            if visible {
                if !*included {
                    record.provenance.clear();
                }
                *included = true;
                for source in row
                    .provenance
                    .iter()
                    .map(String::as_str)
                    .chain([provenance])
                {
                    if !record.provenance.iter().any(|entry| entry == source) {
                        record.provenance.push(source.into());
                    }
                }
            }
        }
        let Some(next) = slice.next_offset else {
            return Ok(());
        };
        offset = next;
    }
}

/// The name of the nearest definition that holds what `key` holds. The recorded name of an `impl`
/// block repeats its trait or type, so the definition around the block names a site in its header.
pub(crate) fn holder(model: &SnapshotModel, key: &str) -> String {
    let mut at = key;
    while let Some(detail) = model.entity(at).detail {
        if detail.row.sites().next().is_some() {
            return detail.row.name.clone();
        }
        let Some(parent) = &detail.row.parent else {
            break;
        };
        at = parent;
    }
    display(model, key).0
}

pub(crate) fn display(model: &SnapshotModel, key: &str) -> (String, DisplayText) {
    model.entity(key).detail.map_or_else(
        || {
            (
                key.rsplit(':').next().unwrap_or(key).into(),
                M::ExternalSymbol.into(),
            )
        },
        |detail| {
            let path = detail.row.def.as_ref().map_or_else(
                || M::NoRecordedDefinition.into(),
                |definition| DisplayText::recorded(&definition.file),
            );
            (detail.row.name.clone(), path)
        },
    )
}
