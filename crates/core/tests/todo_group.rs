#![allow(clippy::unwrap_used)]

use std::time::Duration;

use j4m_core::jql::ListQuery;
use j4m_core::snapshot::{
    GroupFoot, GroupView, IssuesState, ListId, MoreButton, Pill, Screen, ThrottleView, ViewKind,
};
use j4m_core::test_support::CoreHarness;
use j4m_core::{Intent, copy};
use jira_api::JiraError;
use jira_api::fake::{Call, FakeJira, Held, Recorded, TodoFault, scenarios};
use support::{
    choose_type, group_views, issues_view, main_view, other_row_keys, pick_value, requests_to,
    select_project, signed_in_to, todo_group, toolbar_view, type_text,
};

mod support;

const LARGE: &str = "LARGE";
const IN_PROGRESS: &str = "In Progress";

fn total() -> usize {
    scenarios::large_todo(scenarios::LARGE_OPEN)
}

fn large(open: usize) -> (FakeJira, CoreHarness) {
    let fake = FakeJira::mockup_world();
    scenarios::large_project(&fake, LARGE, open, open);
    let harness = signed_in_to(&fake);
    (fake, harness)
}

fn todo_now(harness: &CoreHarness) -> Option<GroupView> {
    match main_view(harness).issues.map(|issues| issues.state) {
        Some(IssuesState::Groups { groups, .. }) => groups
            .into_iter()
            .find(|group| group.head.name == copy::TODO_GROUP),
        _ => None,
    }
}

fn todo_rows(harness: &CoreHarness) -> usize {
    todo_now(harness).map_or(0, |todo| todo.rows.len())
}

fn foot_now(harness: &CoreHarness) -> Option<GroupFoot> {
    todo_now(harness).and_then(|todo| todo.foot)
}

fn await_foot(harness: &CoreHarness, foot: &GroupFoot) {
    harness.settle_until(|_| foot_now(harness).as_ref() == Some(foot));
    harness.settle();
}

fn more(rows: usize, label: &str, enabled: bool) -> GroupFoot {
    let total = Some(total() as u64);
    GroupFoot::More {
        line: copy::shown_of(rows, total),
        button: MoreButton {
            label: label.to_owned(),
            name: copy::load_more_name(rows, total),
            enabled,
        },
    }
}

fn cut_off_at(rows: usize) -> GroupFoot {
    more(rows, copy::LOAD_MORE, true)
}

fn page_failed(rows: usize) -> GroupFoot {
    page_failed_with(rows, true)
}

fn page_failed_with(rows: usize, enabled: bool) -> GroupFoot {
    GroupFoot::PageFailed {
        line: copy::page_not_loaded(rows, Some(total() as u64)),
        enabled,
    }
}

fn show_view(harness: &CoreHarness, view: ViewKind) {
    harness.send(Intent::ShowView { view });
}

fn cut_off_large() -> (FakeJira, CoreHarness) {
    let (fake, harness) = large(scenarios::LARGE_OPEN);
    select_project(&harness, LARGE);
    await_foot(&harness, &cut_off_at(1_000));
    harness.settle();
    (fake, harness)
}

fn to_do_searches(fake: &FakeJira) -> Vec<Recorded> {
    requests_to(fake, Call::SearchToDo)
        .into_iter()
        .filter(|request| request.target == LARGE)
        .collect()
}

fn searches_for(fake: &FakeJira, jql: &str) -> usize {
    to_do_searches(fake)
        .into_iter()
        .filter(|request| request.detail == jql)
        .count()
}

fn pages_of(fake: &FakeJira, requests: &[Recorded]) -> Vec<u32> {
    fake.with_world(|world| {
        requests
            .iter()
            .map(|request| {
                world
                    .todo_search(&request.detail, request.token.as_deref())
                    .unwrap()
                    .page
            })
            .collect()
    })
}

fn counts(fake: &FakeJira) -> usize {
    requests_to(fake, Call::CountIssues)
        .into_iter()
        .filter(|request| request.target == LARGE)
        .count()
}

fn scope(harness: &CoreHarness) -> Vec<String> {
    toolbar_view(harness)
        .filters
        .types
        .into_iter()
        .filter_map(|chip| chip.id)
        .collect()
}

fn to_do_jql(harness: &CoreHarness, type_id: Option<&str>, text: &str) -> String {
    ListQuery::todo(LARGE, &scope(harness), type_id, text).jql()
}

fn view_count(harness: &CoreHarness) -> Option<String> {
    toolbar_view(harness).count
}

fn about_view_count(harness: &CoreHarness) -> String {
    copy::about_issues((total() + other_row_keys(harness).len()) as u64)
}

fn summaries(group: GroupView) -> Vec<String> {
    group.rows.into_iter().map(|row| row.summary).collect()
}

fn group_summaries(harness: &CoreHarness, name: &str) -> Vec<String> {
    group_views(harness)
        .into_iter()
        .find(|group| group.head.name == name)
        .map(summaries)
        .unwrap_or_default()
}

fn banner(harness: &CoreHarness) -> Option<String> {
    match issues_view(harness).state {
        IssuesState::Groups { banner, .. } => banner,
        other => panic!("expected groups, got {other:?}"),
    }
}

fn throttle(harness: &CoreHarness) -> Option<ThrottleView> {
    issues_view(harness).throttle
}

fn load_more(harness: &CoreHarness) {
    harness.send(Intent::LoadMore {
        list: ListId::IssuesToDo,
    });
}

fn limited(seconds: u64, text_only: bool, times: Option<u32>) -> TodoFault {
    TodoFault::Limited {
        project: LARGE.to_owned(),
        seconds,
        text_only,
        times,
    }
}

fn page_fails(page: u32) -> TodoFault {
    TodoFault::PageFails {
        project: LARGE.to_owned(),
        page,
    }
}

