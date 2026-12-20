#![allow(clippy::unwrap_used)]

mod support;

use gpui::{Role, TestAppContext};
use j4m_core::PAUSE;
use j4m_core::copy;
use jira_api::local_jira::FakeSection;
use support::Ui;
use support::board::{await_that, signed_in_to_backlog, signed_in_to_board, site};
use support::board_filters::{SLUGS, bar_stops, count_text, pill_id};

const SCRUM: &str = "large-section=CASE:Sprint 14:2300";
const AUDIT: &str = "section-matches=CASE:Sprint 14:audit:40";

fn await_count(ui: &mut Ui<'_>, text: &str) {
    await_that(ui, text, |ui| {
        ui.find("board-count")
            .is_some_and(|node| node.label == text)
            || ui
                .find("backlog-count")
                .is_some_and(|node| node.label == text)
    });
}

fn type_and_wait(ui: &mut Ui<'_>, text: &str) {
    ui.focus_node("issues-filter-text");
    ui.type_text(text);
    ui.advance(PAUSE);
}

#[gpui::test]
fn the_board_and_the_backlog_draw_the_issues_bar_with_its_ids_and_no_show_done(
    cx: &mut TestAppContext,
) {
    let fake = site(&[]);
    let mut ui = signed_in_to_board(cx, &fake, "CASE");

    assert_eq!(
        ui.label("issues-filter-text"),
        "Search issues",
        "the box is named for the Issues view"
    );
    assert_eq!(ui.node("issues-type").role, Role::Button);
    for slug in SLUGS {
        assert!(ui.has(&pill_id(slug)), "{slug}");
    }
    assert!(!ui.has("issues-show-done"));
    assert!(!ui.has("board-clear-filters"));
    let board_stops = bar_stops();
    for id in &board_stops {
        assert!(ui.has(id), "{id}");
    }

    ui.click("board-tab-backlog");
    support::board::await_that(&mut ui, "the backlog", |ui| ui.has("backlog-sections"));

    assert_eq!(ui.label("issues-filter-text"), "Search issues");
    for id in &board_stops {
        assert!(ui.has(id), "{id}");
    }
}

#[gpui::test]
fn a_text_filters_the_board_through_jira_and_dims_the_columns_while_it_answers(
    cx: &mut TestAppContext,
) {
    let fake = site(&[SCRUM, AUDIT]);
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    await_that(&mut ui, "the first thousand", |ui| ui.has("board-end"));
    let held = fake.hold_section_search(FakeSection::Sprint(14), 1, "audit");

    type_and_wait(&mut ui, "audit");
    ui.settle();

    assert!(ui.node("board-columns").pending);
    assert_eq!(count_text(&mut ui), copy::FILTERING);

    held.release();
    await_count(&mut ui, "40 issues");

    assert!(!ui.node("board-columns").pending);
    assert!(!ui.has("board-end"));
}

#[gpui::test]
fn a_stale_answer_never_replaces_the_cards_of_the_text_that_came_after_it(cx: &mut TestAppContext) {
    let fake = site(&[SCRUM, AUDIT, "section-matches=CASE:Sprint 14:refund:300"]);
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    let old = fake.hold_section_search(FakeSection::Sprint(14), 1, "audit");

    type_and_wait(&mut ui, "audit");
    ui.settle();
    ui.focus_node("issues-filter-text");
    ui.press("ctrl-a cmd-a backspace");
    ui.type_text("refund");
    ui.advance(PAUSE);
    await_count(&mut ui, "300 issues");
    old.release();
    ui.settle();

    assert_eq!(count_text(&mut ui), "300 issues");
    assert_eq!(ui.filter_value(), "refund");
}

#[gpui::test]
fn a_board_with_no_match_says_so_and_clear_filters_empties_the_box_and_focuses_it(
    cx: &mut TestAppContext,
) {
    let fake = site(&[SCRUM]);
    let mut ui = signed_in_to_board(cx, &fake, "CASE");

    type_and_wait(&mut ui, "nothing like it");
    await_that(&mut ui, "the no match line", |ui| ui.has("board-empty"));

    assert_eq!(ui.label("board-empty"), copy::NO_MATCH);
    assert_eq!(ui.node("board-clear-filters").role, Role::Button);
    assert_eq!(count_text(&mut ui), "0 issues");

    ui.focus_node("board-clear-filters");
    ui.activate("enter");
    await_that(&mut ui, "the cards", |ui| !ui.has("board-empty"));

    assert_eq!(ui.filter_value(), "");
    assert_eq!(ui.focused_id().as_deref(), Some("issues-filter-text"));
}

#[gpui::test]
fn a_backlog_section_with_no_match_keeps_its_head_and_draws_no_button(cx: &mut TestAppContext) {
    let fake = site(&[SCRUM, AUDIT]);
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");

    type_and_wait(&mut ui, "audit");
    await_that(&mut ui, "sprint 15 empty", |ui| {
        ui.find("backlog-sprint-15-empty")
            .is_some_and(|node| node.label == copy::SECTION_NO_MATCH)
    });

    assert!(ui.has("backlog-sprint-15"));
    assert!(!ui.has("backlog-clear-filters"));
}

#[gpui::test]
fn the_kanban_backlog_with_no_match_draws_its_line_and_clear_filters(cx: &mut TestAppContext) {
    let fake = site(&["large-section=CASE1:Backlog:100"]);
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE1");

    type_and_wait(&mut ui, "nothing like it");
    await_that(&mut ui, "the kanban line", |ui| {
        ui.has("backlog-list-empty")
    });

    assert_eq!(ui.label("backlog-list-empty"), copy::NO_MATCH);
    assert_eq!(ui.node("backlog-clear-filters").role, Role::Button);
}

#[gpui::test]
fn a_refused_text_raises_jiras_line_with_try_again_under_the_bar(cx: &mut TestAppContext) {
    let fake = site(&[
        SCRUM,
        "section-filter-refused=CASE:Sprint 14:broken:The text is not valid.",
    ]);
    let mut ui = signed_in_to_board(cx, &fake, "CASE");

    type_and_wait(&mut ui, "broken");
    await_that(&mut ui, "the refused line", |ui| ui.has("issues-refused"));

    assert_eq!(ui.node("issues-refused").role, Role::Status);
    assert!(
        ui.label("issues-refused")
            .contains("The text is not valid.")
    );
    assert_eq!(ui.node("issues-refused-retry").role, Role::Button);
    assert!(!ui.node("board-columns").pending);
}

#[gpui::test]
fn slash_focuses_the_box_and_escape_leaves_it_with_its_text(cx: &mut TestAppContext) {
    let fake = site(&[]);
    let mut ui = signed_in_to_board(cx, &fake, "CASE");

    ui.press("/");
    assert_eq!(ui.focused_id().as_deref(), Some("issues-filter-text"));
    ui.type_text("login");
    ui.press("escape");

    assert_ne!(ui.focused_id().as_deref(), Some("issues-filter-text"));
    assert_eq!(ui.filter_value(), "login");
}
