#![allow(clippy::unwrap_used)]

use std::time::Duration;

use j4m_core::snapshot::{
    IssuesState, MessageKind, MessageView, PaneBody, PickerView, ProjectsView, Screen,
};
use j4m_core::test_support::{
    CoreHarness, KeychainMode, StoreCall, StoreOp, TEST_EMAIL, TEST_SITE, TEST_TOKEN,
};
use j4m_core::{Config, CredentialStore, Intent, View, copy};
use jira_api::JiraError;
use jira_api::fake::{Call, FakeJira, Held, scenarios};
use session_support::{
    assert_failed_check, filled_sign_in, message, pick_first_status, relaunched, saved_config,
    saved_sign_in, sign_in_intent, status_error, still_signed_in, stored_token, wait_for_timer,
};
use support::{
    current_projects, issues_view, main_view, open_first_issue, pane_view, project_keys, row_keys,
    signed_in,
};

mod session_support;
mod support;

fn delete_call() -> StoreCall {
    StoreCall::Delete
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
    assert_eq!(harness.keychain.calls(), vec![StoreCall::Read]);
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
fn a_401_on_the_issue_list_after_the_check_clears_the_list_and_keeps_the_session() {
    let harness = signed_in();
    harness.jira.revoke();
    harness.send(Intent::SelectProject {
        key: "CASE1".to_string(),
    });
    assert_eq!(
        issues_view(&harness).state,
        j4m_core::snapshot::IssuesState::Cleared
    );
    still_signed_in(&harness);
    harness.jira.restore();
    harness.send(Intent::RetryIssues);
    assert_eq!(
        issues_view(&harness).state,
        j4m_core::snapshot::IssuesState::Cleared
    );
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

fn zulu_world() -> FakeJira {
    let jira = FakeJira::mockup_world();
    scenarios::alpha_to_zulu(&jira);
    jira
}

fn project_pages(harness: &CoreHarness) -> Vec<String> {
    harness
        .jira
        .requests()
        .into_iter()
        .filter(|request| request.call == Call::Projects)
        .map(|request| request.detail)
        .collect()
}

fn searched_projects(harness: &CoreHarness) -> Vec<String> {
    harness
        .jira
        .requests()
        .into_iter()
        .filter(|request| request.call == Call::Search)
        .map(|request| request.target)
        .collect()
}

fn count_of(harness: &CoreHarness, wanted: StoreCall) -> usize {
    harness
        .keychain
        .calls()
        .into_iter()
        .filter(|call| *call == wanted)
        .count()
}

fn header_key(harness: &CoreHarness) -> Option<String> {
    main_view(harness).header.map(|header| header.key)
}

fn refusal() -> MessageView {
    shown(copy::SIGN_OUT_REFUSED, MessageKind::Failure)
}

fn signed_out_message() -> MessageView {
    shown(copy::SIGNED_OUT, MessageKind::Confirmation)
}

fn saved_builder(
    jira: &FakeJira,
    last_project: Option<&str>,
) -> j4m_core::test_support::HarnessBuilder {
    CoreHarness::builder()
        .jira(jira.clone())
        .config(saved_config(last_project))
        .stored_token(TEST_TOKEN)
}

fn screens_published(harness: &CoreHarness) -> Vec<&'static str> {
    harness
        .published()
        .into_iter()
        .map(|snapshot| match snapshot.screen {
            Screen::Checking => "Checking",
            Screen::SignIn(_) => "SignIn",
            Screen::Main(_) => "Main",
        })
        .collect()
}

#[test]
fn the_checking_state_holds_while_the_keychain_read_is_held() {
    let mut harness = saved_builder(&FakeJira::mockup_world(), Some("CASE"))
        .hold_keychain(StoreOp::Read)
        .start();
    assert_eq!(harness.snapshot().screen, Screen::Checking);
    harness.advance(Duration::from_millis(500));
    assert_eq!(harness.snapshot().screen, Screen::Checking);
    harness.release_keychain();
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::Main(_)));
    assert!(matches!(harness.snapshot().screen, Screen::Main(_)));
    assert!(!screens_published(&harness).contains(&"SignIn"));
}

#[test]
fn a_restored_session_never_publishes_the_sign_in_screen() {
    let harness = relaunched(&FakeJira::mockup_world(), Some("CASE"));
    let screens = screens_published(&harness);
    assert!(!screens.contains(&"SignIn"), "{screens:?}");
    assert_eq!(screens.last(), Some(&"Main"));
}

