#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::copy;
use j4m_core::snapshot::{BoardBarView, SectionView};
use j4m_core::test_support::{
    CoreHarness, backlog_loaded, backlog_open, backlog_sections, backlog_view, board_open,
    board_view, card_keys, empty_line, kanban_backlog, kanban_keys, no_match_line, show_backlog,
    show_tab,
};
use j4m_core::{Intent, snapshot::BoardTab};
use jira_api::local_jira::{Call, FakeJira, FakeSection};
use jira_api::scenario::apply;
use support::board::{board_more, end_of, load_more};
use support::{after_pause, filter_by_text, requests_to, type_text};

const SPRINT_14: &str = "large-section=CASE:Sprint 14:2300";

fn world(settings: &[&str]) -> FakeJira {
    let fake = FakeJira::mockup_world();
    for setting in settings {
        apply(&fake, setting).unwrap();
    }
    fake
}

fn board(settings: &[&str]) -> (FakeJira, CoreHarness) {
    let fake = world(settings);
    let harness = board_open(&fake, "CASE");
    fake.clear_requests();
    (fake, harness)
}

fn backlog(settings: &[&str]) -> (FakeJira, CoreHarness) {
    let fake = world(settings);
    let harness = backlog_open(&fake, "CASE");
    fake.clear_requests();
    (fake, harness)
}

fn bar(harness: &CoreHarness) -> BoardBarView {
    board_view(harness).bar.unwrap()
}

fn count(harness: &CoreHarness) -> String {
    bar(harness).count.unwrap()
}

fn sprint_searches(fake: &FakeJira) -> usize {
    requests_to(fake, Call::SprintIssues).len()
}

fn clause_free(fake: &FakeJira) -> usize {
    requests_to(fake, Call::SprintIssues)
        .iter()
        .filter(|request| !request.detail.contains("text ~"))
        .count()
}

fn section_counts(harness: &CoreHarness) -> Vec<(String, String)> {
    backlog_sections(harness)
        .into_iter()
        .map(|section: SectionView| (section.name, section.count_text))
        .collect()
}

fn settled_after_wait(harness: &CoreHarness) {
    after_pause(harness);
    harness.settle();
}

#[test]
fn a_text_finds_the_cards_past_the_first_thousand() {
    let (fake, harness) = board(&[
        SPRINT_14,
        "section-matches=CASE:Sprint 14:audit:40",
        "section-matches=CASE:Sprint 14:refund:1200",
    ]);

    filter_by_text(&harness, "audit");

    assert_eq!(card_keys(&harness).len(), 40);
    assert_eq!(count(&harness), "40 issues");
    assert_eq!(end_of(&harness), None);
    assert_eq!(sprint_searches(&fake), 1);

    filter_by_text(&harness, "refund");

    assert_eq!(card_keys(&harness).len(), 1_000);
    assert_eq!(count(&harness), "1,000+ issues");
    assert_eq!(end_of(&harness), Some(board_more(1_000)));

    load_more(&harness);
    harness.settle();

    assert_eq!(count(&harness), "1,200 issues");
    assert_eq!(end_of(&harness), None);
}

#[test]
fn exactly_a_thousand_matches_end_where_a_thousand_and_one_asks_for_more() {
    let (_, harness) = board(&[
        SPRINT_14,
        "section-matches=CASE:Sprint 14:audit:1000",
        "section-matches=CASE:Sprint 14:refund:1001",
    ]);

    filter_by_text(&harness, "audit");

    assert_eq!(count(&harness), "1,000 issues");
    assert_eq!(end_of(&harness), None);

    filter_by_text(&harness, "refund");

    assert_eq!(count(&harness), "1,000+ issues");
    assert_eq!(end_of(&harness), Some(board_more(1_000)));

    load_more(&harness);
    harness.settle();

    assert_eq!(count(&harness), "1,001 issues");
    assert_eq!(end_of(&harness), None);
}

#[test]
fn a_filter_with_no_match_keeps_the_columns_and_clearing_it_asks_with_no_clause() {
    let (fake, harness) = board(&[SPRINT_14]);

    filter_by_text(&harness, "nothing like it");

    assert_eq!(card_keys(&harness), Vec::<String>::new());
    assert_eq!(count(&harness), "0 issues");
    assert_eq!(no_match_line(&harness).as_deref(), Some(copy::NO_MATCH));
    assert_eq!(empty_line(&harness), None);
    fake.clear_requests();

    harness.send(Intent::ClearFilters);
    harness.settle();

    assert_eq!(bar(&harness).filters.text.text, "");
    assert_eq!(clause_free(&fake), sprint_searches(&fake));
    assert!(sprint_searches(&fake) > 0);
    assert_eq!(card_keys(&harness).len(), 1_000);
    assert_eq!(no_match_line(&harness), None);
}

