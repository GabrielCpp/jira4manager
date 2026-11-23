#![allow(clippy::unwrap_used)]

use std::time::Duration;

use j4m_core::snapshot::{IssuesState, PaneBody, RowView, Screen, Snapshot};
use j4m_core::test_support::{CoreHarness, jira_with_open_issues, open_issue_order, searches};
use j4m_core::{Intent, copy};
use jira_api::JiraError;
use jira_api::fake::{Call, FakeJira, Held};
use session_support::relaunched;
use support::{
    issue_states, issues_view, main_view, pane_view, pick, rate_limited, row_keys, select,
    select_project, showed_loading_more, sorted_row_keys,
};

mod session_support;
mod support;

struct Shown {
    rows: Vec<RowView>,
    cap_notice: bool,
    loading_more: bool,
    error: Option<String>,
}

fn issues_state_of(snapshot: &Snapshot) -> Option<&IssuesState> {
    match &snapshot.screen {
        Screen::Main(main) => main.issues.as_ref().map(|issues| &issues.state),
        _ => None,
    }
}

fn shown(harness: &CoreHarness) -> Shown {
    match issues_view(harness).state {
        IssuesState::Groups {
            groups,
            cap_notice,
            loading_more,
            banner,
        } => Shown {
            rows: groups.into_iter().flat_map(|group| group.rows).collect(),
            cap_notice,
            loading_more,
            error: banner,
        },
        other => panic!("expected rows, got {other:?}"),
    }
}

fn await_shown(harness: &CoreHarness, reached: impl Fn(&Shown) -> bool) {
    harness.settle_until(|snapshot| match issues_state_of(snapshot) {
        Some(IssuesState::Groups {
            groups,
            cap_notice,
            loading_more,
            banner,
        }) => reached(&Shown {
            rows: groups.iter().flat_map(|group| group.rows.clone()).collect(),
            cap_notice: *cap_notice,
            loading_more: *loading_more,
            error: banner.clone(),
        }),
        _ => false,
    });
}

fn await_rows(harness: &CoreHarness, count: usize) {
    await_shown(harness, |shown| shown.rows.len() == count);
}

fn await_error(harness: &CoreHarness) {
    await_shown(harness, |shown| shown.error.is_some());
}

