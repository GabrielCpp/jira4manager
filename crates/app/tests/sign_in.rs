#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use j4m_app::a11y::{self, Node};
use j4m_app::strings;
use j4m_core::copy;
use j4m_core::test_support::KeychainMode;
use jira_api::JiraError;
use jira_api::local_jira::Call;
use support::{EMAIL, Field, SITE, Setup, TOKEN, Ui};

mod support;

#[gpui::test]
fn sign_in_first_launch(cx: &mut TestAppContext) {
    let mut ui = Setup::new().open(cx);
    assert!(ui.has("sign-in-form"));
    assert_eq!(ui.label("site"), strings::SITE);
    assert_eq!(ui.label("email"), strings::EMAIL);
    assert_eq!(ui.label("token"), strings::API_TOKEN);
    assert_eq!(ui.label("sign-in"), strings::SIGN_IN);
    assert_eq!(ui.label("token-link"), strings::TOKEN_LINK);
    assert_eq!(ui.label("token-expiry"), strings::TOKEN_EXPIRY_NOTE);
    assert_eq!(ui.label("site-hint"), strings::SITE_HINT);
    assert_eq!(ui.label("site-suffix"), strings::SITE_SUFFIX);
    assert_eq!(ui.placeholder(Field::Site), strings::SITE_PLACEHOLDER);
    assert!(!ui.node("site").invalid);
    assert!(!ui.node("sign-in").disabled);
    assert!(!ui.has("sign-in-error"));
    assert_eq!(ui.message(), None);
    assert_eq!(ui.values(), ["", "", ""]);
    support::none(ui.rig.jira.requests());
}

#[gpui::test]
fn sign_in_fields_show_their_label_above_the_box(cx: &mut TestAppContext) {
    let mut ui = Setup::new().open(cx);
    for id in ["site", "email", "token"] {
        let label = format!("{id}-label");
        assert!(ui.shown(&label), "{id} draws no label");
        assert!(
            ui.bounds(&label).bottom() <= ui.bounds(id).top(),
            "{id} label is not above its box"
        );
    }
}

#[gpui::test]
fn sign_in_controls_carry_ids(cx: &mut TestAppContext) {
    let mut ui = Setup::new().open(cx);
    assert_eq!(ui.node("site").role, Role::TextInput);
    assert_eq!(ui.node("email").role, Role::TextInput);
    assert_eq!(ui.node("token").role, Role::PasswordInput);
    assert_eq!(ui.node("sign-in").role, Role::Button);
    let link = ui.node("token-link");
    assert_eq!(link.role, Role::Link);
    assert_eq!(link.target.as_deref(), Some(copy::TOKEN_URL));
    ui.assert_unique_ids();
}

#[gpui::test]
#[should_panic(expected = "duplicate accessible id twin")]
fn sign_in_duplicate_id_panics(cx: &mut TestAppContext) {
    let ui = Setup::new().open(cx);
    ui.cx.update(|window, _| {
        a11y::begin_frame(window);
        a11y::register(Node::new("twin", Role::Button, "First"));
        a11y::register(Node::new("twin", Role::Button, "Second"));
    });
}

#[gpui::test]
fn sign_in_token_link_opens_the_token_page(cx: &mut TestAppContext) {
    let mut ui = Setup::new().open(cx);
    ui.fill(SITE, EMAIL, TOKEN);
    assert_eq!(ui.opened_url(), None);
    ui.click("token-link");
    assert_eq!(ui.opened_url().as_deref(), Some(copy::TOKEN_URL));
    assert_eq!(ui.values(), [SITE, EMAIL, TOKEN]);
    assert!(ui.has("sign-in-form"));
    support::none(ui.rig.jira.requests());
}

#[gpui::test]
fn sign_in_empty_fields_are_named(cx: &mut TestAppContext) {
    let mut ui = Setup::new().open(cx);
    ui.fill("   ", "", TOKEN);
    ui.click("sign-in");
    assert_eq!(
        ui.label("sign-in-error"),
        copy::empty_fields(&["Site", "Email"])
    );
    assert_eq!(ui.node("sign-in-error").role, Role::Alert);
    assert_eq!(ui.values(), ["   ", "", TOKEN]);
    support::none(ui.rig.jira.requests());
    ui.fill(SITE, EMAIL, "");
    ui.click("sign-in");
    assert_eq!(ui.label("sign-in-error"), "Fill in the API token.");
    support::none(ui.rig.jira.requests());
}

