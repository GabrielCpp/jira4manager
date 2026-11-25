#![allow(clippy::unwrap_used)]

mod support;

use std::path::PathBuf;

use adf::{from_markdown, from_markdown_over, to_markdown};
use serde_json::{Value, json};
use support::{doc, hard_break, marked, paragraph, parts_doc, text};

fn file(path: &str) -> String {
    std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap()
}

fn fixture(name: &str) -> Value {
    serde_json::from_str(&file(&format!("fixtures/adf/{name}.json"))).unwrap()
}

fn markdown(name: &str) -> String {
    let text = file(&format!("fixtures/adf/{name}.md"));
    text.strip_suffix('\n').unwrap().to_owned()
}

fn case(name: &str) -> Value {
    serde_json::from_str(&file(&format!(
        "../jira-api/fixtures/jira/descriptions/{name}.json"
    )))
    .unwrap()
}

fn without_ids(mut value: Value) -> Value {
    strip(&mut value);
    value
}

fn strip(value: &mut Value) {
    if let Some(node) = value.as_object_mut() {
        if let Some(attrs) = node.get_mut("attrs").and_then(Value::as_object_mut) {
            attrs.remove("localId");
            if attrs.is_empty() {
                node.remove("attrs");
            }
        }
        if let Some(content) = node.get_mut("content").and_then(Value::as_array_mut) {
            content.iter_mut().for_each(strip);
        }
    }
}

fn mention(id: &str, name: &str) -> Value {
    json!({ "type": "mention", "attrs": { "id": id, "text": name } })
}

fn ada() -> Value {
    mention("712020:ada-lovelace", "@Ada Lovelace")
}

const ADA: &str = "@[Ada Lovelace](accountId:712020:ada-lovelace)";

fn sent(over: &Value, typed: &str) -> Value {
    from_markdown_over(typed, Some(over)).unwrap()
}

fn content_of(typed: &str) -> Value {
    from_markdown(typed).unwrap()["content"].clone()
}

fn assert_identical(name: &str, document: &Value) {
    let written = to_markdown(Some(document)).unwrap();
    assert_eq!(
        from_markdown_over(&written, Some(document)),
        Some(document.clone()),
        "{name}: {written:?}"
    );
    assert_survives_an_edit_in_each_block(name, document);
}

fn writes_inline_content(node: &Value) -> bool {
    let kind = node["type"].as_str().unwrap_or_default();
    matches!(kind, "paragraph" | "heading" | "taskItem" | "codeBlock")
        && node["content"]
            .as_array()
            .is_some_and(|held| !held.is_empty())
}

fn edit_block(node: &mut Value, wanted: usize, seen: &mut usize) -> bool {
    let found = writes_inline_content(node);
    let Some(content) = node.get_mut("content").and_then(Value::as_array_mut) else {
        return false;
    };
    if !found {
        return content
            .iter_mut()
            .any(|child| edit_block(child, wanted, seen));
    }
    *seen += 1;
    if *seen <= wanted {
        return false;
    }
    match content.last_mut() {
        Some(last) if last["type"] == "text" && last.get("marks").is_none() => {
            last["text"] = json!(format!("{} zq", last["text"].as_str().unwrap()));
        }
        _ => content.push(text(" zq")),
    }
    true
}

fn as_markdown_keeps_it(node: &mut Value) {
    if node["type"] == "orderedList" && node["attrs"]["order"].is_null() {
        node["attrs"] = json!({ "order": 1 });
    }
    let spaced_breaks = node["type"] == "heading" && node["attrs"]["level"].as_u64() > Some(2);
    let Some(content) = node.get_mut("content").and_then(Value::as_array_mut) else {
        return;
    };
    let mut kept: Vec<Value> = Vec::new();
    for mut child in std::mem::take(content) {
        as_markdown_keeps_it(&mut child);
        if spaced_breaks && child["type"] == "hardBreak" {
            child = text(" ");
        }
        if child["type"] != "text" {
            kept.push(child);
            continue;
        }
        for letter in child["text"].as_str().unwrap().chars() {
            let mut piece = child.clone();
            piece["text"] = json!(letter.to_string());
            if letter.is_whitespace() {
                piece.as_object_mut().unwrap().remove("marks");
            }
            match kept.last_mut() {
                Some(last) if last["type"] == "text" && last.get("marks") == piece.get("marks") => {
                    last["text"] = json!(format!("{}{letter}", last["text"].as_str().unwrap()));
                }
                _ => kept.push(piece),
            }
        }
    }
    *content = kept;
}

