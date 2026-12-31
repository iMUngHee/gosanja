use std::collections::BTreeSet;

use gosanja_schema::compat::{self, Acceptance, Refusal, RowVerdict, Version};
use gosanja_schema::snapshot::{FORMAT, Manifest, accept_version, split_scoped_key};
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::{Checks, Diagnostic, ReadSnapshot};
use crate::schemas::{self, Fit, Schema, validator};
use crate::write::{self, SnapshotFiles};

/// The first way `value` fails `schema`, if it does.
fn first_error(schema: Schema, value: &serde_json::Value) -> Option<String> {
    validator(schema)
        .iter_errors(value)
        .next()
        .map(|e| format!("{e} at {}", e.instance_path()))
}

pub(crate) fn read_manifest(
    files: &SnapshotFiles,
    reader: Version,
) -> Result<(ReadSnapshot, Acceptance), Refusal> {
    let mut out = ReadSnapshot::default();
    let mut acceptance = Acceptance::Full;
    match files.manifest.as_deref() {
        None => out.diag("manifest.json", None, "missing-file", "the file is absent"),
        Some(bytes) => match serde_json::from_slice::<serde_json::Value>(bytes) {
            Err(e) => out.diag("manifest.json", None, "malformed-row", e.to_string()),
            Ok(value) => {
                match value["schema"].as_str().map(str::parse::<Version>) {
                    Some(Ok(writer)) => acceptance = accept_version(reader, writer)?,
                    _ => out.diag("manifest.json", None, "malformed-row", "no valid `schema`"),
                }
                if acceptance == Acceptance::Full
                    && let Some(error) = first_error(Schema::SnapshotManifest, &value)
                {
                    out.diag("manifest.json", None, "schema", error);
                }
                match serde_json::from_value::<Manifest>(value) {
                    Ok(manifest) => out.manifest = Some(manifest),
                    Err(e) => out.diag("manifest.json", None, "malformed-row", e.to_string()),
                }
            }
        },
    }
    Ok((out, acceptance))
}

pub(crate) fn read_tables(
    mut out: ReadSnapshot,
    files: &SnapshotFiles,
    acceptance: Acceptance,
) -> ReadSnapshot {
    for (name, error) in &files.unreadable {
        out.diag(name, None, "unreadable", error.clone());
    }
    out.files = out.table(
        "files.jsonl",
        Schema::File,
        false,
        files.files.as_deref(),
        acceptance,
    );
    out.entities = out.table(
        "entities.jsonl",
        Schema::Entity,
        true,
        files.entities.as_deref(),
        acceptance,
    );
    out.externals = out.table(
        "externals.jsonl",
        Schema::External,
        true,
        files.externals.as_deref(),
        acceptance,
    );
    out.relations = out.table(
        "relations.jsonl",
        Schema::Relation,
        false,
        files.relations.as_deref(),
        acceptance,
    );
    out.syntax = out.table(
        "syntax.jsonl",
        Schema::Syntax,
        false,
        files.syntax.as_deref(),
        acceptance,
    );
    out.targets = out.table(
        "targets.jsonl",
        Schema::Target,
        false,
        files.targets.as_deref(),
        acceptance,
    );
    out.gaps = out.table(
        "gaps.jsonl",
        Schema::Gap,
        false,
        files.gaps.as_deref(),
        acceptance,
    );
    out.skip_dependents();
    out
}

impl ReadSnapshot {
    fn diag(
        &mut self,
        file: &'static str,
        line: Option<usize>,
        code: &'static str,
        detail: impl Into<String>,
    ) {
        self.diagnostics.push(Diagnostic {
            file,
            line,
            code,
            detail: detail.into(),
        });
    }

