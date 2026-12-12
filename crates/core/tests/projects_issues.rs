#![allow(clippy::unwrap_used)]

use std::time::Duration;

use j4m_core::snapshot::{GroupFoot, GroupKind, IssuesState, ProjectsView, RowView};
use j4m_core::test_support::{CoreHarness, TEST_EMAIL, TEST_SITE, TEST_TOKEN};
use j4m_core::{Config, Intent, View, copy};
use jira_api::JiraError;
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;
use support::{
    current_projects, failed_group, group_foot, group_of, issue_states, issues_view, main_view,
    open_first_issue, other_row_keys, pane_view, project_keys, requests_to, retry_group, row_keys,
    select_project, showed_loading_more, signed_in_to, state_kinds,
};

mod support;

const NO_ANSWER: Duration = Duration::from_secs(30);

fn issues_state(harness: &CoreHarness) -> IssuesState {
    issues_view(harness).state
}

fn rows(harness: &CoreHarness) -> Vec<RowView> {
    match issues_state(harness) {
        IssuesState::Groups { groups, .. } => {
            groups.into_iter().flat_map(|group| group.rows).collect()
        }
        other => panic!("expected rows, got {other:?}"),
    }
}

fn banner_text(harness: &CoreHarness) -> Option<String> {
    match issues_state(harness) {
        IssuesState::Groups { banner, .. } | IssuesState::Empty { banner } => banner,
        other => panic!("expected a list, got {other:?}"),
    }
}

fn failed_text(harness: &CoreHarness) -> String {
    match issues_state(harness) {
        IssuesState::Failed(text) => text,
        other => panic!("expected a failed list, got {other:?}"),
    }
}

fn projects_failed_text(harness: &CoreHarness) -> String {
    match main_view(harness).projects {
        ProjectsView::Failed(text) => text,
        other => panic!("expected a failed project list, got {other:?}"),
    }
}

fn saved_project(harness: &CoreHarness) -> Option<String> {
    harness
        .config
        .current()
        .and_then(|config| config.last_project)
}

#[test]
fn the_sidebar_lists_every_project_in_the_order_jira_returned() {
    let fake = FakeJira::mockup_world();
    scenario::with_projects(&fake, 150);
    let harness = signed_in_to(&fake);
    let details: Vec<String> = requests_to(&fake, Call::Projects)
        .into_iter()
        .map(|request| request.detail)
        .collect();
    assert_eq!(details, ["startAt=0", "startAt=100"]);
    let ProjectsView::Loaded(entries) = main_view(&harness).projects else {
        panic!("expected loaded projects");
    };
    let names: Vec<String> = entries.iter().map(|entry| entry.name.clone()).collect();
    let mut by_bytes = names.clone();
    by_bytes.sort();
    assert_ne!(names, by_bytes);
    let expected: Vec<String> = (1..=150).map(|at| format!("P{at:03}")).collect();
    assert_eq!(project_keys(&harness), expected);
}

#[test]
fn selecting_a_project_closes_the_pane_and_loads_its_first_page() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to(&fake);
    let key = open_first_issue(&harness);
    assert_eq!(pane_view(&harness).key, key);
    assert!(rows(&harness).iter().any(|row| row.selected));
    harness.send(Intent::SelectProject {
        key: "CASE1".to_string(),
    });
    let main = main_view(&harness);
    assert!(main.pane.is_none());
    assert_eq!(current_projects(&harness), ["CASE1"]);
    assert_eq!(issues_view(&harness).project_key, "CASE1");
    assert_eq!(row_keys(&harness), ["CASE1-1"]);
    assert!(rows(&harness).iter().all(|row| !row.selected));
    let searches = requests_to(&fake, Call::Search);
    assert_eq!(searches.last().unwrap().target, "CASE1");
}

