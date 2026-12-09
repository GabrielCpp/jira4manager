#![allow(clippy::unwrap_used)]

mod support;

use j4m_core::snapshot::{GroupKind, RefusedFilterView, ViewKind};
use j4m_core::test_support::CoreHarness;
use j4m_core::{Intent, copy};
use jira_api::fake::{Call, FakeGroup, FakeJira, Held, ListFault, Recorded, scenarios};
use support::large::{
    LARGE, cut_off_at, cut_off_large, limited, throttle, to_do_jql, todo_rows, total, view_count,
    wide,
};
use support::{
    choose_type, filter_text, filter_type, issues_view, select_project, shown_group, todo_group,
    toolbar_view,
};

const PARSER: &str = "Error in the JQL Query: The quoted string is not terminated.";
const FAKE_REFUSAL: &str = "The fake refused this call with 400.";
const QUOTED: &str = "export \"timeout";

fn refused(harness: &CoreHarness) -> Option<RefusedFilterView> {
    issues_view(harness).refused
}

fn line(message: &str, enabled: bool, announcement: u64) -> RefusedFilterView {
    RefusedFilterView {
        message: message.to_owned(),
        retry_enabled: enabled,
        announcement,
    }
}

fn undimmed(harness: &CoreHarness) {
    harness.settle_until(|_| !todo_group(harness).dimmed);
    harness.settle();
}

fn refused_large() -> (FakeJira, CoreHarness) {
    let (fake, harness) = cut_off_large();
    filter_text(&harness, QUOTED);
    undimmed(&harness);
    (fake, harness)
}

fn sent(fake: &FakeJira) -> Vec<Recorded> {
    support::requests_to(fake, Call::SearchToDo)
        .into_iter()
        .filter(|request| request.detail.starts_with(&format!("project = {LARGE} ")))
        .collect()
}

fn try_again(harness: &CoreHarness) {
    harness.send(Intent::TryFilterAgain);
}

fn held_retry(fake: &FakeJira, harness: &CoreHarness) -> Held {
    let held = fake.hold(Call::SearchToDo);
    try_again(harness);
    held
}

#[test]
fn a_refused_text_keeps_the_rows_the_text_and_the_count_and_raises_jiras_message() {
    let (fake, harness) = cut_off_large();
    let before = sent(&fake).len();

    filter_text(&harness, QUOTED);
    undimmed(&harness);

    let todo = todo_group(&harness);
    assert_eq!(todo.rows.len(), 1_000);
    assert_eq!(todo.foot, Some(cut_off_at(1_000)));
    assert_eq!(
        view_count(&harness),
        Some(copy::about_issues(total() as u64))
    );
    assert_eq!(toolbar_view(&harness).filters.text, QUOTED);
    assert_eq!(refused(&harness), Some(line(PARSER, true, 1)));
    let searches = sent(&fake);
    assert_eq!(searches.len(), before + 1);
    assert_eq!(searches[before].detail, to_do_jql(&harness, None, QUOTED));
}

#[test]
fn the_corrected_text_lists_the_far_match_and_the_line_is_gone() {
    let (_fake, harness) = refused_large();

    filter_text(&harness, "export timeout");
    undimmed(&harness);

    assert_eq!(
        support::large::summaries(todo_group(&harness)),
        [scenarios::LARGE_MATCH]
    );
    assert_eq!(refused(&harness), None);
}

#[test]
fn a_change_keeps_the_line_and_its_message_until_its_search_answers() {
    let (fake, harness) = refused_large();
    let held = fake.hold(Call::SearchToDo);

    filter_text(&harness, "export timeout");

    assert_eq!(refused(&harness), Some(line(PARSER, false, 1)));
    assert!(todo_group(&harness).dimmed);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::FILTERING));
    held.release();
    undimmed(&harness);
    assert_eq!(refused(&harness), None);
}

#[test]
fn try_again_sends_one_search_keeps_the_line_disabled_then_announces_the_same_message_again() {
    let (fake, harness) = refused_large();
    let before = sent(&fake).len();

    let held = held_retry(&fake, &harness);
    try_again(&harness);

    assert_eq!(sent(&fake).len(), before + 1);
    assert_eq!(refused(&harness), Some(line(PARSER, false, 1)));
    assert!(todo_group(&harness).dimmed);
    assert_eq!(todo_rows(&harness), 1_000);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::FILTERING));

    held.release();
    undimmed(&harness);

    assert_eq!(refused(&harness), Some(line(PARSER, true, 2)));
    assert_eq!(todo_rows(&harness), 1_000);
    assert_eq!(sent(&fake).len(), before + 1);
}

