#![allow(clippy::unwrap_used)]

use adf::plain_lines;
use serde_json::{Value, json};

fn fixture(name: &str) -> Value {
    let file = format!("{}/fixtures/adf/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
}

fn doc(content: &Value) -> Value {
    json!({ "type": "doc", "version": 1, "content": content })
}

fn text(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

fn paragraph(parts: &[Value]) -> Value {
    json!({ "type": "paragraph", "content": parts })
}

fn item(blocks: &[Value]) -> Value {
    json!({ "type": "listItem", "content": blocks })
}

#[test]
fn the_fixtures_read_one_line_per_block() {
    assert_eq!(plain_lines(&fixture("paragraph")), ["Hello world"]);
    assert_eq!(
        plain_lines(&fixture("heading")),
        ["One", "Two", "Three", "Four", "Five", "Six"]
    );
    assert_eq!(plain_lines(&fixture("code-block")), ["let a = 1;"]);
    assert_eq!(plain_lines(&fixture("hard-break")), ["a", "b"]);
    assert_eq!(plain_lines(&fixture("lists")), ["- first", "- nested"]);
}

#[test]
fn marks_and_a_link_give_the_text_alone() {
    assert_eq!(plain_lines(&fixture("marks-and-link")), ["bold and a link"]);
}

#[test]
fn an_emoji_gives_its_text_and_one_with_none_is_skipped() {
    assert_eq!(plain_lines(&fixture("emoji")), ["😄"]);
}

#[test]
fn a_document_of_nodes_with_no_text_has_no_line() {
    assert_eq!(
        plain_lines(&fixture("unsupported-blocks")),
        Vec::<String>::new()
    );
    assert_eq!(plain_lines(&fixture("empty")), Vec::<String>::new());
    assert_eq!(
        plain_lines(&doc(&json!([{ "type": "rule" }]))),
        Vec::<String>::new()
    );
    let image =
        json!({ "type": "mediaSingle", "content": [{ "type": "media", "attrs": { "id": "x" } }] });
    assert_eq!(plain_lines(&doc(&json!([image]))), Vec::<String>::new());
}

#[test]
fn empty_and_blank_paragraphs_between_others_take_no_line() {
    let content = json!([
        paragraph(&[text("one")]),
        paragraph(&[]),
        paragraph(&[text("   ")]),
        paragraph(&[text("two")])
    ]);

    assert_eq!(plain_lines(&doc(&content)), ["one", "two"]);
}

#[test]
fn a_code_block_gives_each_source_line() {
    let block = json!({ "type": "codeBlock", "content": [text("a\nb\n\nc")] });

    assert_eq!(plain_lines(&doc(&json!([block]))), ["a", "b", "c"]);
}

#[test]
fn nested_lists_mark_every_item_and_indent_none() {
    let inner = json!({ "type": "orderedList", "content": [
        item(&[paragraph(&[text("deep")])]) ] });
    let outer = json!({ "type": "bulletList", "content": [
        item(&[paragraph(&[text("top")]), inner.clone()]),
        item(&[inner]) ] });

    assert_eq!(
        plain_lines(&doc(&json!([outer]))),
        ["- top", "- deep", "- deep"]
    );
}

#[test]
fn a_task_list_marks_each_task() {
    let tasks = json!({ "type": "taskList", "content": [
        { "type": "taskItem", "attrs": { "state": "TODO" }, "content": [text("write")] },
        { "type": "taskItem", "attrs": { "state": "DONE" }, "content": [text("ship")] } ] });

    assert_eq!(plain_lines(&doc(&json!([tasks]))), ["- write", "- ship"]);
}

#[test]
fn a_panel_a_quote_and_table_cells_give_the_text_inside() {
    let panel = json!({ "type": "panel", "content": [paragraph(&[text("note")])] });
    let quote = json!({ "type": "blockquote", "content": [paragraph(&[text("said")])] });
    let table = json!({ "type": "table", "content": [{ "type": "tableRow", "content": [
        { "type": "tableHeader", "content": [paragraph(&[text("h")])] },
        { "type": "tableCell", "content": [paragraph(&[text("c")])] } ] }] });

    assert_eq!(
        plain_lines(&doc(&json!([panel, quote, table]))),
        ["note", "said", "h", "c"]
    );
}

#[test]
fn an_inline_node_gives_its_text_then_its_attribute_text_then_its_address() {
    let parts = [
        text("hi "),
        json!({ "type": "mention", "attrs": { "id": "1", "text": "@Ana" } }),
        text(" "),
        json!({ "type": "inlineCard", "attrs": { "url": "https://a.test/x" } }),
        json!({ "type": "status", "attrs": { "color": "red" } }),
        json!({ "type": "emoji", "text": "ok" }),
    ];

    assert_eq!(
        plain_lines(&doc(&json!([paragraph(&parts)]))),
        ["hi @Ana https://a.test/xok"]
    );
}

#[test]
fn a_hard_break_splits_the_paragraph_and_a_text_of_blanks_holds_nothing() {
    let parts = [text("a"), json!({ "type": "hardBreak" }), text("  ")];

    assert_eq!(plain_lines(&doc(&json!([paragraph(&parts)]))), ["a"]);
}
