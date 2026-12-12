#![allow(clippy::unwrap_used)]

mod support;

use j4m_core::snapshot::{Screen, ViewKind};
use j4m_core::test_support::CoreHarness;
use j4m_core::{Intent, copy};
use jira_api::local_jira::{Call, FakeGroup, FakeJira, ListFault};
use jira_api::scenario;
use support::large::{
    advance_seconds, cut_off_large, limited, line, refused, searches_for, summaries, throttle,
    throttled_as, to_do_jql, todo_rows, total, try_again, undimmed, view_count, wide,
};
use support::{
    captured_log, choose_type, filter_text, rate_limited, select_project, shown_group, todo_group,
};

const TEXT: &str = "export timeout";
const OTHER: &str = "export";
const FAKE_REFUSAL: &str = "The fake refused this call with 400.";

fn jql(harness: &CoreHarness, text: &str) -> String {
    to_do_jql(harness, None, text)
}

fn throttled_large(seconds: u64) -> (FakeJira, CoreHarness) {
    let (fake, harness) = cut_off_large();
    fake.list_fault(limited(seconds, true, None));
    (fake, harness)
}

fn run_out_the_tries(harness: &CoreHarness, fake: &FakeJira, text: &str) {
    let query = jql(harness, text);
    for tried in 1..4 {
        harness.settle_until(|_| searches_for(fake, &query) == tried);
        harness.settle();
        advance_seconds(harness, 1);
    }
    harness.settle_until(|_| refused(harness).is_some());
    harness.settle();
}

fn four_tries_line(announcement: u64) -> j4m_core::snapshot::RefusedFilterView {
    line(copy::THROTTLE_TRIES_SPENT, true, announcement)
}

fn ended_in_four(text: &str) -> (FakeJira, CoreHarness) {
    let (fake, harness) = throttled_large(1);
    filter_text(&harness, text);
    run_out_the_tries(&harness, &fake, text);
    (fake, harness)
}

#[test]
fn a_throttled_search_keeps_the_throttle_line_through_every_try() {
    let (fake, harness) = throttled_large(1);
    let before = view_count(&harness);
    let query = jql(&harness, TEXT);

    filter_text(&harness, TEXT);
    throttled_as(&harness, 1, 1);

    assert!(todo_group(&harness).dimmed);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::FILTERING));
    assert_eq!(refused(&harness), None);
    for tried in 2..=3 {
        advance_seconds(&harness, 1);
        harness.settle_until(|_| searches_for(&fake, &query) == tried);
        throttled_as(&harness, 1, 1);
        assert_eq!(refused(&harness), None);
        assert!(todo_group(&harness).dimmed);
    }
    assert_ne!(before.as_deref(), Some(copy::FILTERING));
}

#[test]
fn the_fourth_429_ends_the_wait_in_the_line_after_four_tries_and_keeps_the_lists() {
    let (fake, harness) = throttled_large(1);
    let before = todo_group(&harness).head.count_text;
    let query = jql(&harness, TEXT);
    filter_text(&harness, TEXT);
    run_out_the_tries(&harness, &fake, TEXT);

    assert_eq!(refused(&harness), Some(four_tries_line(1)));
    assert_eq!(throttle(&harness), None);
    assert!(!todo_group(&harness).dimmed);
    assert_eq!(todo_group(&harness).head.count_text, before);
    assert_eq!(
        view_count(&harness),
        Some(copy::about_issues(total() as u64 + 1))
    );
    assert_eq!(todo_rows(&harness), 1_000);
    assert_eq!(support::toolbar_view(&harness).filters.text, TEXT);
    assert_eq!(searches_for(&fake, &query), 4);
}

#[test]
fn four_throttled_tries_send_no_fifth_request_by_themselves() {
    let (fake, harness) = ended_in_four(TEXT);
    let query = jql(&harness, TEXT);

    advance_seconds(&harness, 300);

    assert_eq!(searches_for(&fake, &query), 4);
    assert_eq!(throttle(&harness), None);
    assert_eq!(refused(&harness), Some(four_tries_line(1)));
}

