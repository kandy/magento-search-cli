use anyhow::Result;

#[derive(Debug, Clone)]
pub struct ModuleInfo {
    pub name: String,
    pub deps: Vec<String>,
}

pub fn parse(content: &str) -> Result<Option<ModuleInfo>> {
    let doc = roxmltree::Document::parse(content)?;

    for node in doc.descendants() {
        if node.tag_name().name() == "module" {
            let name = match node.attribute("name") {
                Some(n) => n.to_string(),
                None => continue,
            };
            let mut deps = Vec::new();
            for child in node.descendants() {
                if child.tag_name().name() == "module" && child.parent().map(|p| p.tag_name().name()) == Some("sequence") {
                    if let Some(dep) = child.attribute("name") {
                        deps.push(dep.to_string());
                    }
                }
            }
            return Ok(Some(ModuleInfo { name, deps }));
        }
    }

    Ok(None)
}
