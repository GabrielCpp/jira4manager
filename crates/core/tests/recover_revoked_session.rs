#![allow(clippy::unwrap_used)]

mod session_support;
mod support;

use std::time::Duration;

use j4m_core::snapshot::{IssuesState, MessageKind, ProjectsView, Screen};
use j4m_core::test_support::{
    CoreHarness, StoreOp, TEST_EMAIL, TEST_SITE, TEST_TOKEN, jira_with_open_issues, requests_of,
    searches,
};
use j4m_core::{Intent, copy};
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;
use session_support::{
    FRESH_TOKEN, SAVED_FORM, assert_failed_check, assert_revoked_screen, assert_token_removed_once,
    message, relaunched, sign_in_intent, stored_token,
};
use support::{
    IN_PROGRESS, current_projects, issues_view, main_view, pick, rate_limited, row_keys, row_view,
    select, select_project, sign_in_view, signed_in,
};

const KEY: &str = "CASE-3";

fn started(jira: &FakeJira) -> CoreHarness {
    let harness = CoreHarness::builder().jira(jira.clone()).start();
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    harness
}

fn sign_in_again(harness: &CoreHarness) {
    harness.send(sign_in_intent(TEST_SITE, TEST_EMAIL, FRESH_TOKEN));
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::Main(_)));
}

fn listed_status(harness: &CoreHarness, key: &str) -> String {
    harness.settle();
    row_view(harness, key).status
}

fn held_status(jira: &FakeJira, key: &str) -> String {
    jira.with_world(|world| world.issue(key).map(|issue| issue.status.clone()))
        .unwrap_or_else(|| panic!("expected {key} in the world"))
}

fn offered_status(jira: &FakeJira, key: &str) -> String {
    let offered = jira
        .with_world(|world| world.transitions(key))
        .unwrap()
        .body;
    offered["transitions"][0]["to"]["id"]
        .as_str()
        .unwrap()
        .to_string()
}

