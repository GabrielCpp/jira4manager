#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::TestAppContext;
use j4m_core::test_support::budget_guard;
use jira_api::local_jira::FakeJira;
use jira_api::scenario::filter_cap;
use support::board::{signed_in_to_backlog, signed_in_to_board};
use support::board_filters::{bar_text_in_snapshot, open_pill, value_id};
use support::{REDRAW_BUDGET, Ui};

mod support;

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

fn tick_and_time(ui: &mut Ui<'_>, slug: &str, text: &str) -> Duration {
    open_pill(ui, slug);
    let value = value_id(ui, slug, text);
    let taken = ui.timed_click(&value);
    assert!(ui.node(&value).selected);
    ui.press("escape");
    taken
}

fn assert_within_budget(view: &str, typing: &[Duration], ticking: Duration) {
    let slowest = typing.iter().chain([&ticking]).max().unwrap();
    assert!(
        *slowest < REDRAW_BUDGET,
        "{view}: typing {typing:?}, ticking {ticking:?}"
    );
}

fn full_site() -> FakeJira {
    let fake = FakeJira::mockup_world();
    filter_cap(&fake);
    fake
}

#[gpui::test]
fn typing_and_ticking_over_a_thousand_cards_redraw_within_the_budget(cx: &mut TestAppContext) {
    let _budget = budget_guard();
    let fake = full_site();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");

    let typing = type_and_time(&mut ui, "task 99");
    let ticking = tick_and_time(&mut ui, "priority", "Medium");

    assert_within_budget("board", &typing, ticking);
}

#[gpui::test]
fn typing_and_ticking_over_a_thousand_scrum_rows_redraw_within_the_budget(cx: &mut TestAppContext) {
    let _budget = budget_guard();
    let fake = full_site();
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");

    let typing = type_and_time(&mut ui, "task 99");
    let ticking = tick_and_time(&mut ui, "priority", "Medium");

    assert_within_budget("scrum backlog", &typing, ticking);
}

#[gpui::test]
fn typing_and_ticking_over_a_thousand_kanban_rows_redraw_within_the_budget(
    cx: &mut TestAppContext,
) {
    let _budget = budget_guard();
    let fake = full_site();
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE1");

    let typing = type_and_time(&mut ui, "issue 99");
    let ticking = tick_and_time(&mut ui, "status", "Backlog");

    assert_within_budget("kanban backlog", &typing, ticking);
}