fn advance_seconds(harness: &CoreHarness, seconds: u64) {
    for _ in 0..seconds {
        harness.advance(Duration::from_secs(1));
    }
}

fn throttled_as(harness: &CoreHarness, seconds: u64, first: u64) -> Option<ThrottleView> {
    let expected = ThrottleView {
        text: copy::throttle_line(seconds),
        label: copy::throttle_line(first),
    };
    harness.settle_until(|_| throttle(harness).as_ref() == Some(&expected));
    throttle(harness)
}

#[test]
fn opening_a_large_project_draws_pages_of_a_hundred_then_offers_load_more_after_ten() {
    let (fake, harness) = large(scenarios::LARGE_OPEN);
    let held = fake.hold_todo_page(LARGE, 3);
    select_project(&harness, LARGE);
    harness.settle_until(|_| todo_rows(&harness) == 200 && to_do_searches(&fake).len() == 3);
    harness.settle();

    assert_eq!(todo_group(&harness).rows.len(), 200);
    assert_eq!(todo_group(&harness).foot, Some(GroupFoot::Loading));
    held.release();
    await_foot(&harness, &cut_off_at(1_000));

    let todo = todo_group(&harness);
    assert_eq!(todo.rows.len(), 1_000);
    assert_eq!(todo.foot, Some(cut_off_at(1_000)));
    assert_eq!(
        copy::shown_of(1_000, Some(3_980)),
        "1,000 of about 3,980 shown"
    );
    let searches = to_do_searches(&fake);
    assert_eq!(pages_of(&fake, &searches), (1..=10).collect::<Vec<u32>>());
    assert_eq!(searches[0].token, None);
    assert!(searches[1..].iter().all(|search| search.token.is_some()));
    assert_eq!(counts(&fake), 1);
}

#[test]
fn the_header_reads_counting_until_jira_counts_then_about_the_count() {
    let (fake, harness) = large(scenarios::LARGE_OPEN);
    let held = fake.hold(Call::CountIssues);
    drop(harness.published());
    select_project(&harness, LARGE);
    harness.settle_until(|_| to_do_searches(&fake).len() == 10 && counts(&fake) == 1);
    harness.settle_until(|_| todo_rows(&harness) == 1_000);
    harness.settle();

    let todo = todo_group(&harness);
    assert_eq!(todo.rows.len(), 1_000);
    assert_eq!(todo.head.count_text, copy::COUNTING);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::COUNTING));
    assert!(toolbar_view(&harness).count_quiet);
    for snapshot in harness.published() {
        let Screen::Main(main) = snapshot.screen else {
            continue;
        };
        let Some(issues) = main.issues else {
            continue;
        };
        if let IssuesState::Groups { groups, .. } = issues.state {
            for group in groups.iter().filter(|g| g.head.name == copy::TODO_GROUP) {
                assert_eq!(group.head.count_text, copy::COUNTING);
            }
            assert_eq!(issues.toolbar.count.as_deref(), Some(copy::COUNTING));
        }
    }
    held.release();
    harness.settle_until(|_| todo_group(&harness).head.count_text != copy::COUNTING);
    harness.settle();

    let todo = todo_group(&harness);
    assert_eq!(todo.head.count_text, copy::about(total() as u64));
    assert_eq!(todo.head.count_text, "about 3,980");
    assert_eq!(todo.head.count_label, copy::about_issues(total() as u64));
    assert_eq!(view_count(&harness), Some(about_view_count(&harness)));
    assert!(!toolbar_view(&harness).count_quiet);
}

#[test]
fn a_project_with_thirty_seven_to_do_issues_shows_them_all_with_an_exact_header_and_no_count() {
    let (fake, harness) = large(46);
    select_project(&harness, LARGE);
    harness.settle_until(|_| todo_rows(&harness) == 37);
    harness.settle();

    let todo = todo_group(&harness);
    assert_eq!(todo.rows.len(), 37);
    assert_eq!(todo.head.count_text, "37");
    assert_eq!(todo.foot, None);
    assert_eq!(to_do_searches(&fake).len(), 1);
    assert_eq!(counts(&fake), 0);
}

#[test]
fn load_more_asks_ten_more_pages_from_the_kept_token_and_the_line_grows_per_page() {
    let (fake, harness) = cut_off_large();
    let held = fake.hold_todo_page(LARGE, 13);
    load_more(&harness);
    harness.settle_until(|_| todo_rows(&harness) == 1_200 && to_do_searches(&fake).len() == 13);
    harness.settle();

    let todo = todo_group(&harness);
    assert_eq!(todo.rows.len(), 1_200);
    assert_eq!(todo.foot, Some(more(1_200, copy::LOADING, false)));
    assert_eq!(
        copy::shown_of(1_200, Some(3_980)),
        "1,200 of about 3,980 shown"
    );
    held.release();
    await_foot(&harness, &cut_off_at(2_000));

    assert_eq!(todo_group(&harness).rows.len(), 2_000);
    assert_eq!(todo_group(&harness).foot, Some(cut_off_at(2_000)));
    let searches = to_do_searches(&fake);
    assert_eq!(pages_of(&fake, &searches), (1..=20).collect::<Vec<u32>>());
    assert_eq!(counts(&fake), 1);
}

#[test]
fn the_last_load_more_shows_every_to_do_issue_with_an_exact_header() {
    let (fake, harness) = large(1_500);
    let todo = scenarios::large_todo(1_500);
    select_project(&harness, LARGE);
    harness.settle_until(|_| todo_rows(&harness) == 1_000);
    harness.settle();
    load_more(&harness);
    harness.settle_until(|_| todo_rows(&harness) == todo);
    harness.settle();

    let group = todo_group(&harness);
    assert_eq!(group.rows.len(), todo);
    assert_eq!(group.foot, None);
    assert_eq!(group.head.count_text, copy::grouped(todo));
    assert_eq!(group.head.count_text, "1,194");
    assert_eq!(to_do_searches(&fake).len(), 12);
}