#[test]
fn a_project_switch_shows_no_toast() {
    let harness = CoreHarness::builder()
        .stored_token(TEST_TOKEN)
        .config(Config {
            site: TEST_SITE.to_string(),
            email: TEST_EMAIL.to_string(),
            last_project: Some("CASE".to_string()),
            last_view: Some(View::Issues),
            boards: std::collections::BTreeMap::new(),
        })
        .start();
    assert!(harness.snapshot().message.is_none());
    let _ = harness.published();
    harness.send(Intent::SelectProject {
        key: "CASE1".to_string(),
    });
    assert_eq!(issues_view(&harness).project_key, "CASE1");
    assert!(harness.snapshot().message.is_none());
    assert!(
        harness
            .published()
            .iter()
            .all(|snapshot| snapshot.message.is_none())
    );
}

#[test]
fn no_project_to_browse_sends_no_search() {
    let fake = FakeJira::mockup_world();
    scenario::browses_nothing(&fake);
    let harness = signed_in_to(&fake);
    let main = main_view(&harness);
    assert_eq!(main.projects, ProjectsView::NoProject);
    assert!(main.issues.is_none());
    assert!(main.pane.is_none());
    assert_eq!(requests_to(&fake, Call::Search).len(), 0);
    assert_eq!(requests_to(&fake, Call::CreatableTypes).len(), 0);
    assert_eq!(saved_project(&harness), None);
}

#[test]
fn a_refused_project_load_names_the_status_and_try_again_lists_the_projects() {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::Projects, 503);
    let harness = signed_in_to(&fake);
    assert!(projects_failed_text(&harness).contains("503"));
    assert!(main_view(&harness).issues.is_none());
    assert_eq!(saved_project(&harness), None);
    let held = fake.hold(Call::Projects);
    harness.send(Intent::RetryProjects);
    assert_eq!(main_view(&harness).projects, ProjectsView::Loading);
    held.release();
    harness.settle();
    assert_eq!(project_keys(&harness), ["CASE", "CASE1", "OPS", "MULTI"]);
    assert_eq!(saved_project(&harness).as_deref(), Some("CASE"));
}

#[test]
fn the_first_open_reads_the_types_then_searches_each_group_for_standard_issues() {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| {
        world.add_issue("CASE", "Epic", "Plan the quarter", "To Do", "High");
        world.add_issue("CASE", "Sub-task", "Write the checklist", "To Do", "High");
    });
    let harness = signed_in_to(&fake);
    let calls: Vec<(Call, String)> = fake
        .requests()
        .into_iter()
        .map(|request| (request.call, request.target))
        .collect();
    assert_eq!(
        calls[..5],
        [
            (Call::Myself, String::new()),
            (Call::Projects, String::new()),
            (Call::ProjectStatuses, "CASE".to_string()),
            (Call::CreatableTypes, "CASE".to_string()),
            (Call::SearchEpics, "CASE".to_string()),
        ]
    );
    assert_eq!(calls.len(), 7);
    assert!(calls[5..].contains(&(Call::Search, "CASE".to_string())));
    assert!(calls[5..].contains(&(Call::SearchToDo, "CASE".to_string())));
    let searches = requests_to(&fake, Call::Search);
    assert_eq!(
        searches[0].detail,
        "project = CASE AND statusCategory = \"In Progress\" AND issuetype in (10100, 10101, 10102) ORDER BY priority DESC, updated DESC"
    );
    assert_eq!(
        requests_to(&fake, Call::SearchToDo)[0].detail,
        "project = CASE AND statusCategory = \"To Do\" AND issuetype in (10100, 10101, 10102) ORDER BY priority DESC, updated DESC"
    );
    assert_eq!(
        row_keys(&harness),
        [
            "CASE-2", "CASE-4", "CASE-8", "CASE-1", "CASE-5", "CASE-7", "CASE-3"
        ]
    );
}

#[test]
fn progress_shows_while_the_reads_load_then_in_the_group_until_its_first_page_answers() {
    let fake = FakeJira::mockup_world();
    let reads = fake.hold_on(Call::ProjectStatuses, "CASE");
    let held = fake.hold_on(Call::Search, "CASE");
    let harness = signed_in_to(&fake);
    assert_eq!(issues_view(&harness).project_key, "CASE");
    assert_eq!(issues_state(&harness), IssuesState::Loading);
    reads.release();
    harness.settle();
    let in_progress = group_of(&harness, GroupKind::InProgress);
    assert_eq!(in_progress.rows, Vec::new());
    assert_eq!(in_progress.foot, Some(GroupFoot::Loading));
    assert_eq!(group_of(&harness, GroupKind::ToDo).rows.len(), 4);
    held.release();
    harness.settle();
    assert_eq!(rows(&harness).len(), 7);
    assert_eq!(group_foot(&harness, GroupKind::InProgress), None);
}

