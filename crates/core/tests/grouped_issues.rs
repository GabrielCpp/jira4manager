#![allow(clippy::unwrap_used)]

use j4m_core::clock::Clock;
use j4m_core::snapshot::{Category, GroupFoot, GroupKind, Indicator, IssuesState};
use j4m_core::test_support::{CoreHarness, jira_with_open_issues};
use j4m_core::{Intent, copy};
use jira_api::JiraError;
use jira_api::local_jira::{Call, FakeJira, Recorded};
use jira_api::scenario;
use support::{
    failed_group, group_foot, group_names, group_of, group_views, issues_view, other_row_keys,
    requests_to, retry_group, retry_group_page, row_keys, select_project, shown_group, shown_rows,
    signed_in_to, signed_in_to_case1_with_a_triage_task, sorted_row_keys, todo_group, toolbar_view,
};

mod support;

const DONE_CLAUSE: &str = "statusCategory = Done AND updated >= -30d";
const DONE_JQL: &str = "project = CASE AND statusCategory = Done AND updated >= -30d AND issuetype in (10100, 10101, 10102) ORDER BY priority DESC, updated DESC";

fn done_searches(fake: &FakeJira) -> Vec<Recorded> {
    requests_to(fake, Call::Search)
        .into_iter()
        .filter(|request| request.detail.contains(DONE_CLAUSE))
        .collect()
}

fn toggle(harness: &CoreHarness) {
    harness.send(Intent::ToggleShowDone);
}

fn banner(harness: &CoreHarness) -> Option<String> {
    match issues_view(harness).state {
        IssuesState::Groups { banner, .. }
        | IssuesState::Empty { banner }
        | IssuesState::NoMatch { banner, .. } => banner,
        other => panic!("expected a list, got {other:?}"),
    }
}

fn is_loading(harness: &CoreHarness) -> bool {
    issues_view(harness).state == IssuesState::Loading
}

fn indicators(harness: &CoreHarness) -> Vec<Indicator> {
    let mut seen: Vec<Indicator> = Vec::new();
    for snapshot in harness.published() {
        if let j4m_core::snapshot::Screen::Main(main) = snapshot.screen
            && let Some(issues) = main.issues
            && seen.last() != Some(&issues.toolbar.indicator)
        {
            seen.push(issues.toolbar.indicator);
        }
    }
    seen
}

fn await_rows(harness: &CoreHarness, count: usize) {
    harness.settle_until(|_| shown_rows(harness) == count);
}

fn await_banner(harness: &CoreHarness) {
    harness.settle_until(|_| banner_of(harness).is_some());
}

fn await_page_failed(harness: &CoreHarness, kind: GroupKind) {
    harness.settle_until(|_| {
        matches!(
            group_foot(harness, kind),
            Some(GroupFoot::PageFailed { .. })
        )
    });
    harness.settle();
}

fn banner_of(harness: &CoreHarness) -> Option<String> {
    match issues_view(harness).state {
        IssuesState::Groups { banner, .. } | IssuesState::Empty { banner } => banner,
        _ => None,
    }
}

fn with_done_issues(fake: &FakeJira, project: &str, count: usize) {
    fake.with_world(|world| {
        for at in 1..=count {
            world.add_issue(project, "Task", &format!("Finished {at}"), "Done", "Low");
        }
    });
}