#[test]
fn a_failed_later_page_keeps_the_rows_and_try_again_asks_that_page_with_its_token() {
    let (fake, harness) = cut_off_large();
    fake.todo_fault(page_fails(12));
    load_more(&harness);
    await_foot(&harness, &page_failed(1_100));

    assert_eq!(todo_group(&harness).rows.len(), 1_100);
    assert_eq!(todo_group(&harness).foot, Some(page_failed(1_100)));
    assert_eq!(
        copy::page_not_loaded(1_100, Some(3_980)),
        "1,100 of about 3,980 shown. A page did not load."
    );
    assert_eq!(banner(&harness), None);
    let failed = to_do_searches(&fake).last().cloned().unwrap();
    fake.clear_todo_faults();
    harness.send(Intent::RetryListPage {
        list: ListId::IssuesToDo,
    });
    await_foot(&harness, &cut_off_at(2_000));

    assert_eq!(todo_group(&harness).rows.len(), 2_000);
    let searches = to_do_searches(&fake);
    assert_eq!(searches[12].token, failed.token);
    assert_eq!(pages_of(&fake, &searches[11..13]), [12, 12]);
    assert_eq!(searches.len(), 21);
}

#[test]
fn a_failed_first_page_shows_the_failure_in_the_group_and_try_again_loads_the_first_run() {
    let (fake, harness) = large(scenarios::LARGE_OPEN);
    fake.todo_fault(page_fails(1));
    select_project(&harness, LARGE);
    harness.settle_until(|_| matches!(foot_now(&harness), Some(GroupFoot::Failed { .. })));
    harness.settle();

    let line = copy::issues_failure_line(&JiraError::status(500, Vec::new()));
    assert_eq!(todo_group(&harness).rows, Vec::new());
    assert_eq!(todo_group(&harness).foot, Some(GroupFoot::Failed { line }));
    assert_ne!(group_summaries(&harness, IN_PROGRESS), Vec::<String>::new());
    fake.clear_todo_faults();
    harness.send(Intent::RetryList {
        list: ListId::IssuesToDo,
    });
    await_foot(&harness, &cut_off_at(1_000));

    assert_eq!(todo_group(&harness).rows.len(), 1_000);
    assert_eq!(to_do_searches(&fake).len(), 11);
}

#[test]
fn a_failed_fourth_page_keeps_three_hundred_rows_and_try_again_asks_pages_four_to_ten() {
    let (fake, harness) = large(scenarios::LARGE_OPEN);
    fake.todo_fault(page_fails(4));
    select_project(&harness, LARGE);
    await_foot(&harness, &page_failed(300));

    assert_eq!(todo_group(&harness).rows.len(), 300);
    assert_eq!(
        copy::page_not_loaded(300, Some(3_980)),
        "300 of about 3,980 shown. A page did not load."
    );
    fake.clear_todo_faults();
    harness.send(Intent::RetryListPage {
        list: ListId::IssuesToDo,
    });
    await_foot(&harness, &cut_off_at(1_000));

    let searches = to_do_searches(&fake);
    assert_eq!(
        pages_of(&fake, &searches[4..]),
        (4..=10).collect::<Vec<u32>>()
    );
}

#[test]
fn typing_on_a_cut_off_group_asks_jira_at_once_dims_the_group_then_lists_the_far_match() {
    let (fake, harness) = cut_off_large();
    let jql = to_do_jql(&harness, None, "export timeout");
    assert!(jql.contains("text ~ \"export timeout\""), "{jql}");
    let held = fake.hold_where(Call::SearchToDo, &jql);
    type_text(&harness, "export timeout");

    assert_eq!(searches_for(&fake, &jql), 1);
    let todo = todo_group(&harness);
    assert!(todo.dimmed);
    assert_eq!(todo.rows.len(), 1_000);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::FILTERING));
    held.release();
    harness.settle_until(|_| !todo_group(&harness).dimmed);
    harness.settle();

    assert_eq!(summaries(todo_group(&harness)), [scenarios::LARGE_MATCH]);
    assert_eq!(
        group_summaries(&harness, IN_PROGRESS),
        [scenarios::LARGE_RETRY]
    );
}

#[test]
fn choosing_bug_asks_jira_for_bugs_and_lists_bugs_past_the_first_thousand_rows() {
    let (fake, harness) = cut_off_large();
    let before = to_do_searches(&fake).len();
    let bug = support::type_id(toolbar_view(&harness).filters, "Bug").unwrap();
    choose_type(&harness, "Bug");
    harness.settle_until(|_| {
        !todo_group(&harness).dimmed
            && summaries(todo_group(&harness)).contains(&scenarios::LARGE_MATCH.to_owned())
    });
    harness.settle();

    let searches = to_do_searches(&fake);
    assert_eq!(searches[before].detail, to_do_jql(&harness, Some(&bug), ""));
    assert!(
        searches[before]
            .detail
            .contains(&format!("issuetype in ({bug})"))
    );
    let todo = todo_group(&harness);
    assert!(
        todo.rows
            .iter()
            .all(|row| row.issue_type.as_deref() == Some("Bug"))
    );
    assert!(
        todo.rows
            .iter()
            .any(|row| row.summary == scenarios::LARGE_MATCH)
    );
}

