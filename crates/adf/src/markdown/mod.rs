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
    let mut content = match editable {
        Some(doc) => merge::over(parsed, crate::node::children(doc), &read_text),
        None => parsed.into_iter().map(|block| block.value).collect(),
    };
    if content.is_empty() {
        return None;
    }
    for block in &mut content {
        start_no_item_with_a_list(block);
    }
    Some(json!({ "type": "doc", "version": 1, "content": content }))
}

fn source_lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n')
        .flat_map(|line| line.strip_suffix('\r').unwrap_or(line).split('\r'))
}

fn start_no_item_with_a_list(node: &mut Value) {
    let item = crate::node::kind(node) == "listItem";
    let Some(content) = node.get_mut("content").and_then(Value::as_array_mut) else {
        return;
    };
    let list_first = content.first().is_some_and(|first| {
        matches!(
            crate::node::kind(first),
            "bulletList" | "orderedList" | "taskList"
        )
    });
    if item && list_first {
        content.insert(0, json!({ "type": "paragraph" }));
    }
    for child in content {
        start_no_item_with_a_list(child);
    }
}