fn apply_in_progress(jira: &FakeJira, key: &str) {
    let offered = jira
        .with_world(|world| world.transitions(key))
        .unwrap()
        .body;
    let id = offered["transitions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|transition| transition["to"]["id"] == IN_PROGRESS)
        .and_then(|transition| transition["id"].as_str())
        .unwrap()
        .to_string();
    jira.with_world(|world| world.run_transition(key, &id))
        .unwrap();
}

#[test]
fn a_401_on_the_project_list_returns_to_sign_in_with_the_stopped_message() {
    let jira = FakeJira::mockup_world();
    jira.refuse_next(Call::Projects, 401);
    let harness = started(&jira);
    harness.sign_in();
    let view = assert_revoked_screen(&harness);
    assert_eq!(view.site, SAVED_FORM);
    assert_token_removed_once(&harness);
}

#[test]
fn a_401_on_the_first_page_returns_to_sign_in_and_asks_for_no_later_page() {
    let jira = FakeJira::mockup_world();
    jira.refuse_next(Call::SearchOpen, 401);
    let harness = started(&jira);
    harness.sign_in();
    assert_revoked_screen(&harness);
    assert_token_removed_once(&harness);
    assert_eq!(searches(&jira).len(), 1);
}

#[test]
fn a_401_on_a_later_page_returns_to_sign_in_instead_of_keeping_the_rows() {
    let jira = jira_with_open_issues("CASE", 250);
    let first = jira.hold(Call::SearchOpen);
    let harness = started(&jira);
    harness.sign_in();
    harness.settle_until(|_| !searches(&jira).is_empty());
    jira.refuse_next(Call::SearchOpen, 401);
    first.release();
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    assert_revoked_screen(&harness);
    assert_token_removed_once(&harness);
    assert_eq!(searches(&jira).len(), 2);
}

#[test]
fn a_401_on_each_issue_request_returns_to_sign_in_not_to_a_pane_error() {
    for call in [Call::ReadIssue, Call::Transitions] {
        let harness = signed_in();
        harness.jira.refuse_next_on(call, KEY, 401);
        select(&harness, KEY);
        assert_revoked_screen(&harness);
        assert_token_removed_once(&harness);
    }
}

#[test]
fn a_401_on_the_change_and_on_the_read_back_returns_to_sign_in() {
    for call in [Call::RunTransition, Call::ReadStatus] {
        let harness = signed_in();
        select(&harness, KEY);
        harness.jira.refuse_next_on(call, KEY, 401);
        pick(&harness, KEY);
        assert_revoked_screen(&harness);
        assert_token_removed_once(&harness);
        assert_eq!(requests_of(&harness.jira, Call::RunTransition).len(), 1);
    }
}

#[test]
fn a_401_on_the_relaunch_first_load_uses_the_same_wording_and_removal() {
    let jira = FakeJira::mockup_world();
    jira.refuse_next(Call::Projects, 401);
    let harness = relaunched(&jira, Some("CASE"));
    let view = assert_revoked_screen(&harness);
    assert_eq!(view.token_reset, 1);
    assert_token_removed_once(&harness);
}

#[test]
fn a_refusal_that_is_not_a_401_keeps_its_old_outcome_and_the_token() {
    for status in [403, 404, 500] {
        let harness = signed_in();
        harness.jira.refuse_next_on(Call::ReadIssue, KEY, status);
        select(&harness, KEY);
        assert!(matches!(harness.snapshot().screen, Screen::Main(_)));
        assert_eq!(stored_token(&harness).as_deref(), Some(TEST_TOKEN));
        assert_eq!(harness.keychain.deletions(), Vec::<String>::new());
    }
}

#[test]
fn a_revoked_session_sends_no_more_requests_even_after_time_passes() {
    let harness = signed_in();
    harness.jira.refuse_next_on(Call::ReadIssue, KEY, 401);
    select(&harness, KEY);
    assert_revoked_screen(&harness);
    let sent = harness.jira.requests().len();
    harness.advance(Duration::from_secs(120));
    assert_eq!(harness.jira.requests().len(), sent);
    assert_revoked_screen(&harness);
}

#[test]
fn a_keychain_that_refuses_the_removal_changes_nothing_on_the_screen() {
    let jira = FakeJira::mockup_world();
    let harness = CoreHarness::builder()
        .jira(jira.clone())
        .keychain(j4m_core::test_support::KeychainMode::RefusesDelete)
        .start();
    harness.sign_in();
    jira.refuse_next_on(Call::ReadIssue, KEY, 401);
    select(&harness, KEY);
    assert_revoked_screen(&harness);
    assert_eq!(harness.keychain.deletions(), vec![TEST_TOKEN.to_string()]);
    assert_eq!(stored_token(&harness).as_deref(), Some(TEST_TOKEN));
}

#[test]
fn the_revoked_screen_keeps_site_and_email_and_resets_the_token_field() {
    let harness = signed_in();
    harness.jira.refuse_next_on(Call::ReadIssue, KEY, 401);
    select(&harness, KEY);
    let view = assert_revoked_screen(&harness);
    assert_eq!(view.token_reset, 1);
    assert!(view.form_revision >= 1);
    let snapshot = format!("{:?}", harness.snapshot());
    assert!(!snapshot.contains(TEST_TOKEN));
    assert!(
        harness
            .config
            .saves()
            .iter()
            .all(|config| !format!("{config:?}").contains(TEST_TOKEN))
    );
}

#[test]
fn a_failure_message_on_screen_is_gone_when_the_401_arrives_and_stays_gone() {
    let harness = signed_in();
    select(&harness, KEY);
    harness.jira.refuse_writes(500);
    pick(&harness, KEY);
    let shown = harness.snapshot().message.unwrap();
    assert_eq!(shown.kind, MessageKind::Failure);
    harness.jira.accept_writes();
    harness.jira.refuse_next_on(Call::ReadIssue, "CASE-1", 401);
    select(&harness, "CASE-1");
    assert_revoked_screen(&harness);
    harness.advance(Duration::from_secs(10));
    assert_revoked_screen(&harness);
}

#[test]
fn pressing_sign_in_clears_the_stopped_message_and_the_mark() {
    let harness = signed_in();
    harness.jira.refuse_next_on(Call::ReadIssue, KEY, 401);
    select(&harness, KEY);
    assert_revoked_screen(&harness);
    harness.jira.refuse_next(Call::Myself, 500);
    harness.send(sign_in_intent(TEST_SITE, TEST_EMAIL, FRESH_TOKEN));
    let view = sign_in_view(&harness);
    assert_failed_check(&view, &copy::unverified(500), false);
}

#[test]
fn an_empty_token_press_on_the_revoked_screen_replaces_the_message_and_asks_for_nothing() {
    let harness = signed_in();
    harness.jira.refuse_next_on(Call::ReadIssue, KEY, 401);
    select(&harness, KEY);
    assert_revoked_screen(&harness);
    let sent = harness.jira.requests().len();
    harness.send(sign_in_intent(TEST_SITE, TEST_EMAIL, ""));
    let view = sign_in_view(&harness);
    assert_eq!(view.error, Some(copy::empty_fields(&["API token"])));
    assert!(!view.token_marked);
    assert_eq!(harness.jira.requests().len(), sent);
}

#[test]
fn no_stopped_message_shows_after_a_relaunch_or_after_signing_out() {
    let harness = signed_in();
    harness.jira.refuse_next_on(Call::ReadIssue, KEY, 401);
    select(&harness, KEY);
    assert_revoked_screen(&harness);
    let relaunched = harness.relaunch();
    let view = sign_in_view(&relaunched);
    assert_eq!(view.error, None);
    assert!(!view.token_marked);
    assert_eq!(message(&relaunched), None);

    let second = signed_in();
    second.send(Intent::SignOut);
    second.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    let view = sign_in_view(&second);
    assert_eq!(view.error, None);
    assert!(!view.token_marked);
}

#[test]
fn several_401s_in_one_window_make_one_return_and_one_removal() {
    let harness = signed_in();
    harness.jira.refuse_next_on(Call::ReadIssue, KEY, 401);
    harness.jira.refuse_next_on(Call::Transitions, KEY, 401);
    select(&harness, KEY);
    let view = assert_revoked_screen(&harness);
    assert_eq!(view.token_reset, 1);
    assert_token_removed_once(&harness);
}

#[test]
fn a_401_during_a_429_wait_cancels_the_retry() {
    let jira = jira_with_open_issues("CASE", 250);
    let first = jira.hold(Call::SearchOpen);
    let harness = started(&jira);
    harness.sign_in();
    harness.settle_until(|_| !searches(&jira).is_empty());
    jira.fail_next(Call::SearchOpen, rate_limited(Some(5)));
    first.release();
    harness.settle_until(|_| harness.clock.registered(Duration::from_secs(5)) >= 1);
    let key = row_keys(&harness).remove(0);
    jira.refuse_next_on(Call::ReadIssue, &key, 401);
    select(&harness, &key);
    assert_revoked_screen(&harness);
    let sent = searches(&jira).len();
    harness.advance(Duration::from_secs(30));
    assert_eq!(searches(&jira).len(), sent);
    assert_revoked_screen(&harness);
}

#[test]
fn after_the_return_a_new_token_signs_in_cleanly() {
    let harness = signed_in();
    harness.jira.refuse_next_on(Call::ReadIssue, KEY, 401);
    select(&harness, KEY);
    assert_revoked_screen(&harness);
    sign_in_again(&harness);
    let main = main_view(&harness);
    assert!(main.pane.is_none());
    let shown = message(&harness).unwrap();
    assert_eq!(shown.kind, MessageKind::Confirmation);
    assert_ne!(shown.text, copy::TOKEN_STOPPED);
    assert_eq!(stored_token(&harness).as_deref(), Some(FRESH_TOKEN));
    assert_eq!(harness.keychain.deletions(), vec![TEST_TOKEN.to_string()]);
}

#[test]
fn a_request_held_by_the_ended_session_never_touches_the_next_one() {
    let harness = signed_in();
    let held = harness.jira.hold_on(Call::ReadIssue, KEY);
    harness.jira.refuse_next_on(Call::ReadIssue, KEY, 401);
    harness.jira.refuse_next_on(Call::Transitions, KEY, 401);
    select(&harness, KEY);
    assert_revoked_screen(&harness);
    sign_in_again(&harness);
    held.release();
    harness.settle();
    assert!(matches!(harness.snapshot().screen, Screen::Main(_)));
    assert_eq!(stored_token(&harness).as_deref(), Some(FRESH_TOKEN));
    assert_eq!(harness.keychain.deletions(), vec![TEST_TOKEN.to_string()]);
}

#[test]
fn a_held_removal_delays_nothing_and_never_deletes_a_newer_token() {
    let mut harness = CoreHarness::builder()
        .hold_keychain(StoreOp::Delete)
        .start();
    harness.sign_in();
    harness.jira.refuse_next_on(Call::ReadIssue, KEY, 401);
    select(&harness, KEY);
    assert_revoked_screen(&harness);
    sign_in_again(&harness);
    assert_eq!(stored_token(&harness).as_deref(), Some(FRESH_TOKEN));
    harness.release_keychain();
    assert!(matches!(harness.snapshot().screen, Screen::Main(_)));
    assert_eq!(stored_token(&harness).as_deref(), Some(FRESH_TOKEN));
}

#[test]
fn a_401_on_the_change_leaves_the_earlier_status_after_the_next_sign_in() {
    let harness = signed_in();
    let earlier = listed_status(&harness, KEY);
    select(&harness, KEY);
    harness.jira.refuse_next_on(Call::RunTransition, KEY, 401);
    pick(&harness, KEY);
    assert_revoked_screen(&harness);
    assert_eq!(requests_of(&harness.jira, Call::ReadStatus).len(), 0);
    assert_eq!(requests_of(&harness.jira, Call::RunTransition).len(), 1);
    sign_in_again(&harness);
    assert_eq!(listed_status(&harness, KEY), earlier);
    assert_eq!(held_status(&harness.jira, KEY), earlier);
}

#[test]
fn a_401_on_the_read_back_shows_the_new_status_after_the_next_sign_in() {
    let harness = signed_in();
    let earlier = listed_status(&harness, KEY);
    select(&harness, KEY);
    harness.jira.refuse_next_on(Call::ReadStatus, KEY, 401);
    pick(&harness, KEY);
    assert_revoked_screen(&harness);
    assert_eq!(requests_of(&harness.jira, Call::RunTransition).len(), 1);
    sign_in_again(&harness);
    let later = listed_status(&harness, KEY);
    assert_ne!(later, earlier);
    assert_eq!(held_status(&harness.jira, KEY), later);
}

#[test]
fn a_401_while_a_change_is_out_drops_its_answer_and_reads_nothing_back() {
    for applied in [false, true] {
        let harness = signed_in();
        let earlier = listed_status(&harness, KEY);
        select(&harness, KEY);
        harness.settle();
        let held = harness.jira.hold_on(Call::RunTransition, KEY);
        pick(&harness, KEY);
        harness.settle_until(|_| !requests_of(&harness.jira, Call::RunTransition).is_empty());
        harness.jira.refuse_next_on(Call::ReadIssue, "CASE-2", 401);
        select(&harness, "CASE-2");
        assert_revoked_screen(&harness);
        if applied {
            apply_in_progress(&harness.jira, KEY);
        }
        held.release();
        harness.settle();
        assert_revoked_screen(&harness);
        assert_eq!(requests_of(&harness.jira, Call::ReadStatus).len(), 0);
        assert_eq!(requests_of(&harness.jira, Call::RunTransition).len(), 1);
        sign_in_again(&harness);
        let later = listed_status(&harness, KEY);
        assert_eq!(later, held_status(&harness.jira, KEY));
        assert_eq!(later != earlier, applied);
        assert_eq!(requests_of(&harness.jira, Call::ReadStatus).len(), 0);
    }
}

#[test]
fn the_next_sign_in_carries_nothing_of_the_revoked_session() {
    let jira = FakeJira::mockup_world();
    scenario::apply(&jira, "alpha-to-zulu").unwrap();
    let harness = CoreHarness::builder().jira(jira.clone()).start();
    harness.sign_in();
    select_project(&harness, "ALPHA");
    select_project(&harness, "ZULU");
    select(&harness, "ZULU-1");
    let _change = harness.jira.hold_on(Call::RunTransition, "ZULU-1");
    harness.send(Intent::PickStatus {
        key: "ZULU-1".to_string(),
        status_id: offered_status(&jira, "ZULU-1"),
    });
    harness.settle_until(|_| !requests_of(&jira, Call::RunTransition).is_empty());
    assert!(row_view(&harness, "ZULU-1").saving);
    jira.refuse_next_on(Call::ReadIssue, "ZULU-2", 401);
    select(&harness, "ZULU-2");
    assert_revoked_screen(&harness);

    let projects = jira.hold(Call::Projects);
    harness.send(sign_in_intent(TEST_SITE, TEST_EMAIL, FRESH_TOKEN));
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::Main(_)));
    let waiting = main_view(&harness);
    assert_eq!(waiting.projects, ProjectsView::Loading);
    assert!(waiting.issues.is_none());
    assert!(waiting.pane.is_none());
    let first_reads = jira.hold(Call::ProjectStatuses);
    let before = requests_of(&jira, Call::ProjectStatuses).len();
    projects.release();
    harness.settle_until(|_| requests_of(&jira, Call::ProjectStatuses).len() > before);
    let loaded = main_view(&harness);
    assert!(loaded.pane.is_none());
    assert_eq!(current_projects(&harness), ["ALPHA"]);
    assert_eq!(issues_view(&harness).project_key, "ALPHA");
    assert_eq!(issues_view(&harness).state, IssuesState::Loading);
    first_reads.release();
    harness.settle();
    assert!(
        row_keys(&harness)
            .iter()
            .all(|row| row.starts_with("ALPHA"))
    );

    let reads = jira.hold(Call::ProjectStatuses);
    select_project(&harness, "ZULU");
    assert_eq!(issues_view(&harness).state, IssuesState::Loading);
    assert!(main_view(&harness).pane.is_none());
    reads.release();
    harness.settle();
    assert_eq!(row_keys(&harness), ["ZULU-2", "ZULU-1"]);
    let row = row_view(&harness, "ZULU-1");
    assert!(!row.saving);
    assert!(!row.selected);
}