    /// Reads one table. `names_rows` says whether a row's `key` is the key of that row, as in
    /// `entities.jsonl` and `externals.jsonl`, rather than a reference to another row.
    fn table<T: DeserializeOwned>(
        &mut self,
        name: &'static str,
        schema: Schema,
        names_rows: bool,
        bytes: Option<&[u8]>,
        acceptance: Acceptance,
    ) -> Vec<(usize, T)> {
        let Some(bytes) = bytes else {
            if !self.diagnostics.iter().any(|d| d.file == name) {
                self.diag(name, None, "missing-file", "the file is absent");
            }
            return Vec::new();
        };
        let Ok(text) = std::str::from_utf8(bytes) else {
            self.diag(name, None, "not-json-lines", "the file is not UTF-8");
            return Vec::new();
        };
        if !text.is_empty() && !text.ends_with('\n') {
            self.diag(name, None, "not-json-lines", "the last line has no newline");
        }
        let mut rows = Vec::new();
        let composite = self.is_composite();
        for (i, line) in text.lines().enumerate() {
            let at = Some(i + 1);
            if line.is_empty() {
                self.diag(name, at, "not-json-lines", "blank line");
                continue;
            }
            let value = serde_json::from_str::<serde_json::Value>(line);
            let parsed = value
                .as_ref()
                .map_err(ToString::to_string)
                .and_then(|v| T::deserialize(v).map_err(|e| e.to_string()));
            // The schema alone decides whether a row fails only because of values from a newer
            // minor (spec/README.md, rule 5); every closed field counts.
            let fit = value.as_ref().ok().map(|row| {
                if composite {
                    schemas::fit(schema, row)
                } else {
                    fit_legacy(schema, row)
                }
            });
            let unknown = fit == Some(Fit::UnknownValueOnly);
            let schema_error = match fit {
                Some(Fit::Invalid(error)) => Some(error),
                _ => None,
            };
            let well_formed = parsed.is_ok() && schema_error.is_none();
            match compat::classify_row(acceptance, well_formed, unknown) {
                RowVerdict::Keep => rows.extend(parsed.ok().map(|row| (i + 1, row))),
                RowVerdict::Skip => {
                    self.skipped += 1;
                    // Only entity and external keys are targets others depend on; a syntax
                    // row's `key` names the entity it describes, which stays.
                    if names_rows
                        && let Ok(serde_json::Value::Object(row)) = &value
                        && let Some(serde_json::Value::String(key)) = row.get("key")
                    {
                        self.skipped_keys.insert(key.clone());
                    }
                }
                RowVerdict::Malformed => {
                    let (code, detail) = match (parsed, schema_error) {
                        (Err(e), _) => ("malformed-row", e),
                        (Ok(_), Some(e)) => ("schema", e),
                        (Ok(_), None) => (
                            "unknown-value",
                            "a value this schema version does not define".to_owned(),
                        ),
                    };
                    self.diag(name, at, code, detail);
                }
            }
        }
        rows
    }

    /// Rule 4: a row that depends on a skipped row is skipped too, so no key dangles. Only
    /// keys that were actually skipped count; any other dangling key is left for the
    /// validator to report.
    fn skip_dependents(&mut self) {
        // A pass that skips nothing ends the loop and every other pass skips at least one
        // entity, so one pass more than there are entities always reaches that end.
        for _ in 0..=self.entities.len() {
            let skipped = &mut self.skipped_keys;
            let before = self.entities.len();
            self.entities.retain(|(_, e)| {
                let depends = [&e.parent, &e.member_of]
                    .into_iter()
                    .flatten()
                    .any(|k| skipped.contains(k));
                if depends {
                    skipped.insert(e.key.clone());
                }
                !depends
            });
            self.skipped += (before - self.entities.len()) as u64;
            if before == self.entities.len() {
                break;
            }
        }
        let skipped = &self.skipped_keys;
        let before = self.relations.len() + self.syntax.len() + self.gaps.len();
        self.relations
            .retain(|(_, r)| !skipped.contains(&r.from) && !skipped.contains(&r.to));
        self.syntax.retain(|(_, row)| !skipped.contains(&row.key));
        self.gaps
            .retain(|(_, g)| !g.keys.iter().flatten().any(|k| skipped.contains(k)));
        let after = self.relations.len() + self.syntax.len() + self.gaps.len();
        self.skipped += (before - after) as u64;
    }
}

/// Fields and variants introduced by composition belong to the new profile only.
fn fit_legacy(schema: Schema, row: &Value) -> Fit {
    let framed = |value: &Value| {
        value
            .as_str()
            .and_then(split_scoped_key)
            .is_some_and(|(id, _)| id.contains('@'))
    };
    let (keys, multiple) = match schema {
        Schema::File => (&[][..], "targets"),
        Schema::Entity => (&["key", "parent", "member_of"][..], ""),
        Schema::Relation => (&["from", "to"][..], ""),
        Schema::Target => (&["key", "entity"][..], ""),
        Schema::Gap => (&["target"][..], "keys"),
        _ => (&["key"][..], ""),
    };
    let has_frame = keys.iter().filter_map(|name| row.get(*name)).any(framed)
        || row
            .get(multiple)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .any(framed);
    let composite_fields = match schema {
        Schema::File => row.get("scope").is_some(),
        Schema::Relation => row.get("observed_symbol").is_some(),
        Schema::Gap => {
            let gap = row["gap"].as_str();
            matches!(gap, Some("scope-unavailable" | "ambiguous-scope-reference"))
                || row["detail"].as_str() == Some("base-unavailable")
                || row.get("scope").is_some()
                    && matches!(
                        gap,
                        Some(
                            "unresolved-root"
                                | "unknown-file"
                                | "ambiguous-impl"
                                | "unresolved-module"
                        )
                    )
        }
        _ => false,
    };
    if has_frame || composite_fields {
        Fit::Invalid("composite fields require snapshot schema 0.10 or 0.12".into())
    } else {
        schemas::fit(schema, row)
    }
}

/// What a table's order requires besides sorting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Order {
    /// Every row has its own key.
    UniqueKey,
    /// No row appears twice, as no relation does.
    DistinctRows,
    /// Equal rows may repeat, as gaps may.
    Repeatable,
}

