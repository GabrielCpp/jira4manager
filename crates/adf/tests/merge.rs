#![allow(clippy::unwrap_used)]

mod support;

use adf::{from_markdown, from_markdown_over, to_markdown};
use serde_json::{Value, json};
use support::{doc, hard_break, item, paragraph, text, without_ids};

fn blank() -> Value {
    json!({ "type": "paragraph" })
}

fn word(value: &str) -> Value {
    paragraph(&json!([text(value)]))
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

fn spaced(blocks: &[Value]) -> Value {
    let mut content = vec![spacer("first")];
    for (at, block) in blocks.iter().enumerate() {
        content.push(block.clone());
        content.push(spacer(&at.to_string()));
    }
    Value::Array(content)
}

fn spacer(id: &str) -> Value {
    json!({ "type": "paragraph", "attrs": { "localId": id } })
}

fn of_every_kind() -> Vec<Value> {
    vec![
        word("alpha"),
        json!({ "type": "heading", "attrs": { "level": 2 }, "content": [text("bravo")] }),
        bullets(&json!([item(&json!([word("charlie")]))])),
        json!({ "type": "codeBlock", "content": [text("delta")] }),
        word("echo"),
        json!({ "type": "blockquote", "content": [word("foxtrot")] }),
        json!({ "type": "taskList", "attrs": { "localId": "l" }, "content": [
            { "type": "taskItem", "attrs": { "localId": "i", "state": "TODO" }, "content": [text("golf")] }
        ] }),
        word("hotel"),
    ]
}

const EVERY_KIND_WORDS: [&str; 8] = [
    "alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel",
];

fn replaced(document: &Value, from: &str, to: &str) -> Value {
    serde_json::from_str(&document.to_string().replace(from, to)).unwrap()
}

fn restore_task_ids(node: &mut Value) {
    if node["type"] == "taskItem" {
        node["attrs"]["localId"] = json!("i");
    }
    let content = node.get_mut("content").and_then(Value::as_array_mut);
    for child in content.into_iter().flatten() {
        restore_task_ids(child);
    }
}

#[test]
fn changing_one_paragraph_keeps_the_empty_paragraphs_beside_it() {
    let opened = doc(&json!([
        word("Goal"),
        blank(),
        word("Scope"),
        blank(),
        word("Risks")
    ]));

    let sent = edited(&opened, "Scope", "Scope grows");

    assert_eq!(sent, replaced(&opened, "Scope", "Scope grows"));
}

#[test]
fn a_changed_block_of_any_kind_keeps_every_empty_paragraph() {
    let blocks = spaced(&of_every_kind());
    let documents = [
        doc(&blocks),
        doc(&json!([{ "type": "blockquote", "content": blocks }])),
        doc(&json!([bullets(&json!([item(&blocks)]))])),
    ];
    for opened in documents {
        for from in EVERY_KIND_WORDS {
            let to = format!("{from} grows");
            let mut sent = edited(&opened, from, &to);
            restore_task_ids(&mut sent);
            assert_eq!(sent, replaced(&opened, from, &to), "{from}");
        }
    }
}

#[test]
fn every_block_changed_at_once_keeps_every_empty_paragraph() {
    let opened = doc(&spaced(&[word("one"), word("two"), word("three")]));

    let sent =
        from_markdown_over("one changed\n\ntwo changed\n\nthree changed", Some(&opened)).unwrap();

    assert_eq!(
        sent,
        doc(&spaced(&[
            word("one changed"),
            word("two changed"),
            word("three changed")
        ]))
    );
}

#[test]
fn a_block_turned_into_another_kind_keeps_the_empty_paragraphs_beside_it() {
    let opened = doc(&spaced(&[word("goal"), word("scope"), word("risks")]));
    for typed in ["## scope", "- scope", "> scope", "```\nscope\n```", "---"] {
        let sent = edited(&opened, "scope", typed);

        let content = sent["content"].as_array().unwrap();
        let ids: Vec<&str> = content
            .iter()
            .filter_map(|block| block["attrs"]["localId"].as_str())
            .collect();
        assert_eq!(ids, ["first", "0", "1", "2"], "{typed}");
        assert_eq!(content.len(), 7, "{typed}");
    }
}

#[test]
fn an_empty_paragraph_goes_with_a_deleted_neighbour() {
    let opened = doc(&spaced(&[word("goal"), word("scope"), word("risks")]));

    let sent = from_markdown_over("goal\n\nrisks", Some(&opened)).unwrap();

    assert_eq!(
        sent["content"],
        json!([spacer("first"), word("goal"), word("risks"), spacer("2")])
    );
}

#[test]
fn an_empty_paragraph_goes_when_a_new_block_separates_its_neighbours() {
    let opened = doc(&spaced(&[word("goal"), word("scope")]));

    let sent = from_markdown_over("goal\n\nnew\n\nscope", Some(&opened)).unwrap();

    assert_eq!(
        sent["content"],
        json!([
            spacer("first"),
            word("goal"),
            word("new"),
            word("scope"),
            spacer("1")
        ])
    );
}

#[test]
fn an_emptied_container_holds_one_empty_paragraph() {
    let opened = doc(&json!([bullets(&json!([item(&json!([
        word("a"),
        blank()
    ]))]))]));

    let sent = from_markdown_over("-", Some(&opened)).unwrap();

    assert_eq!(
        sent,
        doc(&json!([bullets(&json!([item(&json!([blank()]))]))]))
    );
}

#[test]
fn changing_one_of_two_equal_paragraphs_keeps_the_rest() {
    let content = |words: [&str; 3]| spaced(&words.map(word));
    for changed in 0..3 {
        let mut words = ["same"; 3];
        let opened = doc(&content(words));
        words[changed] = "changed";

        let sent = from_markdown_over(&words.join("\n\n"), Some(&opened)).unwrap();

        assert_eq!(sent, doc(&content(words)), "{changed}");
    }
    let opened = doc(&content(["same"; 3]));

    let sent = from_markdown_over("first\n\nsame\n\nlast", Some(&opened)).unwrap();

    assert_eq!(sent, doc(&content(["first", "same", "last"])));
}

#[test]
fn mentions_of_one_account_each_keep_their_own_attributes() {
    let named =
        json!({ "type": "mention", "attrs": { "id": "a", "text": "@Ada", "localId": "one" } });
    let other =
        json!({ "type": "mention", "attrs": { "id": "a", "text": "@Ada King", "localId": "two" } });
    let unnamed = json!({ "type": "mention", "attrs": { "id": "a", "localId": "three" } });
    let opened = doc(&json!([paragraph(&json!([
        named,
        text(" "),
        other,
        text(" "),
        unnamed,
        text(" end")
    ]))]));

    let sent = edited(&opened, "end", "finish");

    assert_eq!(sent, replaced(&opened, "end", "finish"));
}

fn assert_merge_keeps_what_was_typed(opened: &str, typed: &str) {
    let opened = from_markdown(opened).unwrap();
    assert_eq!(
        without_ids(from_markdown_over(typed, Some(&opened)).unwrap()),
        without_ids(from_markdown(typed).unwrap()),
        "{typed:?}"
    );
}

#[test]
fn text_typed_after_a_nested_task_list_is_sent() {
    let opened = from_markdown("- [ ] Parent\n  - [ ] Child").unwrap();
    let typed = "- [ ] Parent\n  - [ ] Child\n\n  Also tell billing";

    let sent = from_markdown_over(typed, Some(&opened)).unwrap();

    assert_eq!(
        sent["content"][0]["content"][0]["content"],
        json!([text("Parent"), hard_break(), text("Also tell billing")])
    );
}

#[test]
fn no_line_of_a_task_item_is_lost_around_its_nested_lists() {
    for (opened, appended) in [
        ("- [ ] Parent\n  - [ ] Child", "\n\n  Also tell billing"),
        ("- [ ] Parent\n  - [ ] Child", "\n\n  ```\n  code\n  ```"),
        ("- [ ] Parent\n  - [ ] Child", "\n\n  ![chart](u)"),
        ("- [ ] Parent\n  - [ ] Child", "\n\n  - plain item"),
        ("- [ ] a\n  - [ ] c", "\n\n  d\n\n  - [ ] e\n\n  f"),
        ("- [ ] a\n  - [ ] c\n  - [ ] e", "\n\n  f"),
        ("- [ ] a\n  - [ ] b\n    - [ ] c", "\n\n    after b"),
        ("- [ ] a\n  - [ ] b\n    - [ ] c", "\n\n  after a"),
        ("- [ ]\n  - [ ] Child", "\n\n  after"),
        ("- [ ] a\n- [ ] z", "\n- - [ ] child"),
    ] {
        assert_merge_keeps_what_was_typed(opened, &format!("{opened}{appended}"));
    }
    assert_merge_keeps_what_was_typed(
        "> - [ ] Parent\n>   - [ ] Child",
        "> - [ ] Parent\n>   - [ ] Child\n>\n>   Also tell billing",
    );
    assert_merge_keeps_what_was_typed(
        "- item\n\n  - [ ] Parent\n    - [ ] Child",
        "- item\n\n  - [ ] Parent\n    - [ ] Child\n\n    Also tell billing",
    );
}

fn coded(code: &str) -> Value {
    json!({ "type": "codeBlock", "content": [text(code)] })
}

fn after_code(code: &Value, last: &str) -> Value {
    let task = json!({ "type": "taskList", "attrs": { "localId": "l" }, "content": [
        { "type": "taskItem", "attrs": { "localId": "t", "state": "DONE" }, "content": [text("done")] }
    ] });
    doc(&json!([code, task, word(last)]))
}

#[test]
fn a_change_elsewhere_keeps_a_code_block_with_returns_and_what_follows_it() {
    let codes = [
        "one\r\ntwo",
        "one\rtwo",
        "one\r\rtwo",
        "one\r\r\ntwo",
        "end\r",
        "\r\n",
        "```\r```",
    ];
    for code in codes {
        let places = [
            coded(code),
            json!({ "type": "blockquote", "content": [coded(code)] }),
            bullets(&json!([item(&json!([word("a"), coded(code)]))])),
        ];
        for place in places {
            let opened = after_code(&place, "last");

            let sent = edited(&opened, "last", "changed");

            assert_eq!(sent, after_code(&place, "changed"), "{code:?}");
        }
    }
}

#[test]
fn typed_returns_end_lines_as_newlines_do() {
    let typed = [
        "one\n\n- two\n- three",
        "```\ncode\n```\n\nsee ![a picture](https://x.test/p.png)\nnow",
        "[unused]: https://x.test\n\n| a |\n| - |\n| b |",
        "> <div>\n> raw\n> </div>\n\nafter",
    ];
    for text in typed {
        for ending in ["\r", "\r\n"] {
            let sent = from_markdown(&text.replace('\n', ending));

            assert_eq!(sent, from_markdown(text), "{text:?} with {ending:?}");
        }
    }
}
