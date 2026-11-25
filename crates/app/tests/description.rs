#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use gpui::{Role, TestAppContext};
use j4m_app::a11y::Node;
use j4m_app::strings;
use j4m_core::copy;
use jira_api::fake::{Call, FakeJira, descriptions, scenarios};
use serde_json::{Value, json};
use support::{
    EMAIL, Setup, TOKEN, Ui, assert_toast_clears_at_four_seconds, description_nodes, save_title,
    stored_issue,
};

mod support;

const KEY: &str = "CASE-3";
const OTHER: &str = "CASE-4";
const CASE_3_URL: &str = "https://acme-labs.atlassian.net/browse/CASE-3";
const RUNBOOK: &str = "https://example.com/runbook";
const LOCK: &str = "description-lock";
const LOCK_OPEN: &str = "description-lock-open";

fn case(name: &str) -> Value {
    descriptions::document(name).unwrap()
}

fn seeded(name: &str) -> FakeJira {
    let fake = FakeJira::mockup_world();
    scenarios::with_rich_description(&fake, KEY, case(name));
    fake
}

fn opened<'c>(cx: &'c mut TestAppContext, fake: &FakeJira) -> Ui<'c> {
    let mut ui = Ui::signed_in_with(cx, fake);
    ui.open_issue(KEY);
    ui
}

fn showing<'c>(cx: &'c mut TestAppContext, name: &str) -> Ui<'c> {
    opened(cx, &seeded(name))
}

fn drawn(ui: &mut Ui<'_>) -> Vec<(Role, String)> {
    description_nodes(ui)
        .into_iter()
        .map(|node| (node.role, node.label))
        .collect()
}

fn row(role: Role, label: &str) -> (Role, String) {
    (role, label.to_owned())
}

fn heading() -> (Role, String) {
    row(Role::Heading, strings::DESCRIPTION)
}

fn paragraph(label: &str) -> (Role, String) {
    row(Role::Paragraph, label)
}

fn edit_button() -> (Role, String) {
    row(Role::Button, &copy::edit_label(strings::DESCRIPTION))
}

fn open_button() -> (Role, String) {
    row(Role::Button, strings::OPEN_IN_BROWSER)
}

fn note_of(held: &str) -> String {
    format!("Holds {held}. Edit in the browser.")
}

fn lock(held: &str) -> [(Role, String); 3] {
    [heading(), row(Role::Note, &note_of(held)), open_button()]
}

fn placeholder(name: &str) -> [(Role, String); 2] {
    [row(Role::Group, &copy::not_shown(name)), open_button()]
}

fn ids(ui: &mut Ui<'_>, prefix: &str) -> Vec<Node> {
    description_nodes(ui)
        .into_iter()
        .filter(|node| node.id.starts_with(prefix))
        .collect()
}

fn block_placeholders(ui: &mut Ui<'_>) -> Vec<String> {
    ids(ui, "description-placeholder-")
        .into_iter()
        .filter(|node| node.role == Role::Group)
        .map(|node| node.label)
        .collect()
}

fn controls(ui: &mut Ui<'_>) -> Vec<String> {
    description_nodes(ui)
        .into_iter()
        .filter(|node| matches!(node.role, Role::Button | Role::Link))
        .map(|node| node.id)
        .collect()
}

fn link_labelled(ui: &mut Ui<'_>, label: &str) -> Node {
    ids(ui, "description-link-")
        .into_iter()
        .find(|node| node.label == label)
        .unwrap_or_else(|| panic!("expected a link labelled {label}"))
}

fn opened_with<'c>(cx: &'c mut TestAppContext, blocks: &Value) -> Ui<'c> {
    let fake = FakeJira::mockup_world();
    let document = json!({"type": "doc", "version": 1, "content": blocks});
    scenarios::with_rich_description(&fake, KEY, document);
    opened(cx, &fake)
}

fn assert_read_only_pane(ui: &mut Ui<'_>, name: &str) {
    support::none(ui.by_role("pane", Role::TextInput));
    support::none(ui.by_role("pane", Role::PasswordInput));
    let others: Vec<String> = ui
        .labels_of("pane", Role::Button)
        .into_iter()
        .filter(|label| label != strings::OPEN_IN_BROWSER)
        .filter(|label| *label != copy::add_label(strings::DESCRIPTION))
        .collect();
    assert_eq!(others.len(), 2, "{name}: {others:?}");
    assert_eq!(others[0], strings::CLOSE, "{name}");
    assert!(others[1].ends_with("empty fields"), "{name}: {others:?}");
}

fn requests(ui: &Ui<'_>) -> usize {
    ui.rig.jira.requests().len()
}

