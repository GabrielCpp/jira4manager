#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::snapshot::{
    GroupFoot, IssuesState, ListId, PaletteContext, PaletteIntent, PaletteMode, Pill, ViewKind,
};
use j4m_core::test_support::{CoreHarness, TEST_TOKEN};
use j4m_core::{Intent, PAUSE, copy};
use jira_api::local_jira::{Call, Ending, FakeGroup, FakeJira, Held, ListFault, Recorded};
use jira_api::scenario;
use support::large::{
    LARGE, cut_off_at, cut_off_large, large, large_queued, limited, load_more, more, searches_for,
    shaped, summaries, throttle, throttled_as, to_do_jql, to_do_searches, todo_rows, view_count,
};
use support::{
    captured_log, choose_type, group_of, group_views, pick_value, requests_to, select_project,
    signed_in_to, todo_group, toolbar_view, type_id, type_text,
};

const STEP: Duration = Duration::from_millis(50);
const JUST_BEFORE: Duration = PAUSE.saturating_sub(Duration::from_millis(1));

fn typed(harness: &CoreHarness, text: &str) {
    type_text(harness, text);
    harness.settle();
}

fn chosen(harness: &CoreHarness, name: &str) {
    choose_type(harness, name);
    harness.settle();
}

fn wait(harness: &CoreHarness, by: Duration) {
    harness.settle();
    harness.advance(by);
}

fn text_jql(harness: &CoreHarness, text: &str) -> String {
    to_do_jql(harness, None, text)
}

fn pauses(harness: &CoreHarness) -> usize {
    harness.clock.registered(PAUSE)
}

fn first_pages(fake: &FakeJira) -> Vec<Recorded> {
    to_do_searches(fake)
        .into_iter()
        .filter(|request| request.token.is_none())
        .collect()
}

fn endings(fake: &FakeJira, jql: &str) -> Vec<Ending> {
    to_do_searches(fake)
        .into_iter()
        .filter(|request| request.detail == jql)
        .map(|request| request.ending)
        .collect()
}

fn large_searches(fake: &FakeJira) -> usize {
    [Call::SearchToDo, Call::Search]
        .into_iter()
        .flat_map(|call| requests_to(fake, call))
        .filter(|request| request.target == LARGE)
        .count()
}

fn large_counts(fake: &FakeJira) -> Vec<Recorded> {
    requests_to(fake, Call::CountIssues)
        .into_iter()
        .filter(|request| request.target == LARGE)
        .collect()
}

fn settled_undimmed(harness: &CoreHarness) {
    harness.settle_until(|_| !todo_group(harness).dimmed);
    harness.settle();
}

#[test]
fn the_journey_types_and_ticks_bug_in_one_pause_and_finds_the_far_bug() {
    let (fake, harness) = cut_off_large();
    let before = to_do_searches(&fake).len();
    let bug = type_id(toolbar_view(&harness).filters, "Bug").unwrap();
    let words = "export timeout";
    for end in 1..=words.len() {
        typed(&harness, &words[..end]);
        wait(&harness, Duration::from_millis(80));
    }
    chosen(&harness, "Bug");
    assert_eq!(to_do_searches(&fake).len(), before);
    wait(&harness, PAUSE);
    settled_undimmed(&harness);

    let searches = to_do_searches(&fake);
    assert_eq!(searches.len(), before + 1);
    let jql = &searches[before].detail;
    assert_eq!(*jql, to_do_jql(&harness, Some(&bug), words));
    assert!(jql.contains(&format!("issuetype in ({bug})")), "{jql}");
    assert!(jql.contains("text ~ \"export timeout\""), "{jql}");
    let todo = todo_group(&harness);
    assert_eq!(summaries(todo.clone()), [scenario::LARGE_MATCH]);
    assert_eq!(todo.head.count_text, "1");
    assert_eq!(toolbar_view(&harness).filters.text, words);
}

