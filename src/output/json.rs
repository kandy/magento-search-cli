use crate::analysis::types::ImpactResult;
use crate::db::queries::IndexStats;
use crate::search::enricher::EnrichedResult;
use anyhow::Result;
use serde_json::json;

pub fn print_search(results: &[EnrichedResult]) -> Result<()> {
    let out = json!({
        "results": results.iter().map(|r| json!({
            "path": r.path,
            "module": r.module,
            "score": r.score,
            "bm25_rank": r.bm25_rank,
            "vec_rank": r.vec_rank,
            "stale": r.stale,
            "deleted": r.deleted,
            "indexed_at": r.indexed_at,
            "chunk_preview": r.chunk_text.as_deref().map(|t| &t[..t.len().min(300)]),
        })).collect::<Vec<_>>()
    });
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(())
}

pub fn print_impact(result: &ImpactResult) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(result)?);
    Ok(())
}

pub fn print_status(stats: &IndexStats, db_path: &str, last_indexed: Option<i64>) -> Result<()> {
    let out = json!({
        "db_path": db_path,
        "total_files": stats.total_files,
        "total_symbols": stats.total_symbols,
        "total_fts": stats.total_fts,
        "total_vec": stats.total_vec,
        "total_plugins": stats.total_plugins,
        "total_preferences": stats.total_preferences,
        "total_observers": stats.total_observers,
        "total_routes": stats.total_routes,
        "last_indexed": last_indexed,
    });
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(())
}