#[test]
fn each_project_keeps_its_own_state_across_switches() {
    let fake = FakeJira::mockup_world();
    fake.refuse_next_on(Call::Search, "CASE", 500);
    let held = fake.hold_on(Call::ProjectStatuses, "CASE1");
    let harness = signed_in_to(&fake);
    assert_eq!(
        group_foot(&harness, GroupKind::InProgress),
        Some(failed_group(
            "Jira answered with 500 Internal Server Error",
            GroupKind::InProgress
        ))
    );
    assert_eq!(saved_project(&harness).as_deref(), Some("CASE"));
    harness.send(Intent::SelectProject {
        key: "CASE1".to_string(),
    });
    assert_eq!(issues_view(&harness).project_key, "CASE1");
    assert_eq!(issues_state(&harness), IssuesState::Loading);
    harness.send(Intent::SelectProject {
        key: "CASE".to_string(),
    });
    assert_eq!(issues_view(&harness).project_key, "CASE");
    assert_eq!(rows(&harness).len(), 7);
    assert_eq!(saved_project(&harness).as_deref(), Some("CASE"));
    held.release();
    harness.settle();
    assert_eq!(issues_view(&harness).project_key, "CASE");
    assert_eq!(rows(&harness).len(), 7);
    assert_eq!(saved_project(&harness).as_deref(), Some("CASE"));
    assert!(
        harness
            .config
            .saves()
            .iter()
            .all(|config| config.last_project.as_deref() != Some("CASE1"))
    );
}

#[test]
fn a_late_answer_for_a_project_the_user_left_is_dropped() {
    let fake = FakeJira::mockup_world();
    let held = fake.hold_on(Call::Search, "CASE");
    let harness = signed_in_to(&fake);
    harness.send(Intent::SelectProject {
        key: "CASE1".to_string(),
    });
    assert_eq!(row_keys(&harness), ["CASE1-1"]);
    held.release();
    harness.settle();
    assert_eq!(issues_view(&harness).project_key, "CASE1");
    assert_eq!(row_keys(&harness), ["CASE1-1"]);
    assert_eq!(current_projects(&harness), ["CASE1"]);
    assert_eq!(saved_project(&harness).as_deref(), Some("CASE1"));
}

#[test]
fn a_project_without_open_issues_shows_the_empty_state() {
    let fake = FakeJira::mockup_world();
    scenario::with_project_without_open_issues(&fake);
    let harness = signed_in_to(&fake);
    assert_eq!(issues_state(&harness), IssuesState::Empty { banner: None });
}

#[test]
fn the_empty_state_is_hidden_while_the_project_loads() {
    let fake = FakeJira::mockup_world();
    scenario::with_project_without_open_issues(&fake);
    let reads = fake.hold_on(Call::ProjectStatuses, "CASE");
    let held = fake.hold_on(Call::Search, "CASE");
    let harness = signed_in_to(&fake);
    assert_eq!(issues_state(&harness), IssuesState::Loading);
    reads.release();
    harness.settle();
    assert_eq!(
        group_foot(&harness, GroupKind::InProgress),
        Some(GroupFoot::Loading)
    );
    held.release();
    harness.settle();
    assert_eq!(issues_state(&harness), IssuesState::Empty { banner: None });
}

#[test]
fn the_empty_state_is_hidden_while_an_error_shows() {
    let fake = FakeJira::mockup_world();
    scenario::with_project_without_open_issues(&fake);
    fake.refuse_next(Call::Search, 500);
    let harness = signed_in_to(&fake);
    let IssuesState::Groups { groups, .. } = issues_state(&harness) else {
        panic!("expected the failed group");
    };
    assert_eq!(groups.len(), 1);
    assert_eq!(
        groups[0].foot,
        Some(failed_group(
            "Jira answered with 500 Internal Server Error",
            GroupKind::InProgress
        ))
    );
}

