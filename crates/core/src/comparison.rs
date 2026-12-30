//! Result shared by the comparison engine and its writer.
use gosanja_schema::diff::{CandidateRow, EntityRow, ExternalRow, Manifest, RelationRow};
use std::collections::BTreeMap;

/// Structural differences and the cross-snapshot key mapping used by candidate ranking.
#[derive(Debug)]
pub struct Comparison {
    /// Input descriptions, coverage, weights and output counts.
    pub manifest: Manifest,
    /// Added, removed, rekeyed and changed entity rows.
    pub entities: Vec<EntityRow>,
    /// Changes to external symbol rows.
    pub externals: Vec<ExternalRow>,
    /// Added and removed relation identities.
    pub relations: Vec<RelationRow>,
    /// Ranked alternatives for unpaired definitions.
    pub candidates: Vec<CandidateRow>,
    /// Paired old and new keys across both symbol tables.
    pub pairs: BTreeMap<String, String>,
}