#[test]
fn try_again_after_four_tries_finds_the_far_match_and_clears_the_line() {
    let (fake, harness) = ended_in_four(TEXT);
    fake.clear_list_faults();
    let held = fake.hold(Call::SearchToDo);

    try_again(&harness);
    harness.settle();

    assert!(todo_group(&harness).dimmed);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::FILTERING));
    assert_eq!(
        refused(&harness),
        Some(line(copy::THROTTLE_TRIES_SPENT, false, 1))
    );
    held.release();
    undimmed(&harness);
    assert_eq!(summaries(todo_group(&harness)), [scenario::LARGE_MATCH]);
    assert_eq!(refused(&harness), None);
}

#[test]
fn try_again_throttled_hands_the_place_to_the_throttle_line_and_ends_in_the_line_again() {
    let (fake, harness) = ended_in_four(TEXT);
    let query = jql(&harness, TEXT);

    try_again(&harness);
    throttled_as(&harness, 1, 1);
    assert_eq!(refused(&harness), None);
    for tried in 5..=7 {
        harness.settle_until(|_| searches_for(&fake, &query) == tried - 1);
        harness.settle();
        advance_seconds(&harness, 1);
    }
    harness.settle_until(|_| refused(&harness).is_some());

    assert_eq!(searches_for(&fake, &query), 8);
    assert_eq!(refused(&harness), Some(four_tries_line(2)));
    assert_eq!(throttle(&harness), None);
}

#[test]
fn try_again_refused_with_400_carries_jiras_message() {
    let (fake, harness) = ended_in_four(TEXT);
    fake.clear_list_faults();
    fake.refuse_next(Call::SearchToDo, 400);

    try_again(&harness);
    undimmed(&harness);

    assert_eq!(refused(&harness), Some(line(FAKE_REFUSAL, true, 2)));
}

#[test]
fn stop_keeps_the_lists_raises_no_line_and_sends_nothing_more() {
    let (fake, harness) = throttled_large(1);
    let before = todo_group(&harness).head.count_text;
    let query = jql(&harness, TEXT);
    filter_text(&harness, TEXT);
    throttled_as(&harness, 1, 1);

    harness.send(Intent::StopThrottle);
    advance_seconds(&harness, 60);

    assert_eq!(throttle(&harness), None);
    assert_eq!(refused(&harness), None);
    assert!(!todo_group(&harness).dimmed);
    assert_eq!(todo_group(&harness).head.count_text, before);
    assert_eq!(
        view_count(&harness),
        Some(copy::about_issues(total() as u64 + 1))
    );
    assert_eq!(todo_rows(&harness), 1_000);
    assert_eq!(searches_for(&fake, &query), 1);
}

#[test]
fn stop_during_a_retry_in_flight_discards_whatever_it_is_answered() {
    for answered_200 in [true, false] {
        let (fake, harness) = throttled_large(1);
        let query = jql(&harness, TEXT);
        filter_text(&harness, TEXT);
        throttled_as(&harness, 1, 1);
        let held = fake.hold(Call::SearchToDo);
        advance_seconds(&harness, 1);
        harness.settle_until(|_| searches_for(&fake, &query) == 2);
        assert!(throttle(&harness).is_some());

        harness.send(Intent::StopThrottle);
        if answered_200 {
            fake.clear_list_faults();
        }
        held.release();
        advance_seconds(&harness, 60);

        assert_eq!(todo_rows(&harness), 1_000, "{answered_200}");
        assert_eq!(throttle(&harness), None);
        assert_eq!(refused(&harness), None);
        assert!(!todo_group(&harness).dimmed);
        assert_eq!(searches_for(&fake, &query), 2);
    }
}

#[test]
fn after_stop_the_next_change_has_four_tries_of_its_own() {
    let (fake, harness) = throttled_large(1);
    filter_text(&harness, TEXT);
    throttled_as(&harness, 1, 1);
    harness.send(Intent::StopThrottle);

    filter_text(&harness, OTHER);
    let query = jql(&harness, OTHER);
    throttled_as(&harness, 1, 1);
    assert_eq!(searches_for(&fake, &query), 1);
    run_out_the_tries(&harness, &fake, OTHER);

    assert_eq!(searches_for(&fake, &query), 4);
    assert_eq!(refused(&harness), Some(four_tries_line(1)));
}

#[test]
fn every_try_sends_the_filters_as_the_manager_set_them() {
    let (fake, harness) = throttled_large(1);
    choose_type(&harness, "Bug");
    harness.settle();
    harness.advance(j4m_core::PAUSE);
    filter_text(&harness, TEXT);
    let bug = support::type_id(support::toolbar_view(&harness).filters, "Bug");
    let query = to_do_jql(&harness, bug.as_deref(), TEXT);
    run_out_the_tries(&harness, &fake, TEXT);

    assert_eq!(searches_for(&fake, &query), 4);
}

