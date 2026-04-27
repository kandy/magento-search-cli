use crate::indexer::scanner::sha256_hex;
use crate::search::merger::MergedResult;
use rusqlite::{params, Connection};

#[derive(Debug, Clone)]
pub struct EnrichedResult {
    pub path: String,
    pub module: Option<String>,
    pub score: f64,
    pub bm25_rank: Option<usize>,
    pub vec_rank: Option<usize>,
    pub stale: bool,
    pub deleted: bool,
    pub live_content: Option<String>,
    pub chunk_text: Option<String>,
    pub indexed_at: Option<i64>,
}

pub fn enrich(conn: &Connection, results: Vec<MergedResult>) -> Vec<EnrichedResult> {
    results
        .into_iter()
        .map(|r| enrich_one(conn, r))
        .collect()
}

fn enrich_one(conn: &Connection, r: MergedResult) -> EnrichedResult {
    let path = std::path::Path::new(&r.path);

    // Get stored hash and last_indexed
    let (stored_hash, last_indexed): (Option<String>, Option<i64>) = conn
        .query_row(
            "SELECT content_hash, last_indexed FROM files WHERE id = ?1",
            params![r.file_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap_or((None, None));

    if !path.exists() {
        return EnrichedResult {
            path: r.path,
            module: r.module,
            score: r.score,
            bm25_rank: r.bm25_rank,
            vec_rank: r.vec_rank,
            stale: false,
            deleted: true,
            live_content: None,
            chunk_text: r.chunk_text,
            indexed_at: last_indexed,
        };
    }

    let live_content = std::fs::read_to_string(path).ok();
    let live_hash = live_content.as_deref().map(|c| sha256_hex(c.as_bytes()));

    let stale = match (&stored_hash, &live_hash) {
        (Some(s), Some(l)) => s != l,
        _ => false,
    };

    EnrichedResult {
        path: r.path,
        module: r.module,
        score: r.score,
        bm25_rank: r.bm25_rank,
        vec_rank: r.vec_rank,
        stale,
        deleted: false,
        live_content: if stale { live_content } else { None },
        chunk_text: r.chunk_text,
        indexed_at: last_indexed,
    }
}