fn await_first_page_state(harness: &CoreHarness, reached: impl Fn(&IssuesState) -> bool) {
    harness.settle_until(|snapshot| issues_state_of(snapshot).is_some_and(&reached));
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
    assert!(!first.cap_notice);
    assert_eq!(first.error, None);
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
fn exactly_a_hundred_open_issues_send_one_request_and_show_no_notice() {
    let fake = jira_with_open_issues("CASE", 100);
    let harness = signed_in_with_rows(&fake, 100);
    harness.settle();
    let shown = shown(&harness);
    assert_eq!(shown.rows.len(), 100);
    assert!(!shown.cap_notice);
    assert_eq!(shown.error, None);
    assert_eq!(searches(&fake).len(), 1);
}

#[test]
fn a_hundred_and_one_open_issues_send_two_requests() {
    let fake = jira_with_open_issues("CASE", 101);
    let harness = signed_in_with_rows(&fake, 101);
    let shown = shown(&harness);
    assert_eq!(shown.rows.len(), 101);
    assert!(!shown.cap_notice);
    assert_eq!(searches(&fake).len(), 2);
    assert_eq!(keys_of(&shown.rows), open_issue_order(&fake));
}

#[test]
fn a_page_that_says_it_is_not_last_but_gives_no_token_ends_the_paging() {
    let fake = FakeJira::mockup_world();
    fake.answer_next_search(&["CASE-1", "CASE-2"], Some(false), None);
    let harness = signed_in_with_rows(&fake, 2);
    harness.settle();
    assert_eq!(sorted_row_keys(&harness), ["CASE-1", "CASE-2"]);
    assert!(!shown(&harness).cap_notice);
    assert_eq!(searches(&fake).len(), 1);
}

#[test]
fn a_page_that_says_it_is_last_but_gives_a_token_ends_the_paging() {
    let fake = FakeJira::mockup_world();
    fake.answer_next_search(&["CASE-1", "CASE-2"], Some(true), Some("more"));
    let harness = signed_in_with_rows(&fake, 2);
    harness.settle();
    assert_eq!(sorted_row_keys(&harness), ["CASE-1", "CASE-2"]);
    assert!(!shown(&harness).cap_notice);
    assert_eq!(searches(&fake).len(), 1);
}

#[test]
fn fifteen_hundred_open_issues_stop_at_a_thousand_rows_with_the_notice() {
    let fake = jira_with_open_issues("CASE", 1500);
    let harness = signed_in_with_rows(&fake, 1000);
    let shown = shown(&harness);
    assert_eq!(shown.rows.len(), 1000);
    assert!(shown.cap_notice);
    assert_eq!(shown.error, None);
    assert_eq!(keys_of(&shown.rows), open_issue_order(&fake)[..1000]);
    assert_eq!(searches(&fake).len(), 10);
    harness.advance(Duration::from_secs(60));
    assert_eq!(searches(&fake).len(), 10);
}

#[test]
fn nine_hundred_and_ninety_nine_and_a_thousand_issues_complete_without_the_notice() {
    for count in [999, 1000] {
        let fake = jira_with_open_issues("CASE", count);
        let harness = signed_in_with_rows(&fake, count);
        let shown = shown(&harness);
        assert_eq!(shown.rows.len(), count);
        assert!(!shown.cap_notice, "{count} issues");
        assert_eq!(searches(&fake).len(), 10, "{count} issues");
    }
}

#[test]
fn a_thousand_and_one_issues_cap_with_the_notice_and_no_eleventh_request() {
    let fake = jira_with_open_issues("CASE", 1001);
    let harness = signed_in_with_rows(&fake, 1000);
    let shown = shown(&harness);
    assert_eq!(shown.rows.len(), 1000);
    assert!(shown.cap_notice);
    assert_eq!(searches(&fake).len(), 10);
}

#[test]
fn repeated_rows_keep_their_first_place_and_the_paging_goes_past_ten_requests() {
    let fake = jira_with_open_issues("CASE", 1200);
    let key = |at: usize| format!("CASE-{at}");
    let page = |range: std::ops::RangeInclusive<usize>| -> Vec<String> { range.map(key).collect() };
    let script = |keys: Vec<String>, token: &str| {
        let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
        fake.answer_next_search(&refs, Some(false), Some(token));
    };
    script(page(1..=100), "t1");
    let mut second = page(1..=50);
    second.extend(page(101..=150));
    script(second, "t2");
    for at in 0..9 {
        let start = 151 + at * 100;
        script(page(start..=start + 99), &format!("t{}", at + 3));
    }
    let harness = signed_in_with_rows(&fake, 1000);
    let expected: Vec<String> = page(1..=1000);
    assert_eq!(row_keys(&harness), expected);
    assert!(shown(&harness).cap_notice);
    assert_eq!(searches(&fake).len(), 11);
}

#[test]
fn the_notice_is_absent_on_another_project_and_stays_with_the_earlier_rows_on_a_return() {
    let fake = jira_with_open_issues("CASE", 1500);
    let harness = signed_in_with_rows(&fake, 1000);
    assert!(shown(&harness).cap_notice);
    select_project(&harness, "CASE1");
    await_only_row(&harness, "CASE1-1");
    assert!(!shown(&harness).cap_notice);
    let held = fake.hold_on(Call::Search, "CASE");
    select_project(&harness, "CASE");
    let interim = shown(&harness);
    assert_eq!(interim.rows.len(), 1000);
    assert!(interim.cap_notice);
    held.release();
    await_shown(&harness, |shown| shown.cap_notice);
    assert_eq!(shown(&harness).rows.len(), 1000);
}

#[test]
fn progress_shows_through_a_first_page_429_wait_and_never_after_the_first_page() {
    let fake = jira_with_open_issues("CASE", 250);
    fake.fail_next(Call::Search, rate_limited(Some(5)));
    let harness = signed_in_to(&fake);
    await_wait(&harness, 5);
    assert_eq!(issues_view(&harness).state, IssuesState::Loading);
    assert_eq!(searches(&fake).len(), 1);
    harness.advance(Duration::from_secs(4));
    assert_eq!(issues_view(&harness).state, IssuesState::Loading);
    harness.advance(Duration::from_secs(1));
    await_rows(&harness, 250);
    assert_eq!(searches(&fake).len(), 4);
    assert_eq!(tokens(&fake)[1], None);
}

#[test]
fn a_later_page_429_wait_keeps_the_rows_and_shows_no_progress() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, first) = first_page_held(&fake);
    fake.fail_next(Call::Search, rate_limited(Some(5)));
    first.release();
    await_wait(&harness, 5);
    let waiting = shown(&harness);
    assert_eq!(waiting.rows.len(), 100);
    assert_eq!(waiting.error, None);
    assert!(waiting.loading_more);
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
    await_error(&harness);
    let failed = shown(&harness);
    assert_eq!(failed.rows.len(), 100);
    assert_eq!(
        failed.error.as_deref(),
        Some(
            copy::incomplete_banner(&copy::issues_failure_line(&JiraError::status(
                503,
                Vec::new()
            )))
            .as_str()
        )
    );
    let key = failed.rows[0].key.clone();
    let transition = with_change_in_flight(&harness, &fake, &key);
    let resumed_token = searches(&fake).last().unwrap().token.clone();
    assert!(resumed_token.is_some());
    let held = fake.hold(Call::Search);
    let sent = searches(&fake).len();
    harness.send(Intent::RetryIssues);
    let waiting = shown(&harness);
    assert_eq!(waiting.rows.len(), 100);
    assert!(waiting.loading_more);
    assert_eq!(waiting.error, None);
    assert!(main_view(&harness).pane.is_some());
    await_searches(&harness, &fake, sent + 1);
    assert_eq!(searches(&fake).last().unwrap().token, resumed_token);
    held.release();
    await_rows(&harness, 250);
    let again = shown(&harness);
    assert_eq!(again.error, None);
    assert!(row_of(&harness, &key).saving);
    transition.release();
    await_change_saved(&harness, &key);
    assert_eq!(row_of(&harness, &key).status, "In Progress");
}

