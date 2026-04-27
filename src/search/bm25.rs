use crate::db::queries::{fts_search, FtsResult};
use anyhow::Result;
use rusqlite::Connection;

pub fn search(conn: &Connection, query: &str, limit: usize) -> Result<Vec<FtsResult>> {
    let safe = sanitize(query);
    if safe.is_empty() {
        return Ok(Vec::new());
    }
    fts_search(conn, &safe, limit)
}

/// Sanitize a user query for FTS5 MATCH:
/// - Multi-word query → phrase search first (quoted), fallback is handled at call site
/// - Strip FTS5 special chars
fn sanitize(query: &str) -> String {
    // Remove FTS5 operators that would cause parse errors
    let clean: String = query
        .chars()
        .filter(|c| !matches!(c, '(' | ')' | '^' | '~' | ':'))
        .collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    // Wrap in quotes for phrase search
    format!("\"{}\"", trimmed.replace('"', " "))
}
