use serde_json::Value;

pub(crate) fn kind(node: &Value) -> &str {
    node.get("type").and_then(Value::as_str).unwrap_or_default()
}

pub(crate) fn children(node: &Value) -> &[Value] {
    node.get("content")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

pub(crate) fn own_text(node: &Value) -> &str {
    node.get("text").and_then(Value::as_str).unwrap_or_default()
}

pub(crate) fn attribute<'a>(node: &'a Value, name: &str) -> Option<&'a Value> {
    node.get("attrs").and_then(|attrs| attrs.get(name))
}

pub(crate) fn text_attribute<'a>(node: &'a Value, name: &str) -> Option<&'a str> {
    attribute(node, name).and_then(Value::as_str)
}

pub(crate) fn mention_name(node: &Value) -> &str {
    let stored = text_attribute(node, "text").unwrap_or_default();
    stored.strip_prefix('@').unwrap_or(stored)
}
