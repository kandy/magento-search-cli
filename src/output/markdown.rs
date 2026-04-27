use crate::analysis::types::ImpactResult;
use crate::db::queries::IndexStats;
use crate::search::enricher::EnrichedResult;
use comfy_table::{Cell, Table};

pub fn print_search(results: &[EnrichedResult]) {
    if results.is_empty() {
        println!("No results found.");
        return;
    }

    println!("## Search Results\n");

    let mut table = Table::new();
    table.set_header(vec!["#", "Path", "Module", "Score", "Flags"]);

    for (i, r) in results.iter().enumerate() {
        let mut flags = Vec::new();
        if r.stale {
            flags.push("[STALE]");
        }
        if r.deleted {
            flags.push("[DELETED]");
        }
        if r.bm25_rank.is_some() {
            flags.push("BM25");
        }
        if r.vec_rank.is_some() {
            flags.push("VEC");
        }

        table.add_row(vec![
            Cell::new(i + 1),
            Cell::new(shorten_path(&r.path, 60)),
            Cell::new(r.module.as_deref().unwrap_or("-")),
            Cell::new(format!("{:.4}", r.score)),
            Cell::new(flags.join(" ")),
        ]);
    }

    println!("{table}\n");

    // Show chunk previews
    for (i, r) in results.iter().enumerate() {
        if let Some(text) = &r.chunk_text {
            println!("### {}. `{}`", i + 1, r.path);
            if r.stale {
                println!("> **[STALE]** File modified since last indexing.");
            }
            let preview = &text[..text.len().min(400)];
            println!("```\n{preview}\n```\n");
        }
    }
}

pub fn print_impact(result: &ImpactResult) {
    println!("## Impact Analysis: `{}`\n", result.target.fqn);

    if let Some(f) = &result.target.file_path {
        println!("**File:** `{f}`");
    }
    if let Some(m) = &result.target.module {
        println!("**Module:** `{m}`");
    }
    println!();

    // Plugins
    println!("### Plugins (classes that intercept this)\n");
    if result.plugins.is_empty() {
        println!("_none_\n");
    } else {
        let mut table = Table::new();
        table.set_header(vec!["Plugin Class", "Name", "Sort", "Module", "Disabled", "Depth"]);
        for p in &result.plugins {
            table.add_row(vec![
                Cell::new(&p.plugin_class),
                Cell::new(&p.plugin_name),
                Cell::new(p.sort_order),
                Cell::new(p.module.as_deref().unwrap_or("-")),
                Cell::new(if p.disabled { "yes" } else { "no" }),
                Cell::new(p.depth),
            ]);
        }
        println!("{table}\n");
    }

    // Preferences
    println!("### DI Preferences (implementations / overrides)\n");
    if result.preferences.is_empty() {
        println!("_none_\n");
    } else {
        let mut table = Table::new();
        table.set_header(vec!["Implementation FQN", "Module"]);
        for p in &result.preferences {
            table.add_row(vec![
                Cell::new(&p.impl_fqn),
                Cell::new(p.module.as_deref().unwrap_or("-")),
            ]);
        }
        println!("{table}\n");
    }

    // Observers
    println!("### Event Observers triggered by this class\n");
    if result.observers.is_empty() {
        println!("_none_\n");
    } else {
        let mut table = Table::new();
        table.set_header(vec!["Event", "Observer Class", "Name", "Area", "Module", "Disabled"]);
        for o in &result.observers {
            table.add_row(vec![
                Cell::new(&o.event_name),
                Cell::new(&o.observer_class),
                Cell::new(&o.observer_name),
                Cell::new(&o.area),
                Cell::new(o.module.as_deref().unwrap_or("-")),
                Cell::new(if o.disabled { "yes" } else { "no" }),
            ]);
        }
        println!("{table}\n");
    }

    // Textual references
    let non_test: Vec<_> = result.references.iter().filter(|r| !r.is_test).collect();
    println!("### Textual References ({} files)\n", non_test.len());
    for r in &non_test {
        println!("- `{}`", r.path);
    }
    println!();

    // Test files
    println!("### Test Files ({})\n", result.test_files.len());
    for t in &result.test_files {
        println!("- `{t}`");
    }
    println!();
}

pub fn print_status(stats: &IndexStats, db_path: &str, last_indexed: Option<i64>) {
    println!("## Index Status\n");

    let last = last_indexed
        .map(|ts| {
            let secs = ts;
            format!("Unix epoch {secs}")
        })
        .unwrap_or_else(|| "never".to_string());

    println!("**DB:** `{db_path}`");
    println!("**Last indexed:** {last}\n");

    let mut table = Table::new();
    table.set_header(vec!["Metric", "Count"]);
    table.add_row(vec![Cell::new("Files"), Cell::new(stats.total_files)]);
    table.add_row(vec![Cell::new("Symbols"), Cell::new(stats.total_symbols)]);
    table.add_row(vec![Cell::new("FTS chunks"), Cell::new(stats.total_fts)]);
    table.add_row(vec![Cell::new("Vector chunks"), Cell::new(stats.total_vec)]);
    table.add_row(vec![Cell::new("DI plugins"), Cell::new(stats.total_plugins)]);
    table.add_row(vec![Cell::new("DI preferences"), Cell::new(stats.total_preferences)]);
    table.add_row(vec![Cell::new("Event observers"), Cell::new(stats.total_observers)]);
    table.add_row(vec![Cell::new("REST routes"), Cell::new(stats.total_routes)]);
    println!("{table}");
}

fn shorten_path(path: &str, max: usize) -> String {
    if path.len() <= max {
        return path.to_string();
    }
    format!("…{}", &path[path.len() - max..])
}