#[test]
fn show_done_adds_the_done_group_after_the_open_ones_in_one_extra_search() {
    let fake = FakeJira::mockup_world();
    scenario::with_done_issue(&fake, "CASE");
    scenario::with_wont_do(&fake, "CASE");
    let harness = signed_in_to(&fake);
    let open_groups = group_names(&harness);
    assert!(!open_groups.contains(&copy::DONE_GROUP.to_string()));
    assert_eq!(done_searches(&fake).len(), 0);
    let held = fake.hold_where(Call::Search, DONE_JQL);
    toggle(&harness);
    let tool = toolbar_view(&harness);
    assert!(tool.show_done.on);
    assert!(tool.show_done.pending);
    assert_eq!(
        group_foot(&harness, GroupKind::Done),
        Some(GroupFoot::Loading)
    );
    assert_eq!(indicators(&harness).last(), Some(&Indicator::Refreshing));
    held.release();
    harness.settle();
    let groups = group_views(&harness);
    let done: Vec<&str> = groups
        .iter()
        .filter(|group| group.head.category == Category::Done)
        .map(|group| group.head.name.as_str())
        .collect();
    assert_eq!(done, [copy::DONE_GROUP]);
    let last = groups.last().unwrap();
    assert_eq!(last.head.category, Category::Done);
    let mut statuses: Vec<&str> = last.rows.iter().map(|row| row.status.as_str()).collect();
    statuses.sort_unstable();
    statuses.dedup();
    assert!(statuses.contains(&"Done"), "{statuses:?}");
    assert!(statuses.contains(&"Won't do"), "{statuses:?}");
    assert!(toolbar_view(&harness).show_done.on);
    assert!(!toolbar_view(&harness).show_done.pending);
    let searches = done_searches(&fake);
    assert_eq!(searches.len(), 1);
    assert_eq!(searches[0].detail, DONE_JQL);
}

#[test]
fn turning_show_done_off_sends_nothing_and_on_again_searches_done_afresh() {
    let fake = FakeJira::mockup_world();
    scenario::with_done_issue(&fake, "CASE");
    let harness = signed_in_to(&fake);
    toggle(&harness);
    harness.settle();
    let with_done = group_names(&harness);
    assert!(with_done.contains(&copy::DONE_GROUP.to_string()));
    let before = fake.requests().len();
    toggle(&harness);
    harness.settle();
    assert!(!group_names(&harness).contains(&copy::DONE_GROUP.to_string()));
    assert!(!toolbar_view(&harness).show_done.on);
    assert_eq!(fake.requests().len(), before);
    let held = fake.hold_where(Call::Search, DONE_JQL);
    toggle(&harness);
    assert_eq!(group_names(&harness), with_done);
    assert_eq!(group_of(&harness, GroupKind::Done).rows, Vec::new());
    harness.settle_until(|_| done_searches(&fake).len() >= 2);
    held.release();
    harness.settle();
    assert_eq!(group_names(&harness), with_done);
    assert_ne!(group_of(&harness, GroupKind::Done).rows, Vec::new());
}

#[test]
fn a_failed_done_read_fails_the_done_group_alone_and_try_again_sends_only_a_done_search() {
    let fake = FakeJira::mockup_world();
    scenario::with_done_issue(&fake, "CASE");
    let harness = signed_in_to(&fake);
    let open_rows = sorted_row_keys(&harness);
    let failure = copy::issues_failure_line(&JiraError::status(503, Vec::new()));
    fake.fail_where(Call::Search, DONE_JQL, JiraError::status(503, Vec::new()));
    toggle(&harness);
    harness.settle();
    assert!(toolbar_view(&harness).show_done.on);
    assert!(!toolbar_view(&harness).show_done.pending);
    assert_eq!(sorted_row_keys(&harness), open_rows);
    assert_eq!(banner(&harness), None);
    assert_eq!(
        group_foot(&harness, GroupKind::Done),
        Some(failed_group(&failure, GroupKind::Done))
    );
    fake.clear_requests();
    fake.fail_where(Call::Search, DONE_JQL, JiraError::status(503, Vec::new()));
    let held = fake.hold_where(Call::Search, DONE_JQL);
    retry_group(&harness, GroupKind::Done);
    assert_eq!(
        group_foot(&harness, GroupKind::Done),
        Some(GroupFoot::Loading)
    );
    assert!(!is_loading(&harness));
    assert_eq!(sorted_row_keys(&harness), open_rows);
    assert!(toolbar_view(&harness).show_done.pending);
    held.release();
    harness.settle();
    assert_eq!(
        group_foot(&harness, GroupKind::Done),
        Some(failed_group(&failure, GroupKind::Done))
    );
    retry_group(&harness, GroupKind::Done);
    harness.settle();
    assert_eq!(banner(&harness), None);
    assert!(toolbar_view(&harness).show_done.on);
    assert_eq!(group_foot(&harness, GroupKind::Done), None);
    assert_ne!(group_of(&harness, GroupKind::Done).rows, Vec::new());
    let calls: Vec<Call> = fake
        .requests()
        .into_iter()
        .map(|request| request.call)
        .collect();
    assert!(calls.iter().all(|call| *call == Call::Search));
    assert_eq!(done_searches(&fake).len(), 2);
}

