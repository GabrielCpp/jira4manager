#![allow(clippy::unwrap_used)]

use std::time::Duration;

use adf::{from_markdown, to_markdown};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use gpui::TestAppContext;
use j4m_core::copy;
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;
use jira_api::{FieldError, JiraError};
use serde_json::{Value, json};
use support::content::{
    CANCEL, DESCRIPTION, EDIT, FIELD, OTHER, PREVIEW_TAB, STORY, WRITE, leave_the_story_and_return,
    opened, seeded,
};
use support::{
    EMAIL, TOKEN, Ui, assert_no_token, assert_toast_clears_at_four_seconds, description_case, none,
    save_title, stored_field, story,
};

mod support;

const MESSAGE: &str = "description-editor-message";
const SAVING: &str = "description-saving";
const REFUSED: &str = "Operation value must be an Atlassian Document";

fn worded(words: &str) -> FakeJira {
    let fake = FakeJira::mockup_world();
    scenario::with_rich_description(&fake, STORY, from_markdown(words).unwrap());
    fake
}

fn refusal() -> JiraError {
    JiraError::Status {
        code: 400,
        messages: Vec::new(),
        fields: vec![FieldError {
            id: DESCRIPTION.to_owned(),
            text: REFUSED.to_owned(),
        }],
    }
}

fn quoted() -> String {
    format!("{REFUSED} (HTTP 400)")
}

fn toast(name: &str) -> String {
    format!("{STORY} {name} not saved: {}", quoted())
}

fn assert_no_toast(ui: &mut Ui<'_>, before: Option<&str>) {
    assert!(!ui.has("message-dismiss"));
    assert_eq!(ui.message().as_deref(), before);
}

fn without_local_ids(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut map: serde_json::Map<String, Value> = map
                .iter()
                .filter(|(key, _)| key.as_str() != "localId")
                .map(|(key, value)| (key.clone(), without_local_ids(value)))
                .collect();
            if map.get("attrs").is_some_and(|attrs| *attrs == json!({})) {
                map.remove("attrs");
            }
            Value::Object(map)
        }
        Value::Array(items) => Value::Array(items.iter().map(without_local_ids).collect()),
        other => other.clone(),
    }
}

fn node_kinds(value: &Value, found: &mut Vec<String>) {
    if let Some(kind) = value["type"].as_str() {
        found.push(kind.to_owned());
    }
    for child in value["content"].as_array().into_iter().flatten() {
        node_kinds(child, found);
    }
}

#[gpui::test]
fn an_untouched_save_of_a_jira_document_sends_nothing(cx: &mut TestAppContext) {
    let fake = seeded("supported_only");
    let mut ui = opened(cx, &fake);
    let message = ui.message();
    ui.open_editor(DESCRIPTION);
    ui.click("description-editor-save");
    assert!(!ui.has(FIELD));
    assert!(ui.has(EDIT));
    assert_eq!(ui.writes(), 0);
    assert_no_toast(&mut ui, message.as_deref());
    assert_eq!(
        stored_field(&fake, STORY, DESCRIPTION),
        description_case("supported_only")
    );
}

#[gpui::test]
fn a_blank_text_clears_the_description_and_offers_add(cx: &mut TestAppContext) {
    let fake = seeded("supported_only");
    let mut ui = opened(cx, &fake);
    ui.save_content(DESCRIPTION, "  \n\n ");
    assert_eq!(ui.edit_bodies(), [json!({"fields": {"description": null}})]);
    assert_eq!(ui.label("description-empty"), copy::NO_DESCRIPTION);
    assert_eq!(ui.label(EDIT), copy::add_label(copy::DESCRIPTION));
    assert_eq!(stored_field(&fake, STORY, DESCRIPTION), Value::Null);

    ui.save_content(DESCRIPTION, "   ");
    assert_eq!(ui.edit_bodies().len(), 1);
    assert!(!ui.has(FIELD));
}

