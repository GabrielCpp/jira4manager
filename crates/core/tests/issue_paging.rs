#![allow(clippy::unwrap_used)]

use std::time::Duration;

use j4m_core::snapshot::{
    GroupFoot, GroupKind, IssuesState, ListId, PaneBody, RowView, Screen, Snapshot,
};
use j4m_core::test_support::{CoreHarness, jira_with_open_issues, open_issue_order, searches};
use j4m_core::{Intent, copy};
use jira_api::fake::{Call, FakeJira, Held};
use session_support::relaunched;
use support::{
    issue_states, issues_view, main_view, more_foot, page_failed_foot, pane_view, pick,
    rate_limited, retry_group_page, row_keys, select, select_project, showed_loading_more,
};

mod session_support;
mod support;

const IN_PROGRESS_LIST: ListId = ListId::Issues(GroupKind::InProgress);

struct Shown {
    rows: Vec<RowView>,
    foot: Option<GroupFoot>,
    banner: Option<String>,
}

fn issues_state_of(snapshot: &Snapshot) -> Option<&IssuesState> {
    match &snapshot.screen {
        Screen::Main(main) => main.issues.as_ref().map(|issues| &issues.state),
        _ => None,
    }
}

fn shown_of(state: &IssuesState) -> Option<Shown> {
    match state {
        IssuesState::Groups { groups, banner } => Some(Shown {
            rows: groups
                .iter()
                .flat_map(|group| group.rows.iter().cloned())
                .collect(),
            foot: groups
                .iter()
                .find(|group| group.list == IN_PROGRESS_LIST)
                .and_then(|group| group.foot.clone()),
            banner: banner.clone(),
        }),
        _ => None,
    }
}

fn shown(harness: &CoreHarness) -> Shown {
    let state = issues_view(harness).state;
    shown_of(&state).unwrap_or_else(|| panic!("expected rows, got {state:?}"))
}

fn await_shown(harness: &CoreHarness, reached: impl Fn(&Shown) -> bool) {
    harness.settle_until(|snapshot| {
        issues_state_of(snapshot)
            .and_then(shown_of)
            .is_some_and(|shown| reached(&shown))
    });
}

fn await_rows(harness: &CoreHarness, count: usize) {
    await_shown(harness, |shown| shown.rows.len() == count);
}

fn await_page_failed(harness: &CoreHarness) {
    await_shown(harness, |shown| {
        matches!(shown.foot, Some(GroupFoot::PageFailed { .. }))
    });
    harness.settle();
}

fn page_failed(rows: usize, total: usize) -> GroupFoot {
    page_failed_foot(GroupKind::InProgress, rows, total)
}

fn more(rows: usize, total: usize, label: &str, enabled: bool) -> GroupFoot {
    more_foot(GroupKind::InProgress, rows, total, label, enabled)
}

fn load_more(harness: &CoreHarness) {
    harness.send(Intent::LoadMore {
        list: IN_PROGRESS_LIST,
    });
}

fn counts(fake: &FakeJira) -> usize {
    fake.requests()
        .into_iter()
        .filter(|request| request.call == Call::CountIssues)
        .count()
}

fn await_searches(harness: &CoreHarness, fake: &FakeJira, count: usize) {
    harness.settle_until(|_| searches(fake).len() >= count);
}

fn await_requests(harness: &CoreHarness, fake: &FakeJira, call: Call, count: usize) {
    harness.settle_until(|_| {
        fake.requests()
            .into_iter()
            .filter(|request| request.call == call)
            .count()
            >= count
    });
}

fn registered(harness: &CoreHarness, seconds: u64) -> usize {
    harness.clock.registered(Duration::from_secs(seconds))
}

fn await_registered(harness: &CoreHarness, seconds: u64, count: usize) {
    harness.settle_until(|_| registered(harness, seconds) >= count);
}

fn await_wait(harness: &CoreHarness, seconds: u64) {
    await_registered(harness, seconds, 1);
}

fn await_no_timers(harness: &CoreHarness) {
    harness.settle_until(|_| harness.clock.waiting_beyond(Duration::from_secs(5)) == 0);
}

