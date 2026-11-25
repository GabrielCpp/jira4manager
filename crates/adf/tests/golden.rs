#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use adf::{Block, Description, DescriptionView, Held, Inline, Style, is_web_address, to_view};
use serde_json::{Value, json};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/adf")
}

fn read_file(path: &PathBuf) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn read(name: &str) -> Value {
    read_file(&dir().join(name))
}

fn case(name: &str) -> Value {
    read_file(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../jira-api/fixtures/jira/descriptions")
            .join(format!("{name}.json")),
    )
}

fn shown(view: DescriptionView) -> Description {
    match view {
        DescriptionView::Shown(description) => description,
        DescriptionView::Empty => panic!("expected a shown description"),
    }
}

fn described(name: &str) -> Description {
    shown(to_view(Some(&case(name))))
}

fn of(doc: &Value) -> Description {
    shown(to_view(Some(doc)))
}

fn doc(content: &Value) -> Value {
    json!({ "type": "doc", "version": 1, "content": content })
}

fn encode(view: &DescriptionView) -> Value {
    match view {
        DescriptionView::Empty => json!("Empty"),
        DescriptionView::Shown(description) => {
            let mut out = json!({ "Blocks": encode_blocks(&description.blocks) });
            if !description.held.is_empty() {
                out["Held"] = description.held.iter().map(encode_held).collect();
            }
            out
        }
    }
}

fn encode_held(value: &Held) -> Value {
    match value {
        Held::Kind(name) => json!(name),
        Held::Formatting => json!({ "Formatting": true }),
    }
}

fn encode_blocks(blocks: &[Block]) -> Value {
    blocks.iter().map(encode_block).collect()
}

fn encode_items(items: &[Vec<Block>]) -> Value {
    items.iter().map(|item| encode_blocks(item)).collect()
}

fn encode_inlines(inlines: &[Inline]) -> Value {
    inlines.iter().map(encode_inline).collect()
}

fn encode_inline(value: &Inline) -> Value {
    match value {
        Inline::Text { text, marks } if marks.is_plain() => json!({ "Text": text }),
        Inline::Text { text, marks } => json!({ "Text": text, "marks": {
            "strong": marks.has(Style::Strong), "em": marks.has(Style::Em),
            "code": marks.has(Style::Code), "strike": marks.has(Style::Strike),
            "link": marks.link.as_ref().map(|link| json!({ "href": link.href, "web": link.web })),
        } }),
        Inline::HardBreak => json!("HardBreak"),
        Inline::Mention(text) => json!({ "Mention": text }),
        Inline::Placeholder(name) => json!({ "Placeholder": name }),
    }
}

fn encode_block(value: &Block) -> Value {
    match value {
        Block::Paragraph(inlines) => json!({ "Paragraph": encode_inlines(inlines) }),
        Block::Heading { level, inlines } => {
            json!({ "Heading": { "level": level, "inlines": encode_inlines(inlines) } })
        }
        Block::BulletList(items) => json!({ "BulletList": encode_items(items) }),
        Block::OrderedList { start, items } => {
            json!({ "OrderedList": { "start": start, "items": encode_items(items) } })
        }
        Block::TaskList(tasks) => json!({ "TaskList": encode_blocks(tasks) }),
        Block::Task { done, inlines } => {
            json!({ "Task": { "done": done, "inlines": encode_inlines(inlines) } })
        }
        Block::CodeBlock { language, text } => {
            json!({ "CodeBlock": { "language": language, "text": text } })
        }
        Block::Quote(blocks) => json!({ "Quote": encode_blocks(blocks) }),
        Block::Rule => json!("Rule"),
        Block::Placeholder(name) => json!({ "Placeholder": name }),
    }
}

fn golden(node: &str) {
    let doc = read(&format!("{node}.json"));
    let expected = read(&format!("{node}.view.json"));
    assert_eq!(encode(&to_view(Some(&doc))), expected, "{node}");
}