#[test]
fn try_again_asks_for_the_filters_as_they_are_now() {
    let (fake, harness) = refused_large();
    let newer = "export \"other";
    filter_text(&harness, newer);
    undimmed(&harness);
    let before = sent(&fake).len();

    try_again(&harness);
    undimmed(&harness);

    let searches = sent(&fake);
    assert_eq!(searches.len(), before + 1);
    assert_eq!(searches[before].detail, to_do_jql(&harness, None, newer));
}

#[test]
fn a_refusal_on_demand_replaces_the_message_of_the_first() {
    let (fake, harness) = refused_large();
    fake.refuse_next(Call::SearchToDo, 400);

    filter_type(&harness, "Bug");
    undimmed(&harness);

    assert_eq!(refused(&harness), Some(line(FAKE_REFUSAL, true, 2)));
}

#[test]
fn an_answer_with_no_message_reads_the_fallback() {
    let (fake, harness) = cut_off_large();
    fake.fail_next(
        Call::SearchToDo,
        jira_api::JiraError::status(503, Vec::new()),
    );

    filter_text(&harness, "export timeout");
    undimmed(&harness);

    assert_eq!(todo_rows(&harness), 1_000);
    assert_eq!(
        refused(&harness),
        Some(line(copy::SEARCH_NOT_ANSWERED, true, 1))
    );
}

#[test]
fn a_lost_connection_raises_no_line_and_leaves_a_shown_one() {
    let (fake, harness) = cut_off_large();
    fake.fail_next(Call::SearchToDo, jira_api::JiraError::Unreachable);
    filter_text(&harness, "export timeout");
    undimmed(&harness);
    assert_eq!(refused(&harness), None);
    assert_eq!(todo_rows(&harness), 1_000);

    filter_text(&harness, QUOTED);
    undimmed(&harness);
    assert_eq!(refused(&harness), Some(line(PARSER, true, 1)));
    fake.fail_next(Call::SearchToDo, jira_api::JiraError::Unreachable);
    try_again(&harness);
    undimmed(&harness);

    assert_eq!(refused(&harness), Some(line(PARSER, true, 1)));
}

#[test]
fn a_throttled_search_replaces_the_line_with_the_throttle_line_and_stop_does_not_bring_it_back() {
    let (fake, harness) = refused_large();
    fake.list_fault(limited(20, true, None));

    filter_text(&harness, "export timeout");
    harness.settle_until(|_| throttle(&harness).is_some());

    assert!(throttle(&harness).is_some());
    assert_eq!(refused(&harness), None);
    assert_eq!(todo_rows(&harness), 1_000);
    harness.send(Intent::StopThrottle);
    assert_eq!(throttle(&harness), None);
    assert_eq!(refused(&harness), None);
    assert_eq!(todo_rows(&harness), 1_000);
}

#[test]
fn a_pause_that_ends_on_the_shown_filters_clears_the_line_without_a_search() {
    let (fake, harness) = refused_large();
    let before = sent(&fake).len();

    filter_text(&harness, "");
    undimmed(&harness);

    assert_eq!(refused(&harness), None);
    assert_eq!(sent(&fake).len(), before);
    assert_eq!(todo_rows(&harness), 1_000);
}

#[test]
fn a_tick_of_another_picker_sends_nothing_and_keeps_the_line() {
    let (fake, harness) = refused_large();
    let before = sent(&fake).len();

    support::pick_value(&harness, j4m_core::snapshot::Pill::Priority, "High");
    harness.settle();

    assert_eq!(sent(&fake).len(), before);
    assert_eq!(
        refused(&harness).map(|view| view.message),
        Some(PARSER.to_owned())
    );
}

#[test]
fn leaving_and_returning_shows_the_same_message_without_a_new_announcement() {
    let (_fake, harness) = refused_large();

    harness.send(Intent::ShowView {
        view: ViewKind::Epics,
    });
    assert!(support::main_view(&harness).issues.is_none());
    harness.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
    harness.settle_until(|_| !todo_group(&harness).dimmed);
    harness.settle();

    let view = refused(&harness).unwrap();
    assert_eq!(view.message, PARSER);
    assert_eq!(view.announcement, 1);
    assert_eq!(todo_rows(&harness), 1_000);
}

