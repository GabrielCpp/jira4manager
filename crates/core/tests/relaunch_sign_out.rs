#![allow(clippy::unwrap_used)]

use std::time::Duration;

use j4m_core::snapshot::{MessageKind, MessageView, PaneBody, ProjectsView, Screen};
use j4m_core::test_support::{
    CoreHarness, KeychainMode, StoreCall, TEST_EMAIL, TEST_SITE, TEST_TOKEN,
};
use j4m_core::{Intent, copy};
use jira_api::JiraError;
use jira_api::fake::{Call, FakeJira};
use session_support::{
    assert_failed_check, filled_sign_in, message, pick_first_status, relaunched, saved_config,
    saved_sign_in, sign_in_intent, status_error, still_signed_in, stored_token, wait_for_timer,
};
use support::{current_projects, issues_view, main_view, open_first_issue, pane_view, signed_in};

mod session_support;
mod support;

fn delete_call() -> StoreCall {
    StoreCall::Delete(TEST_SITE.to_string(), TEST_EMAIL.to_string())
}

fn shown(text: &str, kind: MessageKind) -> MessageView {
    MessageView {
        text: text.to_string(),
        kind,
    }
}

fn open_project(harness: &CoreHarness) -> String {
    issues_view(harness).project_key
}

#[test]
fn relaunch_checks_the_saved_session_then_opens_the_last_project_without_a_toast() {
    let jira = FakeJira::mockup_world();
    let held = jira.hold(Call::Myself);
    let harness = relaunched(&jira, Some("CASE1"));
    assert_eq!(harness.snapshot().screen, Screen::Checking);
    held.release();
    harness.settle();
    assert_eq!(open_project(&harness), "CASE1");
    assert_eq!(current_projects(&harness), ["CASE1"]);
    assert_eq!(message(&harness), None);
    assert_eq!(
        harness.connector.seen(),
        vec![(
            TEST_SITE.to_string(),
            TEST_EMAIL.to_string(),
            TEST_TOKEN.to_string()
        )]
    );
}

#[test]
fn an_unknown_saved_project_falls_back_to_the_first_by_name() {
    let harness = relaunched(&FakeJira::mockup_world(), Some("GONE"));
    assert_eq!(open_project(&harness), "CASE");
    assert_eq!(message(&harness), None);
}

#[test]
fn a_401_on_relaunch_deletes_the_entry_and_marks_the_token() {
    let jira = FakeJira::mockup_world();
    jira.revoke();
    let harness = relaunched(&jira, Some("CASE"));
    let view = saved_sign_in(&harness);
    assert_eq!(view.error.as_deref(), Some(copy::TOKEN_STOPPED));
    assert!(view.token_marked);
    assert!(!view.site_marked);
    assert_eq!(stored_token(&harness), None);
    assert!(harness.keychain.calls().contains(&delete_call()));
    assert_eq!(message(&harness), None);
}

#[test]
fn pressing_sign_in_after_a_relaunch_401_drops_the_mark_and_the_stopped_message() {
    let jira = FakeJira::mockup_world();
    jira.revoke();
    let harness = relaunched(&jira, Some("CASE"));
    let stopped = saved_sign_in(&harness);
    assert_eq!(stopped.error.as_deref(), Some(copy::TOKEN_STOPPED));
    assert!(stopped.token_marked);
    jira.restore();
    jira.refuse_next(Call::Myself, 500);
    harness.sign_in();
    let view = filled_sign_in(&harness);
    assert_failed_check(&view, &copy::unverified(500), false);
}

fn assert_kept_with(harness: &CoreHarness, error: &str, site_marked: bool) {
    let view = saved_sign_in(harness);
    assert_failed_check(&view, error, site_marked);
    assert_eq!(view.token_reset, 1);
    assert_eq!(stored_token(harness).as_deref(), Some(TEST_TOKEN));
    assert!(!harness.keychain.calls().contains(&delete_call()));
    assert_eq!(harness.config.saves(), vec![]);
    assert_eq!(message(harness), None);
}