#[test]
fn a_sign_in_outcome_replaces_checking_at_once() {
    let mut harness = CoreHarness::builder()
        .config(saved_config(Some("CASE")))
        .hold_keychain(StoreOp::Read)
        .start();
    assert_eq!(harness.snapshot().screen, Screen::Checking);
    harness.release_keychain();
    harness.settle_until(|snapshot| !matches!(snapshot.screen, Screen::Checking));
    let view = saved_sign_in(&harness);
    assert_eq!(view.error, None);
}

#[test]
fn the_saved_project_is_found_on_the_third_page() {
    let harness = relaunched(&zulu_world(), Some("ZULU"));
    assert_eq!(
        project_pages(&harness),
        ["startAt=0", "startAt=100", "startAt=200"]
    );
    assert_eq!(searched_projects(&harness), ["ZULU"]);
    assert_eq!(current_projects(&harness), ["ZULU"]);
    assert_eq!(row_keys(&harness), ["ZULU-2", "ZULU-1"]);
    assert_eq!(message(&harness), None);
}

#[test]
fn nothing_of_the_first_project_shows_while_pages_load() {
    let jira = zulu_world();
    let held = jira.hold_where(Call::Projects, "startAt=200");
    let harness = relaunched(&jira, Some("ZULU"));
    let view = main_view(&harness);
    assert_eq!(view.header, None);
    assert_eq!(view.issues, None);
    assert_eq!(view.projects, ProjectsView::Loading);
    assert_eq!(searched_projects(&harness), Vec::<String>::new());
    held.release();
    harness.settle();
    assert_eq!(header_key(&harness).as_deref(), Some("ZULU"));
    assert_eq!(row_keys(&harness), ["ZULU-2", "ZULU-1"]);
}

#[test]
fn a_failed_later_page_is_a_failed_load_and_keeps_the_saved_project() {
    let jira = zulu_world();
    jira.fail_where(Call::Projects, "startAt=100", status_error(503));
    let harness = relaunched(&jira, Some("ZULU"));
    assert_eq!(
        main_view(&harness).projects,
        ProjectsView::Failed(copy::load_failed("projects", &status_error(503)))
    );
    assert_eq!(searched_projects(&harness), Vec::<String>::new());
    assert_eq!(
        harness.config.current().unwrap().last_project.as_deref(),
        Some("ZULU")
    );
    harness.send(Intent::RetryProjects);
    assert_eq!(header_key(&harness).as_deref(), Some("ZULU"));
    assert_eq!(current_projects(&harness), ["ZULU"]);
    assert_eq!(message(&harness), None);
}

#[test]
fn no_session_touches_nothing_whatever_the_keychain_holds() {
    let harness = CoreHarness::builder().stored_token(TEST_TOKEN).start();
    let view = sign_in_form(&harness);
    assert_eq!(view.site, "");
    assert_eq!(view.email, "");
    assert_eq!(view.error, None);
    assert!(!view.checking);
    assert_eq!(message(&harness), None);
    assert_eq!(harness.jira.requests(), vec![]);
    assert_eq!(harness.connector.seen(), vec![]);
    assert_eq!(harness.keychain.calls(), vec![]);
}

#[test]
fn an_unreadable_config_shows_the_settings_message_and_nothing_else() {
    let harness = CoreHarness::builder()
        .config_unreadable()
        .stored_token(TEST_TOKEN)
        .start();
    let view = sign_in_form(&harness);
    assert_eq!(view.site, "");
    assert_eq!(view.email, "");
    assert_eq!(view.error.as_deref(), Some(copy::SETTINGS_UNREADABLE));
    assert!(!view.site_marked);
    assert!(!view.token_marked);
    assert!(!view.checking);
    assert_eq!(message(&harness), None);
    assert_eq!(harness.jira.requests(), vec![]);
    assert_eq!(harness.keychain.calls(), vec![]);
    assert_eq!(harness.config.saves(), vec![]);
}

#[test]
fn a_sign_in_over_an_unreadable_file_rewrites_it() {
    let harness = CoreHarness::builder()
        .jira(zulu_world())
        .config_unreadable()
        .start();
    harness.sign_in();
    let saves = harness.config.saves();
    assert_eq!(saves.first().unwrap().last_project, None);
    let last = saves.last().unwrap();
    assert_eq!(last.last_project.as_deref(), Some("ALPHA"));
    assert_eq!(last.last_view, Some(View::Issues));
    let again = harness.relaunch();
    assert_eq!(header_key(&again).as_deref(), Some("ALPHA"));
}

