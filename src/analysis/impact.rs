use crate::analysis::types::{
    FileReference, ImpactResult, ObserverImpact, PluginImpact, PreferenceImpact, ResolvedTarget,
};
use crate::db::queries;
use anyhow::Result;
use rusqlite::Connection;
use std::collections::{HashSet, VecDeque};

pub fn analyze(
    conn: &Connection,
    target: ResolvedTarget,
    max_depth: u32,
) -> Result<ImpactResult> {
    let mut visited: HashSet<String> = HashSet::new();
    let mut queue: VecDeque<(String, u32)> = VecDeque::new();

    let mut plugins: Vec<PluginImpact> = Vec::new();
    let mut preferences: Vec<PreferenceImpact> = Vec::new();
    let mut observers: Vec<ObserverImpact> = Vec::new();
    let mut references: Vec<FileReference> = Vec::new();

    queue.push_back((target.fqn.clone(), 0));

    while let Some((fqn, depth)) = queue.pop_front() {
        if visited.contains(&fqn) || depth > max_depth {
            continue;
        }
        visited.insert(fqn.clone());

        // Plugins of this class
        for row in queries::get_plugins_of(conn, &fqn)? {
            if depth < max_depth {
                queue.push_back((row.plugin_class.clone(), depth + 1));
            }
            plugins.push(PluginImpact {
                plugin_class: row.plugin_class,
                plugin_name: row.plugin_name,
                sort_order: row.sort_order,
                disabled: row.disabled,
                module: row.module,
                depth,
            });
        }

        // Preferences (who implements/overrides this interface/class)
        for row in queries::get_implementations_of(conn, &fqn)? {
            preferences.push(PreferenceImpact { impl_fqn: row.impl_fqn, module: row.module });
        }

        // At depth 0 only: textual references + dispatched events
        if depth == 0 {
            let local_name = fqn.split('\\').last().unwrap_or(&fqn);
            let ref_rows = queries::fts_references(conn, local_name)?;
            for (path, module) in ref_rows {
                let is_test = path.contains("Test/") || path.contains("/Test");
                references.push(FileReference { path, module, is_test });
            }

            // Find dispatched events from symbols
            let dispatched = find_dispatched_events(conn, &fqn)?;
            for event_name in dispatched {
                for row in queries::get_observers_of_event(conn, &event_name)? {
                    observers.push(ObserverImpact {
                        event_name: event_name.clone(),
                        observer_class: row.observer_class,
                        observer_name: row.observer_name,
                        disabled: row.disabled,
                        area: row.area,
                        module: row.module,
                    });
                }
            }
        }
    }

    let test_files: Vec<String> = references
        .iter()
        .filter(|r| r.is_test)
        .map(|r| r.path.clone())
        .collect();

    Ok(ImpactResult { target, plugins, preferences, observers, references, test_files })
}

fn find_dispatched_events(conn: &Connection, class_fqn: &str) -> Result<Vec<String>> {
    // symbols.extra_json is not stored with events; instead we look at the
    // chunk text in vec_chunks which contains [Dispatches: ...] lines
    use rusqlite::params;
    let mut stmt = conn.prepare(
        "SELECT vc.chunk_text FROM vec_chunks vc
         JOIN symbols s ON vc.symbol_id = s.id
         WHERE s.fqn = ?1",
    )?;
    let texts: Vec<String> = stmt
        .query_map(params![class_fqn], |r| r.get(0))?
        .filter_map(|r| r.ok())
        .collect();

    let mut events = Vec::new();
    for text in texts {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("[Dispatches: ") {
                let rest = rest.trim_end_matches(']');
                for event in rest.split(", ") {
                    if !event.is_empty() {
                        events.push(event.to_string());
                    }
                }
            }
        }
    }
    Ok(events)
}
