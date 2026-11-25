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
