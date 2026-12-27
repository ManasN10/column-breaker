//! `check`: base and head in, verdict out.

use crate::config::{Config, FailOn};
use cb_diff::Version;
use clap::ValueEnum;
use std::error::Error;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Text,
    Json,
    Markdown,
}

#[derive(clap::Args)]
pub struct Args {
    /// manifest.json from `dbt compile` before the change
    #[arg(long)]
    base: PathBuf,
    /// manifest.json from `dbt compile` after the change
    #[arg(long)]
    head: PathBuf,
    /// catalog.json for the base version, from `dbt docs generate`
    #[arg(long)]
    base_catalog: Option<PathBuf>,
    /// catalog.json for the head version
    #[arg(long)]
    head_catalog: Option<PathBuf>,
    /// Settings file [default: column-breaker.yml, if it exists]
    #[arg(long)]
    config: Option<PathBuf>,
    /// duckdb, snowflake, bigquery or postgres [default: the manifest's adapter]
    #[arg(long)]
    dialect: Option<String>,
    #[arg(long, value_enum)]
    fail_on: Option<FailOn>,
    #[arg(long, value_enum, default_value = "text")]
    format: Format,
    /// Also write Markdown to this file
    #[arg(long)]
    markdown_file: Option<PathBuf>,
    /// Also write JSON to this file
    #[arg(long)]
    json_file: Option<PathBuf>,
}

pub fn run(args: &Args) -> Result<u8, Box<dyn Error + Send + Sync>> {
    let started = Instant::now();
    let mut config = Config::load(args.config.as_deref())?;
    if let Some(fail_on) = args.fail_on {
        config.fail_on = fail_on;
    }
    let mut base = cb_artifacts::read_project(&args.base, args.base_catalog.as_deref())
        .map_err(|e| format!("base version: {e}"))?;
    let mut head = cb_artifacts::read_project(&args.head, args.head_catalog.as_deref())
        .map_err(|e| format!("head version: {e}"))?;
    cb_artifacts::share_columns(&mut base, &mut head);
    let dialect = args.dialect.as_deref().or(config.dialect.as_deref());
    let dialect = crate::pick_dialect(dialect, &head)?;

    let (base_lineage, head_lineage) = std::thread::scope(|scope| {
        let base = std::thread::Builder::new()
            .stack_size(256 << 20)
            .spawn_scoped(scope, || cb_lineage::analyze(&base, dialect));
        let head = cb_lineage::analyze(&head, dialect);
        (base.map(std::thread::ScopedJoinHandle::join), head)
    });
    let base_lineage = base_lineage?.map_err(|_| "the base version could not be analyzed")?;
    let base = Version {
        project: &base,
        lineage: &base_lineage,
    };
    let head = Version {
        project: &head,
        lineage: &head_lineage,
    };
    let changes = cb_diff::compare(base, head);
    let mut assessment = cb_impact::assess(base, head, &changes, dialect);
    config.apply(&mut assessment);

    let markdown = cb_report::markdown(&assessment);
    let json = cb_report::json(&assessment)?;
    if let Some(path) = &args.markdown_file {
        std::fs::write(path, &markdown)?;
    }
    if let Some(path) = &args.json_file {
        std::fs::write(path, &json)?;
    }
    match args.format {
        Format::Text => print!("{}", cb_report::text(&assessment)),
        Format::Json => println!("{json}"),
        Format::Markdown => print!("{markdown}"),
    }
    if matches!(
        std::env::var("CB_LOG").as_deref(),
        Ok("info" | "debug" | "trace")
    ) {
        eprintln!(
            "column-breaker: {} models in {} ms",
            assessment.models,
            started.elapsed().as_millis()
        );
    }
    Ok(u8::from(config.fails(&assessment)))
}
