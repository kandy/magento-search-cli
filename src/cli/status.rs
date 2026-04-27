use crate::db::{connection, queries};
use crate::output::{self, Format};
use anyhow::Result;
use clap::Args;
use std::path::PathBuf;

#[derive(Args)]
pub struct StatusArgs {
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

pub fn run(args: StatusArgs) -> Result<()> {
    let db_path = resolve_db(&args)?;
    let conn = connection::open(&db_path)?;
    let stats = queries::get_stats(&conn)?;
    let last = queries::get_last_indexed(&conn);

    match args.format {
        Format::Markdown => output::markdown::print_status(&stats, &db_path.to_string_lossy(), last),
        Format::Json => output::json::print_status(&stats, &db_path.to_string_lossy(), last)?,
    }
    Ok(())
}

fn resolve_db(args: &StatusArgs) -> Result<PathBuf> {
    if let Some(db) = &args.db {
        return Ok(db.clone());
    }
    if let Some(root) = &args.root {
        return Ok(connection::default_db_path(root));
    }
    Ok(connection::default_db_path(&std::env::current_dir()?))
}
