#![allow(clippy::unwrap_used)]

use gpui::TestAppContext;
use j4m_core::copy;
use jira_api::JiraError;
use jira_api::fake::{Call, FakeJira};
use support::{Ui, http_error};

mod support;

fn reads(ui: &Ui<'_>) -> usize {
    ui.rig.requests_of(Call::ReadIssue).len()
}

fn buttons_operable(ui: &mut Ui<'_>) {
    for id in ["pane-close", "pane-open-in-browser", "pane-retry"] {
        assert!(!ui.node(id).disabled, "{id}");
    }
}

#[gpui::test]
fn a_status_with_no_message_names_the_code_alone(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.fail_next(Call::ReadIssue, http_error(500));
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-3");
    assert_eq!(
        ui.label("pane-error"),
        format!("500 {}", copy::ISSUE_NOT_LOADED)
    );
    buttons_operable(&mut ui);
}

#[gpui::test]
fn an_unreachable_jira_says_so_in_the_pane(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.fail_next(Call::ReadIssue, JiraError::Unreachable);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-3");
    assert_eq!(ui.label("pane-error"), copy::ISSUES_NOT_REACHED);
    buttons_operable(&mut ui);
}

#[gpui::test]
fn try_again_clears_the_message_shows_the_skeleton_and_ends_in_a_title_or_a_fresh_message(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    fake.fail_next(Call::ReadIssue, http_error(404));
    fake.fail_next(Call::ReadIssue, http_error(500));
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-3");
    assert!(ui.has("pane-error"));
    assert_eq!(reads(&ui), 1);

    ui.click("pane-retry");
    assert_eq!(reads(&ui), 2);
    assert_eq!(
        ui.label("pane-error"),
        format!("500 {}", copy::ISSUE_NOT_LOADED)
    );

    let held = ui.rig.hold(Call::ReadIssue);
    ui.click("pane-retry");
    assert!(!ui.has("pane-error"));
    assert!(ui.has("pane-title-loading"));
    assert_eq!(reads(&ui), 3);
    held.release();
    ui.settle();
    assert!(ui.has("pane-title"));
    assert!(!ui.has("pane-title-loading"));
    assert!(!ui.has("pane-error"));
}

#[gpui::test]
fn moving_or_closing_clears_the_message(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.fail_next(Call::ReadIssue, http_error(404));
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-3");
    assert!(ui.has("pane-error"));
    let held = ui.rig.hold(Call::ReadIssue);
    ui.press("k");
    assert!(!ui.has("pane-error"));
    assert!(ui.has("pane-title-loading"));
    held.release();
    ui.settle();
    assert!(ui.has("pane-title"));

    ui.rig.jira.fail_next(Call::ReadIssue, http_error(404));
    ui.press("j");
    assert!(ui.has("pane-error"));
    ui.click("pane-close");
    assert!(!ui.has("pane-error"));
    let held = ui.rig.hold(Call::ReadIssue);
    ui.press("enter");
    assert!(ui.has("pane-title-loading"));
    assert!(!ui.has("pane-error"));
    held.release();
    ui.settle();
    assert!(ui.has("pane-title"));
}