#[test]
fn a_letter_shows_at_once_and_its_search_leaves_three_hundred_ms_after_the_last_change() {
    let (fake, harness) = cut_off_large();
    let jql = text_jql(&harness, "e");

    typed(&harness, "e");
    assert_eq!(toolbar_view(&harness).filters.text, "e");
    wait(&harness, JUST_BEFORE);
    assert_eq!(searches_for(&fake, &jql), 0);
    assert!(todo_group(&harness).dimmed);

    wait(&harness, Duration::from_millis(1));
    assert_eq!(searches_for(&fake, &jql), 1);
}

#[test]
fn five_letters_within_two_hundred_ms_send_one_search_with_all_five() {
    let (fake, harness) = cut_off_large();
    let before = to_do_searches(&fake).len();

    for text in ["e", "ex", "exp", "expo", "expor"] {
        typed(&harness, text);
        wait(&harness, STEP);
    }
    wait(&harness, PAUSE);

    let searches = to_do_searches(&fake);
    assert_eq!(searches.len(), before + 1);
    assert_eq!(searches[before].detail, text_jql(&harness, "expor"));
}

#[test]
fn a_sixth_letter_two_hundred_fifty_ms_later_restarts_the_pause_and_sends_six_letters() {
    let (fake, harness) = cut_off_large();
    let before = to_do_searches(&fake).len();
    for text in ["e", "ex", "exp", "expo", "expor"] {
        typed(&harness, text);
        wait(&harness, STEP);
    }
    wait(&harness, Duration::from_millis(200));

    typed(&harness, "export");
    wait(&harness, PAUSE);

    let searches = to_do_searches(&fake);
    assert_eq!(searches.len(), before + 1);
    assert_eq!(searches[before].detail, text_jql(&harness, "export"));
    assert_eq!(searches_for(&fake, &text_jql(&harness, "expor")), 0);
}

#[test]
fn an_answer_of_earlier_text_landing_in_the_new_pause_is_cancelled_and_never_shown() {
    let (fake, harness) = cut_off_large();
    let older = text_jql(&harness, "export");
    let held = fake.hold_where(Call::SearchToDo, &older);
    typed(&harness, "export");
    wait(&harness, PAUSE);
    assert_eq!(endings(&fake, &older), [Ending::Open]);

    typed(&harness, "export timeout");
    held.release();
    harness.settle();

    assert_eq!(endings(&fake, &older), [Ending::Cancelled]);
    assert_eq!(todo_rows(&harness), 1_000);
    assert!(todo_group(&harness).dimmed);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::FILTERING));
    wait(&harness, PAUSE);
    settled_undimmed(&harness);
    assert_eq!(summaries(todo_group(&harness)), [scenario::LARGE_MATCH]);
}

#[test]
fn five_type_choices_within_two_hundred_ms_send_one_search_with_the_last_choice() {
    let (fake, harness) = cut_off_large();
    let before = first_pages(&fake).len();
    let bug = type_id(toolbar_view(&harness).filters, "Bug").unwrap();

    for name in ["Bug", "Story", copy::ALL_TYPES, "Task", "Bug"] {
        if name == copy::ALL_TYPES {
            harness.send(Intent::ChooseType { id: None });
            harness.settle();
        } else {
            chosen(&harness, name);
        }
        wait(&harness, Duration::from_millis(40));
    }
    wait(&harness, PAUSE);

    let searches = first_pages(&fake);
    assert_eq!(searches.len(), before + 1);
    assert_eq!(searches[before].detail, to_do_jql(&harness, Some(&bug), ""));
}

#[test]
fn text_and_a_type_in_one_pause_go_in_one_search() {
    let (fake, harness) = cut_off_large();
    let before = to_do_searches(&fake).len();
    let bug = type_id(toolbar_view(&harness).filters, "Bug").unwrap();

    typed(&harness, "export");
    wait(&harness, Duration::from_millis(100));
    chosen(&harness, "Bug");
    wait(&harness, PAUSE);

    let searches = to_do_searches(&fake);
    assert_eq!(searches.len(), before + 1);
    assert_eq!(
        searches[before].detail,
        to_do_jql(&harness, Some(&bug), "export")
    );
}

