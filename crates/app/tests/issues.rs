#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{Role, TestAppContext};
use j4m_app::strings;
use j4m_core::copy;
use j4m_core::test_support::jira_with_open_issues;
use jira_api::JiraError;
use jira_api::local_jira::{Call, FakeGroup, FakeJira};
use jira_api::scenario;
use support::{Ui, none, some};

mod support;

fn failure_label(line: &str) -> String {
    format!("{}. {line}", copy::ISSUES_FAILED)
}

fn assert_only_progress(ui: &mut Ui<'_>) {
    assert!(ui.has("issues-loading"));
    for id in [
        "issues-empty",
        "issues-error",
        "issues-retry",
        "issues-banner",
        "progress-loading",
        "todo-loading",
        "todo-empty",
    ] {
        assert!(
            !ui.has(id),
            "{id} is on the screen beside the progress state"
        );
    }
    none(ui.rows());
}

fn assert_only_failure(ui: &mut Ui<'_>) {
    assert!(ui.has("issues-error"));
    assert!(ui.has("issues-retry"));
    for id in [
        "issues-loading",
        "issues-empty",
        "progress-loading",
        "todo-loading",
    ] {
        assert!(!ui.has(id), "{id} is on the screen beside the failure");
    }
    none(ui.rows());
}

#[gpui::test]
fn issues_first_page_lists_open_issues(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    assert_eq!(
        ui.rows(),
        [
            "CASE-2", "CASE-4", "CASE-8", "CASE-1", "CASE-5", "CASE-7", "CASE-3"
        ]
    );
    assert_eq!(
        ui.group_labels(),
        [
            "In progress, 3 issues, expanded",
            "To do, 4 issues, expanded"
        ]
    );
    assert_eq!(
        ui.groups(),
        ["group-in-progress-in-progress", "group-to-do-to-do"]
    );
    assert_eq!(
        ui.rows_in("group-in-progress-in-progress"),
        ["CASE-2", "CASE-4", "CASE-8"]
    );
    support::none(ui.selected_rows());
    assert!(!ui.has("issues-first-page"));
    assert!(!ui.has("issue-pane"));
    for id in [
        "issues-loading",
        "issues-empty",
        "issues-error",
        "progress-loading",
        "todo-loading",
    ] {
        assert!(!ui.has(id));
    }
}

#[gpui::test]
fn a_cut_off_group_shows_a_thousand_rows_with_load_more_and_never_the_cap_notice(
    cx: &mut TestAppContext,
) {
    let fake = jira_with_open_issues("CASE", 1500);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.await_rows(1000);
    assert_eq!(ui.loaded_rows().len(), 1000);
    ui.scroll_to_end();
    ui.await_has("progress-load-more");
    assert_eq!(ui.node("progress-load-more").role, Role::Button);
    assert!(!ui.has("issues-cap"));
    assert!(!ui.has("issues-first-page"));
    assert!(!ui.has("issues-loading"));
    assert!(!ui.has("issues-error"));
}

#[gpui::test]
fn issues_show_no_notice_when_all_pages_fit(cx: &mut TestAppContext) {
    let fake = jira_with_open_issues("CASE", 250);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.await_rows(250);
    assert_eq!(ui.loaded_rows().len(), 250);
    assert!(!ui.has("issues-cap"));
    assert!(!ui.has("issues-first-page"));
}

#[gpui::test]
fn a_later_page_failure_keeps_the_rows_and_offers_try_again_in_its_group(cx: &mut TestAppContext) {
    let fake = jira_with_open_issues("CASE", 250);
    let first = fake.hold(Call::Search);
    let mut ui = Ui::signed_in_with(cx, &fake);
    fake.refuse_next(Call::Search, 503);
    first.release();
    ui.await_rows(100);
    ui.scroll_to_end();
    assert_eq!(ui.loaded_rows().len(), 100);
    assert_eq!(
        ui.node("progress-page-retry").label,
        copy::try_again_name(copy::IN_PROGRESS_GROUP)
    );
    let end = ui.node("progress-end");
    assert_eq!(end.role, Role::Alert);
    assert_eq!(end.label, copy::page_not_loaded(100, Some(250)));
    assert!(!ui.has("issues-banner"));
    assert!(!ui.has("issues-error"));
    let held = fake.hold(Call::Search);
    ui.click("progress-page-retry");
    assert_eq!(ui.loaded_rows().len(), 100);
    held.release();
    ui.await_rows(250);
    assert_eq!(ui.loaded_rows().len(), 250);
    ui.scroll_to_end();
    assert!(!ui.has("progress-page-retry"));
    assert!(!ui.has("progress-end"));
    assert!(!ui.has("issues-banner"));
}

