#![allow(clippy::unwrap_used)]

mod support;

use adf::{from_markdown, from_markdown_over, to_markdown};
use serde_json::{Value, json};
use support::{doc, paragraph, text};

fn blank() -> Value {
    json!({ "type": "paragraph" })
}

fn word(value: &str) -> Value {
    paragraph(&json!([text(value)]))
}

fn item(blocks: &Value) -> Value {
    json!({ "type": "listItem", "content": blocks })
}

fn bullets(items: &Value) -> Value {
    json!({ "type": "bulletList", "content": items })
}

fn edited(opened: &Value, from: &str, to: &str) -> Value {
    let written = to_markdown(Some(opened)).unwrap();
    assert!(written.contains(from), "{from:?} in {written:?}");
    from_markdown_over(&written.replace(from, to), Some(opened)).unwrap()
}

fn assert_no_item_starts_with_a_list(node: &Value, typed: &str) {
    if node["type"] == "listItem" {
        let first = node["content"][0]["type"].as_str().unwrap();
        assert!(!first.ends_with("List"), "{typed:?} gave {node}");
    }
    for child in node["content"].as_array().into_iter().flatten() {
        assert_no_item_starts_with_a_list(child, typed);
    }
}

fn under_an_empty_item(nested: &Value) -> Value {
    doc(&json!([bullets(&json!([item(&json!([blank(), nested]))]))]))
}

#[test]
fn an_edit_under_an_empty_parent_item_keeps_its_empty_paragraph() {
    let opened = under_an_empty_item(&bullets(&json!([item(&json!([word("w")]))])));

    let sent = edited(&opened, "w", "changed");

    assert_eq!(
        sent,
        under_an_empty_item(&bullets(&json!([item(&json!([word("changed")]))])))
    );
}

#[test]
fn no_list_item_is_sent_starting_with_a_list() {
    let nested = [
        bullets(&json!([item(&json!([word("w")]))])),
        json!({ "type": "orderedList", "attrs": { "order": 1 }, "content": [item(&json!([word("w")]))] }),
        json!({ "type": "taskList", "attrs": { "localId": "l" }, "content": [
            { "type": "taskItem", "attrs": { "localId": "i", "state": "TODO" }, "content": [text("w")] }
        ] }),
    ];
    let parents = [
        under_an_empty_item(&nested[0]),
        under_an_empty_item(&nested[1]),
        under_an_empty_item(&nested[2]),
        doc(&json!([bullets(&json!([item(&json!([
            word("a"),
            nested[0]
        ]))]))])),
    ];
    let typed = [
        "-\n  - changed",
        "-\n  1. changed",
        "-\n  - [ ] changed",
        "- - changed",
        "1.\n   - changed",
        "> -\n>   - changed",
        "-\n  -\n    - changed",
        "- kept\n-\n  - changed",
    ];
    for typed in typed {
        assert_no_item_starts_with_a_list(&from_markdown(typed).unwrap(), typed);
        for opened in &parents {
            let sent = from_markdown_over(typed, Some(opened)).unwrap();
            assert_no_item_starts_with_a_list(&sent, typed);
        }
    }
}

#[test]
fn an_empty_item_over_a_nested_list_reads_back() {
    for nested in [
        bullets(&json!([item(&json!([word("w")]))])),
        json!({ "type": "orderedList", "attrs": { "order": 3 }, "content": [item(&json!([word("w")]))] }),
    ] {
        let document = under_an_empty_item(&nested);
        let written = to_markdown(Some(&document)).unwrap();
        assert_eq!(from_markdown(&written), Some(document), "{written:?}");
    }
}
