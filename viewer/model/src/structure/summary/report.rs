//! Loads policy evidence alongside the exact graph bytes named by its structure report.

mod wire;

use std::collections::BTreeSet;

use gosanja_schema::bundle::{
    GRAPH_NAMES, MAX_DESCRIPTOR, MAX_STRUCTURE_POLICY, MAX_STRUCTURE_REPORT, SnapshotBundleProfile,
    feed_graph_member,
};
use sha2::{Digest, Sha256};

use crate::{Limits, LoadError, SnapshotBuilder, SnapshotModel, Table};

use super::{
    PolicyCountBasis, PolicyModule, PolicyRule, PolicyTestFiles, Summary, SummaryError,
    SummaryOptions, digest_label,
};

const GRAPH_TABLES: [Table; 7] = [
    Table::Files,
    Table::Entities,
    Table::Externals,
    Table::Relations,
    Table::Syntax,
    Table::Targets,
    Table::Gaps,
];

#[derive(Debug, Clone, Copy, Default)]
pub struct PolicyAttachment<'a> {
    pub descriptor: Option<&'a [u8]>,
    pub report: Option<&'a [u8]>,
    pub policy: Option<&'a [u8]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyReportError {
    PartialAttachment,
    UnsupportedDescriptor,
    UnsupportedVersion,
    ByteLimit,
    InvalidReport,
    SnapshotMismatch,
    PolicyMismatch,
    InvalidMembership,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyAvailability {
    Absent,
    Unavailable(PolicyReportError),
    Verified,
}

/// Builds a snapshot using the byte order of the report's graph identity.
#[derive(Debug)]
pub struct ReportedSnapshotBuilder {
    graph: SnapshotBuilder,
    digest: Sha256,
    total_bytes: usize,
    limits: Limits,
}

impl ReportedSnapshotBuilder {
    /// Reads the manifest and begins hashing the selected graph.
    ///
    /// # Errors
    /// Returns a snapshot load error if the manifest is unsupported or malformed.
    pub fn begin(manifest: &[u8], limits: Limits) -> Result<Self, LoadError> {
        let graph = SnapshotBuilder::begin(manifest, limits)?.in_table_order(GRAPH_TABLES);
        let mut digest = Sha256::new();
        feed_graph_member(GRAPH_NAMES[0], Some(manifest), |bytes| digest.update(bytes));
        Ok(Self {
            graph,
            digest,
            total_bytes: manifest.len(),
            limits,
        })
    }

    /// Reads the next graph member in identity order. A missing optional member is distinct from
    /// a present empty member.
    ///
    /// # Errors
    /// Returns a snapshot load error if the table is out of order, invalid or exceeds a limit.
    pub fn read_table(&mut self, table: Table, bytes: Option<&[u8]>) -> Result<(), LoadError> {
        let input = bytes.unwrap_or_default();
        self.graph.read_table(table, input)?;
        self.total_bytes += input.len();
        feed_graph_member(table.file_name(), bytes, |frame| self.digest.update(frame));
        Ok(())
    }

    /// Publishes a validated snapshot with any optional policy attachment.
    ///
    /// # Errors
    /// Returns a snapshot load error for an invalid graph. Invalid policy evidence leaves the
    /// snapshot available and supplies a policy status.
    pub fn finish(self, attachment: PolicyAttachment<'_>) -> Result<ReportedSnapshot, LoadError> {
        self.finish_with_identity(attachment)
            .map(|(snapshot, _)| snapshot)
    }

    /// Publishes the graph and returns the exact member identity used to check its policy.
    ///
    /// # Errors
    /// Returns a snapshot load error for an invalid graph.
    pub fn finish_with_identity(
        self,
        attachment: PolicyAttachment<'_>,
    ) -> Result<(ReportedSnapshot, String), LoadError> {
        let snapshot = self.graph.finish()?;
        let identity = digest_label("sha256:", self.digest);
        let policy = verify_policy(
            &snapshot,
            &identity,
            attachment,
            self.total_bytes,
            self.limits,
        );
        Ok((ReportedSnapshot { snapshot, policy }, identity))
    }
}

