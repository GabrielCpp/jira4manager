#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use gpui::TestAppContext;
use jira_api::fake::{FakeJira, scenarios};
use support::Ui;

mod support;

const REDRAW_BUDGET: Duration = if cfg!(debug_assertions) {
    Duration::from_millis(1000)
} else {
    Duration::from_millis(100)
};

fn jira_with_open_issues(project: &str, count: usize) -> FakeJira {
    let fake = FakeJira::mockup_world();
    scenarios::with_open_issues(&fake, project, count);
    fake
}

#[gpui::test]
fn typing_case_12_on_a_thousand_issues_redraws_the_list_within_the_budget_each_keystroke(
    cx: &mut TestAppContext,
) {
    let fake = jira_with_open_issues("CASE", 1000);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.await_rows(1000);
    ui.focus_filter();
    let mut typed = String::new();
    let mut redraws = Vec::new();

    for character in "case-12".chars() {
        typed.push(character);
        let started = Instant::now();
        ui.cx.simulate_input(&character.to_string());
        let deadline = started + Duration::from_secs(10);
        while ui.filter_value() != typed && Instant::now() < deadline {
            ui.cx.run_until_parked();
        }
        while ui.filter_text_in_snapshot() != typed && Instant::now() < deadline {
            std::thread::yield_now();
        }
        ui.cx.run_until_parked();
        ui.redraw();
        redraws.push(started.elapsed());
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
        let started = Instant::now();
        ui.click(&value);
        ui.redraw();
        redraws.push(started.elapsed());
        assert_eq!(ui.node(&value).selected, ticked);
    }

    let slowest = redraws.iter().max().unwrap();
    assert!(*slowest < REDRAW_BUDGET, "{redraws:?}");
}

#[gpui::test]
fn searching_and_ticking_a_value_list_on_a_thousand_issues_redraw_within_the_budget(
    cx: &mut TestAppContext,
) {
    let fake = jira_with_open_issues("CASE", 1000);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.await_rows(1000);
    ui.click("issues-pill-assignee");
    let mut typed = String::new();
    let mut redraws = Vec::new();

    for character in "una".chars() {
        typed.push(character);
        let started = Instant::now();
        ui.cx.simulate_input(&character.to_string());
        let deadline = started + Duration::from_secs(10);
        while ui.pill_search_value() != typed && Instant::now() < deadline {
            ui.cx.run_until_parked();
        }
        ui.settle();
        ui.redraw();
        redraws.push(started.elapsed());
    }
    assert_eq!(ui.pill_search_value(), "una");

    let value = ui
        .by_role("issues-filters", gpui::Role::CheckBox)
        .into_iter()
        .find(|node| node.id.starts_with("issues-pill-assignee-value-"))
        .unwrap()
        .id;
    for ticked in [true, false] {
        let started = Instant::now();
        ui.click(&value);
        ui.redraw();
        redraws.push(started.elapsed());
        assert_eq!(ui.node(&value).selected, ticked);
    }

    let slowest = redraws.iter().max().unwrap();
    assert!(*slowest < REDRAW_BUDGET, "{redraws:?}");
}
