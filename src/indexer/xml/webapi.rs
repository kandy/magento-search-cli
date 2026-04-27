use anyhow::Result;

#[derive(Debug, Clone)]
pub struct WebapiRoute {
    pub url_pattern: String,
    pub http_method: String,
    pub service_class: String,
    pub service_method: String,
}

pub fn parse(content: &str) -> Result<Vec<WebapiRoute>> {
    let doc = roxmltree::Document::parse(content)?;
    let mut routes = Vec::new();

    for node in doc.descendants() {
        if node.tag_name().name() == "route" {
            let url_pattern = node.attribute("url").unwrap_or("").to_string();
            let http_method = node.attribute("method").unwrap_or("").to_uppercase();
            if url_pattern.is_empty() {
                continue;
            }
            for child in node.children() {
                if child.tag_name().name() == "service" {
                    let service_class = child.attribute("class").unwrap_or("").to_string();
                    let service_method = child.attribute("method").unwrap_or("").to_string();
                    if !service_class.is_empty() && !service_method.is_empty() {
                        routes.push(WebapiRoute {
                            url_pattern: url_pattern.clone(),
                            http_method: http_method.clone(),
                            service_class,
                            service_method,
                        });
                    }
                }
            }
        }
    }

    Ok(routes)
}
