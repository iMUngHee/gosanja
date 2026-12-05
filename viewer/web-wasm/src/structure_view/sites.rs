use gosanja_viewer_model::PageRequest;
use gosanja_viewer_model::structure::{Edge, StructureError, View};

use super::{StructureCount, StructureReply, StructureRole, page};

pub(super) fn project_sites(
    view: &View<'_>,
    edge: &Edge<'_>,
    offset: usize,
    role: Option<StructureRole>,
) -> Result<StructureReply, StructureError> {
    let request = page(offset);
    let (sites, shown, next) = if let Some(role) = role {
        let shown = edge
            .role_counts()
            .iter()
            .find(|entry| entry.role.map_or(StructureRole::Roleless, Into::into) == role)
            .map_or(0, |entry| entry.references.shown);
        let limit = request.limit.min(shown.saturating_sub(offset));
        let mut sites = Vec::new();
        let mut raw = (limit > 0).then_some(0);
        let mut skip = offset;
        while let Some(raw_offset) = raw {
            let batch = view.edge_reference_sites(
                edge.id,
                PageRequest {
                    offset: raw_offset,
                    limit: 200,
                },
            )?;
            for site in batch
                .items
                .into_iter()
                .filter(|item| role.matches(item.roles))
            {
                if skip > 0 {
                    skip -= 1;
                } else {
                    sites.push(site);
                    if sites.len() == limit {
                        break;
                    }
                }
            }
            raw = batch.next_offset.filter(|_| sites.len() < limit);
        }
        let end = offset + sites.len();
        (sites, shown, (end < shown).then_some(end))
    } else {
        let result = view.edge_reference_sites(edge.id, request)?;
        (result.items, result.counts.shown, result.next_offset)
    };
    Ok(StructureReply::Sites {
        items: sites.into_iter().map(Into::into).collect(),
        counts: StructureCount {
            shown,
            hidden: edge.references.hidden,
        },
        unmatched_by_role: edge.references.shown - shown,
        next,
    })
}