fn compared(document: Value) -> Value {
    let mut document = without_ids(document);
    as_markdown_keeps_it(&mut document);
    document
}

fn assert_survives_an_edit_in_each_block(name: &str, document: &Value) {
    for wanted in 0.. {
        let mut edited = document.clone();
        if !edit_block(&mut edited, wanted, &mut 0) {
            break;
        }
        let typed = to_markdown(Some(&edited)).unwrap();
        assert_eq!(
            from_markdown_over(&typed, Some(document)).map(compared),
            Some(compared(edited)),
            "{name}, block {wanted}: {typed:?}"
        );
    }
}

fn assert_reads_back(name: &str, document: &Value) {
    let written = to_markdown(Some(document)).unwrap();
    assert_eq!(
        from_markdown(&written).map(without_ids),
        Some(without_ids(document.clone())),
        "{name}: {written:?}"
    );
}

const PAIRS: [(&str, bool); 14] = [
    ("paragraph", true),
    ("heading", true),
    ("hard-break", true),
    ("lists", false),
    ("marks-and-link", true),
    ("code-block", true),
    ("tasks", true),
    ("quote-and-rule", true),
    ("mentions", false),
    ("escapes", true),
    ("nested", true),
    ("code-fences", true),
    ("links", true),
    ("blank-paragraphs", false),
];

#[test]
fn every_golden_pair_writes_its_markdown() {
    for (name, _) in PAIRS.into_iter().chain([("empty", false)]) {
        assert_eq!(
            to_markdown(Some(&fixture(name))),
            Some(markdown(name)),
            "{name}"
        );
    }
}

#[test]
fn every_golden_pair_survives_over_the_opened_document() {
    for (name, _) in PAIRS {
        let document = fixture(name);
        assert_eq!(
            from_markdown_over(&markdown(name), Some(&document)),
            Some(document.clone()),
            "{name}"
        );
        assert_survives_an_edit_in_each_block(name, &document);
    }
}

#[test]
fn the_golden_markdown_alone_reads_as_the_golden_document() {
    for (name, alone) in PAIRS {
        if alone {
            assert_eq!(
                from_markdown(&markdown(name)).map(without_ids),
                Some(without_ids(fixture(name))),
                "{name}"
            );
        }
    }
}

#[test]
fn every_book_document_the_app_can_edit_round_trips() {
    for name in [
        "supported_only",
        "blank_paragraph",
        "links_and_mentions",
        "one_paragraph_changed",
        "written_anew",
        "mention_moved",
        "mention_copied",
        "mention_relabelled",
        "mention_broken",
        "mention_forms_as_text",
        "outside_the_subset_as_text",
        "empty_containers",
        "twenty_thousand_characters",
        "criteria",
    ] {
        assert_identical(name, &case(name));
    }
}

#[test]
fn a_locked_document_has_no_markdown() {
    for name in [
        "panel_table_image",
        "unsupported_marks",
        "with_a_panel",
        "inline_nodes",
    ] {
        assert_eq!(to_markdown(Some(&case(name))), None, "{name}");
    }
}

#[test]
fn a_missing_or_contentless_document_writes_nothing() {
    for held in [None, Some(Value::Null), Some(doc(&json!([])))] {
        assert_eq!(to_markdown(held.as_ref()), Some(String::new()));
    }
}

fn heading(level: u8, parts: &Value) -> Value {
    json!({ "type": "heading", "attrs": { "level": level }, "content": parts })
}

fn item(blocks: &Value) -> Value {
    json!({ "type": "listItem", "content": blocks })
}

#[test]
fn marks_alone_and_together_read_back() {
    let marks = ["strong", "em", "code", "strike"];
    let mut documents = Vec::new();
    for first in marks {
        documents.push(vec![marked("one", &[first])]);
        for second in marks {
            if first != second && first != "code" {
                documents.push(vec![marked("one", &[first, second])]);
                documents.push(vec![
                    marked("one", &[first]),
                    text(" two "),
                    marked("three", &[second]),
                ]);
                documents.push(vec![
                    text("a "),
                    marked("one", &[first]),
                    marked("two", &[first, second]),
                    text(" b"),
                ]);
                documents.push(vec![marked("(one)", &[first]), text("two")]);
                documents.push(vec![text("two"), marked("(one)", &[first])]);
            }
        }
    }
    for parts in documents {
        assert_reads_back("marks", &doc(&json!([paragraph(&Value::Array(parts))])));
    }
}

