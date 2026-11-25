#![allow(dead_code)]

use serde_json::{Value, json};

pub fn doc(content: &Value) -> Value {
    json!({ "type": "doc", "version": 1, "content": content })
}

pub fn paragraph(parts: &Value) -> Value {
    json!({ "type": "paragraph", "content": parts })
}

pub fn text(value: &str) -> Value {
    json!({ "type": "text", "text": value })
}

pub fn marked(value: &str, marks: &[&str]) -> Value {
    let marks: Vec<Value> = marks.iter().map(|kind| json!({ "type": kind })).collect();
    json!({ "type": "text", "text": value, "marks": marks })
}

pub fn hard_break() -> Value {
    json!({ "type": "hardBreak" })
}

pub fn parts_doc(parts: Vec<Value>) -> Value {
    doc(&json!([paragraph(&Value::Array(parts))]))
}

pub fn without_ids(mut value: Value) -> Value {
    strip(&mut value);
    value
}

fn strip(value: &mut Value) {
    if let Some(node) = value.as_object_mut() {
        if let Some(attrs) = node.get_mut("attrs").and_then(Value::as_object_mut) {
            attrs.remove("localId");
            if attrs.is_empty() {
                node.remove("attrs");
            }
        }
        if let Some(content) = node.get_mut("content").and_then(Value::as_array_mut) {
            content.iter_mut().for_each(strip);
        }
    }
}

pub fn item(blocks: &Value) -> Value {
    json!({ "type": "listItem", "content": blocks })
}

pub fn heading(level: u8, parts: &Value) -> Value {
    json!({ "type": "heading", "attrs": { "level": level }, "content": parts })
}
