use comrak::nodes::{AstNode, ListType, NodeValue};
use comrak::{Arena, Options, parse_document};
use serde_json::{Value, json};

#[must_use]
pub fn from_markdown(text: &str) -> Option<Value> {
    if text.trim().is_empty() {
        return None;
    }
    let mut options = Options::default();
    options.extension.strikethrough = true;
    options.extension.tasklist = true;
    options.extension.table = true;
    let arena = Arena::new();
    let root = parse_document(&arena, text, &options);
    let mut writer = Writer {
        lines: text.lines().collect(),
        ids: 0,
    };
    let content = writer.blocks(root);
    if content.is_empty() {
        return None;
    }
    Some(json!({ "type": "doc", "version": 1, "content": content }))
}

struct Writer<'a> {
    lines: Vec<&'a str>,
    ids: usize,
}

impl Writer<'_> {
    fn blocks<'n>(&mut self, parent: &'n AstNode<'n>) -> Vec<Value> {
        parent
            .children()
            .filter_map(|node| self.block(node))
            .collect()
    }

    fn block<'n>(&mut self, node: &'n AstNode<'n>) -> Option<Value> {
        let value = node.data.borrow().value.clone();
        match value {
            NodeValue::Paragraph => Some(with_content("paragraph", &inlines(node, &self.lines))),
            NodeValue::Heading(heading) => Some(json!({
                "type": "heading",
                "attrs": { "level": heading.level },
                "content": inlines(node, &self.lines),
            })),
            NodeValue::List(list) => Some(self.list(node, &list)),
            NodeValue::BlockQuote => Some(json!({
                "type": "blockquote",
                "content": self.blocks(node),
            })),
            NodeValue::ThematicBreak(_) => Some(json!({ "type": "rule" })),
            NodeValue::CodeBlock(code) => Some(code_block(&code.info, &code.literal)),
            _ => self.literal(node),
        }
    }

    fn list<'n>(&mut self, node: &'n AstNode<'n>, list: &comrak::nodes::NodeList) -> Value {
        if list.is_task_list {
            let id = self.next_id();
            let items: Vec<Value> = node.children().map(|item| self.task_item(item)).collect();
            return json!({ "type": "taskList", "attrs": { "localId": id }, "content": items });
        }
        let items: Vec<Value> = node
            .children()
            .map(|item| json!({ "type": "listItem", "content": self.blocks(item) }))
            .collect();
        if list.list_type == ListType::Ordered {
            json!({ "type": "orderedList", "attrs": { "order": list.start }, "content": items })
        } else {
            json!({ "type": "bulletList", "content": items })
        }
    }

    fn task_item<'n>(&mut self, item: &'n AstNode<'n>) -> Value {
        let done = matches!(
            &item.data.borrow().value,
            NodeValue::TaskItem(task) if task.symbol.is_some()
        );
        let mut content: Vec<Value> = Vec::new();
        for child in item.children() {
            let is_paragraph = matches!(child.data.borrow().value, NodeValue::Paragraph);
            let part = if is_paragraph {
                inlines(child, &self.lines)
            } else {
                self.literal_inlines(child)
            };
            if !content.is_empty() && !part.is_empty() {
                content.push(json!({ "type": "hardBreak" }));
            }
            content.extend(part);
        }
        json!({
            "type": "taskItem",
            "attrs": { "localId": self.next_id(), "state": if done { "DONE" } else { "TODO" } },
            "content": content,
        })
    }

    fn next_id(&mut self) -> String {
        self.ids += 1;
        self.ids.to_string()
    }

    fn literal<'n>(&self, node: &'n AstNode<'n>) -> Option<Value> {
        let content = self.literal_inlines(node);
        if content.is_empty() {
            None
        } else {
            Some(json!({ "type": "paragraph", "content": content }))
        }
    }

    fn literal_inlines<'n>(&self, node: &'n AstNode<'n>) -> Vec<Value> {
        let span = node.data.borrow().sourcepos;
        let from = span.start.line.saturating_sub(1);
        let to = span.end.line.min(self.lines.len());
        let mut out = Vec::new();
        for line in self.lines.get(from..to).unwrap_or_default() {
            if !out.is_empty() {
                out.push(json!({ "type": "hardBreak" }));
            }
            if !line.is_empty() {
                out.push(json!({ "type": "text", "text": line }));
            }
        }
        out
    }
}

