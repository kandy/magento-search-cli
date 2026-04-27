use crate::embed_device::{self, Device};
use crate::indexer::php::extractor::{PhpSymbol, SymbolType};
use crate::indexer::scanner::ScannedFile;
use anyhow::Result;
use fastembed::{EmbeddingModel, InitOptions, TextEmbedding};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Clone)]
pub struct EmbedChunk {
    pub symbol_id_hint: Option<usize>, // index into the PhpSymbol vec for this file
    pub text: String,
}

static MODEL: OnceLock<Arc<Mutex<TextEmbedding>>> = OnceLock::new();

/// Returns the shared model, initialising it on first call.
/// Subsequent calls with a different `device` reuse the first device chosen.
pub fn get_or_init_model(device: Device) -> Result<Arc<Mutex<TextEmbedding>>> {
    if let Some(m) = MODEL.get() {
        return Ok(Arc::clone(m));
    }
    let providers = embed_device::execution_providers(device);
    let model = TextEmbedding::try_new(
        InitOptions::new(EmbeddingModel::JinaEmbeddingsV2BaseCode)
            .with_show_download_progress(true)
            .with_execution_providers(providers),
    )?;
    let arc = Arc::new(Mutex::new(model));
    Ok(Arc::clone(MODEL.get_or_init(|| arc)))
}

pub struct Embedder {
    model: Arc<Mutex<TextEmbedding>>,
}

impl Embedder {
    pub fn new(device: Device) -> Result<Self> {
        Ok(Self { model: get_or_init_model(device)? })
    }

    pub fn embed_batch(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        Ok(self.model.lock().unwrap().embed(texts.to_vec(), Some(32))?)
    }

    pub fn chunks_for_php(file: &ScannedFile, symbols: &[PhpSymbol]) -> Vec<EmbedChunk> {
        let class_symbols: Vec<(usize, &PhpSymbol)> = symbols
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                matches!(s.symbol_type, SymbolType::Class | SymbolType::Interface | SymbolType::Trait)
            })
            .collect();

        if class_symbols.is_empty() {
            return sliding_window_chunks(&file.content, None);
        }

        class_symbols
            .iter()
            .map(|(idx, sym)| {
                let methods: Vec<&PhpSymbol> = symbols
                    .iter()
                    .filter(|s| {
                        matches!(s.symbol_type, SymbolType::Method)
                            && s.parent_fqn.as_deref() == Some(&sym.fqn)
                    })
                    .collect();
                let text = build_class_chunk(sym, &methods, file.module.as_deref());
                EmbedChunk { symbol_id_hint: Some(*idx), text }
            })
            .collect()
    }

    pub fn chunks_for_xml(file: &ScannedFile) -> Vec<EmbedChunk> {
        let text = format!(
            "[File: {}]\n[Module: {}]\n[Type: {}]\n{}",
            file.path.display(),
            file.module.as_deref().unwrap_or("unknown"),
            file.file_type.as_str(),
            &file.content[..file.content.len().min(2000)]
        );
        vec![EmbedChunk { symbol_id_hint: None, text }]
    }
}

fn build_class_chunk(sym: &PhpSymbol, methods: &[&PhpSymbol], module: Option<&str>) -> String {
    let mut parts = Vec::new();

    parts.push(format!("[Namespace: {}]", namespace_of(&sym.fqn, &sym.local_name)));
    parts.push(format!("[Module: {}]", module.unwrap_or("unknown")));
    parts.push(format!(
        "[Type: {} {}{}{}]",
        sym.symbol_type.as_str(),
        sym.local_name,
        sym.extends.as_deref().map(|e| format!(" extends {e}")).unwrap_or_default(),
        if sym.implements.is_empty() {
            String::new()
        } else {
            format!(" implements {}", sym.implements.join(", "))
        }
    ));

    if let Some(doc) = &sym.docblock {
        let summary = doc
            .lines()
            .find(|l| {
                let t = l.trim().trim_start_matches('*').trim();
                !t.is_empty() && !t.starts_with('/') && !t.starts_with('@')
            })
            .map(|l| l.trim().trim_start_matches('*').trim())
            .unwrap_or("");
        if !summary.is_empty() {
            parts.push(format!("[Docblock: {summary}]"));
        }
    }

    if !sym.constructor_deps.is_empty() {
        parts.push(format!("[Dependencies: {}]", sym.constructor_deps.join(", ")));
    }

    if !methods.is_empty() {
        let method_sigs: Vec<String> = methods
            .iter()
            .map(|m| {
                let params = m
                    .parameters
                    .iter()
                    .map(|p| {
                        format!(
                            "{}{}",
                            p.type_hint.as_deref().map(|t| format!("{t} ")).unwrap_or_default(),
                            p.name
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                format!(
                    "{}({}){}",
                    m.local_name,
                    params,
                    m.return_type.as_deref().map(|r| format!(": {r}")).unwrap_or_default()
                )
            })
            .collect();
        parts.push(format!("[Methods: {}]", method_sigs.join("; ")));
    }

    if !sym.dispatched_events.is_empty() {
        parts.push(format!("[Dispatches: {}]", sym.dispatched_events.join(", ")));
    }

    parts.join("\n")
}

fn namespace_of(fqn: &str, local_name: &str) -> String {
    if fqn.len() > local_name.len() + 1 {
        fqn[..fqn.len() - local_name.len() - 1].to_string()
    } else {
        String::new()
    }
}

fn sliding_window_chunks(content: &str, symbol_idx: Option<usize>) -> Vec<EmbedChunk> {
    const WINDOW: usize = 2048; // chars
    const OVERLAP: usize = 512;

    let chars: Vec<char> = content.chars().collect();
    if chars.len() <= WINDOW {
        return vec![EmbedChunk { symbol_id_hint: symbol_idx, text: content.to_string() }];
    }

    let mut chunks = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        let end = (start + WINDOW).min(chars.len());
        let text: String = chars[start..end].iter().collect();
        chunks.push(EmbedChunk { symbol_id_hint: symbol_idx, text });
        if end == chars.len() {
            break;
        }
        start += WINDOW - OVERLAP;
    }
    chunks
}
