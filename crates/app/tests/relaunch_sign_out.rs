#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::TestAppContext;
use j4m_app::strings;
use j4m_core::copy;
use j4m_core::test_support::{KeychainMode, StoreCall, StoreOp};
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;
use support::{EMAIL, Field, SITE, Setup, TOKEN, Ui, http_error};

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
    assert_eq!(ui.rig.keychain.entries().len(), 1);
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
    assert_eq!(ui.rig.keychain.entries(), Vec::<String>::new());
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
    assert_eq!(ui.rig.keychain.entries().len(), 1);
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
    assert!(calls.iter().all(|call| matches!(call, StoreCall::Read)));
}

#[gpui::test]
fn sign_out_returns_to_the_form_with_a_toast(cx: &mut TestAppContext) {
    let mut ui = Setup::new().saved_session(Some("CASE")).open(cx);
    assert_eq!(ui.current_projects(), ["CASE"]);
    ui.click("sign-out");
    assert_form_kept(&mut ui);
    assert_eq!(ui.message().as_deref(), Some(copy::SIGNED_OUT));
    assert_eq!(ui.rig.keychain.token(), None);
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
    assert_eq!(ui.rig.keychain.entries().len(), 1);
    assert_eq!(ui.message().as_deref(), Some(copy::SIGN_OUT_REFUSED));
    ui.advance(copy::FAILURE_TIME);
    assert_eq!(ui.message(), None);
}

fn assert_zulu_open(ui: &mut Ui<'_>) {
    assert!(!ui.has("sign-in-form"));
    assert_eq!(ui.current_projects(), ["ZULU"]);
    assert_eq!(
        ui.header(),
        [
            ("header-project".to_string(), "Zulu Unit ZULU".to_string()),
            ("header-view".to_string(), strings::ISSUES.to_string()),
            ("refresh".to_string(), copy::REFRESH.to_string()),
        ]
    );
    let mut rows = ui.rows();
    rows.sort();
    assert_eq!(rows, ["ZULU-1", "ZULU-2"]);
}

#[gpui::test]
fn the_restore_and_sign_out_journey_over_two_relaunches(cx: &mut TestAppContext) {
    let fake = scenario::alpha_to_zulu_world();
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    assert_eq!(ui.current_projects(), ["ALPHA"]);
    ui.click("project-ZULU");
    assert_zulu_open(&mut ui);

    let mut ui = ui.relaunch().open(cx);
    assert_zulu_open(&mut ui);
    assert_eq!(ui.message(), None);

    ui.click("sign-out");
    assert_eq!(ui.message().as_deref(), Some(copy::SIGNED_OUT));

    let mut ui = ui.relaunch().open(cx);
    assert!(ui.has("sign-in-form"));
    assert_eq!(ui.values(), [SITE_FIELD, EMAIL, ""]);
    assert_eq!(ui.message(), None);
    assert!(!ui.has("sign-in-error"));

    ui.set(Field::Token, TOKEN);
    ui.click("sign-in");
    assert!(!ui.has("sign-in-form"));
    assert_eq!(ui.current_projects(), ["ALPHA"]);
    assert_eq!(
        ui.message().as_deref(),
        Some(copy::signed_in("acme-labs.atlassian.net", "Ana Ruiz").as_str())
    );
    ui.only_issues_of("ALPHA");
}

#[gpui::test]
fn a_sign_in_outcome_replaces_checking_at_once(cx: &mut TestAppContext) {
    let mut ui = Setup::new()
        .saved_config_only()
        .hold_keychain(StoreOp::Read)
        .open(cx);
    assert!(ui.has("checking"));
    assert!(!ui.has("sign-in-form"));
    ui.rig.release_keychain();
    ui.settle();
    assert!(ui.has("sign-in-form"));
    assert!(!ui.has("checking"));
}

#[gpui::test]
fn nothing_of_the_first_project_shows_while_a_later_page_is_held(cx: &mut TestAppContext) {
    let fake = scenario::alpha_to_zulu_world();
    let held = fake.hold_where(Call::Projects, "startAt=200");
    let mut ui = Setup::new()
        .jira(&fake)
        .saved_session(Some("ZULU"))
        .open(cx);
    support::none(ui.header());
    support::none(ui.rows());
    support::none(ui.search_targets());
    held.release();
    ui.settle();
    assert_zulu_open(&mut ui);
    assert_eq!(ui.search_targets(), ["ZULU"]);
}