#[test]
fn a_mark_whose_text_starts_or_ends_with_a_space_survives_over_the_opened_document() {
    for parts in [
        json!([text("a"), marked(" bold ", &["strong"]), text("b")]),
        json!([marked(" x", &["em"])]),
        json!([marked("x ", &["strike"]), text("tail")]),
        json!([marked("   ", &["strong"])]),
        json!([marked("same", &["strong"]), marked(" marks", &["strong"])]),
    ] {
        assert_identical("spaced marks", &doc(&json!([paragraph(&parts)])));
    }
}

#[test]
fn hard_breaks_in_every_place_survive() {
    let breaks = [
        vec![text("a"), hard_break(), text("b")],
        vec![hard_break(), text("a")],
        vec![text("a"), hard_break()],
        vec![text("a"), hard_break(), hard_break(), text("b")],
        vec![hard_break()],
        vec![hard_break(), hard_break()],
        vec![text("a  "), hard_break(), text("  b")],
        vec![
            marked("a", &["strong"]),
            hard_break(),
            marked("b", &["strong"]),
        ],
        vec![text("a"), hard_break(), text("- b")],
        vec![text("a"), hard_break(), text("1. b")],
        vec![text("a"), hard_break(), text("= b")],
        vec![text("a"), hard_break(), text(":--")],
        vec![text("a\\"), hard_break(), text("b\\")],
    ];
    for parts in breaks {
        let parts = Value::Array(parts);
        for document in [
            doc(&json!([paragraph(&parts)])),
            doc(
                &json!([{ "type": "taskList", "attrs": { "localId": "l" }, "content": [
                { "type": "taskItem", "attrs": { "localId": "i", "state": "TODO" }, "content": parts }
            ] }]),
            ),
            doc(&json!([heading(1, &parts)])),
            doc(&json!([heading(2, &parts)])),
            doc(&json!([heading(4, &parts)])),
        ] {
            assert_identical("hard breaks", &document);
        }
        assert_reads_back("paragraph breaks", &doc(&json!([paragraph(&parts)])));
    }
}

#[test]
fn structured_documents_read_back() {
    let classes = [
        (
            "headings with marks",
            doc(&json!([
                heading(3, &json!([text("a "), marked("b", &["strong"])])),
                heading(1, &json!([text("ends #")])),
                heading(2, &json!([text("#")])),
            ])),
        ),
        (
            "text starting with markers",
            doc(&json!([
                paragraph(&json!([text("#hash")])),
                paragraph(&json!([text("12) twelve")])),
                paragraph(&json!([text("+1")])),
                paragraph(&json!([text("=== not a setext line")])),
                paragraph(&json!([text("---")])),
                paragraph(&json!([text("***")])),
                paragraph(&json!([text("___")])),
                paragraph(&json!([text("    indented")])),
                paragraph(&json!([text("\ttab")])),
                paragraph(&json!([text("trailing   ")])),
                paragraph(&json!([text("[ ] not a task")])),
                paragraph(&json!([text("```")])),
                paragraph(&json!([text("~~~")])),
                paragraph(&json!([text("<div>not html</div>")])),
                paragraph(&json!([text("a &#33; entity and &copy; too")])),
                paragraph(&json!([text("[unused]: https://example.com")])),
                paragraph(&json!([text("user@[x]")])),
                paragraph(&json!([
                    text("hi!"),
                    json!({ "type": "text", "text": "link", "marks": [
                { "type": "link", "attrs": { "href": "u" } }] })
                ])),
            ])),
        ),
        (
            "code spans",
            doc(&json!([paragraph(&json!([
                marked("a`b", &["code"]),
                text(" "),
                marked("`", &["code"]),
                text(" "),
                marked("x|y", &["code"])
            ]))])),
        ),
        (
            "lists inside items",
            doc(&json!([{ "type": "bulletList", "content": [
            item(&json!([{ "type": "rule" }])),
            item(&json!([{ "type": "codeBlock", "content": [text("c\n\nd")] }])),
            item(&json!([paragraph(&json!([text("p")])), { "type": "orderedList", "attrs": { "order": 5 }, "content": [
                item(&json!([paragraph(&json!([text("five")]))]))
            ] }])),
            item(&json!([{ "type": "blockquote", "content": [paragraph(&json!([text("q")]))] }])),
        ] }])),
        ),
        (
            "two lists of one kind",
            doc(&json!([
                { "type": "bulletList", "content": [item(&json!([paragraph(&json!([text("a")]))]))] },
                { "type": "taskList", "attrs": { "localId": "t" }, "content": [
                    { "type": "taskItem", "attrs": { "localId": "u", "state": "DONE" }, "content": [text("b")] }] },
                { "type": "bulletList", "content": [item(&json!([paragraph(&json!([text("c")]))]))] },
                { "type": "orderedList", "attrs": { "order": 1 }, "content": [item(&json!([paragraph(&json!([text("d")]))]))] },
                { "type": "orderedList", "attrs": { "order": 1 }, "content": [item(&json!([paragraph(&json!([text("e")]))]))] },
            ])),
        ),
        (
            "quotes",
            doc(&json!([
                { "type": "blockquote", "content": [paragraph(&json!([text("a")])), paragraph(&json!([text("b")]))] },
                { "type": "blockquote", "content": [paragraph(&json!([text("c")]))] },
            ])),
        ),
    ];
    for (name, document) in classes {
        assert_reads_back(name, &document);
        assert_identical(name, &document);
    }
}