#[test]
fn a_status_the_check_cannot_verify_on_relaunch_keeps_the_entry_and_names_the_status() {
    for status in [302, 403, 429, 500, 503] {
        let jira = FakeJira::mockup_world();
        jira.refuse_next(Call::Myself, status);
        let harness = relaunched(&jira, Some("CASE"));
        assert_kept_with(&harness, &copy::unverified(status), false);
    }
}

#[test]
fn an_unknown_site_on_relaunch_marks_the_site_and_keeps_the_entry() {
    let failures = [
        JiraError::NoSuchHost,
        status_error(404),
        JiraError::Decode("not an account".to_string()),
    ];
    for failure in failures {
        let jira = FakeJira::mockup_world();
        jira.fail_next(Call::Myself, failure);
        let harness = relaunched(&jira, Some("CASE"));
        assert_kept_with(&harness, &copy::no_site_at("acme-labs.atlassian.net"), true);
    }
}

#[test]
fn an_unreachable_site_on_relaunch_marks_nothing_and_keeps_the_entry() {
    let jira = FakeJira::mockup_world();
    jira.fail_next(Call::Myself, JiraError::Unreachable);
    let harness = relaunched(&jira, Some("CASE"));
    assert_kept_with(&harness, copy::CANNOT_REACH_SITE, false);
}

#[test]
fn no_answer_for_30_seconds_on_relaunch_cannot_reach_the_site_and_keeps_the_entry() {
    let jira = FakeJira::mockup_world();
    let _held = jira.hold(Call::Myself);
    let harness = relaunched(&jira, Some("CASE"));
    assert_eq!(harness.snapshot().screen, Screen::Checking);
    wait_for_timer(&harness, 0);
    harness.advance(copy::NO_ANSWER_TIME);
    assert_kept_with(&harness, copy::CANNOT_REACH_SITE, false);
}

#[test]
fn signing_in_again_after_a_failed_relaunch_recovers_without_a_restart() {
    let jira = FakeJira::mockup_world();
    jira.fail_next(Call::Myself, JiraError::NoSuchHost);
    let harness = relaunched(&jira, Some("CASE"));
    assert!(saved_sign_in(&harness).site_marked);
    harness.send(sign_in_intent("acme-labs", TEST_EMAIL, TEST_TOKEN));
    assert!(matches!(harness.snapshot().screen, Screen::Main(_)));
    assert_eq!(stored_token(&harness).as_deref(), Some(TEST_TOKEN));
}

#[test]
fn the_saved_form_after_sign_out_and_relaunch_is_the_resolved_site() {
    let cases = [
        ("acme-labs", "https://acme-labs.atlassian.net", "acme-labs"),
        (
            "https://foo.bar.atlassian.net/jira",
            "https://foo.bar.atlassian.net",
            "https://foo.bar.atlassian.net",
        ),
        (
            "jira.example.com",
            "https://jira.example.com",
            "https://jira.example.com",
        ),
        (
            "acme-labs.atlassian.net:8443",
            "https://acme-labs.atlassian.net:8443",
            "https://acme-labs.atlassian.net:8443",
        ),
    ];
    for (typed, saved, shown_after) in cases {
        let harness = CoreHarness::builder().start();
        harness.send(sign_in_intent(typed, TEST_EMAIL, TEST_TOKEN));
        assert_eq!(harness.config.current().unwrap().site, saved, "{typed}");
        harness.send(Intent::SignOut);
        let view = sign_in_form(&harness);
        assert_eq!(view.site, shown_after, "{typed}");
        assert_eq!(view.error, None);
        let again = CoreHarness::builder()
            .config(harness.config.current().unwrap())
            .start();
        assert_eq!(sign_in_form(&again).site, shown_after, "{typed}");
    }
}

fn sign_in_form(harness: &CoreHarness) -> j4m_core::snapshot::SignInView {
    support::sign_in_view(harness)
}

#[test]
fn a_config_without_a_token_shows_sign_in_with_no_message_and_sends_nothing() {
    let harness = CoreHarness::builder()
        .config(saved_config(Some("CASE")))
        .start();
    let view = saved_sign_in(&harness);
    assert_eq!(view.error, None);
    assert!(!view.token_marked);
    assert!(!view.site_marked);
    assert_eq!(message(&harness), None);
    assert_eq!(harness.jira.requests(), vec![]);
    assert_eq!(harness.connector.seen(), vec![]);
}

