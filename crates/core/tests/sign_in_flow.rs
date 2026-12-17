#![allow(clippy::unwrap_used)]

use std::thread::{sleep, spawn};
use std::time::Duration;

use j4m_core::snapshot::{MessageKind, MessageView, Screen};
use j4m_core::test_support::{CoreHarness, KeychainMode, TEST_EMAIL, TEST_SITE, TEST_TOKEN};
use j4m_core::{CoreEvent, Intent, View, copy};
use jira_api::JiraError;
use jira_api::local_jira::{Call, FakeJira};
use session_support::{
    assert_failed_check, assert_idle_unmarked_and_silent, filled_sign_in, message, relaunched,
    requested_calls as calls, saved_config, saved_sign_in, sign_in_intent, status_error,
    stored_token, wait_for_timer,
};
use support::{main_view, project_keys, sign_in_view};

mod session_support;
mod support;

const SITE_HOST: &str = "acme-labs.atlassian.net";

#[test]
fn boot_without_a_saved_account_shows_an_empty_sign_in() {
    let harness = CoreHarness::builder().start();
    let view = sign_in_view(&harness);
    assert_eq!(view.site, "");
    assert_eq!(view.email, "");
    assert_eq!(view.error, None);
    assert_idle_unmarked_and_silent(&harness, &view);
    assert_eq!(harness.keychain.entries(), Vec::<String>::new());
}

#[test]
fn a_sign_in_waits_for_a_config_read_that_answers_late() {
    let first = CoreHarness::builder().start();
    let held = first.config.hold_load();
    let harness = first.relaunch();
    let release = spawn(move || {
        sleep(Duration::from_millis(500));
        held.release();
    });

    harness.sign_in();

    release.join().unwrap();
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::Main(_)));
    assert!(matches!(harness.snapshot().screen, Screen::Main(_)));
}

#[test]
fn the_token_link_goes_out_as_an_event() {
    let harness = CoreHarness::builder().start();
    harness.send(Intent::OpenTokenLink);
    let events = harness.events();
    assert_eq!(
        events,
        vec![CoreEvent::OpenUrl(copy::TOKEN_URL.to_string())]
    );
}

#[test]
fn a_blank_site_and_an_empty_email_are_named_together_and_keep_their_values() {
    let harness = CoreHarness::builder().start();
    harness.send(sign_in_intent("   ", "", TEST_TOKEN));
    let view = sign_in_view(&harness);
    assert_eq!(view.error.as_deref(), Some("Fill in the Site and Email."));
    assert_eq!(view.site, "   ");
    assert_eq!(view.email, "");
    assert!(!view.checking);
    assert!(!view.token_marked);
    assert_eq!(harness.jira.requests(), vec![]);
    assert_eq!(harness.connector.seen(), vec![]);
}

#[test]
fn an_empty_token_alone_is_named_and_keeps_site_and_email() {
    let harness = CoreHarness::builder().start();
    harness.send(sign_in_intent(TEST_SITE, TEST_EMAIL, ""));
    let view = filled_sign_in(&harness);
    assert_eq!(view.error.as_deref(), Some("Fill in the API token."));
    assert_eq!(harness.jira.requests(), vec![]);
}

#[test]
fn a_whitespace_token_counts_as_empty() {
    let harness = CoreHarness::builder().start();
    harness.send(sign_in_intent(TEST_SITE, TEST_EMAIL, "   "));
    let view = sign_in_view(&harness);
    assert_eq!(view.error.as_deref(), Some("Fill in the API token."));
    assert_eq!(harness.connector.seen(), vec![]);
}

#[test]
fn the_empty_field_message_clears_on_the_next_press_and_the_check_starts() {
    let harness = CoreHarness::builder().start();
    harness.send(sign_in_intent(TEST_SITE, "", TEST_TOKEN));
    assert!(sign_in_view(&harness).error.is_some());
    let held = harness.jira.hold(Call::Myself);
    harness.sign_in();
    let view = sign_in_view(&harness);
    assert_eq!(view.error, None);
    assert!(view.checking);
    assert_eq!(calls(&harness), vec![Call::Myself]);
    held.release();
    harness.settle();
    assert!(matches!(harness.snapshot().screen, Screen::Main(_)));
}

