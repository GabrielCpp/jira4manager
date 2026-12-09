#![allow(clippy::unwrap_used)]

use std::time::Duration;

use j4m_core::jql::ListQuery;
use j4m_core::snapshot::{
    FieldControl, GroupFoot, GroupKind, GroupView, IssuesState, ListId, Pill, Screen, ThrottleView,
    ViewKind,
};
use j4m_core::test_support::CoreHarness;
use j4m_core::{Intent, copy};
use jira_api::JiraError;
use jira_api::fake::{Call, FakeGroup, FakeJira, Held, ListFault, Recorded, scenarios};
use support::create::{choose_create_type, dialog, type_summary};
use support::{
    choose_type, group_foot, group_name, group_views, issues_view, main_view, more_foot, option_id,
    other_row_keys, page_failed_foot, pick_status, pick_value, requests_to, select, select_project,
    shown_group, signed_in_to, todo_group, toolbar_view, type_text,
};

mod support;

const LARGE: &str = "LARGE";
const IN_PROGRESS: &str = "In progress";
const WHOLE_PROGRESS: usize = 20;

fn total() -> usize {
    scenarios::large_todo(scenarios::LARGE_OPEN)
}

fn large(open: usize) -> (FakeJira, CoreHarness) {
    let fake = FakeJira::mockup_world();
    let to_do = scenarios::large_todo(open);
    let progress = (open - to_do).min(WHOLE_PROGRESS);
    let shape = scenarios::LargeShape {
        progress,
        ..scenarios::LargeShape::new(to_do + progress, to_do + progress)
    };
    scenarios::large_project(&fake, LARGE, shape);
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
    more_foot(GroupKind::ToDo, rows, total(), label, enabled)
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
        retry_name: copy::try_again_name(copy::TODO_GROUP),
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
                    .group_search(&request.detail, request.token.as_deref())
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
    ListQuery::of(GroupKind::ToDo, LARGE, &scope(harness), type_id, text).jql()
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
        list: ListId::Issues(GroupKind::ToDo),
    });
}

fn limited(seconds: u64, text_only: bool, times: Option<u32>) -> ListFault {
    ListFault::Limited {
        group: FakeGroup::ToDo,
        project: LARGE.to_owned(),
        seconds,
        text_only,
        times,
    }
}

