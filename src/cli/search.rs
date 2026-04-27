use crate::db::connection;
use crate::embed_device::Device;
use crate::output::{self, Format};
use crate::search::{bm25, enricher, merger, vector};
use anyhow::Result;
use clap::Args;
use std::path::PathBuf;

#[derive(Args)]
pub struct SearchArgs {
    /// Natural-language or keyword query
    pub query: String,

    /// Maximum number of results to return
    #[arg(long, default_value = "10")]
    pub limit: usize,

    /// Output format
    #[arg(long, default_value = "markdown")]
    pub format: Format,

    /// Use only BM25 (skip vector search)
    #[arg(long)]
    pub bm25_only: bool,

    /// Use only vector search (skip BM25)
    #[arg(long)]
    pub vector_only: bool,

    /// Path to the SQLite index database
    #[arg(long)]
    pub db: Option<PathBuf>,

    /// Path to Magento root (used to derive default DB path)
    #[arg(long)]
    pub root: Option<PathBuf>,

    /// Embedding execution device (only used when --vector-only or hybrid mode)
    #[arg(long, default_value = "cpu")]
    pub device: Device,
}

pub fn run(args: SearchArgs) -> Result<()> {
    let db_path = resolve_db(&args)?;
    let conn = connection::open(&db_path)?;

    let fetch = args.limit * 2;

    let bm25_results = if !args.vector_only {
        bm25::search(&conn, &args.query, fetch)?
    } else {
        Vec::new()
    };

    let vec_results = if !args.bm25_only {
        let embedding = vector::embed_query(&args.query, args.device)?;
        vector::search(&conn, &embedding, fetch)?
    } else {
        Vec::new()
    };

    let merged = merger::merge(&bm25_results, &vec_results, args.limit);
    let enriched = enricher::enrich(&conn, merged);

    match args.format {
        Format::Markdown => output::markdown::print_search(&enriched),
        Format::Json => output::json::print_search(&enriched)?,
    }
    Ok(())
}

fn resolve_db(args: &SearchArgs) -> Result<PathBuf> {
    if let Some(db) = &args.db {
        return Ok(db.clone());
    }
    if let Some(root) = &args.root {
        return Ok(connection::default_db_path(root));
    }
    Ok(connection::default_db_path(&std::env::current_dir()?))
}