fn refused_save() -> CoreHarness {
    let jira = FakeJira::mockup_world();
    let harness = CoreHarness::builder()
        .jira(jira.clone())
        .config(saved_config(None))
        .stored_token("T0")
        .config_unwritable()
        .start();
    jira.refuse_next(Call::Myself, 500);
    let harness = harness.relaunch();
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    harness.send(sign_in_intent(TEST_SITE, TEST_EMAIL, "T1"));
    harness
}

#[test]
fn an_unwritable_config_leaves_an_earlier_keychain_entry_in_place() {
    let harness = refused_save();
    let view = filled_sign_in(&harness);
    assert_eq!(view.error.as_deref(), Some(copy::CANNOT_SAVE_SETTINGS));
    assert!(!view.site_marked);
    assert!(!view.token_marked);
    assert_eq!(stored_token(&harness).as_deref(), Some("T0"));
    assert_eq!(count_of(&harness, StoreCall::Write), 0);
    assert_eq!(message(&harness), None);
}

#[test]
fn the_relaunch_after_a_failed_save_checks_the_earlier_entry() {
    let harness = refused_save().relaunch();
    let seen = harness.connector.seen();
    assert_eq!(seen.last().unwrap().2, "T0");
}

#[test]
fn an_unwritable_config_leaves_an_empty_keychain_empty() {
    let harness = CoreHarness::builder().config_unwritable().start();
    harness.sign_in();
    let view = filled_sign_in(&harness);
    assert_eq!(view.error.as_deref(), Some(copy::CANNOT_SAVE_SETTINGS));
    assert_eq!(stored_token(&harness), None);
    assert_eq!(harness.keychain.entries(), Vec::<String>::new());
    let _held = harness.jira.hold(Call::Myself);
    harness.sign_in();
    let view = sign_in_form(&harness);
    assert_eq!(view.error, None);
    assert!(view.checking);
}

#[test]
fn no_last_view_restores_the_saved_project_in_issues() {
    let config = Config {
        last_view: None,
        ..saved_config(Some("ZULU"))
    };
    let harness = CoreHarness::builder()
        .jira(zulu_world())
        .config(config)
        .stored_token(TEST_TOKEN)
        .start();
    assert_eq!(current_projects(&harness), ["ZULU"]);
    assert_eq!(header_key(&harness).as_deref(), Some("ZULU"));
    assert_eq!(issues_view(&harness).project_key, "ZULU");
    assert_eq!(message(&harness), None);
}

#[test]
fn no_last_project_opens_the_first_project() {
    let harness = relaunched(&zulu_world(), None);
    assert_eq!(current_projects(&harness), ["ALPHA"]);
    assert_eq!(header_key(&harness).as_deref(), Some("ALPHA"));
    assert_eq!(issues_view(&harness).project_key, "ALPHA");
    assert_eq!(message(&harness), None);
}

#[test]
fn a_second_press_while_the_removal_is_pending_sends_nothing() {
    let harness = signed_in();
    let held = harness.keychain.hold(StoreOp::Delete);
    harness.send(Intent::SignOut);
    assert!(main_view(&harness).signing_out);
    harness.send(Intent::SignOut);
    assert_eq!(count_of(&harness, StoreCall::Delete), 1);
    held.release();
    harness.settle();
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
}

#[test]
fn an_empty_keychain_counts_as_removed() {
    let harness = signed_in();
    CredentialStore::delete(&*harness.keychain).unwrap();
    assert_eq!(stored_token(&harness), None);
    assert!(matches!(harness.snapshot().screen, Screen::Main(_)));
    harness.send(Intent::SignOut);
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    assert_eq!(message(&harness), Some(signed_out_message()));
}

#[test]
fn an_unreadable_keychain_at_sign_out_is_a_refusal() {
    let harness = signed_in();
    harness.keychain.set_mode(KeychainMode::Unreadable);
    harness.send(Intent::SignOut);
    still_signed_in_with(&harness);
    assert_eq!(message(&harness), Some(refusal()));
}

