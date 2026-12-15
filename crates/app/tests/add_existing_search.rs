#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use j4m_core::{PAUSE, copy};
use jira_api::local_jira::FakeGroup;
use jira_api::scenario;
use support::epics::{await_gone, focus_is, open_epic};
use support::picker::{
    ADD, CASE, COUNT, END, LOADING, OPTIONS, PICKER, SEARCH, count, large, listed, open_read,
};
use support::{Ui, none, some};

mod support;

const EMPTY: &str = "epic-add-existing-empty";
const CLEAR: &str = "epic-add-existing-clear";
const REFUSED: &str = "epic-add-existing-refused";
const RETRY: &str = "epic-add-existing-refused-retry";

fn open_with<'c>(
    cx: &'c mut TestAppContext,
    settings: &[&str],
) -> (jira_api::local_jira::FakeJira, Ui<'c>) {
    let (fake, epic) = large(2812);
    for setting in settings {
        scenario::apply(&fake, setting).unwrap();
    }
    let ui = open_epic(cx, &fake, &epic);
    (fake, ui)
}

fn type_and_wait(ui: &mut Ui<'_>, text: &str) {
    ui.type_text(text);
    ui.advance(PAUSE);
    ui.settle();
}

#[gpui::test]
fn the_picker_opens_on_a_box_named_search_issues_with_no_type_or_value_picker(
    cx: &mut TestAppContext,
) {
    let (_, mut ui) = open_with(cx, &[]);

    open_read(&mut ui);

    focus_is(&mut ui, SEARCH);
    assert_eq!(ui.node(SEARCH).role, Role::TextInput);
    assert_eq!(ui.label(SEARCH), copy::SEARCH_ISSUES);
    assert!(
        ui.nodes()
            .iter()
            .all(|node| !node.id.starts_with("issues-type") && !node.id.starts_with("issues-epic"))
    );
    ui.press("down");
    let second = support::picker::highlighted(&mut ui);
    assert!(second.is_some());
    ui.press("escape");
    assert!(support::picker::is_closed(&mut ui));
    focus_is(&mut ui, ADD);
}

#[gpui::test]
fn a_text_lists_what_jira_finds_and_enter_in_the_box_picks_the_highlight(cx: &mut TestAppContext) {
    let (_, mut ui) = open_with(cx, &["section-matches=CASE:Candidates:audit:30"]);
    open_read(&mut ui);

    type_and_wait(&mut ui, "audit");

    assert_eq!(count(&mut ui), "30 issues");
    assert_eq!(listed(&mut ui).len(), 7);
    none(ui.find(END));
    let first = listed(&mut ui)[0].clone();
    ui.press("enter");
    ui.settle();
    assert!(!listed(&mut ui).contains(&first));
    assert_eq!(count(&mut ui), "29 issues");
}

#[gpui::test]
fn no_match_reads_so_and_clear_filters_empties_the_box_and_keeps_the_picker(
    cx: &mut TestAppContext,
) {
    let (_, mut ui) = open_with(cx, &[]);
    open_read(&mut ui);

    type_and_wait(&mut ui, "nothing like it");

    assert_eq!(ui.label(EMPTY), copy::NO_MATCH);
    assert_eq!(ui.node(CLEAR).role, Role::Button);
    assert_eq!(count(&mut ui), "0 issues");

    ui.click(CLEAR);
    ui.settle();
    await_gone(&mut ui, EMPTY);

    some(ui.find(PICKER));
    focus_is(&mut ui, SEARCH);
    assert_eq!(ui.candidate_search_value(), "");
    assert_eq!(listed(&mut ui).len(), 7);
}

#[gpui::test]
fn the_list_dims_and_reads_busy_while_jira_answers_and_a_click_still_picks(
    cx: &mut TestAppContext,
) {
    let (fake, mut ui) = open_with(cx, &["section-matches=CASE:Candidates:audit:30"]);
    open_read(&mut ui);
    let held = fake.hold_group_page(FakeGroup::Candidates, CASE, 1);

    type_and_wait(&mut ui, "audit");

    assert_eq!(ui.label(COUNT), copy::FILTERING);
    assert!(ui.node(OPTIONS).pending);
    let before = listed(&mut ui);
    ui.press("enter");
    ui.settle();
    assert_eq!(listed(&mut ui), before);

    held.release();
    ui.settle();
    await_gone(&mut ui, LOADING);

    assert!(!ui.node(OPTIONS).pending);
    assert_eq!(count(&mut ui), "30 issues");
}

#[gpui::test]
fn a_refused_text_raises_the_line_under_the_box_and_try_again_keeps_the_picker_open(
    cx: &mut TestAppContext,
) {
    let (_, mut ui) = open_with(
        cx,
        &["section-filter-refused=CASE:Candidates:broken:The text is not valid."],
    );
    open_read(&mut ui);

    type_and_wait(&mut ui, "broken");

    assert_eq!(ui.node(REFUSED).role, Role::Status);
    assert!(ui.label(REFUSED).contains("The text is not valid."));
    let line = ui.bounds(REFUSED);
    assert!(line.top() >= ui.bounds(SEARCH).bottom());
    assert!(line.bottom() <= ui.bounds(OPTIONS).top());
    ui.tab_to(RETRY);
    ui.activate("enter");
    ui.settle();
    some(ui.find(PICKER));
}