fn await_project_searches(harness: &CoreHarness, fake: &FakeJira, project: &str, count: usize) {
    harness.settle_until(|_| searched(fake, project) >= count);
}

fn await_only_row(harness: &CoreHarness, key: &str) {
    await_shown(harness, |shown| keys_of(&shown.rows) == [key]);
}

fn await_signed_out(harness: &CoreHarness) {
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
}

fn await_pane_shown(harness: &CoreHarness) {
    harness.settle_until(|snapshot| match &snapshot.screen {
        Screen::Main(main) => main
            .pane
            .as_ref()
            .is_some_and(|pane| matches!(pane.body, PaneBody::Shown { .. })),
        _ => false,
    });
}

fn signed_in_with_rows(fake: &FakeJira, count: usize) -> CoreHarness {
    let harness = signed_in_to(fake);
    await_rows(&harness, count);
    harness
}

fn signed_in_to(fake: &FakeJira) -> CoreHarness {
    let harness = CoreHarness::builder().jira(fake.clone()).start();
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    harness.sign_in();
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::Main(_)));
    harness
}

fn first_page_held(fake: &FakeJira) -> (CoreHarness, Held) {
    let first = fake.hold(Call::Search);
    let harness = signed_in_to(fake);
    await_searches(&harness, fake, 1);
    await_requests(&harness, fake, Call::SearchToDo, 1);
    harness.settle();
    (harness, first)
}

fn with_page_two_held(fake: &FakeJira) -> (CoreHarness, Held) {
    let (harness, first) = first_page_held(fake);
    let later = fake.hold(Call::Search);
    first.release();
    await_rows(&harness, 100);
    await_searches(&harness, fake, 2);
    (harness, later)
}

fn tokens(fake: &FakeJira) -> Vec<Option<String>> {
    searches(fake)
        .into_iter()
        .map(|request| request.token)
        .collect()
}

fn searched(fake: &FakeJira, project: &str) -> usize {
    searches(fake)
        .into_iter()
        .filter(|request| request.target == project)
        .count()
}

fn keys_of(rows: &[RowView]) -> Vec<String> {
    rows.iter().map(|row| row.key.clone()).collect()
}

fn row_of(harness: &CoreHarness, key: &str) -> RowView {
    shown(harness)
        .rows
        .into_iter()
        .find(|row| row.key == key)
        .unwrap_or_else(|| panic!("expected a row for {key}"))
}

fn await_change_saved(harness: &CoreHarness, key: &str) {
    await_shown(harness, |shown| {
        shown
            .rows
            .iter()
            .any(|row| row.key == key && !row.saving && row.status == "In Progress")
    });
}

fn with_change_in_flight(harness: &CoreHarness, fake: &FakeJira, key: &str) -> Held {
    select(harness, key);
    await_pane_shown(harness);
    let held = fake.hold_on(Call::RunTransition, key);
    pick(harness, key);
    await_requests(harness, fake, Call::RunTransition, 1);
    await_shown(harness, |shown| {
        shown.rows.iter().any(|row| row.key == key && row.saving)
    });
    held
}

#[test]
fn two_hundred_and_fifty_issues_list_in_jiras_order_a_hundred_at_a_time() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, later) = with_page_two_held(&fake);
    let first = shown(&harness);
    assert_eq!(first.rows.len(), 100);
    assert_eq!(first.foot, Some(GroupFoot::Loading));
    assert_eq!(first.banner, None);
    let first_hundred = keys_of(&first.rows);
    later.release();
    await_rows(&harness, 250);
    let order = open_issue_order(&fake);
    assert_eq!(order.len(), 250);
    assert_eq!(row_keys(&harness), order);
    assert_eq!(first_hundred, order[..100]);
    assert_eq!(searches(&fake).len(), 3);
}