fn page_fails(page: u32) -> ListFault {
    ListFault::PageFails {
        group: FakeGroup::ToDo,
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
    fake.list_fault(page_fails(12));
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
    fake.clear_list_faults();
    harness.send(Intent::RetryListPage {
        list: ListId::Issues(GroupKind::ToDo),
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
    fake.list_fault(page_fails(1));
    select_project(&harness, LARGE);
    harness.settle_until(|_| matches!(foot_now(&harness), Some(GroupFoot::Failed { .. })));
    harness.settle();

    let line = copy::issues_failure_line(&JiraError::status(500, Vec::new()));
    assert_eq!(todo_group(&harness).rows, Vec::new());
    assert_eq!(
        todo_group(&harness).foot,
        Some(GroupFoot::Failed {
            line,
            retry_name: copy::try_again_name(copy::TODO_GROUP),
        })
    );
    assert_ne!(group_summaries(&harness, IN_PROGRESS), Vec::<String>::new());
    fake.clear_list_faults();
    harness.send(Intent::RetryList {
        list: ListId::Issues(GroupKind::ToDo),
    });
    await_foot(&harness, &cut_off_at(1_000));

    assert_eq!(todo_group(&harness).rows.len(), 1_000);
    assert_eq!(to_do_searches(&fake).len(), 11);
}

#[test]
fn a_failed_fourth_page_keeps_three_hundred_rows_and_try_again_asks_pages_four_to_ten() {
    let (fake, harness) = large(scenarios::LARGE_OPEN);
    fake.list_fault(page_fails(4));
    select_project(&harness, LARGE);
    await_foot(&harness, &page_failed(300));

    assert_eq!(todo_group(&harness).rows.len(), 300);
    assert_eq!(
        copy::page_not_loaded(300, Some(3_980)),
        "300 of about 3,980 shown. A page did not load."
    );
    fake.clear_list_faults();
    harness.send(Intent::RetryListPage {
        list: ListId::Issues(GroupKind::ToDo),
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
    fake.list_fault(page_fails(1));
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
    fake.list_fault(ListFault::CountFails {
        group: FakeGroup::ToDo,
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
    fake.clear_list_faults();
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
    fake.list_fault(limited(20, true, Some(2)));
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
    fake.list_fault(limited(20, false, Some(1)));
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
    fake.list_fault(limited(20, true, None));
    let jql = to_do_jql(&harness, None, "export timeout");
    type_text(&harness, "export timeout");
    throttled_as(&harness, 20, 20);
    harness.send(Intent::StopThrottle);

    assert_eq!(throttle(&harness), None);
    let todo = todo_group(&harness);
    assert!(!todo.dimmed);
    assert_eq!(todo.rows.len(), 1_000);
    assert_eq!(view_count(&harness), Some(about_view_count(&harness)));
    assert_eq!(toolbar_view(&harness).filters.text, "export timeout");
    advance_seconds(&harness, 30);
    assert_eq!(searches_for(&fake, &jql), 1);
    fake.clear_list_faults();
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
    fake.list_fault(limited(1, true, None));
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
    assert_eq!(view_count(&harness), Some(copy::exact_issues(2)));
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
    fake.list_fault(page_fails(12));
    load_more(&harness);
    await_foot(&harness, &page_failed(1_100));
    fake.clear_list_faults();
    select_project(&harness, "CASE");
    harness.settle();
    let before = to_do_searches(&fake).len();
    let held = fake.hold_todo_page(LARGE, 1);

    select_project(&harness, LARGE);
    harness.settle_until(|_| to_do_searches(&fake).len() > before);

    assert_eq!(foot_now(&harness), Some(page_failed_with(1_100, false)));
    harness.send(Intent::RetryListPage {
        list: ListId::Issues(GroupKind::ToDo),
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
    let open = fake.hold(Call::ProjectStatuses);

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
    fake.list_fault(page_fails(1));
    let open = fake.hold(Call::ProjectStatuses);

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
        Some(copy::exact_issues(1 + other_row_keys(&harness).len()))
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
    let open = fake.hold(Call::ProjectStatuses);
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
    fake.list_fault(page_fails(1));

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
    fake.list_fault(page_fails(1));
    show_view(harness, ViewKind::Issues);
    let failed = GroupFoot::PageFailed {
        line: copy::page_not_loaded(200, total),
        enabled: true,
        retry_name: copy::try_again_name(copy::TODO_GROUP),
    };
    await_foot(harness, &failed);
    fake.clear_list_faults();
}

fn try_again_sends_no_count(fake: &FakeJira, harness: &CoreHarness) {
    harness.send(Intent::RetryListPage {
        list: ListId::Issues(GroupKind::ToDo),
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
    fake.list_fault(limited(seconds, true, None));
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

    harness.send(Intent::StopThrottle);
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

const FULL: &str = "FULL";
const WIDE: &str = "WIDE";
const FULL_PROGRESS: usize = 1_020;
const FULL_TODO: usize = 3_980;
const FULL_DONE: usize = 2_100;
const WIDE_PROGRESS: usize = 4_500;
const WIDE_TODO: usize = 2_500;
const TEXT: &str = "export timeout";

fn shaped(project: &str, shape: scenarios::LargeShape) -> (FakeJira, CoreHarness) {
    let fake = FakeJira::mockup_world();
    scenarios::large_project(&fake, project, shape);
    let harness = signed_in_to(&fake);
    (fake, harness)
}

fn full() -> (FakeJira, CoreHarness) {
    shaped(
        FULL,
        scenarios::LargeShape::new(scenarios::LARGE_OPEN, scenarios::LARGE_TOTAL),
    )
}

fn wide() -> (FakeJira, CoreHarness) {
    shaped(
        WIDE,
        scenarios::LargeShape {
            progress: WIDE_PROGRESS,
            ..scenarios::LargeShape::new(7_000, 7_000)
        },
    )
}

fn fake_group(kind: GroupKind) -> FakeGroup {
    match kind {
        GroupKind::InProgress => FakeGroup::InProgress,
        GroupKind::ToDo => FakeGroup::ToDo,
        GroupKind::Done => FakeGroup::Done,
    }
}

fn group_rows(harness: &CoreHarness, kind: GroupKind) -> usize {
    shown_group(harness, kind).map_or(0, |group| group.rows.len())
}

fn group_keys(harness: &CoreHarness, kind: GroupKind) -> Vec<String> {
    shown_group(harness, kind).map_or_else(Vec::new, |group| {
        group.rows.into_iter().map(|row| row.key).collect()
    })
}

fn await_group_foot(harness: &CoreHarness, kind: GroupKind, foot: &GroupFoot) {
    harness.settle_until(|_| group_foot(harness, kind).as_ref() == Some(foot));
    harness.settle();
}

fn cut_off_of(kind: GroupKind, rows: usize, total: usize) -> GroupFoot {
    more_foot(kind, rows, total, copy::LOAD_MORE, true)
}

fn load_more_foot(harness: &CoreHarness, kind: GroupKind) {
    harness.send(Intent::LoadMore {
        list: ListId::Issues(kind),
    });
}

fn call_of(kind: GroupKind) -> Call {
    match kind {
        GroupKind::ToDo => Call::SearchToDo,
        GroupKind::InProgress | GroupKind::Done => Call::Search,
    }
}

fn group_jql(harness: &CoreHarness, kind: GroupKind, project: &str, text: &str) -> String {
    ListQuery::of(kind, project, &scope(harness), None, text).jql()
}

fn group_searches(fake: &FakeJira, kind: GroupKind, jql: &str) -> Vec<Recorded> {
    requests_to(fake, call_of(kind))
        .into_iter()
        .filter(|request| request.detail == jql)
        .collect()
}

fn count_requests(fake: &FakeJira) -> usize {
    requests_to(fake, Call::CountIssues).len()
}

fn head_text(harness: &CoreHarness, kind: GroupKind) -> String {
    shown_group(harness, kind).map_or_else(String::new, |group| group.head.count_text)
}

fn opened_cut_off(project: &str, harness: &CoreHarness, totals: (usize, usize)) {
    select_project(harness, project);
    await_group_foot(
        harness,
        GroupKind::InProgress,
        &cut_off_of(GroupKind::InProgress, 1_000, totals.0),
    );
    await_group_foot(
        harness,
        GroupKind::ToDo,
        &cut_off_of(GroupKind::ToDo, 1_000, totals.1),
    );
}

fn full_cut_off() -> (FakeJira, CoreHarness) {
    let (fake, harness) = full();
    opened_cut_off(FULL, &harness, (FULL_PROGRESS, FULL_TODO));
    (fake, harness)
}

fn wide_cut_off() -> (FakeJira, CoreHarness) {
    let (fake, harness) = wide();
    opened_cut_off(WIDE, &harness, (WIDE_PROGRESS, WIDE_TODO));
    (fake, harness)
}

fn toggle_done(harness: &CoreHarness) {
    harness.send(Intent::ToggleShowDone);
}

fn jira_order(fake: &FakeJira, jql: &str) -> Vec<String> {
    let answer = fake
        .with_world(|world| world.search(jql, Some(5_000), &[], None))
        .unwrap();
    answer.body["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|issue| issue["key"].as_str().map(str::to_owned))
        .collect()
}

fn group_view_of(harness: &CoreHarness, kind: GroupKind) -> GroupView {
    shown_group(harness, kind).unwrap_or_else(|| panic!("expected the {kind:?} group"))
}

fn shown_names(harness: &CoreHarness) -> Vec<String> {
    group_views(harness)
        .into_iter()
        .map(|group| group.head.name)
        .collect()
}

#[test]
fn a_large_project_pages_in_progress_above_to_do_each_under_its_own_loading_foot_to_load_more() {
    let (fake, harness) = full();
    let progress_third = fake.hold_group_page(FakeGroup::InProgress, FULL, 3);
    let todo_third = fake.hold_group_page(FakeGroup::ToDo, FULL, 3);
    select_project(&harness, FULL);
    harness.settle_until(|_| {
        group_rows(&harness, GroupKind::InProgress) == 200
            && group_rows(&harness, GroupKind::ToDo) == 200
    });
    harness.settle();

    assert_eq!(shown_names(&harness), [IN_PROGRESS, copy::TODO_GROUP]);
    assert_eq!(group_rows(&harness, GroupKind::InProgress), 200);
    assert_eq!(group_rows(&harness, GroupKind::ToDo), 200);
    assert_eq!(
        group_foot(&harness, GroupKind::InProgress),
        Some(GroupFoot::Loading)
    );
    assert_eq!(
        group_foot(&harness, GroupKind::ToDo),
        Some(GroupFoot::Loading)
    );
    progress_third.release();
    todo_third.release();
    await_group_foot(
        &harness,
        GroupKind::InProgress,
        &cut_off_of(GroupKind::InProgress, 1_000, FULL_PROGRESS),
    );
    await_group_foot(
        &harness,
        GroupKind::ToDo,
        &cut_off_of(GroupKind::ToDo, 1_000, FULL_TODO),
    );

    let progress_jql = group_jql(&harness, GroupKind::InProgress, FULL, "");
    let todo_jql = group_jql(&harness, GroupKind::ToDo, FULL, "");
    assert!(progress_jql.contains("statusCategory = \"In Progress\""));
    let progress = group_searches(&fake, GroupKind::InProgress, &progress_jql);
    let todo = group_searches(&fake, GroupKind::ToDo, &todo_jql);
    assert_eq!(pages_of(&fake, &progress), (1..=10).collect::<Vec<u32>>());
    assert_eq!(pages_of(&fake, &todo), (1..=10).collect::<Vec<u32>>());
    assert_eq!(
        requests_to(&fake, Call::Search)
            .into_iter()
            .filter(|request| request.target == FULL)
            .count(),
        10
    );
    assert_eq!(
        requests_to(&fake, Call::SearchToDo)
            .into_iter()
            .filter(|request| request.target == FULL)
            .count(),
        10
    );
    assert_eq!(shown_names(&harness), [IN_PROGRESS, copy::TODO_GROUP]);
}

#[test]
fn with_every_count_held_both_headers_and_the_view_read_counting_then_about_their_counts() {
    let (fake, harness) = full();
    let held = fake.hold(Call::CountIssues);
    select_project(&harness, FULL);
    harness.settle_until(|_| {
        group_rows(&harness, GroupKind::InProgress) == 1_000
            && group_rows(&harness, GroupKind::ToDo) == 1_000
            && count_requests(&fake) == 2
    });
    harness.settle();

    assert_eq!(head_text(&harness, GroupKind::InProgress), copy::COUNTING);
    assert_eq!(head_text(&harness, GroupKind::ToDo), copy::COUNTING);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::COUNTING));
    held.release();
    harness.settle_until(|_| {
        head_text(&harness, GroupKind::InProgress) != copy::COUNTING
            && head_text(&harness, GroupKind::ToDo) != copy::COUNTING
    });
    harness.settle();

    assert_eq!(head_text(&harness, GroupKind::InProgress), "about 1,020");
    assert_eq!(head_text(&harness, GroupKind::ToDo), "about 3,980");
    assert_eq!(view_count(&harness).as_deref(), Some("about 5,000 issues"));
    assert_eq!(
        view_count(&harness),
        Some(copy::about_issues((FULL_PROGRESS + FULL_TODO) as u64))
    );
}

#[test]
fn an_in_progress_group_of_three_issues_shows_them_whole_with_an_exact_header_and_no_count() {
    let (fake, harness) = shaped(
        FULL,
        scenarios::LargeShape {
            progress: 3,
            ..scenarios::LargeShape::new(1_200, 1_200)
        },
    );
    select_project(&harness, FULL);
    await_group_foot(
        &harness,
        GroupKind::ToDo,
        &cut_off_of(GroupKind::ToDo, 1_000, 1_197),
    );

    let progress = group_view_of(&harness, GroupKind::InProgress);
    assert_eq!(progress.rows.len(), 3);
    assert_eq!(progress.head.count_text, "3");
    assert_eq!(progress.foot, None);
    let progress_count =
        ListQuery::of(GroupKind::InProgress, FULL, &scope(&harness), None, "").count_jql();
    assert_eq!(
        requests_to(&fake, Call::CountIssues)
            .into_iter()
            .filter(|request| request.detail == progress_count)
            .count(),
        0
    );
    assert_eq!(count_requests(&fake), 1);
}

#[test]
fn in_progress_and_in_review_rows_share_the_one_in_progress_group_in_jiras_order() {
    let (fake, harness) = shaped(
        FULL,
        scenarios::LargeShape {
            progress: 40,
            ..scenarios::LargeShape::new(100, 100)
        },
    );
    select_project(&harness, FULL);
    harness.settle_until(|_| group_rows(&harness, GroupKind::InProgress) == 40);
    harness.settle();

    let names = shown_names(&harness);
    assert!(!names.contains(&"In Review".to_owned()), "{names:?}");
    let progress = group_view_of(&harness, GroupKind::InProgress);
    let mut statuses: Vec<&str> = progress
        .rows
        .iter()
        .map(|row| row.status.as_str())
        .collect();
    statuses.sort_unstable();
    statuses.dedup();
    assert_eq!(statuses, ["In Progress", "In Review"]);
    let jql = group_jql(&harness, GroupKind::InProgress, FULL, "");
    assert_eq!(
        group_keys(&harness, GroupKind::InProgress),
        jira_order(&fake, &jql)
    );
    assert!(jql.ends_with("ORDER BY priority DESC, updated DESC"));
}

#[test]
fn show_done_adds_the_done_group_below_to_do_with_its_own_loading_foot_then_a_thousand_of_2_100() {
    let (fake, harness) = full_cut_off();
    let progress_keys = group_keys(&harness, GroupKind::InProgress);
    let todo_keys = group_keys(&harness, GroupKind::ToDo);
    let third = fake.hold_group_page(FakeGroup::Done, FULL, 3);
    toggle_done(&harness);
    harness.settle_until(|_| group_rows(&harness, GroupKind::Done) == 200);
    harness.settle();

    assert!(toolbar_view(&harness).show_done.on);
    assert_eq!(
        shown_names(&harness),
        [IN_PROGRESS, copy::TODO_GROUP, copy::DONE_GROUP]
    );
    assert_eq!(
        group_foot(&harness, GroupKind::Done),
        Some(GroupFoot::Loading)
    );
    assert_eq!(group_keys(&harness, GroupKind::InProgress), progress_keys);
    assert_eq!(group_keys(&harness, GroupKind::ToDo), todo_keys);
    let done_jql = group_jql(&harness, GroupKind::Done, FULL, "");
    assert!(done_jql.contains("statusCategory = Done AND updated >= -30d"));
    let first_pages = group_searches(&fake, GroupKind::Done, &done_jql)
        .into_iter()
        .filter(|request| request.token.is_none())
        .count();
    assert_eq!(first_pages, 1);
    third.release();
    await_group_foot(
        &harness,
        GroupKind::Done,
        &cut_off_of(GroupKind::Done, 1_000, FULL_DONE),
    );

    assert_eq!(
        copy::shown_of(1_000, Some(FULL_DONE as u64)),
        "1,000 of about 2,100 shown"
    );
    assert_eq!(group_keys(&harness, GroupKind::InProgress), progress_keys);
    assert_eq!(group_keys(&harness, GroupKind::ToDo), todo_keys);
    for kind in [GroupKind::InProgress, GroupKind::ToDo] {
        assert!(
            group_view_of(&harness, kind)
                .rows
                .iter()
                .all(|row| row.status != "Done")
        );
    }
    assert_eq!(group_searches(&fake, GroupKind::Done, &done_jql).len(), 10);
}

#[test]
fn show_done_under_typed_text_and_a_chosen_type_sends_the_done_search_with_both_clauses() {
    let (fake, harness) = full_cut_off();
    type_text(&harness, TEXT);
    choose_type(&harness, "Bug");
    harness.settle();
    let bug = support::type_id(toolbar_view(&harness).filters, "Bug").unwrap();
    toggle_done(&harness);
    harness.settle();

    let jql = ListQuery::of(GroupKind::Done, FULL, &scope(&harness), Some(&bug), TEXT).jql();
    assert!(jql.contains("text ~ \"export timeout\""), "{jql}");
    assert!(jql.contains(&format!("issuetype in ({bug})")), "{jql}");
    assert!(
        jql.contains("statusCategory = Done AND updated >= -30d"),
        "{jql}"
    );
    assert_eq!(group_searches(&fake, GroupKind::Done, &jql).len(), 1);
    let done_searches = requests_to(&fake, Call::Search)
        .into_iter()
        .filter(|request| request.detail.contains("statusCategory = Done"))
        .count();
    assert_eq!(done_searches, 1);
}

#[test]
fn show_done_off_with_the_done_page_and_count_held_drops_the_group_and_their_late_answers() {
    let (fake, harness) = full_cut_off();
    let second = fake.hold_group_page(FakeGroup::Done, FULL, 2);
    let count = fake.hold(Call::CountIssues);
    toggle_done(&harness);
    harness.settle_until(|_| {
        group_rows(&harness, GroupKind::Done) == 100 && count_requests(&fake) == 3
    });
    harness.settle();
    let before = fake.requests().len();
    let shown = group_views(&harness);

    toggle_done(&harness);

    assert!(!toolbar_view(&harness).show_done.on);
    assert_eq!(shown_names(&harness), [IN_PROGRESS, copy::TODO_GROUP]);
    let kept: Vec<GroupView> = shown
        .into_iter()
        .filter(|group| group.list != ListId::Issues(GroupKind::Done))
        .collect();
    assert_eq!(group_views(&harness), kept);
    assert_eq!(fake.requests().len(), before);
    second.release();
    count.release();
    harness.settle();

    assert_eq!(group_views(&harness), kept);
    assert_eq!(fake.requests().len(), before);
}

#[test]
fn an_empty_group_is_left_out_but_an_empty_to_do_says_so_and_no_open_issue_is_the_empty_view() {
    let fake = FakeJira::mockup_world();
    scenarios::large_project(
        &fake,
        "TODOS",
        scenarios::LargeShape {
            progress: 0,
            ..scenarios::LargeShape::new(30, 30)
        },
    );
    scenarios::large_project(
        &fake,
        "DOING",
        scenarios::LargeShape {
            progress: 30,
            ..scenarios::LargeShape::new(30, 30)
        },
    );
    scenarios::with_project_without_open_issues(&fake);
    let harness = signed_in_to(&fake);
    harness.settle();
    assert_eq!(
        issues_view(&harness).state,
        IssuesState::Empty { banner: None }
    );

    select_project(&harness, "TODOS");
    harness.settle_until(|_| group_rows(&harness, GroupKind::ToDo) == 30);
    harness.settle();
    assert_eq!(shown_names(&harness), [copy::TODO_GROUP]);

    select_project(&harness, "DOING");
    harness.settle_until(|_| group_rows(&harness, GroupKind::InProgress) == 30);
    harness.settle();
    assert_eq!(shown_names(&harness), [IN_PROGRESS, copy::TODO_GROUP]);
    let todo = group_view_of(&harness, GroupKind::ToDo);
    assert_eq!(todo.rows, Vec::new());
    assert_eq!(
        todo.foot,
        Some(GroupFoot::Empty {
            line: copy::NO_TO_DO_ISSUES.to_owned()
        })
    );
}

#[test]
fn in_progress_load_more_asks_ten_pages_from_its_token_and_four_presses_show_it_whole() {
    let (fake, harness) = wide_cut_off();
    let todo = group_view_of(&harness, GroupKind::ToDo);
    let todo_sent = requests_to(&fake, Call::SearchToDo).len();
    let jql = group_jql(&harness, GroupKind::InProgress, WIDE, "");
    load_more_foot(&harness, GroupKind::InProgress);
    await_group_foot(
        &harness,
        GroupKind::InProgress,
        &cut_off_of(GroupKind::InProgress, 2_000, WIDE_PROGRESS),
    );

    assert_eq!(group_rows(&harness, GroupKind::InProgress), 2_000);
    assert_eq!(
        copy::shown_of(2_000, Some(WIDE_PROGRESS as u64)),
        "2,000 of about 4,500 shown"
    );
    let searches = group_searches(&fake, GroupKind::InProgress, &jql);
    assert_eq!(searches.len(), 20);
    assert!(searches[10].token.is_some());
    assert_eq!(
        pages_of(&fake, &searches[10..]),
        (11..=20).collect::<Vec<u32>>()
    );
    assert_eq!(group_view_of(&harness, GroupKind::ToDo), todo);
    assert_eq!(requests_to(&fake, Call::SearchToDo).len(), todo_sent);

    for rows in [3_000, 4_000] {
        load_more_foot(&harness, GroupKind::InProgress);
        await_group_foot(
            &harness,
            GroupKind::InProgress,
            &cut_off_of(GroupKind::InProgress, rows, WIDE_PROGRESS),
        );
    }
    load_more_foot(&harness, GroupKind::InProgress);
    harness.settle_until(|_| group_rows(&harness, GroupKind::InProgress) == WIDE_PROGRESS);
    harness.settle();

    let progress = group_view_of(&harness, GroupKind::InProgress);
    assert_eq!(progress.rows.len(), WIDE_PROGRESS);
    assert_eq!(progress.foot, None);
    assert_eq!(progress.head.count_text, "4,500");
    assert_eq!(group_searches(&fake, GroupKind::InProgress, &jql).len(), 45);
}

#[test]
fn a_held_in_progress_page_disables_its_button_while_to_do_load_more_runs_at_once() {
    let (fake, harness) = wide_cut_off();
    let held = fake.hold_group_page(FakeGroup::InProgress, WIDE, 12);
    load_more_foot(&harness, GroupKind::InProgress);
    harness.settle_until(|_| group_rows(&harness, GroupKind::InProgress) == 1_100);
    harness.settle();

    assert_eq!(
        group_foot(&harness, GroupKind::InProgress),
        Some(more_foot(
            GroupKind::InProgress,
            1_100,
            WIDE_PROGRESS,
            copy::LOADING,
            false
        ))
    );
    let todo_sent = requests_to(&fake, Call::SearchToDo).len();
    load_more_foot(&harness, GroupKind::ToDo);
    await_group_foot(
        &harness,
        GroupKind::ToDo,
        &cut_off_of(GroupKind::ToDo, 2_000, WIDE_TODO),
    );
    assert_eq!(requests_to(&fake, Call::SearchToDo).len(), todo_sent + 10);
    assert_eq!(group_rows(&harness, GroupKind::InProgress), 1_100);
    assert_eq!(
        group_foot(&harness, GroupKind::InProgress),
        Some(more_foot(
            GroupKind::InProgress,
            1_100,
            WIDE_PROGRESS,
            copy::LOADING,
            false
        ))
    );
    held.release();
    await_group_foot(
        &harness,
        GroupKind::InProgress,
        &cut_off_of(GroupKind::InProgress, 2_000, WIDE_PROGRESS),
    );
}

#[test]
fn a_failed_twelfth_in_progress_page_keeps_its_rows_and_try_again_asks_it_with_its_token() {
    let (fake, harness) = wide_cut_off();
    let todo = group_view_of(&harness, GroupKind::ToDo);
    let jql = group_jql(&harness, GroupKind::InProgress, WIDE, "");
    fake.list_fault(ListFault::PageFails {
        group: FakeGroup::InProgress,
        project: WIDE.to_owned(),
        page: 12,
    });
    load_more_foot(&harness, GroupKind::InProgress);
    let failed = page_failed_foot(GroupKind::InProgress, 1_100, WIDE_PROGRESS);
    await_group_foot(&harness, GroupKind::InProgress, &failed);

    assert_eq!(group_rows(&harness, GroupKind::InProgress), 1_100);
    assert_eq!(group_view_of(&harness, GroupKind::ToDo), todo);
    assert_eq!(banner(&harness), None);
    let asked = group_searches(&fake, GroupKind::InProgress, &jql);
    assert_eq!(asked.len(), 12);
    fake.clear_list_faults();
    harness.send(Intent::RetryListPage {
        list: ListId::Issues(GroupKind::InProgress),
    });
    await_group_foot(
        &harness,
        GroupKind::InProgress,
        &cut_off_of(GroupKind::InProgress, 2_000, WIDE_PROGRESS),
    );

    let searches = group_searches(&fake, GroupKind::InProgress, &jql);
    assert_eq!(searches.len(), 21);
    assert_eq!(searches[12].token, asked[11].token);
    assert_eq!(
        pages_of(&fake, &searches[11..]),
        [12, 12, 13, 14, 15, 16, 17, 18, 19, 20]
    );
    assert_eq!(group_rows(&harness, GroupKind::InProgress), 2_000);
}

fn failed_first(kind: GroupKind) -> GroupFoot {
    GroupFoot::Failed {
        line: copy::issues_failure_line(&JiraError::status(500, Vec::new())),
        retry_name: copy::try_again_name(group_name(kind)),
    }
}

fn first_page_fails(kind: GroupKind) -> ListFault {
    ListFault::PageFails {
        group: fake_group(kind),
        project: FULL.to_owned(),
        page: 1,
    }
}

#[test]
fn a_failed_first_in_progress_page_fails_that_group_alone_and_try_again_restarts_its_first_run() {
    let (fake, harness) = full();
    fake.list_fault(first_page_fails(GroupKind::InProgress));
    select_project(&harness, FULL);
    await_group_foot(
        &harness,
        GroupKind::ToDo,
        &cut_off_of(GroupKind::ToDo, 1_000, FULL_TODO),
    );
    await_group_foot(
        &harness,
        GroupKind::InProgress,
        &failed_first(GroupKind::InProgress),
    );

    assert_eq!(
        failed_first(GroupKind::InProgress),
        GroupFoot::Failed {
            line: copy::issues_failure_line(&JiraError::status(500, Vec::new())),
            retry_name: copy::try_again_name("In progress"),
        }
    );
    assert_eq!(group_rows(&harness, GroupKind::InProgress), 0);
    assert_eq!(group_rows(&harness, GroupKind::ToDo), 1_000);
    assert_eq!(banner(&harness), None);
    fake.clear_list_faults();
    let jql = group_jql(&harness, GroupKind::InProgress, FULL, "");
    harness.send(Intent::RetryList {
        list: ListId::Issues(GroupKind::InProgress),
    });
    await_group_foot(
        &harness,
        GroupKind::InProgress,
        &cut_off_of(GroupKind::InProgress, 1_000, FULL_PROGRESS),
    );

    let searches = group_searches(&fake, GroupKind::InProgress, &jql);
    assert_eq!(searches.len(), 11);
    assert_eq!(searches[1].token, None);
    assert_eq!(
        pages_of(&fake, &searches[1..]),
        (1..=10).collect::<Vec<u32>>()
    );
}

#[test]
fn a_failed_first_done_page_fails_the_done_group_alone_and_try_again_restarts_it_with_show_done_on()
{
    let (fake, harness) = full_cut_off();
    let progress = group_view_of(&harness, GroupKind::InProgress);
    let todo = group_view_of(&harness, GroupKind::ToDo);
    fake.list_fault(first_page_fails(GroupKind::Done));
    toggle_done(&harness);
    await_group_foot(&harness, GroupKind::Done, &failed_first(GroupKind::Done));

    assert!(toolbar_view(&harness).show_done.on);
    assert_eq!(group_rows(&harness, GroupKind::Done), 0);
    assert_eq!(group_view_of(&harness, GroupKind::InProgress), progress);
    assert_eq!(group_view_of(&harness, GroupKind::ToDo), todo);
    assert_eq!(banner(&harness), None);
    fake.clear_list_faults();
    harness.send(Intent::RetryList {
        list: ListId::Issues(GroupKind::Done),
    });
    await_group_foot(
        &harness,
        GroupKind::Done,
        &cut_off_of(GroupKind::Done, 1_000, FULL_DONE),
    );

    assert!(toolbar_view(&harness).show_done.on);
    let jql = group_jql(&harness, GroupKind::Done, FULL, "");
    assert_eq!(group_searches(&fake, GroupKind::Done, &jql).len(), 11);
}

#[test]
fn a_failed_in_progress_count_reads_unavailable_until_load_more_counts_again() {
    let (fake, harness) = wide();
    fake.list_fault(ListFault::CountFails {
        group: FakeGroup::InProgress,
        project: WIDE.to_owned(),
    });
    select_project(&harness, WIDE);
    harness.settle_until(|_| {
        head_text(&harness, GroupKind::InProgress) == copy::COUNT_UNAVAILABLE
            && group_rows(&harness, GroupKind::InProgress) == 1_000
    });
    harness.settle();

    assert_eq!(group_rows(&harness, GroupKind::InProgress), 1_000);
    assert_eq!(
        view_count(&harness).as_deref(),
        Some(copy::COUNT_UNAVAILABLE)
    );
    fake.clear_list_faults();
    let count = fake.hold(Call::CountIssues);
    let counted = count_requests(&fake);
    load_more_foot(&harness, GroupKind::InProgress);
    harness.settle_until(|_| count_requests(&fake) == counted + 1);
    harness.settle();

    assert_eq!(head_text(&harness, GroupKind::InProgress), copy::COUNTING);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::COUNTING));
    count.release();
    harness.settle_until(|_| head_text(&harness, GroupKind::InProgress) != copy::COUNTING);
    harness.settle();

    assert_eq!(
        head_text(&harness, GroupKind::InProgress),
        copy::about(WIDE_PROGRESS as u64)
    );
    await_group_foot(
        &harness,
        GroupKind::InProgress,
        &cut_off_of(GroupKind::InProgress, 2_000, WIDE_PROGRESS),
    );
}

fn create_issue(harness: &CoreHarness, summary: &str, priority: &str) {
    harness.send(Intent::OpenCreate);
    harness.settle_until(|_| dialog(harness).can_create());
    choose_create_type(harness, "Task");
    harness
        .settle_until(|_| dialog(harness).can_create() && dialog(harness).line.ends_with("Task"));
    type_summary(harness, summary);
    let field = dialog(harness)
        .fields
        .unwrap()
        .rows
        .into_iter()
        .find(|row| row.name == "Priority")
        .unwrap();
    if let FieldControl::Radio(options) = field.control {
        let option = options
            .into_iter()
            .find(|option| option.label == priority)
            .unwrap();
        harness.send(Intent::ChooseCreateOption {
            id: field.id,
            option: Some(option.token),
        });
    } else {
        harness.send(Intent::OpenCreateList { id: field.id });
        harness.settle_until(|_| {
            dialog(harness)
                .list
                .is_some_and(|list| list.rows.iter().any(|row| row.label == priority))
        });
        let row = dialog(harness)
            .list
            .unwrap()
            .rows
            .into_iter()
            .find(|row| row.label == priority)
            .unwrap();
        harness.send(Intent::ChooseCreateListRow { token: row.token });
    }
    harness.send(Intent::SubmitCreate);
    harness.settle_until(
        |snapshot| matches!(&snapshot.screen, Screen::Main(main) if main.create.is_none()),
    );
    harness.settle();
}

#[test]
fn a_created_high_issue_sits_above_loaded_rows_of_its_priority_and_moves_the_header_without_a_count()
 {
    let (fake, harness) = full_cut_off();
    let before = group_view_of(&harness, GroupKind::ToDo);
    let counted = count_requests(&fake);
    create_issue(&harness, "Created in the large project", "High");

    let todo = group_view_of(&harness, GroupKind::ToDo);
    let key = support::create::made_once(&fake, FULL, "Created in the large project").key;
    let at = todo.rows.iter().position(|row| row.key == key).unwrap();
    let highest = before
        .rows
        .iter()
        .filter(|row| row.priority.as_deref() == Some("Highest"))
        .count();
    assert!(highest < before.rows.len());
    assert_eq!(at, highest);
    assert_eq!(todo.rows[at].priority.as_deref(), Some("High"));
    assert_eq!(todo.rows[at + 1].priority.as_deref(), Some("High"));
    assert_eq!(todo.head.count_text, "about 3,981");
    assert_eq!(count_requests(&fake), counted);
}

#[test]
fn a_created_issue_its_jira_filtered_group_leaves_out_is_named_hidden_by_the_filters() {
    let (fake, harness) = full_cut_off();
    type_text(&harness, TEXT);
    harness.settle_until(|_| !group_view_of(&harness, GroupKind::ToDo).dimmed);
    harness.settle();
    let before = group_view_of(&harness, GroupKind::ToDo);

    create_issue(&harness, "Unrelated chore", "High");

    let key = support::create::made_once(&fake, FULL, "Unrelated chore").key;
    assert_eq!(
        support::message_text(&harness).as_deref(),
        Some(copy::created_hidden(&key).as_str())
    );
    let after = group_view_of(&harness, GroupKind::ToDo);
    assert!(after.rows.iter().all(|row| row.key != key));
    assert_eq!(after.head.count_text, before.head.count_text);
}

#[test]
fn a_created_issue_its_failed_group_could_not_take_is_not_called_hidden_by_the_filters() {
    let (fake, harness) = full();
    fake.list_fault(first_page_fails(GroupKind::ToDo));
    select_project(&harness, FULL);
    await_group_foot(&harness, GroupKind::ToDo, &failed_first(GroupKind::ToDo));
    harness.settle();

    create_issue(&harness, "Created into a failed group", "High");

    let key = support::create::made_once(&fake, FULL, "Created into a failed group").key;
    assert_eq!(
        support::message_text(&harness).as_deref(),
        Some(copy::created_toast(&key).as_str())
    );
}

#[test]
fn a_created_issue_a_pending_search_matches_is_not_called_hidden_by_the_filters() {
    let (fake, harness) = full_cut_off();
    type_text(&harness, TEXT);
    harness.settle_until(|_| !group_view_of(&harness, GroupKind::ToDo).dimmed);
    harness.settle();
    let chore_jql = group_jql(&harness, GroupKind::ToDo, FULL, "chore");
    let held = fake.hold_where(Call::SearchToDo, &chore_jql);
    type_text(&harness, "chore");
    harness.settle_until(|_| group_view_of(&harness, GroupKind::ToDo).dimmed);

    create_issue(&harness, "Unrelated chore", "High");

    let key = support::create::made_once(&fake, FULL, "Unrelated chore").key;
    assert_eq!(
        support::message_text(&harness).as_deref(),
        Some(copy::created_toast(&key).as_str())
    );
    held.release();
}

#[test]
fn a_status_change_moves_the_row_between_groups_at_once_and_into_hidden_done_out_of_the_view() {
    let (fake, harness) = full_cut_off();
    let counted = count_requests(&fake);
    let keys = group_keys(&harness, GroupKind::ToDo);
    let (started, finished) = (keys[0].clone(), keys[1].clone());
    select(&harness, &started);
    harness.settle();
    let in_progress = option_id(&harness, "In Progress");
    pick_status(&harness, &started, &in_progress);

    assert!(!group_keys(&harness, GroupKind::ToDo).contains(&started));
    assert!(group_keys(&harness, GroupKind::InProgress).contains(&started));
    assert_eq!(head_text(&harness, GroupKind::InProgress), "about 1,021");
    assert_eq!(head_text(&harness, GroupKind::ToDo), "about 3,979");
    harness.settle();
    select(&harness, &finished);
    harness.settle();
    let done = option_id(&harness, "Done");
    pick_status(&harness, &finished, &done);

    let all: Vec<String> = group_views(&harness)
        .into_iter()
        .flat_map(|group| group.rows)
        .map(|row| row.key)
        .collect();
    assert!(!all.contains(&finished));
    assert_eq!(shown_names(&harness), [IN_PROGRESS, copy::TODO_GROUP]);
    assert_eq!(head_text(&harness, GroupKind::ToDo), "about 3,978");
    harness.settle();
    assert!(group_keys(&harness, GroupKind::InProgress).contains(&started));
    assert_eq!(count_requests(&fake), counted);
}

#[test]
fn typing_on_a_cut_off_in_progress_group_asks_jira_for_it_alone_and_narrows_to_do_on_screen() {
    let (fake, harness) = shaped(
        FULL,
        scenarios::LargeShape {
            progress: 1_250,
            ..scenarios::LargeShape::new(1_300, 1_300)
        },
    );
    select_project(&harness, FULL);
    await_group_foot(
        &harness,
        GroupKind::InProgress,
        &cut_off_of(GroupKind::InProgress, 1_000, 1_250),
    );
    harness.settle_until(|_| group_rows(&harness, GroupKind::ToDo) == 50);
    harness.settle();
    let todo_sent = requests_to(&fake, Call::SearchToDo).len();
    let jql = group_jql(&harness, GroupKind::InProgress, FULL, TEXT);
    type_text(&harness, TEXT);
    harness.settle_until(|_| !group_view_of(&harness, GroupKind::InProgress).dimmed);
    harness.settle();

    assert!(jql.contains("text ~ \"export timeout\""), "{jql}");
    assert_eq!(group_searches(&fake, GroupKind::InProgress, &jql).len(), 1);
    assert_eq!(requests_to(&fake, Call::SearchToDo).len(), todo_sent);
    assert_eq!(
        summaries(group_view_of(&harness, GroupKind::InProgress)),
        [scenarios::LARGE_RETRY]
    );
    let todo = group_view_of(&harness, GroupKind::ToDo);
    assert!(!todo.dimmed);
    assert_eq!(summaries(todo), [scenarios::LARGE_MATCH]);
}

#[test]
fn an_older_text_answer_for_both_groups_arriving_last_leaves_the_newer_rows() {
    let (fake, harness) = full_cut_off();
    let progress_older = group_jql(&harness, GroupKind::InProgress, FULL, "export");
    let todo_older = group_jql(&harness, GroupKind::ToDo, FULL, "export");
    let progress_held = fake.hold_where(Call::Search, &progress_older);
    let todo_held = fake.hold_where(Call::SearchToDo, &todo_older);
    type_text(&harness, "export");
    harness.settle_until(|_| {
        group_searches(&fake, GroupKind::InProgress, &progress_older).len() == 1
            && group_searches(&fake, GroupKind::ToDo, &todo_older).len() == 1
    });
    type_text(&harness, TEXT);
    harness.settle_until(|_| {
        !group_view_of(&harness, GroupKind::InProgress).dimmed
            && !group_view_of(&harness, GroupKind::ToDo).dimmed
    });
    harness.settle();
    progress_held.release();
    todo_held.release();
    harness.settle();

    assert_eq!(
        summaries(group_view_of(&harness, GroupKind::InProgress)),
        [scenarios::LARGE_RETRY]
    );
    assert_eq!(
        summaries(group_view_of(&harness, GroupKind::ToDo)),
        [scenarios::LARGE_MATCH]
    );
    assert!(!group_view_of(&harness, GroupKind::InProgress).dimmed);
    assert!(!group_view_of(&harness, GroupKind::ToDo).dimmed);
}

fn limited_on(kind: GroupKind, seconds: u64) -> ListFault {
    ListFault::Limited {
        group: fake_group(kind),
        project: FULL.to_owned(),
        seconds,
        text_only: true,
        times: None,
    }
}

#[test]
fn two_limited_text_searches_show_one_throttle_line_and_stop_keeps_each_groups_rows() {
    let (fake, harness) = full_cut_off();
    let progress = group_keys(&harness, GroupKind::InProgress);
    let todo = group_keys(&harness, GroupKind::ToDo);
    let progress_jql = group_jql(&harness, GroupKind::InProgress, FULL, TEXT);
    let todo_jql = group_jql(&harness, GroupKind::ToDo, FULL, TEXT);
    fake.list_fault(limited_on(GroupKind::InProgress, 20));
    fake.list_fault(limited_on(GroupKind::ToDo, 12));
    let todo_held = fake.hold_where(Call::SearchToDo, &todo_jql);
    type_text(&harness, TEXT);
    throttled_as(&harness, 20, 20);
    todo_held.release();
    throttled_as(&harness, 12, 20);

    assert_eq!(
        throttle(&harness),
        Some(ThrottleView {
            text: copy::throttle_line(12),
            label: copy::throttle_line(20),
        })
    );
    assert!(group_view_of(&harness, GroupKind::InProgress).dimmed);
    assert!(group_view_of(&harness, GroupKind::ToDo).dimmed);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::FILTERING));
    harness.send(Intent::StopThrottle);

    assert_eq!(throttle(&harness), None);
    assert!(!group_view_of(&harness, GroupKind::InProgress).dimmed);
    assert!(!group_view_of(&harness, GroupKind::ToDo).dimmed);
    assert_eq!(group_keys(&harness, GroupKind::InProgress), progress);
    assert_eq!(group_keys(&harness, GroupKind::ToDo), todo);
    advance_seconds(&harness, 30);
    harness.settle();
    assert_eq!(
        group_searches(&fake, GroupKind::InProgress, &progress_jql).len(),
        1
    );
    assert_eq!(group_searches(&fake, GroupKind::ToDo, &todo_jql).len(), 1);
    assert_eq!(throttle(&harness), None);
}

#[test]
fn the_production_queue_keeps_at_most_four_requests_in_flight_while_issues_opens() {
    let fake = FakeJira::mockup_world();
    scenarios::large_project(
        &fake,
        FULL,
        scenarios::LargeShape::new(scenarios::LARGE_OPEN, scenarios::LARGE_TOTAL),
    );
    let harness = CoreHarness::builder().jira(fake.clone()).queued().start();
    harness.sign_in();
    harness.settle();
    let count = fake.hold(Call::CountIssues);
    let reads = fake.hold_on(Call::ProjectStatuses, FULL);
    select_project(&harness, FULL);
    harness.settle_until(|_| !requests_to(&fake, Call::ProjectStatuses).is_empty());
    reads.release();
    harness.settle_until(|_| matches!(issues_view(&harness).state, IssuesState::Groups { .. }));
    toggle_done(&harness);
    harness.settle_until(|_| {
        [GroupKind::InProgress, GroupKind::ToDo, GroupKind::Done]
            .into_iter()
            .all(|kind| group_rows(&harness, kind) == 1_000)
            && count_requests(&fake) == 3
    });
    harness.settle();

    assert!(toolbar_view(&harness).show_done.on);
    assert!(fake.peak_in_flight() <= 4, "{}", fake.peak_in_flight());
    assert_eq!(fake.peak_in_flight(), 4);
    count.release();
}

#[test]
fn a_return_shows_the_kept_rows_at_once_then_one_refresh_runs_per_shown_group() {
    let (fake, harness) = shaped(
        WIDE,
        scenarios::LargeShape {
            progress: WIDE_PROGRESS,
            ..scenarios::LargeShape::new(7_000, 10_000)
        },
    );
    opened_cut_off(WIDE, &harness, (WIDE_PROGRESS, WIDE_TODO));
    load_more_foot(&harness, GroupKind::InProgress);
    await_group_foot(
        &harness,
        GroupKind::InProgress,
        &cut_off_of(GroupKind::InProgress, 2_000, WIDE_PROGRESS),
    );
    toggle_done(&harness);
    await_group_foot(
        &harness,
        GroupKind::Done,
        &cut_off_of(GroupKind::Done, 1_000, FULL_DONE),
    );
    let jqls: Vec<(GroupKind, String)> = [GroupKind::InProgress, GroupKind::ToDo, GroupKind::Done]
        .into_iter()
        .map(|kind| (kind, group_jql(&harness, kind, WIDE, "")))
        .collect();
    let firsts = |fake: &FakeJira| -> Vec<usize> {
        jqls.iter()
            .map(|(kind, jql)| {
                group_searches(fake, *kind, jql)
                    .into_iter()
                    .filter(|request| request.token.is_none())
                    .count()
            })
            .collect()
    };
    let rows_by_group = |harness: &CoreHarness| -> Vec<(String, Vec<String>)> {
        group_views(harness)
            .into_iter()
            .map(|group| {
                (
                    group.head.name,
                    group.rows.into_iter().map(|row| row.key).collect(),
                )
            })
            .collect()
    };
    let kept = rows_by_group(&harness);
    assert_eq!(kept.len(), 3);
    select_project(&harness, "CASE");
    harness.settle();
    let before = firsts(&fake);
    let reads = fake.hold_on(Call::ProjectStatuses, WIDE);

    select_project(&harness, WIDE);

    assert_eq!(rows_by_group(&harness), kept);
    assert_eq!(firsts(&fake), before);
    reads.release();
    let expected: Vec<usize> = before.iter().map(|sent| sent + 1).collect();
    harness.settle_until(|_| firsts(&fake) == expected);
    await_group_foot(
        &harness,
        GroupKind::InProgress,
        &cut_off_of(GroupKind::InProgress, 1_000, WIDE_PROGRESS),
    );
    harness.settle();

    assert_eq!(firsts(&fake), expected);
    assert_eq!(group_rows(&harness, GroupKind::ToDo), 1_000);
    assert_eq!(group_rows(&harness, GroupKind::Done), 1_000);
}

#[test]
fn two_groups_throttled_with_different_waits_ask_again_together_when_the_latest_countdown_ends() {
    let (fake, harness) = full_cut_off();
    let progress_jql = group_jql(&harness, GroupKind::InProgress, FULL, TEXT);
    let todo_jql = group_jql(&harness, GroupKind::ToDo, FULL, TEXT);
    let asked = |fake: &FakeJira| {
        (
            group_searches(fake, GroupKind::InProgress, &progress_jql).len(),
            group_searches(fake, GroupKind::ToDo, &todo_jql).len(),
        )
    };
    for (kind, seconds) in [(GroupKind::InProgress, 30), (GroupKind::ToDo, 5)] {
        fake.list_fault(ListFault::Limited {
            group: fake_group(kind),
            project: FULL.to_owned(),
            seconds,
            text_only: true,
            times: Some(1),
        });
    }
    let todo_held = fake.hold_where(Call::SearchToDo, &todo_jql);
    type_text(&harness, TEXT);
    throttled_as(&harness, 30, 30);
    advance_seconds(&harness, 1);
    todo_held.release();
    throttled_as(&harness, 5, 30);
    advance_seconds(&harness, 4);

    assert_eq!(asked(&fake), (1, 1));
    advance_seconds(&harness, 1);
    harness.settle_until(|_| asked(&fake) == (2, 2) && throttle(&harness).is_none());
    harness.settle();

    assert_eq!(asked(&fake), (2, 2));
    assert_eq!(throttle(&harness), None);
    assert_eq!(
        summaries(group_view_of(&harness, GroupKind::InProgress)),
        [scenarios::LARGE_RETRY]
    );
    assert_eq!(
        summaries(group_view_of(&harness, GroupKind::ToDo)),
        [scenarios::LARGE_MATCH]
    );
}