#[gpui::test]
fn sign_in_empty_field_message_clears_on_the_next_press(cx: &mut TestAppContext) {
    let mut ui = Setup::new().open(cx);
    ui.click("sign-in");
    assert!(ui.has("sign-in-error"));
    let held = ui.rig.hold(Call::Myself);
    ui.fill_valid();
    ui.click("sign-in");
    assert!(!ui.has("sign-in-error"));
    assert_eq!(ui.label("sign-in"), strings::SIGN_IN_CHECKING);
    assert!(ui.node("sign-in").disabled);
    held.release();
}

#[gpui::test]
fn sign_in_invalid_site_names_the_typed_site_and_marks_it(cx: &mut TestAppContext) {
    let mut ui = Setup::new().open(cx);
    let typed = "ftp://acme-labs.atlassian.net";
    ui.fill(typed, EMAIL, TOKEN);
    ui.click("sign-in");
    assert_eq!(ui.label("sign-in-error"), copy::no_site_at(typed));
    assert!(ui.node("site").invalid);
    assert!(!ui.node("token").invalid);
    assert_eq!(ui.value(Field::Site), typed);
    support::none(ui.rig.jira.requests());
    assert!(ui.rig.config.current().is_none());
}

#[gpui::test]
fn sign_in_site_suffix_follows_what_is_typed(cx: &mut TestAppContext) {
    let mut ui = Setup::new().open(cx);
    assert!(ui.has("site-suffix"));
    ui.focus(Field::Site);
    ui.type_text("acme-labs");
    assert!(ui.has("site-suffix"));
    assert_eq!(ui.value(Field::Site), "acme-labs");
    ui.type_text(".atlassian.net");
    assert!(!ui.has("site-suffix"));
    ui.set(Field::Site, "https://acme-labs.atlassian.net");
    ui.settle();
    assert!(!ui.has("site-suffix"));
    ui.set(Field::Site, "acme-labs");
    ui.settle();
    assert!(ui.has("site-suffix"));
    assert!(ui.has("site-hint"));
}

#[gpui::test]
fn sign_in_unknown_site_marks_the_site_and_not_the_token(cx: &mut TestAppContext) {
    let mut ui = Setup::new().open(cx);
    ui.rig.jira.refuse_next(Call::Myself, 404);
    ui.fill("acme-labs", EMAIL, TOKEN);
    ui.click("sign-in");
    ui.assert_unknown_site("acme-labs.atlassian.net");
    assert_eq!(ui.value(Field::Site), "acme-labs");
    assert!(!ui.node("sign-in").disabled);
}

#[gpui::test]
fn sign_in_no_such_host_is_an_unknown_site(cx: &mut TestAppContext) {
    let mut ui = Setup::new().open(cx);
    ui.rig.jira.fail_next(Call::Myself, JiraError::NoSuchHost);
    ui.sign_in();
    ui.assert_unknown_site("acme-labs.atlassian.net");
}

#[gpui::test]
fn sign_in_marks_one_field_at_a_time(cx: &mut TestAppContext) {
    let mut ui = Setup::new().open(cx);
    ui.rig.jira.refuse_next(Call::Myself, 401);
    ui.sign_in();
    assert!(ui.node("token").invalid);
    assert!(!ui.node("site").invalid);
    ui.rig.jira.refuse_next(Call::Myself, 404);
    ui.sign_in();
    assert!(ui.node("site").invalid);
    assert!(!ui.node("token").invalid);
    ui.rig.jira.refuse_next(Call::Myself, 500);
    ui.sign_in();
    assert!(!ui.node("site").invalid);
    assert!(!ui.node("token").invalid);
}

#[gpui::test]
fn sign_in_checking_blocks_a_second_request(cx: &mut TestAppContext) {
    let mut ui = Setup::new().open(cx);
    let held = ui.rig.hold(Call::Myself);
    ui.fill_valid();
    ui.click("sign-in");
    ui.focus(Field::Token);
    ui.press("enter");
    assert_eq!(ui.rig.requests_of(Call::Myself).len(), 1);
    assert_eq!(ui.label("sign-in"), strings::SIGN_IN_CHECKING);
    assert!(ui.node("sign-in").disabled);
    ui.type_text("x");
    assert_eq!(ui.value(Field::Token), format!("{TOKEN}x"));
    assert_eq!(ui.rig.requests_of(Call::Myself).len(), 1);
    held.release();
}

