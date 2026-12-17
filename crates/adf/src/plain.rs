use serde_json::Value;

use crate::names::kind_name;
use crate::node::{children, kind, own_text, text_attribute};

const ITEM_MARKER: &str = "- ";

struct Line {
    item: bool,
    text: String,
}

impl Line {
    fn into_text(self) -> String {
        if self.item {
            format!("{ITEM_MARKER}{}", self.text)
        } else {
            self.text
        }
    }
}

#[must_use]
pub fn plain_lines(doc: &Value) -> Vec<String> {
    lines_of(doc, false)
}

#[must_use]
pub fn named_lines(doc: &Value) -> Vec<String> {
    lines_of(doc, true)
}

fn lines_of(doc: &Value, named: bool) -> Vec<String> {
    let mut lines = Vec::new();
    blocks(doc, named, &mut lines);
    lines.into_iter().map(Line::into_text).collect()
}

fn name_of(node: &Value) -> Option<String> {
    if node.get("content").is_some() {
        return None;
    }
    Some(match (text_attribute(node, "url"), kind(node)) {
        (Some(address), _) => address.to_owned(),
        (None, "rule") => "---".to_owned(),
        (None, kind) => format!("[{}]", kind_name(kind)),
    })
}

fn push_text(text: &str, out: &mut Vec<Line>) {
    for line in text.split('\n') {
        if !line.trim().is_empty() {
            out.push(Line {
                item: false,
                text: line.to_owned(),
            });
        }
    }
}

fn inline_text(node: &Value, named: bool, out: &mut String) {
    match kind(node) {
        "text" => out.push_str(own_text(node)),
        "hardBreak" => out.push('\n'),
        _ => {
            let found = node
                .get("text")
                .and_then(Value::as_str)
                .or_else(|| text_attribute(node, "text"))
                .or_else(|| text_attribute(node, "url"));
            match found {
                Some(text) => out.push_str(text),
                None => match name_of(node).filter(|_| named) {
                    Some(name) => out.push_str(&name),
                    None => {
                        for child in children(node) {
                            inline_text(child, named, out);
                        }
                    }
                },
            }
        }
    }
}

fn inline_lines(node: &Value, named: bool, out: &mut Vec<Line>) {
    let mut text = String::new();
    for child in children(node) {
        inline_text(child, named, &mut text);
    }
    push_text(&text, out);
}

fn item(node: &Value, named: bool, out: &mut Vec<Line>) {
    let start = out.len();
    if matches!(kind(node), "taskItem" | "decisionItem") {
        inline_lines(node, named, out);
    } else {
        for child in children(node) {
            blocks(child, named, out);
        }
    }
    if let Some(first) = out.get_mut(start) {
        first.item = true;
    }
}

fn blocks(node: &Value, named: bool, out: &mut Vec<Line>) {
    match kind(node) {
        "paragraph" | "heading" | "codeBlock" | "caption" => inline_lines(node, named, out),
        "listItem" | "taskItem" | "blockTaskItem" | "decisionItem" => item(node, named, out),
        _ => match name_of(node).filter(|_| named) {
            Some(name) => push_text(&name, out),
            None => {
                for child in children(node) {
                    blocks(child, named, out);
                }
            }
        },
    }
}