#[test]
fn empty_paragraphs_keep_their_place() {
    let blank = json!({ "type": "paragraph" });
    let word = paragraph(&json!([text("w")]));
    for content in [
        json!([blank]),
        json!([blank, blank]),
        json!([blank, word]),
        json!([word, blank]),
        json!([word, blank, word]),
        json!([{ "type": "bulletList", "content": [item(&json!([blank]))] }]),
        json!([{ "type": "bulletList", "content": [item(&json!([blank, { "type": "bulletList", "content": [item(&json!([word]))] }]))] }]),
        json!([{ "type": "blockquote", "content": [blank] }]),
        json!([{ "type": "blockquote", "content": [word, blank, word] }]),
    ] {
        assert_identical("empty paragraphs", &doc(&content));
    }
}

#[test]
fn changing_one_paragraph_leaves_every_other_block_as_it_was() {
    let opened = case("supported_only");
    let written = to_markdown(Some(&opened)).unwrap();

    let sent = sent(
        &opened,
        &written.replace(
            "After the rule.",
            "After the rule, and one line the manager changed.",
        ),
    );

    assert_eq!(sent, case("one_paragraph_changed"));
}

#[test]
fn an_edited_block_keeps_the_blocks_and_ids_around_it() {
    let opened = fixture("blank-paragraphs");
    let sent = sent(&opened, "one\n\ntwo, changed");
    let blank = json!({ "type": "paragraph" });
    assert_eq!(
        sent["content"],
        json!([
            blank,
            paragraph(&json!([text("one")])),
            blank,
            blank,
            paragraph(&json!([text("two, changed")])),
            blank
        ])
    );
}

#[test]
fn a_task_list_keeps_its_ids_when_one_task_is_added_in_front() {
    let opened = fixture("tasks");
    let written = to_markdown(Some(&opened)).unwrap();

    let sent = sent(&opened, &format!("- [ ] new first\n{written}"));

    let items = &sent["content"][0]["content"];
    assert_eq!(items[1], opened["content"][0]["content"][0]);
    assert_eq!(sent["content"][0]["attrs"]["localId"], "f");
    let fresh = items[0]["attrs"]["localId"].as_str().unwrap();
    assert!(!["a", "b", "c", "d", "e", "f"].contains(&fresh), "{fresh}");
}

#[test]
fn a_new_task_never_repeats_an_id_the_document_holds() {
    let opened = from_markdown("- [ ] a\n- [ ] b").unwrap();
    let written = to_markdown(Some(&opened)).unwrap();

    let sent = sent(&opened, &format!("{written}\n- [ ] c"));

    let mut ids: Vec<&str> = sent["content"][0]["content"]
        .as_array()
        .unwrap()
        .iter()
        .map(|task| task["attrs"]["localId"].as_str().unwrap())
        .chain([sent["content"][0]["attrs"]["localId"].as_str().unwrap()])
        .collect();
    let count = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), count);
}

