use crate::db::queries::{FtsResult, VecResult};
use std::collections::HashMap;

const NON_MODULE_PENALTY: f64 = 0.8;

#[derive(Debug, Clone)]
pub struct MergedResult {
    pub file_id: i64,
    pub path: String,
    pub module: Option<String>,
    pub score: f64,
    pub bm25_rank: Option<usize>,
    pub vec_rank: Option<usize>,
    pub chunk_text: Option<String>,
}

/// Merge BM25 and vector results using score = bm25_norm * vec_similarity.
///
/// BM25 `rank` from FTS5 is negative (more negative = better).
/// Vector `distance` is cosine distance [0,2] (lower = better).
///
/// Files with no module attribution are penalised by 20%.
///
/// When only one signal is available (single-mode search), the respective
/// normalised score is used directly to avoid collapsing everything to zero.
pub fn merge(bm25: &[FtsResult], vector: &[VecResult], limit: usize) -> Vec<MergedResult> {
    match (bm25.is_empty(), vector.is_empty()) {
        (true, true) => return Vec::new(),
        (false, true) => return merge_bm25_only(bm25, limit),
        (true, false) => return merge_vec_only(vector, limit),
        (false, false) => {}
    }

    // Normalise BM25: rank is negative; best (most-negative) → 1.0
    let max_abs = bm25.iter().map(|r| -r.bm25_score).fold(0.0_f64, f64::max);

    // Per-file best BM25 normalised score + rank within bm25 list
    let mut bm25_by_file: HashMap<i64, (f64, usize, Option<String>)> = HashMap::new();
    for (rank, r) in bm25.iter().enumerate() {
        let norm = if max_abs > 0.0 { -r.bm25_score / max_abs } else { 1.0 };
        bm25_by_file.entry(r.file_id).or_insert((norm, rank + 1, r.module.clone()));
    }

    // Per-file best vector similarity + rank within vector list
    let mut vec_by_file: HashMap<i64, (f64, usize, &VecResult)> = HashMap::new();
    for (rank, r) in vector.iter().enumerate() {
        let sim = (1.0 - r.distance).max(0.0);
        vec_by_file.entry(r.file_id).or_insert((sim, rank + 1, r));
    }

    // Files in both lists: score = bm25_norm * vec_sim
    let mut results: Vec<MergedResult> = bm25_by_file
        .iter()
        .filter_map(|(&file_id, &(bm25_norm, bm25_rank, ref module))| {
            let (vec_sim, vec_rank, vr) = vec_by_file.get(&file_id)?;
            let module = module.clone().or_else(|| vr.module.clone());
            let score = apply_penalty(bm25_norm * vec_sim, &module);
            Some(MergedResult {
                file_id,
                path: vr.path.clone(),
                module,
                score,
                bm25_rank: Some(bm25_rank),
                vec_rank: Some(*vec_rank),
                chunk_text: Some(vr.chunk_text.clone()),
            })
        })
        .collect();

    if results.is_empty() {
        // No overlap between the two lists (common when vector coverage is low).
        // Fall back to BM25 — it's the more complete signal.
        return merge_bm25_only(bm25, limit);
    }

    results.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    results.truncate(limit);
    results
}

fn merge_bm25_only(bm25: &[FtsResult], limit: usize) -> Vec<MergedResult> {
    let max_abs = bm25.iter().map(|r| -r.bm25_score).fold(0.0_f64, f64::max);
    let mut seen: HashMap<i64, bool> = HashMap::new();
    let mut results: Vec<MergedResult> = Vec::new();
    let mut rank = 0;
    for r in bm25 {
        if seen.insert(r.file_id, true).is_some() {
            continue;
        }
        rank += 1;
        let norm = if max_abs > 0.0 { -r.bm25_score / max_abs } else { 1.0 };
        let score = apply_penalty(norm, &r.module);
        results.push(MergedResult {
            file_id: r.file_id,
            path: r.path.clone(),
            module: r.module.clone(),
            score,
            bm25_rank: Some(rank),
            vec_rank: None,
            chunk_text: None,
        });
    }
    results.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    results.truncate(limit);
    results
}

fn merge_vec_only(vector: &[VecResult], limit: usize) -> Vec<MergedResult> {
    let mut seen: HashMap<i64, bool> = HashMap::new();
    let mut results: Vec<MergedResult> = Vec::new();
    let mut rank = 0;
    for r in vector {
        if seen.insert(r.file_id, true).is_some() {
            continue;
        }
        rank += 1;
        let sim = (1.0 - r.distance).max(0.0);
        let score = apply_penalty(sim, &r.module);
        results.push(MergedResult {
            file_id: r.file_id,
            path: r.path.clone(),
            module: r.module.clone(),
            score,
            bm25_rank: None,
            vec_rank: Some(rank),
            chunk_text: Some(r.chunk_text.clone()),
        });
    }
    results.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    results.truncate(limit);
    results
}

fn apply_penalty(score: f64, module: &Option<String>) -> f64 {
    if module.is_none() { score * NON_MODULE_PENALTY } else { score }
}