fn reach(ui: &mut Ui<'_>, id: &str) {
    for _ in 0..400 {
        ui.press("tab");
        if ui.focused_id().as_deref() == Some(id) {
            return;
        }
    }
    panic!("Tab never reached {id}");
}

fn assert_pane_unmoved(ui: &mut Ui<'_>) {
    assert_eq!(ui.pane_key().as_deref(), Some(KEY));
    assert_eq!(ui.selected_rows(), [KEY]);
    assert!(ui.has("description"));
}

#[gpui::test]
fn the_supported_case_is_drawn_in_document_order_with_its_structure(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "supported_only");
    let mut expected = vec![heading(), edit_button()];
    expected.extend((1..=6).map(|level| row(Role::Heading, &format!("Heading of level {level}"))));
    expected.extend([
        paragraph(
            "Plain words, strong, emphasis, code, struck and strong emphasis\n\
             @Ada Lovelace reads the runbook or writes the team",
        ),
        row(Role::Link, "the runbook"),
        row(Role::Link, "writes the team"),
        row(Role::List, strings::BULLET_LIST),
        row(Role::ListItem, "•"),
        paragraph("Fill the intake form"),
        row(Role::ListItem, "•"),
        paragraph("Wait"),
        row(Role::List, strings::BULLET_LIST),
        row(Role::ListItem, "•"),
        paragraph("Thirty minutes"),
        row(Role::List, strings::NUMBERED_LIST),
        row(Role::ListItem, "3."),
        paragraph("Open the case"),
        row(Role::ListItem, "4."),
        paragraph("Press Next"),
        row(Role::List, strings::TASK_LIST),
        row(Role::CheckBox, "Reproduced on staging"),
        row(Role::CheckBox, "Draft survives a timeout"),
        row(Role::Label, "rust"),
        row(
            Role::Code,
            "let draft = store.draft(case_id).await?;\nassert!(draft.is_some());",
        ),
        row(Role::Blockquote, strings::QUOTE),
        paragraph("Keep the current sort order."),
        row(Role::Splitter, strings::RULE),
        paragraph("After the rule."),
    ]);
    assert_eq!(drawn(&mut ui), expected);
    let headings: Vec<Option<usize>> = ids(&mut ui, "description-block-")
        .into_iter()
        .filter(|node| node.role == Role::Heading)
        .map(|node| node.level)
        .collect();
    assert_eq!(headings, (1..=6).map(Some).collect::<Vec<_>>());
    let ticks: Vec<Option<bool>> = ids(&mut ui, "description-block-")
        .into_iter()
        .filter(|node| node.role == Role::CheckBox)
        .map(|node| node.toggled)
        .collect();
    assert_eq!(ticks, [Some(true), Some(false)]);
    for node in description_nodes(&mut ui) {
        assert!(!node.label.contains("\"type\""), "{}", node.label);
        assert!(!node.label.contains("**"), "{}", node.label);
        if node.role == Role::CheckBox {
            assert!(node.handler.is_none(), "{} can be activated", node.label);
        }
    }
}

#[gpui::test]
fn an_https_link_opens_once_per_activation_and_leaves_the_pane(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "supported_only");
    let link = link_labelled(&mut ui, "the runbook");
    assert_eq!(link.target.as_deref(), Some(RUNBOOK));
    let before = requests(&ui);
    ui.pointer_click_id(&link.id);
    assert_eq!(ui.opened_urls(), [RUNBOOK]);
    reach(&mut ui, &link.id);
    ui.activate("enter");
    assert_eq!(ui.opened_urls(), [RUNBOOK; 2]);
    ui.activate("space");
    assert_eq!(ui.opened_urls(), [RUNBOOK; 3]);
    assert_eq!(requests(&ui), before);
    assert_pane_unmoved(&mut ui);
}

#[gpui::test]
fn a_link_takes_the_text_size_of_the_block_around_it(cx: &mut TestAppContext) {
    let plain = json!({"type": "text", "text": "runbook"});
    let linked = json!({"type": "text", "text": "runbook", "marks": [
        {"type": "link", "attrs": {"href": RUNBOOK}}
    ]});
    let mut blocks = Vec::new();
    for level in [1, 3, 6] {
        for text in [&plain, &linked] {
            blocks.push(json!({"type": "heading", "attrs": {"level": level}, "content": [text]}));
        }
    }
    for text in [&plain, &linked] {
        blocks.push(json!({"type": "paragraph", "content": [text]}));
    }
    let mut ui = opened_with(cx, &Value::Array(blocks));
    for (at, name) in ["level 1", "level 3", "level 6", "paragraph"]
        .into_iter()
        .enumerate()
    {
        let plain = ui.bounds(&format!("description-block-{}", at * 2));
        let linked = ui.bounds(&format!("description-block-{}", at * 2 + 1));
        assert_eq!(linked.size.height, plain.size.height, "{name}");
        let link = ui.bounds(&format!("description-link-{at}"));
        assert_eq!(link.size.height, plain.size.height, "{name}");
    }
}

