#![allow(clippy::unwrap_used)]

use gpui::TestAppContext;
use j4m_core::copy;
use j4m_core::test_support::StoreOp;
use jira_api::local_jira::{Call, FakeJira};
use support::{EMAIL, Field, Setup, TOKEN, Ui};

mod support;

const SITE_FIELD: &str = "acme-labs";
const FRESH_TOKEN: &str = "fresh-jira-token";

fn revoked(cx: &mut TestAppContext) -> Ui<'_> {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.rig.jira.refuse_next_on(Call::Transitions, "CASE-3", 401);
    ui.open_issue("CASE-3");
    ui
}

fn assert_revoked_screen(ui: &mut Ui<'_>) {
    assert!(ui.has("sign-in-form"));
    assert!(!ui.has("sidebar-list"));
    assert!(!ui.has("issue-pane"));
    assert!(!ui.has("pane-error"));
    assert_eq!(ui.label("sign-in-error"), copy::TOKEN_STOPPED);
    assert!(ui.node("token").invalid);
    assert!(!ui.node("site").invalid);
    assert_eq!(ui.values(), [SITE_FIELD, EMAIL, ""]);
    assert_eq!(ui.message(), None);
}

#[gpui::test]
fn a_401_on_the_open_issue_shows_the_sign_in_screen_with_the_stopped_message(
    cx: &mut TestAppContext,
) {
    let mut ui = revoked(cx);
    assert_revoked_screen(&mut ui);
    assert_eq!(ui.rig.keychain.entries(), Vec::<String>::new());
}

#[gpui::test]
fn a_401_on_the_issue_list_shows_no_list_error(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::SearchOpen, 401);
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert_revoked_screen(&mut ui);
    assert!(!ui.has("issues-error"));
}

#[gpui::test]
fn the_revoked_screen_takes_a_new_token_and_signs_in_again(cx: &mut TestAppContext) {
    let mut ui = revoked(cx);
    ui.focus(Field::Token);
    ui.type_text(FRESH_TOKEN);
    assert_eq!(ui.value(Field::Token), FRESH_TOKEN);
    ui.click("sign-in");
    assert!(ui.has("sidebar-list"));
    assert!(!ui.has("sign-in-error"));
    assert_eq!(ui.rig.keychain.token().as_deref(), Some(FRESH_TOKEN));
}

#[gpui::test]
fn pressing_sign_in_on_the_revoked_screen_clears_the_stopped_message_and_the_mark(
    cx: &mut TestAppContext,
) {
    let mut ui = revoked(cx);
    ui.rig.jira.refuse_next(Call::Myself, 500);
    ui.fill(SITE_FIELD, EMAIL, TOKEN);
    ui.click("sign-in");
    assert_eq!(ui.label("sign-in-error"), copy::unverified(500));
    assert!(!ui.node("token").invalid);
    assert!(!ui.node("site").invalid);
}

#[gpui::test]
fn the_stopped_message_and_the_mark_are_gone_while_the_check_is_out(cx: &mut TestAppContext) {
    let mut ui = revoked(cx);
    let check = ui.rig.jira.hold(Call::Myself);
    ui.fill(SITE_FIELD, EMAIL, FRESH_TOKEN);
    ui.click("sign-in");
    assert!(ui.has("sign-in-form"));
    assert!(!ui.has("sign-in-error"));
    assert!(!ui.node("token").invalid);
    assert!(!ui.node("site").invalid);
    check.release();
    ui.settle();
    assert!(ui.has("sidebar-list"));
    assert_eq!(ui.rig.keychain.token().as_deref(), Some(FRESH_TOKEN));
}

#[gpui::test]
fn the_window_stays_live_while_the_removal_is_held_and_the_new_token_survives_it(
    cx: &mut TestAppContext,
) {
    let mut ui = Setup::new().hold_keychain(StoreOp::Delete).open(cx);
    ui.sign_in();
    ui.rig.jira.refuse_next_on(Call::Transitions, "CASE-3", 401);
    ui.open_issue("CASE-3");
    assert_revoked_screen(&mut ui);
    ui.focus(Field::Token);
    ui.type_text(FRESH_TOKEN);
    assert_eq!(ui.value(Field::Token), FRESH_TOKEN);
    ui.click("sign-in");
    assert!(ui.has("sidebar-list"));
    ui.rig.release_keychain();
    ui.settle();
    assert!(ui.has("sidebar-list"));
    assert_eq!(ui.rig.keychain.token().as_deref(), Some(FRESH_TOKEN));
}

#[gpui::test]
fn tab_walks_the_revoked_screen_in_the_sign_in_order(cx: &mut TestAppContext) {
    let mut ui = revoked(cx);
    let stops = ui.tab_stops(4);
    let expected: Vec<Option<String>> = ["site", "email", "token", "sign-in"]
        .iter()
        .map(|id| Some((*id).to_string()))
        .collect();
    assert_eq!(stops, expected);
}