fn held() -> Value {
    doc(&json!([paragraph(&json!([ada(), text(" signs off")]))]))
}

#[test]
fn a_mention_keeps_its_account_wherever_it_is_moved_or_copied() {
    let moved = format!("Ask before the release.\n\n> - {ADA} signs off");
    assert_eq!(
        without_ids(sent(&held(), &moved)),
        without_ids(case("mention_moved"))
    );

    let copied = format!("{ADA} and again {ADA}\n\n- {ADA}");
    assert_eq!(
        without_ids(sent(&held(), &copied)),
        without_ids(case("mention_copied"))
    );
}

#[test]
fn a_relabelled_mention_keeps_its_account_under_the_new_name() {
    let typed = "@[Ada King](accountId:712020:ada-lovelace) signs off";
    assert_eq!(sent(&held(), typed), case("mention_relabelled"));
}

#[test]
fn a_broken_or_unheld_mention_form_is_kept_as_typed() {
    let broken = "@[Ada Lovelace](accountId:712020:ada signs off";
    assert_eq!(sent(&held(), broken), case("mention_broken"));

    let unheld = "@[Bo Chen](accountId:712020:bo-chen) and @Ada and @[Ada Lovelace]";
    assert_eq!(sent(&held(), unheld), case("mention_forms_as_text"));
}

#[test]
fn a_mention_form_is_a_mention_only_for_a_held_id_outside_code_and_escapes() {
    let plain = |typed: &str| {
        assert_eq!(
            sent(&held(), typed)["content"],
            json!([paragraph(&json!([text(typed)]))]),
            "{typed}"
        );
    };
    plain("@[Bo](accountId:712020:bo)");
    plain("@Ada and @Ada Lovelace");

    assert_eq!(
        sent(&held(), &format!("`{ADA}`"))["content"],
        json!([paragraph(&json!([marked(ADA, &["code"])]))])
    );
    assert_eq!(
        sent(&held(), &format!("```\n{ADA}\n```"))["content"][0]["type"],
        "codeBlock"
    );
    assert_eq!(
        sent(&held(), "\\@[Ada Lovelace](accountId:712020:ada-lovelace)")["content"][0]["content"]
            [0]["type"],
        "text"
    );
    assert_eq!(
        sent(&held(), &format!("x\\\\{ADA}"))["content"][0]["content"],
        json!([text("x\\"), ada()])
    );
    let link = sent(&held(), "[Ada Lovelace](accountId:712020:ada-lovelace)");
    assert_eq!(link["content"][0]["content"][0]["marks"][0]["type"], "link");
}

#[test]
fn a_retyped_form_and_an_edited_target_follow_the_held_ids() {
    let two = doc(&json!([paragraph(&json!([
        ada(),
        text(" and "),
        mention("712020:bo-chen", "@Bo Chen")
    ]))]));

    let retyped = sent(&two, "@[Grace](accountId:712020:bo-chen) first");

    assert_eq!(
        retyped["content"][0]["content"],
        json!([mention("712020:bo-chen", "@Grace"), text(" first")])
    );
}

#[test]
fn a_mention_with_no_text_stays_without_one() {
    let opened = doc(&json!([paragraph(
        &json!([{ "type": "mention", "attrs": { "id": "x" } }])
    )]));

    let sent = sent(&opened, "@[](accountId:x) here");

    assert_eq!(
        sent["content"][0]["content"][0],
        json!({ "type": "mention", "attrs": { "id": "x" } })
    );
}

#[test]
fn copied_mentions_share_no_local_id() {
    let opened = fixture("mentions");
    let ada = "@[Ada Lovelace](accountId:712020:ada)";
    let written = to_markdown(Some(&opened)).unwrap();

    let sent = sent(&opened, &format!("{ada} copied first\n\n{written}"));

    let text = sent.to_string();
    assert_eq!(text.matches("\"m1\"").count(), 1, "{text}");
    assert_eq!(text.matches("\"m2\"").count(), 1, "{text}");
}