#[test]
fn a_later_page_with_no_answer_in_30_seconds_says_jira_could_not_be_reached() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, _later) = with_page_two_held(&fake);
    harness.advance(Duration::from_secs(29));
    assert_eq!(shown(&harness).error, None);
    harness.advance(Duration::from_secs(1));
    await_error(&harness);
    let failed = shown(&harness);
    assert_eq!(failed.rows.len(), 100);
    let text = failed.error.unwrap();
    assert_eq!(text, copy::incomplete_banner(copy::ISSUES_NOT_REACHED));
    assert!(!text.contains("answered with"));
}

#[test]
fn a_later_page_answered_at_29_seconds_counts_as_answered() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, later) = with_page_two_held(&fake);
    harness.advance(Duration::from_secs(29));
    later.release();
    await_rows(&harness, 250);
    assert_eq!(shown(&harness).error, None);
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
    await_registered(&harness, 30, attempts + 2);
    harness.advance(Duration::from_secs(29));
    assert_eq!(searches(&fake).len(), 2);
    harness.advance(Duration::from_secs(1));
    await_rows(&harness, 250);
    assert_eq!(searches(&fake).len(), 4);
    assert_eq!(tokens(&fake)[1], tokens(&fake)[2]);
}

#[test]
fn a_429_with_no_usable_retry_after_fails_at_once_naming_429() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, first) = first_page_held(&fake);
    fake.fail_next(Call::Search, rate_limited(None));
    first.release();
    await_error(&harness);
    let failed = shown(&harness);
    assert_eq!(failed.rows.len(), 100);
    assert!(failed.error.unwrap().contains("429 Too Many Requests"));
    assert_eq!(searches(&fake).len(), 2);
}

