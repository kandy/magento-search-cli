use anyhow::Result;

#[derive(Debug, Clone)]
pub struct EventObserver {
    pub event_name: String,
    pub observer_name: String,
    pub observer_class: String,
    pub disabled: bool,
}

pub fn parse(content: &str) -> Result<Vec<EventObserver>> {
    let doc = roxmltree::Document::parse(content)?;
    let mut observers = Vec::new();

    for node in doc.descendants() {
        if node.tag_name().name() == "event" {
            let event_name = match node.attribute("name") {
                Some(n) => n.to_string(),
                None => continue,
            };
            for child in node.children() {
                if child.tag_name().name() == "observer" {
                    let observer_name = child.attribute("name").unwrap_or("").to_string();
                    let observer_class = child.attribute("instance").unwrap_or("").to_string();
                    if observer_name.is_empty() || observer_class.is_empty() {
                        continue;
                    }
                    let disabled =
                        child.attribute("disabled").map(|v| v == "true").unwrap_or(false);
                    observers.push(EventObserver {
                        event_name: event_name.clone(),
                        observer_name,
                        observer_class,
                        disabled,
                    });
                }
            }
        }
    }

    Ok(observers)
}
