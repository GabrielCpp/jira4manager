use std::collections::{HashMap, HashSet};
use std::ops::Range;

use comrak::nodes::{AstNode, ListType, NodeList, NodeValue};
use comrak::{Arena, Options, parse_document};
use serde_json::{Value, json};

use super::source_lines;
use crate::node::{children, kind, mention_name, own_text, text_attribute};

const MENTION_SCHEME: &str = "accountId:";

pub(super) struct Parsed {
    pub value: Value,
    pub lines: Vec<usize>,
    pub children: Vec<Parsed>,
}

#[derive(Default)]
pub(super) struct Opened {
    mentions: HashMap<String, Vec<Value>>,
    ids: HashSet<String>,
}

impl Opened {
    pub fn of(doc: Option<&Value>) -> Self {
        let mut found = Self::default();
        if let Some(doc) = doc {
            found.collect(doc);
        }
        found
    }

    fn collect(&mut self, node: &Value) {
        if let Some(id) = text_attribute(node, "localId") {
            self.ids.insert(id.to_owned());
        }
        if kind(node) == "mention"
            && let Some(id) = text_attribute(node, "id")
        {
            self.mentions
                .entry(id.to_owned())
                .or_default()
                .push(node.clone());
        }
        for child in children(node) {
            self.collect(child);
        }
    }
}

fn options() -> Options<'static> {
    let mut options = Options::default();
    options.extension.strikethrough = true;
    options.extension.tasklist = true;
    options.extension.table = true;
    options.parse.escaped_char_spans = true;
    options
}

pub(super) fn parse(text: &str, opened: &Opened) -> (Vec<Parsed>, String) {
    let found = read_once(text, opened);
    let unused_if_removed = |lines: &[usize]| {
        let without = rewrite(text, lines, |_| String::new());
        same_values(&found, &read_once(&without, opened))
    };
    let mut unused = Vec::new();
    for group in dropped_lines(text) {
        if unused_if_removed(&group) {
            unused.extend(group);
        } else {
            unused.extend(group.into_iter().filter(|line| unused_if_removed(&[*line])));
        }
    }
    if unused.is_empty() {
        return (found, text.to_owned());
    }
    let kept = set_apart(&rewrite(text, &unused, escape_punctuation), &unused);
    (read_once(&kept, opened), kept)
}

fn set_apart(text: &str, kept: &[usize]) -> String {
    let lines: Vec<&str> = source_lines(text).collect();
    let mut out = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        out.push((*line).to_owned());
        let runs_on = lines
            .get(at + 1)
            .is_some_and(|next| !unprefixed(next).trim().is_empty());
        if kept.contains(&at) && !kept.contains(&(at + 1)) && runs_on {
            let prefix = line.strip_suffix(unprefixed(line)).unwrap_or_default();
            let quotes: String = prefix.chars().filter(|c| *c == '>').collect();
            out.push(quotes);
        }
    }
    out.join("\n")
}

fn same_values(left: &[Parsed], right: &[Parsed]) -> bool {
    left.len() == right.len() && left.iter().zip(right).all(|(a, b)| a.value == b.value)
}

fn read_once(text: &str, opened: &Opened) -> Vec<Parsed> {
    let options = options();
    let arena = Arena::new();
    let root = parse_document(&arena, text, &options);
    let mut reader = Reader {
        lines: source_lines(text).collect(),
        opened,
        used: HashSet::new(),
        ids: 0,
    };
    reader.blocks(root)
}

