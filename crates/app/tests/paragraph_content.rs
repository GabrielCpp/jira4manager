#![allow(clippy::unwrap_used)]

use adf::from_markdown;
use gpui::{Role, TestAppContext};
use j4m_core::copy;
use jira_api::local_jira::Call;
use jira_api::scenario;
use serde_json::{Value, json};
use support::content::{REQUIRED_PREFIX, STORY, open_with_a_required_paragraph, opened};
use support::{Story, description_case, stored_field, story};

mod support;

const NAME: &str = "Acceptance criteria";
const LINE: &str = "empty-fields";

fn with_criteria() -> Story {
    story(STORY, "blank_paragraph", "criteria")
}

fn without_criteria() -> Story {
    let story = with_criteria();
    scenario::with_rich_field(&story.fake, STORY, &story.criteria, &Value::Null);
    story
}

#[gpui::test]
fn an_empty_required_field_asks_for_text_until_typing(cx: &mut TestAppContext) {
    let mut ui = open_with_a_required_paragraph(cx);
    let prefix = REQUIRED_PREFIX;
    let message = format!("{prefix}-editor-message");
    let write = format!("{prefix}-editor-write");
    let preview = format!("{prefix}-editor-preview-tab");
    let required = "customfield_99999 is required.";
    let notice = ui.message();
    ui.open_editor(prefix);

    ui.click(&format!("{prefix}-editor-save"));
    assert_eq!(ui.node(&message).role, Role::Alert);
    assert_eq!(ui.label(&message), required);

    ui.click(&preview);
    ui.press("ctrl-enter");
    assert!(ui.node(&preview).selected);
    assert_eq!(ui.label(&message), required);

    ui.click(&write);
    ui.press("ctrl-enter");
    assert_eq!(ui.label(&message), required);
    ui.type_text("x");
    assert!(!ui.has(&message));
    assert_eq!(ui.editor_text(), "x");
    assert_eq!(ui.writes(), 0);
    assert_eq!(ui.message(), notice);
}

#[gpui::test]
fn a_cleared_paragraph_keeps_its_place_until_the_save_ends(cx: &mut TestAppContext) {
    let story = with_criteria();
    let prefix = story.prefix.clone();
    let mut ui = opened(cx, &story.fake);
    let before = ui.label(LINE);
    let count = (1..40)
        .find(|count| before == copy::empty_field_count(*count))
        .unwrap();
    let held = story.fake.hold(Call::EditIssue);

    ui.save_content(&prefix, "  ");

    assert_eq!(
        ui.edit_bodies(),
        [json!({"fields": {story.criteria.as_str(): null}})]
    );
    assert_eq!(ui.label(&format!("{prefix}-empty")), copy::EMPTY_PARAGRAPH);
    assert!(ui.has(&format!("{prefix}-saving")));
    held.release();
    ui.settle();
    assert!(!ui.has(&format!("{prefix}-heading")));
    assert_eq!(ui.label(LINE), copy::empty_field_count(count + 1));
    assert_eq!(
        stored_field(&story.fake, STORY, &story.criteria),
        Value::Null
    );
}

#[gpui::test]
fn a_cleared_paragraph_stays_with_add_while_the_line_is_revealed(cx: &mut TestAppContext) {
    let story = with_criteria();
    let prefix = story.prefix.clone();
    let mut ui = opened(cx, &story.fake);
    ui.click(LINE);

    ui.save_content(&prefix, "");

    assert_eq!(ui.label(&format!("{prefix}-heading")), NAME);
    assert_eq!(ui.label(&format!("{prefix}-empty")), copy::EMPTY_PARAGRAPH);
    assert_eq!(ui.label(&format!("{prefix}-edit")), copy::add_label(NAME));
    assert_eq!(ui.label(LINE), copy::HIDE_EMPTY_FIELDS);
}

#[gpui::test]
fn a_first_fill_leaves_the_count_at_once_and_a_refusal_restores_it(cx: &mut TestAppContext) {
    let story = without_criteria();
    let prefix = story.prefix.clone();
    let mut ui = opened(cx, &story.fake);
    let collapsed = ui.label(LINE);
    ui.click(LINE);
    story.fake.refuse_next(Call::EditIssue, 400);
    let held = story.fake.hold(Call::EditIssue);

    ui.save_content(&prefix, "- First criterion");

    assert!(ui.has(&format!("{prefix}-saving")));
    assert!(ui.has(&format!("{prefix}-block-0")));
    held.release();
    ui.settle();
    assert!(ui.has(&format!("{prefix}-editor-field")));
    assert_eq!(ui.editor_text(), "- First criterion");
    assert!(ui.has(&format!("{prefix}-heading")));
    assert!(!ui.has(&format!("{prefix}-block-0")));
    assert_eq!(ui.label(LINE), copy::HIDE_EMPTY_FIELDS);
    ui.click(&format!("{prefix}-editor-cancel"));
    ui.click(LINE);
    assert_eq!(ui.label(LINE), collapsed);
    assert!(!ui.has(&format!("{prefix}-heading")));
}

#[gpui::test]
fn the_paragraph_journey_changes_one_field_and_survives_a_relaunch(cx: &mut TestAppContext) {
    let story = story(STORY, "supported_only", "criteria");
    let prefix = story.prefix.clone();
    let mut ui = opened(cx, &story.fake);
    let description = ui.shown_within("description");
    ui.open_editor(&prefix);
    let changed = ui
        .editor_text()
        .replace("Reviewers see cases by age", "Reviewers see cases by owner");
    ui.type_markdown(&changed);
    ui.press("ctrl-enter");

    let mut ui = ui.relaunch().open(cx);
    ui.open_issue(STORY);

    let shown = ui.shown_within(&prefix);
    assert!(
        shown
            .iter()
            .any(|(_, label)| label == "Reviewers see cases by owner"),
        "{shown:?}"
    );
    assert_eq!(ui.shown_within("description"), description);
    assert_eq!(
        stored_field(&story.fake, STORY, "description"),
        description_case("supported_only")
    );
    assert_eq!(
        ui.edit_bodies(),
        [json!({"fields": {
            story.criteria.as_str(): stored_field(&story.fake, STORY, &story.criteria)
        }})]
    );
}

#[gpui::test]
fn a_first_fill_is_sent_as_a_document(cx: &mut TestAppContext) {
    let story = without_criteria();
    let prefix = story.prefix.clone();
    let mut ui = opened(cx, &story.fake);
    ui.click(LINE);
    ui.save_content(&prefix, "- First criterion");
    assert_eq!(
        stored_field(&story.fake, STORY, &story.criteria),
        from_markdown("- First criterion").unwrap()
    );
    assert_eq!(ui.label(&format!("{prefix}-edit")), copy::edit_label(NAME));
}