fn with_content(kind: &str, content: &[Value]) -> Value {
    if content.is_empty() {
        json!({ "type": kind })
    } else {
        json!({ "type": kind, "content": content })
    }
}

fn code_block(info: &str, literal: &str) -> Value {
    let body = literal.strip_suffix('\n').unwrap_or(literal);
    let mut block = json!({ "type": "codeBlock" });
    if let Some(language) = info.split_whitespace().next() {
        block["attrs"] = json!({ "language": language });
    }
    if !body.is_empty() {
        block["content"] = json!([{ "type": "text", "text": body }]);
    }
    block
}

fn inlines<'n>(node: &'n AstNode<'n>, lines: &[&str]) -> Vec<Value> {
    let mut out = Vec::new();
    walk(node, lines, &mut Vec::new(), &mut out);
    out
}

fn walk<'n>(parent: &'n AstNode<'n>, lines: &[&str], marks: &mut Vec<Value>, out: &mut Vec<Value>) {
    for node in parent.children() {
        let value = node.data.borrow().value.clone();
        match value {
            NodeValue::Text(text) => push_text(out, &text, marks),
            NodeValue::SoftBreak | NodeValue::LineBreak => {
                out.push(json!({ "type": "hardBreak" }));
            }
            NodeValue::Code(code) => {
                marks.push(json!({ "type": "code" }));
                push_text(out, &code.literal, marks);
                marks.pop();
            }
            NodeValue::HtmlInline(html) => push_text(out, &html, marks),
            NodeValue::Image(_) => push_source(out, node, lines, marks),
            NodeValue::Emph(_) => marked(node, lines, "em", None, marks, out),
            NodeValue::Strong(_) => marked(node, lines, "strong", None, marks, out),
            NodeValue::Strikethrough(_) => marked(node, lines, "strike", None, marks, out),
            NodeValue::Link(link) => marked(node, lines, "link", Some(&link.url), marks, out),
            _ => walk(node, lines, marks, out),
        }
    }
}

fn marked<'n>(
    node: &'n AstNode<'n>,
    lines: &[&str],
    kind: &str,
    href: Option<&str>,
    marks: &mut Vec<Value>,
    out: &mut Vec<Value>,
) {
    marks.push(match href {
        Some(href) => json!({ "type": kind, "attrs": { "href": href } }),
        None => json!({ "type": kind }),
    });
    walk(node, lines, marks, out);
    marks.pop();
}

fn push_source<'n>(out: &mut Vec<Value>, node: &'n AstNode<'n>, lines: &[&str], marks: &[Value]) {
    let span = node.data.borrow().sourcepos;
    for number in span.start.line..=span.end.line {
        let Some(line) = lines.get(number.saturating_sub(1)) else {
            continue;
        };
        let from = if number == span.start.line {
            span.start.column.saturating_sub(1)
        } else {
            0
        };
        let to = if number == span.end.line {
            span.end.column
        } else {
            line.len()
        };
        if number > span.start.line {
            out.push(json!({ "type": "hardBreak" }));
        }
        push_text(out, line.get(from..to).unwrap_or(line), marks);
    }
}

fn push_text(out: &mut Vec<Value>, text: &str, marks: &[Value]) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut()
        && last["type"] == "text"
        && marks_of(last) == marks
        && let Some(held) = last["text"].as_str()
    {
        last["text"] = Value::String(format!("{held}{text}"));
        return;
    }
    let mut node = json!({ "type": "text", "text": text });
    if !marks.is_empty() {
        node["marks"] = Value::Array(marks.to_vec());
    }
    out.push(node);
}

fn marks_of(node: &Value) -> &[Value] {
    node.get("marks")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}