#[test]
fn each_later_request_carries_the_token_the_answer_before_it_gave() {
    let fake = jira_with_open_issues("CASE", 250);
    let harness = signed_in_with_rows(&fake, 250);
    assert_eq!(row_keys(&harness).len(), 250);
    let sent = searches(&fake);
    assert_eq!(sent.len(), 3);
    assert_eq!(sent[0].token, None);
    let tokens = tokens(&fake);
    let second = tokens[1].clone().unwrap();
    let third = tokens[2].clone().unwrap();
    assert!(second.starts_with("fake-page-"));
    assert_ne!(second, third);
    assert!(sent.iter().all(|request| request.detail == sent[0].detail));
}

#[test]
fn exactly_a_hundred_open_issues_send_one_request_and_show_the_whole_group_uncounted() {
    let fake = jira_with_open_issues("CASE", 100);
    let harness = signed_in_with_rows(&fake, 100);
    harness.settle();
    let shown = shown(&harness);
    assert_eq!(shown.rows.len(), 100);
    assert_eq!(shown.foot, None);
    assert_eq!(shown.banner, None);
    assert_eq!(searches(&fake).len(), 1);
    assert_eq!(counts(&fake), 0);
}

#[test]
fn a_hundred_and_one_open_issues_send_two_requests() {
    let fake = jira_with_open_issues("CASE", 101);
    let harness = signed_in_with_rows(&fake, 101);
    harness.settle();
    let shown = shown(&harness);
    assert_eq!(shown.rows.len(), 101);
    assert_eq!(shown.foot, None);
    assert_eq!(searches(&fake).len(), 2);
    assert_eq!(keys_of(&shown.rows), open_issue_order(&fake));
}

#[test]
fn fifteen_hundred_open_issues_stop_at_a_thousand_rows_with_load_more() {
    let fake = jira_with_open_issues("CASE", 1500);
    let harness = signed_in_with_rows(&fake, 1000);
    harness.settle();
    let shown = shown(&harness);
    assert_eq!(shown.rows.len(), 1000);
    assert_eq!(shown.foot, Some(more(1000, 1500, copy::LOAD_MORE, true)));
    assert_eq!(shown.banner, None);
    assert_eq!(keys_of(&shown.rows), open_issue_order(&fake)[..1000]);
    assert_eq!(searches(&fake).len(), 10);
    harness.advance(Duration::from_secs(60));
    assert_eq!(searches(&fake).len(), 10);
}

#[test]
fn nine_hundred_and_ninety_nine_and_a_thousand_issues_end_whole_without_load_more() {
    for count in [999, 1000] {
        let fake = jira_with_open_issues("CASE", count);
        let harness = signed_in_with_rows(&fake, count);
        harness.settle();
        let shown = shown(&harness);
        assert_eq!(shown.rows.len(), count);
        assert_eq!(shown.foot, None, "{count} issues");
        assert_eq!(searches(&fake).len(), 10, "{count} issues");
    }
}

#[test]
fn a_thousand_and_one_issues_stop_at_a_thousand_with_load_more_and_no_eleventh_request() {
    let fake = jira_with_open_issues("CASE", 1001);
    let harness = signed_in_with_rows(&fake, 1000);
    harness.settle();
    let shown = shown(&harness);
    assert_eq!(shown.rows.len(), 1000);
    assert_eq!(shown.foot, Some(more(1000, 1001, copy::LOAD_MORE, true)));
    assert_eq!(searches(&fake).len(), 10);
}

#[test]
fn a_row_repeated_on_a_later_page_keeps_its_first_place() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, later) = with_page_two_held(&fake);
    let order = open_issue_order(&fake);
    fake.with_world(|world| {
        world.put_issue(
            "CASE",
            "Task",
            "Jumped the queue",
            "In Review",
            "Highest",
            60,
        );
    });
    later.release();
    await_shown(&harness, |shown| shown.foot.is_none());
    assert_eq!(row_keys(&harness), order);
    assert_eq!(searches(&fake).len(), 3);
}

