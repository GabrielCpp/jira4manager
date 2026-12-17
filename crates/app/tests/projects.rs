#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use j4m_app::strings;
use j4m_core::copy;
use jira_api::JiraError;
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;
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
    scenario::with_projects(&fake, 150);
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
        .requests_of(Call::SearchOpen)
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
    scenario::browses_nothing(&fake);
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    assert_frame(&mut ui);
    support::none(ui.projects());
}

#[gpui::test]
fn projects_none_to_browse_sends_no_search(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenario::browses_nothing(&fake);
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    assert_eq!(ui.label("no-project"), copy::NO_PROJECT);
    support::none(ui.rig.requests_of(Call::SearchOpen));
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
    assert_eq!(ui.projects(), ["CASE", "CASE1", "OPS", "MULTI"]);
}

fn loading_everywhere(ui: &mut Ui<'_>) {
    assert_eq!(ui.label("projects-loading"), strings::LOADING_PROJECTS);
    assert_eq!(ui.label("main-loading"), strings::LOADING_PROJECTS);
    support::none(ui.projects());
    support::none(ui.header());
    for gone in [
        "projects-none",
        "projects-retry",
        "no-project",
        "projects-error",
    ] {
        assert!(!ui.has(gone), "{gone} shows while loading");
    }
}

fn no_progress(ui: &mut Ui<'_>) {
    assert!(!ui.has("projects-loading"));
    assert!(!ui.has("main-loading"));
}

fn mockup_headers() -> Vec<(String, String)> {
    vec![
        (
            "header-project".to_string(),
            "Case Portal CASE1".to_string(),
        ),
        ("header-view".to_string(), strings::ISSUES.to_string()),
        ("refresh".to_string(), copy::REFRESH.to_string()),
    ]
}

#[gpui::test]
fn projects_rows_show_name_and_key_with_the_first_current(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    assert_eq!(
        ui.project_labels(),
        [
            "Case Platform CASE",
            "Case Portal CASE1",
            "Operations OPS",
            "Squad Delivery MULTI"
        ]
    );
    assert_eq!(ui.projects(), ["CASE", "CASE1", "OPS", "MULTI"]);
    assert_eq!(ui.current_projects(), ["CASE"]);
    assert_eq!(
        ui.header(),
        [
            (
                "header-project".to_string(),
                "Case Platform CASE".to_string()
            ),
            ("header-view".to_string(), strings::ISSUES.to_string()),
            ("refresh".to_string(), copy::REFRESH.to_string()),
        ]
    );
}

#[gpui::test]
fn projects_relaunch_makes_the_saved_project_current(cx: &mut TestAppContext) {
    let mut ui = Setup::new().saved_session(Some("OPS")).open(cx);
    assert_eq!(ui.current_projects(), ["OPS"]);
    assert_eq!(ui.label("header-project"), "Operations OPS");
    ui.only_issues_of("OPS");
}

#[gpui::test]
fn projects_loading_shows_progress_in_both_places_and_keeps_input_live(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::Projects);
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    loading_everywhere(&mut ui);
    assert!(!ui.has("issue-list"));
    assert_eq!(
        ui.tab_stops(2),
        [Some("settings".to_string()), Some("sign-out".to_string())]
    );
    held.release();
    ui.settle();
}

#[gpui::test]
fn projects_progress_ends_when_the_last_page_arrives(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::Projects);
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    loading_everywhere(&mut ui);
    held.release();
    ui.settle();
    no_progress(&mut ui);
    assert_eq!(ui.projects(), ["CASE", "CASE1", "OPS", "MULTI"]);
}

#[gpui::test]
fn projects_progress_ends_when_jira_refuses(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::Projects);
    fake.refuse_next(Call::Projects, 503);
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    loading_everywhere(&mut ui);
    held.release();
    ui.settle();
    no_progress(&mut ui);
    assert!(ui.has("projects-list-error"));
}

#[gpui::test]
fn projects_progress_ends_when_nobody_answers_in_30_seconds(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::Projects);
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    loading_everywhere(&mut ui);
    ui.advance(copy::NO_ANSWER_TIME);
    no_progress(&mut ui);
    let text = ui.label("projects-error");
    assert!(text.contains(copy::COULD_NOT_REACH), "{text}");
    assert!(!text.contains("HTTP"), "{text}");
    assert_eq!(ui.label("projects-list-error"), text);
    held.release();
    ui.settle();
}

