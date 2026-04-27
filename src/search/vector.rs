use crate::db::queries::{vec_search, VecResult};
use crate::embed_device::Device;
use crate::indexer::embedder::get_or_init_model;
use anyhow::Result;
use rusqlite::Connection;

pub fn embed_query(query: &str, device: Device) -> Result<Vec<f32>> {
    let model = get_or_init_model(device)?;
    let mut results = model.lock().unwrap().embed(vec![query.to_string()], None)?;
    Ok(results.pop().unwrap_or_default())
}

pub fn search(conn: &Connection, embedding: &[f32], limit: usize) -> Result<Vec<VecResult>> {
    vec_search(conn, embedding, limit)
}