#[test]
fn clear_filters_within_a_pause_sends_one_search_for_the_cleared_filters() {
    let (fake, harness) = cut_off_large();
    typed(&harness, "export");
    wait(&harness, PAUSE);
    settled_undimmed(&harness);
    let before = first_pages(&fake).len();

    chosen(&harness, "Bug");
    wait(&harness, Duration::from_millis(100));
    harness.send(Intent::ClearFilters);
    harness.settle();
    wait(&harness, PAUSE);

    let searches = first_pages(&fake);
    assert_eq!(searches.len(), before + 1);
    assert_eq!(searches[before].detail, text_jql(&harness, ""));
}

#[test]
fn clear_filters_alone_on_a_filtered_group_dims_it_and_asks_after_the_pause() {
    let (fake, harness) = cut_off_large();
    typed(&harness, "export");
    wait(&harness, PAUSE);
    settled_undimmed(&harness);
    let before = first_pages(&fake).len();

    harness.send(Intent::ClearFilters);
    harness.settle();

    assert!(todo_group(&harness).dimmed);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::FILTERING));
    assert_eq!(first_pages(&fake).len(), before);
    wait(&harness, PAUSE);
    let searches = first_pages(&fake);
    assert_eq!(searches.len(), before + 1);
    assert_eq!(searches[before].detail, text_jql(&harness, ""));
}

#[test]
fn clear_filters_with_only_an_epic_ticked_asks_the_unfiltered_query_after_the_pause() {
    let (fake, harness) = cut_off_large();
    pick_value(&harness, Pill::Epic, copy::NO_EPIC);
    harness.settle();
    wait(&harness, PAUSE);
    settled_undimmed(&harness);
    let before = first_pages(&fake).len();

    harness.send(Intent::ClearFilters);
    harness.settle();

    assert!(todo_group(&harness).dimmed);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::FILTERING));
    assert_eq!(first_pages(&fake).len(), before);
    wait(&harness, PAUSE);
    settled_undimmed(&harness);
    let searches = first_pages(&fake);
    assert_eq!(searches.len(), before + 1);
    assert_eq!(searches[before].detail, text_jql(&harness, ""));
}

#[test]
fn a_pause_ending_on_the_shown_filters_sends_nothing_and_restores_the_count() {
    let (fake, harness) = cut_off_large();
    let count = view_count(&harness);
    let searches = large_searches(&fake);

    typed(&harness, "x");
    assert_eq!(view_count(&harness).as_deref(), Some(copy::FILTERING));
    typed(&harness, "");
    wait(&harness, PAUSE);

    assert_eq!(large_searches(&fake), searches);
    assert!(!todo_group(&harness).dimmed);
    assert!(!todo_group(&harness).head.busy);
    assert_eq!(view_count(&harness), count);
    assert_eq!(todo_group(&harness).foot, Some(cut_off_at(1_000)));
}

#[test]
fn returning_to_the_shown_filters_cancels_the_search_in_flight_for_the_others() {
    let (fake, harness) = cut_off_large();
    let count = view_count(&harness);
    let other = text_jql(&harness, "a");
    let held = fake.hold_where(Call::SearchToDo, &other);
    typed(&harness, "a");
    wait(&harness, PAUSE);
    let searches = large_searches(&fake);

    typed(&harness, "");
    wait(&harness, PAUSE);
    held.release();
    harness.settle();

    assert_eq!(endings(&fake, &other), [Ending::Cancelled]);
    assert_eq!(large_searches(&fake), searches);
    assert!(!todo_group(&harness).dimmed);
    assert_eq!(todo_rows(&harness), 1_000);
    assert_eq!(view_count(&harness), count);
}