#[test]
fn a_whole_to_do_group_filters_on_screen_without_asking_jira() {
    let (fake, harness) = large(377);
    let todo = scenarios::large_todo(377);
    select_project(&harness, LARGE);
    harness.settle_until(|_| todo_rows(&harness) == todo);
    harness.settle();
    let before = to_do_searches(&fake).len();
    type_text(&harness, "Large issue 1");
    choose_type(&harness, "Bug");
    harness.settle();

    assert_eq!(to_do_searches(&fake).len(), before);
    let group = todo_group(&harness);
    assert!(!group.dimmed);
    assert!(group.rows.len() < todo);
    assert!(
        group
            .rows
            .iter()
            .all(|row| row.issue_type.as_deref() == Some("Bug"))
    );
    assert_eq!(group.head.count_text, group.rows.len().to_string());
    assert_eq!(
        view_count(&harness),
        Some(copy::exact_issues(
            group.rows.len() + other_row_keys(&harness).len()
        ))
    );
}

#[test]
fn ticking_a_value_pill_on_a_cut_off_group_asks_nothing_and_keeps_the_to_do_rows() {
    let (fake, harness) = cut_off_large();
    let before = to_do_searches(&fake).len();
    pick_value(&harness, Pill::Priority, "High");
    harness.settle();

    assert_eq!(to_do_searches(&fake).len(), before);
    let todo = todo_group(&harness);
    assert_eq!(todo.rows.len(), 1_000);
    assert!(!todo.dimmed);
}

#[test]
fn an_older_filter_answer_arriving_last_leaves_the_newer_rows_shown() {
    let (fake, harness) = cut_off_large();
    let older = to_do_jql(&harness, None, "export");
    let held = fake.hold_where(Call::SearchToDo, &older);
    type_text(&harness, "export");
    assert_eq!(searches_for(&fake, &older), 1);
    type_text(&harness, "export timeout");
    harness.settle_until(|_| !todo_group(&harness).dimmed);
    harness.settle();
    assert_eq!(summaries(todo_group(&harness)), [scenarios::LARGE_MATCH]);
    held.release();
    harness.settle();

    assert_eq!(summaries(todo_group(&harness)), [scenarios::LARGE_MATCH]);
    assert!(!todo_group(&harness).dimmed);
    assert_eq!(toolbar_view(&harness).filters.text, "export timeout");
}

#[test]
fn a_failed_filter_search_brings_back_the_earlier_rows_and_keeps_the_text() {
    let (fake, harness) = cut_off_large();
    fake.todo_fault(page_fails(1));
    type_text(&harness, "export timeout");
    harness.settle_until(|_| !todo_group(&harness).dimmed);
    harness.settle();

    let todo = todo_group(&harness);
    assert!(!todo.dimmed);
    assert_eq!(todo.rows.len(), 1_000);
    assert_eq!(todo.foot, Some(cut_off_at(1_000)));
    assert_eq!(other_row_keys(&harness).len(), 1);
    assert_eq!(view_count(&harness), Some(about_view_count(&harness)));
    assert_eq!(toolbar_view(&harness).filters.text, "export timeout");
}

#[test]
fn a_failed_count_reads_unavailable_and_the_next_load_more_counts_again() {
    let (fake, harness) = large(scenarios::LARGE_OPEN);
    fake.todo_fault(TodoFault::CountFails {
        project: LARGE.to_owned(),
    });
    select_project(&harness, LARGE);
    harness.settle_until(|_| {
        todo_now(&harness).is_some_and(|todo| todo.head.count_text == copy::COUNT_UNAVAILABLE)
            && todo_rows(&harness) == 1_000
    });
    harness.settle();

    let todo = todo_group(&harness);
    assert_eq!(todo.rows.len(), 1_000);
    assert_eq!(todo.head.count_text, copy::COUNT_UNAVAILABLE);
    assert_eq!(
        view_count(&harness).as_deref(),
        Some(copy::COUNT_UNAVAILABLE)
    );
    fake.clear_todo_faults();
    load_more(&harness);
    await_foot(&harness, &cut_off_at(2_000));

    assert_eq!(counts(&fake), 2);
    assert_eq!(
        todo_group(&harness).head.count_text,
        copy::about(total() as u64)
    );
}

#[test]
fn with_the_types_unknown_the_to_do_group_drops_epics_and_sub_tasks_and_asks_no_count() {
    let (fake, harness) = large(scenarios::LARGE_OPEN);
    let (epic, sub_task) = fake.with_world(|world| {
        (
            world.add_issue(LARGE, "Epic", "To-do epic", "To Do", "Highest"),
            world.add_issue(LARGE, "Sub-task", "To-do sub-task", "To Do", "Highest"),
        )
    });
    fake.refuse_next(Call::CreatableTypes, 500);
    select_project(&harness, LARGE);
    harness.settle_until(|_| to_do_searches(&fake).len() == 10 && todo_rows(&harness) > 0);
    harness.settle();

    let todo = todo_group(&harness);
    let keys: Vec<&str> = todo.rows.iter().map(|row| row.key.as_str()).collect();
    assert!(!keys.contains(&epic.as_str()), "{epic} listed");
    assert!(!keys.contains(&sub_task.as_str()), "{sub_task} listed");
    let shown = todo.rows.len();
    assert_eq!(todo.head.count_text, copy::shown_of(shown, None));
    assert_eq!(todo.head.count_label, copy::issues_shown(shown));
    let toolbar = toolbar_view(&harness);
    let others = other_row_keys(&harness).len();
    assert_eq!(toolbar.count, Some(copy::issues_shown(shown + others)));
    assert!(toolbar.count_quiet);
    assert_eq!(
        toolbar.filters.jql_note.as_deref(),
        Some(copy::NO_COUNT_ASKED)
    );
    assert_eq!(counts(&fake), 0);
    load_more(&harness);
    harness.settle_until(|_| to_do_searches(&fake).len() == 20);
    harness.settle();

    assert_eq!(counts(&fake), 0);
}