fn dropped_lines(text: &str) -> Vec<Vec<usize>> {
    let options = options();
    let arena = Arena::new();
    let root = parse_document(&arena, text, &options);
    let mut covered = HashSet::new();
    for node in root.descendants() {
        let data = node.data.borrow();
        let container = matches!(
            data.value,
            NodeValue::Document
                | NodeValue::List(_)
                | NodeValue::Item(_)
                | NodeValue::TaskItem(_)
                | NodeValue::BlockQuote
        );
        if data.value.block() && !container {
            covered.extend(data.sourcepos.start.line - 1..data.sourcepos.end.line);
        }
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (at, line) in source_lines(text).enumerate() {
        if covered.contains(&at) || unprefixed(line).trim().is_empty() {
            continue;
        }
        match groups.last_mut() {
            Some(group) if group.last().is_some_and(|last| last + 1 == at) => group.push(at),
            _ => groups.push(vec![at]),
        }
    }
    groups
}

fn list_marker(line: &str) -> Option<&str> {
    let after = line.strip_prefix(['-', '*', '+']).or_else(|| {
        let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        (digits > 0)
            .then(|| line.get(digits..))
            .flatten()
            .and_then(|rest| rest.strip_prefix(['.', ')']))
    })?;
    (after.is_empty() || after.starts_with([' ', '\t'])).then_some(after)
}

fn unprefixed(line: &str) -> &str {
    let mut rest = line.trim_start();
    loop {
        if let Some(after) = rest.strip_prefix('>') {
            rest = after.trim_start();
        } else if let Some(after) = list_marker(rest) {
            rest = after.trim_start();
            for marker in ["[ ]", "[x]", "[X]"] {
                if let Some(after) = rest.strip_prefix(marker)
                    && (after.is_empty() || after.starts_with([' ', '\t']))
                {
                    rest = after.trim_start();
                }
            }
        } else {
            return rest;
        }
    }
}

fn rewrite(text: &str, lines: &[usize], change: impl Fn(&str) -> String) -> String {
    source_lines(text)
        .enumerate()
        .map(|(at, line)| {
            if !lines.contains(&at) {
                return line.to_owned();
            }
            let rest = unprefixed(line);
            let prefix = line.strip_suffix(rest).unwrap_or_default();
            format!("{prefix}{}", change(rest))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn escape_punctuation(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for letter in text.chars() {
        if letter.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(letter);
    }
    out
}

fn span<'n>(node: &'n AstNode<'n>) -> Range<usize> {
    let found = node.data.borrow().sourcepos;
    found.start.line.saturating_sub(1)..found.end.line
}

fn empty_paragraph() -> Parsed {
    leaf(json!({ "type": "paragraph" }), [])
}

fn container(
    kind: &str,
    attrs: Option<Value>,
    lines: Range<usize>,
    children: Vec<Parsed>,
) -> Parsed {
    let content: Vec<Value> = children.iter().map(|child| child.value.clone()).collect();
    let mut value = json!({ "type": kind, "content": content });
    if let Some(attrs) = attrs {
        value["attrs"] = attrs;
    }
    Parsed {
        value,
        lines: lines.collect(),
        children,
    }
}

fn leaf(value: Value, lines: impl IntoIterator<Item = usize>) -> Parsed {
    Parsed {
        value,
        lines: lines.into_iter().collect(),
        children: Vec::new(),
    }
}

struct Reader<'t> {
    lines: Vec<&'t str>,
    opened: &'t Opened,
    used: HashSet<String>,
    ids: usize,
}

impl Reader<'_> {
    fn blocks<'n>(&mut self, parent: &'n AstNode<'n>) -> Vec<Parsed> {
        parent
            .children()
            .filter_map(|node| self.block(node))
            .collect()
    }

    fn filled<'n>(&mut self, parent: &'n AstNode<'n>) -> Vec<Parsed> {
        let mut found = self.blocks(parent);
        if found.is_empty() {
            found.push(empty_paragraph());
        }
        found
    }

    fn block<'n>(&mut self, node: &'n AstNode<'n>) -> Option<Parsed> {
        let value = node.data.borrow().value.clone();
        let lines = span(node);
        match value {
            NodeValue::Paragraph => {
                let mut content = self.inlines(node);
                self.break_at_end(&mut content, lines.end);
                Some(leaf(with_content("paragraph", None, content), lines))
            }
            NodeValue::Heading(heading) => {
                let mut content = self.inlines(node);
                if heading.setext {
                    self.break_at_end(&mut content, lines.end.saturating_sub(1));
                }
                let attrs = json!({ "level": heading.level });
                Some(leaf(with_content("heading", Some(attrs), content), lines))
            }
            NodeValue::List(list) => Some(self.list(node, &list)),
            NodeValue::BlockQuote => {
                let found = self.filled(node);
                Some(container("blockquote", None, lines, found))
            }
            NodeValue::ThematicBreak(_) => Some(leaf(json!({ "type": "rule" }), lines)),
            NodeValue::CodeBlock(code) => Some(leaf(code_block(&code.info, &code.literal), lines)),
            _ => self.literal(node),
        }
    }

    fn break_at_end(&self, content: &mut Vec<Value>, end: usize) {
        let source = end
            .checked_sub(1)
            .and_then(|at| self.lines.get(at))
            .map_or("", |line| line.trim_end());
        let slashes = source.len() - source.trim_end_matches('\\').len();
        if slashes.is_multiple_of(2) {
            return;
        }
        let Some(last) = content.last_mut() else {
            return;
        };
        let Some(kept) = (kind(last) == "text")
            .then(|| own_text(last).strip_suffix('\\').map(str::to_owned))
            .flatten()
        else {
            return;
        };
        if kept.is_empty() {
            content.pop();
        } else {
            last["text"] = Value::String(kept);
        }
        content.push(json!({ "type": "hardBreak" }));
    }

    fn list<'n>(&mut self, node: &'n AstNode<'n>, list: &NodeList) -> Parsed {
        let lines = span(node);
        if list.is_task_list {
            let id = self.next_id();
            let mut found = Vec::new();
            for item in node.children() {
                self.task_item(item, &mut found);
            }
            return container("taskList", Some(json!({ "localId": id })), lines, found);
        }
        let items: Vec<Parsed> = node
            .children()
            .map(|item| {
                let found = self.filled(item);
                container("listItem", None, span(item), found)
            })
            .collect();
        if list.list_type == ListType::Ordered {
            container(
                "orderedList",
                Some(json!({ "order": list.start })),
                lines,
                items,
            )
        } else {
            container("bulletList", None, lines, items)
        }
    }

    fn task_item<'n>(&mut self, item: &'n AstNode<'n>, out: &mut Vec<Parsed>) {
        let done = matches!(
            &item.data.borrow().value,
            NodeValue::TaskItem(task) if task.symbol.is_some()
        );
        let first = span(item).start;
        let mut lines: Vec<usize> = span(item).collect();
        let mut content: Vec<Value> = Vec::new();
        let mut nested = Vec::new();
        for child in item.children() {
            let value = child.data.borrow().value.clone();
            let part = match value {
                NodeValue::Paragraph => {
                    let mut part = self.inlines(child);
                    self.break_at_end(&mut part, span(child).end);
                    part
                }
                NodeValue::List(list) if list.is_task_list => {
                    let inside = span(child);
                    lines.retain(|at| *at == first || !inside.contains(at));
                    nested.push(self.list(child, &list));
                    continue;
                }
                _ => self.literal_inlines(child),
            };
            if !content.is_empty() && !part.is_empty() {
                content.push(json!({ "type": "hardBreak" }));
            }
            content.extend(part);
        }
        let attrs =
            json!({ "localId": self.next_id(), "state": if done { "DONE" } else { "TODO" } });
        out.push(leaf(with_content("taskItem", Some(attrs), content), lines));
        out.append(&mut nested);
    }

    fn next_id(&mut self) -> String {
        loop {
            self.ids += 1;
            let id = self.ids.to_string();
            if !self.opened.ids.contains(&id) {
                return id;
            }
        }
    }

    fn literal<'n>(&self, node: &'n AstNode<'n>) -> Option<Parsed> {
        let content = self.literal_inlines(node);
        if content.is_empty() {
            None
        } else {
            Some(leaf(
                json!({ "type": "paragraph", "content": content }),
                span(node),
            ))
        }
    }

    fn literal_inlines<'n>(&self, node: &'n AstNode<'n>) -> Vec<Value> {
        let column = node.data.borrow().sourcepos.start.column.saturating_sub(1);
        let mut out = Vec::new();
        for line in self.lines.get(span(node)).unwrap_or_default() {
            let line = match line.get(..column).zip(line.get(column..)) {
                Some((prefix, rest))
                    if prefix
                        .chars()
                        .all(|c| c.is_ascii_digit() || " \t>-*+.)".contains(c)) =>
                {
                    rest
                }
                _ => line,
            };
            if !out.is_empty() {
                out.push(json!({ "type": "hardBreak" }));
            }
            if !line.is_empty() {
                out.push(json!({ "type": "text", "text": line }));
            }
        }
        out
    }

    fn inlines<'n>(&mut self, node: &'n AstNode<'n>) -> Vec<Value> {
        let mut out = Vec::new();
        self.walk(node, &mut Vec::new(), &mut out);
        out
    }

    fn walk<'n>(&mut self, parent: &'n AstNode<'n>, marks: &mut Vec<Value>, out: &mut Vec<Value>) {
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
                NodeValue::Image(_) => push_source(out, node, &self.lines, marks),
                NodeValue::Emph(_) => self.marked(node, "em", None, marks, out),
                NodeValue::Strong(_) => self.marked(node, "strong", None, marks, out),
                NodeValue::Strikethrough(_) => self.marked(node, "strike", None, marks, out),
                NodeValue::Link(link) => {
                    if let Some(id) = link
                        .url
                        .strip_prefix(MENTION_SCHEME)
                        .filter(|_| follows_at_sign(node))
                    {
                        self.mention(node, id, marks, out);
                    } else if is_unlabelled(node) {
                        push_source(out, node, &self.lines, marks);
                    } else {
                        let title = (!link.title.is_empty()).then(|| link.title.clone());
                        self.marked(node, "link", Some((&link.url, title)), marks, out);
                    }
                }
                _ => self.walk(node, marks, out),
            }
        }
    }

    fn marked<'n>(
        &mut self,
        node: &'n AstNode<'n>,
        kind: &str,
        link: Option<(&str, Option<String>)>,
        marks: &mut Vec<Value>,
        out: &mut Vec<Value>,
    ) {
        marks.push(match link {
            Some((href, Some(title))) => {
                json!({ "type": kind, "attrs": { "href": href, "title": title } })
            }
            Some((href, None)) => json!({ "type": kind, "attrs": { "href": href } }),
            None => json!({ "type": kind }),
        });
        self.walk(node, marks, out);
        marks.pop();
    }

    fn mention<'n>(
        &mut self,
        node: &'n AstNode<'n>,
        id: &str,
        marks: &[Value],
        out: &mut Vec<Value>,
    ) {
        let held = plain_label(node).and_then(|label| {
            let held = self.opened.mentions.get(id)?;
            let named = held.iter().find(|mention| mention_name(mention) == label);
            Some((named.or_else(|| held.first())?, label))
        });
        let Some((held, label)) = held else {
            push_source(out, node, &self.lines, marks);
            return;
        };
        let mut mention = held.clone();
        if label != mention_name(held) {
            mention["attrs"]["text"] = Value::String(format!("@{label}"));
        }
        if let Some(local) = text_attribute(held, "localId")
            && !self.used.insert(local.to_owned())
            && let Some(attrs) = mention.get_mut("attrs").and_then(Value::as_object_mut)
        {
            attrs.remove("localId");
        }
        drop_at_sign(out);
        out.push(mention);
    }
}