fn walk(blocks: &[Block], block_names: &mut Vec<String>, inline_names: &mut Vec<String>) {
    for block in blocks {
        match block {
            Block::Placeholder(name) => block_names.push(name.clone()),
            Block::Paragraph(inlines)
            | Block::Heading { inlines, .. }
            | Block::Task { inlines, .. } => {
                inline_names.extend(inlines.iter().filter_map(|inline| match inline {
                    Inline::Placeholder(name) => Some(name.clone()),
                    Inline::Text { .. } | Inline::HardBreak | Inline::Mention(_) => None,
                }));
            }
            Block::BulletList(items) | Block::OrderedList { items, .. } => {
                for item in items {
                    walk(item, block_names, inline_names);
                }
            }
            Block::TaskList(children) | Block::Quote(children) => {
                walk(children, block_names, inline_names);
            }
            Block::CodeBlock { .. } | Block::Rule => {}
        }
    }
}

fn placeholders(description: &Description) -> (Vec<String>, Vec<String>) {
    let (mut blocks, mut inlines) = (Vec::new(), Vec::new());
    walk(&description.blocks, &mut blocks, &mut inlines);
    (blocks, inlines)
}

fn kinds(names: &[&str]) -> Vec<Held> {
    names
        .iter()
        .map(|name| match *name {
            "formatting" => Held::Formatting,
            kind => Held::Kind(kind.to_owned()),
        })
        .collect()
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
fn marks_and_a_link_href_are_kept_on_their_text() {
    golden("marks-and-link");
}

#[test]
fn an_emoji_keeps_its_name_in_place() {
    golden("emoji");
}

#[test]
fn quotes_and_rules_show_and_other_blocks_become_named_placeholders() {
    golden("unsupported-blocks");
}

#[test]
fn a_mention_shows_its_name_beside_text() {
    golden("unsupported-inline");
}

#[test]
fn an_empty_doc_is_empty() {
    golden("empty");
}

#[test]
fn null_absent_and_contentless_descriptions_are_empty() {
    assert_eq!(to_view(None), DescriptionView::Empty);
    assert_eq!(to_view(Some(&Value::Null)), DescriptionView::Empty);
    for name in ["empty_document", "contentless_document"] {
        assert_eq!(to_view(Some(&case(name))), DescriptionView::Empty, "{name}");
    }
}

#[test]
fn one_empty_paragraph_is_content() {
    assert_eq!(
        described("blank_paragraph"),
        Description {
            blocks: vec![Block::Paragraph(Vec::new())],
            held: Vec::new(),
        }
    );
}

#[test]
fn the_supported_case_reads_into_its_structure_and_holds_nothing() {
    let view = to_view(Some(&case("supported_only")));
    let plain = |text: &str| json!({ "Text": text });
    let para = |inlines: Value| json!({ "Paragraph": inlines });
    let words = |text: &str| para(json!([plain(text)]));
    let styled = |text: &str, strong: bool, em: bool, code: bool, strike: bool| {
        json!({ "Text": text, "marks": {
            "strong": strong, "em": em, "code": code, "strike": strike, "link": null,
        } })
    };
    let linked = |text: &str, href: &str, web: bool| {
        json!({ "Text": text, "marks": {
            "strong": false, "em": false, "code": false, "strike": false,
            "link": { "href": href, "web": web },
        } })
    };
    let mut blocks: Vec<Value> = (1..=6)
        .map(|level| {
            json!({ "Heading": {
                "level": level,
                "inlines": [plain(&format!("Heading of level {level}"))],
            } })
        })
        .collect();
    blocks.extend([
        para(json!([
            plain("Plain words, "),
            styled("strong", true, false, false, false),
            plain(", "),
            styled("emphasis", false, true, false, false),
            plain(", "),
            styled("code", false, false, true, false),
            plain(", "),
            styled("struck", false, false, false, true),
            plain(" and "),
            styled("strong emphasis", true, true, false, false),
            "HardBreak",
            { "Mention": "@Ada Lovelace" },
            plain(" reads "),
            linked("the runbook", "https://example.com/runbook", true),
            plain(" or "),
            linked("writes the team", "mailto:team@example.com", false),
        ])),
        json!({ "BulletList": [
            [words("Fill the intake form")],
            [words("Wait"), { "BulletList": [[words("Thirty minutes")]] }],
        ] }),
        json!({ "OrderedList": { "start": 3, "items": [
            [words("Open the case")],
            [words("Press Next")],
        ] } }),
        json!({ "TaskList": [
            { "Task": { "done": true, "inlines": [plain("Reproduced on staging")] } },
            { "Task": { "done": false, "inlines": [plain("Draft survives a timeout")] } },
        ] }),
        json!({ "CodeBlock": {
            "language": "rust",
            "text": "let draft = store.draft(case_id).await?;\nassert!(draft.is_some());",
        } }),
        json!({ "Quote": [words("Keep the current sort order.")] }),
        json!("Rule"),
        words("After the rule."),
    ]);
    assert_eq!(encode(&view), json!({ "Blocks": blocks }));
}

#[test]
fn a_panel_a_table_and_an_image_hold_their_places_in_order() {
    let view = described("panel_table_image");
    let words = |text: &str| Block::Paragraph(vec![Inline::plain(text)]);
    let hidden = |name: &str| Block::Placeholder(name.to_owned());
    assert_eq!(
        view.blocks,
        [
            words("Before the panel."),
            hidden("Panel"),
            words("Between the panel and the table."),
            hidden("Table"),
            words("Between the table and the image."),
            hidden("Image"),
            words("After the image."),
        ]
    );
    assert_eq!(view.held, kinds(&["Panel", "Table", "Image"]));
}

#[test]
fn a_kind_found_twice_holds_two_places_and_one_name() {
    let view = described("two_images");
    assert_eq!(placeholders(&view).0, ["Image", "Image"]);
    assert_eq!(view.held, kinds(&["Image"]));
}

#[test]
fn nested_nodes_give_one_placeholder_for_the_outermost() {
    let view = described("nested");
    assert_eq!(
        view.blocks,
        [
            Block::Quote(vec![
                Block::Paragraph(vec![Inline::plain("Quoted before the screenshot.")]),
                Block::Placeholder("Image".to_owned()),
                Block::Paragraph(vec![Inline::plain("Quoted after the screenshot.")]),
            ]),
            Block::Placeholder("Panel".to_owned()),
        ]
    );
    assert_eq!(view.held, kinds(&["Image", "Panel"]));
}

#[test]
fn a_picture_four_lists_deep_keeps_its_place() {
    let view = described("deeply_nested");
    assert_eq!(placeholders(&view).0, ["Image"]);
    let mut list = &view.blocks[0];
    for level in ["one", "two", "three", "four"] {
        let Block::BulletList(items) = list else {
            panic!("expected a list at level {level}: {list:?}");
        };
        assert_eq!(
            items[0][0],
            Block::Paragraph(vec![Inline::plain(format!("Level {level}"))])
        );
        list = &items[0][1];
    }
    assert_eq!(list, &Block::Placeholder("Image".to_owned()));
}

#[test]
fn every_named_kind_reads_its_name_by_position() {
    let view = described("every_named_kind");
    let (blocks, inlines) = placeholders(&view);
    assert_eq!(
        blocks,
        [
            "Panel",
            "Table",
            "Image",
            "Image",
            "Image",
            "Link card",
            "Link card",
            "Expand",
            "Expand",
            "Layout",
            "Layout",
            "Decision",
            "Decision",
            "Macro",
            "Macro",
        ]
    );
    assert_eq!(
        inlines,
        [
            "Image",
            "Link card",
            "Emoji",
            "Status",
            "Date",
            "Macro",
            "Unknown widget",
        ]
    );
    assert_eq!(
        view.held,
        kinds(&[
            "Panel",
            "Table",
            "Image",
            "Link card",
            "Emoji",
            "Status",
            "Date",
            "Macro",
            "Unknown widget",
            "Expand",
            "Layout",
            "Decision",
        ])
    );
}

#[test]
fn other_kinds_read_their_names_in_order() {
    let view = described("other_kinds");
    let (blocks, inlines) = placeholders(&view);
    assert_eq!(inlines, ["Link card"]);
    assert_eq!(blocks, ["Expand", "Layout", "Decision", "Some new node"]);
    assert_eq!(
        view.held,
        kinds(&["Link card", "Expand", "Layout", "Decision", "Some new node"])
    );
}

#[test]
fn inline_nodes_stay_inside_their_sentence() {
    let view = described("inline_nodes");
    assert_eq!(
        view.blocks,
        [Block::Paragraph(vec![
            Inline::plain("Shipped "),
            Inline::Placeholder("Emoji".to_owned()),
            Inline::plain(" while the review is "),
            Inline::Placeholder("Status".to_owned()),
            Inline::plain(" today."),
        ])]
    );
    assert_eq!(view.held, kinds(&["Emoji", "Status"]));
}

#[test]
fn a_mark_outside_the_subset_keeps_its_text_and_holds_formatting_once() {
    let view = described("unsupported_marks");
    assert_eq!(
        view.blocks,
        [Block::Paragraph(vec![
            Inline::plain("Plain words, "),
            Inline::plain("red words"),
            Inline::plain(" and "),
            Inline::plain("underlined words"),
        ])]
    );
    assert_eq!(view.held, kinds(&["formatting"]));
}

#[test]
fn formatting_is_listed_where_it_first_appears() {
    assert_eq!(
        described("mixed").held,
        kinds(&["Panel", "formatting", "Image"])
    );
    let after = doc(&json!([
        { "type": "paragraph", "content": [
            { "type": "text", "text": "under", "marks": [{ "type": "underline" }] },
        ] },
        { "type": "panel", "content": [] },
        { "type": "paragraph", "content": [
            { "type": "text", "text": "again", "marks": [{ "type": "underline" }] },
        ] },
    ]));
    assert_eq!(of(&after).held, kinds(&["formatting", "Panel"]));
}

#[test]
fn marks_on_blocks_and_mentions_hold_formatting_and_keep_the_supported_effect() {
    let view = described("formatting_outside_the_subset");
    assert_eq!(placeholders(&view), (Vec::new(), Vec::new()));
    assert_eq!(view.held, kinds(&["formatting"]));
    let Block::Paragraph(inlines) = &view.blocks[2] else {
        panic!("expected a paragraph: {:?}", view.blocks);
    };
    let Inline::Text { text, marks } = &inlines[0] else {
        panic!("expected text: {inlines:?}");
    };
    assert_eq!(text, "Bold and subscript");
    assert!(marks.has(Style::Strong));
    assert_eq!(inlines[2], Inline::Mention("@Ada Lovelace".to_owned()));
}

#[test]
fn a_mark_on_any_supported_node_other_than_text_is_formatting() {
    let nodes = [
        json!({ "type": "paragraph", "marks": [{ "type": "alignment" }] }),
        json!({ "type": "heading", "marks": [{ "type": "indentation" }] }),
        json!({ "type": "rule", "marks": [{ "type": "breakout" }] }),
        json!({ "type": "bulletList", "marks": [{ "type": "breakout" }], "content": [] }),
        json!({ "type": "bulletList", "content": [
            { "type": "listItem", "marks": [{ "type": "breakout" }], "content": [] },
        ] }),
        json!({ "type": "taskList", "content": [
            { "type": "taskItem", "marks": [{ "type": "breakout" }] },
        ] }),
        json!({ "type": "paragraph", "content": [
            { "type": "hardBreak", "marks": [{ "type": "strong" }] },
        ] }),
        json!({ "type": "paragraph", "content": [
            { "type": "mention", "marks": [{ "type": "strong" }] },
        ] }),
        json!({ "type": "codeBlock", "content": [
            { "type": "text", "text": "x", "marks": [{ "type": "textColor" }] },
        ] }),
        json!({ "type": "paragraph", "content": [
            { "type": "text", "text": "x", "marks": [{}] },
        ] }),
    ];
    for node in nodes {
        assert_eq!(
            of(&doc(&json!([node]))).held,
            kinds(&["formatting"]),
            "{node}"
        );
    }
}

#[test]
fn a_mark_on_or_inside_an_unsupported_node_is_not_counted() {
    let view = of(&doc(&json!([
        { "type": "panel", "marks": [{ "type": "breakout" }], "content": [
            { "type": "paragraph", "content": [
                { "type": "text", "text": "x", "marks": [{ "type": "underline" }] },
            ] },
        ] },
    ])));
    assert_eq!(view.held, kinds(&["Panel"]));
}

#[test]
fn a_supported_node_in_the_wrong_position_is_held_where_it_sits() {
    let cases = [
        (json!([{ "type": "text", "text": "loose" }]), "Text"),
        (json!([{ "type": "mention" }]), "Mention"),
        (json!([{ "type": "hardBreak" }]), "Hard break"),
        (json!([{ "type": "listItem" }]), "List item"),
        (json!([{ "type": "taskItem" }]), "Task item"),
    ];
    for (content, name) in cases {
        let view = of(&doc(&content));
        assert_eq!(
            view.blocks,
            [Block::Placeholder(name.to_owned())],
            "{content}"
        );
        assert_eq!(view.held, kinds(&[name]), "{content}");
    }
    let view = of(&doc(&json!([
        { "type": "paragraph", "content": [{ "type": "bulletList" }] },
    ])));
    assert_eq!(
        view.blocks,
        [Block::Paragraph(vec![Inline::Placeholder(
            "Bullet list".to_owned()
        )])]
    );
}

#[test]
fn a_node_without_a_type_is_held_as_content() {
    let view = of(&doc(&json!([{ "content": [] }, { "type": 7 }])));
    assert_eq!(
        view.blocks,
        [
            Block::Placeholder("Content".to_owned()),
            Block::Placeholder("Content".to_owned()),
        ]
    );
}

#[test]
fn a_node_a_code_block_cannot_hold_keeps_a_place_after_it() {
    let view = of(&doc(&json!([
        { "type": "codeBlock", "content": [
            { "type": "text", "text": "a" },
            { "type": "emoji" },
            { "type": "text", "text": "b" },
        ] },
    ])));
    assert_eq!(
        view.blocks,
        [
            Block::CodeBlock {
                language: None,
                text: "ab".to_owned()
            },
            Block::Placeholder("Emoji".to_owned()),
        ]
    );
    assert_eq!(view.held, kinds(&["Emoji"]));
}

#[test]
fn a_list_child_that_is_not_an_item_becomes_an_item_of_its_own() {
    let view = of(&doc(&json!([
        { "type": "bulletList", "content": [{ "type": "panel" }] },
    ])));
    assert_eq!(
        view.blocks,
        [Block::BulletList(vec![vec![Block::Placeholder(
            "Panel".to_owned()
        )]])]
    );
}

#[test]
fn headings_and_ordered_lists_default_and_clamp_their_numbers() {
    let view = of(&doc(&json!([
        { "type": "heading" },
        { "type": "heading", "attrs": { "level": 9 } },
        { "type": "heading", "attrs": { "level": 0 } },
        { "type": "orderedList" },
    ])));
    assert_eq!(
        view.blocks,
        [
            Block::Heading {
                level: 1,
                inlines: Vec::new()
            },
            Block::Heading {
                level: 6,
                inlines: Vec::new()
            },
            Block::Heading {
                level: 1,
                inlines: Vec::new()
            },
            Block::OrderedList {
                start: 1,
                items: Vec::new()
            },
        ]
    );
}

#[test]
fn a_nested_task_list_stays_a_task_list() {
    let view = of(&doc(&json!([
        { "type": "taskList", "content": [
            { "type": "taskItem", "attrs": { "state": "TODO" } },
            { "type": "taskList", "content": [
                { "type": "taskItem", "attrs": { "state": "DONE" } },
            ] },
        ] },
    ])));
    assert_eq!(
        view.blocks,
        [Block::TaskList(vec![
            Block::Task {
                done: false,
                inlines: Vec::new()
            },
            Block::TaskList(vec![Block::Task {
                done: true,
                inlines: Vec::new()
            }]),
        ])]
    );
}

#[test]
fn a_mention_reads_one_at_sign_before_its_stored_text() {
    let mention = |attrs: Value| {
        let view = of(&doc(&json!([
            { "type": "paragraph", "content": [{ "type": "mention", "attrs": attrs }] },
        ])));
        assert_eq!(view.held, Vec::new());
        view.blocks
    };
    let shows = |text: &str| vec![Block::Paragraph(vec![Inline::Mention(text.to_owned())])];
    assert_eq!(
        mention(json!({ "text": "@Ada Lovelace" })),
        shows("@Ada Lovelace")
    );
    assert_eq!(
        mention(json!({ "text": "Ada Lovelace" })),
        shows("@Ada Lovelace")
    );
    assert_eq!(mention(json!({ "text": "" })), shows("@"));
    assert_eq!(mention(json!({ "id": "abc" })), shows("@"));
    let view = described("links_and_mentions");
    let Block::Paragraph(inlines) = &view.blocks[1] else {
        panic!("expected a paragraph");
    };
    assert_eq!(
        inlines.as_slice(),
        [
            Inline::Mention("@Ada Lovelace".to_owned()),
            Inline::plain(" and "),
            Inline::Mention("@".to_owned()),
        ]
    );
    assert_eq!(view.held, Vec::new());
}

#[test]
fn only_an_http_or_https_address_is_a_web_address() {
    for web in [
        "https://example.com/runbook",
        "HTTPS://example.com/upper",
        "http://example.com/plain",
        "HtTp://x",
    ] {
        assert!(is_web_address(web), "{web}");
    }
    for other in [
        "mailto:team@example.com",
        "ftp://example.com/file",
        "javascript:alert(1)",
        "javascript://example.com/%0Aalert(1)",
        "/browse/CASE-1",
        "example.com/runbook",
        "https:example.com",
        "https://",
        " https://example.com",
        "xhttps://example.com",
        "file:///etc/passwd",
        "",
    ] {
        assert!(!is_web_address(other), "{other:?}");
    }
}

#[test]
fn each_link_of_the_case_says_whether_it_is_a_web_address() {
    let view = described("links_and_mentions");
    let Block::Paragraph(inlines) = &view.blocks[0] else {
        panic!("expected a paragraph");
    };
    let found: Vec<(String, String, bool)> = inlines
        .iter()
        .map(|inline| {
            let Inline::Text { text, marks } = inline else {
                panic!("expected text: {inline:?}");
            };
            let link = marks.link.clone().unwrap();
            (text.clone(), link.href, link.web)
        })
        .collect();
    let row = |text: &str, href: &str, web: bool| (text.to_owned(), href.to_owned(), web);
    assert_eq!(
        found,
        [
            row("upper case scheme", "HTTPS://example.com/upper", true),
            row("plain web", "http://example.com/plain", true),
            row("file transfer", "ftp://example.com/file", false),
            row("script", "javascript:alert(1)", false),
            row("path alone", "/browse/CASE-1", false),
            row("host alone", "example.com/runbook", false),
            row("empty address", "", false),
        ]
    );
}

#[test]
fn a_link_mark_without_an_address_still_styles_as_a_link() {
    let view = of(&doc(&json!([
        { "type": "paragraph", "content": [
            { "type": "text", "text": "x", "marks": [{ "type": "link" }] },
        ] },
    ])));
    let Block::Paragraph(inlines) = &view.blocks[0] else {
        panic!("expected a paragraph");
    };
    let Inline::Text { marks, .. } = &inlines[0] else {
        panic!("expected text");
    };
    let link = marks.link.clone().unwrap();
    assert_eq!((link.href.as_str(), link.web), ("", false));
}

#[test]
fn the_large_case_reads_four_hundred_paragraphs_and_a_hundred_panels() {
    let view = described("large");
    assert_eq!(view.blocks.len(), 500);
    assert_eq!(placeholders(&view).0, vec!["Panel"; 100]);
    assert_eq!(view.held, kinds(&["Panel"]));
}