#[test]
fn a_second_sign_in_while_checking_sends_one_request_only() {
    let harness = CoreHarness::builder().start();
    let held = harness.jira.hold(Call::Myself);
    harness.send_without_settling(valid_sign_in());
    harness.send_without_settling(sign_in_intent(
        TEST_SITE,
        "other@acme-labs.test",
        TEST_TOKEN,
    ));
    harness.settle();
    let view = sign_in_view(&harness);
    assert!(view.checking);
    assert_eq!(view.email, TEST_EMAIL);
    assert_eq!(calls(&harness), vec![Call::Myself]);
    assert_eq!(harness.connector.seen().len(), 1);
    held.release();
    harness.settle();
    assert!(matches!(harness.snapshot().screen, Screen::Main(_)));
    assert_eq!(
        calls(&harness)
            .into_iter()
            .filter(|call| *call == Call::Myself)
            .count(),
        1
    );
}

fn valid_sign_in() -> Intent {
    sign_in_intent(TEST_SITE, TEST_EMAIL, TEST_TOKEN)
}

#[test]
fn the_site_is_normalised_before_it_reaches_the_connector() {
    let harness = CoreHarness::builder().start();
    harness.send(sign_in_intent(
        "  HTTPS://Acme-Labs.Atlassian.NET/ ",
        TEST_EMAIL,
        TEST_TOKEN,
    ));
    let seen = harness.connector.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].0, TEST_SITE);
    assert_eq!(harness.config.current().unwrap().site, TEST_SITE);
    assert_eq!(stored_token(&harness).as_deref(), Some(TEST_TOKEN));
}

#[test]
fn a_site_with_a_port_is_accepted_as_typed() {
    let harness = CoreHarness::builder().start();
    harness.send(sign_in_intent("https://host:8443", TEST_EMAIL, TEST_TOKEN));
    assert_eq!(harness.connector.seen()[0].0, "https://host:8443");
    assert!(matches!(harness.snapshot().screen, Screen::Main(_)));
}

#[test]
fn a_site_that_names_no_site_sends_no_request_and_marks_the_site() {
    let harness = CoreHarness::builder().start();
    for site in [
        "acme labs",
        "  Acme Labs ",
        "ftp://x",
        "http://acme-labs.atlassian.net",
        "1.2.3.4",
        "acme-labs:8080",
        "acme-labs.atlassian.net:0",
        "https://",
    ] {
        harness.send(sign_in_intent(site, TEST_EMAIL, TEST_TOKEN));
        let view = sign_in_view(&harness);
        assert_failed_check(&view, &copy::no_site_at(site.trim()), true);
        assert_eq!(view.site, site);
        assert_eq!(view.email, TEST_EMAIL);
        assert_eq!(harness.connector.seen(), vec![], "{site}");
        assert_eq!(harness.jira.requests(), vec![], "{site}");
    }
    assert_eq!(harness.config.saves(), vec![]);
    assert_eq!(harness.keychain.calls(), vec![]);
}

#[test]
fn a_site_holding_credentials_is_refused_without_echoing_them() {
    let harness = CoreHarness::builder().start();
    for site in [
        "https://me:secret@acme-labs.atlassian.net",
        "ftp://me:secret@acme-labs",
        "me:secret@acme-labs",
    ] {
        harness.send(sign_in_intent(site, TEST_EMAIL, TEST_TOKEN));
        let view = sign_in_view(&harness);
        assert_failed_check(&view, copy::NO_SITE_AT_THAT_ADDRESS, true);
        let error = view.error.unwrap();
        assert!(!error.contains("secret"), "{site}");
        assert!(!error.contains('@'), "{site}");
        assert_eq!(harness.connector.seen(), vec![], "{site}");
        assert_eq!(harness.jira.requests(), vec![], "{site}");
    }
    assert_eq!(harness.config.saves(), vec![]);
    assert_eq!(harness.keychain.calls(), vec![]);
}

#[test]
fn an_invalid_site_saves_nothing() {
    let harness = CoreHarness::builder().start();
    harness.send(sign_in_intent(
        "ftp://acme-labs.atlassian.net",
        TEST_EMAIL,
        TEST_TOKEN,
    ));
    let view = sign_in_view(&harness);
    assert_eq!(
        view.error.as_deref(),
        Some(copy::no_site_at("ftp://acme-labs.atlassian.net").as_str())
    );
    assert_eq!(view.site, "ftp://acme-labs.atlassian.net");
    assert_eq!(harness.config.current(), None);
    assert_eq!(harness.config.saves(), vec![]);
    assert_eq!(harness.keychain.calls(), vec![]);
}

