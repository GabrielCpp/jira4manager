use serde_json::Value;

const ITEM_MARKER: &str = "- ";

#[must_use]
pub fn plain_lines(doc: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    blocks(doc, &mut lines);
    lines
}

fn kind(node: &Value) -> &str {
    node.get("type").and_then(Value::as_str).unwrap_or_default()
}

fn children(node: &Value) -> &[Value] {
    node.get("content")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn push_text(text: &str, out: &mut Vec<String>) {
    for line in text.split('\n') {
        if !line.trim().is_empty() {
            out.push(line.to_owned());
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

fn inline_lines(node: &Value, out: &mut Vec<String>) {
    let mut text = String::new();
    for child in children(node) {
        inline_text(child, &mut text);
    }
    push_text(&text, out);
}

fn is_list(node: &Value) -> bool {
    matches!(kind(node), "bulletList" | "orderedList")
}

fn item(node: &Value, out: &mut Vec<String>) {
    let mut inner = Vec::new();
    let first_is_text = children(node).first().is_some_and(|first| !is_list(first));
    if matches!(kind(node), "taskItem" | "decisionItem") {
        inline_lines(node, &mut inner);
    } else {
        for child in children(node) {
            blocks(child, &mut inner);
        }
    }
    let marked = first_is_text || matches!(kind(node), "taskItem" | "decisionItem");
    if let Some(first) = inner.first_mut().filter(|_| marked) {
        first.insert_str(0, ITEM_MARKER);
    }
    out.extend(inner);
}

fn blocks(node: &Value, out: &mut Vec<String>) {
    match kind(node) {
        "paragraph" | "heading" => inline_lines(node, out),
        "codeBlock" => {
            let mut text = String::new();
            for child in children(node) {
                inline_text(child, &mut text);
            }
            push_text(&text, out);
        }
        "listItem" | "taskItem" | "decisionItem" => item(node, out),
        _ => {
            for child in children(node) {
                blocks(child, out);
            }
        }
    }
}
