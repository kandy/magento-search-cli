use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedTarget {
    pub input: String,
    pub fqn: String,
    pub local_name: String,
    pub file_path: Option<String>,
    pub module: Option<String>,
    pub symbol_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginImpact {
    pub plugin_class: String,
    pub plugin_name: String,
    pub sort_order: i64,
    pub disabled: bool,
    pub module: Option<String>,
    pub depth: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreferenceImpact {
    pub impl_fqn: String,
    pub module: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObserverImpact {
    pub event_name: String,
    pub observer_class: String,
    pub observer_name: String,
    pub disabled: bool,
    pub area: String,
    pub module: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileReference {
    pub path: String,
    pub module: Option<String>,
    pub is_test: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImpactResult {
    pub target: ResolvedTarget,
    pub plugins: Vec<PluginImpact>,
    pub preferences: Vec<PreferenceImpact>,
    pub observers: Vec<ObserverImpact>,
    pub references: Vec<FileReference>,
    pub test_files: Vec<String>,
}