#[test]
fn the_count_follows_show_done_and_the_list_state() {
    let fake = FakeJira::mockup_world();
    scenario::with_done_issue(&fake, "CASE");
    scenario::with_wont_do(&fake, "CASE");
    let held = fake.hold(Call::ProjectStatuses);
    let harness = signed_in_to(&fake);
    assert_eq!(toolbar_view(&harness).count, None);
    held.release();
    harness.settle();
    assert_eq!(toolbar_view(&harness).count.as_deref(), Some("7 issues"));
    toggle(&harness);
    harness.settle();
    assert_eq!(toolbar_view(&harness).count.as_deref(), Some("10 issues"));
}

#[test]
fn a_status_the_read_hides_gets_no_group_of_its_own_and_done_stays_last() {
    let fake = FakeJira::mockup_world();
    scenario::with_unlisted_status(&fake, "CASE", "Blocked");
    scenario::with_done_issue(&fake, "CASE");
    let harness = signed_in_to(&fake);
    toggle(&harness);
    harness.settle();
    let groups = group_views(&harness);
    let names: Vec<&str> = groups
        .iter()
        .map(|group| group.head.name.as_str())
        .collect();
    assert_eq!(
        names,
        [copy::IN_PROGRESS_GROUP, copy::TODO_GROUP, copy::DONE_GROUP]
    );
    let categories: Vec<Category> = groups.iter().map(|group| group.head.category).collect();
    assert_eq!(
        categories,
        [Category::InProgress, Category::ToDo, Category::Done]
    );
}

#[test]
fn team_managed_backlog_and_to_do_rows_share_the_one_to_do_group() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to_case1_with_a_triage_task(&fake);
    let names = group_names(&harness);
    assert!(!names.contains(&"Backlog".to_string()), "{names:?}");
    assert!(!names.contains(&"To Do".to_string()), "{names:?}");
    let todo = todo_group(&harness);
    assert_eq!(todo.head.id, "group-to-do-to-do");
    assert_eq!(todo.head.category, Category::ToDo);
    let mut statuses: Vec<String> = todo.rows.into_iter().map(|row| row.status).collect();
    statuses.sort();
    assert_eq!(statuses, ["Backlog", "To Do"]);
}

#[test]
fn the_age_moves_only_when_a_refresh_answers() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to(&fake);
    let key = row_keys(&harness).remove(0);
    let before = support::row_view(&harness, &key).age;
    let now = harness.clock.now_unix();
    harness.clock.set_now_unix(now + 2 * 3_600);
    harness.settle();
    assert_eq!(support::row_view(&harness, &key).age, before);
    select_project(&harness, "CASE1");
    select_project(&harness, "CASE");
    harness.settle();
    assert_ne!(support::row_view(&harness, &key).age, before);
}

#[test]
fn each_required_open_read_failing_replaces_the_list() {
    let line = copy::issues_failure_line(&JiraError::status(503, Vec::new()));
    for call in [Call::ProjectStatuses, Call::SearchEpics] {
        let fake = FakeJira::mockup_world();
        fake.refuse_next_on(call, "CASE", 503);
        let harness = signed_in_to(&fake);
        harness.settle();
        assert_eq!(
            issues_view(&harness).state,
            IssuesState::Failed(line.clone()),
            "{call:?}"
        );
    }
}

#[test]
fn the_indicator_reads_refreshing_updated_and_refresh_failed_through_a_session() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to(&fake);
    harness.settle();
    assert_eq!(
        indicators(&harness),
        [Indicator::Refreshing, Indicator::Updated]
    );
    select_project(&harness, "CASE1");
    harness.settle();
    fake.refuse_next_on(Call::Search, "CASE", 503);
    select_project(&harness, "CASE");
    harness.settle();
    assert_eq!(toolbar_view(&harness).indicator, Indicator::RefreshFailed);
    harness.send(Intent::RetryIssues);
    harness.settle();
    assert_eq!(toolbar_view(&harness).indicator, Indicator::Updated);
}

