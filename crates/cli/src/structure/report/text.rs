use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};

use serde::Serialize;

use super::check::RuleCheck;
use super::{
    Comparison, ConfigReport, Evidence, Held, Input, ModuleView, Report, SiteEvidence, Status,
    steps,
};
use crate::structure::evidence::{Direction, Notice};
use crate::structure::policy::{GroupBy, Kind};

impl Status {
    fn label(self) -> &'static str {
        match self {
            Self::NoObservedViolations => "no violations in observed scope",
            Self::Indeterminate => "indeterminate",
            Self::Violation => "observed violation",
        }
    }
}

impl ConfigReport<'_> {
    pub fn write_text(&self, mut out: impl Write) -> io::Result<()> {
        writeln!(
            out,
            "declared guidance for {} ({})",
            self.subject,
            enum_name(self.policy_scope)
        )?;
        for module in &self.modules {
            writeln!(out, "\nmodule {}", module.name)?;
            if let Some(description) = &module.description {
                writeln!(out, "{description}")?;
            }
            writeln!(out, "  declared paths: {}", module.paths.join(", "))?;
        }
        for rule in &self.rules {
            writeln!(out, "\n{} · {}", rule.name, enum_name(rule.group_by))?;
            match &rule.membership {
                None => writeln!(out, "  package membership requires a snapshot")?,
                Some(names) if names.is_empty() => writeln!(out, "  no declared membership")?,
                Some(names) => {
                    writeln!(
                        out,
                        "  membership: {}",
                        names.iter().copied().collect::<Vec<_>>().join(", ")
                    )?;
                }
            }
            match rule.kind {
                Kind::AllowedDependencies => {}
                Kind::NoCycles => writeln!(out, "  refuses every cycle")?,
                Kind::NoCycleRegression => {
                    writeln!(out, "  refuses more cycles than a previous snapshot has")?;
                }
            }
            write_allowed(&mut out, &rule.allowed, None)?;
        }
        Ok(())
    }
}

impl SiteEvidence<'_> {
    fn write_text(&self, out: &mut impl Write) -> io::Result<()> {
        for line in self.sites.chunk_by(|a, b| a == b) {
            write!(out, "      {}:{}", line[0].file, line[0].line)?;
            if line.len() > 1 {
                write!(out, " · {} sites", line.len())?;
            }
            writeln!(out)?;
        }
        let remaining = self.remaining_sites;
        if remaining > 0 {
            let plural = if remaining == 1 { "" } else { "s" };
            writeln!(out, "      {remaining} more site{plural}")?;
        }
        Ok(())
    }
}

pub(in crate::structure) fn write_text(report: &Report<'_>, mut out: impl Write) -> io::Result<()> {
    if let Some(module) = report.module {
        writeln!(out, "# {module}")?;
        write_modules(&report.modules, &mut out)?;
    }
    writeln!(out, "{}", report.status.label())?;
    if report.module.is_none() {
        for rule in report
            .rules
            .iter()
            .filter(|rule| !rule.violations.is_empty())
        {
            writeln!(out, "  rule {}", rule.name)?;
            for violation in &rule.violations {
                write_violation(&mut out, violation)?;
            }
        }
    }
    steps::write(&[report], &mut out)?;
    for (label, input) in std::iter::once(("current", &report.inputs.current)).chain(
        report
            .inputs
            .previous
            .iter()
            .map(|previous| ("previous", previous)),
    ) {
        input.write_text(label, report.module.is_some(), &mut out)?;
    }
    if let Some(check) = &report.check {
        writeln!(out, "  policy {}", check.policy_id)?;
    }
    for rule in &report.rules {
        let c = &rule.coverage;
        writeln!(out, "\n{} · {}", rule.name, rule.status.label())?;
        write!(
            out,
            "  scope {} · {} files, {} groups, {} observed pairs",
            c.include.join(", "),
            c.files,
            c.groups,
            c.observed_pairs
        )?;
        if let Some(excluded) = c.excluded_files {
            write!(out, ", {excluded} files outside scope")?;
        }
        writeln!(out)?;
        if !c.exclude.is_empty() {
            writeln!(out, "  excluded paths: {}", c.exclude.join(", "))?;
        }
        writeln!(
            out,
            "  {} violations, {} held pairs, {} gap rows",
            rule.violations.len(),
            c.held.count,
            c.gap_rows.values().sum::<usize>()
        )?;
        write_allowed(&mut out, &rule.allowed, rule.check.as_ref())?;
        if let Some(guidance) = &rule.guidance {
            writeln!(
                out,
                "  incoming dependencies (group-by {}, reference-site {}):",
                enum_name(guidance.group_by),
                enum_name(guidance.reference_site)
            )?;
            if guidance.incoming.is_empty() {
                writeln!(out, "    none")?;
            }
            for direction in &guidance.incoming {
                writeln!(out, "    {} -> {}", direction.from, direction.to)?;
                direction.locations.write_text(&mut out)?;
            }
            if guidance.remaining_incoming > 0 {
                writeln!(
                    out,
                    "    {} more incoming directions",
                    guidance.remaining_incoming
                )?;
            }
        }
        write_holds(&mut out, &c.held)?;
        write_notices(&mut out, "current", &c.notes)?;
        write_notices(&mut out, "previous", &c.previous)?;
        if let Some(comparison) = &rule.comparison {
            write_comparison(&mut out, comparison)?;
        }
        if report.module.is_some() {
            for violation in &rule.violations {
                write_violation(&mut out, violation)?;
            }
        }
    }
    Ok(())
}

