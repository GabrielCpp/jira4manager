#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{Role, TestAppContext, px};
use j4m_core::copy;
use jira_api::local_jira::{FakeGroup, FakeJira, ListFault};
use support::Ui;
use support::large::{
    FILTER, LARGE, assert_refused_line_under_the_filter_bar, assert_region, filtered, large, opened,
};

mod support;

const LINE: &str = "issues-refused";
const RETRY: &str = "issues-refused-retry";
const THROTTLE: &str = "issues-throttle";
const STOP: &str = "issues-throttle-stop";

fn text(announcement: u32) -> String {
    format!("{LINE}-text-{announcement}")
}

fn throttled(seconds: u64) -> FakeJira {
    let fake = large();
    fake.list_fault(ListFault::Limited {
        group: FakeGroup::ToDo,
        project: LARGE.to_owned(),
        seconds,
        text_only: true,
        times: None,
    });
    fake
}

fn run_out_the_tries(ui: &mut Ui<'_>, announcement: u32) {
    for _ in 0..3 {
        ui.advance(Duration::from_secs(1));
    }
    ui.await_has(&text(announcement));
    ui.settle();
}

#[gpui::test]
fn the_throttle_line_takes_no_focus_and_stop_returns_it_to_the_filter_by_enter_or_space(
    cx: &mut TestAppContext,
) {
    for key in ["enter", "space"] {
        let fake = throttled(1);
        let mut ui = opened(cx, &fake);
        filtered(&mut ui, "export timeout");
        ui.await_has(THROTTLE);

        assert_eq!(ui.focused_id().as_deref(), Some(FILTER));
        assert_region(&mut ui, STOP, Role::Button, copy::STOP);
        ui.tab_to(STOP);
        ui.activate(key);

        assert!(!ui.has(THROTTLE), "{key}");
        assert!(!ui.has(LINE), "{key}");
        assert_eq!(ui.focused_id().as_deref(), Some(FILTER), "{key}");
        ui.rig.handle.send(j4m_core::Intent::SignOut);
        ui.settle();
    }
}

#[gpui::test]
fn the_throttle_line_is_announced_once_for_the_whole_wait(cx: &mut TestAppContext) {
    let fake = throttled(1);
    let mut ui = opened(cx, &fake);
    filtered(&mut ui, "export timeout");
    let first = copy::throttle_line(1);

    assert_region(&mut ui, THROTTLE, Role::Status, &first);
    for _ in 0..3 {
        ui.advance(Duration::from_secs(1));
        if ui.has(THROTTLE) {
            assert_region(&mut ui, THROTTLE, Role::Status, &first);
        }
    }
}

#[gpui::test]
fn the_line_after_four_tries_sits_under_the_filter_bar_with_try_again_and_takes_no_focus(
    cx: &mut TestAppContext,
) {
    let fake = throttled(1);
    let mut ui = opened(cx, &fake);
    filtered(&mut ui, "export timeout");
    run_out_the_tries(&mut ui, 1);

    assert!(!ui.has(THROTTLE));
    assert_refused_line_under_the_filter_bar(&mut ui, &text(1), copy::THROTTLE_TRIES_SPENT);
}

#[gpui::test]
fn stop_holding_focus_hands_it_to_the_filter_when_the_fourth_429_raises_the_line(
    cx: &mut TestAppContext,
) {
    let fake = throttled(1);
    let mut ui = opened(cx, &fake);
    filtered(&mut ui, "export timeout");
    ui.await_has(THROTTLE);
    ui.tab_to(STOP);

    run_out_the_tries(&mut ui, 1);

    assert!(!ui.has(THROTTLE));
    assert!(ui.has(LINE));
    assert_eq!(ui.focused_id().as_deref(), Some(FILTER));
}

#[gpui::test]
fn try_again_met_by_a_retried_429_gives_the_place_to_the_throttle_line_and_ends_in_the_line_again(
    cx: &mut TestAppContext,
) {
    let fake = throttled(1);
    let mut ui = opened(cx, &fake);
    filtered(&mut ui, "export timeout");
    run_out_the_tries(&mut ui, 1);
    ui.tab_to(RETRY);

    ui.activate("enter");
    ui.await_has(THROTTLE);

    assert!(!ui.has(LINE));
    assert_eq!(ui.focused_id().as_deref(), Some(FILTER));
    run_out_the_tries(&mut ui, 2);
    assert!(!ui.has(&text(1)));
    assert_region(&mut ui, &text(2), Role::Label, copy::THROTTLE_TRIES_SPENT);
}

#[gpui::test]
fn both_lines_wrap_inside_a_narrow_window(cx: &mut TestAppContext) {
    let fake = throttled(1);
    let mut ui = opened(cx, &fake);
    ui.resize(420., 700.);
    filtered(&mut ui, "export timeout");
    ui.await_has(THROTTLE);

    let throttle = ui.bounds(THROTTLE);
    assert!(throttle.right() <= px(420.), "{throttle:?}");
    assert!(ui.bounds(STOP).right() <= px(420.));

    run_out_the_tries(&mut ui, 1);
    let line = ui.bounds(LINE);
    assert!(line.right() <= px(420.), "{line:?}");
    ui.assert_inside(RETRY, LINE);
}
