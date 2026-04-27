use anyhow::Result;

#[derive(Debug, Clone)]
pub struct ExtensionAttribute {
    pub target_interface: String,
    pub attribute_code: String,
    pub attribute_type: String,
}

pub fn parse(content: &str) -> Result<Vec<ExtensionAttribute>> {
    let doc = roxmltree::Document::parse(content)?;
    let mut attrs = Vec::new();

    for node in doc.descendants() {
        if node.tag_name().name() == "extension_attributes" {
            let target_interface = match node.attribute("for") {
                Some(v) => v.to_string(),
                None => continue,
            };
            for child in node.children() {
                if child.tag_name().name() == "attribute" {
                    let code = child.attribute("code").unwrap_or("").to_string();
                    let attr_type = child.attribute("type").unwrap_or("").to_string();
                    if !code.is_empty() && !attr_type.is_empty() {
                        attrs.push(ExtensionAttribute {
                            target_interface: target_interface.clone(),
                            attribute_code: code,
                            attribute_type: attr_type,
                        });
                    }
                }
            }
        }
    }

    Ok(attrs)
}