#[gpui::test]
fn a_hard_break_starts_a_new_line(cx: &mut TestAppContext) {
    let word = |text: &str| json!({"type": "text", "text": text});
    let link = |text: &str| {
        json!({"type": "text", "text": text, "marks": [
            {"type": "link", "attrs": {"href": format!("{RUNBOOK}/{text}")}}
        ]})
    };
    let stop = json!({"type": "hardBreak"});
    let blocks = json!([
        {"type": "paragraph", "content": [word("one two")]},
        {"type": "paragraph", "content": [word("one"), stop, word("two")]},
        {"type": "paragraph", "content": [link("a"), stop, link("b")]},
        {"type": "paragraph", "content": [link("c"), word("one\n"), link("d")]},
    ]);
    let mut ui = opened_with(cx, &blocks);
    let single = ui.bounds("description-block-0").size.height;
    let broken = ui.bounds("description-block-1").size.height;
    assert_eq!(broken, single * 2.);
    for (first, second) in [(0, 1), (2, 3)] {
        let above = ui.bounds(&format!("description-link-{first}"));
        let below = ui.bounds(&format!("description-link-{second}"));
        assert!(below.top() >= above.bottom(), "{above:?} then {below:?}");
        assert_eq!(below.left(), above.left());
    }
}

#[gpui::test]
fn a_mailto_link_opens_nothing_and_says_nothing(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "supported_only");
    let link = link_labelled(&mut ui, "writes the team");
    assert!(link.handler.is_none());
    ui.pointer_click_id(&link.id);
    reach(&mut ui, &link.id);
    ui.activate("enter");
    ui.activate("space");
    assert_eq!(ui.rig.opener.attempts(), Vec::<String>::new());
    assert!(!ui.has("message-dismiss"));
    assert_pane_unmoved(&mut ui);
}

#[gpui::test]
fn only_web_addresses_of_the_link_case_open(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "links_and_mentions");
    let links = ids(&mut ui, "description-link-");
    let labels: Vec<&str> = links.iter().map(|node| node.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "upper case scheme",
            "plain web",
            "file transfer",
            "script",
            "path alone",
            "host alone",
            "empty address",
        ]
    );
    for node in &links {
        if node.handler.is_some() {
            ui.click(&node.id);
        } else {
            reach(&mut ui, &node.id);
            ui.activate("enter");
        }
    }
    assert_eq!(
        ui.rig.opener.attempts(),
        ["HTTPS://example.com/upper", "http://example.com/plain"]
    );
    assert!(drawn(&mut ui).contains(&paragraph("@Ada Lovelace and @")));
}

#[gpui::test]
fn runs_of_one_address_form_one_link_that_opens_once(cx: &mut TestAppContext) {
    let linked = |text: &str, href: &str, bold: bool| {
        let mut marks = vec![json!({"type": "link", "attrs": {"href": href}})];
        if bold {
            marks.push(json!({"type": "strong"}));
        }
        json!({"type": "text", "text": text, "marks": marks})
    };
    let fake = FakeJira::mockup_world();
    scenarios::with_rich_description(
        &fake,
        KEY,
        json!({"type": "doc", "version": 1, "content": [{"type": "paragraph", "content": [
            linked("the ", RUNBOOK, false),
            linked("runbook", RUNBOOK, true),
            {"type": "text", "text": " and "},
            linked("the runbook", RUNBOOK, false),
        ]}]}),
    );
    let mut ui = opened(cx, &fake);
    let links = ids(&mut ui, "description-link-");
    let labels: Vec<&str> = links.iter().map(|node| node.label.as_str()).collect();
    assert_eq!(labels, ["the runbook", "the runbook"]);
    ui.click(&links[0].id);
    assert_eq!(ui.opened_urls(), [RUNBOOK]);
}

#[gpui::test]
fn a_link_whose_browser_cannot_open_shows_the_toast_with_its_address(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "supported_only");
    ui.rig.opener.refuse(true);
    let link = link_labelled(&mut ui, "the runbook");
    ui.click(&link.id);
    ui.settle();
    assert_eq!(ui.label("message"), copy::browser_failed(RUNBOOK));
    assert_toast_clears_at_four_seconds(&mut ui);
}

#[gpui::test]
fn a_supported_description_has_edit_and_no_lock_or_placeholder(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "supported_only");
    assert!(ui.has("description-heading"));
    assert!(!ui.has(LOCK));
    assert!(!ui.has(LOCK_OPEN));
    support::none(ids(&mut ui, "description-placeholder-"));
    support::none(ids(&mut ui, "description-inline-"));
    assert_eq!(ui.ids_of("description", Role::Button), ["description-edit"]);
    support::none(ui.by_role("pane", Role::TextInput));
}

