#![allow(clippy::unwrap_used)]

use gpui::TestAppContext;
use j4m_app::strings;
use j4m_core::copy;
use jira_api::fake::{Call, FakeJira, scenarios};
use support::{Setup, Ui, http_error};

mod support;

fn assert_frame(ui: &mut Ui<'_>) {
    assert!(ui.has("sidebar-list"));
    assert_eq!(ui.label("sign-out"), strings::SIGN_OUT);
    support::none(ui.current_projects());
}

fn start_refused_projects(cx: &mut TestAppContext) -> Ui<'_> {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::Projects, 500);
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    ui
}

#[gpui::test]
fn projects_listed_in_jiras_order(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::with_projects(&fake, 150);
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    let expected: Vec<String> = (1..=150).map(|at| format!("P{at:03}")).collect();
    assert_eq!(ui.projects(), expected);
    let details: Vec<String> = ui
        .rig
        .requests_of(Call::Projects)
        .into_iter()
        .map(|request| request.detail)
        .collect();
    assert_eq!(details, ["startAt=0", "startAt=100"]);
    assert_eq!(ui.current_projects(), ["P001"]);
}

#[gpui::test]
fn projects_switch_closes_the_pane(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.open_issue("CASE-3");
    assert!(ui.has("issue-pane"));
    assert_eq!(ui.selected_rows(), ["CASE-3"]);
    ui.click("project-CASE1");
    assert!(!ui.has("issue-pane"));
    support::none(ui.selected_rows());
    assert_eq!(ui.current_projects(), ["CASE1"]);
    assert_eq!(ui.rows(), ["CASE1-1"]);
    let targets: Vec<String> = ui
        .rig
        .requests_of(Call::Search)
        .into_iter()
        .map(|request| request.target)
        .collect();
    assert_eq!(targets, ["CASE", "CASE1"]);
}

#[gpui::test]
fn projects_frame_shows_while_loading(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::Projects);
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    assert_frame(&mut ui);
    assert_eq!(ui.label("projects-loading"), strings::LOADING_PROJECTS);
    support::none(ui.projects());
    held.release();
    ui.settle();
    assert!(!ui.has("projects-loading"));
    assert_eq!(ui.current_projects(), ["CASE"]);
}

#[gpui::test]
fn projects_frame_shows_after_a_failure(cx: &mut TestAppContext) {
    let mut ui = start_refused_projects(cx);
    assert_frame(&mut ui);
    support::none(ui.projects());
    assert!(ui.has("projects-error"));
}

#[gpui::test]
fn projects_frame_shows_when_there_is_none(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::browses_nothing(&fake);
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    assert_frame(&mut ui);
    support::none(ui.projects());
}

#[gpui::test]
fn projects_none_to_browse_sends_no_search(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::browses_nothing(&fake);
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    assert_eq!(ui.label("no-project"), copy::NO_PROJECT);
    support::none(ui.rig.requests_of(Call::Search));
    assert!(!ui.has("issue-list"));
}

#[gpui::test]
fn projects_load_error_offers_try_again(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::Projects, 503);
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    assert_eq!(
        ui.label("projects-error"),
        copy::load_failed("projects", &http_error(503))
    );
    assert_eq!(ui.label("projects-retry"), strings::TRY_AGAIN);
    assert!(
        ui.rig
            .config
            .current()
            .is_some_and(|config| config.last_project.is_none())
    );
    let held = ui.rig.hold(Call::Projects);
    ui.click("projects-retry");
    assert!(ui.has("projects-loading"));
    assert!(!ui.has("projects-error"));
    held.release();
    ui.settle();
    assert!(!ui.has("projects-error"));
    assert_eq!(ui.projects(), ["CASE", "CASE1", "OPS"]);
}