#[test]
fn text_no_to_do_issue_holds_shows_no_match_in_the_group_while_in_progress_keeps_its_row() {
    let (_fake, harness) = cut_off_large();
    type_text(&harness, "gateway");
    harness.settle_until(|_| matches!(foot_now(&harness), Some(GroupFoot::NoMatch { .. })));
    harness.settle();

    let todo = todo_group(&harness);
    assert_eq!(todo.rows, Vec::new());
    assert_eq!(
        todo.foot,
        Some(GroupFoot::NoMatch {
            line: copy::NO_MATCH.to_owned()
        })
    );
    assert!(group_summaries(&harness, IN_PROGRESS).contains(&scenarios::LARGE_STALL.to_owned()));
}

#[test]
fn the_query_tooltip_shows_the_to_do_jql_and_the_approximate_note_only_for_a_jira_list() {
    let (_fake, harness) = cut_off_large();
    let filters = toolbar_view(&harness).filters;
    assert_eq!(filters.jql, Some(to_do_jql(&harness, None, "")));
    assert_eq!(
        filters.jql_note.as_deref(),
        Some(copy::JIRA_COUNT_APPROXIMATE)
    );

    let (_fake, harness) = large(377);
    select_project(&harness, LARGE);
    harness.settle_until(|_| todo_rows(&harness) == scenarios::large_todo(377));
    harness.settle();
    assert_eq!(toolbar_view(&harness).filters.jql_note, None);
}

#[test]
fn a_limited_filter_search_counts_down_restarts_on_the_next_limit_then_lists_the_answer() {
    let (fake, harness) = cut_off_large();
    fake.todo_fault(limited(20, true, Some(2)));
    let jql = to_do_jql(&harness, None, "export timeout");
    type_text(&harness, "export timeout");

    assert_eq!(
        throttled_as(&harness, 20, 20),
        Some(ThrottleView {
            text: copy::throttle_line(20),
            label: copy::throttle_line(20),
        })
    );
    assert!(todo_group(&harness).dimmed);
    advance_seconds(&harness, 1);
    assert_eq!(throttle(&harness).unwrap().text, copy::throttle_line(19));
    advance_seconds(&harness, 19);
    harness.settle_until(|_| searches_for(&fake, &jql) == 2);
    assert_eq!(
        throttled_as(&harness, 20, 20).unwrap().text,
        copy::throttle_line(20)
    );
    advance_seconds(&harness, 1);
    assert_eq!(
        throttle(&harness),
        Some(ThrottleView {
            text: copy::throttle_line(19),
            label: copy::throttle_line(20),
        })
    );
    advance_seconds(&harness, 19);
    harness.settle_until(|_| throttle(&harness).is_none() && !todo_group(&harness).dimmed);
    harness.settle();

    assert_eq!(searches_for(&fake, &jql), 3);
    assert_eq!(throttle(&harness), None);
    assert_eq!(summaries(todo_group(&harness)), [scenarios::LARGE_MATCH]);
}

#[test]
fn a_limited_first_load_page_raises_no_throttle_line_and_still_loads() {
    let (fake, harness) = large(scenarios::LARGE_OPEN);
    fake.todo_fault(limited(20, false, Some(1)));
    drop(harness.published());
    select_project(&harness, LARGE);
    harness.settle_until(|_| to_do_searches(&fake).len() == 1);
    harness.settle();

    assert_eq!(throttle(&harness), None);
    assert_eq!(todo_group(&harness).foot, Some(GroupFoot::Loading));
    harness.advance(Duration::from_secs(20));
    await_foot(&harness, &cut_off_at(1_000));

    assert_eq!(todo_group(&harness).rows.len(), 1_000);
    let searches = to_do_searches(&fake);
    assert_eq!(pages_of(&fake, &searches[..2]), [1, 1]);
    for snapshot in harness.published() {
        if let Screen::Main(main) = snapshot.screen
            && let Some(issues) = main.issues
        {
            assert_eq!(issues.throttle, None);
        }
    }
}

#[test]
fn stop_ends_a_limited_filter_search_and_the_next_text_asks_afresh() {
    let (fake, harness) = cut_off_large();
    fake.todo_fault(limited(20, true, None));
    let jql = to_do_jql(&harness, None, "export timeout");
    type_text(&harness, "export timeout");
    throttled_as(&harness, 20, 20);
    harness.send(Intent::StopThrottle {
        list: ListId::IssuesToDo,
    });

    assert_eq!(throttle(&harness), None);
    let todo = todo_group(&harness);
    assert!(!todo.dimmed);
    assert_eq!(todo.rows.len(), 1_000);
    assert_eq!(view_count(&harness), Some(about_view_count(&harness)));
    assert_eq!(toolbar_view(&harness).filters.text, "export timeout");
    advance_seconds(&harness, 30);
    assert_eq!(searches_for(&fake, &jql), 1);
    fake.clear_todo_faults();
    let fresh = to_do_jql(&harness, None, "export");
    type_text(&harness, "export");
    harness.settle_until(|_| !todo_group(&harness).dimmed);
    harness.settle();

    assert_eq!(searches_for(&fake, &fresh), 1);
    assert!(summaries(todo_group(&harness)).contains(&scenarios::LARGE_MATCH.to_owned()));
}

#[test]
fn a_filter_answer_during_a_load_more_drops_that_press_and_shows_its_own_end() {
    let (fake, harness) = cut_off_large();
    let unfiltered = to_do_jql(&harness, None, "");
    let held = fake.hold_todo_page(LARGE, 13);
    load_more(&harness);
    harness.settle_until(|_| todo_rows(&harness) == 1_200 && to_do_searches(&fake).len() == 13);
    type_text(&harness, "export timeout");
    harness.settle_until(|_| !todo_group(&harness).dimmed);
    harness.settle();
    held.release();
    harness.settle();

    let todo = todo_group(&harness);
    assert_eq!(summaries(todo.clone()), [scenarios::LARGE_MATCH]);
    assert_eq!(todo.foot, None);
    assert_eq!(searches_for(&fake, &unfiltered), 13);
}