#[gpui::test]
fn a_missing_empty_or_contentless_description_reads_no_description(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::with_no_description(&fake, KEY);
    scenarios::with_rich_description(&fake, OTHER, case("empty_document"));
    scenarios::with_rich_description(&fake, "CASE-5", case("contentless_document"));
    let mut ui = Ui::signed_in_with(cx, &fake);
    for key in [KEY, OTHER, "CASE-5"] {
        ui.open_issue(key);
        assert_eq!(
            drawn(&mut ui),
            [
                heading(),
                row(Role::Button, &copy::add_label(strings::DESCRIPTION)),
                paragraph(copy::NO_DESCRIPTION)
            ],
            "{key}"
        );
        assert!(ui.has("description-empty"));
        assert_read_only_pane(&mut ui, key);
    }
}

#[gpui::test]
fn one_empty_paragraph_shows_as_a_paragraph(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "blank_paragraph");
    assert_eq!(drawn(&mut ui), [heading(), edit_button(), paragraph("")]);
    assert!(!ui.has("description-empty"));
}

#[gpui::test]
fn the_block_waits_for_a_successful_read(cx: &mut TestAppContext) {
    let fake = seeded("panel_table_image");
    let held = fake.hold_on(Call::ReadIssue, KEY);
    let mut ui = opened(cx, &fake);
    assert!(ui.has("issue-pane"));
    assert!(!ui.has("description"));
    assert!(!ui.has(LOCK));
    held.release();
    ui.settle();
    assert!(ui.has("description"));
    assert!(ui.has(LOCK));
}

#[gpui::test]
fn a_failed_read_shows_no_block_and_try_again_starts_clean(cx: &mut TestAppContext) {
    let fake = seeded("panel_table_image");
    fake.refuse_next(Call::ReadIssue, 404);
    let mut ui = opened(cx, &fake);
    assert!(ui.has("pane-retry"));
    assert!(!ui.has("description"));
    assert!(!ui.has(LOCK));
    let held = fake.hold_on(Call::ReadIssue, KEY);
    ui.click("pane-retry");
    assert!(!ui.has("description"));
    support::none(ui.within("description"));
    held.release();
    ui.settle();
    assert!(ui.has(LOCK));
}

#[gpui::test]
fn moving_on_or_closing_clears_the_block_at_once(cx: &mut TestAppContext) {
    let fake = seeded("panel_table_image");
    let mut ui = opened(cx, &fake);
    assert!(ui.has(LOCK));
    let held = fake.hold_on(Call::ReadIssue, OTHER);
    ui.open_issue(OTHER);
    support::none(ui.within("description"));
    held.release();
    ui.settle();
    ui.open_issue(KEY);
    assert!(ui.has(LOCK));
    ui.click("pane-close");
    support::none(ui.within("description"));
}

#[gpui::test]
fn a_late_read_never_shows_the_previous_description(cx: &mut TestAppContext) {
    let fake = seeded("panel_table_image");
    scenarios::with_rich_description(&fake, OTHER, case("supported_only"));
    let held = fake.hold_on(Call::ReadIssue, KEY);
    let mut ui = opened(cx, &fake);
    ui.open_issue(OTHER);
    assert!(drawn(&mut ui).contains(&paragraph("After the rule.")));
    held.release();
    ui.settle();
    assert_eq!(ui.pane_key().as_deref(), Some(OTHER));
    assert!(drawn(&mut ui).contains(&paragraph("After the rule.")));
    support::none(ids(&mut ui, "description-placeholder-"));
    assert!(!ui.has(LOCK));
}

#[gpui::test]
fn a_panel_a_table_and_an_image_show_in_order_between_the_paragraphs(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "panel_table_image");
    let mut expected = lock("a panel, a table and an image").to_vec();
    expected.push(paragraph("Before the panel."));
    expected.extend(placeholder("Panel"));
    expected.push(paragraph("Between the panel and the table."));
    expected.extend(placeholder("Table"));
    expected.push(paragraph("Between the table and the image."));
    expected.extend(placeholder("Image"));
    expected.push(paragraph("After the image."));
    assert_eq!(drawn(&mut ui), expected);
    for at in 0..3 {
        assert!(ui.has(&format!("description-placeholder-{at}")));
        assert!(ui.has(&format!("description-placeholder-{at}-open")));
    }
    assert_read_only_pane(&mut ui, "panel_table_image");
    ui.assert_unique_ids();
}

#[gpui::test]
fn two_images_get_their_own_placeholders(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "two_images");
    let mut expected = lock("an image").to_vec();
    expected.extend(placeholder("Image"));
    expected.extend(placeholder("Image"));
    assert_eq!(drawn(&mut ui), expected);
    ui.assert_unique_ids();
}

