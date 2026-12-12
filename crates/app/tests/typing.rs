#![allow(clippy::unwrap_used)]

use gpui::TestAppContext;
use j4m_core::test_support::budget_guard;
use jira_api::local_jira::FakeJira;
use jira_api::scenario;
use support::{REDRAW_BUDGET, Ui};

mod support;

fn jira_with_open_issues(project: &str, count: usize) -> FakeJira {
    let fake = FakeJira::mockup_world();
    scenario::with_open_issues(&fake, project, count);
    fake
}

#[gpui::test]
fn typing_case_12_on_a_thousand_issues_redraws_the_list_within_the_budget_each_keystroke(
    cx: &mut TestAppContext,
) {
    let _budget = budget_guard();
    let fake = jira_with_open_issues("CASE", 1000);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.await_rows(1000);
    ui.focus_filter();
    let mut typed = String::new();
    let mut redraws = Vec::new();

    for character in "case-12".chars() {
        typed.push(character);
        redraws.push(ui.timed_keystroke(character, &typed, Ui::filter_text_in_snapshot));
    }

    assert_eq!(ui.filter_value(), "case-12");
    let mut expected: Vec<String> = std::iter::once(12)
        .chain(120..=129)
        .map(|n| format!("CASE-{n}"))
        .collect();
    expected.sort();
    ui.settle();
    let mut shown = ui.loaded_rows();
    shown.sort();
    assert_eq!(shown, expected);
    let mut drawn = ui.rows();
    drawn.sort();
    assert_eq!(drawn, expected);
    let slowest = redraws.iter().max().unwrap();
    assert!(*slowest < REDRAW_BUDGET, "{redraws:?}");
}

#[gpui::test]
fn typing_a_tick_and_an_untick_on_a_thousand_issues_redraw_within_the_budget(
    cx: &mut TestAppContext,
) {
    let _budget = budget_guard();
    let fake = jira_with_open_issues("CASE", 1000);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.await_rows(1000);
    ui.click("issues-pill-priority");
    let value = ui
        .by_role("issues-filters", gpui::Role::CheckBox)
        .into_iter()
        .find(|node| node.id.starts_with("issues-pill-priority-value-"))
        .unwrap()
        .id;
    let mut redraws = Vec::new();

    for ticked in [true, false] {
        redraws.push(ui.timed_click(&value));
        assert_eq!(ui.node(&value).selected, ticked);
    }

    let slowest = redraws.iter().max().unwrap();
    assert!(*slowest < REDRAW_BUDGET, "{redraws:?}");
}

#[gpui::test]
fn searching_and_ticking_a_value_list_on_a_thousand_issues_redraw_within_the_budget(
    cx: &mut TestAppContext,
) {
    let _budget = budget_guard();
    let fake = jira_with_open_issues("CASE", 1000);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.await_rows(1000);
    ui.click("issues-pill-assignee");
    let mut typed = String::new();
    let mut redraws = Vec::new();

    for character in "una".chars() {
        typed.push(character);
        redraws.push(ui.timed_input(character));
        assert_eq!(ui.pill_search_value(), typed);
    }
    assert_eq!(ui.pill_search_value(), "una");

    let value = ui
        .by_role("issues-filters", gpui::Role::CheckBox)
        .into_iter()
        .find(|node| node.id.starts_with("issues-pill-assignee-value-"))
        .unwrap()
        .id;
    for ticked in [true, false] {
        redraws.push(ui.timed_click(&value));
        assert_eq!(ui.node(&value).selected, ticked);
    }

    let slowest = redraws.iter().max().unwrap();
    assert!(*slowest < REDRAW_BUDGET, "{redraws:?}");
}