#[test]
fn a_refused_group_search_names_the_status_in_its_group_and_try_again_loads_the_rows() {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::Search, 500);
    let harness = signed_in_to(&fake);
    assert_eq!(
        group_foot(&harness, GroupKind::InProgress),
        Some(failed_group(
            "Jira answered with 500 Internal Server Error",
            GroupKind::InProgress
        ))
    );
    assert_eq!(banner_text(&harness), None);
    let held = fake.hold(Call::Search);
    retry_group(&harness, GroupKind::InProgress);
    assert_eq!(
        group_foot(&harness, GroupKind::InProgress),
        Some(GroupFoot::Loading)
    );
    held.release();
    harness.settle();
    assert_eq!(rows(&harness).len(), 7);
    assert_eq!(requests_to(&fake, Call::Search).len(), 2);
    assert_eq!(requests_to(&fake, Call::SearchToDo).len(), 1);
    assert_eq!(saved_project(&harness).as_deref(), Some("CASE"));
}

#[test]
fn a_search_with_no_answer_for_30_seconds_says_jira_could_not_be_reached() {
    let fake = FakeJira::mockup_world();
    let _held = fake.hold_on(Call::Search, "CASE");
    let harness = signed_in_to(&fake);
    harness.advance(Duration::from_secs(29));
    assert_eq!(
        group_foot(&harness, GroupKind::InProgress),
        Some(GroupFoot::Loading)
    );
    harness.advance(Duration::from_secs(1));
    assert_eq!(
        group_foot(&harness, GroupKind::InProgress),
        Some(failed_group(
            copy::ISSUES_NOT_REACHED,
            GroupKind::InProgress
        ))
    );
    retry_group(&harness, GroupKind::InProgress);
    assert_eq!(
        group_foot(&harness, GroupKind::InProgress),
        Some(GroupFoot::Loading)
    );
    assert_eq!(requests_to(&fake, Call::Search).len(), 2);
}

#[test]
fn a_project_load_with_no_answer_for_30_seconds_says_jira_could_not_be_reached() {
    let fake = FakeJira::mockup_world();
    let _held = fake.hold(Call::Projects);
    let harness = signed_in_to(&fake);
    assert_eq!(main_view(&harness).projects, ProjectsView::Loading);
    harness.advance(NO_ANSWER);
    let text = projects_failed_text(&harness);
    assert!(text.contains("could not reach Jira"));
    assert!(!text.contains("HTTP"));
    assert_eq!(saved_project(&harness), None);
    harness.send(Intent::RetryProjects);
    assert_eq!(main_view(&harness).projects, ProjectsView::Loading);
}

#[test]
fn a_project_repeated_across_pages_is_listed_once_at_its_first_place() {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| {
        let copy = world.projects[0].clone();
        world.projects.push(copy);
    });
    let harness = signed_in_to(&fake);
    assert_eq!(project_keys(&harness), ["CASE", "CASE1", "OPS", "MULTI"]);
}

#[test]
fn an_unreadable_projects_answer_is_named_by_its_200_status() {
    let fake = FakeJira::mockup_world();
    fake.fail_next(Call::Projects, JiraError::Decode("not json".to_string()));
    let harness = signed_in_to(&fake);
    let text = projects_failed_text(&harness);
    assert_eq!(
        text,
        copy::load_failed("projects", &JiraError::Decode("x".to_string()))
    );
    assert!(text.contains("HTTP 200"));
}