#[test]
fn no_timed_message_returns_after_the_401_or_the_late_answer_of_a_change() {
    let harness = signed_in();
    let confirmation = message(&harness).unwrap();
    assert_eq!(confirmation.kind, MessageKind::Confirmation);
    select(&harness, KEY);
    harness.settle();
    let held = harness.jira.hold_on(Call::RunTransition, KEY);
    pick(&harness, KEY);
    harness.settle_until(|_| !requests_of(&harness.jira, Call::RunTransition).is_empty());
    harness.jira.refuse_next_on(Call::ReadIssue, "CASE-2", 401);
    select(&harness, "CASE-2");
    assert_revoked_screen(&harness);
    harness.advance(Duration::from_millis(4200));
    assert_revoked_screen(&harness);
    harness.jira.refuse_writes(409);
    held.release();
    harness.settle();
    assert_revoked_screen(&harness);
    harness.jira.accept_writes();
    sign_in_again(&harness);
    assert_eq!(message(&harness), Some(confirmation));
}

#[test]
fn pressing_sign_in_clears_the_stopped_message_and_the_mark_while_the_check_is_out() {
    let harness = signed_in();
    harness.jira.refuse_next_on(Call::ReadIssue, KEY, 401);
    select(&harness, KEY);
    assert_revoked_screen(&harness);
    let check = harness.jira.hold(Call::Myself);
    harness.send(sign_in_intent(TEST_SITE, TEST_EMAIL, FRESH_TOKEN));
    let view = sign_in_view(&harness);
    assert!(view.checking);
    assert_eq!(view.error, None);
    assert!(!view.token_marked);
    assert!(!view.site_marked);
    assert_eq!(message(&harness), None);
    check.release();
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::Main(_)));
    assert_eq!(stored_token(&harness).as_deref(), Some(FRESH_TOKEN));
}