#[test]
fn returning_to_the_shown_filters_cancels_the_count_in_flight_and_asks_it_again() {
    let (fake, harness) = large(scenario::LARGE_OPEN);
    let held = fake.hold(Call::CountIssues);
    select_project(&harness, LARGE);
    harness.settle_until(|_| todo_rows(&harness) == 1_000 && large_counts(&fake).len() == 1);
    harness.settle();

    typed(&harness, "a");
    typed(&harness, "");
    wait(&harness, PAUSE);

    let counts = large_counts(&fake);
    assert_eq!(counts.len(), 2);
    assert_eq!(counts[0].ending, Ending::Cancelled);
    assert_eq!(counts[1].detail, counts[0].detail);
    assert_eq!(todo_group(&harness).head.count_text, copy::COUNTING);
    held.release();
    harness.settle_until(|_| todo_group(&harness).head.count_text != copy::COUNTING);
    assert_eq!(todo_group(&harness).foot, Some(cut_off_at(1_000)));
}

#[test]
fn returning_to_the_shown_filters_ends_a_throttle_wait_and_sends_no_retry() {
    let (fake, harness) = cut_off_large();
    fake.list_fault(limited(20, true, None));
    let throttled = text_jql(&harness, "export");
    typed(&harness, "export");
    wait(&harness, PAUSE);
    throttled_as(&harness, 20, 20);
    let sent = searches_for(&fake, &throttled);

    typed(&harness, "");
    assert_eq!(throttle(&harness), None);
    wait(&harness, PAUSE);
    for _ in 0..30 {
        wait(&harness, Duration::from_secs(1));
    }

    assert_eq!(searches_for(&fake, &throttled), sent);
    assert_eq!(throttle(&harness), None);
    assert!(!todo_group(&harness).dimmed);
    assert_eq!(todo_rows(&harness), 1_000);
}

fn assert_small_settled(harness: &CoreHarness, step: &str) {
    let groups = match support::issues_view(harness).state {
        IssuesState::Groups { groups, .. } => groups,
        _ => Vec::new(),
    };
    for group in groups {
        assert!(!group.dimmed, "{step}: {}", group.head.name);
        assert!(!group.head.busy, "{step}: {}", group.head.name);
    }
    assert_ne!(
        view_count(harness).as_deref(),
        Some(copy::FILTERING),
        "{step}"
    );
}

#[test]
fn a_small_project_narrows_on_screen_sends_nothing_and_runs_no_pause() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to(&fake);
    select_project(&harness, "CASE");
    harness.settle_until(|_| !group_views(&harness).is_empty());
    harness.settle();
    let (sent, paused) = (fake.requests().len(), pauses(&harness));
    let every = todo_rows(&harness);
    let names: Vec<String> = toolbar_view(&harness)
        .filters
        .types
        .into_iter()
        .map(|chip| chip.name)
        .collect();

    for name in &names {
        chosen(&harness, name);
        assert_small_settled(&harness, name);
    }
    typed(&harness, "zzzz-no-such-issue");
    assert_small_settled(&harness, "typed");
    assert!(matches!(
        support::issues_view(&harness).state,
        IssuesState::NoMatch { .. }
    ));
    typed(&harness, "");
    assert_small_settled(&harness, "erased");
    harness.send(Intent::ClearFilters);
    harness.settle();
    assert_small_settled(&harness, "cleared");
    wait(&harness, PAUSE);

    assert_eq!(todo_rows(&harness), every);
    assert_eq!(fake.requests().len(), sent);
    assert_eq!(pauses(&harness), paused);
}