#[test]
fn mentions_inside_nested_containers_are_found() {
    for typed in [
        format!("> - {ADA}"),
        format!("- a\n  - {ADA} deep"),
        format!("> > {ADA}"),
        format!("- [x] {ADA}"),
        format!("# Ask {ADA}"),
        format!("**ask** {ADA}"),
    ] {
        assert!(
            sent(&held(), &typed)
                .to_string()
                .contains("\"type\":\"mention\""),
            "{typed}"
        );
    }
}

#[test]
fn what_the_subset_lacks_travels_as_the_typed_text() {
    let typed = "| Owner | Area |\n| --- | --- |\n| Ana | Intake |\n\n![diagram](https://example.com/diagram.png)\n\n<div>raw <u>markup</u></div>\n\n[unused]: https://example.com/unused";
    assert_eq!(
        from_markdown(typed).unwrap(),
        case("outside_the_subset_as_text")
    );
}

#[test]
fn typed_lines_that_markdown_would_drop_are_kept() {
    for (typed, kept) in [
        ("[ref]: https://example.com", "[ref]: https://example.com"),
        ("[^1]: a footnote", "[^1]: a footnote"),
        ("####### x", "####### x"),
        ("https://example.com/bare", "https://example.com/bare"),
        ("text [^1] here", "text [^1] here"),
    ] {
        assert_eq!(
            content_of(typed),
            json!([paragraph(&json!([text(kept)]))]),
            "{typed}"
        );
    }
    assert_eq!(
        content_of("[a]: u\nfoo"),
        json!([
            paragraph(&json!([text("[a]: u")])),
            paragraph(&json!([text("foo")]))
        ])
    );
    assert_eq!(
        content_of("> [a]: u\n> text"),
        json!([{ "type": "blockquote", "content": [
            paragraph(&json!([text("[a]: u")])),
            paragraph(&json!([text("text")]))
        ] }])
    );
    let beside_a_used_one = content_of("[a]: u\n[b]: v\n\nsee [a]");
    assert_eq!(beside_a_used_one[0], paragraph(&json!([text("[b]: v")])));
    assert_eq!(beside_a_used_one[1]["content"][1]["text"], "a");
    assert_eq!(
        content_of("[a]: u\n[b]: v"),
        json!([paragraph(&json!([
            text("[a]: u"),
            hard_break(),
            text("[b]: v")
        ]))])
    );
    assert_eq!(
        content_of("> [a]: u"),
        json!([{ "type": "blockquote", "content": [paragraph(&json!([text("[a]: u")]))] }])
    );
    assert_eq!(
        content_of("- [a]: u"),
        json!([{ "type": "bulletList", "content": [item(&json!([paragraph(&json!([text("[a]: u")]))]))] }])
    );
    assert_eq!(
        content_of("one\n\n[a]: u\n\ntwo")[1],
        paragraph(&json!([text("[a]: u")]))
    );
}

#[test]
fn a_definition_typed_above_a_paragraph_leaves_that_paragraph_as_opened() {
    let opened = from_markdown("kept words").unwrap();

    let sent = sent(&opened, "[ref]: u\nkept words");

    assert_eq!(sent["content"][1], opened["content"][0]);
    assert_eq!(sent["content"].as_array().unwrap().len(), 2);
}

#[test]
fn a_used_reference_definition_gives_its_link_alone() {
    let content = content_of("[docs][d]\n\n[d]: https://example.com");

    assert_eq!(content.as_array().unwrap().len(), 1);
    assert_eq!(
        content[0]["content"][0]["marks"][0]["attrs"]["href"],
        "https://example.com"
    );
}

#[test]
fn empty_constructs_give_a_document_jira_accepts() {
    let content = without_ids(from_markdown("#\n\n-\n\n>\n\n- [ ]\n\n```\n```").unwrap());
    assert_eq!(content, without_ids(case("empty_containers")));
}

#[test]
fn typed_headings_lists_tasks_and_links_become_their_nodes() {
    assert_eq!(
        content_of("Title\n===\n\nSub\n---"),
        json!([
            heading(1, &json!([text("Title")])),
            heading(2, &json!([text("Sub")]))
        ])
    );
    assert_eq!(content_of("7. seven")[0]["attrs"], json!({ "order": 7 }));
    assert_eq!(
        content_of("<https://example.com> [x](javascript:alert(1)) [m](mailto:a@b.c)")[0]["content"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|part| part["marks"][0]["attrs"]["href"].as_str())
            .collect::<Vec<_>>(),
        ["https://example.com", "javascript:alert(1)", "mailto:a@b.c"]
    );
    let nested = content_of("> - [ ]\n> - [x] y");
    assert_eq!(nested[0]["content"][0]["type"], "taskList");
    let inside = content_of("> # head\n>\n> ---");
    assert_eq!(inside[0]["content"][0]["type"], "heading");
    assert_eq!(inside[0]["content"][1]["type"], "rule");
}