#[derive(Debug)]
pub struct ReportedSnapshot {
    snapshot: SnapshotModel,
    policy: Result<Option<wire::Report>, PolicyReportError>,
}

impl ReportedSnapshot {
    /// Returns the report's counting basis when the selected verified rule records it.
    #[must_use]
    pub fn policy_count_basis(&self, name: &str) -> Option<PolicyCountBasis<'_>> {
        let rule = self.policy.as_ref().ok()?.as_ref()?.rule(name)?;
        let relations = rule.relations.as_deref()?;
        if relations.is_empty() {
            return None;
        }
        Some(PolicyCountBasis {
            relations,
            reference_site: rule.reference_site?,
            target_placement: rule.target_placement?,
            group_by: rule.group_by?,
            exclude_tests: rule.exclude_tests?,
            test_entity_and_ancestors: rule.test_entity_and_ancestors?,
        })
    }

    #[must_use]
    pub const fn snapshot(&self) -> &SnapshotModel {
        &self.snapshot
    }

    #[must_use]
    pub const fn policy_availability(&self) -> PolicyAvailability {
        match &self.policy {
            Ok(None) => PolicyAvailability::Absent,
            Ok(Some(_)) => PolicyAvailability::Verified,
            Err(error) => PolicyAvailability::Unavailable(*error),
        }
    }

    /// Names the rules available from the verified attachment.
    pub fn policy_rule_names(&self) -> impl Iterator<Item = &str> {
        self.policy
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .into_iter()
            .flat_map(|report| report.rules.iter().map(|rule| rule.name.as_str()))
    }

    /// What a declared module is responsible for, in the words of the verified policy.
    #[must_use]
    pub fn module_description(&self, name: &str) -> Option<&str> {
        let report = self.policy.as_ref().ok()?.as_ref()?;
        let module = report.modules.iter().find(|module| module.name == name)?;
        module.description.as_deref()
    }

    /// Builds a Summary with the file membership and test classification of a verified rule.
    ///
    /// # Errors
    /// Returns an error if the selected rule is unknown in a verified report or its facts cannot
    /// be placed. Without a verified report, the Summary uses the snapshot's own evidence.
    pub fn summary(&self, name: &str) -> Result<Summary<'_>, SummaryError> {
        let Ok(Some(report)) = &self.policy else {
            return self.snapshot.summary(SummaryOptions::default());
        };
        let rule = report.rule(name).ok_or(SummaryError::UnknownPolicyRule)?;
        let policy_files: Vec<_> = self
            .snapshot
            .tables
            .files
            .iter()
            .map(|file| file.path.as_str())
            .filter(|path| rule.coverage.includes(path))
            .collect();
        let members: Vec<Vec<_>> = report
            .modules
            .iter()
            .map(|module| {
                policy_files
                    .iter()
                    .copied()
                    .filter(|path| module.includes(path))
                    .collect()
            })
            .collect();
        let declarations: Vec<_> = report
            .modules
            .iter()
            .map(|module| module.declaration(&rule.coverage))
            .collect();
        let modules: Vec<_> = report
            .modules
            .iter()
            .zip(&members)
            .zip(&declarations)
            .map(|((module, files), declaration)| PolicyModule {
                name: &module.name,
                files,
                declaration,
            })
            .collect();
        let paths: Option<Vec<_>> = rule
            .test_file_paths
            .as_ref()
            .map(|paths| paths.iter().map(String::as_str).collect());
        let test_files =
            rule.test_site_pattern
                .as_deref()
                .zip(paths.as_deref())
                .map(|(pattern, files)| PolicyTestFiles {
                    rule: &rule.name,
                    pattern,
                    files,
                });
        self.snapshot.summary(SummaryOptions {
            modules: &modules,
            test_files,
        })
    }

    /// Visits the named rule's typed evidence when the report has passed identity verification.
    ///
    /// Report views borrow short-lived row slices. Convert the requested page to owned data
    /// inside the visitor before passing it to another boundary.
    pub fn with_policy_rule<T>(
        &self,
        name: &str,
        visit: impl FnOnce(PolicyRule<'_>) -> T,
    ) -> Option<T> {
        let report = self.policy.as_ref().ok()?.as_ref()?;
        let rule = report.rule(name)?;
        Some(rule.visit(&report.policy_id, visit))
    }
}