fn still_signed_in_with(harness: &CoreHarness) {
    assert!(matches!(harness.snapshot().screen, Screen::Main(_)));
    assert!(!main_view(harness).signing_out);
}

#[test]
fn sign_out_works_once_the_keychain_allows_it() {
    let harness = signed_in();
    harness.keychain.set_mode(KeychainMode::RefusesDelete);
    harness.send(Intent::SignOut);
    assert_eq!(message(&harness), Some(refusal()));
    harness.keychain.set_mode(KeychainMode::Works);
    harness.send(Intent::SignOut);
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    assert_eq!(message(&harness), Some(signed_out_message()));
    assert_eq!(stored_token(&harness), None);
}

#[test]
fn a_refused_sign_out_lets_the_project_load_complete() {
    let jira = zulu_world();
    let held = jira.hold_where(Call::Projects, "startAt=100");
    let harness = CoreHarness::builder()
        .jira(jira)
        .keychain(KeychainMode::RefusesDelete)
        .start();
    harness.sign_in();
    harness.send(Intent::SignOut);
    assert_eq!(message(&harness), Some(refusal()));
    held.release();
    harness.settle();
    assert_eq!(
        project_pages(&harness),
        ["startAt=0", "startAt=100", "startAt=200"]
    );
    assert_eq!(project_keys(&harness).len(), 201);
}

fn refusing_session() -> CoreHarness {
    let harness = CoreHarness::builder()
        .keychain(KeychainMode::RefusesDelete)
        .start();
    harness.sign_in();
    harness
}

#[test]
fn a_refused_sign_out_keeps_the_status_change_and_its_read_back() {
    let harness = refusing_session();
    let key = open_first_issue(&harness);
    let before = pane_view(&harness).status;
    let held = harness.jira.hold(Call::RunTransition);
    pick_first_status(&harness, &key);
    harness.send(Intent::SignOut);
    assert_eq!(message(&harness), Some(refusal()));
    held.release();
    harness.settle();
    assert!(requested_calls_of(&harness, Call::ReadStatus) >= 1);
    let pane = pane_view(&harness);
    assert!(!pane.saving);
    assert_ne!(pane.status, before);
    let IssuesState::Rows { rows, .. } = issues_view(&harness).state else {
        panic!("expected rows");
    };
    let row = rows.iter().find(|row| row.key == key).unwrap();
    assert!(!row.saving);
    assert_eq!(row.status, pane.status);
}

fn requested_calls_of(harness: &CoreHarness, wanted: Call) -> usize {
    harness
        .jira
        .requests()
        .into_iter()
        .filter(|request| request.call == wanted)
        .count()
}

#[test]
fn a_refused_sign_out_keeps_a_failing_status_changes_message() {
    let harness = refusing_session();
    let key = open_first_issue(&harness);
    let held = harness.jira.hold(Call::RunTransition);
    harness.jira.refuse_next(Call::RunTransition, 500);
    pick_first_status(&harness, &key);
    harness.send(Intent::SignOut);
    assert_eq!(message(&harness), Some(refusal()));
    held.release();
    harness.settle();
    assert_eq!(
        message(&harness),
        Some(shown(
            &copy::change_refused(&key, &status_error(500)),
            MessageKind::Failure
        ))
    );
    assert!(!pane_view(&harness).saving);
}

#[test]
fn a_refused_sign_out_keeps_the_list_issue_and_transitions_reads() {
    let harness = refusing_session();
    let list = harness.jira.hold_on(Call::Search, "CASE1");
    harness.send(Intent::SelectProject {
        key: "CASE1".to_string(),
    });
    assert_eq!(issues_view(&harness).state, IssuesState::Loading);
    harness.send(Intent::SignOut);
    assert_eq!(message(&harness), Some(refusal()));
    list.release();
    harness.settle();
    assert!(matches!(
        issues_view(&harness).state,
        IssuesState::Rows { .. }
    ));
    let issue = harness.jira.hold(Call::ReadIssue);
    let transitions = harness.jira.hold(Call::Transitions);
    open_first_issue(&harness);
    assert_eq!(pane_view(&harness).body, PaneBody::Loading);
    harness.send(Intent::SignOut);
    issue.release();
    harness.settle();
    transitions.release();
    harness.settle();
    let PaneBody::Shown { picker, .. } = pane_view(&harness).body else {
        panic!("expected the issue to show");
    };
    assert!(matches!(picker, PickerView::Ready { .. }));
}