#[test]
fn an_unreadable_keychain_on_relaunch_names_the_cause_and_touches_nothing() {
    let harness = CoreHarness::builder()
        .keychain(KeychainMode::Unreadable)
        .config(saved_config(Some("CASE")))
        .stored_token(TEST_TOKEN)
        .start();
    let view = saved_sign_in(&harness);
    assert_eq!(view.error.as_deref(), Some(copy::CANNOT_READ));
    assert!(!view.token_marked);
    assert_eq!(harness.jira.requests(), vec![]);
    assert_eq!(harness.connector.seen(), vec![]);
    assert_eq!(
        harness.keychain.calls(),
        vec![StoreCall::Read(
            TEST_SITE.to_string(),
            TEST_EMAIL.to_string()
        )]
    );
    assert_eq!(harness.config.saves(), vec![]);
}

#[test]
fn sign_out_deletes_the_entry_keeps_the_account_and_confirms_for_2_6_seconds() {
    let harness = signed_in();
    harness.advance(Duration::from_secs(3));
    harness.send(Intent::SignOut);
    assert_eq!(stored_token(&harness), None);
    assert!(harness.keychain.calls().contains(&delete_call()));
    let view = saved_sign_in(&harness);
    assert_eq!(view.error, None);
    let kept = harness.config.current().unwrap();
    assert_eq!(kept.site, TEST_SITE);
    assert_eq!(kept.email, TEST_EMAIL);
    let confirmation = Some(shown(copy::SIGNED_OUT, MessageKind::Confirmation));
    assert_eq!(message(&harness), confirmation);
    harness.advance(Duration::from_millis(2500));
    assert_eq!(message(&harness), confirmation);
    harness.advance(Duration::from_millis(100));
    assert_eq!(message(&harness), None);
}

#[test]
fn relaunch_after_sign_out_shows_sign_in_with_no_message() {
    let harness = signed_in();
    harness.send(Intent::SignOut);
    let again = CoreHarness::builder()
        .config(harness.config.current().unwrap())
        .start();
    let view = saved_sign_in(&again);
    assert_eq!(view.error, None);
    assert_eq!(message(&again), None);
    assert_eq!(again.jira.requests(), vec![]);
}

#[test]
fn a_refused_sign_out_keeps_the_user_signed_in_and_shows_the_refusal_for_4_2_seconds() {
    let harness = CoreHarness::builder()
        .keychain(KeychainMode::RefusesDelete)
        .start();
    harness.sign_in();
    harness.send(Intent::SignOut);
    still_signed_in(&harness);
    assert!(harness.keychain.calls().contains(&delete_call()));
    let refusal = Some(shown(copy::SIGN_OUT_REFUSED, MessageKind::Failure));
    assert_eq!(message(&harness), refusal);
    harness.advance(Duration::from_millis(4100));
    assert_eq!(message(&harness), refusal);
    harness.advance(Duration::from_millis(100));
    assert_eq!(message(&harness), None);
}

#[test]
fn a_later_message_keeps_its_own_full_time_in_the_one_slot() {
    let harness = signed_in();
    let key = open_first_issue(&harness);
    harness.advance(Duration::from_millis(2000));
    assert_eq!(message(&harness).unwrap().kind, MessageKind::Confirmation);
    harness.jira.refuse_next(Call::RunTransition, 400);
    pick_first_status(&harness, &key);
    let failure = Some(shown(
        &copy::change_refused(&key, &status_error(400)),
        MessageKind::Failure,
    ));
    assert_eq!(message(&harness), failure);
    harness.advance(Duration::from_millis(600));
    assert_eq!(message(&harness), failure);
    harness.advance(Duration::from_millis(3500));
    assert_eq!(message(&harness), failure);
    harness.advance(Duration::from_millis(100));
    assert_eq!(message(&harness), None);
}