#[test]
fn a_200_on_any_try_replaces_the_lists_and_clears_the_throttle_line() {
    for throttled_tries in 0..=3_u32 {
        let (fake, harness) = cut_off_large();
        fake.list_fault(limited(1, true, Some(throttled_tries)));
        let query = jql(&harness, TEXT);

        filter_text(&harness, TEXT);
        for tried in 1..=throttled_tries {
            harness.settle_until(|_| searches_for(&fake, &query) == tried as usize);
            harness.settle();
            advance_seconds(&harness, 1);
        }
        undimmed(&harness);

        assert_eq!(
            summaries(todo_group(&harness)),
            [scenario::LARGE_MATCH],
            "{throttled_tries}"
        );
        assert_eq!(throttle(&harness), None);
        assert_eq!(refused(&harness), None);
        assert_eq!(searches_for(&fake, &query), throttled_tries as usize + 1);
    }
}

#[test]
fn a_change_during_the_wait_ends_it_and_the_new_search_starts_at_its_first_try() {
    let (fake, harness) = throttled_large(1);
    let old = jql(&harness, TEXT);
    let new = jql(&harness, OTHER);
    filter_text(&harness, TEXT);
    for tried in 1..3 {
        harness.settle_until(|_| searches_for(&fake, &old) == tried);
        harness.settle();
        advance_seconds(&harness, 1);
    }
    harness.settle_until(|_| searches_for(&fake, &old) == 3);
    harness.settle();

    support::type_text(&harness, OTHER);
    harness.settle();
    assert_eq!(throttle(&harness), None);
    harness.advance(j4m_core::PAUSE);
    harness.settle_until(|_| searches_for(&fake, &new) == 1);
    advance_seconds(&harness, 30);

    assert_eq!(searches_for(&fake, &old), 3);
    assert_eq!(searches_for(&fake, &new), 4);
    assert_eq!(refused(&harness), Some(four_tries_line(1)));
}

#[test]
fn a_429_with_a_retry_after_that_is_not_waited_out_ends_at_once_in_the_fallback_line() {
    for seconds in [31_u64, 45] {
        let (fake, harness) = throttled_large(seconds);
        let query = jql(&harness, TEXT);
        filter_text(&harness, TEXT);
        undimmed(&harness);

        assert_eq!(searches_for(&fake, &query), 1, "{seconds}");
        assert_eq!(throttle(&harness), None);
        assert_eq!(
            refused(&harness),
            Some(line(copy::SEARCH_NOT_ANSWERED, true, 1))
        );

        try_again(&harness);
        undimmed(&harness);

        assert_eq!(searches_for(&fake, &query), 2);
        assert_eq!(throttle(&harness), None);
        assert_eq!(
            refused(&harness),
            Some(line(copy::SEARCH_NOT_ANSWERED, true, 2))
        );
    }
}

#[test]
fn a_429_with_no_retry_after_ends_at_once_in_the_fallback_line() {
    let (fake, harness) = cut_off_large();
    fake.fail_next(Call::SearchToDo, rate_limited(None));
    let query = jql(&harness, TEXT);

    filter_text(&harness, TEXT);
    undimmed(&harness);

    assert_eq!(searches_for(&fake, &query), 1);
    assert_eq!(
        refused(&harness),
        Some(line(copy::SEARCH_NOT_ANSWERED, true, 1))
    );
}

#[test]
fn a_waited_429_then_an_unretried_one_ends_in_the_fallback_not_the_four_tries_line() {
    let (fake, harness) = cut_off_large();
    fake.fail_next(Call::SearchToDo, rate_limited(Some(1)));
    fake.fail_next(Call::SearchToDo, rate_limited(None));
    let query = jql(&harness, TEXT);

    filter_text(&harness, TEXT);
    throttled_as(&harness, 1, 1);
    advance_seconds(&harness, 1);
    undimmed(&harness);

    assert_eq!(searches_for(&fake, &query), 2);
    assert_eq!(throttle(&harness), None);
    assert_eq!(
        refused(&harness),
        Some(line(copy::SEARCH_NOT_ANSWERED, true, 1))
    );
}