#[gpui::test]
fn projects_progress_ends_when_there_is_no_project(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenario::browses_nothing(&fake);
    let held = fake.hold(Call::Projects);
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    loading_everywhere(&mut ui);
    held.release();
    ui.settle();
    no_progress(&mut ui);
    assert!(ui.has("projects-none"));
}

#[gpui::test]
fn projects_a_503_shows_the_error_twice_and_one_try_again_in_the_sidebar(cx: &mut TestAppContext) {
    let mut ui = start_refused_projects_with(cx, 503);
    let text = copy::load_failed("projects", &http_error(503));
    assert_eq!(ui.label("projects-list-error"), text);
    assert_eq!(ui.label("projects-error"), text);
    assert_eq!(ui.ids_labelled(strings::TRY_AGAIN), ["projects-retry"]);
    assert!(
        ui.within("sidebar")
            .iter()
            .any(|node| node.id == "projects-retry")
    );
    support::none(ui.projects());
    support::none(ui.header());
    assert!(!ui.has("issue-list"));
    assert!(!ui.has("main-loading"));
    ui.click("sign-out");
    assert!(ui.has("sign-in-form"));
}

fn start_refused_projects_with(cx: &mut TestAppContext, status: u16) -> Ui<'_> {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::Projects, status);
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    ui
}

#[gpui::test]
fn projects_a_failure_on_a_later_page_shows_no_partial_list(cx: &mut TestAppContext) {
    let fake = scenario::alpha_to_zulu_world();
    let mut ui = Setup::new().jira(&fake).open(cx);
    let first_page = ui.rig.hold(Call::Projects);
    ui.sign_in();
    fake.refuse_next(Call::Projects, 500);
    first_page.release();
    ui.settle();
    let details: Vec<String> = ui
        .rig
        .requests_of(Call::Projects)
        .into_iter()
        .map(|request| request.detail)
        .collect();
    assert_eq!(details, ["startAt=0", "startAt=100"]);
    assert_eq!(
        ui.label("projects-list-error"),
        copy::load_failed("projects", &http_error(500))
    );
    support::none(ui.projects());
    assert!(ui.has("projects-retry"));
}

#[gpui::test]
fn projects_an_unreadable_answer_is_named_by_its_status(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.fail_next(Call::Projects, JiraError::Decode("garbled".to_string()));
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    assert_eq!(
        ui.label("projects-list-error"),
        "The projects could not be loaded (HTTP 200, Jira's answer could not be read)."
    );
}

#[gpui::test]
fn projects_try_again_restarts_at_the_first_page_and_fails_again_cleanly(cx: &mut TestAppContext) {
    let fake = scenario::alpha_to_zulu_world();
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.rig.jira.refuse_next(Call::Projects, 500);
    ui.sign_in();
    ui.rig.jira.clear_requests();
    let held = ui.rig.hold(Call::Projects);
    ui.rig.jira.refuse_next(Call::Projects, 500);
    ui.click("projects-retry");
    assert!(ui.has("projects-loading"));
    assert!(!ui.has("projects-list-error"));
    held.release();
    ui.settle();
    let details: Vec<String> = ui
        .rig
        .requests_of(Call::Projects)
        .into_iter()
        .map(|request| request.detail)
        .collect();
    assert_eq!(details, ["startAt=0"]);
    assert!(ui.has("projects-list-error"));
    assert_eq!(ui.ids_labelled(strings::TRY_AGAIN), ["projects-retry"]);
}

#[gpui::test]
fn projects_none_shows_the_sidebar_state_and_the_main_message(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenario::browses_nothing(&fake);
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    assert_eq!(ui.label("projects-none"), copy::NO_PROJECT);
    assert_eq!(ui.label("no-project"), copy::NO_PROJECT);
    support::none(ui.projects());
    support::none(ui.header());
    assert!(!ui.has("projects-retry"));
    support::none(ui.rig.requests_of(Call::SearchOpen));
}

#[gpui::test]
fn projects_the_current_mark_moves_on_select(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    assert_eq!(ui.current_projects(), ["CASE"]);
    ui.click("project-CASE1");
    assert_eq!(ui.current_projects(), ["CASE1"]);
    ui.click("project-OPS");
    assert_eq!(ui.current_projects(), ["OPS"]);
}

