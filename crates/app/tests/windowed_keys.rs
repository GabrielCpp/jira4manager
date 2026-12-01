#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use gpui::{Keystroke, Modifiers, MouseButton, TestAppContext, point, px};
use jira_api::fake::FakeJira;
use jira_api::fake::scenarios::add_issue;
use support::Ui;
use support::board::{card, refresh, row_of, signed_in_to_backlog, signed_in_to_board};

const TALL: usize = 30;
const PAST_THE_MESSAGE: Duration = Duration::from_secs(10);

fn tasks_in(fake: &FakeJira, project: &str, status: &str, called: &str) -> Vec<String> {
    (1..=TALL)
        .map(|at| add_issue(fake, project, "Task", &format!("{called} {at}"), status))
        .collect()
}

fn two_tall_columns() -> (FakeJira, Vec<String>, Vec<String>) {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| world.remove_project_issues("OPS"));
    let first = tasks_in(&fake, "OPS", "To Do", "Waiting");
    let second = tasks_in(&fake, "OPS", "In Progress", "Moving");
    (fake, first, second)
}

fn tall_backlog(cx: &mut TestAppContext) -> (Ui<'_>, Vec<String>) {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| world.remove_project_issues("CASE1"));
    let rows = tasks_in(&fake, "CASE1", "Backlog", "Queued");
    (signed_in_to_backlog(cx, &fake, "CASE1"), rows)
}

fn lands_on(ui: &mut Ui<'_>, id: &str, body: &str) {
    ui.redraw();
    assert_eq!(ui.focused_id().as_deref(), Some(id));
    let (drawn, around) = (ui.bounds(id), ui.bounds(body));
    assert!(
        drawn.top() >= around.top() && drawn.bottom() <= around.bottom(),
        "{id} spans {drawn:?}, outside {body} at {around:?}"
    );
}

fn last_whole(ui: &mut Ui<'_>, ids: &[String], body: &str) -> String {
    let around = ui.bounds(body);
    ids.iter()
        .rfind(|id| {
            ui.shown(id) && {
                let drawn = ui.bounds(id);
                drawn.top() >= around.top() && drawn.bottom() <= around.bottom()
            }
        })
        .cloned()
        .unwrap()
}