#[test]
fn a_401_on_the_relaunch_first_issue_page_uses_the_same_wording_and_removal() {
    let jira = FakeJira::mockup_world();
    jira.refuse_next(Call::SearchOpen, 401);
    let harness = relaunched(&jira, Some("CASE"));
    let view = assert_revoked_screen(&harness);
    assert_eq!(view.token_reset, 1);
    assert_token_removed_once(&harness);
    assert_eq!(requests_of(&jira, Call::Projects).len(), 1);
    assert_eq!(searches(&jira).len(), 1);
}

#[test]
fn a_401_on_the_first_project_page_asks_for_no_later_page() {
    let jira = FakeJira::mockup_world();
    scenario::apply(&jira, "alpha-to-zulu").unwrap();
    jira.refuse_next(Call::Projects, 401);
    let harness = started(&jira);
    harness.sign_in();
    assert_revoked_screen(&harness);
    assert_token_removed_once(&harness);
    harness.advance(Duration::from_secs(60));
    let pages = |jira: &FakeJira| -> Vec<String> {
        requests_of(jira, Call::Projects)
            .into_iter()
            .map(|request| request.detail)
            .collect()
    };
    assert_eq!(pages(&jira), ["startAt=0"]);
    sign_in_again(&harness);
    assert_eq!(
        pages(&jira),
        ["startAt=0", "startAt=0", "startAt=100", "startAt=200"]
    );
}