#[gpui::test]
fn projects_only_the_current_row_holds_view_entries_and_a_row_switches_the_project(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in(cx);
    let nodes: Vec<(String, Role)> = ui
        .within("sidebar")
        .into_iter()
        .map(|node| (node.id, node.role))
        .collect();
    let rows: Vec<&str> = nodes
        .iter()
        .filter(|(_, role)| *role == Role::ListItem)
        .map(|(id, _)| id.as_str())
        .collect();
    assert_eq!(
        rows,
        [
            "project-CASE",
            "project-CASE-issues",
            "project-CASE-epics",
            "project-CASE-board",
            "project-CASE1",
            "project-OPS",
            "project-MULTI"
        ]
    );
    for (id, _) in &nodes {
        assert!(
            id.starts_with("project-")
                || ["sidebar-list", "settings", "sign-out"].contains(&id.as_str()),
            "unexpected node {id}"
        );
    }
    assert_eq!(ui.ids_labelled("Board"), ["project-CASE-board"]);
    ui.click("project-OPS");
    ui.only_issues_of("OPS");
}

#[gpui::test]
fn projects_the_header_names_the_project_and_the_view_and_offers_refresh(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.click("project-CASE1");
    assert_eq!(ui.header(), mockup_headers());
}

#[gpui::test]
fn projects_an_unvisited_project_shows_progress_until_its_answer(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    let held = fake.hold_on(Call::ProjectStatuses, "CASE1");
    ui.click("project-CASE1");
    assert!(ui.has("issues-loading"));
    assert_eq!(ui.header(), mockup_headers());
    support::none(ui.rows());
    assert_eq!(ui.label("issues-indicator"), copy::REFRESHING);
    held.release();
    ui.settle();
    assert!(!ui.has("issues-loading"));
    assert_eq!(ui.rows(), ["CASE1-1"]);
}

#[gpui::test]
fn projects_a_visited_project_shows_earlier_rows_at_once_then_the_refresh(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    let earlier = ui.rows();
    ui.click("project-CASE1");
    let held = fake.hold_on(Call::ProjectStatuses, "CASE");
    fake.with_world(|world| {
        let initial = world.initial_status("CASE");
        world.add_issue("CASE", "Task", "Added meanwhile", initial, "Medium");
    });
    ui.click("project-CASE");
    assert_eq!(ui.rows(), earlier);
    assert!(!ui.has("issues-loading"));
    held.release();
    ui.settle();
    let refreshed = ui.rows();
    assert_eq!(refreshed.len(), earlier.len() + 1);
    assert!(earlier.iter().all(|key| refreshed.contains(key)));
}

#[gpui::test]
fn projects_a_failed_refresh_shows_the_banner_and_the_project_stays_visited(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    let earlier = ui.rows();
    ui.click("project-CASE1");
    let held = fake.hold_on(Call::SearchOpen, "CASE");
    fake.refuse_next_on(Call::SearchOpen, "CASE", 500);
    ui.click("project-CASE");
    assert_eq!(ui.rows(), earlier);
    assert!(!ui.has("issues-banner"));
    held.release();
    ui.settle();
    assert_eq!(ui.rows(), earlier);
    assert!(!ui.has("issues-error"));
    assert!(!ui.has("todo-error"));
    assert_eq!(
        ui.label("issues-banner"),
        copy::refresh_banner("Jira answered with 500 Internal Server Error")
    );
    assert!(ui.has("issues-retry"));
    ui.click("project-CASE1");
    let held = fake.hold_on(Call::SearchOpen, "CASE");
    ui.click("project-CASE");
    assert_eq!(ui.rows(), earlier);
    assert!(!ui.has("issues-loading"));
    held.release();
    ui.settle();
}