#[test]
fn a_filter_search_limited_four_times_ends_as_stop_does() {
    let (fake, harness) = cut_off_large();
    fake.todo_fault(limited(1, true, None));
    let jql = to_do_jql(&harness, None, "export timeout");
    type_text(&harness, "export timeout");
    throttled_as(&harness, 1, 1);
    advance_seconds(&harness, 10);
    harness.settle_until(|_| throttle(&harness).is_none() && !todo_group(&harness).dimmed);
    harness.settle();

    assert_eq!(throttle(&harness), None);
    let todo = todo_group(&harness);
    assert!(!todo.dimmed);
    assert_eq!(todo.rows.len(), 1_000);
    assert_eq!(view_count(&harness), Some(about_view_count(&harness)));
    assert_eq!(toolbar_view(&harness).filters.text, "export timeout");
    assert_eq!(searches_for(&fake, &jql), 4);
}

#[test]
fn a_switch_away_and_back_after_load_more_shows_the_kept_rows_then_a_first_run() {
    let (fake, harness) = cut_off_large();
    load_more(&harness);
    await_foot(&harness, &cut_off_at(2_000));
    select_project(&harness, "CASE");
    harness.settle();
    let before = to_do_searches(&fake).len();
    let held = fake.hold_todo_page(LARGE, 1);
    select_project(&harness, LARGE);
    assert_eq!(todo_rows(&harness), 2_000);
    harness.settle_until(|_| to_do_searches(&fake).len() > before);

    assert_eq!(todo_rows(&harness), 2_000);
    assert_eq!(
        foot_now(&harness),
        Some(more(2_000, copy::LOAD_MORE, false))
    );
    load_more(&harness);
    harness.settle();
    assert_eq!(to_do_searches(&fake).len(), before + 1);
    held.release();
    await_foot(&harness, &cut_off_at(1_000));

    assert_eq!(todo_group(&harness).rows.len(), 1_000);
    let searches = to_do_searches(&fake);
    assert_eq!(searches[before].token, None);
    assert_eq!(
        pages_of(&fake, &searches[before..]),
        (1..=10).collect::<Vec<u32>>()
    );
}

#[test]
fn a_filter_search_cut_short_by_epics_is_asked_again_on_return_and_its_answer_lands() {
    let (fake, harness) = cut_off_large();
    let jql = to_do_jql(&harness, None, "export timeout");
    let held = fake.hold_where(Call::SearchToDo, &jql);
    type_text(&harness, "export timeout");
    assert!(todo_group(&harness).dimmed);
    show_view(&harness, ViewKind::Epics);
    harness.settle();

    show_view(&harness, ViewKind::Issues);
    harness.settle_until(|_| searches_for(&fake, &jql) == 2);

    assert!(todo_group(&harness).dimmed);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::FILTERING));
    held.release();
    harness.settle_until(|_| !todo_group(&harness).dimmed);
    harness.settle();
    assert_eq!(summaries(todo_group(&harness)), [scenarios::LARGE_MATCH]);
    assert_eq!(view_count(&harness), Some(copy::about_issues(2)));
}

#[test]
fn leaving_during_the_first_load_and_coming_back_keeps_the_landed_rows_under_the_loading_line() {
    let (fake, harness) = large(scenarios::LARGE_OPEN);
    let third = fake.hold_todo_page(LARGE, 3);
    select_project(&harness, LARGE);
    harness.settle_until(|_| todo_rows(&harness) == 200 && to_do_searches(&fake).len() == 3);
    show_view(&harness, ViewKind::Epics);
    harness.settle();
    let first = fake.hold_todo_page(LARGE, 1);

    show_view(&harness, ViewKind::Issues);
    harness.settle_until(|_| to_do_searches(&fake).len() == 4);

    assert_eq!(todo_rows(&harness), 200);
    assert_eq!(foot_now(&harness), Some(GroupFoot::Loading));
    assert_eq!(pages_of(&fake, &to_do_searches(&fake)[3..]), [1]);
    first.release();
    third.release();
    await_foot(&harness, &cut_off_at(1_000));
}

#[test]
fn a_switch_back_to_a_filtered_group_dims_it_until_the_answer_for_the_cleared_filters_lands() {
    let (fake, harness) = cut_off_large();
    let unfiltered = to_do_jql(&harness, None, "");
    type_text(&harness, "export timeout");
    harness.settle_until(|_| todo_rows(&harness) == 1 && !todo_group(&harness).dimmed);
    harness.settle();
    select_project(&harness, "CASE");
    harness.settle();
    let held = fake.hold_where(Call::SearchToDo, &unfiltered);

    select_project(&harness, LARGE);
    harness.settle_until(|_| searches_for(&fake, &unfiltered) == 2);

    assert_eq!(toolbar_view(&harness).filters.text, "");
    assert!(todo_group(&harness).dimmed);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::FILTERING));
    held.release();
    await_foot(&harness, &cut_off_at(1_000));
    assert!(!todo_group(&harness).dimmed);
    assert_eq!(view_count(&harness), Some(about_view_count(&harness)));
}

#[test]
fn try_again_on_a_failed_page_is_disabled_while_a_revisit_refresh_runs() {
    let (fake, harness) = cut_off_large();
    fake.todo_fault(page_fails(12));
    load_more(&harness);
    await_foot(&harness, &page_failed(1_100));
    fake.clear_todo_faults();
    select_project(&harness, "CASE");
    harness.settle();
    let before = to_do_searches(&fake).len();
    let held = fake.hold_todo_page(LARGE, 1);

    select_project(&harness, LARGE);
    harness.settle_until(|_| to_do_searches(&fake).len() > before);

    assert_eq!(foot_now(&harness), Some(page_failed_with(1_100, false)));
    harness.send(Intent::RetryListPage {
        list: ListId::IssuesToDo,
    });
    harness.settle();
    assert_eq!(to_do_searches(&fake).len(), before + 1);
    held.release();
    await_foot(&harness, &cut_off_at(1_000));
}