#[gpui::test]
fn issues_progress_shows_while_the_first_page_loads(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::Search);
    let to_do = fake.hold(Call::SearchToDo);
    let mut ui = Ui::signed_in_with(cx, &fake);
    let loading = ui.node("issues-loading");
    assert_eq!(loading.role, Role::Status);
    assert_eq!(loading.label, copy::loading_issues_in("Case Platform"));
    assert_only_progress(&mut ui);
    let mut ids: Vec<String> = ui
        .within("issues")
        .into_iter()
        .map(|node| node.id)
        .collect();
    ids.sort();
    assert_eq!(
        ids,
        [
            "issue-list",
            "issues-filter-hint",
            "issues-filter-text",
            "issues-filters",
            "issues-indicator",
            "issues-letter-issues-type-all",
            "issues-loading",
            "issues-new-issue",
            "issues-pill-assignee",
            "issues-pill-epic",
            "issues-pill-label",
            "issues-pill-priority",
            "issues-pill-status",
            "issues-show-done",
            "issues-type-all"
        ]
    );
    held.release();
    to_do.release();
    ui.settle();
    assert!(!ui.has("issues-loading"));
    assert_eq!(ui.rows().len(), 7);
}

#[gpui::test]
fn issues_window_handles_input_while_the_first_page_is_held(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::Search);
    let to_do = fake.hold(Call::SearchToDo);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CASE1");
    assert_eq!(
        ui.label("issues-loading"),
        copy::loading_issues_in("Case Portal")
    );
    ui.click("sign-out");
    assert!(ui.has("sign-in"));
    assert!(!ui.has("issues-loading"));
    drop(held);
    drop(to_do);
}

#[gpui::test]
fn issues_visited_project_shows_its_earlier_rows_at_once(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CASE1");
    let earlier = ui.rows();
    some(earlier.clone());
    let held = fake.hold(Call::Search);
    ui.click("project-CASE");
    assert_eq!(ui.rows().len(), 7);
    assert!(!ui.has("issues-loading"));
    assert!(!ui.has("issues-more"));
    drop(held);
}

#[gpui::test]
fn a_team_managed_issue_row_draws_no_priority_mark_while_a_company_row_still_does(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in(cx);
    assert!(ui.has("issue-CASE-2-priority"));
    ui.click("project-CASE1");
    ui.settle();
    let rows = ui.rows();
    assert!(rows.contains(&"CASE1-1".to_owned()), "{rows:?}");
    for key in &rows {
        assert!(!ui.has(&format!("issue-{key}-priority")), "{key}");
    }
}

#[gpui::test]
fn issues_per_project_states_survive_switches(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next_on(Call::ProjectStatuses, "CASE", 500);
    let held = fake.hold_on(Call::ProjectStatuses, "CASE1");
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert!(ui.has("issues-error"));
    ui.click("project-CASE1");
    assert!(ui.has("issues-loading"));
    assert!(!ui.has("issues-error"));
    ui.click("project-CASE");
    assert!(!ui.has("issues-loading"));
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
fn issues_empty_state_names_the_project_and_offers_new_issue(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenario::with_project_without_open_issues(&fake);
    let mut ui = Ui::signed_in_with(cx, &fake);
    let empty = ui.node("issues-empty");
    assert_eq!(empty.role, Role::Status);
    let heading = copy::no_open_issues_in("Case Platform");
    assert_eq!(empty.label, heading);
    assert_eq!(ui.label("issues-empty-heading"), heading);
    assert_eq!(ui.node("issues-empty-heading").role, Role::Heading);
    let buttons: Vec<_> = ui
        .by_role("issues", Role::Button)
        .into_iter()
        .filter(|node| {
            !node.id.starts_with("issues-type-")
                && !node.id.starts_with("issues-pill-")
                && node.id != "issues-new-issue"
        })
        .collect();
    assert_eq!(
        buttons
            .iter()
            .map(|node| node.id.as_str())
            .collect::<Vec<_>>(),
        ["issues-new"]
    );
    assert_eq!(buttons[0].label, copy::NEW_ISSUE);
    assert!(!buttons[0].disabled);
    for id in [
        "issues-loading",
        "issues-error",
        "issues-retry",
        "issues-more",
        "issues-banner",
    ] {
        assert!(!ui.has(id));
    }
    none(ui.rows());
    ui.click("project-CASE1");
    assert!(!ui.has("issues-empty"));
    some(ui.rows());
}

#[gpui::test]
fn issues_empty_state_gives_way_to_progress_on_a_refresh(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenario::with_project_without_open_issues(&fake);
    fake.refuse_next(Call::ProjectStatuses, 500);
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert!(ui.has("issues-error"));
    assert!(!ui.has("issues-empty"));
    let held = ui.rig.hold(Call::ProjectStatuses);
    ui.click("issues-retry");
    assert_only_progress(&mut ui);
    held.release();
    ui.settle();
    assert!(ui.has("issues-empty"));
    assert!(!ui.has("issues-loading"));
    assert!(!ui.has("issues-error"));
}

#[gpui::test]
fn issues_read_refusal_shows_the_status_line_and_try_again(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::ProjectStatuses, 503);
    let mut ui = Ui::signed_in_with(cx, &fake);
    let error = ui.node("issues-error");
    assert_eq!(error.role, Role::Alert);
    assert_eq!(
        error.label,
        failure_label("Jira answered with 503 Service Unavailable")
    );
    assert!(!error.label.contains(support::TOKEN));
    assert_eq!(ui.label("issues-retry"), strings::TRY_AGAIN);
    assert_eq!(ui.node("issues-retry").role, Role::Button);
    assert_only_failure(&mut ui);
}