fn write_modules(modules: &[ModuleView<'_>], out: &mut impl Write) -> io::Result<()> {
    for module in modules {
        writeln!(out, "\nmodule {}", module.name)?;
        if let Some(description) = module.description {
            writeln!(out, "{description}")?;
        }
        writeln!(out, "  declared paths: {}", module.paths.join(", "))?;
        writeln!(out, "  resolved files: {}", module.files.len())?;
        for file in &module.files {
            writeln!(out, "    {file}")?;
        }
    }
    Ok(())
}

impl Input<'_> {
    fn write_text(&self, label: &str, detailed: bool, out: &mut impl Write) -> io::Result<()> {
        writeln!(
            out,
            "{label}: snapshot {} · {} {}",
            self.schema, self.tool.name, self.tool.version
        )?;
        writeln!(out, "  snapshot id: {}", self.snapshot_id)?;
        for scope in self.scopes {
            writeln!(
                out,
                "  scope {} · base {} · syntax {}",
                scope.path,
                enum_name(scope.layers.base),
                enum_name(scope.layers.syntax)
            )?;
            if let Some(context) = &scope.context {
                writeln!(out, "    build {context}")?;
            }
            if detailed {
                if let Some(adapter) = &scope.adapter {
                    writeln!(out, "    adapter: {} {}", adapter.name, adapter.version)?;
                }
                for indexer in &scope.indexers {
                    writeln!(out, "    indexer: {} {}", indexer.name, indexer.version)?;
                }
                for build in &scope.builds {
                    if let Some(profile) = &build.profile {
                        writeln!(out, "    build {} · profile {profile}", build.id)?;
                    }
                }
            }
        }
        Ok(())
    }
}

fn write_allowed(
    out: &mut impl Write,
    directions: &[Direction<'_>],
    check: Option<&RuleCheck<'_>>,
) -> io::Result<()> {
    if let Some(check) = check {
        for row in &check.directions.declared {
            let direction = row.direction;
            let hold = if row.evidence_held {
                " · evidence held"
            } else {
                ""
            };
            writeln!(
                out,
                "  allowed {} -> {} ({}) · {} references, {} unresolved{}",
                direction.from,
                direction.to,
                direction.scope,
                row.count,
                row.unresolved_count,
                hold
            )?;
        }
        for row in check.directions.observed.iter().filter(|row| !row.declared) {
            let direction = row.direction;
            let hold = if row.evidence_held {
                " · evidence held"
            } else {
                ""
            };
            let label = if check.kind == Kind::AllowedDependencies {
                "uncovered"
            } else {
                "observed"
            };
            writeln!(
                out,
                "  {label} {} -> {} ({} {}) · {} references{}",
                direction.from, direction.to, direction.scope, row.kind, row.count, hold
            )?;
        }
        return Ok(());
    }
    for direction in directions {
        writeln!(
            out,
            "  allowed: {} -> {} ({})",
            direction.from, direction.to, direction.scope
        )?;
    }
    Ok(())
}

fn enum_name(value: impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        _ => unreachable!("a layer or gap name is a string"),
    }
}