#[test]
fn ticking_each_other_picker_on_a_cut_off_group_waits_the_pause_and_asks_once() {
    let (fake, harness) = cut_off_large();
    let before = first_pages(&fake).len();

    for pill in [
        Pill::Epic,
        Pill::Label,
        Pill::Assignee,
        Pill::Priority,
        Pill::Status,
    ] {
        harness.send(Intent::TogglePill { pill });
        harness.settle();
        let first = support::pill_list(toolbar_view(&harness).filters, pill)
            .values
            .first()
            .map(|value| value.token.clone());
        let token = first.unwrap();
        harness.send(Intent::ToggleValue { pill, token });
        harness.settle();
        harness.send(Intent::TogglePill { pill });
        harness.settle();
        assert!(todo_group(&harness).dimmed, "{pill:?}");
        assert_eq!(
            view_count(&harness).as_deref(),
            Some(copy::FILTERING),
            "{pill:?}"
        );
        wait(&harness, STEP);
    }
    assert_eq!(first_pages(&fake).len(), before);
    wait(&harness, PAUSE);
    settled_undimmed(&harness);

    let searches = first_pages(&fake);
    assert_eq!(searches.len(), before + 1);
    let jql = &searches[before].detail;
    for clause in [
        "parent is EMPTY",
        "labels is EMPTY",
        "assignee is EMPTY",
        "priority in (",
        "status in (",
    ] {
        assert!(jql.contains(clause), "{clause} in {jql}");
    }
}

#[test]
fn a_cut_off_group_waits_the_pause_while_a_whole_group_narrows_at_once() {
    let (fake, harness) = cut_off_large();
    let searches = large_searches(&fake);
    let progress_before = support::group_views(&harness)
        .into_iter()
        .find(|group| group.list != todo_group(&harness).list)
        .unwrap()
        .rows
        .len();

    typed(&harness, "retry");
    wait(&harness, JUST_BEFORE);

    let progress = support::group_views(&harness)
        .into_iter()
        .find(|group| group.list != todo_group(&harness).list)
        .unwrap();
    assert!(!progress.dimmed);
    assert!(progress.rows.len() < progress_before);
    assert_eq!(summaries(progress), [scenario::LARGE_RETRY.to_owned()]);
    assert!(todo_group(&harness).dimmed);
    assert_eq!(todo_rows(&harness), 1_000);
    assert_eq!(large_searches(&fake), searches);

    wait(&harness, Duration::from_millis(1));
    assert_eq!(large_searches(&fake), searches + 1);
    assert_eq!(searches_for(&fake, &text_jql(&harness, "retry")), 1);
}

#[test]
fn two_changes_with_the_older_search_held_leave_only_the_newer_search_open() {
    let (fake, harness) = cut_off_large();
    let older = text_jql(&harness, "export");
    let newer = text_jql(&harness, "export timeout");
    let held_older = fake.hold_where(Call::SearchToDo, &older);
    let held_newer = fake.hold_where(Call::SearchToDo, &newer);
    typed(&harness, "export");
    wait(&harness, PAUSE);

    typed(&harness, "export timeout");
    wait(&harness, PAUSE);

    assert_eq!(endings(&fake, &older), [Ending::Cancelled]);
    assert_eq!(endings(&fake, &newer), [Ending::Open]);
    let open: Vec<Recorded> = to_do_searches(&fake)
        .into_iter()
        .filter(|request| request.ending == Ending::Open)
        .collect();
    assert_eq!(open.len(), 1);
    assert!(todo_group(&harness).dimmed);
    held_older.release();
    held_newer.release();
    settled_undimmed(&harness);
    assert_eq!(summaries(todo_group(&harness)), [scenario::LARGE_MATCH]);
}

#[test]
fn a_change_during_a_throttle_wait_clears_the_line_and_a_throttled_newer_search_shows_its_own() {
    let (_fake, harness) = {
        let (fake, harness) = cut_off_large();
        fake.list_fault(limited(20, true, None));
        (fake, harness)
    };
    typed(&harness, "export");
    wait(&harness, PAUSE);
    throttled_as(&harness, 20, 20);
    wait(&harness, Duration::from_secs(3));

    typed(&harness, "export timeout");

    assert_eq!(throttle(&harness), None);
    assert!(todo_group(&harness).dimmed);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::FILTERING));
    wait(&harness, PAUSE);
    assert!(throttled_as(&harness, 20, 20).is_some());
}