#[test]
fn the_refusal_replaces_a_status_change_failure_and_its_timer() {
    let harness = refusing_session();
    let key = open_first_issue(&harness);
    harness.jira.refuse_next(Call::RunTransition, 400);
    pick_first_status(&harness, &key);
    assert_eq!(message(&harness).unwrap().kind, MessageKind::Failure);
    harness.advance(Duration::from_millis(2000));
    harness.send(Intent::SignOut);
    assert_eq!(message(&harness), Some(refusal()));
    harness.advance(Duration::from_millis(2300));
    assert_eq!(message(&harness), Some(refusal()));
    harness.advance(Duration::from_millis(1800));
    assert_eq!(message(&harness), Some(refusal()));
    harness.advance(Duration::from_millis(100));
    assert_eq!(message(&harness), None);
}

#[test]
fn a_second_refusal_restarts_the_timer_with_one_copy() {
    let harness = refusing_session();
    harness.send(Intent::SignOut);
    harness.advance(Duration::from_millis(2000));
    harness.send(Intent::SignOut);
    assert_eq!(message(&harness), Some(refusal()));
    harness.advance(Duration::from_millis(4100));
    assert_eq!(message(&harness), Some(refusal()));
    harness.advance(Duration::from_millis(100));
    assert_eq!(message(&harness), None);
}

#[test]
fn a_successful_sign_out_dismisses_every_message() {
    let harness = signed_in();
    assert_eq!(message(&harness).unwrap().kind, MessageKind::Confirmation);
    harness.advance(Duration::from_millis(1000));
    harness.send(Intent::SignOut);
    assert_eq!(message(&harness), Some(signed_out_message()));
    harness.advance(Duration::from_millis(1700));
    assert_eq!(message(&harness), Some(signed_out_message()));
    harness.advance(Duration::from_millis(800));
    assert_eq!(message(&harness), Some(signed_out_message()));
    harness.advance(Duration::from_millis(100));
    assert_eq!(message(&harness), None);
}

fn arranged(case: &str) -> (CoreHarness, Vec<Held>) {
    let jira = FakeJira::mockup_world();
    let mut holds = Vec::new();
    match case {
        "projects loading" => holds.push(jira.hold(Call::Projects)),
        "project load failed" => jira.refuse_next(Call::Projects, 503),
        "no project" => scenarios::browses_nothing(&jira),
        "empty list" => scenarios::with_project_without_open_issues(&jira),
        _ => {}
    }
    let harness = CoreHarness::builder().jira(jira.clone()).start();
    harness.sign_in();
    match case {
        "issue list loading" => {
            holds.push(jira.hold_on(Call::Search, "CASE1"));
            harness.send(Intent::SelectProject {
                key: "CASE1".to_string(),
            });
        }
        "list error" => {
            jira.refuse_next(Call::Search, 500);
            harness.send(Intent::SelectProject {
                key: "CASE1".to_string(),
            });
        }
        "pane open" => {
            open_first_issue(&harness);
        }
        "pane read error" => {
            jira.refuse_next(Call::ReadIssue, 500);
            open_first_issue(&harness);
        }
        "picker error" => {
            jira.refuse_next(Call::Transitions, 500);
            open_first_issue(&harness);
        }
        "status change saving" => {
            let key = open_first_issue(&harness);
            holds.push(jira.hold(Call::RunTransition));
            pick_first_status(&harness, &key);
        }
        _ => {}
    }
    (harness, holds)
}

#[test]
fn sign_out_works_in_every_signed_in_state() {
    let cases = [
        "projects loading",
        "project load failed",
        "no project",
        "issue list loading",
        "list error",
        "empty list",
        "pane open",
        "pane read error",
        "picker error",
        "status change saving",
    ];
    for case in cases {
        let (harness, _holds) = arranged(case);
        assert!(
            matches!(harness.snapshot().screen, Screen::Main(_)),
            "{case}"
        );
        harness.send(Intent::SignOut);
        assert!(
            matches!(harness.snapshot().screen, Screen::SignIn(_)),
            "{case}"
        );
        assert_eq!(message(&harness), Some(signed_out_message()), "{case}");
        assert_eq!(harness.keychain.entries(), Vec::<String>::new(), "{case}");
    }
}