#[test]
fn returning_to_sign_in_replaces_a_message_showing() {
    let harness = signed_in();
    let key = open_first_issue(&harness);
    harness.jira.refuse_next(Call::RunTransition, 400);
    pick_first_status(&harness, &key);
    assert_eq!(message(&harness).unwrap().kind, MessageKind::Failure);
    harness.send(Intent::SignOut);
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    assert_eq!(
        message(&harness),
        Some(shown(copy::SIGNED_OUT, MessageKind::Confirmation))
    );
}

#[test]
fn a_message_arriving_after_sign_out_does_not_show_on_sign_in() {
    let harness = signed_in();
    let key = open_first_issue(&harness);
    let held = harness.jira.hold(Call::RunTransition);
    harness.jira.refuse_next(Call::RunTransition, 400);
    pick_first_status(&harness, &key);
    harness.send(Intent::SignOut);
    held.release();
    harness.settle();
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    assert_eq!(
        message(&harness),
        Some(shown(copy::SIGNED_OUT, MessageKind::Confirmation))
    );
    harness.advance(Duration::from_millis(2600));
    assert_eq!(message(&harness), None);
}

#[test]
fn a_401_on_the_project_list_after_the_check_is_a_plain_status() {
    let harness = CoreHarness::builder().start();
    harness.jira.refuse_next(Call::Projects, 503);
    harness.sign_in();
    harness.jira.revoke();
    harness.send(Intent::RetryProjects);
    assert_eq!(
        main_view(&harness).projects,
        ProjectsView::Failed(copy::load_failed("projects", &status_error(401)))
    );
    still_signed_in(&harness);
    harness.jira.restore();
    harness.send(Intent::RetryProjects);
    assert!(matches!(
        main_view(&harness).projects,
        ProjectsView::Loaded(_)
    ));
}

#[test]
fn a_401_on_the_issue_list_after_the_check_is_a_plain_status() {
    let harness = signed_in();
    harness.jira.revoke();
    harness.send(Intent::SelectProject {
        key: "CASE1".to_string(),
    });
    let failed =
        j4m_core::snapshot::IssuesState::Failed(copy::load_failed("issues", &status_error(401)));
    assert_eq!(issues_view(&harness).state, failed);
    still_signed_in(&harness);
    harness.jira.restore();
    harness.send(Intent::RetryIssues);
    assert!(matches!(
        issues_view(&harness).state,
        j4m_core::snapshot::IssuesState::Rows { .. }
    ));
}

#[test]
fn a_401_on_the_issue_read_and_the_transitions_is_a_plain_status() {
    let harness = signed_in();
    harness.jira.revoke();
    open_first_issue(&harness);
    assert_eq!(
        pane_view(&harness).body,
        PaneBody::Failed(copy::load_failed("issue", &status_error(401)))
    );
    harness.jira.restore();
    harness.send(Intent::RetryIssue);
    let PaneBody::Shown { picker, .. } = pane_view(&harness).body else {
        panic!("expected the issue to show");
    };
    assert_eq!(
        picker,
        j4m_core::snapshot::PickerView::Failed(copy::load_failed("statuses", &status_error(401)))
    );
    harness.send(Intent::RetryTransitions);
    let PaneBody::Shown { picker, .. } = pane_view(&harness).body else {
        panic!("expected the issue to show");
    };
    assert!(matches!(
        picker,
        j4m_core::snapshot::PickerView::Ready { .. }
    ));
    still_signed_in(&harness);
}

#[test]
fn a_401_on_a_transition_and_on_its_read_back_is_a_plain_status() {
    let harness = signed_in();
    let key = open_first_issue(&harness);
    harness.jira.revoke();
    pick_first_status(&harness, &key);
    assert_eq!(
        message(&harness),
        Some(shown(
            &copy::change_refused(&key, &status_error(401)),
            MessageKind::Failure
        ))
    );
    assert!(!pane_view(&harness).saving);
    harness.jira.restore();
    let held = harness.jira.hold(Call::RunTransition);
    pick_first_status(&harness, &key);
    harness.jira.revoke();
    held.release();
    harness.settle();
    assert_eq!(
        message(&harness),
        Some(shown(
            &copy::unconfirmed(&key, &status_error(401)),
            MessageKind::Failure
        ))
    );
    assert!(!pane_view(&harness).saving);
    still_signed_in(&harness);
}