#[test]
fn a_change_during_load_more_stops_the_press_and_holds_the_button_on_load_more() {
    let (fake, harness) = cut_off_large();
    let twelfth = fake.hold_todo_page(LARGE, 12);
    load_more(&harness);
    harness.settle_until(|_| todo_rows(&harness) == 1_100);
    harness.settle();

    typed(&harness, "export timeout");

    assert_eq!(todo_rows(&harness), 1_100);
    assert!(todo_group(&harness).dimmed);
    assert_eq!(
        todo_group(&harness).foot,
        Some(more(1_100, copy::LOAD_MORE, false))
    );
    let stopped: Vec<Recorded> = to_do_searches(&fake)
        .into_iter()
        .filter(|request| request.ending == Ending::Cancelled)
        .collect();
    assert_eq!(stopped.len(), 1);
    twelfth.release();
    harness.settle();
    assert_eq!(todo_rows(&harness), 1_100);
    wait(&harness, PAUSE);
    settled_undimmed(&harness);
    assert_eq!(summaries(todo_group(&harness)), [scenario::LARGE_MATCH]);
    assert_eq!(todo_group(&harness).foot, None);
}

#[test]
fn a_stopped_press_offers_load_more_again_when_the_pause_ends_on_the_shown_filters() {
    let (fake, harness) = cut_off_large();
    let twelfth = fake.hold_todo_page(LARGE, 12);
    load_more(&harness);
    harness.settle_until(|_| todo_rows(&harness) == 1_100);
    harness.settle();
    typed(&harness, "x");
    twelfth.release();
    let sent = to_do_searches(&fake).len();

    typed(&harness, "");
    wait(&harness, PAUSE);

    assert_eq!(to_do_searches(&fake).len(), sent);
    assert!(!todo_group(&harness).dimmed);
    assert_eq!(todo_group(&harness).foot, Some(cut_off_at(1_100)));
    load_more(&harness);
    harness.settle_until(|_| todo_group(&harness).foot == Some(cut_off_at(2_100)));
    assert_eq!(todo_rows(&harness), 2_100);
}

#[test]
fn a_load_more_stopped_by_a_change_keeps_its_pages_when_the_pause_ends_on_the_shown_filters() {
    let (fake, harness) = cut_off_large();
    let thirteenth = fake.hold_todo_page(LARGE, 13);
    load_more(&harness);
    harness.settle_until(|_| todo_rows(&harness) == 1_200 && to_do_searches(&fake).len() == 13);

    typed(&harness, "x");
    typed(&harness, "");
    wait(&harness, PAUSE);
    thirteenth.release();
    harness.settle();

    let searches = to_do_searches(&fake);
    assert_eq!(searches.len(), 13);
    assert_eq!(searches[12].ending, Ending::Cancelled);
    assert_eq!(todo_rows(&harness), 1_200);
    assert_eq!(todo_group(&harness).foot, Some(cut_off_at(1_200)));
}

#[test]
fn the_last_filters_failing_keeps_the_rows_and_returns_the_to_do_count() {
    let (fake, harness) = cut_off_large();
    let header = todo_group(&harness).head.count_text;
    fake.fail_where(
        Call::SearchToDo,
        &text_jql(&harness, "export"),
        jira_api::JiraError::status(500, Vec::new()),
    );

    typed(&harness, "export");
    wait(&harness, PAUSE);
    settled_undimmed(&harness);

    assert_eq!(todo_rows(&harness), 1_000);
    assert_eq!(todo_group(&harness).head.count_text, header);
    assert_ne!(view_count(&harness).as_deref(), Some(copy::FILTERING));
    assert_eq!(todo_group(&harness).foot, Some(cut_off_at(1_000)));
    assert_eq!(toolbar_view(&harness).filters.text, "export");
}

#[test]
fn a_whitespace_edit_enters_no_query() {
    let (fake, harness) = cut_off_large();
    typed(&harness, "export");
    wait(&harness, PAUSE);
    settled_undimmed(&harness);
    let (searches, paused) = (large_searches(&fake), pauses(&harness));

    typed(&harness, "export ");
    wait(&harness, PAUSE);

    assert_eq!(pauses(&harness), paused);
    assert_eq!(large_searches(&fake), searches);
    assert!(!todo_group(&harness).dimmed);
}

