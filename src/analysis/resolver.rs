use crate::analysis::types::ResolvedTarget;
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection};

pub fn resolve(conn: &Connection, input: &str) -> Result<ResolvedTarget> {
    // 1. File path: contains a forward-slash (Unix path separator)
    if input.contains('/') || input.ends_with(".php") || input.ends_with(".xml") {
        return resolve_by_path(conn, input);
    }

    // 2. Class::method (PHP FQN with method)
    if input.contains("::") {
        let parts: Vec<&str> = input.splitn(2, "::").collect();
        return resolve_method(conn, parts[0], parts[1]);
    }

    // 3. PHP FQN with namespace separator (backslash)
    if input.contains('\\') {
        return resolve_class(conn, input);
    }

    // 4. Short local name fallback
    resolve_by_local_name(conn, input)
}

fn resolve_by_path(conn: &Connection, path: &str) -> Result<ResolvedTarget> {
    let row: Option<(i64, Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT id, module, path FROM files WHERE path = ?1 OR path LIKE ?2",
            params![path, format!("%{path}")],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();

    let (file_id, module, full_path) = row.ok_or_else(|| anyhow!("File not found: {path}"))?;
    let path_used = full_path.unwrap_or_else(|| path.to_string());

    // Try to get first class symbol for this file
    let sym: Option<(String, String, String)> = conn
        .query_row(
            "SELECT fqn, local_name, symbol_type FROM symbols
             WHERE file_id = ?1 AND symbol_type IN ('class','interface','trait')
             LIMIT 1",
            params![file_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();

    let (fqn, local_name, symbol_type) = sym
        .map(|(f, l, t)| (f, l, Some(t)))
        .unwrap_or_else(|| (path_used.clone(), path_used.clone(), None));

    Ok(ResolvedTarget {
        input: path.to_string(),
        fqn,
        local_name,
        file_path: Some(path_used),
        module,
        symbol_type,
    })
}

fn resolve_class(conn: &Connection, fqn: &str) -> Result<ResolvedTarget> {
    let row: Option<(String, String, String, Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT s.fqn, s.local_name, s.symbol_type, f.path, f.module
             FROM symbols s JOIN files f ON s.file_id = f.id
             WHERE s.fqn = ?1 AND s.symbol_type IN ('class','interface','trait')
             LIMIT 1",
            params![fqn],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .ok();

    let (fqn_out, local_name, sym_type, file_path, module) =
        row.ok_or_else(|| anyhow!("Class not found in index: {fqn}"))?;

    Ok(ResolvedTarget {
        input: fqn.to_string(),
        fqn: fqn_out,
        local_name,
        file_path,
        module,
        symbol_type: Some(sym_type),
    })
}

fn resolve_method(conn: &Connection, class: &str, method: &str) -> Result<ResolvedTarget> {
    let method_fqn = format!("{class}::{method}");
    let row: Option<(String, String, Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT s.fqn, s.symbol_type, f.path, f.module
             FROM symbols s JOIN files f ON s.file_id = f.id
             WHERE s.fqn = ?1 AND s.symbol_type = 'method'
             LIMIT 1",
            params![method_fqn],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .ok();

    let (fqn_out, sym_type, file_path, module) =
        row.ok_or_else(|| anyhow!("Method not found: {method_fqn}"))?;

    Ok(ResolvedTarget {
        input: method_fqn.clone(),
        fqn: fqn_out,
        local_name: method.to_string(),
        file_path,
        module,
        symbol_type: Some(sym_type),
    })
}

fn resolve_by_local_name(conn: &Connection, name: &str) -> Result<ResolvedTarget> {
    let row: Option<(String, String, String, Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT s.fqn, s.local_name, s.symbol_type, f.path, f.module
             FROM symbols s JOIN files f ON s.file_id = f.id
             WHERE s.local_name = ?1 AND s.symbol_type IN ('class','interface','trait')
             LIMIT 1",
            params![name],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .ok();

    let (fqn, local_name, sym_type, file_path, module) =
        row.ok_or_else(|| anyhow!("Symbol not found: {name}"))?;

    Ok(ResolvedTarget {
        input: name.to_string(),
        fqn,
        local_name,
        file_path,
        module,
        symbol_type: Some(sym_type),
    })
}