fn verify_policy(
    snapshot: &SnapshotModel,
    snapshot_id: &str,
    attachment: PolicyAttachment<'_>,
    graph_bytes: usize,
    limits: Limits,
) -> Result<Option<wire::Report>, PolicyReportError> {
    if matches!(
        attachment,
        PolicyAttachment {
            descriptor: None,
            report: None,
            policy: None
        }
    ) {
        return Ok(None);
    }
    let (Some(descriptor), Some(report), Some(policy)) =
        (attachment.descriptor, attachment.report, attachment.policy)
    else {
        return Err(PolicyReportError::PartialAttachment);
    };
    if descriptor.len() > limits.table_bytes.min(MAX_DESCRIPTOR as usize)
        || report.len() > limits.table_bytes.min(MAX_STRUCTURE_REPORT as usize)
        || policy.len() > limits.table_bytes.min(MAX_STRUCTURE_POLICY as usize)
        || [graph_bytes, descriptor.len(), report.len(), policy.len()]
            .into_iter()
            .try_fold(0usize, usize::checked_add)
            .is_none_or(|total| total > limits.snapshot_bytes)
    {
        return Err(PolicyReportError::ByteLimit);
    }
    let manifest = snapshot.manifest();
    let profile = if manifest.is_composite() {
        SnapshotBundleProfile::Composite
    } else {
        SnapshotBundleProfile::Legacy
    };
    if profile.check_structure(descriptor).is_err() {
        return Err(PolicyReportError::UnsupportedDescriptor);
    }
    let report: wire::Report =
        serde_json::from_slice(report).map_err(|_| PolicyReportError::InvalidReport)?;
    let schema = match report.format_version {
        3 => Some("0.3"),
        4 => Some("0.4"),
        _ => None,
    };
    if profile.structure_descriptor(report.format_version) != Some(descriptor)
        || schema.is_some() && report.schema.as_deref() != schema
    {
        return Err(PolicyReportError::UnsupportedVersion);
    }
    if report.rules.iter().any(wire::Rule::refuses_cycles) != (report.format_version == 4) {
        return Err(PolicyReportError::InvalidReport);
    }
    let input = &report.inputs.current;
    if input.snapshot_id != snapshot_id
        || input.schema != manifest.schema
        || input.tool != manifest.tool
        || input.scopes != manifest.scopes
    {
        return Err(PolicyReportError::SnapshotMismatch);
    }
    let mut policy_digest = Sha256::new();
    policy_digest.update(policy);
    if report.policy_id != digest_label("sha256:", policy_digest) {
        return Err(PolicyReportError::PolicyMismatch);
    }
    let mut names = BTreeSet::new();
    if report
        .modules
        .iter()
        .any(|module| module.name.is_empty() || !names.insert(module.name.as_str()))
    {
        return Err(PolicyReportError::InvalidMembership);
    }
    names.clear();
    if report.rules.iter().any(|rule| {
        rule.name.is_empty()
            || !names.insert(rule.name.as_str())
            || !rule.valid_membership(snapshot)
    }) {
        return Err(PolicyReportError::InvalidMembership);
    }
    let valid = |rule: &wire::Rule| rule.valid_directions() && rule.valid_members();
    if !report.rules.iter().all(valid) {
        return Err(PolicyReportError::InvalidReport);
    }
    Ok(Some(report))
}
