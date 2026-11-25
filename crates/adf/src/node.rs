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