#[gpui::test]
fn nested_content_gets_one_placeholder_at_its_place(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "nested");
    let mut expected = lock("an image and a panel").to_vec();
    expected.push(row(Role::Blockquote, strings::QUOTE));
    expected.push(paragraph("Quoted before the screenshot."));
    expected.extend(placeholder("Image"));
    expected.push(paragraph("Quoted after the screenshot."));
    expected.extend(placeholder("Panel"));
    assert_eq!(drawn(&mut ui), expected);
}

#[gpui::test]
fn a_picture_in_the_deepest_list_item_shows_there(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "deeply_nested");
    let mut expected = lock("an image").to_vec();
    for level in ["one", "two", "three", "four"] {
        expected.push(row(Role::List, strings::BULLET_LIST));
        expected.push(row(Role::ListItem, "•"));
        expected.push(paragraph(&format!("Level {level}")));
    }
    expected.extend(placeholder("Image"));
    assert_eq!(drawn(&mut ui), expected);
}

#[gpui::test]
fn every_kind_reads_its_table_name_on_screen(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "every_named_kind");
    let blocks = [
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
    ];
    assert_eq!(
        block_placeholders(&mut ui),
        blocks.map(copy::not_shown).to_vec()
    );
    let inline: Vec<String> = ids(&mut ui, "description-inline-")
        .into_iter()
        .map(|node| node.label)
        .collect();
    let names = [
        "Image",
        "Link card",
        "Emoji",
        "Status",
        "Date",
        "Macro",
        "Unknown widget",
    ];
    assert_eq!(inline, names.map(copy::not_shown_label).to_vec());
}

#[gpui::test]
fn an_unlisted_type_reads_its_split_words_on_screen(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "other_kinds");
    assert_eq!(
        block_placeholders(&mut ui),
        ["Expand", "Layout", "Decision", "Some new node"]
            .map(copy::not_shown)
            .to_vec()
    );
}

#[gpui::test]
fn marked_text_shows_with_no_placeholder_and_locks_for_formatting(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "unsupported_marks");
    let mut expected = lock("formatting").to_vec();
    expected.push(paragraph("Plain words, red words and underlined words"));
    assert_eq!(drawn(&mut ui), expected);
}

#[gpui::test]
fn marks_on_blocks_and_mentions_keep_their_content(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "formatting_outside_the_subset");
    let mut expected = lock("formatting").to_vec();
    expected.extend([
        paragraph("Centred words"),
        row(Role::Heading, "Indented heading"),
        paragraph("Bold and subscript highlighted@Ada Lovelace sparkling"),
    ]);
    assert_eq!(drawn(&mut ui), expected);
    assert_eq!(ui.node("description-block-1").level, Some(3));
}

#[gpui::test]
fn inline_nodes_stay_in_their_sentence_without_a_browser_control(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "inline_nodes");
    let mut expected = lock("an emoji and a status").to_vec();
    expected.extend([
        paragraph("Shipped Emoji while the review is Status today."),
        row(Role::Label, &copy::not_shown_label("Emoji")),
        row(Role::Label, &copy::not_shown_label("Status")),
    ]);
    assert_eq!(drawn(&mut ui), expected);
    assert_eq!(ui.ids_of("description", Role::Button), [LOCK_OPEN]);
    assert!(ui.node("description-inline-0").handler.is_none());
}

#[gpui::test]
fn an_inline_placeholder_sits_between_its_neighbours(cx: &mut TestAppContext) {
    let link = |text: &str| {
        json!({"type": "text", "text": text, "marks": [
            {"type": "link", "attrs": {"href": format!("{RUNBOOK}/{text}")}}
        ]})
    };
    let blocks = json!([
        {"type": "paragraph", "content": [
            link("a"), {"type": "emoji"}, link("b")
        ]},
    ]);
    let mut ui = opened_with(cx, &blocks);
    let sentence = ui.bounds("description-block-0");
    let before = ui.bounds("description-link-0");
    let chip = ui.bounds("description-inline-0");
    let after = ui.bounds("description-link-1");
    assert_inside(chip, sentence, "description-inline-0");
    assert!(before.right() <= chip.left(), "{before:?} then {chip:?}");
    assert!(chip.right() <= after.left(), "{chip:?} then {after:?}");
    for neighbour in [before, after] {
        assert!(chip.top() < neighbour.bottom() && neighbour.top() < chip.bottom());
    }
}

