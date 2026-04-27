use crate::db::{connection, queries};
use crate::embed_device::Device;
use crate::indexer::orchestrator;
use anyhow::Result;
use clap::Args;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Args)]
pub struct IndexArgs {
    /// Path to the Magento root directory
    pub path: PathBuf,

    /// Only index application/modules — skip vendor/magento/*
    #[arg(long)]
    pub exclude_vendor: bool,

    /// Time budget for this run in seconds (0 = unlimited)
    #[arg(long, default_value = "10")]
    pub limit: u64,

    /// Path to the SQLite index database (default: ~/.magento-index/<hash>/index.db)
    #[arg(long)]
    pub db: Option<PathBuf>,

    /// Embedding execution device (cpu is fastest for CLI use; coreml has ~90s startup overhead)
    #[arg(long, default_value = "cpu")]
    pub device: Device,
}

pub fn run(args: IndexArgs) -> Result<()> {
    let explicit_db = args.db.is_some();
    let db_path = args.db.unwrap_or_else(|| connection::default_db_path(&args.path));
    let mut conn = connection::open(&db_path)?;

    if !explicit_db {
        print_current_index_status(&conn, &db_path);
    }

    let stats = orchestrator::run(
        &db_path,
        &mut conn,
        &args.path,
        args.exclude_vendor,
        args.device,
        args.limit,
    )?;

    println!(
        "Indexed {} files ({} new/updated, {} unchanged, {} removed). DB: {}{}",
        stats.total_files,
        stats.indexed,
        stats.skipped,
        stats.deleted,
        db_path.display(),
        if stats.budget_hit { " [time budget hit — re-run to continue]" } else { "" }
    );
    Ok(())
}

fn print_current_index_status(conn: &rusqlite::Connection, db_path: &std::path::Path) {
    let Ok(stats) = queries::get_stats(conn) else { return };
    if stats.total_files == 0 {
        eprintln!("Index: empty — DB: {}", db_path.display());
        return;
    }

    let age = queries::get_last_indexed(conn)
        .map(|ts| {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs() as i64;
            let secs = (now - ts).max(0);
            if secs < 60 {
                format!("{}s ago", secs)
            } else if secs < 3600 {
                format!("{}m ago", secs / 60)
            } else if secs < 86400 {
                format!("{}h ago", secs / 3600)
            } else {
                format!("{}d ago", secs / 86400)
            }
        })
        .unwrap_or_else(|| "unknown".to_string());

    let vec_pct = if stats.total_fts > 0 {
        stats.total_vec * 100 / stats.total_fts
    } else {
        0
    };

    eprintln!(
        "Index: {} files  {} symbols  {}/{} chunks vectorised ({}%)  — {}",
        stats.total_files,
        stats.total_symbols,
        stats.total_vec,
        stats.total_fts,
        vec_pct,
        age,
    );
}