#[test]
fn four_attempts_of_a_429_then_the_error_names_429() {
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
    await_error(&harness);
    let failed = shown(&harness);
    assert_eq!(failed.rows.len(), 100);
    assert!(failed.error.unwrap().contains("429 Too Many Requests"));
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
    assert_eq!(shown(&harness).error, None);
    retry.release();
    await_rows(&harness, 250);
}

#[test]
fn a_429_wait_followed_by_a_503_shows_the_503() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, first) = first_page_held(&fake);
    fake.fail_next(Call::Search, rate_limited(Some(1)));
    first.release();
    await_wait(&harness, 1);
    fake.refuse_next(Call::Search, 503);
    harness.advance(Duration::from_secs(1));
    await_error(&harness);
    let failed = shown(&harness);
    assert_eq!(failed.rows.len(), 100);
    assert!(failed.error.unwrap().contains("503 Service Unavailable"));
}

#[test]
fn a_429_with_no_retry_after_on_the_first_page_shows_the_first_page_error() {
    let fake = FakeJira::mockup_world();
    fake.fail_next(Call::Search, rate_limited(None));
    let harness = signed_in_to(&fake);
    await_first_page_state(&harness, |state| matches!(state, IssuesState::Failed(_)));
    assert_eq!(
        issues_view(&harness).state,
        IssuesState::Failed(copy::issues_failure_line(&rate_limited(None)))
    );
    assert!(matches!(
        issues_view(&harness).state,
        IssuesState::Failed(text) if text == copy::issues_failure_line(&rate_limited(None))
    ));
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
    assert_eq!(shown(&harness).error, None);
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
fn a_later_page_error_and_its_try_again_are_gone_after_a_switch() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, first) = first_page_held(&fake);
    fake.refuse_next(Call::Search, 503);
    first.release();
    await_error(&harness);
    select_project(&harness, "CASE1");
    await_only_row(&harness, "CASE1-1");
    assert_eq!(shown(&harness).error, None);
    let back = fake.hold_on(Call::Search, "CASE");
    select_project(&harness, "CASE");
    let interim = shown(&harness);
    assert_eq!(interim.rows.len(), 100);
    assert_eq!(interim.error, None);
    back.release();
    await_rows(&harness, 250);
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
fn the_loading_more_line_ends_on_the_last_page_and_never_shows_beside_the_notice() {
    let fake = jira_with_open_issues("CASE", 250);
    let harness = signed_in_with_rows(&fake, 250);
    await_shown(&harness, |shown| !shown.loading_more);
    let states = issue_states(&harness);
    assert!(showed_loading_more(&states));
    assert!(!shown(&harness).loading_more);

    let fake = jira_with_open_issues("CASE", 1500);
    let harness = signed_in_to(&fake);
    await_shown(&harness, |shown| shown.cap_notice);
    let capped = shown(&harness);
    assert_eq!(capped.rows.len(), 1000);
    assert!(!capped.loading_more);
    let states = issue_states(&harness);
    assert!(states.iter().all(|state| !matches!(
        state,
        IssuesState::Groups {
            cap_notice: true,
            loading_more: true,
            ..
        }
    )));
}

#[test]
fn the_loading_more_line_shows_through_a_429_wait_and_the_request_after_it() {
    let fake = jira_with_open_issues("CASE", 250);
    let (harness, first) = first_page_held(&fake);
    fake.fail_next(Call::Search, rate_limited(Some(5)));
    first.release();
    await_wait(&harness, 5);
    assert!(shown(&harness).loading_more);
    let held = fake.hold(Call::Search);
    harness.advance(Duration::from_secs(5));
    await_searches(&harness, &fake, 3);
    let third = shown(&harness);
    assert_eq!(third.rows.len(), 100);
    assert!(third.loading_more);
    assert_eq!(third.error, None);
    held.release();
    await_rows(&harness, 250);
    await_shown(&harness, |shown| !shown.loading_more);
}