#[test]
fn a_pause_running_at_a_project_switch_sends_nothing_when_it_fires() {
    let (fake, harness) = cut_off_large();
    typed(&harness, "export");
    let sent = searches_for(&fake, &text_jql(&harness, "export"));

    select_project(&harness, "CASE");
    harness.settle();
    wait(&harness, PAUSE);

    assert_eq!(searches_for(&fake, &text_jql(&harness, "export")), sent);
    assert!(
        support::group_views(&harness)
            .iter()
            .all(|group| !group.dimmed)
    );
}

#[test]
fn a_view_switch_during_a_pause_sends_nothing_when_it_fires() {
    let (fake, harness) = cut_off_large();
    typed(&harness, "export");
    let searches = large_searches(&fake);

    harness.send(Intent::ShowView {
        view: ViewKind::Epics,
    });
    harness.settle();
    wait(&harness, PAUSE);

    assert_eq!(large_searches(&fake), searches);
}

#[test]
fn no_token_and_no_typed_text_reaches_the_log() {
    let log = captured_log();
    let (_fake, harness) = cut_off_large();

    typed(&harness, "export timeout");
    wait(&harness, PAUSE);
    settled_undimmed(&harness);

    let written = std::fs::read_to_string(log.path()).unwrap();
    assert!(!written.contains(TEST_TOKEN));
    assert!(!written.contains("export timeout"));
    assert!(!written.contains(scenario::LARGE_MATCH));
}

fn lookup(harness: &CoreHarness, key: &str) {
    let revision = support::main_view(harness).palette.unwrap().revision;
    harness.send(Intent::Palette(PaletteIntent::Search {
        text: key.to_owned(),
        revision,
    }));
    harness.settle();
}

fn four_slots_held(fake: &FakeJira, harness: &CoreHarness) -> Vec<Held> {
    harness.send(Intent::Palette(PaletteIntent::Open {
        context: PaletteContext::default(),
        mode: PaletteMode::Issues,
    }));
    harness.settle();
    let keys = ["LARGE-90001", "LARGE-90002", "LARGE-90003", "LARGE-90004"];
    let held: Vec<Held> = keys
        .iter()
        .map(|key| fake.hold_on(Call::ReadRow, key))
        .collect();
    for key in keys {
        lookup(harness, key);
    }
    harness.settle_until(|_| requests_to(fake, Call::ReadRow).len() == 4);
    held
}

fn queued_cut_off() -> (FakeJira, CoreHarness) {
    let (fake, harness) = large_queued(scenario::LARGE_OPEN);
    select_project(&harness, LARGE);
    harness.settle_until(|_| {
        todo_group(&harness).foot == Some(cut_off_at(1_000)) && large_counts(&fake).len() == 1
    });
    harness.settle();
    (fake, harness)
}

#[test]
fn a_search_queued_for_older_text_never_leaves_when_newer_text_replaces_it() {
    let (fake, harness) = queued_cut_off();
    let mut held = four_slots_held(&fake, &harness);
    let older = text_jql(&harness, "export");
    let newer = text_jql(&harness, "export timeout");

    typed(&harness, "export");
    wait(&harness, PAUSE);
    assert_eq!(searches_for(&fake, &older), 0);
    typed(&harness, "export timeout");
    wait(&harness, PAUSE);
    held.remove(0).release();
    harness.settle_until(|_| searches_for(&fake, &newer) == 1);
    for gate in held {
        gate.release();
    }
    settled_undimmed(&harness);

    assert_eq!(searches_for(&fake, &older), 0);
    assert_eq!(summaries(todo_group(&harness)), [scenario::LARGE_MATCH]);
}

