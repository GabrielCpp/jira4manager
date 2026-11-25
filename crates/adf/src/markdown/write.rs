use std::ops::Range;

use serde_json::Value;

use super::inline::{self, Place};
use crate::node::{children, kind, own_text};
use crate::view::{DescriptionView, to_view};

#[derive(Default)]
pub(super) struct Written {
    pub lines: Range<usize>,
    pub children: Vec<Written>,
}

impl Written {
    fn shift(&mut self, by: usize) {
        self.lines = self.lines.start + by..self.lines.end + by;
        for child in &mut self.children {
            child.shift(by);
        }
    }
}

#[derive(Default)]
pub(super) struct Rendered {
    pub lines: Vec<String>,
    pub written: Vec<Written>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Inside {
    Block,
    Item,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Family {
    Bullet,
    Ordered,
}

fn family(node: &Value) -> Option<Family> {
    match kind(node) {
        "bulletList" | "taskList" => Some(Family::Bullet),
        "orderedList" => Some(Family::Ordered),
        _ => None,
    }
}

#[must_use]
pub fn to_markdown(doc: Option<&Value>) -> Option<String> {
    if let DescriptionView::Shown(shown) = to_view(doc)
        && !shown.held.is_empty()
    {
        return None;
    }
    Some(
        render(doc.map(children).unwrap_or_default())
            .lines
            .join("\n"),
    )
}

pub(super) fn render(nodes: &[Value]) -> Rendered {
    sequence(nodes, Inside::Block)
}

fn attribute<'a>(node: &'a Value, name: &str) -> Option<&'a Value> {
    node.get("attrs").and_then(|attrs| attrs.get(name))
}

fn sequence(nodes: &[Value], inside: Inside) -> Rendered {
    let mut out = Rendered::default();
    let mut last_list: Option<(Family, bool)> = None;
    let mut after_paragraph = false;
    for node in nodes {
        let alternate = match (family(node), last_list) {
            (Some(next), Some((before, alternate))) if next == before => !alternate,
            _ => false,
        };
        let mut block = block(node, alternate);
        if block.lines.is_empty() {
            let at = out.lines.len();
            block.shift_to(at);
            out.written.push(Written {
                lines: at..at,
                children: block.written,
            });
            continue;
        }
        let tight = inside == Inside::Item && after_paragraph && interrupts(node, &block.lines);
        if !out.lines.is_empty() && !tight {
            out.lines.push(String::new());
        }
        let at = out.lines.len();
        block.shift_to(at);
        let end = at + block.lines.len();
        out.lines.append(&mut block.lines);
        out.written.push(Written {
            lines: at..end,
            children: block.written,
        });
        last_list = family(node).map(|family| (family, alternate));
        after_paragraph = kind(node) == "paragraph";
    }
    out
}

impl Rendered {
    fn shift_to(&mut self, at: usize) {
        for written in &mut self.written {
            written.shift(at);
        }
    }
}

fn interrupts(node: &Value, lines: &[String]) -> bool {
    let starts_at_one = attribute(node, "order")
        .and_then(Value::as_u64)
        .is_none_or(|order| order == 1);
    let filled = lines.first().is_some_and(|line| line.trim().contains(' '));
    family(node).is_some() && filled && (kind(node) != "orderedList" || starts_at_one)
}

fn block(node: &Value, alternate: bool) -> Rendered {
    let plain = |lines: Vec<String>| Rendered {
        lines,
        written: Vec::new(),
    };
    match kind(node) {
        "paragraph" => plain(inline::lines(node, Place::Paragraph)),
        "heading" => plain(heading(node)),
        "bulletList" => {
            let marker = if alternate { "*" } else { "-" };
            list(node, |_| marker.to_owned())
        }
        "orderedList" => {
            let start = attribute(node, "order")
                .and_then(Value::as_u64)
                .unwrap_or(1);
            let after = if alternate { ')' } else { '.' };
            list(node, |at| format!("{}{after}", start.saturating_add(at)))
        }
        "taskList" => task_list(node, if alternate { "*" } else { "-" }),
        "codeBlock" => plain(code(node)),
        "blockquote" => quote(node),
        "rule" => plain(vec!["---".to_owned()]),
        _ => Rendered::default(),
    }
}

