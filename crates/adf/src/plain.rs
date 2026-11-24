use serde_json::Value;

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
    let mut lines = Vec::new();
    blocks(doc, &mut lines);
    lines.into_iter().map(Line::into_text).collect()
}

fn kind(node: &Value) -> &str {
    node.get("type").and_then(Value::as_str).unwrap_or_default()
}

fn children(node: &Value) -> &[Value] {
    node.get("content")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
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

fn inline_text(node: &Value, out: &mut String) {
    match kind(node) {
        "text" => out.push_str(node.get("text").and_then(Value::as_str).unwrap_or_default()),
        "hardBreak" => out.push('\n'),
        _ => {
            let attrs = node.get("attrs");
            let own = node.get("text").and_then(Value::as_str);
            let found = own
                .or_else(|| {
                    attrs
                        .and_then(|attrs| attrs.get("text"))
                        .and_then(Value::as_str)
                })
                .or_else(|| {
                    attrs
                        .and_then(|attrs| attrs.get("url"))
                        .and_then(Value::as_str)
                });
            match found {
                Some(text) => out.push_str(text),
                None => {
                    for child in children(node) {
                        inline_text(child, out);
                    }
                }
            }
        }
    }
}

fn inline_lines(node: &Value, out: &mut Vec<Line>) {
    let mut text = String::new();
    for child in children(node) {
        inline_text(child, &mut text);
    }
    push_text(&text, out);
}

fn item(node: &Value, out: &mut Vec<Line>) {
    let start = out.len();
    if matches!(kind(node), "taskItem" | "decisionItem") {
        inline_lines(node, out);
    } else {
        for child in children(node) {
            blocks(child, out);
        }
    }
    if let Some(first) = out.get_mut(start) {
        first.item = true;
    }
}

fn blocks(node: &Value, out: &mut Vec<Line>) {
    match kind(node) {
        "paragraph" | "heading" => inline_lines(node, out),
        "codeBlock" => {
            let mut text = String::new();
            for child in children(node) {
                inline_text(child, &mut text);
            }
            push_text(&text, out);
        }
        "listItem" | "taskItem" | "blockTaskItem" | "decisionItem" => item(node, out),
        _ => {
            for child in children(node) {
                blocks(child, out);
            }
        }
    }
}