#[test]
fn a_revisit_shows_the_cache_at_once_and_the_refresh_reflects_jira() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to(&fake);
    let first = sorted_row_keys(&harness);
    let cached = other_row_keys(&harness);
    fake.with_world(|world| {
        world.add_issue("CASE", "Task", "Added meanwhile", "To Do", "High");
    });
    select_project(&harness, "CASE1");
    harness.settle();
    let held = fake.hold_on(Call::Search, "CASE");
    let held_to_do = fake.hold_on(Call::SearchToDo, "CASE");
    select_project(&harness, "CASE");
    assert_eq!(other_row_keys(&harness), cached);
    assert_eq!(sorted_row_keys(&harness), first);
    assert_eq!(toolbar_view(&harness).indicator, Indicator::Refreshing);
    held.release();
    held_to_do.release();
    harness.settle();
    assert_eq!(sorted_row_keys(&harness).len(), first.len() + 1);
}

#[test]
fn collapsed_groups_and_show_done_are_kept_per_project() {
    let fake = FakeJira::mockup_world();
    scenario::with_done_issue(&fake, "CASE");
    let harness = signed_in_to(&fake);
    toggle(&harness);
    harness.settle();
    let id = group_views(&harness)[0].head.id.clone();
    harness.send(Intent::ToggleGroup { id: id.clone() });
    select_project(&harness, "OPS");
    harness.settle();
    assert!(!toolbar_view(&harness).show_done.on);
    assert!(
        group_views(&harness)
            .iter()
            .all(|group| group.head.expanded)
    );
    select_project(&harness, "CASE");
    harness.settle();
    assert!(toolbar_view(&harness).show_done.on);
    let groups = group_views(&harness);
    let first = groups.iter().find(|group| group.head.id == id).unwrap();
    assert!(!first.head.expanded);
    assert_eq!(first.rows, Vec::new());
    assert_ne!(first.head.count_text, "0");
}

#[test]
fn a_failed_refresh_keeps_the_cached_rows_and_try_again_never_shows_the_skeleton() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to(&fake);
    let first = sorted_row_keys(&harness);
    let cached = other_row_keys(&harness);
    select_project(&harness, "CASE1");
    harness.settle();
    fake.refuse_next_on(Call::Search, "CASE", 503);
    select_project(&harness, "CASE");
    harness.settle();
    let line = copy::issues_failure_line(&JiraError::status(503, Vec::new()));
    assert_eq!(other_row_keys(&harness), cached);
    assert_eq!(sorted_row_keys(&harness), first);
    assert_eq!(todo_group(&harness).foot, None);
    assert_eq!(banner(&harness), Some(copy::refresh_banner(&line)));
    assert_eq!(toolbar_view(&harness).indicator, Indicator::RefreshFailed);
    let held = fake.hold_on(Call::Search, "CASE");
    harness.send(Intent::RetryIssues);
    assert_eq!(banner(&harness), None);
    assert!(!is_loading(&harness));
    assert_eq!(sorted_row_keys(&harness), first);
    held.release();
    harness.settle();
    assert_eq!(banner(&harness), None);
    assert_eq!(sorted_row_keys(&harness), first);
}

#[test]
fn a_switch_never_shows_another_projects_rows() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to(&fake);
    let held = fake.hold_on(Call::ProjectStatuses, "OPS");
    select_project(&harness, "OPS");
    assert!(is_loading(&harness));
    held.release();
    harness.settle();
    let case_keys = ["CASE-1", "CASE-2"];
    for key in row_keys(&harness) {
        assert!(!case_keys.contains(&key.as_str()), "{key}");
        assert!(key.starts_with("OPS-"), "{key}");
    }
}