#[gpui::test]
fn the_mark_belongs_to_the_issue_and_field(cx: &mut TestAppContext) {
    let story = story(STORY, "blank_paragraph", "criteria");
    let prefix = story.prefix.clone();
    let mut ui = opened(cx, &story.fake);
    let held = story.fake.hold_on(Call::EditIssue, STORY);
    ui.save_content(DESCRIPTION, "Pending words");
    ui.open_issue(OTHER);
    assert!(!ui.has(SAVING));
    assert!(ui.has(EDIT));

    let read = story.fake.hold_on(Call::ReadIssue, STORY);
    ui.open_issue(STORY);
    assert!(ui.has(SAVING));
    assert_eq!(ui.label("description-block-0"), "Pending words");
    read.release();
    ui.settle();

    assert!(ui.has(SAVING));
    assert_eq!(ui.label("description-block-0"), "Pending words");
    assert!(ui.node(EDIT).disabled);
    ui.open_editor(&prefix);
    ui.type_text(" more");
    assert!(ui.editor_text().ends_with(" more"));

    held.release();
    ui.settle();
    assert!(!ui.has(SAVING));
    assert!(!ui.node(EDIT).disabled);
    assert!(ui.editor_text().ends_with(" more"));
}

#[gpui::test]
fn a_title_save_and_a_content_save_keep_their_own_marks(cx: &mut TestAppContext) {
    let fake = worded("Old words");
    let mut ui = opened(cx, &fake);
    let body = json!({"fields": {"description": from_markdown("New words").unwrap()}});
    let content = fake.hold_where(Call::EditIssue, &body.to_string());
    ui.save_content(DESCRIPTION, "New words");
    let body = json!({"fields": {"summary": "New title"}});
    let title = fake.hold_where(Call::EditIssue, &body.to_string());
    save_title(&mut ui, "New title");
    assert!(ui.has("pane-title-saving"));
    assert!(ui.has(SAVING));

    title.release();
    ui.settle();
    assert!(!ui.has("pane-title-saving"));
    assert!(ui.has(SAVING));

    content.release();
    ui.settle();
    assert!(!ui.has(SAVING));
    assert_eq!(ui.label("description-block-0"), "New words");
}

#[gpui::test]
fn the_window_keeps_answering_and_a_result_never_touches_another_issue(cx: &mut TestAppContext) {
    let fake = worded("Old words");
    let mut ui = opened(cx, &fake);
    fake.fail_next(Call::EditIssue, refusal());
    let held = fake.hold(Call::EditIssue);
    ui.save_content(DESCRIPTION, "New words");
    leave_the_story_and_return(&mut ui);
    ui.press("enter");
    ui.press("escape");
    assert!(!ui.has("issue-pane"));
    ui.open_issue(OTHER);
    let pane = ui.shown_within(DESCRIPTION);
    let row = ui.row_label(OTHER);

    held.release();
    ui.settle();

    assert_eq!(ui.shown_within(DESCRIPTION), pane);
    assert_eq!(ui.row_label(OTHER), row);
    assert!(!ui.has(FIELD));
    assert_eq!(ui.message(), Some(toast("Description")));
}

#[gpui::test]
fn markdown_outside_the_subset_is_saved_as_the_typed_text(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenario::with_no_description(&fake, STORY);
    let mut ui = opened(cx, &fake);
    ui.save_content(
        DESCRIPTION,
        "|a|b|\n|-|-|\n|1|2|\n\n![alt](http://example.com/y.png)\n\n<div>raw</div>\n\n[unused]: http://example.com\n\n####### x",
    );
    let stored = stored_field(&fake, STORY, DESCRIPTION);
    let mut kinds = Vec::new();
    node_kinds(&stored, &mut kinds);
    none(
        kinds
            .iter()
            .filter(|kind| !["doc", "paragraph", "text", "hardBreak"].contains(&kind.as_str())),
    );
    let text = stored.to_string();
    for typed in [
        "|a|b|",
        "![alt](http://example.com/y.png)",
        "<div>raw</div>",
        "[unused]: http://example.com",
        "####### x",
    ] {
        assert!(text.contains(typed), "{typed} in {text}");
    }
    assert_eq!(ui.label(EDIT), copy::edit_label(copy::DESCRIPTION));
    assert!(!ui.node(EDIT).disabled);
}