#[test]
fn the_alpha_to_zulu_world_lists_201_projects_over_three_pages() {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "alpha-to-zulu").unwrap();
    let harness = signed_in_to(&fake);
    let keys = project_keys(&harness);
    assert_eq!(keys.len(), 201);
    assert_eq!(keys.first().map(String::as_str), Some("ALPHA"));
    assert_eq!(keys.last().map(String::as_str), Some("ZULU"));
    let details: Vec<String> = requests_to(&fake, Call::Projects)
        .into_iter()
        .map(|request| request.detail)
        .collect();
    assert_eq!(details, ["startAt=0", "startAt=100", "startAt=200"]);
    harness.send(Intent::SelectProject {
        key: "ZULU".to_string(),
    });
    assert_eq!(row_keys(&harness), ["ZULU-2", "ZULU-1"]);
}

#[test]
fn a_visited_project_shows_its_earlier_rows_at_once_and_then_the_refreshed_list() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to(&fake);
    assert_eq!(rows(&harness).len(), 7);
    let cached = other_row_keys(&harness);
    select_project(&harness, "CASE1");
    fake.with_world(|world| {
        world.add_issue("CASE", "Task", "Added meanwhile", "To Do", "High");
    });
    let held = fake.hold_on(Call::Search, "CASE");
    let held_to_do = fake.hold_on(Call::SearchToDo, "CASE");
    select_project(&harness, "CASE");
    assert_eq!(other_row_keys(&harness), cached);
    assert_eq!(rows(&harness).len(), 7);
    held.release();
    held_to_do.release();
    harness.settle();
    assert_eq!(rows(&harness).len(), 8);
}

#[test]
fn a_failed_refresh_of_a_visited_project_keeps_the_rows_under_a_banner_and_try_again_refreshes() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to(&fake);
    let cached = other_row_keys(&harness);
    fake.refuse_next_on(Call::Search, "CASE", 500);
    let held = fake.hold_on(Call::Search, "CASE");
    select_project(&harness, "CASE1");
    select_project(&harness, "CASE");
    assert_eq!(other_row_keys(&harness), cached);
    assert_eq!(rows(&harness).len(), 7);
    held.release();
    harness.settle();
    assert_eq!(other_row_keys(&harness), cached);
    assert_eq!(rows(&harness).len(), 7);
    assert_eq!(
        banner_text(&harness),
        Some(copy::refresh_banner(
            "Jira answered with 500 Internal Server Error"
        ))
    );
    harness.send(Intent::RetryIssues);
    harness.settle();
    assert_eq!(rows(&harness).len(), 7);
    assert_eq!(banner_text(&harness), None);
    assert_eq!(requests_to(&fake, Call::Search).len(), 4);
}

#[test]
fn a_switch_sends_no_write_and_saves_no_token() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to(&fake);
    for key in ["CASE1", "OPS", "CASE"] {
        select_project(&harness, key);
    }
    let searched: Vec<String> = requests_to(&fake, Call::Search)
        .into_iter()
        .map(|request| request.target)
        .collect();
    assert_eq!(searched, ["CASE", "CASE1", "OPS", "CASE"]);
    assert_eq!(requests_to(&fake, Call::RunTransition), vec![]);
    assert_eq!(saved_project(&harness).as_deref(), Some("CASE"));
    assert!(
        harness
            .config
            .saves()
            .iter()
            .all(|config| !format!("{config:?}").contains(TEST_TOKEN))
    );
}

#[test]
fn a_status_change_in_flight_survives_a_switch_and_shows_on_return() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to(&fake);
    let held = fake.hold_on(Call::RunTransition, "CASE-3");
    harness.send(Intent::SelectIssue {
        key: "CASE-3".to_string(),
    });
    harness.send(Intent::PickStatus {
        key: "CASE-3".to_string(),
        status_id: "20001".to_string(),
    });
    select_project(&harness, "CASE1");
    held.release();
    harness.settle();
    assert_eq!(requests_to(&fake, Call::RunTransition).len(), 1);
    assert_eq!(requests_to(&fake, Call::ReadStatus).len(), 1);
    assert_eq!(row_keys(&harness), ["CASE1-1"]);
    assert!(main_view(&harness).pane.is_none());
    let held = fake.hold_on(Call::Search, "CASE");
    let held_to_do = fake.hold_on(Call::SearchToDo, "CASE");
    select_project(&harness, "CASE");
    let shown = rows(&harness);
    let row = shown.iter().find(|row| row.key == "CASE-3").unwrap();
    assert_eq!(row.status, "In Progress");
    held.release();
    held_to_do.release();
    harness.settle();
    let shown = rows(&harness);
    let row = shown.iter().find(|row| row.key == "CASE-3").unwrap();
    assert_eq!(row.status, "In Progress");
}