#[test]
fn switching_while_the_done_read_is_pending_drops_its_answer_and_a_return_searches_done_again() {
    let fake = FakeJira::mockup_world();
    scenario::with_done_issue(&fake, "CASE");
    let harness = signed_in_to(&fake);
    let held = fake.hold_where(Call::Search, DONE_JQL);
    toggle(&harness);
    select_project(&harness, "OPS");
    harness.settle();
    held.release();
    harness.settle();
    assert_eq!(issues_view(&harness).project_key, "OPS");
    assert!(!toolbar_view(&harness).show_done.on);
    assert!(!group_names(&harness).contains(&copy::DONE_GROUP.to_string()));
    assert!(row_keys(&harness).iter().all(|key| key.starts_with("OPS-")));
    select_project(&harness, "CASE");
    harness.settle();
    assert!(toolbar_view(&harness).show_done.on);
    assert_ne!(group_of(&harness, GroupKind::Done).rows, Vec::new());
    assert_eq!(done_searches(&fake).len(), 2);
}

#[test]
fn a_later_done_page_failing_keeps_show_done_on_and_try_again_resumes_it() {
    let fake = FakeJira::mockup_world();
    with_done_issues(&fake, "CASE", 150);
    let harness = signed_in_to(&fake);
    let done_rows = |harness: &CoreHarness| {
        shown_group(harness, GroupKind::Done).map_or(0, |group| group.rows.len())
    };
    let held = fake.hold_where(Call::Search, DONE_JQL);
    toggle(&harness);
    harness.settle_until(|_| !done_searches(&fake).is_empty());
    fake.refuse_next_on(Call::Search, "CASE", 500);
    held.release();
    harness.settle_until(|_| {
        matches!(
            group_foot(&harness, GroupKind::Done),
            Some(GroupFoot::PageFailed { .. })
        )
    });
    harness.settle();
    assert!(toolbar_view(&harness).show_done.on);
    assert_eq!(done_rows(&harness), 100);
    assert_eq!(banner(&harness), None);
    assert_eq!(
        group_foot(&harness, GroupKind::Done),
        Some(GroupFoot::PageFailed {
            line: copy::page_not_loaded(100, Some(151)),
            enabled: true,
            retry_name: copy::try_again_name(copy::DONE_GROUP),
        })
    );
    retry_group_page(&harness, GroupKind::Done);
    harness.settle_until(|_| done_rows(&harness) == 151);
    harness.settle();
    assert_eq!(group_foot(&harness, GroupKind::Done), None);
    assert_eq!(done_rows(&harness), 151);
    let searches = done_searches(&fake);
    assert_eq!(searches.len(), 3);
    assert!(searches[1].token.is_some());
    assert_eq!(searches[1].token, searches[2].token);
}

#[test]
fn try_again_on_a_failed_open_page_does_not_strand_a_running_done_read() {
    let fake = jira_with_open_issues("CASE", 250);
    with_done_issues(&fake, "CASE", 5);
    let first = fake.hold(Call::Search);
    let harness = signed_in_to(&fake);
    harness.settle_until(|_| !requests_to(&fake, Call::Search).is_empty());
    fake.refuse_next(Call::Search, 503);
    first.release();
    await_page_failed(&harness, GroupKind::InProgress);
    assert_eq!(row_keys(&harness).len(), 100);
    let held = fake.hold_where(Call::Search, DONE_JQL);
    toggle(&harness);
    harness.settle_until(|_| !done_searches(&fake).is_empty());
    retry_group_page(&harness, GroupKind::InProgress);
    held.release();
    await_rows(&harness, 255);
    harness.settle();
    assert_eq!(row_keys(&harness).len(), 255);
    assert!(toolbar_view(&harness).show_done.on);
    assert!(!toolbar_view(&harness).show_done.pending);
    assert!(group_names(&harness).contains(&copy::DONE_GROUP.to_string()));
    assert_eq!(group_foot(&harness, GroupKind::InProgress), None);
    assert_eq!(banner(&harness), None);
    assert_eq!(toolbar_view(&harness).indicator, Indicator::Updated);
}

#[test]
fn a_refresh_failing_on_its_first_page_still_starts_the_done_read_show_done_waits_for() {
    let fake = FakeJira::mockup_world();
    scenario::with_done_issue(&fake, "CASE");
    let harness = signed_in_to(&fake);
    select_project(&harness, "CASE1");
    harness.settle();
    fake.refuse_next_on(Call::Search, "CASE", 503);
    let held = fake.hold_on(Call::Search, "CASE");
    select_project(&harness, "CASE");
    toggle(&harness);
    assert!(toolbar_view(&harness).show_done.pending);
    held.release();
    await_banner(&harness);
    harness.settle_until(|_| toolbar_view(&harness).show_done.on);
    harness.settle();
    assert!(banner(&harness).is_some());
    assert!(toolbar_view(&harness).show_done.on);
    assert!(!toolbar_view(&harness).show_done.pending);
    assert!(group_names(&harness).contains(&"Done".to_string()));
    assert_eq!(toolbar_view(&harness).indicator, Indicator::RefreshFailed);
}

