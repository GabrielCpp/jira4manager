#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use adf::{Block, DescriptionView, Inline, to_view};
use serde_json::{Value, json};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/adf")
}

fn read(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(dir().join(name)).unwrap()).unwrap()
}

fn encode(view: &DescriptionView) -> Value {
    match view {
        DescriptionView::Empty => json!("Empty"),
        DescriptionView::Blocks(blocks) => {
            json!({ "Blocks": blocks.iter().map(encode_block).collect::<Vec<_>>() })
        }
    }
}

fn encode_inline(value: &Inline) -> Value {
    match value {
        Inline::Text(text) => json!({ "Text": text }),
        Inline::HardBreak => json!("HardBreak"),
        Inline::Unsupported => json!("Unsupported"),
    }
}

fn encode_block(value: &Block) -> Value {
    match value {
        Block::Paragraph(inlines) => {
            json!({ "Paragraph": inlines.iter().map(encode_inline).collect::<Vec<_>>() })
        }
        Block::Heading { level, inlines } => {
            json!({ "Heading": { "level": level, "inlines": inlines.iter().map(encode_inline).collect::<Vec<_>>() } })
        }
        Block::List { ordered, items } => json!({ "List": {
            "ordered": ordered,
            "items": items.iter().map(|item| item.iter().map(encode_block).collect::<Vec<_>>()).collect::<Vec<_>>(),
        } }),
        Block::CodeBlock(code) => json!({ "CodeBlock": code }),
        Block::Unsupported => json!("Unsupported"),
    }
}

fn golden(node: &str) {
    let doc = read(&format!("{node}.json"));
    let expected = read(&format!("{node}.view.json"));
    assert_eq!(encode(&to_view(Some(&doc))), expected, "{node}");
}

#[test]
fn paragraph_matches_its_golden() {
    golden("paragraph");
}

#[test]
fn every_heading_level_matches_its_golden() {
    golden("heading");
}

#[test]
fn nested_lists_match_their_golden() {
    golden("lists");
}

#[test]
fn code_block_matches_its_golden() {
    golden("code-block");
}

#[test]
fn hard_break_matches_its_golden() {
    golden("hard-break");
}

#[test]
fn marks_are_dropped_and_a_link_shows_its_text() {
    golden("marks-and-link");
}

#[test]
fn emoji_show_their_text_or_short_name() {
    golden("emoji");
}

#[test]
fn unsupported_blocks_become_unsupported() {
    golden("unsupported-blocks");
}

#[test]
fn an_unsupported_inline_stays_in_place() {
    golden("unsupported-inline");
}

#[test]
fn an_empty_doc_is_empty() {
    golden("empty");
}

#[test]
fn null_and_absent_descriptions_are_empty() {
    assert_eq!(to_view(None), DescriptionView::Empty);
    assert_eq!(to_view(Some(&Value::Null)), DescriptionView::Empty);
}
