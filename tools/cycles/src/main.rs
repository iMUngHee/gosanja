//! Review a checked-out set of feature contracts and run its Rust examples.
mod contract;
mod repository;
mod runner;
mod test;
use clap::{Parser, Subcommand, ValueEnum};
use repository::Repo;
use serde_json::{Value, json};
use std::process::ExitCode;
use time::Date;

#[derive(Parser)]
#[command(about = "Check the repository's Cycles contracts from its root")]
struct Cli {
    #[arg(long,global=true,value_enum,default_value_t=Format::Text)]
    format: Format,
    #[command(subcommand)]
    cmd: Action,
}
#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Text,
    Json,
}
#[derive(Subcommand)]
enum Action {
    /// Check contracts, runner declarations, ownership and links without executing tests.
    Check,
    /// Show contract digests.
    Hash {
        #[arg(long)]
        pending: bool,
        ids: Vec<String>,
    },
    /// List related features in each direction.
    Relate { id: String },
    /// Run the exact required Rust cases.
    Test(test::Options),
}
fn day(s: &str) -> Result<Date, String> {
    Date::parse(s, time::macros::format_description!("[year]-[month]-[day]"))
        .map_err(|_| format!("invalid date {s}"))
}
fn select(repo: &Repo, ids: &[String]) -> Result<Vec<String>, String> {
    for id in ids {
        if !repo.entries.contains_key(id) {
            return Err(format!("unknown ID {id}"));
        }
    }
    Ok(repo
        .entries
        .keys()
        .filter(|id| ids.is_empty() || ids.contains(id))
        .cloned()
        .collect())
}
fn related(repo: &Repo, id: &str) -> Result<Value, String> {
    let entry = repo
        .entries
        .get(id)
        .ok_or_else(|| format!("unknown ID {id}"))?;
    let state = |n: &String| json!({"id":n,"state":repo.state(n)});
    let outgoing: Vec<_> = entry.iter().flat_map(|f| &f.related).map(state).collect();
    let incoming: Vec<_> = repo
        .entries
        .values()
        .flatten()
        .filter(|f| f.related.iter().any(|i| i == id))
        .map(|f| state(&f.id))
        .collect();
    Ok(json!({"id":id,"state":repo.state(id),"related":outgoing,"referencedBy":incoming}))
}
fn run(action: Action) -> Result<Value, String> {
    let repo = Repo::read()?;
    if !repo.problems.is_empty() || matches!(action, Action::Check) {
        return Ok(
            json!({"result":if repo.problems.is_empty(){"pass"}else{"fail"},"features":repo.entries.len(),"problems":repo.problems}),
        );
    }
    match action {
        Action::Check => unreachable!(),
        Action::Relate { id } => related(&repo, &id),
        Action::Hash { pending, ids } => {
            let ids = select(&repo, &ids)?;
            let features: Vec<_> = ids
                .iter()
                .filter_map(|id| {
                    if pending {
                        repo.targets.get(id)
                    } else {
                        repo.entries[id].as_ref()
                    }
                })
                .map(|f| json!({"id":f.id,"hash":f.hash()}))
                .collect();
            let mut report = json!({"features":features});
            if pending {
                report["retire"] = json!(
                    ids.iter()
                        .filter(|i| repo.retiring.contains(*i))
                        .collect::<Vec<_>>()
                )
            }
            Ok(report)
        }
        Action::Test(options) => test::run(&repo, options),
    }
}
fn print_text(out: &Value) {
    if let Some(n) = out["features"].as_u64() {
        println!("{}: {n} features", out["result"].as_str().unwrap());
        for issue in out["problems"].as_array().unwrap() {
            println!("{}", issue.as_str().unwrap())
        }
    } else if let Some(id) = out["id"].as_str() {
        println!("{id}  {}", out["state"].as_str().unwrap());
        for (key, label) in [
            ("related", "Fs this F references"),
            ("referencedBy", "Fs that reference this F"),
        ] {
            println!("{label}");
            let links = out[key].as_array().unwrap();
            if links.is_empty() {
                println!("  none");
            }
            for link in links {
                println!(
                    "  {}  {}",
                    link["id"].as_str().unwrap(),
                    link["state"].as_str().unwrap()
                )
            }
        }
    } else {
        for row in out["features"].as_array().unwrap() {
            println!(
                "{}  {}  {}",
                row["id"].as_str().unwrap(),
                row["state"].as_str().unwrap_or_default(),
                row["hash"].as_str().unwrap_or_default()
            );
            if let Some(cases) = row["cases"].as_array() {
                for c in cases {
                    println!(
                        "  {}  {}",
                        c["result"].as_str().unwrap(),
                        c["case"].as_str().unwrap()
                    )
                }
            }
        }
        if let Some(ids) = out["retire"].as_array() {
            for id in ids {
                println!("{} retire", id.as_str().unwrap())
            }
        }
        if let Some(issues) = out["failures"].as_array() {
            for issue in issues {
                println!("{}", issue.as_str().unwrap())
            }
        }
        if let Some(status) = out["result"].as_str() {
            println!("{status}")
        }
    }
}
fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli.cmd) {
        Ok(report) => {
            match cli.format {
                Format::Json => println!("{report}"),
                Format::Text => print_text(&report),
            }
            ExitCode::from(u8::from(report["result"] == "fail"))
        }
        Err(e) => {
            eprintln!("cycles: {e}");
            ExitCode::from(2)
        }
    }
}