#[test]
fn every_request_is_a_read_for_the_selected_project() {
    let fake = FakeJira::mockup_world();
    scenario::with_done_issue(&fake, "CASE");
    let harness = signed_in_to(&fake);
    toggle(&harness);
    harness.settle();
    select_project(&harness, "OPS");
    harness.settle();
    select_project(&harness, "CASE");
    harness.settle();
    for request in fake.requests() {
        assert!(
            matches!(
                request.call,
                Call::Myself
                    | Call::Projects
                    | Call::ProjectStatuses
                    | Call::CreatableTypes
                    | Call::Search
                    | Call::SearchToDo
                    | Call::SearchEpics
            ),
            "{:?}",
            request.call
        );
        assert!(
            ["", "CASE", "OPS"].contains(&request.target.as_str()),
            "{:?}",
            request.target
        );
    }
}

fn open_keys(harness: &CoreHarness) -> Vec<String> {
    group_views(harness)
        .into_iter()
        .filter(|group| group.head.category != Category::Done)
        .flat_map(|group| group.rows)
        .map(|row| row.key)
        .collect()
}

fn done_keys(harness: &CoreHarness) -> Vec<String> {
    group_views(harness)
        .into_iter()
        .filter(|group| group.head.category == Category::Done)
        .flat_map(|group| group.rows)
        .map(|row| row.key)
        .collect()
}

#[test]
fn a_revisit_refresh_with_show_done_on_rereads_done_issues_and_drops_what_left() {
    let fake = FakeJira::mockup_world();
    scenario::with_done_issue(&fake, "CASE");
    let harness = signed_in_to(&fake);
    toggle(&harness);
    harness.settle_until(|_| toolbar_view(&harness).show_done.on);
    harness.settle();
    assert_eq!(done_searches(&fake).len(), 1);
    let open = open_keys(&harness);
    let (deleted, moved) = (open[0].clone(), open[1].clone());
    fake.with_world(|world| {
        world.issues.retain(|issue| issue.key != deleted);
        world.issue_mut(&moved).unwrap().status = "Done".to_owned();
    });
    select_project(&harness, "CASE1");
    harness.settle();
    select_project(&harness, "CASE");
    harness
        .settle_until(|_| done_searches(&fake).len() == 2 && done_keys(&harness).contains(&moved));
    harness.settle();
    assert!(
        done_searches(&fake)
            .iter()
            .all(|search| search.detail.contains(DONE_CLAUSE))
    );
    assert!(toolbar_view(&harness).show_done.on);
    assert_eq!(toolbar_view(&harness).indicator, Indicator::Updated);
    assert!(!row_keys(&harness).contains(&deleted));
    assert!(!open_keys(&harness).contains(&moved));
    assert!(done_keys(&harness).contains(&moved));
}

#[test]
fn a_row_carries_its_priority_and_issue_type() {
    let fake = FakeJira::mockup_world();
    let key = fake.with_world(|world| {
        world.add_issue("CASE", "Task", "Probe the row fields", "To Do", "High")
    });
    scenario::with_priorityless_issue(&fake, "CASE");
    let harness = signed_in_to(&fake);
    let row = support::row_view(&harness, &key);
    assert_eq!(row.priority.as_deref(), Some("High"));
    assert_eq!(row.issue_type.as_deref(), Some("Task"));
    let bare = group_views(&harness)
        .into_iter()
        .flat_map(|group| group.rows)
        .find(|row| row.summary == "Triage the inbox")
        .unwrap();
    assert_eq!(bare.priority, None);
    assert_eq!(bare.issue_type.as_deref(), Some("Task"));
}

