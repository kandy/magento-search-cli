use crate::db::{connection, queries, schema};
use crate::embed_device::Device;
use crate::indexer::embedder::{get_or_init_model, EmbedChunk, Embedder};
use crate::indexer::php::{extractor::Extractor, parser};
use crate::indexer::scanner::{FileType, ScannedFile, Scanner};
use crate::indexer::xml::{di, events, ext_attr, module_xml, webapi};
use anyhow::Result;
use indicatif::{MultiProgress, ProgressBar, ProgressStyle};
use rayon::prelude::*;
use rusqlite::Connection;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub struct IndexStats {
    pub total_files: usize,
    pub skipped: usize,
    pub indexed: usize,
    pub deleted: usize,
    /// True when the time budget was hit — FTS indexed but some embeddings may be missing
    pub budget_hit: bool,
}

// ── messages flowing into the DB writer thread ───────────────────────────────

struct FileWriteMsg {
    file_idx: usize,
    path_str: String,
    module: Option<String>,
    vendor: Option<String>,
    file_type_str: &'static str,
    content_hash: String,
    byte_size: i64,
    area: String,
    parsed: ParsedFile,
}

enum WriteMsg {
    File(FileWriteMsg),
    Embedding { file_idx: usize, chunk_idx: usize, vec: Vec<f32> },
}