#[test]
fn a_type_and_a_text_write_their_clauses_on_the_boards_search() {
    let (fake, harness) = board(&[SPRINT_14, "section-matches=CASE:Sprint 14:audit:40"]);

    support::tick_bar_type(&harness, &bar(&harness).filters, "Bug");

    let search = requests_to(&fake, Call::SprintIssues).pop().unwrap();
    assert!(search.detail.contains("issuetype"), "{}", search.detail);

    filter_by_text(&harness, "audit");

    let search = requests_to(&fake, Call::SprintIssues).pop().unwrap();
    assert!(search.detail.contains("audit"), "{}", search.detail);
    assert!(search.detail.contains("issuetype"), "{}", search.detail);
}

#[test]
fn a_text_with_nothing_to_search_asks_nothing() {
    let (fake, harness) = board(&[SPRINT_14]);
    let before = card_keys(&harness);

    filter_by_text(&harness, "\"");
    filter_by_text(&harness, "   ");

    assert_eq!(clause_free(&fake), sprint_searches(&fake));
    assert_eq!(card_keys(&harness), before);
    assert_eq!(no_match_line(&harness), None);
}

#[test]
fn every_section_lists_its_own_matches_and_a_section_without_one_keeps_its_head() {
    let (fake, harness) = backlog(&[
        SPRINT_14,
        "large-section=CASE:Backlog:400",
        "section-matches=CASE:Sprint 14:audit:40",
        "section-matches=CASE:Backlog:audit:30",
    ]);

    filter_by_text(&harness, "audit");

    assert_eq!(
        section_counts(&harness),
        [
            ("Sprint 14".to_owned(), "40 issues".to_owned()),
            ("Sprint 15".to_owned(), "0 issues".to_owned()),
            ("Sprint 16".to_owned(), "0 issues".to_owned()),
            ("Backlog".to_owned(), "30 issues".to_owned()),
        ]
    );
    let sprint = backlog_sections(&harness)
        .into_iter()
        .find(|section| section.name == "Sprint 15")
        .unwrap();
    assert_eq!(sprint.no_match.as_deref(), Some(copy::SECTION_NO_MATCH));
    assert_eq!(sprint_searches(&fake), 3);
    assert_eq!(requests_to(&fake, Call::BoardBacklog).len(), 1);
    assert_eq!(
        backlog_view(&harness).bar.unwrap().count.as_deref(),
        Some("70 issues")
    );
}

#[test]
fn the_kanban_backlog_filters_as_one_list() {
    let fake = world(&[
        "large-section=CASE1:Backlog:100",
        "section-matches=CASE1:Backlog:audit:25",
    ]);
    let harness = backlog_open(&fake, "CASE1");

    filter_by_text(&harness, "audit");

    assert_eq!(kanban_keys(&harness).len(), 25);
    assert_eq!(
        backlog_view(&harness).bar.unwrap().count.as_deref(),
        Some("25 issues")
    );

    filter_by_text(&harness, "nothing like it");

    let drawn = kanban_backlog(&harness);
    assert_eq!(drawn.rows, []);
    assert_eq!(drawn.empty, None);
    assert_eq!(drawn.no_match.as_deref(), Some(copy::NO_MATCH));
}

#[test]
fn keys_within_the_pause_send_one_search_and_the_lists_stay_dimmed_until_it_answers() {
    let (fake, harness) = board(&[SPRINT_14, "section-matches=CASE:Sprint 14:audit:40"]);
    let before = (card_keys(&harness), count(&harness));
    let held = fake.hold_section_search(FakeSection::Sprint(14), 1, "audit");

    for typed in ["a", "au", "aud", "audi", "audit"] {
        type_text(&harness, typed);
        harness.advance(Duration::from_millis(50));
    }
    harness.settle();

    assert_eq!(sprint_searches(&fake), 0);
    assert!(!bar(&harness).dimmed);

    after_pause(&harness);
    harness.settle();

    assert_eq!(sprint_searches(&fake), 1);
    assert!(bar(&harness).dimmed);
    assert_eq!(count(&harness), copy::FILTERING);
    assert_eq!(
        (card_keys(&harness), end_of(&harness)),
        (before.0, Some(board_more(1_000)))
    );

    held.release();
    harness.settle();

    assert!(!bar(&harness).dimmed);
    assert_eq!(count(&harness), "40 issues");
    assert_eq!(card_keys(&harness).len(), 40);
}

#[test]
fn an_old_answer_is_never_drawn_and_a_press_sends_nothing_while_jira_answers() {
    let (fake, harness) = board(&[
        SPRINT_14,
        "section-matches=CASE:Sprint 14:audit:40",
        "section-matches=CASE:Sprint 14:refund:1200",
    ]);
    let old = fake.hold_section_search(FakeSection::Sprint(14), 1, "audit");

    type_text(&harness, "audit");
    settled_after_wait(&harness);
    let sent = sprint_searches(&fake);
    load_more(&harness);
    harness.settle();

    assert_eq!(sprint_searches(&fake), sent);

    filter_by_text(&harness, "refund");
    old.release();
    harness.settle();

    assert_eq!(card_keys(&harness).len(), 1_000);
    assert_eq!(count(&harness), "1,000+ issues");
    assert_eq!(bar(&harness).filters.text.text, "refund");
}

