use std::collections::BTreeMap;

use gosanja_schema::position::Site;

/// The reference sites to count from each recorded row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SiteBasis {
    /// Count the first site in the recorded row once.
    First,
    /// Count each recorded site in the row.
    All,
}

/// The caller's placement and test classification for one reference row.
#[derive(Debug, Clone, Copy)]
pub struct Reference<'a> {
    pub target_module: Option<usize>,
    pub target_kind: Option<&'a str>,
    pub sites: &'a [Site],
    pub endpoint_is_test: bool,
}

/// Counts before and after excluding tests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub recorded: usize,
    pub production: usize,
}

impl Counts {
    fn record(&mut self, test: bool) {
        self.recorded += 1;
        self.production += usize::from(!test);
    }
}

/// Raw evidence with the caller's test classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ReferenceSite<'a> {
    pub site: &'a Site,
    pub test: bool,
}

/// Counts and optionally retained reference sites, sorted by file and range.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Edge<'a> {
    pub counts: Counts,
    pub sites: Vec<ReferenceSite<'a>>,
}

/// Directed reference counts, including references within one module.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Projection<'a> {
    pub edges: BTreeMap<(usize, usize), Edge<'a>>,
    pub unassigned: Counts,
}

/// Projects references onto caller-supplied module IDs.
///
/// The site lookup returns a module ID when the file is placed, along with the site's test
/// classification. A row with no recorded sites contributes one unassigned observation.
/// Excluded target kinds contribute neither edges nor unassigned observations.
#[must_use]
pub fn project<'a>(
    references: impl IntoIterator<Item = Reference<'a>>,
    site_basis: SiteBasis,
    excluded_target_kinds: &[&str],
    retain_sites: bool,
    locate_site: impl Fn(&Site) -> (Option<usize>, bool),
) -> Projection<'a> {
    let mut result = Projection::default();
    for reference in references {
        if reference
            .target_kind
            .is_some_and(|kind| excluded_target_kinds.contains(&kind))
        {
            continue;
        }
        let sites = match site_basis {
            SiteBasis::First => &reference.sites[..reference.sites.len().min(1)],
            SiteBasis::All => reference.sites,
        };
        if sites.is_empty() {
            result.unassigned.record(reference.endpoint_is_test);
        }
        for site in sites {
            let (source, site_is_test) = locate_site(site);
            let test = reference.endpoint_is_test || site_is_test;
            if let (Some(from), Some(to)) = (source, reference.target_module) {
                let edge = result.edges.entry((from, to)).or_default();
                edge.counts.record(test);
                if retain_sites {
                    edge.sites.push(ReferenceSite { site, test });
                }
            } else {
                result.unassigned.record(test);
            }
        }
    }
    if retain_sites {
        for edge in result.edges.values_mut() {
            edge.sites.sort_unstable();
        }
    }
    result
}