#[test]
fn the_newest_search_leaves_before_any_count_and_its_count_follows_its_answer() {
    let (fake, harness) = queued_cut_off();
    let mut held = four_slots_held(&fake, &harness);
    let story = type_id(toolbar_view(&harness).filters, "Story").unwrap();
    let bug = type_id(toolbar_view(&harness).filters, "Bug").unwrap();
    let older = to_do_jql(&harness, Some(&story), "");
    let newer = to_do_jql(&harness, Some(&bug), "");
    let counts_before = large_counts(&fake).len();

    chosen(&harness, "Story");
    wait(&harness, PAUSE);
    chosen(&harness, "Bug");
    wait(&harness, PAUSE);
    held.remove(0).release();
    harness.settle_until(|_| large_counts(&fake).len() > counts_before);
    for gate in held {
        gate.release();
    }
    settled_undimmed(&harness);

    let log = fake.requests();
    let first_page = log
        .iter()
        .position(|request| request.detail == newer && request.token.is_none())
        .unwrap();
    let count = log
        .iter()
        .enumerate()
        .filter(|(_, request)| request.call == Call::CountIssues && request.target == LARGE)
        .nth(counts_before)
        .map(|(at, _)| at)
        .unwrap();
    assert!(first_page < count);
    assert!(log.iter().all(|request| request.detail != older));
    assert!(
        large_counts(&fake)[counts_before..]
            .iter()
            .all(|request| !request.detail.contains(&format!("issuetype in ({story})")))
    );
}

fn first_page_fails() -> ListFault {
    ListFault::PageFails {
        group: FakeGroup::ToDo,
        project: LARGE.to_owned(),
        page: 1,
    }
}

fn retry_to_do(harness: &CoreHarness) {
    harness.send(Intent::RetryList {
        list: ListId::Issues(j4m_core::snapshot::GroupKind::ToDo),
    });
    harness.settle();
}

#[test]
fn try_again_inside_a_pause_sends_nothing_and_only_the_new_filters_are_asked_after_it() {
    let shape = scenario::LargeShape {
        progress: 1_001,
        ..scenario::LargeShape::new(1_100, 1_100)
    };
    let (fake, harness) = shaped(LARGE, shape);
    fake.list_fault(first_page_fails());
    select_project(&harness, LARGE);
    harness.settle_until(|_| {
        matches!(todo_group(&harness).foot, Some(GroupFoot::Failed { .. }))
            && matches!(
                group_of(&harness, j4m_core::snapshot::GroupKind::InProgress).foot,
                Some(GroupFoot::More { .. })
            )
    });
    fake.clear_list_faults();
    let jql = text_jql(&harness, "export");
    let sent = first_pages(&fake).len();

    typed(&harness, "export");
    retry_to_do(&harness);
    assert_eq!(first_pages(&fake).len(), sent);
    wait(&harness, PAUSE);
    settled_undimmed(&harness);

    let asked = first_pages(&fake);
    assert_eq!(asked.len(), sent + 1);
    assert_eq!(asked[sent].detail, jql);
    assert!(summaries(todo_group(&harness)).contains(&scenario::LARGE_MATCH.to_owned()));
}

#[test]
fn a_refresh_the_change_stopped_runs_again_when_the_pause_ends_on_the_shown_filters() {
    let (fake, harness) = cut_off_large();
    select_project(&harness, "CASE");
    harness.settle();
    let held = fake.hold_todo_page(LARGE, 1);
    let sent = first_pages(&fake).len();
    select_project(&harness, LARGE);
    harness.settle_until(|_| first_pages(&fake).len() == sent + 1);

    typed(&harness, "x");
    typed(&harness, "");
    wait(&harness, PAUSE);
    harness.settle_until(|_| first_pages(&fake).len() == sent + 2);
    held.release();
    harness.settle();

    let asked = first_pages(&fake);
    assert_eq!(asked[sent].ending, Ending::Cancelled);
    assert_eq!(asked[sent + 1].detail, asked[sent].detail);
    assert_eq!(asked[sent + 1].ending, Ending::Answered);
    assert!(!todo_group(&harness).dimmed);
}
