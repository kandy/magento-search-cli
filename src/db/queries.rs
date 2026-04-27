use anyhow::Result;
use rusqlite::{params, Connection};

// ── files ────────────────────────────────────────────────────────────────────

pub fn get_file_hash(conn: &Connection, path: &str) -> Option<String> {
    conn.query_row(
        "SELECT content_hash FROM files WHERE path = ?1",
        params![path],
        |r| r.get(0),
    )
    .ok()
}

pub fn get_file_id(conn: &Connection, path: &str) -> Option<i64> {
    conn.query_row(
        "SELECT id FROM files WHERE path = ?1",
        params![path],
        |r| r.get(0),
    )
    .ok()
}

pub fn upsert_file(
    conn: &Connection,
    path: &str,
    module: Option<&str>,
    vendor: Option<&str>,
    file_type: &str,
    content_hash: &str,
    last_indexed: i64,
    byte_size: i64,
) -> Result<i64> {
    conn.execute(
        "INSERT INTO files (path, module, vendor, file_type, content_hash, last_indexed, byte_size)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(path) DO UPDATE SET
           module=excluded.module, vendor=excluded.vendor, file_type=excluded.file_type,
           content_hash=excluded.content_hash, last_indexed=excluded.last_indexed,
           byte_size=excluded.byte_size",
        params![path, module, vendor, file_type, content_hash, last_indexed, byte_size],
    )?;
    Ok(conn.query_row("SELECT id FROM files WHERE path = ?1", params![path], |r| {
        r.get(0)
    })?)
}

pub fn delete_file_children(conn: &Connection, file_id: i64) -> Result<()> {
    // CASCADE handles symbols/vec_chunks/di_*/event_observers/etc automatically
    // but FTS5 content table needs manual cleanup
    conn.execute(
        "DELETE FROM fts_content WHERE file_id = ?1",
        params![file_id],
    )?;
    Ok(())
}

pub fn delete_file(conn: &Connection, path: &str) -> Result<()> {
    if let Some(fid) = get_file_id(conn, path) {
        conn.execute("DELETE FROM fts_content WHERE file_id = ?1", params![fid])?;
    }
    conn.execute("DELETE FROM files WHERE path = ?1", params![path])?;
    Ok(())
}

pub fn list_all_paths(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT path FROM files")?;
    let paths = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(paths)
}

// ── symbols ──────────────────────────────────────────────────────────────────

