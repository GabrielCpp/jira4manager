#![allow(clippy::unwrap_used)]

use adf::{Block, DescriptionView, Inline, Style, from_markdown, to_view};
use serde_json::{Value, json};

fn doc(text: &str) -> Vec<Value> {
    from_markdown(text).unwrap()["content"]
        .as_array()
        .unwrap()
        .clone()
}

fn text(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

fn marked(value: &str, mark: &Value) -> Value {
    json!({ "type": "text", "text": value, "marks": [mark] })
}

#[test]
fn blank_text_has_no_document() {
    assert_eq!(from_markdown(""), None);
    assert_eq!(from_markdown("  \n\t\n"), None);
}

#[test]
fn the_document_has_the_root_and_a_version() {
    let converted = from_markdown("hello").unwrap();

    assert_eq!(converted["type"], "doc");
    assert_eq!(converted["version"], 1);
}

#[test]
fn a_paragraph_and_a_heading() {
    assert_eq!(
        doc("# Plan\n\nShip it"),
        [
            json!({ "type": "heading", "attrs": { "level": 1 }, "content": [text("Plan")] }),
            json!({ "type": "paragraph", "content": [text("Ship it")] }),
        ]
    );
}

#[test]
fn heading_levels_one_to_six() {
    for level in 1..=6 {
        let source = format!("{} T", "#".repeat(level));
        assert_eq!(doc(&source)[0]["attrs"]["level"], level);
    }
}

#[test]
fn the_text_marks() {
    assert_eq!(
        doc("**b** *i* `c` ~~s~~ [l](https://x.test/a)")[0]["content"],
        json!([
            marked("b", &json!({ "type": "strong" })),
            text(" "),
            marked("i", &json!({ "type": "em" })),
            text(" "),
            marked("c", &json!({ "type": "code" })),
            text(" "),
            marked("s", &json!({ "type": "strike" })),
            text(" "),
            marked(
                "l",
                &json!({ "type": "link", "attrs": { "href": "https://x.test/a" } })
            ),
        ])
    );
}

#[test]
fn nested_marks_keep_both() {
    let content = doc("**bold *both***")[0]["content"].clone();

    assert_eq!(content[1]["text"], "both");
    assert_eq!(
        content[1]["marks"],
        json!([{ "type": "strong" }, { "type": "em" }])
    );
}

#[test]
fn a_bullet_list_keeps_its_items_in_order() {
    assert_eq!(
        doc("- one\n- two")[0],
        json!({ "type": "bulletList", "content": [
            { "type": "listItem", "content": [{ "type": "paragraph", "content": [text("one")] }] },
            { "type": "listItem", "content": [{ "type": "paragraph", "content": [text("two")] }] },
        ] })
    );
}

#[test]
fn an_ordered_list_keeps_its_start() {
    let list = &doc("3. a\n4. b")[0];

    assert_eq!(list["type"], "orderedList");
    assert_eq!(list["attrs"]["order"], 3);
}

#[test]
fn a_task_list_carries_each_state() {
    let list = &doc("- [ ] open\n- [x] done")[0];

    assert_eq!(list["type"], "taskList");
    assert_eq!(list["content"][0]["type"], "taskItem");
    assert_eq!(list["content"][0]["attrs"]["state"], "TODO");
    assert_eq!(list["content"][1]["attrs"]["state"], "DONE");
    assert_eq!(list["content"][1]["content"], json!([text("done")]));
}

#[test]
fn a_code_block_keeps_its_language_and_loses_its_trailing_newline() {
    assert_eq!(
        doc("```rust\nlet a = 1;\n```")[0],
        json!({ "type": "codeBlock", "attrs": { "language": "rust" }, "content": [text("let a = 1;")] })
    );
    assert_eq!(doc("```\nx\n```")[0].get("attrs"), None);
}

#[test]
fn a_quote_a_rule_and_a_hard_break() {
    let blocks = doc("> quoted\n\n---\n\nline one  \nline two");

    assert_eq!(blocks[0]["type"], "blockquote");
    assert_eq!(blocks[0]["content"][0]["type"], "paragraph");
    assert_eq!(blocks[1], json!({ "type": "rule" }));
    assert_eq!(
        blocks[2]["content"],
        json!([text("line one"), { "type": "hardBreak" }, text("line two")])
    );
}

#[test]
fn a_table_travels_as_the_literal_lines_of_one_paragraph_between_its_neighbours() {
    let blocks = doc("before\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\nafter");

    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[0]["content"], json!([text("before")]));
    assert_eq!(
        blocks[1],
        json!({ "type": "paragraph", "content": [
            text("| a | b |"), { "type": "hardBreak" },
            text("|---|---|"), { "type": "hardBreak" },
            text("| 1 | 2 |"),
        ] })
    );
    assert_eq!(blocks[2]["content"], json!([text("after")]));
}