#[test]
fn a_successful_sign_out_requests_no_further_project_page() {
    let jira = zulu_world();
    let held = jira.hold_where(Call::Projects, "startAt=100");
    let harness = CoreHarness::builder().jira(jira).start();
    harness.sign_in();
    harness.send(Intent::SignOut);
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    let before = harness.jira.requests().len();
    held.release();
    harness.settle();
    assert_eq!(harness.jira.requests().len(), before);
    assert!(!project_pages(&harness).contains(&"startAt=200".to_string()));
}

#[test]
fn a_successful_sign_out_drops_the_read_back() {
    let harness = signed_in();
    let key = open_first_issue(&harness);
    let held = harness.jira.hold(Call::RunTransition);
    pick_first_status(&harness, &key);
    harness.send(Intent::SignOut);
    held.release();
    harness.settle();
    assert_eq!(requested_calls_of(&harness, Call::ReadStatus), 0);
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    assert_eq!(message(&harness), Some(signed_out_message()));
}

#[test]
fn a_read_started_in_the_busy_window_is_dropped_after_a_later_sign_in() {
    let jira = zulu_world();
    let harness = CoreHarness::builder().jira(jira.clone()).start();
    harness.sign_in();
    let delete = harness.keychain.hold(StoreOp::Delete);
    harness.send(Intent::SignOut);
    let search = jira.hold_on(Call::Search, "ZULU");
    harness.send(Intent::SelectProject {
        key: "ZULU".to_string(),
    });
    delete.release();
    harness.settle();
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    harness.sign_in();
    search.release();
    harness.settle();
    assert_eq!(issues_view(&harness).project_key, "ALPHA");
    assert_eq!(row_keys(&harness), ["ALPHA-2", "ALPHA-1"]);
    assert_ne!(
        message(&harness).map(|shown| shown.kind),
        Some(MessageKind::Failure)
    );
}

#[test]
fn a_later_sign_in_starts_clean() {
    let jira = zulu_world();
    let harness = CoreHarness::builder().jira(jira.clone()).start();
    harness.sign_in();
    open_first_issue(&harness);
    harness.send(Intent::SignOut);
    let projects = jira.hold(Call::Projects);
    let search = jira.hold_on(Call::Search, "ALPHA");
    harness.sign_in();
    let view = main_view(&harness);
    assert_eq!(view.projects, ProjectsView::Loading);
    assert_eq!(view.header, None);
    assert_eq!(view.pane, None);
    assert_eq!(view.issues, None);
    projects.release();
    harness.settle();
    let view = main_view(&harness);
    assert_eq!(view.pane, None);
    assert_eq!(view.issues.unwrap().state, IssuesState::Loading);
    search.release();
    harness.settle();
    let IssuesState::Rows { rows, .. } = issues_view(&harness).state else {
        panic!("expected rows");
    };
    assert!(rows.iter().all(|row| !row.selected));
}

#[test]
fn the_token_appears_in_no_file_or_message() {
    let harness = CoreHarness::builder()
        .keychain(KeychainMode::RefusesDelete)
        .start();
    harness.sign_in();
    let mut texts = vec![format!("{:?}", harness.snapshot())];
    let harness = harness.relaunch();
    texts.push(format!("{:?}", harness.snapshot()));
    harness.send(Intent::SignOut);
    texts.push(format!("{:?}", harness.snapshot()));
    harness.keychain.set_mode(KeychainMode::Works);
    harness.send(Intent::SignOut);
    texts.push(format!("{:?}", harness.snapshot()));
    texts.push(format!("{:?}", harness.config.saves()));
    texts.push(format!("{:?}", harness.config.current()));
    for text in texts {
        assert!(!text.contains(TEST_TOKEN), "{text}");
    }
}

#[test]
fn the_keychain_holds_only_the_last_verified_token() {
    let other = FakeJira::mockup_world();
    let harness = CoreHarness::builder().other_site("beta", other).start();
    harness.sign_in();
    assert_eq!(harness.keychain.entries(), [TEST_TOKEN]);
    harness.jira.fail_next(Call::Myself, JiraError::Unreachable);
    let harness = harness.relaunch();
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    harness.send(sign_in_intent("beta", TEST_EMAIL, "T2"));
    assert!(matches!(harness.snapshot().screen, Screen::Main(_)));
    assert_eq!(harness.keychain.entries(), ["T2"]);
    harness.send(Intent::SignOut);
    assert_eq!(harness.keychain.entries(), Vec::<String>::new());
}