#[gpui::test]
fn the_lock_note_starts_on_the_heading_line_at_every_pane_width(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "panel_table_image");
    for width in [1040., 1280., 1920.] {
        ui.resize(width, 720.);
        let heading = ui.bounds("description-heading");
        let note = ui.bounds(LOCK);
        let open = ui.bounds(LOCK_OPEN);
        let main = ui.bounds("pane-main");
        assert!(
            note.top() < heading.bottom() && note.left() >= heading.right(),
            "at {width}: heading {heading:?}, note {note:?}"
        );
        assert!(
            open.left() >= note.right() || open.top() >= note.bottom(),
            "at {width}: note {note:?}, control {open:?}"
        );
        for (name, bounds) in [(LOCK, note), (LOCK_OPEN, open)] {
            assert_inside(bounds, main, name);
        }
    }
}

#[gpui::test]
fn each_locked_case_shows_one_note_in_the_heading_line(cx: &mut TestAppContext) {
    let cases = [
        ("panel_table_image", "a panel, a table and an image"),
        ("two_images", "an image"),
        ("nested", "an image and a panel"),
        ("unsupported_marks", "formatting"),
        ("mixed", "a panel, formatting and an image"),
        ("inline_nodes", "an emoji and a status"),
        (
            "other_kinds",
            "a link card, an expand, a layout, a decision and a some new node",
        ),
    ];
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    for (name, held) in cases {
        scenarios::with_rich_description(&fake, KEY, case(name));
        ui.open_issue(OTHER);
        ui.open_issue(KEY);
        assert_eq!(drawn(&mut ui)[..3], lock(held), "{name}");
        let ids: Vec<String> = description_nodes(&mut ui)
            .into_iter()
            .map(|node| node.id)
            .collect();
        assert_eq!(ids[..3], ["description-heading", LOCK, LOCK_OPEN]);
        assert_eq!(ui.ids_of("description", Role::Note), [LOCK], "{name}");
    }
}

#[gpui::test]
fn placeholder_and_note_controls_open_the_issue_in_the_browser(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "panel_table_image");
    let before = requests(&ui);
    ui.pointer_click_id("description-placeholder-1-open");
    ui.pointer_click_id(LOCK_OPEN);
    for id in ["description-placeholder-1-open", LOCK_OPEN] {
        reach(&mut ui, id);
        ui.activate("enter");
        ui.activate("space");
    }
    assert_eq!(ui.opened_urls(), [CASE_3_URL; 6]);
    assert_eq!(requests(&ui), before);
    assert_pane_unmoved(&mut ui);
}

#[gpui::test]
fn a_site_stored_with_a_trailing_slash_gives_the_same_address(cx: &mut TestAppContext) {
    let fake = seeded("panel_table_image");
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.fill("https://acme-labs.atlassian.net/", EMAIL, TOKEN);
    ui.click("sign-in");
    ui.open_issue(KEY);
    ui.click("description-placeholder-0-open");
    ui.click(LOCK_OPEN);
    ui.click("pane-open-in-browser");
    assert_eq!(ui.opened_urls(), [CASE_3_URL; 3]);
}

#[gpui::test]
fn a_failed_launch_from_a_placeholder_shows_the_panes_toast(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "panel_table_image");
    ui.rig.opener.refuse(true);
    ui.click("description-placeholder-0-open");
    ui.settle();
    assert_eq!(ui.label("message"), copy::browser_failed(CASE_3_URL));
    assert_toast_clears_at_four_seconds(&mut ui);
    ui.click(LOCK_OPEN);
    ui.settle();
    assert_eq!(ui.label("message"), copy::browser_failed(CASE_3_URL));
    ui.click("message-dismiss");
    assert!(!ui.has("message-dismiss"));
    assert_pane_unmoved(&mut ui);
}

#[gpui::test]
fn the_manager_walks_from_the_list_to_jiras_page(cx: &mut TestAppContext) {
    let fake = seeded("panel_table_image");
    let mut ui = Ui::signed_in_with(cx, &fake);
    let rows = ui.rows();
    let at = rows.iter().position(|key| key == KEY).unwrap();
    for _ in 0..=at {
        ui.press("j");
    }
    assert_eq!(ui.selected_rows(), [KEY]);
    ui.rig.jira.clear_requests();
    ui.press("enter");
    assert_eq!(
        block_placeholders(&mut ui),
        ["Panel", "Table", "Image"].map(copy::not_shown).to_vec()
    );
    assert_eq!(ui.label(LOCK), note_of("a panel, a table and an image"));
    reach(&mut ui, "description-placeholder-1-open");
    ui.activate("enter");
    assert_eq!(ui.opened_urls(), [CASE_3_URL]);
    ui.press("escape");
    assert!(!ui.has("issue-pane"));
    assert_eq!(ui.selected_rows(), [KEY]);
    assert_eq!(ui.rig.requests_of(Call::ReadIssue).len(), 1);
    support::none(ui.rig.requests_of(Call::EditIssue));
    support::none(ui.rig.requests_of(Call::RunTransition));
}