#[test]
fn the_group_shows_loading_through_a_first_page_429_wait() {
    let fake = jira_with_open_issues("CASE", 250);
    fake.fail_next(Call::Search, rate_limited(Some(5)));
    let harness = signed_in_to(&fake);
    await_wait(&harness, 5);
    let waiting = shown(&harness);
    assert_eq!(waiting.rows, Vec::new());
    assert_eq!(waiting.foot, Some(GroupFoot::Loading));
    assert_eq!(searches(&fake).len(), 1);
    harness.advance(Duration::from_secs(4));
    assert_eq!(shown(&harness).foot, Some(GroupFoot::Loading));
    harness.advance(Duration::from_secs(1));
    await_rows(&harness, 250);
    assert_eq!(searches(&fake).len(), 4);
    assert_eq!(tokens(&fake)[1], None);
}

#[test]
fn a_later_page_429_wait_keeps_the_rows_under_the_loading_foot() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, first) = first_page_held(&fake);
    fake.fail_next(Call::Search, rate_limited(Some(5)));
    first.release();
    await_wait(&harness, 5);
    let waiting = shown(&harness);
    assert_eq!(waiting.rows.len(), 100);
    assert_eq!(waiting.banner, None);
    assert_eq!(waiting.foot, Some(GroupFoot::Loading));
    harness.advance(Duration::from_secs(5));
    await_rows(&harness, 250);
}

#[test]
fn rows_arriving_leave_the_pane_the_selection_the_saving_mark_and_the_status_alone() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, later) = with_page_two_held(&fake);
    let key = open_issue_order(&fake)[0].clone();
    let held = with_change_in_flight(&harness, &fake, &key);
    let before = row_of(&harness, &key);
    assert!(before.selected);
    assert!(before.saving);
    assert_eq!(before.status, "In Progress");
    later.release();
    await_rows(&harness, 250);
    assert_eq!(pane_view(&harness).key, key);
    assert!(pane_view(&harness).saving);
    assert_eq!(row_of(&harness, &key), before);
    let selected: Vec<String> = shown(&harness)
        .rows
        .into_iter()
        .filter(|row| row.selected)
        .map(|row| row.key)
        .collect();
    assert_eq!(selected, std::slice::from_ref(&key));
    held.release();
    await_change_saved(&harness, &key);
    assert_eq!(row_of(&harness, &key).status, "In Progress");
}

#[test]
fn an_issue_from_a_later_page_opens_changes_status_and_a_relaunch_lists_every_page() {
    let fake = jira_with_open_issues("CASE", 250);
    let harness = signed_in_with_rows(&fake, 250);
    let key = open_issue_order(&fake)[220].clone();
    select(&harness, &key);
    await_pane_shown(&harness);
    assert_eq!(pane_view(&harness).key, key);
    pick(&harness, &key);
    await_change_saved(&harness, &key);
    let row = row_of(&harness, &key);
    assert_eq!(row.status, "In Progress");
    assert!(!row.saving);
    fake.clear_requests();
    let relaunched = relaunched(&fake, Some("CASE"));
    await_rows(&relaunched, 250);
    assert_eq!(row_of(&relaunched, &key).status, "In Progress");
    assert_eq!(searches(&fake).len(), 3);
}

#[test]
fn a_failed_later_page_keeps_its_rows_and_try_again_resumes_that_page_with_the_saving_mark() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, first) = first_page_held(&fake);
    fake.refuse_next(Call::Search, 503);
    first.release();
    await_page_failed(&harness);
    let failed = shown(&harness);
    assert_eq!(failed.rows.len(), 100);
    assert_eq!(failed.foot, Some(page_failed(100, 250)));
    assert_eq!(failed.banner, None);
    let key = failed.rows[0].key.clone();
    let transition = with_change_in_flight(&harness, &fake, &key);
    let resumed_token = searches(&fake).last().unwrap().token.clone();
    assert!(resumed_token.is_some());
    let held = fake.hold(Call::Search);
    let sent = searches(&fake).len();
    retry_group_page(&harness, GroupKind::InProgress);
    let waiting = shown(&harness);
    assert_eq!(waiting.rows.len(), 100);
    assert_eq!(waiting.foot, Some(GroupFoot::Loading));
    assert_eq!(waiting.banner, None);
    assert!(main_view(&harness).pane.is_some());
    await_searches(&harness, &fake, sent + 1);
    assert_eq!(searches(&fake).last().unwrap().token, resumed_token);
    held.release();
    await_rows(&harness, 250);
    let again = shown(&harness);
    assert_eq!(again.foot, None);
    assert_eq!(again.banner, None);
    assert!(row_of(&harness, &key).saving);
    transition.release();
    await_change_saved(&harness, &key);
    assert_eq!(row_of(&harness, &key).status, "In Progress");
}

