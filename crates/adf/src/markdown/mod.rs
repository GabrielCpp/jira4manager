mod inline;
mod merge;
mod read;
mod write;

use serde_json::{Value, json};

pub use write::to_markdown;

#[must_use]
pub fn from_markdown(text: &str) -> Option<Value> {
    from_markdown_over(text, None)
}

#[must_use]
pub fn from_markdown_over(text: &str, opened: Option<&Value>) -> Option<Value> {
    let editable = opened.filter(|doc| to_markdown(Some(doc)).is_some());
    if text.trim().is_empty() {
        return editable
            .filter(|doc| !crate::node::children(doc).is_empty())
            .filter(|doc| to_markdown(Some(doc)).is_some_and(|own| own.trim().is_empty()))
            .cloned();
    }
    let (parsed, read_text) = read::parse(text, &read::Opened::of(opened));
    let content = match editable {
        Some(doc) => merge::over(parsed, crate::node::children(doc), &read_text),
        None => parsed.into_iter().map(|block| block.value).collect(),
    };
    if content.is_empty() {
        return None;
    }
    Some(json!({ "type": "doc", "version": 1, "content": content }))
}
