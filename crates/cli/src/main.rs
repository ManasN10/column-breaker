//! Command line entry point.

mod check;
mod config;
mod inspect;

use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Compare two versions of a dbt project and report what breaks
    ///
    /// Exits with 0 when nothing breaks, 1 when something does, and 2 when the
    /// comparison itself could not be made.
    Check(check::Args),
    /// Show what is understood about one version of a project, as JSON
    Inspect {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        catalog: Option<PathBuf>,
        #[arg(long)]
        dialect: Option<String>,
        /// Include every lineage edge
        #[arg(long)]
        edges: bool,
    },
}

fn main() -> ExitCode {
    // Deeply nested SQL needs more stack than a main thread has.
    let run = || {
        let cli = Cli::parse();
        match cli.command {
            Command::Check(args) => check::run(&args),
            Command::Inspect {
                manifest,
                catalog,
                dialect,
                edges,
            } => inspect::run(&manifest, catalog.as_deref(), dialect.as_deref(), edges),
        }
    };
    let worker = std::thread::Builder::new().stack_size(256 << 20).spawn(run);
    match worker.map(std::thread::JoinHandle::join) {
        Ok(Ok(Ok(code))) => ExitCode::from(code),
        Ok(Ok(Err(error))) => {
            eprintln!("column-breaker: {error}");
            ExitCode::from(2)
        }
        _ => ExitCode::from(2),
    }
}

fn pick_dialect(
    asked: Option<&str>,
    project: &cb_model::Project,
) -> Result<cb_model::Dialect, String> {
    let name = asked
        .or(project.adapter.as_deref())
        .ok_or("the manifest does not name an adapter; pass --dialect")?;
    cb_model::Dialect::from_name(name).ok_or_else(|| {
        format!("dialect `{name}` is not supported. Use duckdb, snowflake, bigquery or postgres")
    })
}