#[test]
fn the_switch_label_reads_show_done_off_and_showing_done_issues_on() {
    let fake = FakeJira::mockup_world();
    scenario::with_done_issue(&fake, "CASE");
    let harness = signed_in_to(&fake);
    assert_eq!(toolbar_view(&harness).show_done.label, copy::SHOW_DONE);
    toggle(&harness);
    harness.settle_until(|_| toolbar_view(&harness).show_done.on);
    assert_eq!(toolbar_view(&harness).show_done.label, copy::SHOWING_DONE);
    toggle(&harness);
    assert_eq!(toolbar_view(&harness).show_done.label, copy::SHOW_DONE);
}

#[test]
fn the_error_that_replaces_the_list_has_no_count_and_try_again_reads_refreshing() {
    let fake = FakeJira::mockup_world();
    fake.refuse_next_on(Call::ProjectStatuses, "CASE", 503);
    let harness = signed_in_to(&fake);
    harness.settle();
    let failed = toolbar_view(&harness);
    assert_eq!(failed.count, None);
    assert_eq!(failed.indicator, Indicator::RefreshFailed);
    assert!(!failed.show_done.enabled);
    let held = fake.hold_on(Call::ProjectStatuses, "CASE");
    harness.send(Intent::RetryIssues);
    assert!(is_loading(&harness));
    assert_eq!(toolbar_view(&harness).indicator, Indicator::Refreshing);
    held.release();
    harness.settle();
    let loaded = toolbar_view(&harness);
    assert!(loaded.count.is_some());
    assert_eq!(loaded.indicator, Indicator::Updated);
}

#[test]
fn a_later_page_failing_again_on_try_again_fails_that_page_again_over_the_same_rows() {
    let fake = jira_with_open_issues("CASE", 250);
    let held = fake.hold(Call::Search);
    let harness = signed_in_to(&fake);
    harness.settle_until(|_| !requests_to(&fake, Call::Search).is_empty());
    fake.refuse_next(Call::Search, 503);
    held.release();
    await_page_failed(&harness, GroupKind::InProgress);
    assert_eq!(row_keys(&harness).len(), 100);
    fake.refuse_next(Call::Search, 500);
    let again = fake.hold(Call::Search);
    retry_group_page(&harness, GroupKind::InProgress);
    assert_eq!(
        group_foot(&harness, GroupKind::InProgress),
        Some(GroupFoot::Loading)
    );
    assert!(!is_loading(&harness));
    again.release();
    await_page_failed(&harness, GroupKind::InProgress);
    assert_eq!(
        group_foot(&harness, GroupKind::InProgress),
        Some(GroupFoot::PageFailed {
            line: copy::page_not_loaded(100, Some(250)),
            enabled: true,
            retry_name: copy::try_again_name(copy::IN_PROGRESS_GROUP),
        })
    );
    assert_eq!(banner(&harness), None);
    assert_eq!(row_keys(&harness).len(), 100);
    assert!(!is_loading(&harness));
    retry_group_page(&harness, GroupKind::InProgress);
    await_rows(&harness, 250);
    harness.settle();
    assert_eq!(group_foot(&harness, GroupKind::InProgress), None);
}

#[test]
fn a_refresh_failing_again_on_try_again_shows_a_fresh_banner_over_the_cached_rows() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to(&fake);
    let cached = other_row_keys(&harness);
    select_project(&harness, "CASE1");
    harness.settle();
    fake.refuse_next_on(Call::Search, "CASE", 503);
    select_project(&harness, "CASE");
    harness.settle();
    assert!(banner(&harness).is_some());
    fake.refuse_next_on(Call::Search, "CASE", 500);
    let held = fake.hold_on(Call::Search, "CASE");
    harness.send(Intent::RetryIssues);
    assert_eq!(banner(&harness), None);
    assert!(!is_loading(&harness));
    held.release();
    await_banner(&harness);
    assert_eq!(
        banner(&harness),
        Some(copy::refresh_banner(&copy::issues_failure_line(
            &JiraError::status(500, Vec::new())
        )))
    );
    assert_eq!(other_row_keys(&harness), cached);
    assert!(!is_loading(&harness));
    assert_eq!(toolbar_view(&harness).indicator, Indicator::RefreshFailed);
}
