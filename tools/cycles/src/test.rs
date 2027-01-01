use crate::{Repo, repository::Feature};
use clap::Args;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use time::{Date, OffsetDateTime};

#[derive(Args)]
pub struct Options {
    ids: Vec<String>,
    #[arg(long)]
    each: bool,
    #[arg(long = "runner")]
    runners: Vec<String>,
    #[arg(long,value_parser=crate::day)]
    date: Option<Date>,
}

pub fn run(repo: &Repo, o: Options) -> Result<Value, String> {
    let today = o.date.unwrap_or_else(|| OffsetDateTime::now_utc().date());
    for name in &o.runners {
        if !repo.runners.contains_key(name) {
            return Err(format!("unknown runner {name}"));
        }
    }
    let ids = crate::select(repo, &o.ids)?;
    let mut groups = BTreeMap::<&str, Vec<&str>>::new();
    let mut failed = BTreeSet::new();
    let mut failures = vec![];
    let keep = |runner: &str| o.runners.is_empty() || o.runners.iter().any(|s| s == runner);
    for id in &ids {
        if let Some(f) = &repo.entries[id] {
            for c in f.expectations.iter().filter(|c| keep(&c.runner)) {
                groups.entry(&c.runner).or_default().push(&c.case);
            }
        }
    }
    if !o.runners.is_empty() && groups.is_empty() {
        return Err("no cases selected by runner".into());
    }
    for (name, cases) in groups {
        let runner = &repo.runners[name];
        let mut batch = vec![];
        for case in cases {
            if o.each || repo.exceptions.contains_key(case) {
                failed.extend(runner.run(&[case])?)
            } else {
                batch.push(case)
            }
        }
        if !batch.is_empty() {
            failed.extend(runner.run(&batch)?)
        }
    }
    let mut features = vec![];
    for id in ids {
        let mut results = vec![];
        let entry = repo.entries[&id].as_ref();
        for c in entry
            .into_iter()
            .flat_map(|f| &f.expectations)
            .filter(|c| keep(&c.runner))
        {
            let label = match (repo.exceptions.get(&c.case), failed.contains(&c.case)) {
                (Some(end), _)
                    if *end < today
                        || repo
                            .max_days
                            .is_some_and(|days| (*end - today).whole_days() > i64::from(days)) =>
                {
                    failures.push(format!("{id}: {} exception outside date range", c.case));
                    if failed.contains(&c.case) {
                        "failed"
                    } else {
                        "passed"
                    }
                }
                (Some(_), true) => "excepted",
                (Some(_), false) => {
                    failures.push(format!("{id}: remove passing exception {}", c.case));
                    "passed"
                }
                (None, true) => {
                    failures.push(format!("{id}: {} failed", c.case));
                    "failed"
                }
                (None, false) => "passed",
            };
            results.push(json!({"case":c.case,"runner":c.runner,"result":label}));
        }
        if results.is_empty() && !o.runners.is_empty() {
            continue;
        }
        features.push(json!({"id":id,"state":repo.state(&id),"hash":entry.map(Feature::hash),"target":repo.targets.get(&id).map(Feature::hash),"cases":results}));
    }
    Ok(
        json!({"result":if failures.is_empty(){"pass"}else{"fail"},"date":today.to_string(),"features":features,"failures":failures}),
    )
}