#[gpui::test]
fn issues_read_without_a_status_shows_the_no_answer_line(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.fail_next(
        Call::ProjectStatuses,
        JiraError::Decode("not json".to_string()),
    );
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert_eq!(
        ui.label("issues-error"),
        failure_label(copy::ISSUES_NOT_REACHED)
    );
    assert!(!ui.label("issues-error").contains("HTTP"));
    assert_only_failure(&mut ui);
}

#[gpui::test]
fn issues_read_with_no_answer_for_30_seconds_shows_the_no_answer_line(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::ProjectStatuses);
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert!(ui.has("issues-loading"));
    ui.advance(Duration::from_secs(30));
    assert_eq!(
        ui.label("issues-error"),
        failure_label(copy::ISSUES_NOT_REACHED)
    );
    assert_only_failure(&mut ui);
    drop(held);
}

#[gpui::test]
fn issues_try_again_shows_only_the_progress_state_then_the_rows(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::ProjectStatuses, 503);
    let mut ui = Ui::signed_in_with(cx, &fake);
    let held = fake.hold(Call::ProjectStatuses);
    ui.click("issues-retry");
    assert_only_progress(&mut ui);
    held.release();
    ui.settle();
    assert_eq!(ui.rows().len(), 7);
    assert!(!ui.has("issues-error"));
    assert!(!ui.has("issues-loading"));
}

#[gpui::test]
fn issues_try_again_on_a_visited_project_keeps_its_earlier_rows(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CASE1");
    fake.refuse_next_on(Call::ProjectStatuses, "CASE", 500);
    ui.click("project-CASE");
    assert_eq!(
        ui.label("issues-banner"),
        copy::refresh_banner("Jira answered with 500 Internal Server Error")
    );
    assert_eq!(ui.rows().len(), 7);
    assert!(!ui.has("issues-error"));
    let held = fake.hold(Call::ProjectStatuses);
    fake.with_world(|world| {
        world.issues.retain(|issue| {
            issue.project != "CASE" || ["CASE-2", "CASE-4"].contains(&issue.key.as_str())
        });
    });
    ui.click("issues-retry");
    assert!(!ui.has("issues-banner"));
    assert_eq!(ui.rows().len(), 7);
    held.release();
    ui.settle();
    assert_eq!(
        ui.rows_in("group-in-progress-in-progress"),
        ["CASE-2", "CASE-4"]
    );
    assert_eq!(ui.rows(), ["CASE-2", "CASE-4"]);
    assert_eq!(ui.label("todo-empty"), copy::NO_TO_DO_ISSUES);
    assert!(!ui.has("issues-loading"));
    assert!(!ui.has("issues-banner"));
}

#[gpui::test]
fn issues_try_again_failure_replaces_the_earlier_failure_text(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::ProjectStatuses, 503);
    let mut ui = Ui::signed_in_with(cx, &fake);
    fake.refuse_next(Call::ProjectStatuses, 502);
    ui.click("issues-retry");
    let text = ui.label("issues-error");
    assert_eq!(text, failure_label("Jira answered with 502 Bad Gateway"));
    assert!(!text.contains("503"));
    let held = fake.hold(Call::ProjectStatuses);
    ui.click("issues-retry");
    assert_only_progress(&mut ui);
    ui.advance(Duration::from_secs(30));
    assert_eq!(
        ui.label("issues-error"),
        failure_label(copy::ISSUES_NOT_REACHED)
    );
    drop(held);
}

