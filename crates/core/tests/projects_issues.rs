#![allow(clippy::unwrap_used)]

use std::time::Duration;

use j4m_core::snapshot::{IssuesState, ProjectsView, RowView};
use j4m_core::test_support::{CoreHarness, TEST_EMAIL, TEST_SITE, TEST_TOKEN};
use j4m_core::{Config, Intent, View};
use jira_api::fake::{Call, FakeJira, Recorded, scenarios};
use support::{
    current_projects, issues_view, main_view, open_first_issue, pane_view, project_keys, row_keys,
};

mod support;

const NO_ANSWER: Duration = Duration::from_secs(30);

fn signed_in_to(fake: &FakeJira) -> CoreHarness {
    let harness = CoreHarness::builder().jira(fake.clone()).start();
    harness.sign_in();
    harness
}

fn requests_of(fake: &FakeJira, call: Call) -> Vec<Recorded> {
    fake.requests()
        .into_iter()
        .filter(|request| request.call == call)
        .collect()
}

fn issues_state(harness: &CoreHarness) -> IssuesState {
    issues_view(harness).state
}

fn rows(harness: &CoreHarness) -> Vec<RowView> {
    match issues_state(harness) {
        IssuesState::Rows { rows, .. } => rows,
        other => panic!("expected rows, got {other:?}"),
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
    scenarios::with_projects(&fake, 150);
    let harness = signed_in_to(&fake);
    let details: Vec<String> = requests_of(&fake, Call::Projects)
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
    let searches = requests_of(&fake, Call::Search);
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
    scenarios::browses_nothing(&fake);
    let harness = signed_in_to(&fake);
    let main = main_view(&harness);
    assert_eq!(main.projects, ProjectsView::NoProject);
    assert!(main.issues.is_none());
    assert!(main.pane.is_none());
    assert_eq!(requests_of(&fake, Call::Search).len(), 0);
    assert_eq!(requests_of(&fake, Call::CreatableTypes).len(), 0);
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
    assert_eq!(project_keys(&harness), ["CASE", "CASE1", "OPS"]);
    assert_eq!(saved_project(&harness).as_deref(), Some("CASE"));
}

#[test]
fn the_first_page_reads_the_types_then_searches_open_standard_issues() {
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
        calls,
        [
            (Call::Myself, String::new()),
            (Call::Projects, String::new()),
            (Call::CreatableTypes, "CASE".to_string()),
            (Call::Search, "CASE".to_string()),
        ]
    );
    let searches = requests_of(&fake, Call::Search);
    assert_eq!(
        searches[0].detail,
        "project = CASE AND issuetype in (10100, 10101, 10102) AND statusCategory != Done ORDER BY priority DESC, updated DESC"
    );
    assert_eq!(
        row_keys(&harness),
        [
            "CASE-2", "CASE-1", "CASE-5", "CASE-7", "CASE-3", "CASE-4", "CASE-8"
        ]
    );
}

#[test]
fn a_hundred_and_one_open_issues_show_a_hundred_rows_and_the_first_100_line() {
    let fake = FakeJira::mockup_world();
    scenarios::with_open_issues(&fake, "CASE", 101);
    let harness = signed_in_to(&fake);
    match issues_state(&harness) {
        IssuesState::Rows {
            rows,
            more_than_page,
        } => {
            assert_eq!(rows.len(), 100);
            assert!(more_than_page);
        }
        other => panic!("expected rows, got {other:?}"),
    }
}

#[test]
fn exactly_a_hundred_open_issues_show_no_first_100_line() {
    let fake = FakeJira::mockup_world();
    scenarios::with_open_issues(&fake, "CASE", 100);
    let harness = signed_in_to(&fake);
    match issues_state(&harness) {
        IssuesState::Rows {
            rows,
            more_than_page,
        } => {
            assert_eq!(rows.len(), 100);
            assert!(!more_than_page);
        }
        other => panic!("expected rows, got {other:?}"),
    }
}

#[test]
fn progress_shows_while_the_first_page_loads_and_rows_replace_it() {
    let fake = FakeJira::mockup_world();
    let held = fake.hold_on(Call::Search, "CASE");
    let harness = signed_in_to(&fake);
    assert_eq!(issues_view(&harness).project_key, "CASE");
    assert_eq!(issues_state(&harness), IssuesState::Loading);
    held.release();
    harness.settle();
    assert_eq!(rows(&harness).len(), 7);
}

#[test]
fn each_project_keeps_its_own_state_across_switches() {
    let fake = FakeJira::mockup_world();
    fake.refuse_next_on(Call::Search, "CASE", 500);
    let held = fake.hold_on(Call::Search, "CASE1");
    let harness = signed_in_to(&fake);
    assert!(failed_text(&harness).contains("500"));
    assert_eq!(saved_project(&harness), None);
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
    scenarios::with_project_without_open_issues(&fake);
    let harness = signed_in_to(&fake);
    assert_eq!(issues_state(&harness), IssuesState::Empty);
}

#[test]
fn the_empty_state_is_hidden_while_the_project_loads() {
    let fake = FakeJira::mockup_world();
    scenarios::with_project_without_open_issues(&fake);
    let held = fake.hold_on(Call::Search, "CASE");
    let harness = signed_in_to(&fake);
    assert_eq!(issues_state(&harness), IssuesState::Loading);
    held.release();
    harness.settle();
    assert_eq!(issues_state(&harness), IssuesState::Empty);
}

#[test]
fn the_empty_state_is_hidden_while_an_error_shows() {
    let fake = FakeJira::mockup_world();
    scenarios::with_project_without_open_issues(&fake);
    fake.refuse_next(Call::Search, 500);
    let harness = signed_in_to(&fake);
    assert!(failed_text(&harness).contains("500"));
}

#[test]
fn a_refused_list_names_the_status_and_try_again_loads_the_rows() {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::Search, 500);
    let harness = signed_in_to(&fake);
    let text = failed_text(&harness);
    assert!(text.starts_with("The issues could not be loaded"));
    assert!(text.contains("500"));
    assert_eq!(saved_project(&harness), None);
    let held = fake.hold(Call::Search);
    harness.send(Intent::RetryIssues);
    assert_eq!(issues_state(&harness), IssuesState::Loading);
    held.release();
    harness.settle();
    assert_eq!(rows(&harness).len(), 7);
    assert_eq!(requests_of(&fake, Call::Search).len(), 2);
    assert_eq!(saved_project(&harness).as_deref(), Some("CASE"));
}

#[test]
fn a_search_with_no_answer_for_30_seconds_says_jira_could_not_be_reached() {
    let fake = FakeJira::mockup_world();
    let _held = fake.hold_on(Call::Search, "CASE");
    let harness = signed_in_to(&fake);
    harness.advance(Duration::from_secs(29));
    assert_eq!(issues_state(&harness), IssuesState::Loading);
    harness.advance(Duration::from_secs(1));
    let text = failed_text(&harness);
    assert!(text.contains("could not reach Jira"));
    assert!(!text.contains("HTTP"));
    harness.send(Intent::RetryIssues);
    assert_eq!(issues_state(&harness), IssuesState::Loading);
    assert_eq!(requests_of(&fake, Call::Search).len(), 2);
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
