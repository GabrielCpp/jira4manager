#![allow(clippy::unwrap_used)]

use gpui::TestAppContext;
use j4m_app::strings;
use j4m_core::copy;
use jira_api::fake::{Call, FakeJira, scenarios};
use support::{Ui, http_error};

mod support;

#[gpui::test]
fn issues_first_page_lists_open_issues(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    assert_eq!(
        ui.rows(),
        [
            "CASE-2", "CASE-1", "CASE-5", "CASE-7", "CASE-3", "CASE-4", "CASE-8"
        ]
    );
    support::none(ui.selected_rows());
    assert!(!ui.has("issues-first-page"));
    assert!(!ui.has("issue-pane"));
}

#[gpui::test]
fn issues_first_100_line_shows_past_one_page(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::with_open_issues(&fake, "CASE", 101);
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert_eq!(ui.rows().len(), 100);
    assert_eq!(ui.label("issues-first-page"), copy::FIRST_100);
}

#[gpui::test]
fn issues_first_100_line_hides_at_exactly_one_page(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::with_open_issues(&fake, "CASE", 100);
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert_eq!(ui.rows().len(), 100);
    assert!(!ui.has("issues-first-page"));
}

#[gpui::test]
fn issues_progress_shows_while_the_first_page_loads(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::Search);
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert_eq!(ui.label("issues-loading"), strings::LOADING_ISSUES);
    assert!(!ui.has("issues-empty"));
    support::none(ui.rows());
    held.release();
    ui.settle();
    assert!(!ui.has("issues-loading"));
    assert_eq!(ui.rows().len(), 7);
}

#[gpui::test]
fn issues_per_project_states_survive_switches(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next_on(Call::Search, "CASE", 500);
    let held = fake.hold_on(Call::Search, "CASE1");
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert!(ui.has("issues-error"));
    ui.click("project-CASE1");
    assert!(ui.has("issues-loading"));
    assert!(!ui.has("issues-error"));
    ui.click("project-CASE");
    assert!(!ui.has("issues-loading"));
    assert!(!ui.has("issues-error"));
    assert_eq!(ui.rows().len(), 7);
    held.release();
    ui.settle();
    assert_eq!(ui.current_projects(), ["CASE"]);
    assert_eq!(ui.rows().len(), 7);
    assert_eq!(
        ui.rig
            .config
            .current()
            .and_then(|config| config.last_project)
            .as_deref(),
        Some("CASE")
    );
}

#[gpui::test]
fn issues_empty_state_replaces_progress(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::with_project_without_open_issues(&fake);
    fake.refuse_next(Call::Search, 500);
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert!(ui.has("issues-error"));
    assert!(!ui.has("issues-empty"));
    let held = ui.rig.hold(Call::Search);
    ui.click("issues-retry");
    assert!(ui.has("issues-loading"));
    assert!(!ui.has("issues-empty"));
    held.release();
    ui.settle();
    assert_eq!(ui.label("issues-empty"), copy::NO_OPEN_ISSUES);
    assert!(!ui.has("issues-loading"));
    assert!(!ui.has("issues-error"));
}

#[gpui::test]
fn issues_error_offers_try_again(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::Search, 500);
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert_eq!(
        ui.label("issues-error"),
        copy::load_failed("issues", &http_error(500))
    );
    assert_eq!(ui.label("issues-retry"), strings::TRY_AGAIN);
    support::none(ui.rows());
    let held = ui.rig.hold(Call::Search);
    ui.click("issues-retry");
    assert!(ui.has("issues-loading"));
    assert!(!ui.has("issues-error"));
    held.release();
    ui.settle();
    assert_eq!(ui.rows().len(), 7);
    assert!(!ui.has("issues-error"));
}