#[test]
fn three_forms_of_one_site_sign_in_the_same_way_and_confirm_the_host() {
    for typed in [
        "acme-labs",
        "acme-labs.atlassian.net",
        "https://acme-labs.atlassian.net",
    ] {
        let harness = CoreHarness::builder().start();
        harness.send(sign_in_intent(typed, TEST_EMAIL, TEST_TOKEN));
        assert!(
            matches!(harness.snapshot().screen, Screen::Main(_)),
            "{typed}"
        );
        assert_eq!(harness.connector.seen()[0].0, TEST_SITE, "{typed}");
        assert_eq!(harness.config.current().unwrap().site, TEST_SITE, "{typed}");
        assert_eq!(
            message(&harness).unwrap().text,
            copy::signed_in(SITE_HOST, "Ana Ruiz"),
            "{typed}"
        );
        assert_eq!(main_view(&harness).issues.unwrap().project_key, "CASE");
    }
}

#[test]
fn an_empty_field_wins_over_a_bad_site_and_shows_no_site_mark() {
    let harness = CoreHarness::builder().start();
    harness.send(sign_in_intent("acme labs", TEST_EMAIL, ""));
    let view = sign_in_view(&harness);
    assert_eq!(view.error.as_deref(), Some("Fill in the API token."));
    assert!(!view.site_marked);
    assert!(!view.token_marked);
    assert_eq!(view.site, "acme labs");
    assert_eq!(harness.jira.requests(), vec![]);
}

#[test]
fn the_invalid_site_error_clears_on_the_next_press_and_never_survives_a_sign_out() {
    let harness = CoreHarness::builder().start();
    harness.send(sign_in_intent("acme labs", TEST_EMAIL, TEST_TOKEN));
    assert!(sign_in_view(&harness).site_marked);
    let held = harness.jira.hold(Call::Myself);
    harness.send(sign_in_intent("acme-labs", TEST_EMAIL, TEST_TOKEN));
    let view = sign_in_view(&harness);
    assert_eq!(view.error, None);
    assert!(!view.site_marked);
    assert!(view.checking);
    assert_eq!(calls(&harness), vec![Call::Myself]);
    held.release();
    harness.settle();
    assert!(matches!(harness.snapshot().screen, Screen::Main(_)));
    harness.send(Intent::SignOut);
    let after = saved_sign_in(&harness);
    assert_eq!(after.error, None);
    assert!(!after.site_marked);
    assert!(!after.token_marked);
}

#[test]
fn a_debug_environment_site_goes_through_the_same_reading() {
    let harness = CoreHarness::builder().debug_site("acme labs").start();
    let view = sign_in_view(&harness);
    assert_failed_check(&view, &copy::no_site_at("acme labs"), true);
    assert_eq!(view.site, "acme labs");
    assert_eq!(harness.jira.requests(), vec![]);

    let harness = CoreHarness::builder()
        .debug_site("https://me:secret@acme-labs.atlassian.net")
        .start();
    let view = sign_in_view(&harness);
    assert_failed_check(&view, copy::NO_SITE_AT_THAT_ADDRESS, true);
    assert_eq!(view.site, "");
    assert_eq!(harness.jira.requests(), vec![]);

    let harness = CoreHarness::builder()
        .debug_site("http://127.0.0.1:8123")
        .start();
    assert!(matches!(harness.snapshot().screen, Screen::Main(_)));
    assert_eq!(calls(&harness)[0], Call::Myself);
}

#[test]
fn sign_in_writes_the_account_and_the_token_and_lists_the_projects() {
    let harness = CoreHarness::builder().start();
    harness.sign_in();
    assert_eq!(stored_token(&harness).as_deref(), Some(TEST_TOKEN));
    assert_eq!(harness.config.saves()[0], saved_account_only());
    assert_eq!(
        project_keys(&harness),
        vec!["CASE", "CASE1", "OPS", "MULTI"]
    );
    let view = main_view(&harness);
    assert_eq!(view.issues.unwrap().project_key, "CASE");
    let calls = calls(&harness);
    assert_eq!(
        calls[..5],
        [
            Call::Myself,
            Call::Projects,
            Call::ProjectStatuses,
            Call::CreatableTypes,
            Call::SearchEpics,
        ]
    );
    assert_eq!(calls.len(), 6);
    assert!(calls[5..].contains(&Call::SearchOpen));
}

