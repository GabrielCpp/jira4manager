#![allow(clippy::unwrap_used)]

use gpui::TestAppContext;
use j4m_core::copy;
use j4m_core::test_support::{KeychainMode, StoreCall};
use jira_api::fake::{Call, FakeJira};
use support::{EMAIL, Field, SITE, Setup, Ui, account_site};

const SITE_FIELD: &str = "acme-labs";

mod support;

fn assert_form_kept(ui: &mut Ui<'_>) {
    assert!(ui.has("sign-in-form"));
    assert!(!ui.has("sidebar-list"));
    assert_eq!(ui.values(), [SITE_FIELD, EMAIL, ""]);
}

fn assert_failure_kept_token(ui: &mut Ui<'_>, error: &str) {
    assert_form_kept(ui);
    assert_eq!(ui.label("sign-in-error"), error);
    assert!(!ui.node("token").invalid);
    assert!(!ui.node("site").invalid);
    assert_eq!(ui.rig.keychain.entries(), 1);
}

#[gpui::test]
fn relaunch_restores_the_last_project(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::Myself);
    let mut ui = Setup::new()
        .jira(&fake)
        .saved_session(Some("CASE1"))
        .open(cx);
    assert!(ui.has("checking"));
    assert!(!ui.has("sign-in-form"));
    assert!(!ui.has("sidebar-list"));
    held.release();
    ui.settle();
    assert!(!ui.has("checking"));
    assert_eq!(ui.current_projects(), ["CASE1"]);
    assert_eq!(ui.rows(), ["CASE1-1"]);
    assert_eq!(ui.message(), None);
}

#[gpui::test]
fn relaunch_unknown_project_falls_back_to_the_first(cx: &mut TestAppContext) {
    let mut ui = Setup::new().saved_session(Some("GONE")).open(cx);
    assert_eq!(ui.current_projects(), ["CASE"]);
    assert_eq!(ui.message(), None);
}

#[gpui::test]
fn relaunch_rejected_token_is_deleted(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.revoke();
    let mut ui = Setup::new()
        .jira(&fake)
        .saved_session(Some("CASE"))
        .open(cx);
    assert_form_kept(&mut ui);
    assert_eq!(ui.label("sign-in-error"), copy::TOKEN_STOPPED);
    assert!(ui.node("token").invalid);
    assert_eq!(ui.rig.keychain.entries(), 0);
}

#[gpui::test]
fn relaunch_forbidden_keeps_the_token(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::Myself, 403);
    let mut ui = Setup::new()
        .jira(&fake)
        .saved_session(Some("CASE"))
        .open(cx);
    assert_failure_kept_token(&mut ui, &copy::unverified(403));
}

#[gpui::test]
fn relaunch_server_error_keeps_the_token(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::Myself, 500);
    let mut ui = Setup::new()
        .jira(&fake)
        .saved_session(Some("CASE"))
        .open(cx);
    assert_failure_kept_token(&mut ui, &copy::unverified(500));
}

#[gpui::test]
fn relaunch_no_answer_keeps_the_token(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let _held = fake.hold(Call::Myself);
    let mut ui = Setup::new()
        .jira(&fake)
        .saved_session(Some("CASE"))
        .open(cx);
    assert!(ui.has("checking"));
    ui.advance(copy::NO_ANSWER_TIME);
    assert_failure_kept_token(&mut ui, copy::CANNOT_REACH_SITE);
}

#[gpui::test]
fn relaunch_unknown_site_marks_the_site_and_keeps_the_token(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::Myself, 404);
    let mut ui = Setup::new()
        .jira(&fake)
        .saved_session(Some("CASE"))
        .open(cx);
    assert_form_kept(&mut ui);
    ui.assert_unknown_site("acme-labs.atlassian.net");
    assert_eq!(ui.rig.keychain.entries(), 1);
}

#[gpui::test]
fn relaunch_config_without_token_shows_the_form(cx: &mut TestAppContext) {
    let mut ui = Setup::new().saved_config_only().open(cx);
    assert_form_kept(&mut ui);
    assert_eq!(ui.message(), None);
    assert!(!ui.has("sign-in-error"));
    assert!(!ui.node("token").invalid);
    support::none(ui.rig.jira.requests());
}

#[gpui::test]
fn relaunch_unreadable_keychain_names_the_store(cx: &mut TestAppContext) {
    let mut ui = Setup::new()
        .keychain(KeychainMode::Unreadable)
        .saved_config_only()
        .open(cx);
    assert_form_kept(&mut ui);
    assert_eq!(ui.label("sign-in-error"), copy::CANNOT_READ);
    assert!(!ui.node("token").invalid);
    support::none(ui.rig.jira.requests());
    let calls = ui.rig.keychain.calls();
    assert!(calls.iter().all(|call| matches!(call, StoreCall::Read(..))));
}

#[gpui::test]
fn sign_out_returns_to_the_form_with_a_toast(cx: &mut TestAppContext) {
    let mut ui = Setup::new().saved_session(Some("CASE")).open(cx);
    assert_eq!(ui.current_projects(), ["CASE"]);
    ui.click("sign-out");
    assert_form_kept(&mut ui);
    assert_eq!(ui.message().as_deref(), Some(copy::SIGNED_OUT));
    assert_eq!(ui.rig.keychain.token_for(&account_site(), EMAIL), None);
    let saved = ui.rig.config.current().unwrap();
    assert_eq!(saved.email, EMAIL);
    assert_eq!(saved.site, SITE);
    assert_eq!(ui.value(Field::Site), SITE_FIELD);
    ui.advance(copy::CONFIRMATION_TIME);
    assert_eq!(ui.message(), None);
}

#[gpui::test]
fn sign_out_refused_stays_signed_in(cx: &mut TestAppContext) {
    let mut ui = Setup::new()
        .keychain(KeychainMode::RefusesDelete)
        .saved_session(Some("CASE"))
        .open(cx);
    ui.click("sign-out");
    assert!(ui.has("sidebar-list"));
    assert!(!ui.has("sign-in-form"));
    assert_eq!(ui.rig.keychain.entries(), 1);
    assert_eq!(ui.message().as_deref(), Some(copy::SIGN_OUT_REFUSED));
    ui.advance(copy::FAILURE_TIME);
    assert_eq!(ui.message(), None);
}