#[gpui::test]
fn try_again_after_a_failed_relaunch_load_restores_the_saved_project(cx: &mut TestAppContext) {
    let fake = scenario::alpha_to_zulu_world();
    fake.fail_where(Call::Projects, "startAt=100", http_error(503));
    let mut ui = Setup::new()
        .jira(&fake)
        .saved_session(Some("ZULU"))
        .open(cx);
    assert_eq!(
        ui.label("projects-list-error"),
        copy::load_failed("projects", &http_error(503))
    );
    assert_eq!(ui.ids_labelled(strings::TRY_AGAIN), ["projects-retry"]);
    ui.click("projects-retry");
    assert_zulu_open(&mut ui);
    assert_eq!(ui.message(), None);
    assert_eq!(
        ui.rig.config.current().unwrap().last_project.as_deref(),
        Some("ZULU")
    );
}

#[gpui::test]
fn the_no_session_screen_is_silent(cx: &mut TestAppContext) {
    let mut ui = Setup::new().stored_token(TOKEN).open(cx);
    assert!(ui.has("sign-in-form"));
    assert!(!ui.has("checking"));
    assert_eq!(ui.values(), ["", "", ""]);
    assert!(!ui.has("sign-in-error"));
    assert_eq!(ui.label("sign-in"), strings::SIGN_IN);
    assert_eq!(ui.message(), None);
    support::none(ui.rig.keychain.calls());
}

#[gpui::test]
fn the_settings_message_clears_at_the_press(cx: &mut TestAppContext) {
    let mut ui = Setup::new()
        .config_unreadable()
        .stored_token(TOKEN)
        .open(cx);
    assert_eq!(ui.label("sign-in-error"), copy::SETTINGS_UNREADABLE);
    assert!(!ui.node("token").invalid);
    assert!(!ui.node("site").invalid);
    let held = ui.rig.hold(Call::Myself);
    ui.fill_valid();
    ui.click("sign-in");
    assert!(!ui.has("sign-in-error"));
    held.release();
    ui.settle();
    assert!(!ui.has("sign-in-form"));
}

#[gpui::test]
fn the_save_failure_shows_on_the_form_with_the_fields_kept(cx: &mut TestAppContext) {
    let mut ui = Setup::new().config_unwritable().open(cx);
    ui.sign_in();
    assert!(ui.has("sign-in-form"));
    assert_eq!(ui.label("sign-in-error"), copy::CANNOT_SAVE_SETTINGS);
    assert_eq!(ui.values(), [SITE, EMAIL, TOKEN]);
    let button = ui.node("sign-in");
    assert!(!button.disabled);
    assert_eq!(button.label, strings::SIGN_IN);
    assert_eq!(ui.rig.keychain.entries(), Vec::<String>::new());
}

#[gpui::test]
fn sign_out_is_busy_while_the_window_stays_live(cx: &mut TestAppContext) {
    let fake = scenario::alpha_to_zulu_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    let held = ui.rig.hold_keychain(StoreOp::Delete);
    ui.click("sign-out");
    let button = ui.node("sign-out");
    assert!(button.disabled);
    assert_eq!(button.label, strings::SIGNING_OUT);

    ui.click("project-ZULU");
    assert_eq!(ui.current_projects(), ["ZULU"]);
    ui.open_issue("ZULU-1");
    assert!(ui.has("issue-pane"));
    ui.click("pane-close");
    assert!(!ui.has("issue-pane"));
    ui.open_issue("ZULU-1");
    let first = ui.option_names().into_iter().next().unwrap();
    assert!(ui.pick(&first));
    ui.settle();
    let sent = ui.rig.requests_of(Call::RunTransition);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].target, "ZULU-1");
    assert_eq!(ui.label("pane-status"), first);
    assert!(ui.has("issue-pane"));
    assert!(ui.node("sign-out").disabled);

    held.release();
    ui.settle();
    assert!(ui.has("sign-in-form"));
    assert!(!ui.has("sign-out"));
}