fn saved_account_only() -> j4m_core::Config {
    j4m_core::Config {
        site: TEST_SITE.to_string(),
        email: TEST_EMAIL.to_string(),
        last_project: None,
        last_view: None,
        copy_folder: None,
        boards: std::collections::BTreeMap::new(),
    }
}

#[test]
fn the_first_project_is_saved_only_after_its_reads_answer() {
    let harness = CoreHarness::builder().start();
    let held = harness.jira.hold(Call::ProjectStatuses);
    harness.sign_in();
    assert_eq!(harness.config.saves(), vec![saved_account_only()]);
    held.release();
    harness.settle();
    let saved = harness.config.current().unwrap();
    assert_eq!(saved.last_project.as_deref(), Some("CASE"));
    assert_eq!(saved.last_view, Some(View::Issues));
    assert_eq!(harness.config.saves().len(), 2);
}

#[test]
fn the_signed_in_confirmation_shows_for_2_6_seconds() {
    let harness = CoreHarness::builder().start();
    harness.sign_in();
    let shown = Some(MessageView {
        text: copy::signed_in(SITE_HOST, "Ana Ruiz"),
        kind: MessageKind::Confirmation,
        browse: None,
        browse_label: String::new(),
        dismiss: false,
        open: None,
    });
    assert_eq!(message(&harness), shown);
    harness.advance(Duration::from_millis(2500));
    assert_eq!(message(&harness), shown);
    harness.advance(Duration::from_millis(100));
    assert_eq!(message(&harness), None);
}

#[test]
fn the_saved_config_serialises_without_the_token() {
    let harness = CoreHarness::builder().start();
    harness.sign_in();
    let text = toml::to_string(&harness.config.current().unwrap()).unwrap();
    assert!(text.contains(TEST_SITE));
    assert!(text.contains(TEST_EMAIL));
    assert!(text.contains("CASE"));
    assert!(text.contains("Issues"));
    assert!(!text.contains(TEST_TOKEN));
    assert!(!text.to_lowercase().contains("token"));
}

#[test]
fn relaunch_and_a_project_switch_show_no_toast() {
    let harness = relaunched(&FakeJira::mockup_world(), Some("CASE"));
    assert_eq!(message(&harness), None);
    harness.send(Intent::SelectProject {
        key: "CASE1".to_string(),
    });
    assert_eq!(main_view(&harness).issues.unwrap().project_key, "CASE1");
    let toasts: Vec<MessageView> = harness
        .published()
        .into_iter()
        .filter_map(|snapshot| snapshot.message)
        .collect();
    assert_eq!(toasts, vec![]);
}

#[test]
fn a_rejected_token_marks_and_clears_the_token_and_stores_nothing() {
    let harness = CoreHarness::builder().start();
    harness.jira.revoke();
    harness.sign_in();
    let view = filled_sign_in(&harness);
    assert_eq!(view.error.as_deref(), Some(copy::REJECTED));
    assert!(view.token_marked);
    assert_eq!(view.token_reset, 1);
    assert_eq!(harness.keychain.calls(), vec![]);
    assert_eq!(harness.config.saves(), vec![]);
    assert_eq!(harness.config.current(), None);
}

#[test]
fn pressing_sign_in_again_clears_the_error_and_the_mark_while_the_check_runs() {
    let harness = CoreHarness::builder().start();
    harness.jira.revoke();
    harness.sign_in();
    let rejected = filled_sign_in(&harness);
    assert_eq!(rejected.error.as_deref(), Some(copy::REJECTED));
    assert!(rejected.token_marked);
    harness.jira.restore();
    let held = harness.jira.hold(Call::Myself);
    harness.sign_in();
    let view = sign_in_view(&harness);
    assert!(view.checking);
    assert!(!view.token_marked);
    assert_eq!(view.error, None);
    held.release();
    harness.settle();
    assert!(matches!(harness.snapshot().screen, Screen::Main(_)));
    harness.send(Intent::SignOut);
    let after = saved_sign_in(&harness);
    assert!(!after.token_marked);
    assert_eq!(after.error, None);
}