#[test]
fn a_fourth_429_with_no_retry_after_still_reads_four_tries() {
    let (fake, harness) = cut_off_large();
    for _ in 0..3 {
        fake.fail_next(Call::SearchToDo, rate_limited(Some(1)));
    }
    fake.fail_next(Call::SearchToDo, rate_limited(None));

    filter_text(&harness, TEXT);
    run_out_the_tries(&harness, &fake, TEXT);

    assert_eq!(refused(&harness), Some(four_tries_line(1)));
}

#[test]
fn a_retry_after_of_zero_reads_trying_again_in_0_s_and_retries_at_once() {
    let (fake, harness) = throttled_large(0);
    let query = jql(&harness, TEXT);
    let _ = harness.published();

    filter_text(&harness, TEXT);
    harness.settle_until(|_| refused(&harness).is_some());
    harness.settle();

    let zero = copy::throttle_line(0);
    let shown_zero = harness
        .published()
        .into_iter()
        .any(|snapshot| match snapshot.screen {
            Screen::Main(view) => view
                .issues
                .and_then(|issues| issues.throttle)
                .is_some_and(|line| line.text == zero),
            _ => false,
        });
    assert!(shown_zero);
    assert_eq!(searches_for(&fake, &query), 4);
    assert_eq!(refused(&harness), Some(four_tries_line(1)));
}

#[test]
fn a_change_while_the_line_shows_keeps_it_until_its_search_answers() {
    let (fake, harness) = ended_in_four(TEXT);
    fake.clear_list_faults();
    let held = fake.hold(Call::SearchToDo);

    support::type_text(&harness, OTHER);
    harness.settle();
    assert_eq!(
        refused(&harness).map(|view| view.message),
        Some(copy::THROTTLE_TRIES_SPENT.to_owned())
    );
    harness.advance(j4m_core::PAUSE);
    assert_eq!(
        refused(&harness).map(|view| view.message),
        Some(copy::THROTTLE_TRIES_SPENT.to_owned())
    );
    held.release();
    undimmed(&harness);

    assert_eq!(refused(&harness), None);
    assert!(todo_rows(&harness) > 0);
}

#[test]
fn a_change_while_the_line_shows_that_is_throttled_takes_the_place_and_one_refused_replaces_the_message()
 {
    let (fake, harness) = ended_in_four(TEXT);
    fake.clear_list_faults();
    fake.list_fault(limited(1, true, Some(1)));
    filter_text(&harness, OTHER);
    throttled_as(&harness, 1, 1);
    assert_eq!(refused(&harness), None);
    advance_seconds(&harness, 1);
    undimmed(&harness);
    assert_eq!(refused(&harness), None);

    fake.clear_list_faults();
    fake.list_fault(limited(1, true, None));
    let query = jql(&harness, "export timeout x");
    filter_text(&harness, "export timeout x");
    run_out_the_tries(&harness, &fake, "export timeout x");
    assert_eq!(searches_for(&fake, &query), 4);
    fake.clear_list_faults();
    fake.refuse_next(Call::SearchToDo, 400);
    filter_text(&harness, "export x");
    undimmed(&harness);
    assert_eq!(refused(&harness), Some(line(FAKE_REFUSAL, true, 3)));
}

#[test]
fn a_project_switch_ends_the_wait_and_sends_nothing_more() {
    let (fake, harness) = throttled_large(1);
    let query = jql(&harness, TEXT);
    filter_text(&harness, TEXT);
    throttled_as(&harness, 1, 1);

    select_project(&harness, "CASE");
    advance_seconds(&harness, 60);

    assert_eq!(searches_for(&fake, &query), 1);
    assert_eq!(refused(&harness), None);
    assert_eq!(throttle(&harness), None);
}

#[test]
fn a_wait_runs_on_while_the_manager_is_on_epics_and_the_return_shows_where_it_reached() {
    let (fake, harness) = throttled_large(1);
    let query = jql(&harness, TEXT);
    filter_text(&harness, TEXT);
    throttled_as(&harness, 1, 1);

    harness.send(Intent::ShowView {
        view: ViewKind::Epics,
    });
    harness.settle();
    assert!(support::main_view(&harness).issues.is_none());
    for tried in 2..=4 {
        advance_seconds(&harness, 1);
        harness.settle_until(|_| searches_for(&fake, &query) == tried);
    }
    harness.settle();
    harness.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
    harness.settle();

    assert_eq!(searches_for(&fake, &query), 4);
    assert_eq!(refused(&harness), Some(four_tries_line(1)));
    assert_eq!(throttle(&harness), None);
    assert_eq!(support::toolbar_view(&harness).filters.text, TEXT);
    assert_eq!(todo_rows(&harness), 1_000);
}