#[test]
fn a_whole_group_narrowed_on_screen_stays_narrowed_and_undimmed_across_a_trip_to_board() {
    let (fake, harness) = large(377);
    let todo = scenarios::large_todo(377);
    select_project(&harness, LARGE);
    harness.settle_until(|_| todo_rows(&harness) == todo);
    harness.settle();
    type_text(&harness, "Large issue 1");
    harness.settle();
    let narrowed = todo_rows(&harness);
    assert!(narrowed < todo);
    let unfiltered = to_do_jql(&harness, None, "");
    let before = searches_for(&fake, &unfiltered);
    show_view(&harness, ViewKind::Board);
    harness.settle();

    show_view(&harness, ViewKind::Issues);

    assert!(!todo_group(&harness).dimmed);
    assert_eq!(todo_rows(&harness), narrowed);
    harness.settle_until(|_| searches_for(&fake, &unfiltered) > before);
    harness.settle();
    let group = todo_group(&harness);
    assert!(!group.dimmed);
    assert_eq!(group.rows.len(), narrowed);
    assert_eq!(
        view_count(&harness),
        Some(copy::exact_issues(
            narrowed + other_row_keys(&harness).len()
        ))
    );
    assert_eq!(
        searches_for(&fake, &to_do_jql(&harness, None, "Large issue 1")),
        0
    );
}

fn filtered_then_switched_away(fake: &FakeJira, harness: &CoreHarness) -> String {
    let unfiltered = to_do_jql(harness, None, "");
    type_text(harness, "export timeout");
    harness.settle_until(|_| todo_rows(harness) == 1 && !todo_group(harness).dimmed);
    harness.settle();
    select_project(harness, "CASE");
    harness.settle();
    assert!(searches_for(fake, &unfiltered) > 0);
    unfiltered
}

#[test]
fn a_revisit_whose_to_do_answer_lands_before_the_open_search_sends_one_to_do_search() {
    let (fake, harness) = cut_off_large();
    filtered_then_switched_away(&fake, &harness);
    let before = to_do_searches(&fake).len();
    let open = fake.hold(Call::Search);

    select_project(&harness, LARGE);
    await_foot(&harness, &cut_off_at(1_000));
    let landed = to_do_searches(&fake).len();
    open.release();
    harness.settle();

    assert_eq!(landed, before + 10);
    assert_eq!(to_do_searches(&fake).len(), landed);
    assert!(!todo_group(&harness).dimmed);
}

#[test]
fn a_revisit_whose_to_do_search_fails_first_stays_undimmed_and_sends_no_second_search() {
    let (fake, harness) = cut_off_large();
    let unfiltered = filtered_then_switched_away(&fake, &harness);
    let before = searches_for(&fake, &unfiltered);
    fake.todo_fault(page_fails(1));
    let open = fake.hold(Call::Search);

    select_project(&harness, LARGE);
    harness.settle_until(|_| {
        searches_for(&fake, &unfiltered) > before && !todo_group(&harness).dimmed
    });
    let asked = to_do_searches(&fake).len();
    open.release();
    harness.settle();

    assert!(!todo_group(&harness).dimmed);
    assert_eq!(to_do_searches(&fake).len(), asked);
    assert_eq!(todo_rows(&harness), 1);
    assert_eq!(
        view_count(&harness),
        Some(copy::about_issues(
            (1 + other_row_keys(&harness).len()) as u64
        ))
    );
}

#[test]
fn a_switch_back_during_a_filters_first_load_dims_the_group_until_the_cleared_filters_answer() {
    let (fake, harness) = cut_off_large();
    let unfiltered = to_do_jql(&harness, None, "");
    let filtered = to_do_jql(&harness, None, "Large issue");
    let second = fake.hold_todo_page(LARGE, 2);
    type_text(&harness, "Large issue");
    harness.settle_until(|_| searches_for(&fake, &filtered) == 2 && !todo_group(&harness).dimmed);
    assert_eq!(todo_rows(&harness), 100);
    select_project(&harness, "CASE");
    harness.settle();
    let held = fake.hold_where(Call::SearchToDo, &unfiltered);
    let before = searches_for(&fake, &unfiltered);

    select_project(&harness, LARGE);
    harness.settle_until(|_| searches_for(&fake, &unfiltered) > before);

    assert_eq!(toolbar_view(&harness).filters.text, "");
    assert!(todo_group(&harness).dimmed);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::FILTERING));
    second.release();
    held.release();
    await_foot(&harness, &cut_off_at(1_000));
    assert!(!todo_group(&harness).dimmed);
}

fn revisited_with_the_open_search_held(fake: &FakeJira, harness: &CoreHarness) -> Held {
    select_project(harness, "CASE");
    harness.settle();
    let open = fake.hold(Call::Search);
    select_project(harness, LARGE);
    open
}

#[test]
fn a_filter_typed_during_a_revisit_that_lands_first_is_searched_once() {
    let (fake, harness) = cut_off_large();
    let jql = to_do_jql(&harness, None, "export timeout");
    let open = revisited_with_the_open_search_held(&fake, &harness);

    type_text(&harness, "export timeout");
    harness.settle_until(|_| todo_rows(&harness) == 1 && !todo_group(&harness).dimmed);
    let asked = to_do_searches(&fake).len();
    open.release();
    harness.settle();

    assert_eq!(searches_for(&fake, &jql), 1);
    assert_eq!(to_do_searches(&fake).len(), asked);
    assert!(!todo_group(&harness).dimmed);
    assert_eq!(summaries(todo_group(&harness)), [scenarios::LARGE_MATCH]);
}