#[gpui::test]
fn sign_in_rejected_marks_and_clears_the_token(cx: &mut TestAppContext) {
    let mut ui = Setup::new().open(cx);
    ui.rig.jira.revoke();
    ui.sign_in();
    assert_eq!(ui.label("sign-in-error"), copy::REJECTED);
    assert!(ui.node("token").invalid);
    assert!(!ui.node("site").invalid);
    assert_eq!(ui.values(), [SITE, EMAIL, ""]);
    assert_eq!(ui.label("sign-in"), strings::SIGN_IN);
    assert!(!ui.node("sign-in").disabled);
    assert_eq!(ui.rig.keychain.entries(), Vec::<String>::new());
    assert!(ui.rig.config.current().is_none());
}

#[gpui::test]
fn sign_in_other_failures_say_what_jira_answered(cx: &mut TestAppContext) {
    let mut ui = Setup::new().open(cx);
    ui.rig.keychain.put("kept");
    for status in [403, 500] {
        ui.rig.jira.refuse_next(Call::Myself, status);
        ui.sign_in();
        assert_eq!(ui.label("sign-in-error"), copy::unverified(status));
        assert!(!ui.node("token").invalid);
        assert!(!ui.node("site").invalid);
        assert!(!ui.node("sign-in").disabled);
    }
    let held = ui.rig.hold(Call::Myself);
    ui.sign_in();
    assert_eq!(ui.label("sign-in"), strings::SIGN_IN_CHECKING);
    ui.advance(copy::NO_ANSWER_TIME);
    assert_eq!(ui.label("sign-in-error"), copy::CANNOT_REACH_SITE);
    assert!(!ui.node("token").invalid);
    assert!(!ui.node("site").invalid);
    assert!(!ui.node("sign-in").disabled);
    assert_eq!(ui.rig.keychain.entries().len(), 1);
    assert!(ui.rig.config.current().is_none());
    held.release();
}

#[gpui::test]
fn sign_in_keychain_unavailable_names_the_store(cx: &mut TestAppContext) {
    let mut ui = Setup::new().keychain(KeychainMode::Unavailable).open(cx);
    ui.sign_in();
    assert_eq!(ui.label("sign-in-error"), copy::CANNOT_STORE);
    assert!(ui.rig.config.current().is_none());
    assert_eq!(ui.rig.config.saves(), vec![]);
    let held = ui.rig.hold(Call::Myself);
    ui.click("sign-in");
    assert!(!ui.has("sign-in-error"));
    held.release();
}

#[gpui::test]
fn sign_in_tab_order_ends_on_the_token_link(cx: &mut TestAppContext) {
    let mut ui = Setup::new().open(cx);
    ui.fill_valid();
    ui.focus(Field::Site);
    assert_eq!(
        ui.tab_stops(4),
        [
            Some("email".to_string()),
            Some("token".to_string()),
            Some("sign-in".to_string()),
            Some("token-link".to_string()),
        ]
    );
    let held = ui.rig.hold(Call::Myself);
    ui.activate("enter");
    assert_eq!(ui.opened_url().as_deref(), Some(copy::TOKEN_URL));
    assert_eq!(ui.rig.requests_of(Call::Myself).len(), 0);
    ui.tab_to("sign-in");
    ui.activate("enter");
    assert_eq!(ui.rig.requests_of(Call::Myself).len(), 1);
    held.release();
}

#[gpui::test]
fn sign_in_enter_in_each_field_sends_the_form(cx: &mut TestAppContext) {
    let mut ui = Setup::new().open(cx);
    ui.fill_valid();
    for (at, field) in [Field::Site, Field::Email, Field::Token]
        .into_iter()
        .enumerate()
    {
        ui.rig.jira.refuse_next(Call::Myself, 500);
        ui.focus(field);
        ui.press("enter");
        assert_eq!(ui.rig.requests_of(Call::Myself).len(), at + 1);
    }
}

#[gpui::test]
fn sign_in_success_enters_the_main_screen(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    assert!(!ui.has("sign-in-form"));
    assert!(ui.has("sidebar-list"));
    assert_eq!(
        ui.message().as_deref(),
        Some(copy::signed_in("acme-labs.atlassian.net", "Ana Ruiz").as_str())
    );
}