#[test]
fn escaped_characters_carry_no_mark() {
    assert_eq!(
        content_of("\\*not\\* \\# 1\\. \\@\\[x\\]"),
        json!([paragraph(&json!([text("*not* # 1. @[x]")]))])
    );
}

#[test]
fn a_leading_indented_block_stays_code() {
    assert_eq!(content_of("    code")[0]["type"], "codeBlock");
}

#[test]
fn blank_text_has_no_document_over_a_filled_one() {
    assert_eq!(from_markdown_over("  \n", Some(&held())), None);
}

#[test]
fn a_description_of_every_construct_typed_from_nothing_is_the_books_document() {
    let typed = "## Goal\n\nShip **the checklist** this week, *not later*. Run `make check`, skip ~~the old step~~ and read [the runbook](https://example.com/runbook).\n\n- Draft the steps\n- Review with the team\n\n1. Open the case\n2. Close the case\n\n- [x] Tell support\n- [ ] Tell billing\n\n```rust\nfn main() {}\n```\n\n> Keep the current sort order.\n\n---";
    assert_eq!(
        without_ids(from_markdown(typed).unwrap()),
        without_ids(case("written_anew"))
    );
}

fn assert_merge_keeps_what_was_typed(opened: &str, typed: &str) {
    let opened = from_markdown(opened).unwrap();
    assert_eq!(
        without_ids(sent(&opened, typed)),
        without_ids(from_markdown(typed).unwrap()),
        "{typed:?}"
    );
}