#[test]
fn a_filter_typed_during_a_revisit_that_fails_first_stays_undimmed_and_is_not_resent() {
    let (fake, harness) = cut_off_large();
    let jql = to_do_jql(&harness, None, "export timeout");
    let open = revisited_with_the_open_search_held(&fake, &harness);
    fake.todo_fault(page_fails(1));

    type_text(&harness, "export timeout");
    harness.settle_until(|_| searches_for(&fake, &jql) == 1 && !todo_group(&harness).dimmed);
    open.release();
    harness.settle();

    assert_eq!(searches_for(&fake, &jql), 1);
    assert!(!todo_group(&harness).dimmed);
    assert_eq!(todo_rows(&harness), 1_000);
}

fn left_during_the_first_load_with_the_count_held(
    fake: &FakeJira,
    harness: &CoreHarness,
    away: ViewKind,
) -> Held {
    let count = fake.hold(Call::CountIssues);
    let third = fake.hold_todo_page(LARGE, 3);
    select_project(harness, LARGE);
    harness.settle_until(|_| todo_rows(harness) == 200 && to_do_searches(fake).len() == 3);
    show_view(harness, away);
    harness.settle();
    third.release();
    harness.settle();
    count
}

fn return_to_a_failed_reload(fake: &FakeJira, harness: &CoreHarness, total: Option<u64>) {
    fake.todo_fault(page_fails(1));
    show_view(harness, ViewKind::Issues);
    let failed = GroupFoot::PageFailed {
        line: copy::page_not_loaded(200, total),
        enabled: true,
    };
    await_foot(harness, &failed);
    fake.clear_todo_faults();
}

fn try_again_sends_no_count(fake: &FakeJira, harness: &CoreHarness) {
    harness.send(Intent::RetryListPage {
        list: ListId::IssuesToDo,
    });
    harness.settle();
    assert_eq!(counts(fake), 1);
}

#[test]
fn a_count_answered_while_on_board_reads_about_n_on_return() {
    let (fake, harness) = large(scenarios::LARGE_OPEN);
    let count = left_during_the_first_load_with_the_count_held(&fake, &harness, ViewKind::Board);
    count.release();
    harness.settle();

    return_to_a_failed_reload(&fake, &harness, Some(total() as u64));

    assert_eq!(
        todo_group(&harness).head.count_text,
        copy::about(total() as u64)
    );
    try_again_sends_no_count(&fake, &harness);
}

#[test]
fn a_revisit_after_leaving_with_the_count_out_reads_counting_while_the_group_reloads() {
    let (fake, harness) = large(scenarios::LARGE_OPEN);
    let count = left_during_the_first_load_with_the_count_held(&fake, &harness, ViewKind::Epics);
    let first = fake.hold_todo_page(LARGE, 1);

    show_view(&harness, ViewKind::Issues);
    harness.settle_until(|_| to_do_searches(&fake).len() == 4);
    harness.settle();

    assert_eq!(todo_rows(&harness), 200);
    assert_eq!(todo_group(&harness).head.count_text, copy::COUNTING);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::COUNTING));
    first.release();
    count.release();
    await_foot(&harness, &cut_off_at(1_000));
    assert_eq!(
        todo_group(&harness).head.count_text,
        copy::about(total() as u64)
    );
}

fn first_load_under_a_limited_filter(fake: &FakeJira, harness: &CoreHarness, seconds: u64) -> Held {
    let third = fake.hold_todo_page(LARGE, 3);
    select_project(harness, LARGE);
    harness.settle_until(|_| todo_rows(harness) == 200 && to_do_searches(fake).len() == 3);
    fake.todo_fault(limited(seconds, true, None));
    type_text(harness, "export timeout");
    throttled_as(harness, seconds, seconds);
    third
}

fn assert_the_first_load_goes_on(harness: &CoreHarness, third: Held) {
    assert_eq!(throttle(harness), None);
    assert!(!todo_group(harness).dimmed);
    assert_eq!(todo_rows(harness), 200);
    assert_eq!(foot_now(harness), Some(GroupFoot::Loading));
    third.release();
    await_foot(harness, &cut_off_at(1_000));
}

#[test]
fn stop_during_the_first_load_keeps_the_loading_line_and_finishes_to_the_thousandth_row() {
    let (fake, harness) = large(scenarios::LARGE_OPEN);
    let third = first_load_under_a_limited_filter(&fake, &harness, 20);

    harness.send(Intent::StopThrottle {
        list: ListId::IssuesToDo,
    });
    harness.settle();

    assert_the_first_load_goes_on(&harness, third);
}

#[test]
fn a_filter_search_limited_four_times_during_the_first_load_lets_the_first_load_finish() {
    let (fake, harness) = large(scenarios::LARGE_OPEN);
    let third = first_load_under_a_limited_filter(&fake, &harness, 1);

    advance_seconds(&harness, 10);
    harness.settle_until(|_| throttle(&harness).is_none() && !todo_group(&harness).dimmed);
    harness.settle();

    assert_the_first_load_goes_on(&harness, third);
}

#[test]
fn a_count_held_across_a_trip_away_reads_counting_after_a_failed_reload_until_it_answers() {
    let (fake, harness) = large(scenarios::LARGE_OPEN);
    let count = left_during_the_first_load_with_the_count_held(&fake, &harness, ViewKind::Epics);

    return_to_a_failed_reload(&fake, &harness, None);

    assert_eq!(todo_group(&harness).head.count_text, copy::COUNTING);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::COUNTING));
    try_again_sends_no_count(&fake, &harness);
    count.release();
    harness.settle_until(|_| todo_group(&harness).head.count_text != copy::COUNTING);
    harness.settle();
    assert_eq!(
        todo_group(&harness).head.count_text,
        copy::about(total() as u64)
    );
    assert_eq!(counts(&fake), 1);
}
