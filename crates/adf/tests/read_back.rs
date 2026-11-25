#![allow(clippy::unwrap_used)]

mod support;

use adf::{from_markdown, from_markdown_over, to_markdown};
use serde_json::{Value, json};
use support::{doc, hard_break, heading, item, marked, paragraph, parts_doc, text, without_ids};

fn sent(over: &Value, typed: &str) -> Value {
    from_markdown_over(typed, Some(over)).unwrap()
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