#[gpui::test]
fn no_request_of_any_pane_action_carries_a_description(cx: &mut TestAppContext) {
    let fake = seeded("panel_table_image");
    scenarios::with_rich_description(&fake, OTHER, case("supported_only"));
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.advance(Duration::from_secs(3));
    ui.rig.jira.clear_requests();
    ui.open_issue(KEY);
    ui.click("description-placeholder-0-open");
    ui.click("description-placeholder-2-open");
    ui.click(LOCK_OPEN);
    ui.click("pane-open-in-browser");
    save_title(&mut ui, "A new title");
    assert!(ui.pick("In Progress"));
    ui.settle();
    ui.open_issue(OTHER);
    let link = link_labelled(&mut ui, "the runbook");
    ui.click(&link.id);
    ui.press("escape");
    ui.open_issue(KEY);
    ui.click("pane-close");
    ui.open_issue(KEY);
    assert_eq!(ui.rig.requests_of(Call::EditIssue).len(), 1);
    assert_eq!(ui.rig.requests_of(Call::RunTransition).len(), 1);
    assert_eq!(ui.rig.requests_of(Call::ReadIssue).len(), 4);
    for request in ui.rig.jira.requests() {
        assert!(!request.detail.contains("description"), "{request:?}");
        assert!(!request.target.contains("description"), "{request:?}");
    }
    assert_eq!(
        stored_issue(&fake, KEY)["fields"]["description"],
        case("panel_table_image")
    );
}

#[gpui::test]
fn reopening_reads_anew_and_jira_keeps_the_document(cx: &mut TestAppContext) {
    let fake = seeded("panel_table_image");
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.rig.jira.clear_requests();
    ui.open_issue(KEY);
    let first = drawn(&mut ui);
    ui.press("escape");
    ui.open_issue(KEY);
    assert_eq!(drawn(&mut ui), first);
    ui.click("pane-close");
    ui.open_issue(KEY);
    assert_eq!(drawn(&mut ui), first);
    assert_eq!(ui.rig.requests_of(Call::ReadIssue).len(), 3);
    support::none(ui.rig.requests_of(Call::EditIssue));
    assert_eq!(
        stored_issue(&fake, KEY)["fields"]["description"],
        case("panel_table_image")
    );
}

#[gpui::test]
fn viewing_reads_the_issue_once_per_open_and_writes_nothing(cx: &mut TestAppContext) {
    let fake = seeded("large");
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.rig.jira.clear_requests();
    ui.open_issue(KEY);
    let calls: Vec<Call> = ui
        .rig
        .jira
        .requests()
        .into_iter()
        .map(|request| request.call)
        .collect();
    assert_eq!(ui.rig.requests_of(Call::ReadIssue).len(), 1);
    assert!(
        calls
            .iter()
            .all(|call| matches!(call, Call::ReadIssue | Call::Transitions)),
        "{calls:?}"
    );
}

fn assert_named_and_reached(ui: &mut Ui<'_>) {
    ui.assert_unique_ids();
    for node in description_nodes(ui) {
        assert!(!node.label.is_empty(), "{} has no label", node.id);
    }
    let expected = controls(ui);
    support::some(expected.iter());
    reach(ui, "pane-close");
    let mut reached = Vec::new();
    for _ in 0..expected.len() + 2 {
        ui.press("tab");
        if let Some(id) = ui.focused_id()
            && id.starts_with("description-")
        {
            reached.push(id);
        }
    }
    assert_eq!(reached, expected);
}

#[gpui::test]
fn every_placeholder_note_and_control_is_named_and_reached_by_tab(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "every_named_kind");
    assert_eq!(ui.node(LOCK).role, Role::Note);
    assert_eq!(ui.label(LOCK_OPEN), strings::OPEN_IN_BROWSER);
    assert_ne!(LOCK_OPEN, "pane-open-in-browser");
    assert_named_and_reached(&mut ui);
}

#[gpui::test]
fn every_link_is_reached_by_tab_in_document_order(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "supported_only");
    assert_named_and_reached(&mut ui);
}

#[gpui::test]
fn the_row_keys_keep_working_with_a_description_control_focused(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "panel_table_image");
    let rows = ui.rows();
    let at = rows.iter().position(|key| key == KEY).unwrap();
    let above = rows[at - 1].clone();
    reach(&mut ui, "description-placeholder-0-open");
    let reads = ui.rig.requests_of(Call::ReadIssue).len();
    ui.activate("enter");
    assert_eq!(ui.rig.requests_of(Call::ReadIssue).len(), reads);
    assert_eq!(ui.pane_key().as_deref(), Some(KEY));
    ui.press("k");
    assert_eq!(ui.pane_key(), Some(above.clone()));
    ui.press("j");
    assert_eq!(ui.pane_key().as_deref(), Some(KEY));
    reach(&mut ui, LOCK_OPEN);
    ui.press("up");
    assert_eq!(ui.pane_key(), Some(above));
    ui.press("down");
    assert_eq!(ui.pane_key().as_deref(), Some(KEY));
    reach(&mut ui, LOCK_OPEN);
    ui.press("escape");
    assert!(!ui.has("issue-pane"));
}

