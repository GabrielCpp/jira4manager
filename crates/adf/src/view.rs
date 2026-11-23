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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    Text(String),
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
        Some("text") => Inline::Text(
            node.get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        ),
        Some("hardBreak") => Inline::HardBreak,
        Some("emoji") => {
            let attrs = node.get("attrs");
            let text = attrs
                .and_then(|attrs| attrs.get("text"))
                .and_then(Value::as_str)
                .or_else(|| {
                    attrs
                        .and_then(|attrs| attrs.get("shortName"))
                        .and_then(Value::as_str)
                });
            text.map_or(Inline::Unsupported, |text| Inline::Text(text.to_owned()))
        }
        _ => Inline::Unsupported,
    }
}