fn follows_at_sign<'n>(node: &'n AstNode<'n>) -> bool {
    node.previous_sibling().is_some_and(|before| {
        matches!(&before.data.borrow().value, NodeValue::Text(text) if text.ends_with('@'))
    })
}

fn is_unlabelled<'n>(link: &'n AstNode<'n>) -> bool {
    link.descendants()
        .skip(1)
        .all(|node| match &node.data.borrow().value {
            NodeValue::Text(text) => text.trim().is_empty(),
            NodeValue::SoftBreak | NodeValue::LineBreak => true,
            _ => false,
        })
}

fn plain_label<'n>(link: &'n AstNode<'n>) -> Option<String> {
    let mut label = String::new();
    for node in link.descendants().skip(1) {
        match &node.data.borrow().value {
            NodeValue::Text(text) => label.push_str(text),
            NodeValue::Escaped => {}
            _ => return None,
        }
    }
    Some(label)
}

fn drop_at_sign(out: &mut Vec<Value>) {
    let Some(last) = out.last_mut() else {
        return;
    };
    let Some(kept) = own_text(last).strip_suffix('@').map(str::to_owned) else {
        return;
    };
    if kept.is_empty() {
        out.pop();
    } else {
        last["text"] = Value::String(kept);
    }
}

fn with_content(kind: &str, attrs: Option<Value>, content: Vec<Value>) -> Value {
    let mut value = json!({ "type": kind });
    if let Some(attrs) = attrs {
        value["attrs"] = attrs;
    }
    if !content.is_empty() {
        value["content"] = Value::Array(content);
    }
    value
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
        let mut kept = line.get(from..to).unwrap_or(line);
        if number > span.start.line {
            out.push(json!({ "type": "hardBreak" }));
            kept = kept.trim_start_matches(|c: char| c == '>' || c.is_ascii_whitespace());
        }
        push_text(out, kept, marks);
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
