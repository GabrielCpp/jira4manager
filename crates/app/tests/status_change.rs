#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{Role, TestAppContext};
use j4m_app::strings;
use j4m_core::copy;
use jira_api::fake::{Call, FakeJira};
use support::{Ui, http_error};

mod support;

fn pending_pick(cx: &mut TestAppContext) -> (Ui<'_>, jira_api::fake::Held) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::RunTransition);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-3");
    assert!(ui.pick("In Progress"));
    ui.settle();
    (ui, held)
}

#[gpui::test]
fn status_change_saving_marks_row_and_pane(cx: &mut TestAppContext) {
    let (mut ui, held) = pending_pick(cx);
    assert!(ui.has("issue-CASE-3-saving"));
    assert!(ui.has("pane-saving"));
    assert_eq!(ui.label("pane-status"), "In Progress");
    assert!(ui.row_label("CASE-3").ends_with(" In Progress"));
    assert!(ui.options().iter().all(|node| node.disabled));
    assert!(!ui.pick("Done"));
    assert_eq!(ui.rig.requests_of(Call::RunTransition).len(), 1);
    held.release();
    ui.settle();
    assert!(!ui.has("issue-CASE-3-saving"));
    assert!(!ui.has("pane-saving"));
    assert_eq!(ui.label("pane-status"), "In Progress");
    assert_eq!(ui.rig.requests_of(Call::ReadStatus).len(), 1);
    assert!(ui.options().iter().all(|node| !node.disabled));
}

#[gpui::test]
fn status_change_saving_survives_pane_and_row_moves(cx: &mut TestAppContext) {
    let (mut ui, held) = pending_pick(cx);
    ui.click("pane-close");
    assert!(ui.has("issue-CASE-3-saving"));
    ui.open_issue("CASE-4");
    assert!(!ui.has("pane-saving"));
    support::some(ui.options());
    assert!(ui.options().iter().all(|node| !node.disabled));
    assert!(ui.has("issue-CASE-3-saving"));
    ui.open_issue("CASE-3");
    assert!(ui.has("pane-saving"));
    assert_eq!(ui.label("pane-status"), "In Progress");
    assert!(ui.options().iter().all(|node| node.disabled));
    held.release();
    ui.settle();
    assert!(!ui.has("issue-CASE-3-saving"));
}

#[gpui::test]
fn status_change_done_keeps_the_issue_on_screen(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.open_issue("CASE-3");
    assert!(ui.pick("Done"));
    ui.settle();
    assert_eq!(ui.label("pane-status"), "Done");
    assert!(ui.row_label("CASE-3").ends_with(" Done"));
    assert!(ui.rows().contains(&"CASE-3".to_string()));
    assert!(!ui.has("issue-CASE-3-saving"));
}

#[gpui::test]
fn status_change_refused_restores_the_status(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::RunTransition, 400);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-3");
    assert!(ui.pick("In Progress"));
    ui.settle();
    assert!(!ui.has("issue-CASE-3-saving"));
    assert!(!ui.has("pane-saving"));
    assert_eq!(ui.label("pane-status"), "To Do");
    assert!(ui.row_label("CASE-3").ends_with(" To Do"));
    let expected = copy::change_refused("CASE-3", &http_error(400));
    assert_eq!(ui.message().as_deref(), Some(expected.as_str()));
    assert_eq!(ui.rig.requests_of(Call::RunTransition).len(), 1);
    ui.advance(copy::FAILURE_TIME.saturating_sub(Duration::from_millis(1)));
    assert_eq!(ui.message().as_deref(), Some(expected.as_str()));
    ui.advance(Duration::from_millis(1));
    assert_eq!(ui.message(), None);
}

fn screened_ui(cx: &mut TestAppContext) -> Ui<'_> {
    let fake = FakeJira::mockup_world();
    fake.transition_screen("Done");
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-3");
    assert!(ui.pick("Done"));
    ui.settle();
    ui
}

#[gpui::test]
fn status_change_screen_stop_sends_nothing_and_shows_the_message_with_controls(
    cx: &mut TestAppContext,
) {
    let mut ui = screened_ui(cx);
    assert_eq!(ui.rig.requests_of(Call::RunTransition).len(), 0);
    assert!(!ui.has("issue-CASE-3-saving"));
    assert!(!ui.has("pane-saving"));
    assert_eq!(ui.label("pane-status"), "To Do");
    let expected = copy::screen_fields("CASE-3", "Done", &["Resolution"]);
    assert_eq!(ui.message().as_deref(), Some(expected.as_str()));
    let alert = ui.node("message");
    assert_eq!(alert.role, Role::Alert);
    let open = ui.node("message-open-in-browser");
    assert_eq!(
        (open.role, open.label.as_str()),
        (Role::Button, strings::OPEN_IN_BROWSER)
    );
    let dismiss = ui.node("message-dismiss");
    assert_eq!(
        (dismiss.role, dismiss.label.as_str()),
        (Role::Button, strings::DISMISS)
    );
    assert!(ui.pick("In Progress"));
    ui.settle();
    assert_eq!(ui.rig.requests_of(Call::RunTransition).len(), 1);
    assert_eq!(ui.label("pane-status"), "In Progress");
}

#[gpui::test]
fn status_change_screen_stop_open_in_browser_opens_the_issue(cx: &mut TestAppContext) {
    let mut ui = screened_ui(cx);
    ui.click("message-open-in-browser");
    assert_eq!(
        ui.opened_url().as_deref(),
        Some("https://acme-labs.atlassian.net/browse/CASE-3")
    );
}

#[gpui::test]
fn status_change_screen_stop_dismiss_clears_the_message_and_its_controls(cx: &mut TestAppContext) {
    let mut ui = screened_ui(cx);
    ui.click("message-dismiss");
    assert_eq!(ui.message(), None);
    assert!(!ui.has("message-dismiss"));
    assert!(!ui.has("message-open-in-browser"));
}

#[gpui::test]
fn status_change_screen_stop_message_clears_after_4_2_seconds(cx: &mut TestAppContext) {
    let mut ui = screened_ui(cx);
    ui.advance(copy::FAILURE_TIME.saturating_sub(Duration::from_millis(1)));
    assert!(ui.message().is_some());
    ui.advance(Duration::from_millis(1));
    assert_eq!(ui.message(), None);
}

#[gpui::test]
fn status_change_screen_stop_controls_work_from_the_keyboard(cx: &mut TestAppContext) {
    let mut ui = screened_ui(cx);
    ui.tab_to("message-open-in-browser");
    ui.activate("enter");
    assert_eq!(
        ui.opened_url().as_deref(),
        Some("https://acme-labs.atlassian.net/browse/CASE-3")
    );
    ui.tab_to("message-dismiss");
    ui.activate("space");
    assert_eq!(ui.message(), None);
}

#[gpui::test]
fn status_change_pane_open_in_browser_is_always_there(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.open_issue("CASE-3");
    let open = ui.node("pane-open-in-browser");
    assert_eq!(
        (open.role, open.label.as_str()),
        (Role::Button, strings::OPEN_IN_BROWSER)
    );
    ui.click("pane-open-in-browser");
    assert_eq!(
        ui.opened_url().as_deref(),
        Some("https://acme-labs.atlassian.net/browse/CASE-3")
    );
}

#[gpui::test]
fn status_change_the_offer_is_read_again_after_a_change(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.open_issue("CASE-3");
    assert_eq!(ui.rig.requests_of(Call::Transitions).len(), 1);
    assert!(ui.pick("In Progress"));
    ui.settle();
    assert_eq!(ui.rig.requests_of(Call::Transitions).len(), 2);
}