/// `limit_secs` — parse + embed budget in seconds; 0 = unlimited.
///
/// Three-way pipeline (all concurrent):
///   - Rayon pool: parse files in batches → sends WriteMsg::File + chunks to embed tx
///   - Embed thread: embeds chunk texts → sends WriteMsg::Embedding
///   - DB writer thread: receives both, writes to SQLite, commits every 100 ms
pub fn run(
    db_path: &Path,
    conn: &mut Connection,
    magento_root: &Path,
    exclude_vendor: bool,
    device: Device,
    limit_secs: u64,
) -> Result<IndexStats> {
    const PARSE_BATCH: usize = 20;
    const EMBED_BATCH: usize = 32;

    schema::ensure(conn)?;

    let scan_pb = ProgressBar::new_spinner();
    scan_pb.set_style(
        ProgressStyle::default_spinner().template("{spinner:.green} {msg}").unwrap(),
    );
    scan_pb.set_message("Scanning files…");

    let mut scanner = Scanner::new(magento_root.to_path_buf(), exclude_vendor);
    let scanned = scanner.scan()?;
    scan_pb.finish_and_clear();

    // Pre-warm model before the deadline starts.
    get_or_init_model(device)?;

    let to_index: Vec<&ScannedFile> = scanned
        .iter()
        .filter(|f| {
            let path_str = f.path.to_string_lossy();
            queries::get_file_hash(conn, &path_str).as_deref() != Some(&f.content_hash)
        })
        .collect();

    let skipped = scanned.len() - to_index.len();

    let deadline: Option<Instant> = if limit_secs > 0 {
        Some(Instant::now() + Duration::from_secs(limit_secs))
    } else {
        None
    };

    let now_ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;

    // ── progress display ─────────────────────────────────────────────────────
    let num_threads = rayon::current_num_threads();
    let mp = Arc::new(MultiProgress::new());

    let thread_style = ProgressStyle::with_template("  T{prefix} │ {msg}").unwrap();
    let thread_bars: Arc<Vec<ProgressBar>> = Arc::new(
        (0..num_threads)
            .map(|i| {
                let pb = mp.add(ProgressBar::new_spinner());
                pb.set_style(thread_style.clone());
                pb.set_prefix(format!("{i:2}"));
                pb.set_message("idle");
                pb
            })
            .collect(),
    );

    let parse_bar = mp.add(ProgressBar::new(to_index.len() as u64));
    parse_bar.set_style(
        ProgressStyle::with_template(
            "  ── {pos:>4}/{len} parsed   [{elapsed_precise}] {wide_bar:.cyan/blue}",
        )
        .unwrap(),
    );

    let embed_bar = mp.add(ProgressBar::new_spinner());
    embed_bar.set_style(
        ProgressStyle::with_template("  ── {pos:>4}     embedded [{elapsed_precise}]").unwrap(),
    );

    let write_bar = mp.add(ProgressBar::new_spinner());
    write_bar.set_style(
        ProgressStyle::with_template("  ── {pos:>4}     written  [{elapsed_precise}]").unwrap(),
    );

    // ── shared write channel (parse + embed both → DB writer) ────────────────
    let (write_tx, write_rx) = mpsc::channel::<WriteMsg>();
    let write_tx_embed = write_tx.clone(); // embed thread's sender

    // ── embed thread ─────────────────────────────────────────────────────────
    let (embed_tx, embed_rx) = mpsc::channel::<(usize, usize, String)>();

    let embed_bar_t = embed_bar.clone();
    let embed_handle = thread::spawn(move || -> Result<()> {
        let mut embedder = Embedder::new(device)?;
        let mut buf: Vec<(usize, usize, String)> = Vec::with_capacity(EMBED_BATCH);

        for (fi, ci, text) in embed_rx.iter() {
            if deadline.map(|d| Instant::now() >= d).unwrap_or(false) {
                break;
            }
            buf.push((fi, ci, text));
            if buf.len() >= EMBED_BATCH {
                let texts: Vec<String> = buf.iter().map(|(_, _, t)| t.clone()).collect();
                if let Ok(vecs) = embedder.embed_batch(&texts) {
                    embed_bar_t.inc(vecs.len() as u64);
                    for ((fi2, ci2, _), v) in buf.drain(..).zip(vecs) {
                        let _ = write_tx_embed.send(WriteMsg::Embedding {
                            file_idx: fi2,
                            chunk_idx: ci2,
                            vec: v,
                        });
                    }
                }
                buf.clear();
            }
        }
        // Flush remainder within budget
        if !buf.is_empty() && !deadline.map(|d| Instant::now() >= d).unwrap_or(false) {
            let texts: Vec<String> = buf.iter().map(|(_, _, t)| t.clone()).collect();
            if let Ok(vecs) = embedder.embed_batch(&texts) {
                embed_bar_t.inc(vecs.len() as u64);
                for ((fi2, ci2, _), v) in buf.drain(..).zip(vecs) {
                    let _ = write_tx_embed.send(WriteMsg::Embedding {
                        file_idx: fi2,
                        chunk_idx: ci2,
                        vec: v,
                    });
                }
            }
        }
        Ok(())
    });

    // ── DB writer thread ──────────────────────────────────────────────────────
    let db_path_owned = db_path.to_path_buf();
    let write_bar_t = write_bar.clone();
    let db_handle = thread::spawn(move || -> Result<usize> {
        db_writer(db_path_owned, write_rx, now_ts, write_bar_t)
    });

    // ── batched parallel parse ───────────────────────────────────────────────
    let thread_bars_ref = Arc::clone(&thread_bars);
    let parse_bar_ref = parse_bar.clone();
    let mut files_sent: usize = 0;
    let mut total_chunks_sent: usize = 0;
    let mut parse_budget_hit = false;

    'outer: for batch in to_index.chunks(PARSE_BATCH) {
        let batch_result: Vec<(&ScannedFile, ParsedFile)> = batch
            .par_iter()
            .map(|f| {
                let tid = rayon::current_thread_index().unwrap_or(0);
                let fname = f
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if let Some(pb) = thread_bars_ref.get(tid) {
                    pb.set_message(fname);
                }
                let pf = parse_file(f);
                parse_bar_ref.inc(1);
                (*f, pf)
            })
            .collect();

        for (f, pf) in batch_result {
            let file_idx = files_sent;
            files_sent += 1;

            // Send embed chunks to embed thread first (it takes time; file write is fast).
            for (ci, chunk) in pf.embed_chunks.iter().enumerate() {
                let _ = embed_tx.send((file_idx, ci, chunk.text.clone()));
                total_chunks_sent += 1;
            }

            // Send parsed file data to DB writer.
            let _ = write_tx.send(WriteMsg::File(FileWriteMsg {
                file_idx,
                path_str: f.path.to_string_lossy().into_owned(),
                module: f.module.clone(),
                vendor: f.vendor.clone(),
                file_type_str: f.file_type.as_str(),
                content_hash: f.content_hash.clone(),
                byte_size: f.content.len() as i64,
                area: f.area.clone(),
                parsed: pf,
            }));
        }

        if deadline.map(|d| Instant::now() >= d).unwrap_or(false) {
            parse_budget_hit = true;
            break 'outer;
        }
    }

    for pb in thread_bars.iter() {
        pb.finish_and_clear();
    }
    parse_bar.finish_and_clear();

    // Signal embed thread — no more chunks coming.
    drop(embed_tx);

    // Wait for embed thread; dropping write_tx_embed (moved into embed thread) happens on join.
    if let Err(e) = embed_handle.join().expect("embed thread panicked") {
        eprintln!("embed warning: {e}");
    }
    embed_bar.finish_and_clear();

    // Drop the main write_tx so the DB writer's channel disconnects once embed is done.
    drop(write_tx);

    // Wait for DB writer.
    let embed_written = db_handle.join().expect("DB writer thread panicked")?;
    write_bar.finish_and_clear();

    let embed_budget_hit = embed_written < total_chunks_sent;

    // ── remove files no longer on disk ───────────────────────────────────────
    let indexed_paths: std::collections::HashSet<String> =
        scanned.iter().map(|f| f.path.to_string_lossy().to_string()).collect();
    let db_paths = queries::list_all_paths(conn)?;
    let mut deleted = 0;
    for db_path_str in db_paths {
        if !indexed_paths.contains(&db_path_str) {
            queries::delete_file(conn, &db_path_str)?;
            deleted += 1;
        }
    }

    Ok(IndexStats {
        total_files: scanned.len(),
        skipped,
        indexed: files_sent,
        deleted,
        budget_hit: parse_budget_hit || embed_budget_hit,
    })
}

