#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::snapshot::{MessageKind, MessageView, PickerView, Screen};
use j4m_core::test_support::{CoreHarness, TEST_SITE};
use j4m_core::{CoreEvent, Intent, copy};
use jira_api::fake::{Call, FakeJira, ScreenKind};
use support::{
    option_names, pane_view, pick_status, picker, picker_disabled, ready_with, requests_of,
    row_view, select, signed_in,
};

const IN_PROGRESS: &str = "20001";
const IN_REVIEW: &str = "20002";
const DONE: &str = "20003";

fn with_screen(kind: ScreenKind) -> CoreHarness {
    let jira = FakeJira::mockup_world();
    jira.screen("Done", kind);
    ready_with(jira)
}

fn row_status(harness: &CoreHarness, key: &str) -> (String, bool) {
    let row = row_view(harness, key);
    (row.status, row.saving)
}

fn message(harness: &CoreHarness) -> Option<MessageView> {
    harness.snapshot().message
}

fn screen_message(key: &str, status: &str, names: &[&str]) -> MessageView {
    MessageView {
        text: copy::screen_fields(key, status, names),
        kind: MessageKind::Failure,
        browse: Some(key.to_string()),
        browse_label: copy::OPEN_IN_BROWSER.to_string(),
        dismiss: true,
        open: None,
    }
}

fn assert_untouched_to_do(harness: &CoreHarness, key: &str) {
    assert_eq!(row_status(harness, key), ("To Do".to_string(), false));
    let pane = pane_view(harness);
    assert_eq!(pane.status, "To Do");
    assert!(!pane.saving);
}

#[test]
fn a_required_field_with_no_default_stops_the_pick_before_any_request() {
    let harness = with_screen(ScreenKind::Required);
    select(&harness, "CASE-3");
    harness.settle();
    pick_status(&harness, "CASE-3", DONE);
    assert_eq!(requests_of(&harness, Call::RunTransition).len(), 0);
    assert_eq!(requests_of(&harness, Call::ReadStatus).len(), 0);
    assert_untouched_to_do(&harness, "CASE-3");
    assert_eq!(
        message(&harness),
        Some(screen_message("CASE-3", "Done", &["Resolution"]))
    );
    assert!(!picker_disabled(&harness));
    assert!(option_names(&harness).contains(&"Done".to_string()));
}

#[test]
fn another_status_works_after_a_stop() {
    let harness = with_screen(ScreenKind::Required);
    select(&harness, "CASE-3");
    harness.settle();
    pick_status(&harness, "CASE-3", DONE);
    pick_status(&harness, "CASE-3", IN_PROGRESS);
    harness.settle();
    assert_eq!(requests_of(&harness, Call::RunTransition).len(), 1);
    assert_eq!(row_status(&harness, "CASE-3").0, "In Progress");
    assert_eq!(pane_view(&harness).status, "In Progress");
}

#[test]
fn an_optional_or_defaulted_screen_sends_the_transition_and_shows_no_message() {
    for kind in [ScreenKind::Optional, ScreenKind::Defaulted] {
        let harness = with_screen(kind);
        select(&harness, "CASE-3");
        harness.settle();
        pick_status(&harness, "CASE-3", DONE);
        harness.settle();
        assert_eq!(requests_of(&harness, Call::RunTransition).len(), 1);
        assert_eq!(row_status(&harness, "CASE-3").0, "Done");
        assert_eq!(message(&harness), None);
    }
}

#[test]
fn a_status_with_no_screen_sends_the_transition_and_shows_no_message() {
    let harness = signed_in();
    harness.advance(Duration::from_secs(3));
    select(&harness, "CASE-3");
    harness.settle();
    pick_status(&harness, "CASE-3", IN_PROGRESS);
    harness.settle();
    assert_eq!(requests_of(&harness, Call::RunTransition).len(), 1);
    assert_eq!(message(&harness), None);
}

#[test]
fn a_field_error_names_the_field_by_the_offer_and_never_resends() {
    let jira = FakeJira::mockup_world();
    jira.screen("Done", ScreenKind::Optional);
    let harness = ready_with(jira);
    select(&harness, "CASE-3");
    harness.settle();
    harness.jira.screen("Done", ScreenKind::Required);
    pick_status(&harness, "CASE-3", DONE);
    harness.settle();
    assert_untouched_to_do(&harness, "CASE-3");
    assert_eq!(
        message(&harness),
        Some(screen_message("CASE-3", "Done", &["Resolution"]))
    );
    harness.advance(Duration::from_secs(60));
    assert_eq!(requests_of(&harness, Call::RunTransition).len(), 1);
}

#[test]
fn a_field_error_for_a_field_the_offer_lacks_is_named_by_its_key() {
    let harness = signed_in();
    harness.advance(Duration::from_secs(3));
    select(&harness, "CASE-3");
    harness.settle();
    harness.jira.screen("Done", ScreenKind::Required);
    pick_status(&harness, "CASE-3", DONE);
    harness.settle();
    assert_untouched_to_do(&harness, "CASE-3");
    assert_eq!(
        message(&harness),
        Some(screen_message("CASE-3", "Done", &["resolution"]))
    );
}

#[test]
fn a_refusal_with_no_field_error_keeps_the_generic_message() {
    let harness = signed_in();
    harness.advance(Duration::from_secs(3));
    select(&harness, "CASE-3");
    harness.settle();
    harness
        .jira
        .refuse_next_on(Call::RunTransition, "CASE-3", 400);
    pick_status(&harness, "CASE-3", IN_PROGRESS);
    let shown = message(&harness).unwrap();
    assert_eq!(shown.browse, None);
    assert!(shown.text.contains("400"));
}

