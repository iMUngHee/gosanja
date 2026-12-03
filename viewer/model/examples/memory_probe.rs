use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use gosanja_viewer_model::{Limits, SnapshotBuilder, Table};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let path = args
        .next()
        .map(PathBuf::from)
        .filter(|_| args.next().is_none())
        .ok_or("usage: memory_probe <validated-snapshot-directory>")?;
    let started = Instant::now();
    let manifest = fs::read(path.join("manifest.json"))?;
    let mut bytes = manifest.len();
    let mut builder = SnapshotBuilder::begin(&manifest, Limits::default())?;
    for table in Table::ALL {
        let data = fs::read(path.join(table.file_name()))?;
        bytes += data.len();
        builder.read_table(table, &data)?;
    }
    let model = builder.finish()?;
    let counts = &model.manifest().counts;
    println!(
        "bytes={bytes} files={} entities={} externals={} relations={} gaps={} elapsed_ms={:.2}",
        counts.files,
        counts.entities,
        counts.externals,
        counts.relations,
        counts.gaps,
        started.elapsed().as_secs_f64() * 1000.0,
    );
    std::hint::black_box(model);
    Ok(())
}
