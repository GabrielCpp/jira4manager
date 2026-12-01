#![allow(clippy::unwrap_used)]

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use gpui::TestAppContext;
use jira_api::fake::FakeJira;
use jira_api::fake::scenarios::filter_cap;
use support::board::{drawn_cards, listed_rows, signed_in_to_backlog, signed_in_to_board};
use support::board_filters::{bar_text_in_snapshot, count_text, open_pill, value_id};
use support::{REDRAW_BUDGET, Ui};

mod support;

static TURN: Mutex<()> = Mutex::new(());

fn keys_ending_99(fake: &FakeJira, stem: &str) -> Vec<String> {
    let wanted: Vec<String> = std::iter::once(99)
        .chain(990..=999)
        .map(|n| format!("{stem} {n}"))
        .collect();
    fake.with_world(|world| {
        world
            .issues
            .iter()
            .filter(|issue| wanted.contains(&issue.summary))
            .map(|issue| issue.key.clone())
            .collect()
    })
}

fn type_and_time(ui: &mut Ui<'_>, text: &str) -> Vec<Duration> {
    ui.focus_filter();
    let mut typed = String::new();
    let redraws = text
        .chars()
        .map(|character| {
            typed.push(character);
            ui.timed_keystroke(character, &typed, bar_text_in_snapshot)
        })
        .collect();
    assert_eq!(ui.filter_value(), text);
    ui.settle();
    redraws
}

fn tick_and_time(ui: &mut Ui<'_>, slug: &str, text: &str, counts: [&str; 2]) -> Vec<Duration> {
    open_pill(ui, slug);
    let value = value_id(ui, slug, text);
    let redraws = [true, false]
        .into_iter()
        .zip(counts)
        .map(|(ticked, count)| {
            let taken = ui.timed_click(&value);
            assert_eq!(ui.node(&value).selected, ticked);
            assert_eq!(count_text(ui), count);
            taken
        })
        .collect();
    ui.press("escape");
    redraws
}

fn assert_within_budget(view: &str, typing: &[Duration], ticking: &[Duration]) {
    let slowest = typing.iter().chain(ticking).max().unwrap();
    assert!(
        *slowest < REDRAW_BUDGET,
        "{view}: typing {typing:?}, ticking {ticking:?}"
    );
}

fn assert_a_thousand_redraw_within_the_budget(
    ui: &mut Ui<'_>,
    view: &str,
    text: &str,
    matched: &[String],
    drawn: fn(&mut Ui<'_>) -> Vec<String>,
    [typed_count, ticked_count, full_count]: [&str; 3],
    (slug, value): (&str, &str),
) {
    assert_eq!(count_text(ui), full_count);

    let typing = type_and_time(ui, text);

    assert_eq!(drawn(ui), matched);
    assert_eq!(count_text(ui), typed_count);
    ui.click("board-clear-filters");

    let ticking = tick_and_time(ui, slug, value, [ticked_count, full_count]);

    assert_within_budget(view, &typing, &ticking);
}

fn drawn_rows(ui: &mut Ui<'_>) -> Vec<String> {
    listed_rows(&ui.nodes())
}

#[gpui::test]
fn typing_and_ticking_on_a_thousand_cards_redraw_within_the_budget(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let fake = FakeJira::mockup_world();
    filter_cap(&fake);
    let matched = keys_ending_99(&fake, "Sprint task");
    let mut ui = signed_in_to_board(cx, &fake, "CASE");

    assert_a_thousand_redraw_within_the_budget(
        &mut ui,
        "board",
        "task 99",
        &matched,
        drawn_cards,
        [
            "11 of 1,000+ issues",
            "1,000 of 1,000+ issues",
            "1,000+ issues",
        ],
        ("priority", "Medium"),
    );
}

#[gpui::test]
fn typing_and_ticking_on_a_thousand_scrum_rows_redraw_within_the_budget(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let fake = FakeJira::mockup_world();
    filter_cap(&fake);
    let matched = keys_ending_99(&fake, "Sprint task");
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    assert_eq!(ui.label("backlog-sprint-14-count"), "1,000+ issues");

    assert_a_thousand_redraw_within_the_budget(
        &mut ui,
        "scrum backlog",
        "task 99",
        &matched,
        drawn_rows,
        [
            "11 of 1,007+ issues",
            "1,002 of 1,007+ issues",
            "1,007+ issues",
        ],
        ("priority", "Medium"),
    );
}

#[gpui::test]
fn typing_and_ticking_on_a_thousand_kanban_rows_redraw_within_the_budget(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let fake = FakeJira::mockup_world();
    filter_cap(&fake);
    let matched = keys_ending_99(&fake, "Waiting issue");
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE1");

    assert_a_thousand_redraw_within_the_budget(
        &mut ui,
        "kanban backlog",
        "issue 99",
        &matched,
        drawn_rows,
        [
            "11 of 1,000+ issues",
            "1,000 of 1,000+ issues",
            "1,000+ issues",
        ],
        ("status", "Backlog"),
    );
}