fn heading(node: &Value) -> Vec<String> {
    let level = attribute(node, "level")
        .and_then(Value::as_u64)
        .map_or(1, |level| level.clamp(1, 6));
    let breaks = children(node)
        .iter()
        .any(|child| kind(child) == "hardBreak");
    if level <= 2 && breaks {
        let mut lines = inline::lines(node, Place::Setext);
        lines.push(if level == 1 { "===" } else { "---" }.to_owned());
        return lines;
    }
    let marks = "#".repeat(usize::try_from(level).unwrap_or(1));
    match inline::lines(node, Place::Atx).first() {
        Some(text) => vec![format!("{marks} {text}")],
        None => vec![marks],
    }
}

fn list(node: &Value, marker: impl Fn(u64) -> String) -> Rendered {
    let mut out = Rendered::default();
    for (at, item) in (0_u64..).zip(children(node)) {
        let marker = marker(at);
        let mut inner = sequence(children(item), Inside::Item);
        let start = out.lines.len();
        let alone = inner
            .written
            .first()
            .is_none_or(|first| first.lines.is_empty());
        let mut lines = std::mem::take(&mut inner.lines);
        if alone {
            lines.insert(0, String::new());
        }
        let indent = " ".repeat(marker.len() + 1);
        for (row, line) in lines.into_iter().enumerate() {
            out.lines.push(match (row, line.as_str()) {
                (0, "") => marker.clone(),
                (0, "---") => format!("{marker} ___"),
                (0, _) => format!("{marker} {line}"),
                (_, "") => String::new(),
                (_, _) => format!("{indent}{line}"),
            });
        }
        inner.shift_to(start + usize::from(alone));
        out.written.push(Written {
            lines: start..out.lines.len(),
            children: inner.written,
        });
    }
    out
}

fn task_list(node: &Value, marker: &str) -> Rendered {
    let mut out = Rendered::default();
    for child in children(node) {
        let start = out.lines.len();
        let mut inner = Vec::new();
        if kind(child) == "taskList" {
            let mut nested = block(child, false);
            nested.shift_to(start);
            inner = nested.written;
            out.lines
                .extend(nested.lines.iter().map(|line| format!("  {line}")));
        } else {
            let done = attribute(child, "state").and_then(Value::as_str) == Some("DONE");
            let tick = if done { "x" } else { " " };
            let lines = inline::lines(child, Place::Task);
            let mut lines = lines.iter();
            match lines.next() {
                Some(first) => out.lines.push(format!("{marker} [{tick}] {first}")),
                None => out.lines.push(format!("{marker} [{tick}]")),
            }
            out.lines.extend(lines.map(|line| format!("  {line}")));
        }
        out.written.push(Written {
            lines: start..out.lines.len(),
            children: inner,
        });
    }
    out
}

fn quote(node: &Value) -> Rendered {
    let mut inner = sequence(children(node), Inside::Block);
    if inner.lines.is_empty() {
        inner.lines.push(String::new());
    }
    for line in &mut inner.lines {
        *line = if line.is_empty() {
            ">".to_owned()
        } else {
            format!("> {line}")
        };
    }
    inner
}

fn code(node: &Value) -> Vec<String> {
    let text: String = children(node).iter().map(own_text).collect();
    let language = attribute(node, "language")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let fence_letter = if language.contains('`') { '~' } else { '`' };
    let mut longest = 0;
    let mut run = 0;
    for letter in text.chars() {
        run = if letter == fence_letter { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = fence_letter.to_string().repeat((longest + 1).max(3));
    let mut lines = vec![format!("{fence}{language}")];
    if !children(node).is_empty() {
        lines.extend(text.split('\n').map(str::to_owned));
    }
    lines.push(fence);
    lines
}
