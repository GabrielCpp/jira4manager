#![allow(dead_code)]

use std::thread::sleep;
use std::time::{Duration, Instant};

use j4m_core::snapshot::{MessageView, PaneBody, PickerView, Screen, SignInView};
use j4m_core::test_support::{CoreHarness, HarnessBuilder, TEST_EMAIL, TEST_SITE, TEST_TOKEN};
use j4m_core::{Config, Intent, View, copy};
use jira_api::JiraError;
use jira_api::local_jira::{Call, FakeJira};

use crate::support::{pane_view, sign_in_view};

pub fn sign_in_intent(site: &str, email: &str, token: &str) -> Intent {
    Intent::SignIn {
        site: site.to_string(),
        email: email.to_string(),
        token: token.to_string(),
    }
}

pub fn saved_config(last_project: Option<&str>) -> Config {
    Config {
        site: TEST_SITE.to_string(),
        email: TEST_EMAIL.to_string(),
        last_project: last_project.map(str::to_string),
        last_view: last_project.map(|_| View::Issues),
        copy_folder: None,
        boards: std::collections::BTreeMap::new(),
    }
}

pub fn saved_builder(jira: &FakeJira, last_project: Option<&str>) -> HarnessBuilder {
    config_builder(jira, saved_config(last_project))
}

pub fn config_builder(jira: &FakeJira, config: Config) -> HarnessBuilder {
    CoreHarness::builder()
        .jira(jira.clone())
        .config(config)
        .stored_token(TEST_TOKEN)
}

pub fn relaunched(jira: &FakeJira, last_project: Option<&str>) -> CoreHarness {
    saved_builder(jira, last_project).start()
}

pub fn status_error(code: u16) -> JiraError {
    JiraError::status(code, Vec::new())
}

pub fn message(harness: &CoreHarness) -> Option<MessageView> {
    harness.snapshot().message
}

pub fn assert_idle_unmarked_and_silent(harness: &CoreHarness, view: &SignInView) {
    assert!(!view.site_marked);
    assert!(!view.token_marked);
    assert!(!view.checking);
    assert_eq!(message(harness), None);
    assert_eq!(harness.jira.requests(), vec![]);
}

pub fn stored_token(harness: &CoreHarness) -> Option<String> {
    harness.keychain.token()
}

pub fn filled_sign_in(harness: &CoreHarness) -> SignInView {
    let view = sign_in_view(harness);
    assert_eq!(view.site, TEST_SITE);
    assert_eq!(view.email, TEST_EMAIL);
    assert!(!view.checking);
    view
}

pub const SAVED_FORM: &str = "acme-labs";

pub fn saved_sign_in(harness: &CoreHarness) -> SignInView {
    let view = sign_in_view(harness);
    assert_eq!(view.site, SAVED_FORM);
    assert_eq!(view.email, TEST_EMAIL);
    assert!(!view.checking);
    view
}

pub fn assert_failed_check(view: &SignInView, error: &str, site_marked: bool) {
    assert_eq!(view.error.as_deref(), Some(error));
    assert_eq!(view.site_marked, site_marked);
    assert!(!view.token_marked);
    assert!(!view.checking);
}

pub fn requested_calls(harness: &CoreHarness) -> Vec<Call> {
    harness
        .jira
        .requests()
        .into_iter()
        .map(|request| request.call)
        .collect()
}

pub fn still_signed_in(harness: &CoreHarness) {
    assert!(matches!(harness.snapshot().screen, Screen::Main(_)));
    assert_eq!(stored_token(harness).as_deref(), Some(TEST_TOKEN));
}

pub fn pick_first_status(harness: &CoreHarness, key: &str) {
    let PaneBody::Shown {
        picker: PickerView::Ready { options, .. },
        ..
    } = pane_view(harness).body
    else {
        panic!("expected a ready picker");
    };
    harness.send(Intent::PickStatus {
        key: key.to_string(),
        status_id: options[0].status_id.clone(),
    });
}

pub fn wait_for_timer(harness: &CoreHarness, before: usize) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while harness.clock.sleeping() <= before && Instant::now() < deadline {
        sleep(Duration::from_millis(5));
    }
}

pub const FRESH_TOKEN: &str = "fresh-jira-token";

pub fn assert_revoked_screen(harness: &CoreHarness) -> SignInView {
    let view = sign_in_view(harness);
    assert_eq!(view.error.as_deref(), Some(copy::TOKEN_STOPPED));
    assert!(view.token_marked);
    assert!(!view.site_marked);
    assert!(!view.checking);
    assert_eq!(view.email, TEST_EMAIL);
    assert_eq!(message(harness), None);
    view
}

pub fn assert_token_removed_once(harness: &CoreHarness) {
    assert_eq!(harness.keychain.deletions(), vec![TEST_TOKEN.to_string()]);
    assert_eq!(stored_token(harness), None);
}
