use anyhow::Result;
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::Once;

static SQLITE_VEC_INIT: Once = Once::new();

fn register_sqlite_vec() {
    SQLITE_VEC_INIT.call_once(|| {
        unsafe {
            rusqlite::ffi::sqlite3_auto_extension(Some(std::mem::transmute(
                sqlite_vec::sqlite3_vec_init as *const (),
            )));
        }
    });
}

pub fn open(db_path: &Path) -> Result<Connection> {
    register_sqlite_vec();

    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(db_path)?;
    conn.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA synchronous=NORMAL;",
    )?;
    Ok(conn)
}

pub fn default_db_path(magento_root: &Path) -> std::path::PathBuf {
    let root_str = magento_root
        .canonicalize()
        .unwrap_or_else(|_| magento_root.to_path_buf());
    let mut hasher = Sha256::new();
    hasher.update(root_str.to_string_lossy().as_bytes());
    let hash = hex::encode(&hasher.finalize()[..8]);
    dirs::home_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join(".magento-index")
        .join(hash)
        .join("index.db")
}