#[test]
fn a_status_change_in_flight_shows_on_return_while_the_open_search_alone_is_held() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to(&fake);
    let held = fake.hold_on(Call::RunTransition, "CASE-3");
    harness.send(Intent::SelectIssue {
        key: "CASE-3".to_string(),
    });
    harness.send(Intent::PickStatus {
        key: "CASE-3".to_string(),
        status_id: "20001".to_string(),
    });
    select_project(&harness, "CASE1");
    held.release();
    harness.settle();
    assert_eq!(requests_to(&fake, Call::RunTransition).len(), 1);
    assert_eq!(requests_to(&fake, Call::ReadStatus).len(), 1);
    assert_eq!(row_keys(&harness), ["CASE1-1"]);
    assert!(main_view(&harness).pane.is_none());
    let held = fake.hold_on(Call::Search, "CASE");
    select_project(&harness, "CASE");
    harness.settle();
    let shown = rows(&harness);
    let row = shown.iter().find(|row| row.key == "CASE-3").unwrap();
    assert_eq!(row.status, "In Progress");
    held.release();
    harness.settle();
    let shown = rows(&harness);
    let row = shown.iter().find(|row| row.key == "CASE-3").unwrap();
    assert_eq!(row.status, "In Progress");
}

#[test]
fn a_404_on_the_configuration_read_shows_the_issues_error_under_the_new_header() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to(&fake);
    fake.refuse_next_on(Call::ProjectStatuses, "CASE1", 404);
    select_project(&harness, "CASE1");
    assert!(failed_text(&harness).contains("404"));
    assert_eq!(current_projects(&harness), ["CASE1"]);
    let header = main_view(&harness).header.unwrap();
    assert_eq!(
        (header.key.as_str(), header.name.as_str()),
        ("CASE1", "Case Portal")
    );
}

#[test]
fn the_header_names_the_current_project_only_while_the_list_is_loaded() {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::Projects);
    let harness = signed_in_to(&fake);
    assert!(main_view(&harness).header.is_none());
    held.release();
    harness.settle();
    let header = main_view(&harness).header.unwrap();
    assert_eq!(
        (header.key.as_str(), header.name.as_str()),
        ("CASE", "Case Platform")
    );
    select_project(&harness, "OPS");
    let header = main_view(&harness).header.unwrap();
    assert_eq!(
        (header.key.as_str(), header.name.as_str()),
        ("OPS", "Operations")
    );
}

#[test]
fn the_progress_state_gives_way_to_loading_groups_and_after_their_wait_to_the_empty_state() {
    let fake = FakeJira::mockup_world();
    let held = fake.hold_on(Call::Search, "CASE");
    let harness = signed_in_to(&fake);
    held.release();
    harness.settle();
    assert_eq!(state_kinds(&issue_states(&harness)), ["Loading", "Rows"]);

    let fake = FakeJira::mockup_world();
    scenario::with_project_without_open_issues(&fake);
    let held = fake.hold_on(Call::Search, "CASE");
    let harness = signed_in_to(&fake);
    held.release();
    harness.settle();
    let states = issue_states(&harness);
    assert_eq!(state_kinds(&states), ["Loading", "Rows", "Empty"]);
    for state in &states {
        if let IssuesState::Groups { groups, .. } = state {
            assert!(
                groups
                    .iter()
                    .any(|group| group.head.name == copy::IN_PROGRESS_GROUP)
            );
            for group in groups {
                assert_eq!(group.head.count_text, copy::COUNTING);
                assert_eq!(group.rows, Vec::new());
                assert_eq!(group.foot, Some(GroupFoot::Loading));
            }
        }
    }
}

