use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DescriptionView {
    Empty,
    Blocks(Vec<Block>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Paragraph(Vec<Inline>),
    Heading {
        level: u8,
        inlines: Vec<Inline>,
    },
    List {
        ordered: bool,
        items: Vec<Vec<Block>>,
    },
    CodeBlock(String),
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Strong,
    Em,
    Code,
    Strike,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Marks {
    pub styles: Vec<Style>,
    pub link: Option<String>,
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
    Unsupported,
}

#[must_use]
pub fn to_view(doc: Option<&Value>) -> DescriptionView {
    let Some(content) = doc
        .and_then(|doc| doc.get("content"))
        .and_then(Value::as_array)
    else {
        return DescriptionView::Empty;
    };
    let blocks: Vec<Block> = content.iter().map(block).collect();
    if blocks.is_empty() {
        DescriptionView::Empty
    } else {
        DescriptionView::Blocks(blocks)
    }
}

fn children(node: &Value) -> &[Value] {
    node.get("content")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn block(node: &Value) -> Block {
    match node.get("type").and_then(Value::as_str) {
        Some("paragraph") => Block::Paragraph(inlines(node)),
        Some("heading") => {
            let level = node
                .get("attrs")
                .and_then(|attrs| attrs.get("level"))
                .and_then(Value::as_u64)
                .and_then(|level| u8::try_from(level).ok())
                .unwrap_or(1)
                .clamp(1, 6);
            Block::Heading {
                level,
                inlines: inlines(node),
            }
        }
        Some(kind @ ("bulletList" | "orderedList")) => Block::List {
            ordered: kind == "orderedList",
            items: children(node)
                .iter()
                .map(|item| children(item).iter().map(block).collect())
                .collect(),
        },
        Some("codeBlock") => Block::CodeBlock(
            children(node)
                .iter()
                .filter_map(|text| text.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .concat(),
        ),
        _ => Block::Unsupported,
    }
}

fn inlines(node: &Value) -> Vec<Inline> {
    children(node).iter().map(inline).collect()
}

fn inline(node: &Value) -> Inline {
    match node.get("type").and_then(Value::as_str) {
        Some("text") => Inline::Text {
            text: node
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            marks: marks(node),
        },
        Some("hardBreak") => Inline::HardBreak,
        _ => Inline::Unsupported,
    }
}

fn marks(node: &Value) -> Marks {
    let mut found = Marks::default();
    let listed: &[Value] = node
        .get("marks")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    for mark in listed {
        match mark.get("type").and_then(Value::as_str) {
            Some("strong") => found.styles.push(Style::Strong),
            Some("em") => found.styles.push(Style::Em),
            Some("code") => found.styles.push(Style::Code),
            Some("strike") => found.styles.push(Style::Strike),
            Some("link") => {
                found.link = mark
                    .get("attrs")
                    .and_then(|attrs| attrs.get("href"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
            }
            _ => {}
        }
    }
    found
}