pub fn insert_symbol(
    conn: &Connection,
    file_id: i64,
    symbol_type: &str,
    fqn: &str,
    local_name: &str,
    parent_fqn: Option<&str>,
    line_start: Option<i64>,
    line_end: Option<i64>,
    is_api: bool,
    return_type: Option<&str>,
    extra_json: Option<&str>,
) -> Result<i64> {
    conn.execute(
        "INSERT INTO symbols (file_id, symbol_type, fqn, local_name, parent_fqn,
                              line_start, line_end, is_api, return_type, extra_json)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        params![
            file_id,
            symbol_type,
            fqn,
            local_name,
            parent_fqn,
            line_start,
            line_end,
            is_api as i64,
            return_type,
            extra_json
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

// ── FTS5 ─────────────────────────────────────────────────────────────────────

pub fn insert_fts(
    conn: &Connection,
    file_id: i64,
    symbol_id: Option<i64>,
    chunk_id: i64,
    content: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO fts_content (file_id, symbol_id, chunk_id, content) VALUES (?1,?2,?3,?4)",
        params![file_id, symbol_id, chunk_id, content],
    )?;
    Ok(())
}

// ── vector embeddings ────────────────────────────────────────────────────────

pub fn insert_vec_chunk(
    conn: &Connection,
    file_id: i64,
    symbol_id: Option<i64>,
    chunk_text: &str,
    embedding: &[f32],
) -> Result<i64> {
    // Insert metadata first to get a rowid
    conn.execute(
        "INSERT INTO vec_chunks (file_id, symbol_id, chunk_text) VALUES (?1,?2,?3)",
        params![file_id, symbol_id, chunk_text],
    )?;
    let rowid = conn.last_insert_rowid();
    // Store vector with matching rowid in vec_embeddings
    let bytes = floats_to_bytes(embedding);
    conn.execute(
        "INSERT INTO vec_embeddings (rowid, embedding) VALUES (?1, ?2)",
        params![rowid, bytes],
    )?;
    Ok(rowid)
}

// ── di_plugins ───────────────────────────────────────────────────────────────

pub fn insert_di_plugin(
    conn: &Connection,
    file_id: i64,
    plugin_name: &str,
    plugin_class: &str,
    target_class: &str,
    sort_order: i64,
    disabled: bool,
) -> Result<()> {
    conn.execute(
        "INSERT INTO di_plugins (file_id, plugin_name, plugin_class, target_class, sort_order, disabled)
         VALUES (?1,?2,?3,?4,?5,?6)",
        params![file_id, plugin_name, plugin_class, target_class, sort_order, disabled as i64],
    )?;
    Ok(())
}

pub fn get_plugins_of(conn: &Connection, target_class: &str) -> Result<Vec<PluginRow>> {
    let mut stmt = conn.prepare(
        "SELECT p.plugin_name, p.plugin_class, p.sort_order, p.disabled, f.module
         FROM di_plugins p JOIN files f ON p.file_id = f.id
         WHERE p.target_class = ?1
         ORDER BY p.sort_order",
    )?;
    let rows = stmt
        .query_map(params![target_class], |r| {
            Ok(PluginRow {
                plugin_name: r.get(0)?,
                plugin_class: r.get(1)?,
                sort_order: r.get(2)?,
                disabled: r.get::<_, i64>(3)? != 0,
                module: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub struct PluginRow {
    pub plugin_name: String,
    pub plugin_class: String,
    pub sort_order: i64,
    pub disabled: bool,
    pub module: Option<String>,
}

// ── di_preferences ───────────────────────────────────────────────────────────

pub fn insert_di_preference(
    conn: &Connection,
    file_id: i64,
    interface_fqn: &str,
    impl_fqn: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO di_preferences (file_id, interface_fqn, impl_fqn) VALUES (?1,?2,?3)",
        params![file_id, interface_fqn, impl_fqn],
    )?;
    Ok(())
}

pub fn get_implementations_of(conn: &Connection, interface_fqn: &str) -> Result<Vec<PrefRow>> {
    let mut stmt = conn.prepare(
        "SELECT p.impl_fqn, f.module FROM di_preferences p JOIN files f ON p.file_id = f.id
         WHERE p.interface_fqn = ?1",
    )?;
    let rows = stmt
        .query_map(params![interface_fqn], |r| {
            Ok(PrefRow { impl_fqn: r.get(0)?, module: r.get(1)? })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub struct PrefRow {
    pub impl_fqn: String,
    pub module: Option<String>,
}

// ── di_virtual_types ─────────────────────────────────────────────────────────

pub fn insert_di_virtual_type(
    conn: &Connection,
    file_id: i64,
    virtual_name: &str,
    base_type: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO di_virtual_types (file_id, virtual_name, base_type) VALUES (?1,?2,?3)",
        params![file_id, virtual_name, base_type],
    )?;
    Ok(())
}

// ── event_observers ──────────────────────────────────────────────────────────

pub fn insert_event_observer(
    conn: &Connection,
    file_id: i64,
    event_name: &str,
    observer_name: &str,
    observer_class: &str,
    disabled: bool,
    area: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO event_observers (file_id, event_name, observer_name, observer_class, disabled, area)
         VALUES (?1,?2,?3,?4,?5,?6)",
        params![file_id, event_name, observer_name, observer_class, disabled as i64, area],
    )?;
    Ok(())
}

pub fn get_observers_of_event(conn: &Connection, event_name: &str) -> Result<Vec<ObserverRow>> {
    let mut stmt = conn.prepare(
        "SELECT o.observer_name, o.observer_class, o.disabled, o.area, f.module
         FROM event_observers o JOIN files f ON o.file_id = f.id
         WHERE o.event_name = ?1",
    )?;
    let rows = stmt
        .query_map(params![event_name], |r| {
            Ok(ObserverRow {
                observer_name: r.get(0)?,
                observer_class: r.get(1)?,
                disabled: r.get::<_, i64>(2)? != 0,
                area: r.get(3)?,
                module: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub struct ObserverRow {
    pub observer_name: String,
    pub observer_class: String,
    pub disabled: bool,
    pub area: String,
    pub module: Option<String>,
}

// ── webapi_routes ────────────────────────────────────────────────────────────

pub fn insert_webapi_route(
    conn: &Connection,
    file_id: i64,
    url_pattern: &str,
    http_method: &str,
    service_class: &str,
    service_method: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO webapi_routes (file_id, url_pattern, http_method, service_class, service_method)
         VALUES (?1,?2,?3,?4,?5)",
        params![file_id, url_pattern, http_method, service_class, service_method],
    )?;
    Ok(())
}

// ── extension_attributes ─────────────────────────────────────────────────────

pub fn insert_extension_attribute(
    conn: &Connection,
    file_id: i64,
    target_interface: &str,
    attribute_code: &str,
    attribute_type: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO extension_attributes (file_id, target_interface, attribute_code, attribute_type)
         VALUES (?1,?2,?3,?4)",
        params![file_id, target_interface, attribute_code, attribute_type],
    )?;
    Ok(())
}

// ── module_deps ──────────────────────────────────────────────────────────────

pub fn insert_module_dep(
    conn: &Connection,
    file_id: i64,
    module_name: &str,
    depends_on: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO module_deps (file_id, module_name, depends_on) VALUES (?1,?2,?3)",
        params![file_id, module_name, depends_on],
    )?;
    Ok(())
}

// ── stats ────────────────────────────────────────────────────────────────────

pub struct IndexStats {
    pub total_files: i64,
    pub total_symbols: i64,
    pub total_fts: i64,
    pub total_vec: i64,
    pub total_plugins: i64,
    pub total_preferences: i64,
    pub total_observers: i64,
    pub total_routes: i64,
}

pub fn get_stats(conn: &Connection) -> Result<IndexStats> {
    let total_files: i64 =
        conn.query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0))?;
    let total_symbols: i64 =
        conn.query_row("SELECT COUNT(*) FROM symbols", [], |r| r.get(0))?;
    let total_fts: i64 =
        conn.query_row("SELECT COUNT(*) FROM fts_content", [], |r| r.get(0))?;
    let total_vec: i64 =
        conn.query_row("SELECT COUNT(*) FROM vec_chunks", [], |r| r.get(0))?;
    let total_plugins: i64 =
        conn.query_row("SELECT COUNT(*) FROM di_plugins", [], |r| r.get(0))?;
    let total_preferences: i64 =
        conn.query_row("SELECT COUNT(*) FROM di_preferences", [], |r| r.get(0))?;
    let total_observers: i64 =
        conn.query_row("SELECT COUNT(*) FROM event_observers", [], |r| r.get(0))?;
    let total_routes: i64 =
        conn.query_row("SELECT COUNT(*) FROM webapi_routes", [], |r| r.get(0))?;
    Ok(IndexStats {
        total_files,
        total_symbols,
        total_fts,
        total_vec,
        total_plugins,
        total_preferences,
        total_observers,
        total_routes,
    })
}

pub fn get_last_indexed(conn: &Connection) -> Option<i64> {
    conn.query_row("SELECT MAX(last_indexed) FROM files", [], |r| r.get(0)).ok()
}

// ── BM25 search ──────────────────────────────────────────────────────────────

pub struct FtsResult {
    pub file_id: i64,
    pub symbol_id: Option<i64>,
    pub chunk_id: i64,
    pub path: String,
    pub module: Option<String>,
    pub bm25_score: f64,
}

pub fn fts_search(conn: &Connection, query: &str, limit: usize) -> Result<Vec<FtsResult>> {
    let mut stmt = conn.prepare(
        "SELECT fc.file_id, fc.symbol_id, fc.chunk_id, f.path, f.module, fc.rank
         FROM fts_content fc JOIN files f ON fc.file_id = f.id
         WHERE fts_content MATCH ?1
         ORDER BY rank
         LIMIT ?2",
    )?;
    let rows = stmt
        .query_map(params![query, limit as i64], |r| {
            Ok(FtsResult {
                file_id: r.get(0)?,
                symbol_id: r.get(1)?,
                chunk_id: r.get(2)?,
                path: r.get(3)?,
                module: r.get(4)?,
                bm25_score: r.get::<_, f64>(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn fts_references(conn: &Connection, name: &str) -> Result<Vec<(String, Option<String>)>> {
    let query = format!("\"{}\"", name.replace('"', ""));
    let mut stmt = conn.prepare(
        "SELECT DISTINCT f.path, f.module FROM fts_content fc JOIN files f ON fc.file_id = f.id
         WHERE fts_content MATCH ?1",
    )?;
    let rows = stmt
        .query_map(params![query], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

// ── vector search ────────────────────────────────────────────────────────────

pub struct VecResult {
    pub rowid: i64,
    pub file_id: i64,
    pub symbol_id: Option<i64>,
    pub path: String,
    pub module: Option<String>,
    pub distance: f64,
    pub chunk_text: String,
}

pub fn vec_search(conn: &Connection, embedding: &[f32], limit: usize) -> Result<Vec<VecResult>> {
    let bytes = floats_to_bytes(embedding);
    let mut stmt = conn.prepare(
        "SELECT ve.rowid, vc.file_id, vc.symbol_id, f.path, f.module,
                vec_distance_cosine(ve.embedding, ?1) AS distance, vc.chunk_text
         FROM vec_embeddings ve
         JOIN vec_chunks vc ON vc.rowid = ve.rowid
         JOIN files f ON vc.file_id = f.id
         ORDER BY distance
         LIMIT ?2",
    )?;
    let rows = stmt
        .query_map(params![bytes, limit as i64], |r| {
            Ok(VecResult {
                rowid: r.get(0)?,
                file_id: r.get(1)?,
                symbol_id: r.get(2)?,
                path: r.get(3)?,
                module: r.get(4)?,
                distance: r.get(5)?,
                chunk_text: r.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

// ── helpers ──────────────────────────────────────────────────────────────────

pub fn floats_to_bytes(floats: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(floats.len() * 4);
    for f in floats {
        bytes.extend_from_slice(&f.to_le_bytes());
    }
    bytes
}