#[gpui::test]
fn a_new_description_of_every_construct_shows_as_itself(cx: &mut TestAppContext) {
    let anew = description_case("written_anew");
    let fake = FakeJira::mockup_world();
    scenario::with_no_description(&fake, STORY);
    scenario::with_rich_description(&fake, OTHER, anew.clone());
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue(OTHER);
    let expected = ui.shown_within(DESCRIPTION);
    ui.open_issue(STORY);
    ui.open_editor(DESCRIPTION);
    ui.type_markdown(&to_markdown(Some(&anew)).unwrap());
    ui.pointer_click_id(PREVIEW_TAB);
    assert_eq!(ui.shown_within("description-preview"), expected);

    ui.press("ctrl-enter");

    assert_eq!(ui.shown_within(DESCRIPTION), expected);
    assert_eq!(
        without_local_ids(&stored_field(&fake, STORY, DESCRIPTION)),
        without_local_ids(&anew)
    );
    ui.open_issue(OTHER);
    ui.open_issue(STORY);
    assert_eq!(ui.shown_within(DESCRIPTION), expected);
}

#[gpui::test]
fn a_refusal_restores_the_content_quotes_jira_and_reopens_the_editor(cx: &mut TestAppContext) {
    let fake = worded("Old words");
    let mut ui = opened(cx, &fake);
    let row = ui.row_label(STORY);
    fake.fail_next(Call::EditIssue, refusal());
    let held = fake.hold(Call::EditIssue);
    ui.save_content(DESCRIPTION, "New words");
    assert_eq!(ui.label("description-block-0"), "New words");

    held.release();
    ui.settle();

    assert_eq!(ui.message(), Some(toast("Description")));
    assert_eq!(ui.row_label(STORY), row);
    assert!(ui.node(WRITE).selected);
    assert_eq!(ui.editor_text(), "New words");
    assert_eq!(ui.label(MESSAGE), quoted());
    assert!(ui.editor_focused());

    ui.type_text("!");
    assert!(!ui.has(MESSAGE));
    ui.click(CANCEL);
    assert_eq!(ui.label("description-block-0"), "Old words");
}

#[gpui::test]
fn saving_the_refused_text_again_sends_it_again(cx: &mut TestAppContext) {
    let fake = worded("Old words");
    let mut ui = opened(cx, &fake);
    fake.fail_next(Call::EditIssue, refusal());
    ui.save_content(DESCRIPTION, "New words");
    assert!(ui.has(MESSAGE));

    ui.press("ctrl-enter");

    assert!(!ui.has(MESSAGE));
    assert!(!ui.has(FIELD));
    let bodies = ui.edit_bodies();
    assert_eq!(bodies.len(), 2);
    assert_eq!(bodies[0], bodies[1]);
}

fn refuse_after<'c>(
    cx: &'c mut TestAppContext,
    fake: &FakeJira,
    meanwhile: impl FnOnce(&mut Ui<'c>),
) -> Ui<'c> {
    let mut ui = opened(cx, fake);
    fake.fail_next(Call::EditIssue, refusal());
    let held = fake.hold(Call::EditIssue);
    ui.save_content(DESCRIPTION, "New words");
    meanwhile(&mut ui);
    held.release();
    ui.settle();
    assert_eq!(ui.message(), Some(toast("Description")));
    ui
}

#[gpui::test]
fn a_refusal_leaves_another_editor_and_its_text(cx: &mut TestAppContext) {
    let story = story(STORY, "blank_paragraph", "criteria");
    let prefix = story.prefix.clone();
    let mut ui = refuse_after(cx, &story.fake, |ui| {
        ui.open_editor(&prefix);
        ui.type_markdown("Other words");
    });
    assert!(!ui.has(FIELD));
    assert!(ui.has(&format!("{prefix}-editor-field")));
    assert_eq!(ui.editor_text(), "Other words");
    assert!(ui.editor_focused());
}

