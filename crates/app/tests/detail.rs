#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use j4m_app::strings;
use j4m_core::copy;
use jira_api::fake::{Call, FakeJira, scenarios};
use serde_json::{Value, json};
use support::{Ui, http_error};

mod support;

fn rich_document() -> Value {
    json!({
        "type": "doc",
        "version": 1,
        "content": [
            {"type": "paragraph", "content": [{"type": "text", "text": "Plain words"}]},
            {"type": "table", "content": []}
        ]
    })
}

#[gpui::test]
fn detail_pane_opens_loads_and_closes(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::ReadIssue);
    let mut ui = Ui::signed_in_with(cx, &fake);
    let summary = ui.summary_of("CASE-3", "To Do");
    ui.open_issue("CASE-3");
    assert_eq!(ui.selected_rows(), ["CASE-3"]);
    assert_eq!(ui.label("pane-crumb"), "Case Platform › Task › CASE-3");
    assert_eq!(ui.label("pane-title-loading"), strings::LOADING_ISSUE);
    assert!(!ui.has("pane-title"));
    assert!(ui.has("pane-close"));
    assert!(ui.has("pane-open-in-browser"));
    assert!(!ui.has("status-options"));
    held.release();
    ui.settle();
    assert!(!ui.has("pane-title-loading"));
    assert_eq!(ui.label("pane-title"), summary);
    assert!(ui.has("description"));
    support::some(ui.option_names());
    ui.click("pane-close");
    assert!(!ui.has("issue-pane"));
    assert_eq!(ui.selected_rows(), ["CASE-3"]);
    ui.open_issue("CASE-4");
    assert!(ui.has("issue-pane"));
    assert_eq!(ui.label("pane-crumb"), "Case Platform › Story › CASE-4");
    ui.press("escape");
    assert!(!ui.has("issue-pane"));
    assert_eq!(ui.selected_rows(), ["CASE-4"]);
}

#[gpui::test]
fn detail_read_error_offers_retry(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::ReadIssue, 404);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-3");
    assert_eq!(
        ui.label("pane-error"),
        "404 The fake refused this call with 404."
    );
    assert_eq!(ui.label("pane-retry"), strings::TRY_AGAIN);
    assert!(!ui.has("status-options"));
    assert!(!ui.has("description"));
    ui.click("pane-retry");
    assert!(!ui.has("pane-error"));
    assert!(ui.has("description"));
    support::some(ui.option_names());
}

#[gpui::test]
fn detail_unsupported_content_shows_read_only(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::with_rich_description(&fake, "CASE-3", rich_document());
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-3");
    assert_eq!(ui.label("description-line-0"), "Plain words");
    assert_eq!(ui.label("description-line-1"), copy::UNSUPPORTED);
    support::none(ui.by_role("pane", Role::TextInput));
    support::none(ui.by_role("pane", Role::PasswordInput));
    let labels = ui.labels_of("pane", Role::Button);
    assert_eq!(
        labels,
        [
            strings::OPEN_IN_BROWSER,
            strings::CLOSE,
            copy::empty_field_count(7).as_str()
        ]
    );
    for request in ui.rig.jira.requests() {
        assert!(matches!(
            request.call,
            Call::Myself
                | Call::Projects
                | Call::CreatableTypes
                | Call::ProjectStatuses
                | Call::Search
                | Call::SearchEpics
                | Call::ReadIssue
                | Call::Transitions
        ));
    }
}

#[gpui::test]
fn detail_no_description_shows_read_only(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::with_no_description(&fake, "CASE-4");
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-4");
    assert_eq!(ui.label("description-empty"), copy::NO_DESCRIPTION);
    assert!(!ui.has("description-line-0"));
    support::none(ui.by_role("pane", Role::TextInput));
}

#[gpui::test]
fn detail_picker_lists_each_status_once(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::with_duplicate_transitions(&fake, "CASE-7");
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-7");
    assert_eq!(ui.option_names(), ["In Progress", "Done"]);
    assert!(ui.options().iter().all(|node| !node.disabled));
    assert!(ui.pick("In Progress"));
    let sent: Vec<String> = ui
        .rig
        .requests_of(Call::RunTransition)
        .into_iter()
        .map(|request| request.detail)
        .collect();
    assert_eq!(sent, ["21"]);
}

#[gpui::test]
fn detail_picker_shows_a_mark_while_loading(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::Transitions);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-3");
    assert_eq!(ui.label("status-loading"), strings::LOADING_STATUSES);
    support::none(ui.options());
    held.release();
    ui.settle();
    assert!(!ui.has("status-loading"));
    support::some(ui.options());
}

#[gpui::test]
fn detail_picker_error_offers_retry(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::Transitions, 500);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-3");
    assert_eq!(
        ui.label("status-error"),
        copy::load_failed("statuses", &http_error(500))
    );
    support::none(ui.options());
    let held = ui.rig.hold(Call::Transitions);
    ui.click("status-retry");
    assert!(ui.has("status-loading"));
    assert!(!ui.has("status-error"));
    held.release();
    ui.settle();
    assert!(!ui.has("status-error"));
    support::some(ui.options());
}

#[gpui::test]
fn detail_picker_says_when_no_status_is_left(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::with_no_transitions(&fake, "CASE-3");
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-3");
    assert_eq!(ui.label("status-empty"), copy::NO_OTHER_STATUS);
    support::none(ui.options());
}
