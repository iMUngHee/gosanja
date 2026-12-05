use std::collections::BTreeMap;

use gosanja_schema::snapshot::{Layer, Package, Rel};

use super::{ExternalPackage, Page, PageRequest, QueryError, Relationship, page, relation_layers};
use crate::coverage::CoverageSlice;
use crate::index::SnapshotModel;

impl SnapshotModel {
    /// Lists external package identities and their recorded symbol counts.
    ///
    /// # Errors
    ///
    /// Rejects an invalid page limit.
    pub fn external_packages(
        &self,
        request: PageRequest,
    ) -> Result<Page<'_, ExternalPackage<'_>>, QueryError> {
        let mut packages = BTreeMap::new();
        for external in &self.tables.externals {
            let package = &external.package;
            let item = packages
                .entry((&package.manager, &package.name, &package.version))
                .or_insert(ExternalPackage {
                    package,
                    symbols: 0,
                });
            item.symbols += 1;
        }
        let coverage = self.coverage(
            &self.all_scopes(),
            &[Layer::Base],
            CoverageSlice {
                observed: !packages.is_empty(),
                ..CoverageSlice::default()
            },
        );
        page(packages.into_values().collect(), request, coverage)
    }

    /// Lists recorded uses of the external symbols in one exact package version.
    ///
    /// # Errors
    ///
    /// Rejects an unknown scope and invalid page limits.
    pub fn external_usages(
        &self,
        package: &Package,
        kind: Option<Rel>,
        scope: Option<&str>,
        request: PageRequest,
    ) -> Result<Page<'_, Relationship<'_>>, QueryError> {
        self.external_usages_matching(package, kind, scope, |_| true, request)
            .map(|(page, _)| page)
    }

    /// Lists visible external usages and returns the count excluded by test evidence.
    ///
    /// # Errors
    ///
    /// Rejects an unknown scope and invalid page limits.
    pub fn visible_external_usages(
        &self,
        package: &Package,
        kind: Option<Rel>,
        scope: Option<&str>,
        visibility: &crate::TestVisibility<'_>,
        request: PageRequest,
    ) -> Result<(Page<'_, Relationship<'_>>, usize), QueryError> {
        self.external_usages_matching(
            package,
            kind,
            scope,
            |relation| visibility.includes_relation(relation.id),
            request,
        )
    }

    fn external_usages_matching(
        &self,
        package: &Package,
        kind: Option<Rel>,
        scope: Option<&str>,
        includes: impl Fn(Relationship<'_>) -> bool,
        request: PageRequest,
    ) -> Result<(Page<'_, Relationship<'_>>, usize), QueryError> {
        let scopes = self.selected_scopes(scope)?;
        let rows = self
            .tables
            .externals
            .iter()
            .enumerate()
            .filter(|(_, row)| row.package == *package)
            .flat_map(|(id, _)| self.inbound_external[id].iter().copied());
        let mut items = self.selected_relationships(rows, kind, &scopes);
        let recorded = items.len();
        items.retain(|&relation| includes(relation));
        let excluded = recorded - items.len();
        let coverage = self.coverage(
            &scopes,
            relation_layers(kind),
            CoverageSlice {
                observed: !items.is_empty(),
                ..CoverageSlice::default()
            },
        );
        Ok((page(items, request, coverage)?, excluded))
    }
}
