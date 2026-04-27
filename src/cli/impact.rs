use crate::analysis::{impact, resolver};
use crate::db::connection;
use crate::output::{self, Format};
use anyhow::Result;
use clap::Args;
use std::path::PathBuf;

#[derive(Args)]
pub struct ImpactArgs {
    /// Class FQN, Class::method, or file path to analyse
    pub target: String,

    /// BFS depth for transitive plugin lookup
    #[arg(long, default_value = "2")]
    pub depth: u32,

    /// Output format
    #[arg(long, default_value = "markdown")]
    pub format: Format,

    /// Path to the SQLite index database
    #[arg(long)]
    pub db: Option<PathBuf>,

    /// Path to Magento root (used to derive default DB path)
    #[arg(long)]
    pub root: Option<PathBuf>,
}

pub fn run(args: ImpactArgs) -> Result<()> {
    let db_path = resolve_db(&args)?;
    let conn = connection::open(&db_path)?;

    let target = resolver::resolve(&conn, &args.target)?;
    let result = impact::analyze(&conn, target, args.depth)?;

    match args.format {
        Format::Markdown => output::markdown::print_impact(&result),
        Format::Json => output::json::print_impact(&result)?,
    }
    Ok(())
}

fn resolve_db(args: &ImpactArgs) -> Result<PathBuf> {
    if let Some(db) = &args.db {
        return Ok(db.clone());
    }
    if let Some(root) = &args.root {
        return Ok(connection::default_db_path(root));
    }
    Ok(connection::default_db_path(&std::env::current_dir()?))
}