#[test]
fn an_image_keeps_its_title_its_marks_and_its_reference_form_as_typed() {
    for source in [
        "![a *b*](u \"title\")",
        "![x](<a b.png>)",
        "![x][r]\n\n[r]: u",
    ] {
        let first = source.lines().next().unwrap();
        assert_eq!(doc(source)[0]["content"], json!([text(first)]), "{source}");
    }
}

#[test]
fn an_image_travels_as_its_literal_text_inside_its_paragraph() {
    assert_eq!(
        doc("see ![logo](a.png) here")[0]["content"],
        json!([text("see ![logo](a.png) here")])
    );
}

#[test]
fn an_html_block_is_kept_as_literal_text() {
    assert_eq!(
        doc("<div>hi</div>")[0],
        json!({ "type": "paragraph", "content": [text("<div>hi</div>")] })
    );
}

#[test]
fn a_description_in_the_subset_is_drawn_as_that_heading_phrase_and_list() {
    let converted = from_markdown("# Plan\n\nShip **now**\n\n- one\n- two").unwrap();

    let DescriptionView::Shown(shown) = to_view(Some(&converted)) else {
        panic!("expected blocks");
    };
    let blocks = &shown.blocks;
    assert_eq!(
        blocks[0],
        Block::Heading {
            level: 1,
            inlines: vec![Inline::plain("Plan")]
        }
    );
    let Block::Paragraph(inlines) = &blocks[1] else {
        panic!("expected a paragraph");
    };
    assert_eq!(inlines[0], Inline::plain("Ship "));
    let Inline::Text { text, marks } = &inlines[1] else {
        panic!("expected text");
    };
    assert_eq!(text, "now");
    assert!(marks.has(Style::Strong));
    assert!(matches!(&blocks[2], Block::BulletList(items) if items.len() == 2));
}

fn typed_text(blocks: &[Value]) -> String {
    fn walk(node: &Value, out: &mut String) {
        out.push_str(node["text"].as_str().unwrap_or_default());
        if node["type"] == "hardBreak" {
            out.push('\n');
        }
        for child in node["content"].as_array().into_iter().flatten() {
            walk(child, out);
        }
    }
    let mut out = String::new();
    for block in blocks {
        walk(block, &mut out);
    }
    out
}

#[test]
fn a_link_with_no_label_keeps_its_source_text() {
    assert_eq!(
        doc("see [](https://example.com/x) now")[0]["content"],
        json!([text("see [](https://example.com/x) now")])
    );
    for (typed, kept) in [
        ("[](https://example.com/x)", "[](https://example.com/x)"),
        (
            "é [](<https://example.com/a b> \"t\") é",
            "é [](<https://example.com/a b> \"t\") é",
        ),
        ("# see [](u)", "see [](u)"),
        ("- see [](u) now", "see [](u) now"),
        ("- [ ] see [](u) now", "see [](u) now"),
        ("> [](u)", "[](u)"),
        ("- a\n\n  > b [](u)", "ab [](u)"),
        ("[ ](u)", "[ ](u)"),
        ("see [\n](u) now", "see [\n](u) now"),
        ("> see [\n> ](u) now", "see [\n](u) now"),
        ("> ![a\n> b](u)", "![a\nb](u)"),
        ("[](accountId:x)", "[](accountId:x)"),
        ("@[](accountId:x)", "@[](accountId:x)"),
        ("[]()", "[]()"),
        ("see [][r]\n\n[r]: u", "see [][r][r]: u"),
    ] {
        assert_eq!(typed_text(&doc(typed)), kept, "{typed:?}");
    }
}

#[test]
fn a_link_with_no_label_keeps_the_marks_around_it() {
    assert_eq!(
        doc("**a [](u) b**")[0]["content"],
        json!([marked("a [](u) b", &json!({ "type": "strong" }))])
    );
}