#[test]
fn text_typed_after_a_nested_task_list_is_sent() {
    let opened = from_markdown("- [ ] Parent\n  - [ ] Child").unwrap();

    let sent = sent(
        &opened,
        "- [ ] Parent\n  - [ ] Child\n\n  Also tell billing",
    );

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

fn linked(attrs: &Value) -> Value {
    json!({ "type": "text", "text": "here", "marks": [{ "type": "link", "attrs": attrs }] })
}

fn assert_each_reads_as(pairs: impl IntoIterator<Item = (Value, Value)>) {
    let changed: Vec<String> = pairs
        .into_iter()
        .filter_map(|(document, expected)| {
            let written = to_markdown(Some(&document)).unwrap();
            let read = from_markdown(&written).map(without_ids);
            (read != Some(without_ids(expected))).then(|| format!("{written:?} read as {read:?}"))
        })
        .collect();
    assert_eq!(changed, Vec::<String>::new());
}

fn assert_each_reads_back(documents: impl IntoIterator<Item = Value>) {
    assert_each_reads_as(
        documents
            .into_iter()
            .map(|document| (document.clone(), document)),
    );
}

#[test]
fn a_link_address_with_an_entity_shaped_run_reads_back() {
    let href = "https://x.test/r?a=1&copy;=2";
    assert_each_reads_back([doc(&json!([paragraph(&json!([linked(
        &json!({ "href": href })
    )]))]))]);
}

#[test]
fn every_link_address_and_title_reads_back_as_stored() {
    let addresses = [
        "https://x.test/r?a=1&copy;=2",
        "&amp;",
        "&amp;amp;",
        "a&#169;b",
        "a&#xA9;b",
        "a&#92;b",
        "a&unknown;b",
        "a&b&",
        "a\\&copy;",
        "a\\\\b\\",
        "a b&copy;",
        "(x)&amp;",
        "a)b",
        "<a>&lt;",
        "%26amp%3B",
        "q?x=\"y\"&z='w'",
        "a|b#c`d`*e*_f_~~g~~![h]",
        "é\u{a0}é;",
        " leading and trailing ",
        "a\tb",
        "a\nb",
        "\u{b}edges\u{c}",
        "\tedges\r",
        "",
    ];
    let titles = [
        "&copy;",
        "&amp;",
        "&#38;amp;",
        "a\\&amp;",
        "say \"hi\"",
        "back\\",
        "(p) 'q' <r>",
        "two\nlines",
        "two\n\nparagraphs",
        " spaced ",
    ];
    let plain = addresses.map(|href| json!({ "href": href }));
    let with_title = titles.map(|title| json!({ "href": "https://x.test", "title": title }));
    assert_each_reads_back(plain.iter().chain(&with_title).flat_map(|attrs| {
        let parts = json!([text("a "), linked(attrs), text(" b")]);
        [
            doc(&json!([paragraph(&parts)])),
            doc(&json!([heading(3, &parts)])),
            doc(&json!([{ "type": "bulletList", "content": [item(&json!([paragraph(&parts)]))] }])),
        ]
    }));
}

#[test]
fn a_code_language_with_an_entity_shaped_run_reads_back() {
    assert_each_reads_back(["a&amp;b", "&copy;", "a\\+b", "a&#96;b", "a`&lt;"].map(|language| {
        doc(&json!([{ "type": "codeBlock", "attrs": { "language": language }, "content": [text("c")] }]))
    }));
}

#[test]
fn bold_ending_in_a_non_breaking_space_survives_an_edit_beside_it() {
    let opened = doc(&json!([paragraph(&json!([
        marked("Owner:\u{a0}", &["strong"]),
        text("Ana")
    ]))]));
    let written = to_markdown(Some(&opened)).unwrap();

    let sent = sent(&opened, &written.replace("Ana", "Ana Ruiz"));

    assert_eq!(
        sent["content"][0]["content"],
        json!([marked("Owner:", &["strong"]), text("\u{a0}Ana Ruiz")])
    );
}

fn blanks() -> impl Iterator<Item = char> {
    ('\0'..=char::MAX).filter(|letter| letter.is_whitespace())
}

#[test]
fn every_blank_around_a_mark_is_written_outside_it() {
    let link = |value: &str| json!({ "type": "text", "text": value, "marks": [{ "type": "link", "attrs": { "href": "u" } }] });
    let mut pairs = Vec::new();
    for blank in blanks() {
        let around = format!("{blank}{blank}(owner:){blank}{blank}");
        let outside = format!("{blank}{blank}");
        let wraps: [&dyn Fn(&str) -> Value; 5] = [
            &|value| marked(value, &["strong"]),
            &|value| marked(value, &["em"]),
            &|value| marked(value, &["strike"]),
            &|value| marked(value, &["code"]),
            &link,
        ];
        for wrap in wraps {
            let (inside, held) = (wrap(&around), wrap("(owner:)"));
            pairs.push((
                parts_doc(vec![text("a"), inside.clone(), text("b")]),
                parts_doc(vec![
                    text(&format!("a{outside}")),
                    held.clone(),
                    text(&format!("{outside}b")),
                ]),
            ));
            pairs.push((
                parts_doc(vec![inside.clone()]),
                parts_doc(vec![text(&outside), held.clone(), text(&outside)]),
            ));
            pairs.push((
                parts_doc(vec![
                    text("a"),
                    hard_break(),
                    inside,
                    hard_break(),
                    text("b"),
                ]),
                parts_doc(vec![
                    text("a"),
                    hard_break(),
                    text(&outside),
                    held,
                    text(&outside),
                    hard_break(),
                    text("b"),
                ]),
            ));
        }
    }
    assert_each_reads_as(pairs);
}

#[test]
fn every_blank_at_the_edge_of_a_block_reads_back() {
    assert_each_reads_back(blanks().flat_map(|blank| {
        let parts = json!([text(&format!("{blank}a{blank}{blank}b{blank}"))]);
        let alone = json!([text(&format!("{blank}- a"))]);
        [
            doc(&json!([paragraph(&parts)])),
            doc(&json!([paragraph(&alone)])),
            doc(&json!([heading(1, &parts)])),
            doc(&json!([heading(4, &parts)])),
            doc(&json!([{ "type": "bulletList", "content": [item(&json!([paragraph(&parts)]))] }])),
            doc(&json!([{ "type": "blockquote", "content": [paragraph(&parts)] }])),
            doc(&json!([{ "type": "taskList", "content": [
                { "type": "taskItem", "attrs": { "state": "TODO" }, "content": parts }
            ] }])),
        ]
    }));
}