fn write_holds(out: &mut impl Write, held: &Held<'_>) -> io::Result<()> {
    if held.count == 0 {
        return Ok(());
    }
    if held.scope {
        writeln!(out, "  held across scope")?;
    }
    for (label, names) in [
        ("held incident to", &held.incident),
        ("held outgoing from", &held.outgoing),
        ("holds shown for", &held.touching),
    ] {
        if !names.is_empty() {
            writeln!(out, "  {label}: {}", names.join(", "))?;
        }
    }
    if held.only_production {
        writeln!(out, "  holds apply to production references")?;
    }
    for (label, directions) in [
        ("held", &held.pairs),
        ("except", &held.except),
        ("held production only", &held.test_permitted),
    ] {
        for direction in directions {
            writeln!(out, "  {label}: {} -> {}", direction.from, direction.to)?;
        }
    }
    Ok(())
}

fn write_evidence(out: &mut impl Write, evidence: &Evidence<'_>) -> io::Result<()> {
    let d = evidence.direction;
    writeln!(out, "    {} -> {} ({})", d.from, d.to, d.scope)?;
    evidence.locations.write_text(out)
}

fn write_notices(out: &mut impl Write, side: &str, notes: &[Notice<'_>]) -> io::Result<()> {
    for notice in notes {
        write!(out, "  {side} {}", notice.reason)?;
        if let Some(gap) = notice.gap {
            write!(out, " ({})", enum_name(gap))?;
        }
        if let Some(layer) = notice.layer {
            write!(out, " {}", enum_name(layer))?;
        }
        if let Some(code) = notice.code {
            write!(out, " {code}")?;
        }
        if let Some(path) = notice.path {
            write!(out, " {path}")?;
        }
        if let Some(line) = notice.line {
            write!(out, ":{line}")?;
        }
        if !notice.groups.is_empty() {
            write!(out, " [{}]", notice.groups.join(", "))?;
        }
        if let Some(count) = notice.occurrences {
            let plural = if count == 1 { "" } else { "s" };
            write!(out, " · {count} occurrence{plural}")?;
        }
        writeln!(out)?;
    }
    Ok(())
}

fn write_comparison(out: &mut impl Write, comparison: &Comparison<'_>) -> io::Result<()> {
    let current = comparison.current;
    if let Some(old) = comparison.previous {
        writeln!(
            out,
            "  observed cyclic nodes {} -> {}, internal edges {} -> {}",
            old.nodes_in_cycles,
            current.nodes_in_cycles,
            old.edges_in_cycles,
            current.edges_in_cycles
        )?;
    } else {
        writeln!(
            out,
            "  observed cyclic nodes {}, internal edges {}",
            current.nodes_in_cycles, current.edges_in_cycles
        )?;
    }
    if let Some(reason) = comparison.reason {
        writeln!(out, "  {reason}")?;
    }
    for (label, components) in [
        ("added", &comparison.added_components),
        ("removed", &comparison.removed_components),
    ] {
        for members in components {
            writeln!(out, "  {label} observed component: {}", members.join(", "))?;
        }
    }
    Ok(())
}

fn write_members(out: &mut impl Write, kind: &str, members: &[&str]) -> io::Result<()> {
    const LIMIT: usize = 12;
    let shown = members[..members.len().min(LIMIT)].join(", ");
    write!(out, "  {kind} of {}: {shown}", members.len())?;
    match members.len().saturating_sub(LIMIT) {
        0 => writeln!(out),
        more => writeln!(out, " and {more} more"),
    }
}

fn write_violation(out: &mut impl Write, violation: &super::Violation<'_>) -> io::Result<()> {
    if violation.members.is_empty() {
        writeln!(out, "  {}", violation.kind)?;
    } else {
        write_members(out, violation.kind, &violation.members)?;
    }
    if violation.cycle.is_empty() {
        write_evidence(out, &violation.evidence)?;
    } else {
        for edge in &violation.cycle {
            write_evidence(out, edge)?;
        }
        if violation.remaining_cycle_edges > 0 {
            writeln!(
                out,
                "      {} more cycle edges",
                violation.remaining_cycle_edges
            )?;
        }
    }
    Ok(())
}

pub(in crate::structure) fn write_brief(
    report: &Report<'_>,
    mut out: impl Write,
) -> io::Result<()> {
    writeln!(out, "{}", report.status.label())?;
    steps::write(&[report], &mut out)?;
    for row in &report.rules {
        let coverage = &row.coverage;
        writeln!(
            out,
            "  rule {} · {} · {} files, {} outside scope, {} held pairs, {} gap rows",
            row.name,
            row.status.label(),
            coverage.files,
            coverage.excluded_files.unwrap_or(0),
            coverage.held.count,
            coverage.gap_rows.values().sum::<usize>()
        )?;
        for violation in &row.violations {
            write_violation(&mut out, violation)?;
        }
        if let Some(reason) = row.comparison.as_ref().and_then(|c| c.reason) {
            writeln!(out, "  {reason}")?;
        }
        if row.status == Status::Indeterminate || coverage.held.count > 0 {
            writeln!(out, "  Run without --brief for coverage and held evidence.")?;
        }
    }
    Ok(())
}

fn write_unobserved(
    review: &super::review::Review<'_>,
    brief: bool,
    mut out: impl Write,
) -> io::Result<()> {
    if review.unobserved.is_empty() {
        return Ok(());
    }
    writeln!(
        out,
        "  Source files not accounted for by this index ({})",
        review.unobserved.len()
    )?;
    let mut repeated = 0;
    for file in &review.unobserved {
        if brief && review.previously_unobserved.contains(file) {
            repeated += 1;
        } else {
            writeln!(out, "    {file}")?;
        }
    }
    if repeated > 0 {
        writeln!(
            out,
            "    {repeated} already listed in the previous snapshot · omit --brief to see all paths"
        )?;
    }
    writeln!(
        out,
        "  Check which build or project should include them. This list does not change the verdict."
    )
}

pub(in crate::structure) fn write_review(
    review: &super::review::Review<'_>,
    previous_id: Option<&str>,
    brief: bool,
    mut out: impl Write,
) -> io::Result<()> {
    use super::review::{FileStatus, Finding};
    writeln!(out, "review: {}", review.status.label())?;
    if let Some(id) = previous_id {
        writeln!(
            out,
            "previous policy {id} · permissions compared on the current snapshot"
        )?;
    }
    write_unobserved(review, brief, &mut out)?;
    for (file, state) in &review.required {
        let message = match state {
            FileStatus::NotIncluded => "not-included by policy",
            FileStatus::Excluded => "excluded by policy",
            FileStatus::TestExcluded => "excluded by all rules as a test file",
            FileStatus::NotIndexed => "not indexed in the current snapshot",
            FileStatus::Unconfirmed => {
                "indexing not confirmed by a language, definition or declaration"
            }
            FileStatus::Unplaced => "no observed group in an applicable rule",
            FileStatus::Placed => "indexed and placed",
        };
        writeln!(out, "  required {file} · {message}")?;
    }
    for (rule, finding) in &review.findings {
        write!(out, "  {rule} · ")?;
        match finding {
            Finding::Placement {
                reason,
                file,
                in_previous,
            } => {
                let origin = match in_previous {
                    Some(true) => " · path also indexed previously",
                    Some(false) => " · path absent from previous index",
                    None => "",
                };
                writeln!(out, "{reason} {file}{origin}")?;
            }
            Finding::RemovedRule => writeln!(out, "removed rule {rule} · comparison held")?,
            Finding::AddedRule => writeln!(out, "added rule")?,
            Finding::BasisChanged => writeln!(out, "basis changed · comparison held")?,
            Finding::UncertainPairs => {
                writeln!(out, "mutual pairs held · check baseline and coverage")?;
            }
            Finding::Pairs {
                count,
                lost,
                witnesses,
            } => {
                let plural = if *count == 1 { "" } else { "s" };
                write!(out, "{count} new mutually reachable pair{plural}")?;
                if *lost > 0 {
                    let plural = if *lost == 1 { "" } else { "s" };
                    write!(out, " · {lost} pair{plural} no longer observed")?;
                }
                writeln!(out)?;
                for witness in witnesses {
                    write_violation(&mut out, witness)?;
                }
            }
            Finding::Permission {
                direction: d,
                count,
                sites,
            } => {
                let label = if sites.is_none() {
                    "permission comparison held"
                } else {
                    "newly permitted"
                };
                writeln!(
                    out,
                    "{label} {} -> {} ({}) · {count} reference{}",
                    d.from,
                    d.to,
                    d.scope,
                    if *count == 1 { "" } else { "s" }
                )?;
                if let Some(locations) = sites {
                    locations.write_text(&mut out)?;
                }
            }
            Finding::Unused { direction: d } => writeln!(
                out,
                "new permission {} -> {} ({}) · no use observed",
                d.from, d.to, d.scope
            )?,
        }
    }
    write!(out, "\nordinary check: ")
}

// Group the displayed evidence, including site counts, by rule and by
// the builds that share it. Snapshot-specific row numbers are not shown.
fn write_findings(builds: &[super::BuildReport<'_>], out: &mut impl Write) -> io::Result<()> {
    let mut findings = BTreeMap::new();
    for build in builds {
        for rule in &build.report.rules {
            let mut record = |lines: Vec<u8>| {
                findings
                    .entry((rule.name, lines))
                    .or_insert_with(BTreeSet::new)
                    .insert(build.context);
            };
            for violation in &rule.violations {
                let mut lines = Vec::new();
                write_violation(&mut lines, violation)?;
                record(lines);
            }
            let c = &rule.coverage;
            let modules = rule
                .check
                .as_ref()
                .is_some_and(|check| check.group_by == GroupBy::Module);
            for (side, notes) in [("current", &c.notes), ("previous", &c.previous)] {
                for notice in notes
                    .iter()
                    .filter(|notice| notice.held || modules && notice.reason == "unassigned-file")
                {
                    let mut lines = Vec::new();
                    write_notices(&mut lines, side, std::slice::from_ref(notice))?;
                    record(lines);
                }
            }
        }
    }
    let mut groups = BTreeMap::new();
    for ((rule, lines), contexts) in findings {
        groups
            .entry((rule, contexts))
            .or_insert_with(Vec::new)
            .push(lines);
    }
    for ((rule, contexts), entries) in groups {
        write!(out, "\nrule {rule} · in ")?;
        if contexts.len() == builds.len() {
            writeln!(out, "all {} builds", builds.len())?;
        } else {
            for (i, context) in contexts.iter().enumerate() {
                if i > 0 {
                    write!(out, ", ")?;
                }
                write!(out, "{context}")?;
            }
            writeln!(out)?;
        }
        for lines in entries {
            out.write_all(&lines)?;
        }
    }
    Ok(())
}

pub(in crate::structure) fn write_builds(
    builds: &[super::BuildReport<'_>],
    status: Status,
    unused: &[(&str, Direction<'_>)],
    unreported: &[super::Unreported<'_>],
    mut out: impl Write,
) -> io::Result<()> {
    writeln!(out, "{} · {} builds", status.label(), builds.len())?;
    steps::write(
        &builds.iter().map(|build| &build.report).collect::<Vec<_>>(),
        &mut out,
    )?;
    write_findings(builds, &mut out)?;
    if !unreported.is_empty() {
        writeln!(
            out,
            "warning: different source inventories. Verify that the builds of each revision used the same source."
        )?;
        for row in unreported {
            let side = if row.previous { "previous" } else { "current" };
            writeln!(
                out,
                "  {side} {} neither indexed nor reported skipping {:?}",
                row.context, row.path
            )?;
        }
    }
    writeln!(out)?;
    for build in builds {
        for rule in &build.report.rules {
            let c = &rule.coverage;
            writeln!(
                out,
                "{} · {} · {} · {} files, {} observed pairs, {} held pairs",
                build.context,
                rule.name,
                rule.status.label(),
                c.files,
                c.observed_pairs,
                c.held.count
            )?;
            for note in c
                .notes
                .iter()
                .filter(|note| !note.held && note.code == Some("build-constraint"))
            {
                write_notices(&mut out, "current", std::slice::from_ref(note))?;
            }
            if let Some(comparison) = &rule.comparison {
                write_comparison(&mut out, comparison)?;
            }
        }
    }
    if !unused.is_empty() {
        writeln!(out, "\npermissions with no use observed in any build")?;
        for (rule, d) in unused {
            writeln!(out, "  {rule} · {} -> {} ({})", d.from, d.to, d.scope)?;
        }
    }
    Ok(())
}