fn retry_from_the_keyboard(cx: &mut TestAppContext, key: &'static str) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::ProjectStatuses, 503);
    let mut ui = Ui::signed_in_with(cx, &fake);
    let retries: Vec<_> = ui
        .nodes()
        .into_iter()
        .filter(|node| node.id == "issues-retry")
        .collect();
    assert_eq!(retries.len(), 1);
    assert_eq!(retries[0].role, Role::Button);
    assert_eq!(retries[0].label, strings::TRY_AGAIN);
    let held = fake.hold(Call::ProjectStatuses);
    ui.tab_to("issues-retry");
    ui.activate(key);
    assert_only_progress(&mut ui);
    drop(held);
}

#[gpui::test]
fn issues_try_again_starts_from_the_enter_key(cx: &mut TestAppContext) {
    retry_from_the_keyboard(cx, "enter");
}

#[gpui::test]
fn issues_try_again_starts_from_the_space_key(cx: &mut TestAppContext) {
    retry_from_the_keyboard(cx, "space");
}

#[gpui::test]
fn issues_loading_more_line_shows_under_the_rows_until_the_last_page(cx: &mut TestAppContext) {
    let fake = jira_with_open_issues("CASE", 250);
    let second = fake.hold_group_page(FakeGroup::InProgress, "CASE", 2);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.await_rows(100);
    assert_eq!(ui.loaded_rows().len(), 100);
    ui.scroll_to_end();
    let more = ui.node("progress-loading");
    assert_eq!(more.role, Role::Status);
    assert_eq!(more.label, copy::LOADING_MORE_ISSUES);
    assert!(!ui.has("issues-loading"));
    assert!(!ui.has("issues-error"));
    second.release();
    ui.await_rows(250);
    ui.scroll_to_end();
    assert!(!ui.has("progress-loading"));
}

#[gpui::test]
fn issues_loading_more_line_ends_on_a_switch_and_on_sign_out(cx: &mut TestAppContext) {
    let fake = jira_with_open_issues("CASE", 250);
    let second = fake.hold_group_page(FakeGroup::InProgress, "CASE", 2);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.await_rows(100);
    ui.scroll_to_end();
    assert!(ui.has("progress-loading"));
    ui.click("project-CASE1");
    assert_eq!(ui.rows(), ["CASE1-1"]);
    assert!(!ui.has("progress-loading"));
    ui.click("sign-out");
    assert!(ui.has("sign-in"));
    assert!(!ui.has("progress-loading"));
    drop(second);
}

#[gpui::test]
fn issues_selection_pane_and_saving_mark_survive_the_loading_line(cx: &mut TestAppContext) {
    let fake = jira_with_open_issues("CASE", 250);
    let first = fake.hold(Call::Search);
    let mut ui = Ui::signed_in_with(cx, &fake);
    let second = fake.hold(Call::Search);
    first.release();
    ui.await_rows(100);
    let key = ui.rows()[0].clone();
    ui.open_issue(&key);
    let option = ui.option_names()[0].clone();
    let transition = fake.hold(Call::RunTransition);
    assert!(ui.pick(&option));
    ui.settle();
    assert!(ui.has(&format!("issue-{key}-saving")));
    second.release();
    ui.await_rows(250);
    assert!(!ui.has("issues-more"));
    assert_eq!(ui.selected_rows(), std::slice::from_ref(&key));
    assert!(ui.has("pane-saving"));
    assert!(ui.has(&format!("issue-{key}-saving")));
    drop(transition);
}

#[gpui::test]
fn issues_journey_walks_every_state(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenario::with_no_open_issues_in(&fake, "CASE1");
    fake.refuse_next_on(Call::ProjectStatuses, "OPS", 503);
    let slow = fake.hold_on(Call::ProjectStatuses, "CASE");
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert_only_progress(&mut ui);
    slow.release();
    ui.settle();
    assert_eq!(ui.rows().len(), 7);
    ui.click("project-CASE1");
    assert!(ui.has("issues-empty"));
    ui.click("project-OPS");
    assert_eq!(
        ui.label("issues-error"),
        failure_label("Jira answered with 503 Service Unavailable")
    );
    let retry = fake.hold_on(Call::ProjectStatuses, "OPS");
    ui.click("issues-retry");
    assert_only_progress(&mut ui);
    retry.release();
    ui.settle();
    some(ui.rows());
    assert!(!ui.has("issues-error"));
    assert!(!ui.has("issues-loading"));
}

#[gpui::test]
fn issues_error_label_after_a_refusal_never_holds_the_token(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::ProjectStatuses, 500);
    let mut ui = Ui::signed_in_with(cx, &fake);
    let label = ui.label("issues-error");
    assert!(!label.contains(support::TOKEN));
    assert!(label.contains("500 Internal Server Error"));
}