#[gpui::test]
fn a_refused_removal_keeps_the_session_and_shows_the_refusal_for_4_2_seconds(
    cx: &mut TestAppContext,
) {
    let fake = scenario::alpha_to_zulu_world();
    let mut ui = Setup::new()
        .jira(&fake)
        .keychain(KeychainMode::RefusesDelete)
        .saved_session(Some("ZULU"))
        .open(cx);
    ui.open_issue("ZULU-1");
    ui.click("sign-out");
    let button = ui.node("sign-out");
    assert!(!button.disabled);
    assert_eq!(button.label, strings::SIGN_OUT);
    assert_eq!(ui.current_projects(), ["ZULU"]);
    assert!(ui.has("issue-pane"));
    assert_eq!(ui.selected_rows(), ["ZULU-1"]);
    assert!(!ui.has("sign-in-form"));
    assert_eq!(ui.message().as_deref(), Some(copy::SIGN_OUT_REFUSED));

    ui.advance(Duration::from_millis(4100));
    assert_eq!(ui.message().as_deref(), Some(copy::SIGN_OUT_REFUSED));
    assert_ne!(ui.message().as_deref(), Some(copy::SIGNED_OUT));
    ui.advance(Duration::from_millis(100));
    assert_eq!(ui.message(), None);
    assert_eq!(ui.current_projects(), ["ZULU"]);
}

fn assert_sign_out_ready(ui: &mut Ui<'_>) {
    let button = ui.node("sign-out");
    assert!(!button.disabled);
    assert_eq!(button.label, strings::SIGN_OUT);
}

#[gpui::test]
fn the_sign_out_control_is_present_while_projects_load(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::Projects);
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    assert!(ui.has("projects-loading"));
    assert_sign_out_ready(&mut ui);
    held.release();
    ui.settle();
}

#[gpui::test]
fn the_sign_out_control_is_present_after_a_project_load_failure(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::Projects, 500);
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    assert!(ui.has("projects-retry"));
    assert_sign_out_ready(&mut ui);
}

#[gpui::test]
fn the_sign_out_control_is_present_with_no_project(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenario::browses_nothing(&fake);
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    assert!(ui.has("projects-none"));
    assert_sign_out_ready(&mut ui);
}

#[gpui::test]
fn the_sign_out_control_is_present_with_the_pane_open(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.open_issue("CASE-3");
    assert!(ui.has("issue-pane"));
    assert_sign_out_ready(&mut ui);
}

#[gpui::test]
fn site_b_shows_nothing_of_site_a_and_back(cx: &mut TestAppContext) {
    let site_a = scenario::alpha_to_zulu_world();
    let site_b = FakeJira::mockup_world();
    scenario::omega(&site_b);
    let mut ui = Setup::new()
        .jira(&site_a)
        .other_site("beta", &site_b)
        .open(cx);
    ui.sign_in();
    assert_eq!(ui.current_projects(), ["ALPHA"]);
    ui.click("sign-out");

    ui.fill("beta", EMAIL, "T2");
    ui.click("sign-in");
    assert_eq!(ui.projects(), ["OMEGA"]);
    assert_eq!(ui.rows(), ["OMEGA-1"]);
    ui.click("sign-out");

    ui.fill(SITE, EMAIL, TOKEN);
    ui.click("sign-in");
    assert!(!ui.projects().contains(&"OMEGA".to_string()));
    assert_eq!(ui.current_projects(), ["ALPHA"]);
    ui.only_issues_of("ALPHA");
}

#[gpui::test]
fn the_window_stays_live_while_the_relaunch_keychain_read_is_held(cx: &mut TestAppContext) {
    let mut ui = Setup::new()
        .saved_session(Some("CASE"))
        .hold_keychain(StoreOp::Read)
        .open(cx);
    assert!(ui.has("checking"));
    assert!(!ui.has("sign-in-form"));
    assert!(!ui.has("sidebar-list"));
    ui.press("tab");
    ui.redraw();
    assert!(ui.has("checking"));
    assert!(!ui.has("sign-in-form"));
    ui.rig.release_keychain();
    ui.settle();
    assert!(!ui.has("checking"));
    assert!(!ui.has("sign-in-form"));
    assert!(ui.has("sidebar-list"));
    assert_eq!(ui.current_projects(), ["CASE"]);
}