// ── DB writer ────────────────────────────────────────────────────────────────

fn db_writer(
    db_path: PathBuf,
    rx: mpsc::Receiver<WriteMsg>,
    now_ts: i64,
    bar: ProgressBar,
) -> Result<usize> {
    let mut conn = connection::open(&db_path)?;

    // (file_idx, chunk_idx) → (file_id, symbol_db_id, chunk_text) — populated when File arrives
    let mut chunk_info: HashMap<(usize, usize), (i64, Option<i64>, String)> = HashMap::new();
    // Embeddings that raced ahead of their File message (rare)
    let mut pending_embed: HashMap<(usize, usize), Vec<f32>> = HashMap::new();
    let mut embed_count: usize = 0;

    let mut tx = conn.transaction()?;
    let mut commit_at = Instant::now() + Duration::from_millis(100);

    loop {
        let remaining = commit_at.saturating_duration_since(Instant::now());
        match rx.recv_timeout(remaining) {
            Ok(WriteMsg::File(fwm)) => {
                process_file(&tx, &fwm, now_ts, &mut chunk_info, &mut pending_embed, &mut embed_count)?;
                bar.inc(1);
            }
            Ok(WriteMsg::Embedding { file_idx, chunk_idx, vec }) => {
                process_embedding(&tx, file_idx, chunk_idx, &vec, &mut chunk_info, &mut pending_embed, &mut embed_count)?;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // 100 ms elapsed — commit below
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                tx.commit()?;
                break;
            }
        }

        if Instant::now() >= commit_at {
            tx.commit()?;
            tx = conn.transaction()?;
            commit_at = Instant::now() + Duration::from_millis(100);
        }
    }

    bar.finish_and_clear();
    Ok(embed_count)
}

fn process_file(
    tx: &rusqlite::Transaction<'_>,
    fwm: &FileWriteMsg,
    now_ts: i64,
    chunk_info: &mut HashMap<(usize, usize), (i64, Option<i64>, String)>,
    pending_embed: &mut HashMap<(usize, usize), Vec<f32>>,
    embed_count: &mut usize,
) -> Result<()> {
    let existing_id = queries::get_file_id(tx, &fwm.path_str);
    if let Some(fid) = existing_id {
        queries::delete_file_children(tx, fid)?;
    }
    let file_id = queries::upsert_file(
        tx,
        &fwm.path_str,
        fwm.module.as_deref(),
        fwm.vendor.as_deref(),
        fwm.file_type_str,
        &fwm.content_hash,
        now_ts,
        fwm.byte_size,
    )?;

    let mut symbol_ids: Vec<i64> = Vec::new();
    for sym in &fwm.parsed.symbols {
        let extra = serde_json::json!({
            "params": sym.parameters.iter().map(|p| {
                serde_json::json!({"name": p.name, "type": p.type_hint})
            }).collect::<Vec<_>>(),
            "implements": sym.implements,
            "extends": sym.extends,
            "constructor_deps": sym.constructor_deps,
        });
        let sid = queries::insert_symbol(
            tx,
            file_id,
            sym.symbol_type.as_str(),
            &sym.fqn,
            &sym.local_name,
            sym.parent_fqn.as_deref(),
            Some(sym.line_start as i64),
            Some(sym.line_end as i64),
            sym.is_api,
            sym.return_type.as_deref(),
            Some(&extra.to_string()),
        )?;
        symbol_ids.push(sid);
    }

    for plugin in &fwm.parsed.di_plugins {
        queries::insert_di_plugin(tx, file_id, &plugin.plugin_name, &plugin.plugin_class, &plugin.target_class, plugin.sort_order, plugin.disabled)?;
    }
    for pref in &fwm.parsed.di_preferences {
        queries::insert_di_preference(tx, file_id, &pref.interface_fqn, &pref.impl_fqn)?;
    }
    for vt in &fwm.parsed.di_virtual_types {
        queries::insert_di_virtual_type(tx, file_id, &vt.virtual_name, &vt.base_type)?;
    }
    for obs in &fwm.parsed.observers {
        queries::insert_event_observer(tx, file_id, &obs.event_name, &obs.observer_name, &obs.observer_class, obs.disabled, &fwm.area)?;
    }
    for route in &fwm.parsed.routes {
        queries::insert_webapi_route(tx, file_id, &route.url_pattern, &route.http_method, &route.service_class, &route.service_method)?;
    }
    for attr in &fwm.parsed.ext_attrs {
        queries::insert_extension_attribute(tx, file_id, &attr.target_interface, &attr.attribute_code, &attr.attribute_type)?;
    }
    for (module_name, dep) in &fwm.parsed.module_deps {
        queries::insert_module_dep(tx, file_id, module_name, dep)?;
    }

    for (ci, chunk) in fwm.parsed.embed_chunks.iter().enumerate() {
        let symbol_db_id = chunk.symbol_id_hint.and_then(|h| symbol_ids.get(h).copied());
        queries::insert_fts(tx, file_id, symbol_db_id, ci as i64, &chunk.text)?;
        chunk_info.insert((fwm.file_idx, ci), (file_id, symbol_db_id, chunk.text.clone()));

        // Process any embedding that raced ahead of this file.
        if let Some(vec) = pending_embed.remove(&(fwm.file_idx, ci)) {
            queries::insert_vec_chunk(tx, file_id, symbol_db_id, &chunk.text, &vec)?;
            *embed_count += 1;
        }
    }
    Ok(())
}