#[test]
fn an_empty_first_page_with_a_token_keeps_the_group_loading_and_asks_the_next_page() {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| {
        for at in 1..=100 {
            world.add_issue(
                "CASE",
                "Sub-task",
                &format!("Check step {at}"),
                "In Progress",
                "Highest",
            );
        }
    });
    fake.refuse_next_on(Call::CreatableTypes, "CASE", 500);
    let first = fake.hold(Call::Search);
    let harness = signed_in_to(&fake);
    harness.settle_until(|_| !requests_to(&fake, Call::Search).is_empty());
    let second = fake.hold(Call::Search);
    first.release();
    harness.settle_until(|_| requests_to(&fake, Call::Search).len() >= 2);
    let in_progress = group_of(&harness, GroupKind::InProgress);
    assert_eq!(in_progress.rows, Vec::new());
    assert_eq!(in_progress.foot, Some(GroupFoot::Loading));
    let sent = requests_to(&fake, Call::Search);
    assert_eq!(sent[0].token, None);
    assert!(sent[1].token.is_some());
    drop(second);
}

#[test]
fn no_state_shows_the_loading_more_line_where_no_later_page_loads() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to(&fake);
    harness.settle();
    assert!(!showed_loading_more(&issue_states(&harness)));

    let fake = FakeJira::mockup_world();
    scenario::with_project_without_open_issues(&fake);
    let harness = signed_in_to(&fake);
    harness.settle();
    assert!(!showed_loading_more(&issue_states(&harness)));

    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::Search, 503);
    let harness = signed_in_to(&fake);
    harness.settle();
    let held = fake.hold(Call::Search);
    retry_group(&harness, GroupKind::InProgress);
    harness.settle();
    assert_eq!(
        group_foot(&harness, GroupKind::InProgress),
        Some(GroupFoot::Loading)
    );
    assert!(!showed_loading_more(&issue_states(&harness)));
    drop(held);
}

fn late_answer_leaves_the_second_project_loading(prepare: impl Fn(&FakeJira)) {
    let fake = FakeJira::mockup_world();
    prepare(&fake);
    let first = fake.hold_on(Call::Search, "CASE");
    let second = fake.hold_on(Call::Search, "CASE1");
    let harness = signed_in_to(&fake);
    select_project(&harness, "CASE1");
    first.release();
    harness.settle();
    let view = issues_view(&harness);
    assert_eq!(view.project_key, "CASE1");
    assert_eq!(view.project_name, "Case Portal");
    let in_progress = group_of(&harness, GroupKind::InProgress);
    assert_eq!(in_progress.rows, Vec::new());
    assert_eq!(in_progress.foot, Some(GroupFoot::Loading));
    assert_eq!(row_keys(&harness), ["CASE1-1"]);
    drop(second);
}

#[test]
fn a_late_answer_with_rows_with_none_or_refused_shows_nothing_under_the_second_project() {
    late_answer_leaves_the_second_project_loading(|_| {});
    late_answer_leaves_the_second_project_loading(|fake| {
        scenario::with_project_without_open_issues(fake);
    });
    late_answer_leaves_the_second_project_loading(|fake| {
        fake.refuse_next_on(Call::Search, "CASE", 503);
    });
}

#[test]
fn try_again_sends_only_the_calls_a_first_open_sends_and_no_write() {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::ProjectStatuses, 503);
    let harness = signed_in_to(&fake);
    harness.settle();
    assert!(failed_text(&harness).contains("503"));
    fake.clear_requests();
    harness.send(Intent::RetryIssues);
    harness.settle();
    let calls: Vec<(Call, String)> = fake
        .requests()
        .into_iter()
        .map(|request| (request.call, request.target))
        .collect();
    assert_eq!(
        calls[..3],
        [
            (Call::ProjectStatuses, "CASE".to_string()),
            (Call::CreatableTypes, "CASE".to_string()),
            (Call::SearchEpics, "CASE".to_string()),
        ]
    );
    assert_eq!(calls.len(), 5);
    assert!(calls[3..].contains(&(Call::Search, "CASE".to_string())));
    assert!(calls[3..].contains(&(Call::SearchToDo, "CASE".to_string())));
    assert_eq!(rows(&harness).len(), 7);
}