#[test]
fn a_status_the_check_cannot_verify_names_it_and_keeps_an_existing_entry() {
    let harness = CoreHarness::builder().stored_token("old-token").start();
    for status in [302, 403, 429, 500, 503] {
        harness.jira.refuse_next(Call::Myself, status);
        harness.sign_in();
        let view = filled_sign_in(&harness);
        assert_failed_check(&view, &copy::unverified(status), false);
        assert_eq!(view.token_reset, 0, "{status}");
        assert_eq!(harness.config.saves(), vec![], "{status}");
        assert_eq!(stored_token(&harness).as_deref(), Some("old-token"));
    }
}

#[test]
fn an_unknown_site_marks_the_site_and_names_the_address_typed() {
    let harness = CoreHarness::builder().stored_token("old-token").start();
    let failures = [
        JiraError::NoSuchHost,
        status_error(404),
        JiraError::Decode("not an account".to_string()),
    ];
    for failure in failures {
        harness.jira.fail_next(Call::Myself, failure.clone());
        harness.send(sign_in_intent(
            "Acme-Labs.Atlassian.net:8443",
            TEST_EMAIL,
            TEST_TOKEN,
        ));
        let view = sign_in_view(&harness);
        assert_failed_check(
            &view,
            &copy::no_site_at("acme-labs.atlassian.net:8443"),
            true,
        );
        assert_eq!(view.site, "Acme-Labs.Atlassian.net:8443");
        assert_eq!(view.email, TEST_EMAIL);
        assert_eq!(view.token_reset, 0, "{failure:?}");
        assert_eq!(harness.config.saves(), vec![]);
        assert_eq!(stored_token(&harness).as_deref(), Some("old-token"));
    }
}

#[test]
fn an_unreachable_site_marks_nothing_and_keeps_an_existing_entry() {
    let harness = CoreHarness::builder().stored_token("old-token").start();
    harness.jira.fail_next(Call::Myself, JiraError::Unreachable);
    harness.sign_in();
    let view = filled_sign_in(&harness);
    assert_failed_check(&view, copy::CANNOT_REACH_SITE, false);
    assert_eq!(view.token_reset, 0);
    assert_eq!(harness.config.saves(), vec![]);
    assert_eq!(stored_token(&harness).as_deref(), Some("old-token"));
}

#[test]
fn no_answer_for_30_seconds_at_sign_in_cannot_reach_the_site_and_keeps_an_existing_entry() {
    let harness = CoreHarness::builder().stored_token("old-token").start();
    let _held = harness.jira.hold(Call::Myself);
    let before = harness.clock.sleeping();
    harness.sign_in();
    assert!(sign_in_view(&harness).checking);
    wait_for_timer(&harness, before);
    harness.advance(copy::NO_ANSWER_TIME);
    let view = filled_sign_in(&harness);
    assert_failed_check(&view, copy::CANNOT_REACH_SITE, false);
    assert_eq!(harness.config.saves(), vec![]);
    assert_eq!(stored_token(&harness).as_deref(), Some("old-token"));
}

#[test]
fn at_most_one_mark_shows_and_each_press_clears_both() {
    let harness = CoreHarness::builder().start();
    harness.jira.revoke();
    harness.sign_in();
    assert!(sign_in_view(&harness).token_marked);

    harness.send(sign_in_intent("acme labs", TEST_EMAIL, TEST_TOKEN));
    let view = sign_in_view(&harness);
    assert!(view.site_marked);
    assert!(!view.token_marked);

    harness.sign_in();
    let view = sign_in_view(&harness);
    assert!(view.token_marked);
    assert!(!view.site_marked);

    harness.send(sign_in_intent("acme labs", TEST_EMAIL, TEST_TOKEN));
    assert!(sign_in_view(&harness).site_marked);
    harness.send(sign_in_intent(TEST_SITE, TEST_EMAIL, ""));
    let view = sign_in_view(&harness);
    assert!(!view.site_marked);
    assert!(!view.token_marked);
    assert_eq!(view.error.as_deref(), Some("Fill in the API token."));
}

