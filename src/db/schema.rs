use anyhow::Result;
use rusqlite::Connection;

const SCHEMA_VERSION: i64 = 1;

pub fn ensure(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_meta (
            key   TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );",
    )?;

    let version: i64 = conn
        .query_row(
            "SELECT CAST(value AS INTEGER) FROM schema_meta WHERE key = 'version'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);

    if version < SCHEMA_VERSION {
        create_tables(conn)?;
        conn.execute(
            "INSERT OR REPLACE INTO schema_meta (key, value) VALUES ('version', ?1)",
            [SCHEMA_VERSION.to_string()],
        )?;
    }
    Ok(())
}

fn create_tables(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS files (
            id           INTEGER PRIMARY KEY,
            path         TEXT NOT NULL UNIQUE,
            module       TEXT,
            vendor       TEXT,
            file_type    TEXT NOT NULL,
            content_hash TEXT NOT NULL,
            last_indexed INTEGER NOT NULL,
            byte_size    INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_files_path   ON files(path);
        CREATE INDEX IF NOT EXISTS idx_files_module ON files(module);

        CREATE TABLE IF NOT EXISTS symbols (
            id          INTEGER PRIMARY KEY,
            file_id     INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
            symbol_type TEXT NOT NULL,
            fqn         TEXT NOT NULL,
            local_name  TEXT NOT NULL,
            parent_fqn  TEXT,
            line_start  INTEGER,
            line_end    INTEGER,
            is_api      INTEGER NOT NULL DEFAULT 0,
            return_type TEXT,
            extra_json  TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_symbols_fqn    ON symbols(fqn);
        CREATE INDEX IF NOT EXISTS idx_symbols_type   ON symbols(symbol_type);
        CREATE INDEX IF NOT EXISTS idx_symbols_parent ON symbols(parent_fqn);
        CREATE INDEX IF NOT EXISTS idx_symbols_file   ON symbols(file_id);

        CREATE VIRTUAL TABLE IF NOT EXISTS fts_content USING fts5(
            file_id  UNINDEXED,
            symbol_id UNINDEXED,
            chunk_id  UNINDEXED,
            content,
            tokenize='porter unicode61'
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS vec_embeddings USING vec0(
            embedding float[768]
        );
        CREATE TABLE IF NOT EXISTS vec_chunks (
            rowid      INTEGER PRIMARY KEY,
            file_id    INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
            symbol_id  INTEGER REFERENCES symbols(id) ON DELETE SET NULL,
            chunk_text TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_vec_chunks_file ON vec_chunks(file_id);

        CREATE TABLE IF NOT EXISTS di_plugins (
            id           INTEGER PRIMARY KEY,
            file_id      INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
            plugin_name  TEXT NOT NULL,
            plugin_class TEXT NOT NULL,
            target_class TEXT NOT NULL,
            sort_order   INTEGER NOT NULL DEFAULT 0,
            disabled     INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS idx_plugins_target ON di_plugins(target_class);
        CREATE INDEX IF NOT EXISTS idx_plugins_class  ON di_plugins(plugin_class);

        CREATE TABLE IF NOT EXISTS di_preferences (
            id            INTEGER PRIMARY KEY,
            file_id       INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
            interface_fqn TEXT NOT NULL,
            impl_fqn      TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_prefs_iface ON di_preferences(interface_fqn);
        CREATE INDEX IF NOT EXISTS idx_prefs_impl  ON di_preferences(impl_fqn);

        CREATE TABLE IF NOT EXISTS di_virtual_types (
            id           INTEGER PRIMARY KEY,
            file_id      INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
            virtual_name TEXT NOT NULL,
            base_type    TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_vtypes_name ON di_virtual_types(virtual_name);

        CREATE TABLE IF NOT EXISTS event_observers (
            id             INTEGER PRIMARY KEY,
            file_id        INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
            event_name     TEXT NOT NULL,
            observer_name  TEXT NOT NULL,
            observer_class TEXT NOT NULL,
            disabled       INTEGER NOT NULL DEFAULT 0,
            area           TEXT NOT NULL DEFAULT 'global'
        );
        CREATE INDEX IF NOT EXISTS idx_obs_event ON event_observers(event_name);
        CREATE INDEX IF NOT EXISTS idx_obs_class ON event_observers(observer_class);

        CREATE TABLE IF NOT EXISTS webapi_routes (
            id             INTEGER PRIMARY KEY,
            file_id        INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
            url_pattern    TEXT NOT NULL,
            http_method    TEXT NOT NULL,
            service_class  TEXT NOT NULL,
            service_method TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_routes_class ON webapi_routes(service_class);

        CREATE TABLE IF NOT EXISTS extension_attributes (
            id               INTEGER PRIMARY KEY,
            file_id          INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
            target_interface TEXT NOT NULL,
            attribute_code   TEXT NOT NULL,
            attribute_type   TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_ext_attr_target ON extension_attributes(target_interface);

        CREATE TABLE IF NOT EXISTS module_deps (
            id          INTEGER PRIMARY KEY,
            file_id     INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
            module_name TEXT NOT NULL,
            depends_on  TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_deps_module  ON module_deps(module_name);
        CREATE INDEX IF NOT EXISTS idx_deps_depends ON module_deps(depends_on);
        ",
    )?;
    Ok(())
}