#[test]
fn a_later_page_with_no_answer_in_30_seconds_fails_that_page_in_the_group() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, _later) = with_page_two_held(&fake);
    harness.settle();
    harness.advance(Duration::from_secs(29));
    assert_eq!(shown(&harness).foot, Some(GroupFoot::Loading));
    harness.advance(Duration::from_secs(1));
    await_page_failed(&harness);
    let failed = shown(&harness);
    assert_eq!(failed.rows.len(), 100);
    assert_eq!(failed.foot, Some(page_failed(100, 250)));
    assert_eq!(failed.banner, None);
}

#[test]
fn a_later_page_answered_at_29_seconds_counts_as_answered() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, later) = with_page_two_held(&fake);
    harness.advance(Duration::from_secs(29));
    later.release();
    await_rows(&harness, 250);
    harness.settle();
    assert_eq!(shown(&harness).foot, None);
}

#[test]
fn a_retry_after_of_zero_retries_the_same_page_and_token_at_once() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, first) = first_page_held(&fake);
    fake.fail_next(Call::Search, rate_limited(Some(0)));
    first.release();
    await_wait(&harness, 0);
    harness.advance(Duration::ZERO);
    await_rows(&harness, 250);
    let tokens = tokens(&fake);
    assert_eq!(tokens.len(), 4);
    assert_eq!(tokens[1], tokens[2]);
}

#[test]
fn a_retry_after_of_thirty_waits_thirty_seconds_before_the_retry() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, first) = first_page_held(&fake);
    fake.fail_next(Call::Search, rate_limited(Some(30)));
    let attempts = registered(&harness, 30);
    first.release();
    await_requests(&harness, &fake, Call::CountIssues, 1);
    await_registered(&harness, 30, attempts + 3);
    harness.advance(Duration::from_secs(29));
    assert_eq!(searches(&fake).len(), 2);
    harness.advance(Duration::from_secs(1));
    await_rows(&harness, 250);
    assert_eq!(searches(&fake).len(), 4);
    assert_eq!(tokens(&fake)[1], tokens(&fake)[2]);
}

#[test]
fn a_later_page_429_with_no_usable_retry_after_fails_that_page_at_once() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, first) = first_page_held(&fake);
    fake.fail_next(Call::Search, rate_limited(None));
    first.release();
    await_page_failed(&harness);
    let failed = shown(&harness);
    assert_eq!(failed.rows.len(), 100);
    assert_eq!(failed.foot, Some(page_failed(100, 250)));
    assert_eq!(searches(&fake).len(), 2);
}

#[test]
fn four_attempts_of_a_later_page_429_then_that_page_fails() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, first) = first_page_held(&fake);
    for _ in 0..5 {
        fake.fail_next(Call::Search, rate_limited(Some(1)));
    }
    first.release();
    for waits in 1..=3 {
        await_registered(&harness, 1, waits);
        harness.advance(Duration::from_secs(1));
    }
    await_page_failed(&harness);
    let failed = shown(&harness);
    assert_eq!(failed.rows.len(), 100);
    assert_eq!(failed.foot, Some(page_failed(100, 250)));
    assert_eq!(searches(&fake).len(), 5);
    harness.advance(Duration::from_secs(60));
    assert_eq!(searches(&fake).len(), 5);
}

#[test]
fn the_30_second_limit_counts_the_request_and_not_the_wait() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, first) = first_page_held(&fake);
    fake.fail_next(Call::Search, rate_limited(Some(20)));
    first.release();
    await_wait(&harness, 20);
    let retry = fake.hold(Call::Search);
    harness.advance(Duration::from_secs(20));
    await_searches(&harness, &fake, 3);
    harness.advance(Duration::from_secs(29));
    assert_eq!(shown(&harness).foot, Some(GroupFoot::Loading));
    retry.release();
    await_rows(&harness, 250);
}

