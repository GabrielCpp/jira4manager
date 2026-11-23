#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::TestAppContext;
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
