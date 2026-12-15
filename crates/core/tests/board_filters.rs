#![allow(clippy::unwrap_used)]

mod support;

use j4m_core::Intent;
use j4m_core::snapshot::{BoardBarView, BoardContent, BoardTab, PickerTick};
use j4m_core::test_support::{
    CoreHarness, backlog_loaded, backlog_open, backlog_view, board_content, board_open, board_view,
    show_backlog, show_tab,
};
use jira_api::scenario::{
    BacklogShape, backlog_shape, close_first_sprint, filter_world, set_boards,
};
use support::{filter_by_text, refresh_done, tick_bar_type};

fn board_bar(harness: &CoreHarness) -> BoardBarView {
    board_view(harness).bar.unwrap()
}

fn backlog_bar(harness: &CoreHarness) -> BoardBarView {
    backlog_view(harness).bar.unwrap()
}

fn ticked(bar: &BoardBarView) -> Vec<String> {
    bar.filters
        .types
        .options
        .iter()
        .filter(|option: &&PickerTick| option.ticked)
        .map(|option| option.name.clone())
        .collect()
}

#[test]
fn a_project_with_no_board_draws_no_bar() {
    let (fake, _) = filter_world();
    set_boards(&fake, "CASE", Vec::new());

    let harness = board_open(&fake, "CASE");

    assert_eq!(board_content(&harness), BoardContent::NoBoard);
    assert_eq!(board_view(&harness).bar, None);
}

#[test]
fn one_set_serves_both_tabs_and_a_board_without_a_sprint_keeps_it_for_the_backlog() {
    let (fake, mix) = filter_world();
    backlog_shape(&fake, &mix.backlog, BacklogShape::NoActive);
    let harness = backlog_open(&fake, "CASE");
    tick_bar_type(&harness, &backlog_bar(&harness).filters, "Story");
    filter_by_text(&harness, "login");
    let kept = backlog_bar(&harness);

    harness.send(show_tab(BoardTab::Board));
    harness.settle();

    assert_eq!(board_content(&harness), BoardContent::NoSprint);
    assert_eq!(board_view(&harness).bar, None);

    show_backlog(&harness);
    backlog_loaded(&harness);

    let back = backlog_bar(&harness);
    assert_eq!(ticked(&back), ["Story"]);
    assert_eq!(back.filters.text.text, "login");
    assert_eq!(back.jql, kept.jql);
}

#[test]
fn the_tooltip_echoes_the_scope_and_the_filters_in_jira_query_language() {
    let (fake, _) = filter_world();
    let harness = board_open(&fake, "CASE");
    let bare = board_bar(&harness).jql.unwrap();

    tick_bar_type(&harness, &board_bar(&harness).filters, "Story");
    filter_by_text(&harness, "login");

    let echoed = board_bar(&harness).jql.unwrap();
    assert!(bare.starts_with("project = CASE"), "{bare}");
    assert!(echoed.contains("issuetype = \"Story\""), "{echoed}");
    assert!(echoed.contains("text ~ \"login*\""), "{echoed}");
}

#[test]
fn a_sprint_that_closes_removes_the_board_bar_and_keeps_the_set() {
    let (fake, _) = filter_world();
    let harness = board_open(&fake, "CASE");
    tick_bar_type(&harness, &board_bar(&harness).filters, "Story");
    close_first_sprint(&fake);

    refresh_done(&harness);

    assert_eq!(board_view(&harness).bar, None);
    show_backlog(&harness);
    backlog_loaded(&harness);
    assert_eq!(ticked(&backlog_bar(&harness)), ["Story"]);
}

#[test]
fn switching_the_project_clears_the_set_on_both_tabs() {
    let (fake, _) = filter_world();
    let harness = board_open(&fake, "CASE");
    filter_by_text(&harness, "login");

    support::select_project(&harness, "CASE1");
    harness.settle();
    harness.send(Intent::ClearFilters);

    assert_eq!(board_bar(&harness).filters.text.text, "");
    assert!(!board_bar(&harness).dimmed);
    show_backlog(&harness);
    backlog_loaded(&harness);
    assert_eq!(backlog_bar(&harness).filters.text.text, "");
}