fn assert_a_held_click_opens(ui: &mut Ui<'_>, id: &str, key: &str, inset: f32) {
    let drawn = ui.bounds(id);
    let at = point(drawn.left() + px(inset), drawn.center().y);
    ui.cx
        .simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    ui.settle();
    ui.redraw();
    assert_eq!(ui.bounds(id), drawn, "{id} moved under the pointer");
    ui.cx
        .simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    ui.settle();
    assert!(ui.node("pane-header").label.contains(key), "{key}");
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn a_click_on_the_last_whole_card_or_row_opens_it_where_it_stands(cx: &mut TestAppContext) {
    let (fake, cards, _) = two_tall_columns();
    let ids: Vec<String> = cards.iter().map(|key| card(key)).collect();
    let mut ui = signed_in_to_board(cx, &fake, "OPS");
    for height in [500., 520., 540.] {
        ui.resize(1600., height);
        let id = last_whole(&mut ui, &ids, "board-column-0");
        let key = id.trim_start_matches("card-").to_owned();

        assert_a_held_click_opens(&mut ui, &id, &key, 20.);

        ui.press("escape");
    }
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn a_click_on_the_last_whole_backlog_row_opens_it_where_it_stands(cx: &mut TestAppContext) {
    let (mut ui, rows) = tall_backlog(cx);
    let ids: Vec<String> = rows.iter().map(|key| row_of(key)).collect();
    for height in [500., 508., 524.] {
        ui.resize(1600., height);
        let id = last_whole(&mut ui, &ids, "backlog-rows");
        let key = id.trim_start_matches("backlog-row-").to_owned();

        assert_a_held_click_opens(&mut ui, &id, &key, 200.);

        ui.press("escape");
    }
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn a_focused_card_scrolled_out_of_sight_keeps_focus_and_tab_goes_on_from_it(
    cx: &mut TestAppContext,
) {
    let (fake, cards, _) = two_tall_columns();
    let mut ui = signed_in_to_board(cx, &fake, "OPS");
    ui.resize(1200., 500.);
    ui.tab_to(&card(&cards[0]));
    for distance in [130., 600., 2_000.] {
        ui.wheel("board-column-0", 0., distance);
        refresh(&mut ui);

        assert_eq!(
            ui.focused_id().as_deref(),
            Some(card(&cards[0]).as_str()),
            "{distance}"
        );
        ui.press("tab");
        lands_on(&mut ui, &card(&cards[1]), "board-column-0");
        ui.press("shift-tab");
        lands_on(&mut ui, &card(&cards[0]), "board-column-0");
    }
}

fn assert_whole_beside_the_pane(ui: &mut Ui<'_>, id: &str, body: &str) {
    lands_on(ui, id, body);
    let (drawn, view) = (ui.bounds(id), ui.bounds("board-filters"));
    let pane = ui.bounds("issue-pane");
    assert!(
        drawn.left() >= view.left() && drawn.right() <= pane.left(),
        "{id} spans {drawn:?}, outside {view:?} to the pane at {pane:?}"
    );
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn the_card_that_opens_the_pane_stays_whole_in_view(cx: &mut TestAppContext) {
    let (fake, first, second) = two_tall_columns();
    let mut ui = signed_in_to_board(cx, &fake, "OPS");
    ui.resize(1280., 800.);
    ui.advance(PAST_THE_MESSAGE);
    for (column, keys) in [first, second].iter().enumerate() {
        let body = format!("board-column-{column}");
        let ids: Vec<String> = keys.iter().map(|key| card(key)).collect();
        for by_key in [false, true] {
            let id = last_whole(&mut ui, &ids, &body);
            if by_key {
                ui.tab_to(&id);
                ui.activate("enter");
            } else {
                ui.pointer_click_id(&id);
            }

            assert!(ui.has("pane-header"), "{id}");
            assert_whole_beside_the_pane(&mut ui, &id, &body);

            ui.press("escape");
        }
    }
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn the_backlog_row_that_opens_the_pane_stays_whole_in_view(cx: &mut TestAppContext) {
    let (mut ui, rows) = tall_backlog(cx);
    ui.resize(1280., 800.);
    ui.advance(PAST_THE_MESSAGE);
    let ids: Vec<String> = rows.iter().map(|key| row_of(key)).collect();
    for by_key in [false, true] {
        let id = last_whole(&mut ui, &ids, "backlog-rows");
        if by_key {
            ui.tab_to(&id);
            ui.activate("enter");
        } else {
            ui.pointer_click_id(&id);
        }

        assert!(ui.has("pane-header"), "{id}");
        assert_whole_beside_the_pane(&mut ui, &id, "backlog-rows");

        ui.press("escape");
    }
}

fn press_as_the_window_redraws(ui: &mut Ui<'_>, key: &'static str) {
    let keystroke = Keystroke::parse(key).unwrap();
    ui.cx.update(|window, cx| {
        window.refresh();
        window.dispatch_keystroke(keystroke, cx);
    });
    ui.settle();
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn a_tab_pressed_before_a_pending_redraw_goes_on_from_a_card_out_of_sight(cx: &mut TestAppContext) {
    let (fake, cards, _) = two_tall_columns();
    let mut ui = signed_in_to_board(cx, &fake, "OPS");
    ui.resize(1200., 500.);
    ui.tab_to(&card(&cards[1]));
    for (key, at) in [("tab", 2), ("shift-tab", 1), ("shift-tab", 0)] {
        ui.wheel("board-column-0", 0., 900.);

        press_as_the_window_redraws(&mut ui, key);

        lands_on(&mut ui, &card(&cards[at]), "board-column-0");
    }
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn tab_and_shift_tab_visit_every_card_of_scrolled_columns_in_order(cx: &mut TestAppContext) {
    let (fake, first, second) = two_tall_columns();
    let mut ui = signed_in_to_board(cx, &fake, "OPS");
    ui.resize(1200., 500.);
    ui.wheel("board-column-0", 0., 700.);
    ui.wheel("board-column-1", 0., 400.);
    ui.tab_to("board-filter-text");

    for (column, cards) in [&first, &second].into_iter().enumerate() {
        for key in cards {
            ui.press("tab");
            lands_on(&mut ui, &card(key), &format!("board-column-{column}"));
        }
    }
    ui.wheel("board-column-0", 0., -5_000.);
    ui.wheel("board-column-1", 0., 5_000.);
    ui.wheel("board-column-1", 0., -5_000.);
    for (column, cards) in [&first, &second].into_iter().enumerate().rev() {
        for key in cards.iter().rev().skip(usize::from(column == 1)) {
            ui.press("shift-tab");
            lands_on(&mut ui, &card(key), &format!("board-column-{column}"));
        }
    }
    ui.press("shift-tab");
    assert_eq!(ui.focused_id().as_deref(), Some("board-filter-text"));

    ui.tab_to("board-count");
    ui.wheel("board-column-1", 0., -5_000.);
    ui.press("shift-tab");
    lands_on(&mut ui, &card(&second[TALL - 1]), "board-column-1");
    ui.press("tab");
    assert_eq!(ui.focused_id().as_deref(), Some("board-count"));
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn tab_enters_a_scrolled_backlog_at_its_first_row_and_shift_tab_at_its_end(
    cx: &mut TestAppContext,
) {
    let (mut ui, rows) = tall_backlog(cx);
    ui.resize(1200., 500.);
    ui.tab_to("board-filter-text");
    ui.wheel("backlog-rows", 0., 700.);

    ui.press("tab");
    lands_on(&mut ui, &row_of(&rows[0]), "backlog-rows");
    ui.press("shift-tab");
    assert_eq!(ui.focused_id().as_deref(), Some("board-filter-text"));

    ui.tab_to("board-count");
    ui.wheel("backlog-rows", 0., -5_000.);
    let stops: Vec<String> = rows
        .iter()
        .flat_map(|key| {
            let row = row_of(key);
            [row.clone(), format!("{row}-select"), format!("{row}-move")]
        })
        .collect();
    for stop in stops.iter().rev() {
        ui.press("shift-tab");
        lands_on(&mut ui, stop, "backlog-rows");
    }
    for stop in stops.iter().skip(1) {
        ui.press("tab");
        lands_on(&mut ui, stop, "backlog-rows");
    }
    ui.press("tab");
    assert_eq!(ui.focused_id().as_deref(), Some("board-count"));
}
