use std::collections::BTreeMap;

use gosanja_viewer_model::SnapshotModel;

use crate::dto::{DisplayMessage, Problem, Request, Route, Row, View};
use crate::query::{PAGE_SIZE, view};

pub(crate) fn query(snapshots: [&SnapshotModel; 2], mut request: Request) -> Result<View, Problem> {
    if !matches!(request.route, Route::File { .. } | Route::Files { .. }) {
        return Err(Problem::new(
            "comparison-tree",
            DisplayMessage::InvalidRequest,
        ));
    }
    let offset = request.offset;
    let mut rows = BTreeMap::new();
    let mut result = None;
    for snapshot in snapshots {
        request.offset = 0;
        loop {
            let mut page = view(snapshot, &request)?;
            for row in std::mem::take(&mut page.rows) {
                if let Some(key) = tree_key(&row) {
                    rows.insert(key, row);
                }
            }
            let next = page.next;
            if request.offset == 0 {
                result = Some(page);
            }
            let Some(next) = next else { break };
            request.offset = next;
        }
    }
    let mut result = result.expect("both snapshots have a first page");
    let total = rows.len();
    let mut rows: Vec<_> = rows.into_values().collect();
    if matches!(request.route, Route::File { .. }) {
        rows.sort_by_key(|row| row.location.as_ref().map(|site| (site.line, site.column)));
    }
    result.rows = rows.into_iter().skip(offset).take(PAGE_SIZE).collect();
    let end = offset.saturating_add(result.rows.len());
    result.next = (end < total).then_some(end);
    result.previous = (offset > 0).then_some(offset.saturating_sub(PAGE_SIZE));
    result.total = Some(total);
    Ok(result)
}

fn tree_key(row: &Row) -> Option<(String, u8)> {
    match row.route.as_ref()? {
        Route::Files { directory } => Some((directory.clone(), 0)),
        Route::File { path } => Some((path.clone(), 1)),
        Route::Entity { key } => Some((key.clone(), 2)),
        _ => None,
    }
}