#[test]
fn a_429_wait_followed_by_a_503_fails_that_page() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, first) = first_page_held(&fake);
    fake.fail_next(Call::Search, rate_limited(Some(1)));
    first.release();
    await_wait(&harness, 1);
    fake.refuse_next(Call::Search, 503);
    harness.advance(Duration::from_secs(1));
    await_page_failed(&harness);
    let failed = shown(&harness);
    assert_eq!(failed.rows.len(), 100);
    assert_eq!(failed.foot, Some(page_failed(100, 250)));
    assert_eq!(searches(&fake).len(), 3);
}

#[test]
fn a_429_with_no_retry_after_on_the_first_page_shows_the_failure_in_the_group() {
    let fake = FakeJira::mockup_world();
    fake.fail_next(Call::Search, rate_limited(None));
    let harness = signed_in_to(&fake);
    await_shown(&harness, |shown| {
        matches!(shown.foot, Some(GroupFoot::Failed { .. }))
    });
    assert_eq!(
        shown(&harness).foot,
        Some(GroupFoot::Failed {
            line: copy::issues_failure_line(&rate_limited(None)),
            retry_name: copy::try_again_name(copy::IN_PROGRESS_GROUP),
        })
    );
    assert_eq!(shown(&harness).banner, None);
}

#[test]
fn a_switch_stops_the_paging_and_a_released_page_shows_nothing_under_the_new_project() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, later) = with_page_two_held(&fake);
    let key = open_issue_order(&fake)[0].clone();
    let transition = with_change_in_flight(&harness, &fake, &key);
    select_project(&harness, "CASE1");
    await_only_row(&harness, "CASE1-1");
    later.release();
    harness.settle();
    harness.advance(Duration::from_secs(25));
    assert_eq!(searched(&fake, "CASE"), 2);
    assert_eq!(row_keys(&harness), ["CASE1-1"]);
    assert_eq!(shown(&harness).banner, None);
    assert_eq!(shown(&harness).foot, None);
    let back = fake.hold_on(Call::Search, "CASE");
    select_project(&harness, "CASE");
    assert!(row_of(&harness, &key).saving);
    back.release();
    transition.release();
    await_rows(&harness, 250);
}

#[test]
fn a_switch_during_a_429_wait_sends_no_retry() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, first) = first_page_held(&fake);
    fake.fail_next(Call::Search, rate_limited(Some(10)));
    first.release();
    await_wait(&harness, 10);
    assert_eq!(searched(&fake, "CASE"), 2);
    select_project(&harness, "CASE1");
    await_only_row(&harness, "CASE1-1");
    await_no_timers(&harness);
    harness.advance(Duration::from_secs(60));
    assert_eq!(searched(&fake, "CASE"), 2);
    assert_eq!(row_keys(&harness), ["CASE1-1"]);
}

#[test]
fn a_later_page_failure_stays_with_its_project_and_a_return_reloads_every_page() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, first) = first_page_held(&fake);
    fake.refuse_next(Call::Search, 503);
    first.release();
    await_page_failed(&harness);
    select_project(&harness, "CASE1");
    await_only_row(&harness, "CASE1-1");
    assert_eq!(shown(&harness).banner, None);
    assert_eq!(shown(&harness).foot, None);
    let back = fake.hold_on(Call::Search, "CASE");
    select_project(&harness, "CASE");
    let interim = shown(&harness);
    assert_eq!(interim.rows.len(), 100);
    assert_eq!(interim.banner, None);
    assert!(matches!(
        interim.foot,
        Some(GroupFoot::PageFailed { enabled: false, .. })
    ));
    back.release();
    await_rows(&harness, 250);
    harness.settle();
    assert_eq!(shown(&harness).foot, None);
}