fn assert_inside(inner: gpui::Bounds<gpui::Pixels>, outer: gpui::Bounds<gpui::Pixels>, id: &str) {
    assert!(
        inner.left() >= outer.left() && inner.right() <= outer.right(),
        "{id} leaves the pane sideways: {inner:?} in {outer:?}"
    );
}

fn assert_shown_in_main(ui: &mut Ui<'_>, id: &str) {
    let control = ui.bounds(id);
    let main = ui.bounds("pane-main");
    assert!(
        control.top() >= main.top() && control.bottom() <= main.bottom(),
        "{id} is cut off: {control:?} in {main:?}"
    );
}

#[gpui::test]
fn a_control_reached_by_tab_below_the_fold_scrolls_into_view(cx: &mut TestAppContext) {
    let mut ui = showing(cx, "large");
    ui.resize(1280., 600.);
    reach(&mut ui, "description-placeholder-99-open");
    assert_shown_in_main(&mut ui, "description-placeholder-99-open");
    ui.press("shift-tab");
    assert_shown_in_main(&mut ui, "description-placeholder-98-open");
    reach(&mut ui, LOCK_OPEN);
    assert_shown_in_main(&mut ui, LOCK_OPEN);
}

#[gpui::test]
fn long_content_stays_inside_the_narrowest_pane(cx: &mut TestAppContext) {
    let long = "x".repeat(160);
    let mut doc = case("every_named_kind");
    let content = doc["content"].as_array_mut().unwrap();
    content.insert(
        0,
        json!({"type": "codeBlock", "content": [{"type": "text", "text": long}]}),
    );
    content.insert(
        1,
        json!({"type": "paragraph", "content": [
            {"type": "text", "text": "see "},
            {"type": "text", "text": long, "marks": [
                {"type": "link", "attrs": {"href": RUNBOOK}}
            ]},
            {"type": "aVeryLongUnlistedNodeNameThatNeverEndsAndKeepsOnGoingAndGoing"},
        ]}),
    );
    content.insert(
        2,
        json!({"type": "aVeryLongUnlistedBlockNameThatKeepsOnGoingOn"}),
    );
    let fake = FakeJira::mockup_world();
    scenarios::with_rich_description(&fake, KEY, doc);
    let mut ui = opened(cx, &fake);
    ui.resize(1040., 720.);
    let pane = ui.bounds("issue-pane");
    let main = ui.bounds("pane-main");
    assert_inside(main, pane, "pane-main");
    let drawn: Vec<String> = description_nodes(&mut ui)
        .into_iter()
        .map(|node| node.id)
        .collect();
    for expected in [
        LOCK,
        LOCK_OPEN,
        "description-block-0",
        "description-link-0",
        "description-placeholder-0-open",
        "description-inline-0",
    ] {
        assert!(
            drawn.iter().any(|id| id == expected),
            "{expected} is not drawn"
        );
    }
    for id in drawn {
        let bounds = ui.bounds(&id);
        assert_inside(bounds, main, &id);
    }
}

#[gpui::test]
fn the_large_description_shows_within_a_second_and_answers_a_key(cx: &mut TestAppContext) {
    let (show_limit, key_limit) = if cfg!(debug_assertions) {
        (Duration::from_secs(4), Duration::from_millis(800))
    } else {
        (Duration::from_secs(1), Duration::from_millis(200))
    };
    let fake = seeded("large");
    let held = fake.hold_on(Call::ReadIssue, KEY);
    let mut ui = opened(cx, &fake);
    assert!(!ui.has("description"));
    let released = Instant::now();
    held.release();
    while !ui.has("description-placeholder-99") {
        ui.cx.run_until_parked();
        ui.redraw();
        assert!(
            released.elapsed() < show_limit,
            "the description never showed"
        );
    }
    let shown = released.elapsed();
    assert!(shown < show_limit, "shown after {shown:?}");
    ui.settle();
    assert_eq!(ids(&mut ui, "description-block-").len(), 400);
    assert_eq!(
        block_placeholders(&mut ui),
        vec![copy::not_shown("Panel"); 100]
    );
    let before = ui.focused_id();
    let pressed = Instant::now();
    ui.cx.simulate_keystrokes("tab");
    let answered = pressed.elapsed();
    assert_ne!(ui.focused_id(), before);
    assert!(answered < key_limit, "answered after {answered:?}");
}