#[gpui::test]
fn a_refusal_leaves_the_open_title_field_and_its_text(cx: &mut TestAppContext) {
    let fake = worded("Old words");
    let mut ui = refuse_after(cx, &fake, |ui| {
        ui.click("pane-title");
        support::retype_title(ui, "Half a title");
    });
    assert!(!ui.has(FIELD));
    assert_eq!(ui.title_value(), "Half a title");
    assert!(ui.title_focused());
    assert_eq!(ui.label("description-block-0"), "Old words");
}

#[gpui::test]
fn a_refusal_opens_nothing_after_the_manager_left_the_issue(cx: &mut TestAppContext) {
    let fake = worded("Old words");
    let mut ui = refuse_after(cx, &fake, |ui| ui.open_issue(OTHER));
    assert!(!ui.has(FIELD));
    ui.open_issue(STORY);
    assert!(!ui.has(FIELD));
    assert_eq!(ui.label("description-block-0"), "Old words");
}

#[gpui::test]
fn a_refusal_opens_nothing_on_a_reopened_pane(cx: &mut TestAppContext) {
    let fake = worded("Old words");
    let mut ui = refuse_after(cx, &fake, |ui| {
        ui.click("pane-close");
        ui.open_issue(STORY);
    });
    assert!(!ui.has(FIELD));
    assert_eq!(ui.label("description-block-0"), "Old words");
}

#[gpui::test]
fn a_reopened_editor_leaves_focus_on_a_button_that_holds_it(cx: &mut TestAppContext) {
    let fake = worded("Old words");
    let mut ui = refuse_after(cx, &fake, |ui| ui.focus_node("pane-close"));
    assert!(ui.has(FIELD));
    assert_eq!(ui.focused_id().as_deref(), Some("pane-close"));
}

#[gpui::test]
fn a_reopened_editor_leaves_focus_on_the_type_button(cx: &mut TestAppContext) {
    let fake = worded("Old words");
    let mut ui = refuse_after(cx, &fake, |ui| ui.focus_node("issues-type"));
    assert!(ui.has(FIELD));
    assert!(!ui.editor_focused());
    assert_eq!(ui.focused_id().as_deref(), Some("issues-type"));
    assert_eq!(ui.editor_text(), "New words");
}

#[gpui::test]
fn the_failure_toast_clears_at_four_seconds_and_a_second_waits_for_it(cx: &mut TestAppContext) {
    let story = story(STORY, "blank_paragraph", "criteria");
    let prefix = story.prefix.clone();
    let mut ui = opened(cx, &story.fake);
    story.fake.fail_next(Call::EditIssue, refusal());
    ui.save_content(DESCRIPTION, "New words");
    assert_toast_clears_at_four_seconds(&mut ui, "issue-pane");
    ui.click(CANCEL);

    story.fake.fail_next(Call::EditIssue, refusal());
    ui.save_content(DESCRIPTION, "New words");
    ui.click(CANCEL);
    story.fake.refuse_next(Call::EditIssue, 503);
    ui.save_content(&prefix, "- New criterion");

    let first = ui.message().unwrap();
    assert!(
        first.starts_with(&format!("{STORY} Description not saved: ")),
        "{first}"
    );
    ui.advance(Duration::from_secs(4));
    let second = ui.message().unwrap();
    assert!(
        second.starts_with(&format!("{STORY} Acceptance criteria not saved: ")),
        "{second}"
    );
    assert!(second.ends_with("(HTTP 503)"), "{second}");
    ui.assert_unique_ids();
    ui.click("message-dismiss");
    assert!(!ui.has("message-dismiss"));
}