impl Checks {
    pub(super) fn manifest(&mut self, snap: &ReadSnapshot) {
        let Some(manifest) = &snap.manifest else {
            return;
        };
        let mut wrong = |code, detail: String| {
            self.diagnostics.push(Diagnostic {
                file: "manifest.json",
                line: None,
                code,
                detail,
            });
        };
        if manifest.format != FORMAT {
            wrong("wrong-format", format!("`format` is {:?}", manifest.format));
        }
        for scope in &manifest.scopes {
            if let Some(context) = scope.context.as_ref().filter(|c| !c.features.is_sorted()) {
                wrong(
                    "unsorted-features",
                    format!(
                        "the features of the build of scope {} are {:?}",
                        scope.identity(),
                        context.features
                    ),
                );
            }
        }
        let c = manifest.counts;
        let counted = [
            ("files", c.files, snap.files.len()),
            ("entities", c.entities, snap.entities.len()),
            ("externals", c.externals, snap.externals.len()),
            ("relations", c.relations, snap.relations.len()),
            ("syntax", c.syntax, snap.syntax.len()),
            ("gaps", c.gaps, snap.gaps.len()),
            ("targets", c.targets, snap.targets.len()),
        ];
        for (name, stated, actual) in counted {
            if stated != actual as u64 {
                wrong(
                    "count-mismatch",
                    format!("`counts.{name}` is {stated}, the file has {actual} rows"),
                );
            }
        }
    }

    /// Rows are in the documented order and keys are unique.
    pub(super) fn order(&mut self, files: &SnapshotFiles, snap: &ReadSnapshot) {
        let lines = |bytes: Option<&Vec<u8>>| -> Vec<String> {
            bytes
                .and_then(|b| std::str::from_utf8(b).ok())
                .map(|t| t.lines().map(str::to_owned).collect())
                .unwrap_or_default()
        };
        let file_text = lines(files.files.as_ref());
        self.sorted(
            "files.jsonl",
            &snap.files,
            &file_text,
            |r| vec![Some(r.path.clone())],
            Order::UniqueKey,
        );
        let text = lines(files.entities.as_ref());
        self.sorted(
            "entities.jsonl",
            &snap.entities,
            &text,
            |r| vec![Some(r.key.clone())],
            Order::UniqueKey,
        );
        let text = lines(files.externals.as_ref());
        self.sorted(
            "externals.jsonl",
            &snap.externals,
            &text,
            |r| vec![Some(r.key.clone())],
            Order::UniqueKey,
        );
        let text = lines(files.relations.as_ref());
        self.sorted(
            "relations.jsonl",
            &snap.relations,
            &text,
            write::relation_order,
            Order::DistinctRows,
        );
        let text = lines(files.syntax.as_ref());
        self.sorted(
            "syntax.jsonl",
            &snap.syntax,
            &text,
            |r| vec![Some(r.key.clone())],
            Order::UniqueKey,
        );
        let text = lines(files.targets.as_ref());
        self.sorted(
            "targets.jsonl",
            &snap.targets,
            &text,
            |r| (snap.is_composite().then(|| r.scope.clone()), r.key.clone()),
            Order::UniqueKey,
        );
        let text = lines(files.gaps.as_ref());
        self.sorted(
            "gaps.jsonl",
            &snap.gaps,
            &text,
            |r| {
                (
                    write::gap_order(r),
                    snap.is_composite().then(|| r.scope.clone()).flatten(),
                )
            },
            Order::Repeatable,
        );
        let entities: BTreeSet<&str> = snap.entities.iter().map(|(_, e)| e.key.as_str()).collect();
        for (line, external) in &snap.externals {
            if entities.contains(external.key.as_str()) {
                self.diag(
                    "externals.jsonl",
                    *line,
                    "duplicate-key",
                    format!("{} is also an entity", external.key),
                );
            }
        }
    }

    fn sorted<T, K: Ord>(
        &mut self,
        name: &'static str,
        rows: &[(usize, T)],
        text: &[String],
        key: impl Fn(&T) -> K,
        order: Order,
    ) {
        let keyed: Vec<(K, &str, usize)> = rows
            .iter()
            .map(|(line, row)| {
                (
                    key(row),
                    text.get(line - 1).map_or("", String::as_str),
                    *line,
                )
            })
            .collect();
        for pair in keyed.windows(2) {
            let ((ka, la, _), (kb, lb, line)) = (&pair[0], &pair[1]);
            if order == Order::UniqueKey && ka == kb {
                self.diag(
                    name,
                    *line,
                    "duplicate-key",
                    "the key of the previous row again".to_owned(),
                );
            } else if order == Order::DistinctRows && (ka, la) == (kb, lb) {
                self.diag(
                    name,
                    *line,
                    "duplicate-row",
                    "the previous row again".to_owned(),
                );
            } else if (ka, la) > (kb, lb) {
                self.diag(
                    name,
                    *line,
                    "unsorted",
                    "the row sorts before the previous one".to_owned(),
                );
            }
        }
    }
}
