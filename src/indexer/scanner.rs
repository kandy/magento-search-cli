use anyhow::Result;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use walkdir::{DirEntry, WalkDir};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileType {
    Php,
    DiXml,
    EventsXml,
    WebapiXml,
    ExtAttrXml,
    ModuleXml,
    OtherXml,
}

impl FileType {
    pub fn as_str(&self) -> &'static str {
        match self {
            FileType::Php => "php",
            FileType::DiXml => "di_xml",
            FileType::EventsXml => "events_xml",
            FileType::WebapiXml => "webapi_xml",
            FileType::ExtAttrXml => "ext_attr_xml",
            FileType::ModuleXml => "module_xml",
            FileType::OtherXml => "other_xml",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ScannedFile {
    pub path: PathBuf,
    pub module: Option<String>,
    pub vendor: Option<String>,
    pub file_type: FileType,
    pub content: String,
    pub content_hash: String,
    /// Area derived from path (e.g. etc/adminhtml → "adminhtml")
    pub area: String,
}

pub struct Scanner {
    root: PathBuf,
    exclude_vendor: bool,
    /// cache: directory → (module_name, vendor_name)
    module_cache: HashMap<PathBuf, Option<(String, String)>>,
}

impl Scanner {
    pub fn new(root: PathBuf, exclude_vendor: bool) -> Self {
        Self { root, exclude_vendor, module_cache: HashMap::new() }
    }

    pub fn scan(&mut self) -> Result<Vec<ScannedFile>> {
        let mut results = Vec::new();

        // Collect entries first (can't borrow self in filter_entry and then mutably in loop body)
        let root = self.root.clone();
        let exclude_vendor = self.exclude_vendor;

        for entry in WalkDir::new(&root)
            .follow_links(false)
            .into_iter()
            .filter_entry(move |e| should_descend(e, &root, exclude_vendor))
        {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => continue,
            };

            if !entry.file_type().is_file() {
                continue;
            }

            let path = entry.path();
            let Some(file_type) = classify_file(path) else {
                continue;
            };

            let content = match std::fs::read_to_string(path) {
                Ok(c) => c,
                Err(_) => continue,
            };

            let content_hash = sha256_hex(content.as_bytes());
            let (module, vendor) = self.detect_module(path);
            let area = detect_area(path);

            results.push(ScannedFile {
                path: path.to_path_buf(),
                module,
                vendor,
                file_type,
                content,
                content_hash,
                area,
            });
        }

        Ok(results)
    }

    fn detect_module(&mut self, file_path: &Path) -> (Option<String>, Option<String>) {
        let mut dir = file_path.parent().unwrap_or(file_path).to_path_buf();
        loop {
            if let Some(cached) = self.module_cache.get(&dir) {
                return match cached {
                    Some((m, v)) => (Some(m.clone()), Some(v.clone())),
                    None => (None, None),
                };
            }

            let reg = dir.join("registration.php");
            if reg.exists() {
                if let Ok(content) = std::fs::read_to_string(&reg) {
                    if let Some((module, vendor)) = parse_registration(&content) {
                        self.module_cache
                            .insert(dir.clone(), Some((module.clone(), vendor.clone())));
                        return (Some(module), Some(vendor));
                    }
                }
            }

            if dir == self.root || dir.parent().is_none() {
                self.module_cache.insert(dir, None);
                return (None, None);
            }

            let parent = dir.parent().unwrap().to_path_buf();
            self.module_cache.insert(dir, None);
            dir = parent;
        }
    }
}

fn should_descend(entry: &DirEntry, root: &Path, exclude_vendor: bool) -> bool {
    if !entry.file_type().is_dir() {
        return true;
    }
    let path = entry.path();
    let name = entry.file_name().to_string_lossy();

    if matches!(name.as_ref(), ".git" | "node_modules" | "generated" | "var" | "pub") {
        return false;
    }

    if name == "vendor" {
        return !exclude_vendor;
    }

    // Inside vendor/, only descend into vendor/magento/
    if let Ok(rel) = path.strip_prefix(root) {
        let parts: Vec<_> = rel.components().collect();
        if parts.len() >= 2 {
            let first = parts[0].as_os_str().to_string_lossy();
            if first == "vendor" {
                let vendor_name = parts[1].as_os_str().to_string_lossy();
                return vendor_name == "magento";
            }
        }
    }

    true
}

fn classify_file(path: &Path) -> Option<FileType> {
    let name = path.file_name()?.to_string_lossy();
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");

    match (ext, name.as_ref()) {
        ("php", _) => Some(FileType::Php),
        ("xml", "di.xml") => Some(FileType::DiXml),
        ("xml", "events.xml") => Some(FileType::EventsXml),
        ("xml", "webapi.xml") => Some(FileType::WebapiXml),
        ("xml", "extension_attributes.xml") => Some(FileType::ExtAttrXml),
        ("xml", "module.xml") => Some(FileType::ModuleXml),
        ("xml", _) => Some(FileType::OtherXml),
        _ => None,
    }
}

/// Extract area from path: etc/adminhtml/events.xml → "adminhtml"
fn detect_area(path: &Path) -> String {
    let parts: Vec<_> = path.components().collect();
    for (i, part) in parts.iter().enumerate() {
        if part.as_os_str() == "etc" {
            if let Some(next) = parts.get(i + 1) {
                let s = next.as_os_str().to_string_lossy();
                if matches!(s.as_ref(), "frontend" | "adminhtml" | "webapi_rest" | "crontab") {
                    return s.to_string();
                }
            }
        }
    }
    "global".to_string()
}

/// Parse: ComponentRegistrar::register(ComponentRegistrar::MODULE, 'Vendor_Name', __DIR__)
fn parse_registration(content: &str) -> Option<(String, String)> {
    let start = content.find("ComponentRegistrar::register")?;
    let snippet = &content[start..];
    let after_module = snippet.find("MODULE")?;
    let rest = &snippet[after_module + 6..];
    let after_comma = rest.find(',')? + 1;
    let rest2 = rest[after_comma..].trim_start();
    let quote_char = rest2.chars().next()?;
    if quote_char != '\'' && quote_char != '"' {
        return None;
    }
    let inner = &rest2[1..];
    let end = inner.find(quote_char)?;
    let full_name = &inner[..end]; // e.g. "Magento_MultiTenant"

    let parts: Vec<&str> = full_name.splitn(2, '_').collect();
    if parts.len() == 2 {
        Some((full_name.to_string(), parts[0].to_string()))
    } else {
        Some((full_name.to_string(), full_name.to_string()))
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}
