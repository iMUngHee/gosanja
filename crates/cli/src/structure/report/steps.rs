//! What a reader can do about a held judgment or a cycle.

use std::collections::BTreeSet;
use std::io::{self, Write};

use gosanja_schema::snapshot::{Layer, LayerState};

use super::{Input, Report, Status};
use crate::structure::evidence::Notice;

/// Writes how to look into a refused cycle, and how to remove the holds that another index or a
/// policy setting removes. Any other hold, such as a file that could not be read, has only its
/// notice.
pub(super) fn write<'a>(reports: &[&'a Report<'a>], out: &mut impl Write) -> io::Result<()> {
    let mut knots = BTreeSet::new();
    let mut alone = BTreeSet::new();
    let mut places = BTreeSet::new();
    let mut older_places = BTreeSet::new();
    let mut layers = BTreeSet::new();
    let mut older_layers = BTreeSet::new();
    for report in reports {
        for rule in &report.rules {
            if rule.violations.iter().any(|v| !v.members.is_empty()) {
                knots.insert(rule.name);
            }
            if rule.status != Status::Indeterminate {
                continue;
            }
            if rule
                .comparison
                .as_ref()
                .is_some_and(|comparison| comparison.previous.is_none())
            {
                alone.insert(rule.name);
            }
            let coverage = &rule.coverage;
            places.extend(other_builds(&coverage.notes));
            older_places.extend(other_builds(&coverage.previous));
            layers.extend(not_requested(&coverage.notes, &report.inputs.current));
            if let Some(previous) = &report.inputs.previous {
                older_layers.extend(not_requested(&coverage.previous, previous));
            }
        }
    }
    for rule in knots {
        writeln!(
            out,
            "  rule {rule} refuses cycles\n    To see which single directions split one, run \
             gosanja structure cycles with --rule."
        )?;
    }
    for rule in alone {
        writeln!(
            out,
            "  rule {rule} compares two revisions\n    For each build, pass its snapshot of the \
             earlier one with --previous."
        )?;
    }
    if places.is_empty() {
        write_places(&older_places, " of the previous revision", reports, out)?;
    } else {
        write_places(&places, "", reports, out)?;
    }
    write_layers(&layers, "snapshot", "Index", out)?;
    write_layers(
        &older_layers,
        "previous snapshot",
        "Index that revision",
        out,
    )
}

/// The places that the language leaves out of the build and that hold a judgment.
fn other_builds<'a>(notes: &[Notice<'a>]) -> impl Iterator<Item = (&'a str, Option<u64>)> {
    notes
        .iter()
        .filter(|note| note.held && note.code == Some("build-constraint"))
        .filter_map(|note| Some((note.path?, note.line)))
}

fn write_places(
    places: &BTreeSet<(&str, Option<u64>)>,
    revision: &str,
    reports: &[&Report<'_>],
    out: &mut impl Write,
) -> io::Result<()> {
    let Some((path, line)) = places.first() else {
        return Ok(());
    };
    let (are, such_as) = if places.len() == 1 {
        ("place is", ":")
    } else {
        ("places are", ", such as")
    };
    let builds = if reports.len() == 1 {
        "not in this build"
    } else {
        "in none of these builds"
    };
    write!(out, "  {} {are} {builds}{revision}{such_as} ", places.len())?;
    match line {
        Some(line) => writeln!(out, "{path}:{line}")?,
        None => writeln!(out, "{path}")?,
    }
    if reports
        .iter()
        .all(|report| takes_another_build(&report.inputs.current))
    {
        writeln!(
            out,
            "    If another build has what is missing, index that one too (gosanja index --target, \
             or --features where the adapter offers it) and add it (gosanja structure check --also)."
        )?;
        if reports
            .iter()
            .any(|report| report.inputs.previous.is_some())
        {
            writeln!(
                out,
                "    With --previous, add that build of the previous revision too."
            )?;
        }
    }
    writeln!(
        out,
        "    To judge only the builds given here, set selected-builds-only = true in the policy's \
         [scope]."
    )
}

/// Whether `--also` can stand beside this snapshot.
fn takes_another_build(input: &Input<'_>) -> bool {
    matches!(input.scopes, [scope]
        if scope.id.is_none() && scope.adapter.is_some() && scope.context.is_some())
}

fn write_layers(
    layers: &BTreeSet<Layer>,
    snapshot: &str,
    index: &str,
    out: &mut impl Write,
) -> io::Result<()> {
    if layers.is_empty() {
        return Ok(());
    }
    let (names, plural) = match (
        layers.contains(&Layer::Syntax),
        layers.contains(&Layer::Build),
    ) {
        (true, true) => ("syntax and build", "s"),
        (true, false) => ("syntax", ""),
        _ => ("build", ""),
    };
    writeln!(
        out,
        "  the rules need the {names} layer{plural}, which the {snapshot} was made without\n    \
         {index} again with --layers base,syntax,build."
    )
}

/// The layers that a rule needs and that the caller of `gosanja index` left out.
fn not_requested(notes: &[Notice<'_>], input: &Input<'_>) -> impl Iterator<Item = Layer> {
    notes
        .iter()
        .filter(|note| note.reason == "required-layer-unavailable")
        .filter_map(|note| {
            let scope = input.scopes.iter().find(|scope| {
                scope.id.as_deref() == note.scope_id && Some(scope.path.as_str()) == note.path
            })?;
            // Without a layer the notice names the scope, for its base layer or for the syntax
            // layer. Only the second can be missing beside a base layer that is present.
            let layer = note.layer.unwrap_or(Layer::Syntax);
            let state = match layer {
                Layer::Syntax => scope.layers.syntax,
                Layer::Build => scope.layers.build,
                _ => return None,
            };
            (scope.layers.base == LayerState::Present && state == LayerState::NotRequested)
                .then_some(layer)
        })
}