#[test]
fn returning_during_the_wait_shows_the_throttle_line_with_the_wait_still_running() {
    let (fake, harness) = throttled_large(20);
    let query = jql(&harness, TEXT);
    filter_text(&harness, TEXT);
    throttled_as(&harness, 20, 20);

    harness.send(Intent::ShowView {
        view: ViewKind::Epics,
    });
    advance_seconds(&harness, 5);
    harness.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
    harness.settle();

    assert_eq!(throttle(&harness).unwrap().text, copy::throttle_line(15));
    assert_eq!(searches_for(&fake, &query), 1);
    assert!(todo_group(&harness).dimmed);
}

#[test]
fn the_line_after_four_tries_returns_with_the_same_words_and_no_new_announcement() {
    let (fake, harness) = ended_in_four(TEXT);
    let query = jql(&harness, TEXT);

    harness.send(Intent::ShowView {
        view: ViewKind::Epics,
    });
    harness.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
    harness.settle();
    advance_seconds(&harness, 5);

    assert_eq!(refused(&harness), Some(four_tries_line(1)));
    assert_eq!(searches_for(&fake, &query), 4);
    assert!(!todo_group(&harness).dimmed);
}

#[test]
fn the_no_match_empty_state_stays_under_the_line() {
    let (fake, harness) = throttled_large(1);
    fake.clear_list_faults();
    filter_text(&harness, "gateway");
    undimmed(&harness);
    assert_eq!(todo_rows(&harness), 0);
    fake.list_fault(limited(1, true, None));

    filter_text(&harness, TEXT);
    run_out_the_tries(&harness, &fake, TEXT);

    assert_eq!(refused(&harness), Some(four_tries_line(1)));
    assert_eq!(todo_rows(&harness), 0);
    assert_eq!(
        todo_group(&harness).foot,
        Some(j4m_core::snapshot::GroupFoot::NoMatch {
            line: copy::NO_MATCH.to_owned()
        })
    );
}

#[test]
fn another_groups_fourth_429_raises_no_line_and_a_held_to_do_line_waits_for_the_throttle_line() {
    let (fake, harness) = wide();
    select_project(&harness, support::large::WIDE);
    harness.settle_until(|_| {
        shown_group(&harness, j4m_core::snapshot::GroupKind::ToDo)
            .is_some_and(|group| group.rows.len() == 1_000)
    });
    harness.settle();
    fake.list_fault(ListFault::Limited {
        group: FakeGroup::InProgress,
        project: support::large::WIDE.to_owned(),
        seconds: 1,
        text_only: true,
        times: None,
    });

    filter_text(&harness, TEXT);
    harness.settle_until(|_| throttle(&harness).is_some());
    for _ in 0..8 {
        advance_seconds(&harness, 1);
    }
    harness.settle();

    assert_eq!(refused(&harness), None);
    assert!(
        shown_group(&harness, j4m_core::snapshot::GroupKind::InProgress)
            .is_some_and(|group| !group.rows.is_empty())
    );
}

#[test]
fn a_429_on_a_first_load_page_a_load_more_page_or_a_count_raises_no_line() {
    let (fake, harness) = cut_off_large();
    fake.fail_next(Call::CountIssues, rate_limited(Some(1)));
    support::large::load_more(&harness);
    harness.settle();
    advance_seconds(&harness, 10);

    assert_eq!(refused(&harness), None);
    assert_eq!(throttle(&harness), None);
}

#[test]
fn nothing_but_statuses_reaches_the_log() {
    let log = captured_log();
    let (fake, harness) = throttled_large(1);
    filter_text(&harness, TEXT);
    run_out_the_tries(&harness, &fake, TEXT);
    harness.settle();

    let text = std::fs::read_to_string(log.path()).unwrap();
    assert!(!text.contains(TEXT));
    assert!(!text.contains(copy::THROTTLE_TRIES_SPENT));
    assert!(!text.contains(scenario::LARGE_MATCH));
}