#[gpui::test]
fn projects_the_refresh_banner_keeps_try_again_inside_the_list(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    let key = ui.rows()[0].clone();
    ui.click("project-CASE1");
    fake.refuse_next_on(Call::SearchOpen, "CASE", 500);
    ui.click("project-CASE");

    for open in [false, true] {
        if open {
            ui.open_issue(&key);
        }
        for width in [1000., 1100., 1600.] {
            ui.resize(width, 800.);
            let right = if open {
                ui.bounds("issue-pane").left()
            } else {
                gpui::px(width)
            };
            let (banner, retry) = (ui.bounds("issues-banner"), ui.bounds("issues-retry"));
            assert!(banner.right() <= right, "{open} {width}: {banner:?}");
            assert!(
                retry.left() >= banner.left() && retry.right() <= banner.right(),
                "{open} {width}: {retry:?} outside {banner:?}"
            );
        }
    }
}

#[gpui::test]
fn projects_the_switch_journey_shows_each_projects_issues_under_its_header(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in(cx);
    let first = ui.rows();
    ui.only_issues_of("CASE");
    ui.click("project-CASE1");
    assert_eq!(ui.rows(), ["CASE1-1"]);
    assert_eq!(ui.header(), mockup_headers());
    ui.click("project-OPS");
    ui.only_issues_of("OPS");
    assert_eq!(ui.label("header-project"), "Operations OPS");
    ui.click("project-CASE");
    assert_eq!(ui.rows(), first);
    assert_eq!(ui.label("header-project"), "Case Platform CASE");
    assert_eq!(ui.search_targets(), ["CASE", "CASE1", "OPS", "CASE"]);
}

#[gpui::test]
fn projects_a_late_answer_never_shows_under_another_project(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    let held = fake.hold_on(Call::SearchOpen, "CASE1");
    ui.click("project-CASE1");
    ui.click("project-OPS");
    ui.only_issues_of("OPS");
    held.release();
    ui.settle();
    ui.only_issues_of("OPS");
    assert_eq!(ui.current_projects(), ["OPS"]);
    assert_eq!(ui.label("header-project"), "Operations OPS");
}

#[gpui::test]
fn projects_selecting_the_current_project_sends_nothing(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let rows = ui.rows();
    let before = ui.rig.jira.requests().len();
    ui.click("project-CASE");
    assert_eq!(ui.rig.jira.requests().len(), before);
    assert!(!ui.has("issues-loading"));
    assert_eq!(ui.rows(), rows);
}

#[gpui::test]
fn projects_two_hundred_and_one_are_listed_and_the_last_one_is_selectable(cx: &mut TestAppContext) {
    let fake = scenario::alpha_to_zulu_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    let keys = ui.projects();
    assert_eq!(keys.len(), 201);
    assert_eq!(keys.first().map(String::as_str), Some("ALPHA"));
    assert_eq!(keys.last().map(String::as_str), Some("ZULU"));
    let details: Vec<String> = ui
        .rig
        .requests_of(Call::Projects)
        .into_iter()
        .map(|request| request.detail)
        .collect();
    assert_eq!(details, ["startAt=0", "startAt=100", "startAt=200"]);
    ui.click("project-ZULU");
    ui.only_issues_of("ZULU");
    assert_eq!(ui.current_projects(), ["ZULU"]);
}

#[gpui::test]
fn projects_a_switch_sends_no_write_and_leaves_the_token_where_it_was(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.click("project-CASE1");
    ui.click("project-OPS");
    support::none(ui.rig.requests_of(Call::RunTransition));
    assert_eq!(ui.rig.keychain.entries().len(), 1);
}

#[gpui::test]
fn projects_rows_and_try_again_carry_a_role_a_label_and_an_id(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let rows = ui.project_rows();
    assert_eq!(rows.len(), 4);
    for (node, label) in rows.iter().zip([
        "Case Platform CASE",
        "Case Portal CASE1",
        "Operations OPS",
        "Squad Delivery MULTI",
    ]) {
        assert_eq!(node.label, label);
        assert!(node.id.starts_with("project-"));
    }
    ui.click("sign-out");
    ui.rig.jira.refuse_next(Call::Projects, 503);
    ui.sign_in();
    let retry = ui.node("projects-retry");
    assert_eq!(retry.role, Role::Button);
    assert_eq!(retry.label, strings::TRY_AGAIN);
}

#[gpui::test]
fn projects_signing_out_and_in_forgets_the_visited_projects(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("sign-out");
    let held = fake.hold(Call::ProjectStatuses);
    ui.sign_in();
    assert!(ui.has("issues-loading"));
    support::none(ui.rows());
    held.release();
    ui.settle();
}