#[test]
fn switching_project_clears_the_line_with_the_filters() {
    let (_fake, harness) = refused_large();

    select_project(&harness, "CASE");
    assert_eq!(refused(&harness), None);
    select_project(&harness, LARGE);
    harness.settle();

    assert_eq!(refused(&harness), None);
    assert_eq!(toolbar_view(&harness).filters.text, "");
}

#[test]
fn another_groups_refused_search_raises_no_line() {
    let (fake, harness) = wide();
    select_project(&harness, support::large::WIDE);
    harness.settle_until(|_| {
        [GroupKind::InProgress, GroupKind::ToDo]
            .into_iter()
            .all(|kind| shown_group(&harness, kind).is_some_and(|group| group.rows.len() == 1_000))
    });
    harness.settle();
    fake.refuse_next(Call::Search, 400);

    filter_text(&harness, "export timeout");
    harness.settle_until(|_| !todo_group(&harness).dimmed);
    harness.settle();

    assert_eq!(refused(&harness), None);
    assert!(
        shown_group(&harness, GroupKind::InProgress).is_some_and(|group| !group.rows.is_empty())
    );
}

#[test]
fn a_refused_count_and_a_failed_page_raise_no_line() {
    let (fake, harness) = cut_off_large();
    fake.refuse_next(Call::CountIssues, 400);
    filter_text(&harness, "export timeout");
    undimmed(&harness);
    assert_eq!(refused(&harness), None);
    choose_type(&harness, "Bug");
    harness.settle();
    assert_eq!(refused(&harness), None);
}

#[test]
fn a_filter_lost_without_an_answer_retires_the_line_of_the_old_text() {
    let (fake, harness) = refused_large();
    assert_eq!(refused(&harness), Some(line(PARSER, true, 1)));

    fake.fail_next(Call::SearchToDo, jira_api::JiraError::Unreachable);
    filter_text(&harness, "export timeout");
    undimmed(&harness);

    assert_eq!(refused(&harness), None);
    assert_eq!(todo_rows(&harness), 1_000);
    assert_eq!(filter_text_shown(&harness), "export timeout");
}

fn filter_text_shown(harness: &CoreHarness) -> String {
    toolbar_view(harness).filters.text
}

fn wide_ready() -> (FakeJira, CoreHarness) {
    let (fake, harness) = wide();
    select_project(&harness, support::large::WIDE);
    harness.settle_until(|_| {
        [GroupKind::InProgress, GroupKind::ToDo]
            .into_iter()
            .all(|kind| shown_group(&harness, kind).is_some_and(|group| group.rows.len() == 1_000))
    });
    harness.settle();
    (fake, harness)
}

#[test]
fn a_throttle_of_another_group_keeps_the_to_do_line_for_after_stop() {
    let (fake, harness) = wide_ready();
    filter_text(&harness, QUOTED);
    undimmed(&harness);
    assert_eq!(
        refused(&harness).map(|view| view.message),
        Some(PARSER.to_owned())
    );
    fake.list_fault(ListFault::Limited {
        group: FakeGroup::InProgress,
        project: support::large::WIDE.to_owned(),
        seconds: 20,
        text_only: true,
        times: None,
    });
    let held = fake.hold(Call::SearchToDo);

    filter_text(&harness, "export timeout");
    harness.settle_until(|_| throttle(&harness).is_some());
    assert!(throttle(&harness).is_some());
    harness.send(Intent::StopThrottle);

    assert_eq!(
        refused(&harness).map(|view| view.message),
        Some(PARSER.to_owned())
    );
    held.release();
}

#[test]
fn another_groups_refused_search_is_asked_again_when_the_view_returns() {
    let (fake, harness) = wide_ready();
    fake.refuse_next(Call::Search, 400);
    filter_text(&harness, "export timeout");
    harness.settle_until(|_| !todo_group(&harness).dimmed);
    harness.settle();
    let stale = shown_group(&harness, GroupKind::InProgress)
        .unwrap()
        .rows
        .len();
    assert_eq!(stale, 1_000);

    harness.send(Intent::ShowView {
        view: ViewKind::Epics,
    });
    harness.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
    harness.settle_until(|_| {
        shown_group(&harness, GroupKind::InProgress).is_some_and(|group| group.rows.len() < 1_000)
    });

    assert!(
        shown_group(&harness, GroupKind::InProgress)
            .unwrap()
            .rows
            .len()
            < 1_000
    );
}
