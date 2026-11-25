use serde_json::Value;

use crate::names::kind_name;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DescriptionView {
    Empty,
    Shown(Description),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Description {
    pub blocks: Vec<Block>,
    pub held: Vec<Held>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Held {
    Kind(String),
    Formatting,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Paragraph(Vec<Inline>),
    Heading {
        level: u8,
        inlines: Vec<Inline>,
    },
    BulletList(Vec<Vec<Block>>),
    OrderedList {
        start: u64,
        items: Vec<Vec<Block>>,
    },
    TaskList(Vec<Block>),
    Task {
        done: bool,
        inlines: Vec<Inline>,
    },
    CodeBlock {
        language: Option<String>,
        text: String,
    },
    Quote(Vec<Block>),
    Rule,
    Placeholder(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Strong,
    Em,
    Code,
    Strike,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub href: String,
    pub web: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Marks {
    pub styles: Vec<Style>,
    pub link: Option<Link>,
}

impl Marks {
    #[must_use]
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }

    #[must_use]
    pub fn has(&self, style: Style) -> bool {
        self.styles.contains(&style)
    }
}

impl Inline {
    #[must_use]
    pub fn plain(text: impl Into<String>) -> Self {
        Self::Text {
            text: text.into(),
            marks: Marks::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    Text { text: String, marks: Marks },
    HardBreak,
    Mention(String),
    Placeholder(String),
}

#[must_use]
pub fn is_web_address(href: &str) -> bool {
    href.split_once("://").is_some_and(|(scheme, rest)| {
        !rest.is_empty()
            && (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
    })
}

#[must_use]
pub fn to_view(doc: Option<&Value>) -> DescriptionView {
    let content = doc.map(children).unwrap_or_default();
    if content.is_empty() {
        return DescriptionView::Empty;
    }
    let mut reader = Reader::default();
    let blocks = reader.blocks(content);
    DescriptionView::Shown(Description {
        blocks,
        held: reader.held,
    })
}

fn children(node: &Value) -> &[Value] {
    node.get("content")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn kind(node: &Value) -> &str {
    node.get("type").and_then(Value::as_str).unwrap_or_default()
}

fn attribute<'a>(node: &'a Value, name: &str) -> Option<&'a Value> {
    node.get("attrs").and_then(|attrs| attrs.get(name))
}

fn own_text(node: &Value) -> &str {
    node.get("text").and_then(Value::as_str).unwrap_or_default()
}

fn marks_of(node: &Value) -> &[Value] {
    node.get("marks")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn mention(node: &Value) -> String {
    let stored = attribute(node, "text")
        .and_then(Value::as_str)
        .unwrap_or_default();
    format!("@{}", stored.strip_prefix('@').unwrap_or(stored))
}

#[derive(Default)]
struct Reader {
    held: Vec<Held>,
}

impl Reader {
    fn hold(&mut self, held: Held) {
        if !self.held.contains(&held) {
            self.held.push(held);
        }
    }

    fn unsupported(&mut self, node: &Value) -> String {
        let name = kind_name(kind(node));
        self.hold(Held::Kind(name.clone()));
        name
    }

    fn formatting(&mut self, node: &Value) {
        if !marks_of(node).is_empty() {
            self.hold(Held::Formatting);
        }
    }

    fn blocks(&mut self, nodes: &[Value]) -> Vec<Block> {
        let mut out = Vec::new();
        for node in nodes {
            self.block(node, &mut out);
        }
        out
    }

    fn block(&mut self, node: &Value, out: &mut Vec<Block>) {
        let block = match kind(node) {
            "paragraph" => {
                self.formatting(node);
                Block::Paragraph(self.inlines(node))
            }
            "heading" => {
                self.formatting(node);
                let level = attribute(node, "level")
                    .and_then(Value::as_u64)
                    .map_or(1, |level| level.clamp(1, 6));
                Block::Heading {
                    level: u8::try_from(level).unwrap_or(1),
                    inlines: self.inlines(node),
                }
            }
            "bulletList" => {
                self.formatting(node);
                Block::BulletList(self.items(node))
            }
            "orderedList" => {
                self.formatting(node);
                Block::OrderedList {
                    start: attribute(node, "order")
                        .and_then(Value::as_u64)
                        .unwrap_or(1),
                    items: self.items(node),
                }
            }
            "taskList" => self.task_list(node),
            "codeBlock" => return self.code_block(node, out),
            "blockquote" => {
                self.formatting(node);
                Block::Quote(self.blocks(children(node)))
            }
            "rule" => {
                self.formatting(node);
                Block::Rule
            }
            _ => Block::Placeholder(self.unsupported(node)),
        };
        out.push(block);
    }

    fn items(&mut self, list: &Value) -> Vec<Vec<Block>> {
        children(list)
            .iter()
            .map(|child| {
                if kind(child) == "listItem" {
                    self.formatting(child);
                    self.blocks(children(child))
                } else {
                    self.blocks(std::slice::from_ref(child))
                }
            })
            .collect()
    }

    fn task_list(&mut self, list: &Value) -> Block {
        self.formatting(list);
        let mut tasks = Vec::new();
        for child in children(list) {
            if kind(child) == "taskItem" {
                self.formatting(child);
                tasks.push(Block::Task {
                    done: attribute(child, "state").and_then(Value::as_str) == Some("DONE"),
                    inlines: self.inlines(child),
                });
            } else {
                self.block(child, &mut tasks);
            }
        }
        Block::TaskList(tasks)
    }

    fn code_block(&mut self, node: &Value, out: &mut Vec<Block>) {
        self.formatting(node);
        let mut text = String::new();
        let mut strays = Vec::new();
        for child in children(node) {
            if kind(child) == "text" {
                self.formatting(child);
                text.push_str(own_text(child));
            } else {
                strays.push(Block::Placeholder(self.unsupported(child)));
            }
        }
        out.push(Block::CodeBlock {
            language: attribute(node, "language")
                .and_then(Value::as_str)
                .filter(|language| !language.is_empty())
                .map(str::to_owned),
            text,
        });
        out.append(&mut strays);
    }

    fn inlines(&mut self, node: &Value) -> Vec<Inline> {
        children(node)
            .iter()
            .map(|child| self.inline(child))
            .collect()
    }

    fn inline(&mut self, node: &Value) -> Inline {
        match kind(node) {
            "text" => Inline::Text {
                text: own_text(node).to_owned(),
                marks: self.text_marks(node),
            },
            "hardBreak" => {
                self.formatting(node);
                Inline::HardBreak
            }
            "mention" => {
                self.formatting(node);
                Inline::Mention(mention(node))
            }
            _ => Inline::Placeholder(self.unsupported(node)),
        }
    }

    fn text_marks(&mut self, node: &Value) -> Marks {
        let mut found = Marks::default();
        for mark in marks_of(node) {
            match kind(mark) {
                "strong" => found.styles.push(Style::Strong),
                "em" => found.styles.push(Style::Em),
                "code" => found.styles.push(Style::Code),
                "strike" => found.styles.push(Style::Strike),
                "link" => {
                    let href = attribute(mark, "href")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    found.link = Some(Link {
                        href: href.to_owned(),
                        web: is_web_address(href),
                    });
                }
                _ => self.hold(Held::Formatting),
            }
        }
        found
    }
}