#[test]
fn the_offer_is_read_again_after_every_ended_change() {
    let harness = signed_in();
    harness.advance(Duration::from_secs(3));
    select(&harness, "CASE-3");
    harness.settle();
    assert_eq!(requests_of(&harness, Call::Transitions).len(), 1);
    pick_status(&harness, "CASE-3", IN_PROGRESS);
    harness.settle();
    assert_eq!(requests_of(&harness, Call::Transitions).len(), 2);

    harness
        .jira
        .refuse_next_on(Call::RunTransition, "CASE-3", 400);
    pick_status(&harness, "CASE-3", IN_REVIEW);
    harness.settle();
    assert_eq!(requests_of(&harness, Call::Transitions).len(), 3);

    harness.jira.refuse_next_on(Call::ReadStatus, "CASE-3", 500);
    pick_status(&harness, "CASE-3", IN_REVIEW);
    harness.settle();
    assert_eq!(requests_of(&harness, Call::Transitions).len(), 4);
}

#[test]
fn the_picker_loads_and_lists_no_status_while_the_offer_is_read_again() {
    let harness = signed_in();
    harness.advance(Duration::from_secs(3));
    select(&harness, "CASE-3");
    harness.settle();
    let held = harness.jira.hold_on(Call::Transitions, "CASE-3");
    pick_status(&harness, "CASE-3", IN_PROGRESS);
    harness.settle();
    assert_eq!(picker(&harness), PickerView::Loading);
    held.release();
    harness.settle();
    assert_eq!(option_names(&harness), ["To Do", "In Review", "Done"]);
}

#[test]
fn a_failed_offer_read_shows_the_picker_error_and_retry_reads_it_again() {
    let harness = signed_in();
    harness.advance(Duration::from_secs(3));
    select(&harness, "CASE-3");
    harness.settle();
    harness
        .jira
        .refuse_next_on(Call::Transitions, "CASE-3", 500);
    pick_status(&harness, "CASE-3", IN_PROGRESS);
    harness.settle();
    assert!(matches!(picker(&harness), PickerView::Failed(_)));
    harness.send(Intent::RetryTransitions);
    harness.settle();
    assert!(matches!(picker(&harness), PickerView::Ready { .. }));
}

#[test]
fn in_review_offers_no_to_do_after_the_change() {
    let harness = signed_in();
    harness.advance(Duration::from_secs(3));
    select(&harness, "CASE-3");
    harness.settle();
    pick_status(&harness, "CASE-3", IN_REVIEW);
    harness.settle();
    assert_eq!(pane_view(&harness).status, "In Review");
    assert!(!option_names(&harness).contains(&"To Do".to_string()));
}

#[test]
fn no_offer_read_follows_a_401_a_closed_pane_or_a_sign_out() {
    let harness = signed_in();
    harness.advance(Duration::from_secs(3));
    select(&harness, "CASE-3");
    harness.settle();
    harness
        .jira
        .refuse_next_on(Call::RunTransition, "CASE-3", 401);
    pick_status(&harness, "CASE-3", IN_PROGRESS);
    harness.settle();
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    assert_eq!(requests_of(&harness, Call::Transitions).len(), 1);

    let harness = signed_in();
    harness.advance(Duration::from_secs(3));
    select(&harness, "CASE-3");
    harness.settle();
    let held = harness.jira.hold_on(Call::RunTransition, "CASE-3");
    pick_status(&harness, "CASE-3", IN_PROGRESS);
    harness.send(Intent::ClosePane);
    held.release();
    harness.settle();
    assert_eq!(requests_of(&harness, Call::Transitions).len(), 1);

    let harness = signed_in();
    harness.advance(Duration::from_secs(3));
    select(&harness, "CASE-3");
    harness.settle();
    let held = harness.jira.hold_on(Call::RunTransition, "CASE-3");
    pick_status(&harness, "CASE-3", IN_PROGRESS);
    harness.send(Intent::SignOut);
    held.release();
    harness.settle();
    assert_eq!(requests_of(&harness, Call::Transitions).len(), 1);
}

#[test]
fn open_in_browser_opens_the_saved_site_and_the_issue_key() {
    let harness = signed_in();
    harness.advance(Duration::from_secs(3));
    let _ = harness.events();
    harness.send(Intent::OpenInBrowser {
        key: "CASE-3".to_string(),
    });
    harness.settle();
    assert!(
        harness
            .events()
            .contains(&CoreEvent::OpenUrl(format!("{TEST_SITE}/browse/CASE-3")))
    );
}

#[test]
fn the_message_clears_after_4_2_seconds_or_on_dismiss_and_a_later_failure_waits() {
    let harness = with_screen(ScreenKind::Required);
    select(&harness, "CASE-3");
    harness.settle();
    pick_status(&harness, "CASE-3", DONE);
    harness.advance(Duration::from_millis(4100));
    assert!(message(&harness).is_some());
    harness.advance(Duration::from_millis(100));
    assert_eq!(message(&harness), None);

    pick_status(&harness, "CASE-3", DONE);
    assert!(message(&harness).is_some());
    harness.send(Intent::DismissMessage);
    assert_eq!(message(&harness), None);

    pick_status(&harness, "CASE-3", DONE);
    harness.advance(Duration::from_millis(3000));
    harness
        .jira
        .refuse_next_on(Call::RunTransition, "CASE-3", 400);
    let first = message(&harness).unwrap();
    pick_status(&harness, "CASE-3", IN_PROGRESS);
    assert_eq!(message(&harness), Some(first));
    harness.advance(Duration::from_millis(1200));
    let waited = message(&harness).unwrap();
    assert_eq!(waited.browse, None);
    harness.advance(Duration::from_millis(4100));
    assert_eq!(message(&harness), Some(waited));
    harness.advance(Duration::from_millis(100));
    assert_eq!(message(&harness), None);
}