fn process_embedding(
    tx: &rusqlite::Transaction<'_>,
    file_idx: usize,
    chunk_idx: usize,
    vec: &[f32],
    chunk_info: &mut HashMap<(usize, usize), (i64, Option<i64>, String)>,
    pending_embed: &mut HashMap<(usize, usize), Vec<f32>>,
    embed_count: &mut usize,
) -> Result<()> {
    if let Some((file_id, symbol_db_id, chunk_text)) = chunk_info.get(&(file_idx, chunk_idx)) {
        let (file_id, symbol_db_id) = (*file_id, *symbol_db_id);
        queries::insert_vec_chunk(tx, file_id, symbol_db_id, chunk_text, vec)?;
        *embed_count += 1;
    } else {
        // File not yet written — buffer until it arrives.
        pending_embed.insert((file_idx, chunk_idx), vec.to_vec());
    }
    Ok(())
}

// ── per-file parse result ────────────────────────────────────────────────────

struct ParsedFile {
    symbols: Vec<crate::indexer::php::extractor::PhpSymbol>,
    di_plugins: Vec<di::DiPlugin>,
    di_preferences: Vec<di::DiPreference>,
    di_virtual_types: Vec<di::DiVirtualType>,
    observers: Vec<events::EventObserver>,
    routes: Vec<webapi::WebapiRoute>,
    ext_attrs: Vec<ext_attr::ExtensionAttribute>,
    module_deps: Vec<(String, String)>,
    embed_chunks: Vec<EmbedChunk>,
}

fn parse_file(f: &ScannedFile) -> ParsedFile {
    let mut result = ParsedFile {
        symbols: Vec::new(),
        di_plugins: Vec::new(),
        di_preferences: Vec::new(),
        di_virtual_types: Vec::new(),
        observers: Vec::new(),
        routes: Vec::new(),
        ext_attrs: Vec::new(),
        module_deps: Vec::new(),
        embed_chunks: Vec::new(),
    };

    match f.file_type {
        FileType::Php => {
            if let Ok(mut php_parser) = parser::make_parser() {
                if let Some(tree) = parser::parse(&mut php_parser, f.content.as_bytes()) {
                    let mut extractor = Extractor::new(f.content.as_bytes());
                    result.symbols = extractor.extract(&tree);
                }
            }
            result.embed_chunks = Embedder::chunks_for_php(f, &result.symbols);
        }
        FileType::DiXml => {
            if let Ok(parsed) = di::parse(&f.content) {
                result.di_plugins = parsed.plugins;
                result.di_preferences = parsed.preferences;
                result.di_virtual_types = parsed.virtual_types;
            }
            result.embed_chunks = Embedder::chunks_for_xml(f);
        }
        FileType::EventsXml => {
            if let Ok(obs) = events::parse(&f.content) {
                result.observers = obs;
            }
            result.embed_chunks = Embedder::chunks_for_xml(f);
        }
        FileType::WebapiXml => {
            if let Ok(routes) = webapi::parse(&f.content) {
                result.routes = routes;
            }
            result.embed_chunks = Embedder::chunks_for_xml(f);
        }
        FileType::ExtAttrXml => {
            if let Ok(attrs) = ext_attr::parse(&f.content) {
                result.ext_attrs = attrs;
            }
            result.embed_chunks = Embedder::chunks_for_xml(f);
        }
        FileType::ModuleXml => {
            if let Ok(Some(info)) = module_xml::parse(&f.content) {
                for dep in &info.deps {
                    result.module_deps.push((info.name.clone(), dep.clone()));
                }
            }
            result.embed_chunks = Embedder::chunks_for_xml(f);
        }
        FileType::OtherXml => {
            result.embed_chunks = Embedder::chunks_for_xml(f);
        }
    }

    result
}