#[test]
fn the_sections_change_together_when_the_last_one_answers() {
    let (fake, harness) = backlog(&[
        SPRINT_14,
        "large-section=CASE:Backlog:400",
        "section-matches=CASE:Sprint 14:audit:40",
        "section-matches=CASE:Backlog:audit:30",
    ]);
    let before = section_counts(&harness);
    let held = fake.hold_section_search(FakeSection::Backlog(1), 1, "audit");

    type_text(&harness, "audit");
    settled_after_wait(&harness);

    assert_eq!(section_counts(&harness), before);
    assert!(backlog_view(&harness).bar.unwrap().dimmed);

    held.release();
    harness.settle();

    assert_ne!(section_counts(&harness), before);
    assert!(!backlog_view(&harness).bar.unwrap().dimmed);
}

#[test]
fn a_refused_filter_changes_nothing_but_the_line_and_a_later_answer_clears_it() {
    let (_, harness) = board(&[
        SPRINT_14,
        "section-matches=CASE:Sprint 14:refund:1200",
        "section-matches=CASE:Sprint 14:audit:40",
        "section-filter-refused=CASE:Sprint 14:broken:The text is not valid.",
    ]);
    filter_by_text(&harness, "refund");
    let before = (card_keys(&harness), count(&harness), end_of(&harness));

    filter_by_text(&harness, "broken");

    assert_eq!(
        (card_keys(&harness), count(&harness), end_of(&harness)),
        before
    );
    let shown = bar(&harness);
    assert!(!shown.dimmed);
    let line = shown.refused.unwrap();
    assert!(
        line.message.contains("The text is not valid."),
        "{}",
        line.message
    );

    filter_by_text(&harness, "audit");

    assert_eq!(bar(&harness).refused, None);
    assert_eq!(count(&harness), "40 issues");
}

#[test]
fn one_refused_section_changes_no_section_and_raises_one_line() {
    let (_, harness) = backlog(&[
        SPRINT_14,
        "section-matches=CASE:Sprint 14:audit:40",
        "section-filter-refused=CASE:Sprint 15:blocked:Jira cannot search that.",
    ]);
    let before = section_counts(&harness);

    filter_by_text(&harness, "blocked");

    assert_eq!(section_counts(&harness), before);
    let shown = backlog_view(&harness).bar.unwrap();
    assert!(shown.refused.is_some());
    assert!(!shown.dimmed);

    filter_by_text(&harness, "audit");

    assert_eq!(backlog_view(&harness).bar.unwrap().refused, None);
    assert_eq!(section_counts(&harness)[0].1, "40 issues");
}

#[test]
fn a_throttled_filter_raises_the_429_line_after_its_silent_retries_and_try_again_asks_once() {
    let (fake, harness) = board(&[SPRINT_14, "section-filter-limited=CASE:Sprint 14:slow"]);
    let before = (card_keys(&harness), count(&harness));

    type_text(&harness, "slow");
    settled_after_wait(&harness);
    for _ in 0..12 {
        if bar(&harness).refused.is_some() {
            break;
        }
        harness.advance(Duration::from_secs(10));
        harness.settle();
    }

    let line = bar(&harness).refused.unwrap();
    assert!(line.message.contains("429"), "{}", line.message);
    assert_eq!((card_keys(&harness), count(&harness)), before);
    let sent = sprint_searches(&fake);

    harness.send(Intent::TryFilterAgain);
    harness.settle();

    assert!(sprint_searches(&fake) > sent);
}

#[test]
fn try_again_sends_the_text_as_it_stands_now() {
    let (fake, harness) = board(&[
        SPRINT_14,
        "section-matches=CASE:Sprint 14:audit:40",
        "section-filter-refused=CASE:Sprint 14:broken:The text is not valid.",
    ]);
    filter_by_text(&harness, "broken");
    assert!(bar(&harness).refused.is_some());
    fake.clear_requests();

    type_text(&harness, "audit");
    harness.send(Intent::TryFilterAgain);
    harness.settle();
    settled_after_wait(&harness);

    assert_eq!(sprint_searches(&fake), 1);
    assert_eq!(count(&harness), "40 issues");
    assert_eq!(bar(&harness).refused, None);
}

#[test]
fn the_other_tab_reads_with_the_text_and_another_board_clears_it() {
    let (fake, harness) = board(&[
        SPRINT_14,
        "section-matches=CASE:Sprint 14:audit:40",
        "section-matches=CASE:Backlog:audit:3",
    ]);
    filter_by_text(&harness, "audit");
    fake.clear_requests();

    show_backlog(&harness);
    backlog_loaded(&harness);
    harness.settle();

    let shown = backlog_view(&harness).bar.unwrap();
    assert_eq!(shown.filters.text.text, "audit");
    assert_eq!(section_counts(&harness)[0].1, "40 issues");

    harness.send(show_tab(BoardTab::Board));
    harness.settle();
    support::select_project(&harness, "CASE1");
    harness.settle();

    assert_eq!(bar(&harness).filters.text.text, "");
    assert!(!bar(&harness).dimmed);
}