#[test]
fn returning_to_a_project_shows_its_earlier_rows_then_reloads_from_page_one() {
    let fake = jira_with_open_issues("CASE", 250);
    let harness = signed_in_with_rows(&fake, 250);
    assert_eq!(searched(&fake, "CASE"), 3);
    select_project(&harness, "CASE1");
    await_only_row(&harness, "CASE1-1");
    let held = fake.hold_on(Call::Search, "CASE");
    select_project(&harness, "CASE");
    assert_eq!(shown(&harness).rows.len(), 250);
    held.release();
    await_project_searches(&harness, &fake, "CASE", 6);
    await_rows(&harness, 250);
    let sent: Vec<_> = searches(&fake)
        .into_iter()
        .filter(|request| request.target == "CASE")
        .collect();
    assert_eq!(sent.len(), 6);
    assert_eq!(sent[3].token, None);
}

#[test]
fn signing_out_while_a_page_is_held_sends_nothing_and_shows_nothing() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, later) = with_page_two_held(&fake);
    harness.send(Intent::SignOut);
    await_signed_out(&harness);
    later.release();
    harness.settle();
    await_no_timers(&harness);
    harness.advance(Duration::from_secs(60));
    assert_eq!(searches(&fake).len(), 2);
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    assert_eq!(harness.snapshot().message, None);
}

#[test]
fn signing_out_during_a_429_wait_sends_no_retry() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, first) = first_page_held(&fake);
    fake.fail_next(Call::Search, rate_limited(Some(10)));
    first.release();
    await_wait(&harness, 10);
    harness.send(Intent::SignOut);
    await_signed_out(&harness);
    await_no_timers(&harness);
    harness.advance(Duration::from_secs(60));
    assert_eq!(searches(&fake).len(), 2);
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    assert_eq!(harness.snapshot().message, None);
}

#[test]
fn later_pages_save_neither_the_project_nor_the_view_and_send_no_write() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, later) = with_page_two_held(&fake);
    let after_first = harness.config.saves().len();
    assert_eq!(
        harness
            .config
            .saves()
            .iter()
            .filter(|config| config.last_project.as_deref() == Some("CASE"))
            .count(),
        1
    );
    later.release();
    await_rows(&harness, 250);
    harness.settle();
    assert_eq!(harness.config.saves().len(), after_first);
    assert_eq!(
        fake.requests()
            .into_iter()
            .filter(|request| request.call == Call::RunTransition)
            .count(),
        0
    );
}

#[test]
fn the_loading_more_line_shows_through_a_load_more_run_and_ends_on_the_last_page() {
    let fake = jira_with_open_issues("CASE", 1500);
    let harness = signed_in_with_rows(&fake, 1000);
    harness.settle();
    assert!(!showed_loading_more(&issue_states(&harness)));
    let held = fake.hold(Call::Search);
    load_more(&harness);
    await_searches(&harness, &fake, 11);
    assert_eq!(
        shown(&harness).foot,
        Some(more(1000, 1500, copy::LOADING, false))
    );
    assert!(searches(&fake)[10].token.is_some());
    held.release();
    await_rows(&harness, 1500);
    harness.settle();
    assert!(showed_loading_more(&issue_states(&harness)));
    let done = shown(&harness);
    assert_eq!(done.foot, None);
    assert_eq!(keys_of(&done.rows), open_issue_order(&fake));
    assert_eq!(searches(&fake).len(), 15);
}

#[test]
fn the_loading_foot_shows_through_a_429_wait_and_the_request_after_it() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, first) = first_page_held(&fake);
    fake.fail_next(Call::Search, rate_limited(Some(5)));
    first.release();
    await_wait(&harness, 5);
    assert_eq!(shown(&harness).foot, Some(GroupFoot::Loading));
    let held = fake.hold(Call::Search);
    harness.advance(Duration::from_secs(5));
    await_searches(&harness, &fake, 3);
    let third = shown(&harness);
    assert_eq!(third.rows.len(), 100);
    assert_eq!(third.foot, Some(GroupFoot::Loading));
    assert_eq!(third.banner, None);
    held.release();
    await_rows(&harness, 250);
    await_shown(&harness, |shown| shown.foot.is_none());
}
