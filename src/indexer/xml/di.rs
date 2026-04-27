use anyhow::Result;

#[derive(Debug, Clone)]
pub struct DiPlugin {
    pub plugin_name: String,
    pub plugin_class: String,
    pub target_class: String,
    pub sort_order: i64,
    pub disabled: bool,
}

#[derive(Debug, Clone)]
pub struct DiPreference {
    pub interface_fqn: String,
    pub impl_fqn: String,
}

#[derive(Debug, Clone)]
pub struct DiVirtualType {
    pub virtual_name: String,
    pub base_type: String,
}

#[derive(Debug, Default)]
pub struct DiParseResult {
    pub plugins: Vec<DiPlugin>,
    pub preferences: Vec<DiPreference>,
    pub virtual_types: Vec<DiVirtualType>,
}

pub fn parse(content: &str) -> Result<DiParseResult> {
    let doc = roxmltree::Document::parse(content)?;
    let mut result = DiParseResult::default();

    for node in doc.descendants() {
        match node.tag_name().name() {
            "type" => {
                let type_name = match node.attribute("name") {
                    Some(n) => n,
                    None => continue,
                };
                // Plugins declared inside <type name="...">
                for child in node.children() {
                    if child.tag_name().name() == "plugin" {
                        let plugin_name = child.attribute("name").unwrap_or("").to_string();
                        let plugin_class = child.attribute("type").unwrap_or("").to_string();
                        if plugin_name.is_empty() || plugin_class.is_empty() {
                            continue;
                        }
                        let sort_order = child
                            .attribute("sortOrder")
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(0i64);
                        let disabled = child
                            .attribute("disabled")
                            .map(|v| v == "true")
                            .unwrap_or(false);
                        result.plugins.push(DiPlugin {
                            plugin_name,
                            plugin_class,
                            target_class: type_name.to_string(),
                            sort_order,
                            disabled,
                        });
                    }
                }
            }
            "preference" => {
                let interface_fqn = node.attribute("for").unwrap_or("").to_string();
                let impl_fqn = node.attribute("type").unwrap_or("").to_string();
                if !interface_fqn.is_empty() && !impl_fqn.is_empty() {
                    result.preferences.push(DiPreference { interface_fqn, impl_fqn });
                }
            }
            "virtualType" => {
                let virtual_name = node.attribute("name").unwrap_or("").to_string();
                let base_type = node.attribute("type").unwrap_or("").to_string();
                if !virtual_name.is_empty() && !base_type.is_empty() {
                    result.virtual_types.push(DiVirtualType { virtual_name, base_type });
                }
            }
            _ => {}
        }
    }

    Ok(result)
}