#[gpui::test]
fn only_a_refused_or_failed_save_shows_a_toast(cx: &mut TestAppContext) {
    let fake = worded("Old words");
    let mut ui = opened(cx, &fake);
    let message = ui.message();
    ui.save_content(DESCRIPTION, "New words");
    assert_no_toast(&mut ui, message.as_deref());
    ui.open_editor(DESCRIPTION);
    ui.click(CANCEL);
    assert_no_toast(&mut ui, message.as_deref());
    ui.open_editor(DESCRIPTION);
    ui.press("ctrl-enter");
    assert_no_toast(&mut ui, message.as_deref());
    fake.refuse_next(Call::ReadContent, 503);
    ui.save_content(DESCRIPTION, "Newer words");
    assert!(ui.has("description-reread"));
    assert_no_toast(&mut ui, message.as_deref());
}

#[gpui::test]
fn the_description_journey_survives_a_relaunch(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenario::with_no_description(&fake, STORY);
    let mut ui = opened(cx, &fake);
    ui.open_editor(DESCRIPTION);
    ui.type_markdown("## Goal\n\n- one\n- two\n\n**bold**");
    ui.click(PREVIEW_TAB);
    ui.press("ctrl-enter");
    assert!(!ui.has(SAVING));
    assert!(!ui.has(FIELD));
    let shown = ui.shown_within(DESCRIPTION);
    assert!(shown.iter().any(|(_, label)| label == "Goal"), "{shown:?}");
    assert!(shown.iter().any(|(_, label)| label == "bold"), "{shown:?}");

    let mut ui = ui.relaunch().open(cx);
    ui.open_issue(STORY);

    assert_eq!(ui.shown_within(DESCRIPTION), shown);
}

#[gpui::test]
fn no_request_carries_locked_content(cx: &mut TestAppContext) {
    let story = story(STORY, "panel_table_image", "with_a_panel");
    let mut ui = opened(cx, &story.fake);
    let opens: Vec<String> = ui
        .nodes()
        .into_iter()
        .map(|node| node.id)
        .filter(|id| id.ends_with("-open") || id.ends_with("-lock-open"))
        .collect();
    assert!(opens.len() > 2, "{opens:?}");
    for id in opens {
        ui.click(&id);
    }
    for key in ["enter", "space", "e", "ctrl-enter"] {
        ui.press(key);
    }
    save_title(&mut ui, "New title");
    ui.press("j");

    none(ui.edit_bodies().into_iter().filter(|body| {
        body["fields"].get(DESCRIPTION).is_some() || body["fields"].get(&story.criteria).is_some()
    }));
    assert_eq!(ui.edit_bodies().len(), 1);
    assert_eq!(
        stored_field(&story.fake, STORY, DESCRIPTION),
        description_case("panel_table_image")
    );
    assert_eq!(
        stored_field(&story.fake, STORY, &story.criteria),
        description_case("with_a_panel")
    );
}

#[gpui::test]
fn the_token_shows_in_no_refused_failed_or_revoked_save(cx: &mut TestAppContext) {
    let fake = worded("Old words");
    let basic = STANDARD.encode(format!("{EMAIL}:{TOKEN}"));
    let mut ui = opened(cx, &fake);
    let assert_hidden = |ui: &mut Ui<'_>| {
        assert_no_token(ui);
        none(
            ui.nodes()
                .into_iter()
                .filter(|node| node.label.contains(&basic)),
        );
    };
    fake.fail_next(Call::EditIssue, refusal());
    ui.save_content(DESCRIPTION, "One");
    assert_hidden(&mut ui);
    ui.click(CANCEL);
    fake.fail_next(Call::EditIssue, JiraError::Unreachable);
    ui.save_content(DESCRIPTION, "Two");
    assert_hidden(&mut ui);
    ui.click(CANCEL);
    fake.revoke();
    ui.save_content(DESCRIPTION, "Three");
    assert!(ui.has("sign-in-form"));
    assert!(!ui.has("message-dismiss"));
    assert_hidden(&mut ui);
}
