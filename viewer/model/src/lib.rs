//! Queries and source views for a Gosanja snapshot.
#![forbid(unsafe_code)]

pub mod bundle;
mod coverage;
pub mod diff;
mod files;
mod index;
mod load;
mod query;
mod snapshot_evidence;
mod source;
pub mod structure;

pub use coverage::{Coverage, CoverageIssue, CoverageStatus, LayerEvidence, UnavailableScope};
pub use files::{StructureCounts, TestVisibility};
pub use index::SnapshotModel;
pub use load::{Limits, LoadError, LoadErrorKind, SnapshotBuilder, Table};
pub use query::{
    Direction, EntityDetail, EntityLookup, ExternalPackage, FileNode, FileScope, FileSelection,
    GapSelection, OutlinePage, Page, PageRequest, QueryError, RelationId, RelationSelection,
    RelationSite, Relationship,
};
pub use source::{
    CallAnchor, CallObservation, Column, PointMatch, Position, PositionError, SourceCandidate,
    SourceError, SourceLayer, SourceRange, SourceSpan, SourceView, VerifiedSource,
};