#[test]
fn correcting_the_site_after_an_unknown_site_signs_in_without_a_restart() {
    let harness = CoreHarness::builder().start();
    harness.jira.fail_next(Call::Myself, JiraError::NoSuchHost);
    harness.send(sign_in_intent("acme-lab", TEST_EMAIL, TEST_TOKEN));
    let view = sign_in_view(&harness);
    assert_failed_check(&view, &copy::no_site_at("acme-lab.atlassian.net"), true);
    harness.send(sign_in_intent("acme-labs", TEST_EMAIL, TEST_TOKEN));
    assert!(matches!(harness.snapshot().screen, Screen::Main(_)));
    assert_eq!(main_view(&harness).issues.unwrap().project_key, "CASE");
    assert_eq!(stored_token(&harness).as_deref(), Some(TEST_TOKEN));
    harness.send(Intent::SignOut);
    let after = saved_sign_in(&harness);
    assert_eq!(after.error, None);
    assert!(!after.site_marked);
}

#[test]
fn no_failed_check_writes_the_config_or_the_keychain() {
    let harness = CoreHarness::builder()
        .config(saved_config(None))
        .stored_token("old-token")
        .start();
    harness.send(Intent::SignOut);
    let calls_before = harness.keychain.calls();
    let saves_before = harness.config.saves();
    for typed in ["acme labs", "https://me:secret@jira.example.com"] {
        harness.send(sign_in_intent(typed, TEST_EMAIL, TEST_TOKEN));
        assert!(sign_in_view(&harness).site_marked);
    }
    let failures = [
        JiraError::NoSuchHost,
        JiraError::Unreachable,
        status_error(503),
    ];
    for failure in failures {
        harness.jira.fail_next(Call::Myself, failure);
        harness.send(sign_in_intent("jira.example.com", TEST_EMAIL, TEST_TOKEN));
        assert!(sign_in_view(&harness).error.is_some());
    }
    harness.jira.revoke();
    harness.send(sign_in_intent("jira.example.com", TEST_EMAIL, TEST_TOKEN));
    assert!(sign_in_view(&harness).token_marked);
    assert_eq!(harness.keychain.calls(), calls_before);
    assert_eq!(harness.config.saves(), saves_before);
    let again = CoreHarness::builder()
        .config(harness.config.current().unwrap())
        .start();
    saved_sign_in(&again);
}

#[test]
fn a_keychain_that_cannot_store_ends_checking_and_writes_no_config() {
    let harness = CoreHarness::builder()
        .keychain(KeychainMode::Unavailable)
        .start();
    harness.sign_in();
    let view = filled_sign_in(&harness);
    assert_eq!(view.error.as_deref(), Some(copy::CANNOT_STORE));
    assert!(!view.token_marked);
    assert_eq!(harness.config.saves(), vec![]);
    assert_eq!(harness.config.current(), None);
    assert_eq!(harness.keychain.entries(), Vec::<String>::new());
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
}

#[test]
fn a_keychain_that_cannot_store_keeps_its_earlier_entry_and_the_earlier_config() {
    let earlier = j4m_core::Config {
        site: "https://old.atlassian.net".to_string(),
        email: "old@example.com".to_string(),
        last_project: Some("OLD".to_string()),
        last_view: Some(View::Issues),
        copy_folder: None,
        boards: std::collections::BTreeMap::new(),
    };
    let harness = CoreHarness::builder()
        .keychain(KeychainMode::Unavailable)
        .config(earlier.clone())
        .start();
    harness.keychain.put("T0");
    harness.sign_in();
    let view = filled_sign_in(&harness);
    assert_eq!(view.error.as_deref(), Some(copy::CANNOT_STORE));
    assert_eq!(harness.config.saves(), vec![]);
    assert_eq!(harness.config.current(), Some(earlier));
    assert_eq!(harness.keychain.entries(), ["T0"]);
}

#[test]
fn the_next_press_clears_the_store_error() {
    let harness = CoreHarness::builder()
        .keychain(KeychainMode::Unavailable)
        .start();
    harness.sign_in();
    assert!(sign_in_view(&harness).error.is_some());
    let held = harness.jira.hold(Call::Myself);
    harness.sign_in();
    let view = sign_in_view(&harness);
    assert_eq!(view.error, None);
    assert!(view.checking);
    harness.keychain.set_mode(KeychainMode::Works);
    held.release();
    harness.settle();
    assert!(matches!(harness.snapshot().screen, Screen::Main(_)));
    assert_eq!(stored_token(&harness).as_deref(), Some(TEST_TOKEN));
}
