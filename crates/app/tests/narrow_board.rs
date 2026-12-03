#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{Bounds, Modifiers, Pixels, Role, ScrollDelta, ScrollEvent, TestAppContext, point, px};
use j4m_core::copy;
use j4m_core::snapshot::BoardIntent;
use jira_api::fake::scenarios::{self, add_issue, backlog_cap, listed_boards, set_boards};
use jira_api::fake::{Call, FakeJira};
use support::board::{
    LINE, SPRINT_14, SPRINT_15, await_backlog, await_loaded, await_that, calls_sent, card,
    card_keys, column_body, mix_world, row_of, send, signed_in_to_backlog, signed_in_to_board,
};
use support::epics::focus_is;
use support::{Ui, some};

mod support;

const COLUMN: f32 = 260.;
const COLUMNS: &str = "board-columns";
const SCROLLBAR: &str = "board-columns-scrollbar";
const THUMB: &str = "board-columns-scrollbar-thumb";
const LIST: &str = "backlog-sections";
const BAR: &str = "backlog-selection";
const STEP: Duration = Duration::from_millis(160);
const LONG: usize = 255;

fn column(at: usize) -> String {
    format!("board-column-{at}")
}

fn near(seen: f32, wanted: f32, what: &str) {
    assert!(
        (seen - wanted).abs() <= 2.,
        "{what}: {seen} is not {wanted}"
    );
}

fn ops_world() -> (FakeJira, [String; 3]) {
    let fake = FakeJira::mockup_world();
    scenarios::ops_tasks(&fake, 3);
    let progress = add_issue(&fake, "OPS", "Task", "Under way", "In Progress");
    let done = add_issue(&fake, "OPS", "Task", "Finished", "Done");
    (fake, ["OPS-1".to_owned(), progress, done])
}

fn on_ops<'c>(cx: &'c mut TestAppContext, fake: &FakeJira, width: f32) -> Ui<'c> {
    let mut ui = signed_in_to_board(cx, fake, "OPS");
    ui.resize(width, 800.);
    fake.clear_requests();
    ui
}

fn on_case<'c>(cx: &'c mut TestAppContext, fake: &FakeJira, width: f32) -> Ui<'c> {
    let mut ui = signed_in_to_board(cx, fake, "CASE");
    ui.resize(width, 800.);
    ui
}

fn whole_in_view(ui: &mut Ui<'_>, at: usize) -> bool {
    let drawn = ui.bounds(&column(at));
    let area = ui.bounds(COLUMNS);
    drawn.left() >= area.left() - px(0.5) && drawn.right() <= area.right() + px(0.5)
}

fn max_offset(ui: &mut Ui<'_>) -> f32 {
    let at = ui.bounds(COLUMNS).center();
    ui.wheel_at(at, 100_000., 0.);
    let max = ui.board_offset();
    ui.wheel_at(at, -100_000., 0.);
    assert!(ui.board_offset().abs() < 0.5);
    max
}

fn live_max(ui: &mut Ui<'_>, last: usize) -> f32 {
    let content = ui.bounds(&column(last)).right() - ui.bounds(&column(0)).left();
    f32::from(content - ui.bounds(COLUMNS).size.width).max(0.)
}

fn hold(ui: &mut Ui<'_>, key: &str, at: gpui::Point<Pixels>) {
    ui.drag_start(&card(key));
    ui.drag_to(at);
    assert!(ui.dragging());
}

fn inside_right(area: Bounds<Pixels>, by: f32) -> gpui::Point<Pixels> {
    point(area.right() - px(by), area.center().y)
}

#[gpui::test]
fn at_720_the_board_keeps_full_width_columns_and_draws_its_scroll_bar(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();
    let mut ui = on_case(cx, &fake, 720.);

    for at in 0..4 {
        assert_eq!(ui.bounds(&column(at)).size.width, px(COLUMN), "{at}");
    }
    let area = ui.bounds(COLUMNS);
    assert!(
        area.left() >= px(0.) && area.right() <= px(720.),
        "{area:?}"
    );
    let bar = ui.node(SCROLLBAR);
    assert_eq!(
        (bar.role, bar.label.as_str()),
        (Role::ScrollBar, "Board columns")
    );
    let drawn = ui.bounds(SCROLLBAR);
    assert!(drawn.top() >= area.bottom() - px(1.), "{drawn:?} {area:?}");
    assert!(
        drawn.left() >= px(0.) && drawn.right() <= px(720.),
        "{drawn:?}"
    );
    assert!(!whole_in_view(&mut ui, 3));

    ui.resize(1440., 800.);

    assert!(!ui.shown(SCROLLBAR));
    for at in 0..4 {
        assert_eq!(ui.bounds(&column(at)).size.width, px(COLUMN), "{at}");
        assert!(whole_in_view(&mut ui, at), "{at}");
    }
}

#[gpui::test]
fn a_swipe_shift_with_the_wheel_and_the_scroll_bar_scroll_the_board(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();
    let mut ui = on_case(cx, &fake, 720.);
    let max = max_offset(&mut ui);
    assert!(max > 300., "{max}");
    let sent = ui.rig.request_total();
    let over = ui.bounds("board-column-0-header").center();

    ui.wheel_at(over, 120., 0.);
    near(ui.board_offset(), 120., "a sideways swipe");

    ui.cx.simulate_event(ScrollEvent {
        position: over,
        delta: ScrollDelta::Lines(point(-1., 0.)),
        modifiers: Modifiers::shift(),
        ..ScrollEvent::default()
    });
    ui.redraw();
    let shifted = ui.board_offset();
    assert!(shifted > 121., "shift with the wheel left it at {shifted}");

    ui.wheel_at(over, 0., 120.);
    near(ui.board_offset(), shifted, "a plain wheel over a header");

    let area = ui.bounds(COLUMNS).size.width;
    let start = ui.bounds(THUMB).center();
    ui.drag_from(start, start + point(px(12.), px(0.)));
    ui.drag_to(start + point(px(62.), px(0.)));
    let dragged = j4m_app::views::scroll_bar::dragged(shifted, 50., f32::from(area), max);
    near(ui.board_offset(), dragged, "a thumb drag");
    ui.release_at(start + point(px(62.), px(0.)));

    let track = ui.bounds(SCROLLBAR);
    ui.cx.simulate_click(
        point(track.left() + px(2.), track.center().y),
        Modifiers::none(),
    );
    ui.settle();
    near(
        ui.board_offset(),
        (dragged - f32::from(area)).max(0.),
        "a press on the track",
    );
    assert_eq!(ui.rig.request_total(), sent);
}

#[gpui::test]
fn h_and_l_into_a_column_out_of_view_scroll_it_into_view(cx: &mut TestAppContext) {
    let (fake, keys) = ops_world();
    let mut ui = on_ops(cx, &fake, 640.);
    assert!(!whole_in_view(&mut ui, 2));
    ui.tab_to(&card(&keys[0]));

    ui.press("l");
    focus_is(&mut ui, &card(&keys[1]));
    assert!(ui.board_offset().abs() < 0.5, "a column in view scrolled");

    ui.press("l");
    focus_is(&mut ui, &card(&keys[2]));
    assert!(whole_in_view(&mut ui, 2));
    let right = ui.board_offset();
    assert!(right > 0.);

    ui.press("h");
    focus_is(&mut ui, &card(&keys[1]));
    assert!(whole_in_view(&mut ui, 1));
    near(ui.board_offset(), right, "a column already in view");

    ui.press("h");
    assert!(whole_in_view(&mut ui, 0));
    assert!(ui.board_offset() < right);
    assert_eq!(calls_sent(&ui), []);
}

#[gpui::test]
fn a_click_on_a_partly_shown_card_selects_it_and_scrolls_nothing(cx: &mut TestAppContext) {
    let (fake, keys) = ops_world();
    let mut ui = on_ops(cx, &fake, 640.);
    let shown = ui.bounds(&card(&keys[2]));

    ui.cx.simulate_click(
        point(shown.left() + px(20.), shown.center().y),
        Modifiers::none(),
    );
    ui.settle();

    assert!(ui.board_offset().abs() < 0.5);
    assert_eq!(ui.label("pane-back"), copy::BACK_TO_BOARD);
    ui.press("escape");
    focus_is(&mut ui, &card(&keys[2]));
    assert!(ui.board_offset().abs() < 0.5);
}

#[gpui::test]
fn shift_right_moves_a_kanban_card_into_a_column_out_of_view_and_shows_it(cx: &mut TestAppContext) {
    let (fake, keys) = ops_world();
    let mut ui = on_ops(cx, &fake, 640.);
    ui.tab_to(&card(&keys[1]));
    assert!(!whole_in_view(&mut ui, 2));

    ui.press("shift-right");
    await_that(&mut ui, "the card in Done", |ui| {
        card_keys(ui, 2).contains(&keys[1]) && !ui.card_saving(&keys[1])
    });

    focus_is(&mut ui, &card(&keys[1]));
    assert!(whole_in_view(&mut ui, 2));
    assert_ne!(calls_sent(&ui), []);
}

#[gpui::test]
fn shift_right_on_a_scrum_card_moves_and_scrolls_nothing(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = on_case(cx, &fake, 720.);
    let sent = ui.rig.request_total();
    ui.tab_to(&card(&mix.keys[0]));

    ui.press("shift-right");

    assert!(ui.board_offset().abs() < 0.5);
    assert_eq!(ui.rig.request_total(), sent);
}

#[gpui::test]
fn dragging_a_card_toward_the_board_edge_scrolls_the_board(cx: &mut TestAppContext) {
    let (fake, keys) = ops_world();
    let mut ui = on_ops(cx, &fake, 640.);
    let max = max_offset(&mut ui);
    let area = ui.bounds(COLUMNS);
    hold(&mut ui, &keys[0], inside_right(area, 20.));

    ui.tick(STEP);
    near(ui.board_offset(), 136., "the first step at 20 px");
    ui.tick(STEP);
    near(ui.board_offset(), 272.0_f32.min(max), "the second step");

    ui.drag_to(inside_right(area, 41.));
    let still = ui.board_offset();
    ui.tick(STEP);
    near(ui.board_offset(), still, "outside the band");

    ui.drag_to(point(area.left() - px(10.), area.center().y));
    ui.tick(Duration::from_millis(48));
    near(
        ui.board_offset(),
        (still - 76.8).max(0.),
        "past the left edge",
    );

    ui.drag_to(inside_right(area, 0.));
    for _ in 0..10 {
        ui.tick(STEP);
    }
    near(ui.board_offset(), max, "the end");
    assert!(whole_in_view(&mut ui, 2));
    assert_eq!(calls_sent(&ui), []);

    ui.release_over(&column_body(2));
    await_that(&mut ui, "the card in Done", |ui| {
        card_keys(ui, 2).contains(&keys[0]) && !ui.card_saving(&keys[0])
    });
    assert_ne!(calls_sent(&ui), []);
}

#[gpui::test]
fn esc_during_an_edge_scroll_stops_it_where_it_is(cx: &mut TestAppContext) {
    let (fake, keys) = ops_world();
    let mut ui = on_ops(cx, &fake, 640.);
    let area = ui.bounds(COLUMNS);
    hold(&mut ui, &keys[0], inside_right(area, 20.));
    ui.tick(STEP);
    let reached = ui.board_offset();
    assert!(reached > 0.);

    ui.press("escape");
    ui.tick(STEP);

    assert!(!ui.dragging());
    near(ui.board_offset(), reached, "after Esc");
    assert_eq!(calls_sent(&ui), []);
    assert!(card_keys(&mut ui, 0).contains(&keys[0]));
}

#[gpui::test]
fn a_card_drag_survives_a_resize_and_reads_the_new_bounds(cx: &mut TestAppContext) {
    let (fake, keys) = ops_world();
    let mut ui = on_ops(cx, &fake, 1000.);
    let area = ui.bounds(COLUMNS);
    hold(&mut ui, &keys[0], inside_right(area, 20.));

    ui.resize(720., 800.);
    let before = ui.board_offset();
    ui.tick(Duration::from_millis(50));

    assert!(ui.dragging());
    assert!(ui.board_offset() > before, "the drag stopped at {before}");
    ui.release_over(&column_body(1));
    await_that(&mut ui, "the card in progress", |ui| {
        card_keys(ui, 1).contains(&keys[0]) && !ui.card_saving(&keys[0])
    });
}

fn long_backlog(cx: &mut TestAppContext, count: usize) -> (FakeJira, Vec<String>, Ui<'_>) {
    let fake = FakeJira::mockup_world();
    let keys = backlog_cap(&fake, count);
    fake.with_world(|world| {
        if let Some(sprint) = world.sprint_mut(14) {
            "Sprint 24".clone_into(&mut sprint.name);
        }
    });
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    ui.resize(720., 800.);
    fake.clear_requests();
    (fake, keys, ui)
}

fn in_list(ui: &mut Ui<'_>, id: &str) -> bool {
    if !ui.shown(id) {
        return false;
    }
    let drawn = ui.bounds(id);
    let list = ui.bounds(LIST);
    drawn.top() >= list.top() && drawn.bottom() <= list.bottom()
}

#[gpui::test]
fn a_row_600_rows_down_is_dropped_on_sprint_24_above(cx: &mut TestAppContext) {
    let (_fake, keys, mut ui) = long_backlog(cx, 700);
    let key = keys[599].clone();
    let at = ui.bounds(LIST).center();
    for _ in 0..200 {
        if in_list(&mut ui, &row_of(&key)) {
            break;
        }
        ui.wheel_at(at, 0., 600.);
    }
    assert!(in_list(&mut ui, &row_of(&key)), "row 600 was never drawn");
    assert!(!ui.shown(SPRINT_14));
    let list = ui.bounds(LIST);

    ui.drag_start(&row_of(&key));
    ui.drag_to(point(list.center().x, list.top() + px(20.)));
    let start = ui.backlog_offset();
    ui.tick(STEP);
    near(start - ui.backlog_offset(), 136., "a step at 20 px");

    ui.drag_to(point(list.center().x, list.top() + px(1.)));
    let mut seconds = 0;
    while !in_list(&mut ui, SPRINT_14) && seconds < 20 {
        ui.tick(Duration::from_secs(1));
        seconds += 1;
    }
    assert!(
        in_list(&mut ui, SPRINT_14),
        "Sprint 24 never came into view"
    );
    assert!(seconds <= 15, "the climb took {seconds} s");
    assert_eq!(ui.label(&format!("{SPRINT_14}-name")), "Sprint 24");

    ui.drag_over(SPRINT_14);
    ui.release_over(SPRINT_14);
    await_that(&mut ui, "the row in Sprint 24", |ui| {
        ui.row_in(SPRINT_14).contains(&key.as_str().to_owned())
    });
    let moves = calls_sent(&ui)
        .into_iter()
        .filter(|call| *call == Call::MoveToSprint)
        .count();
    assert_eq!(moves, 1);
}

fn select(ui: &mut Ui<'_>, keys: &[String]) {
    for key in keys {
        send(
            ui,
            BoardIntent::ToggleSelect {
                key: key.to_owned(),
            },
        );
    }
}

#[gpui::test]
fn the_backlog_list_bottom_band_ends_at_the_selection_bar(cx: &mut TestAppContext) {
    let (_fake, keys, mut ui) = long_backlog(cx, 100);
    select(&mut ui, &keys[..3]);
    let bar = ui.bounds(BAR);
    let list = ui.bounds(LIST);
    assert!(bar.top() >= list.top() && bar.bottom() <= list.bottom() + px(1.));

    ui.drag_start(&row_of(&keys[0]));
    ui.drag_to(bar.center());
    let start = ui.backlog_offset();
    ui.tick(STEP);
    near(ui.backlog_offset() - start, 256., "over the bar");

    ui.drag_to(point(bar.center().x, bar.top() - px(20.)));
    let start = ui.backlog_offset();
    ui.tick(STEP);
    near(ui.backlog_offset() - start, 136., "20 px above the bar");

    ui.drag_to(bar.center());
    ui.release_at(bar.center());
    assert!(!ui.dragging());
    assert_eq!(calls_sent(&ui), []);
}

fn same_line(ui: &mut Ui<'_>, ids: &[&str]) {
    let tops: Vec<Pixels> = ids.iter().map(|id| ui.bounds(id).center().y).collect();
    for (id, top) in ids.iter().zip(&tops) {
        assert!(
            (*top - tops[0]).abs() < px(4.),
            "{id} left the line: {tops:?}"
        );
    }
}

#[gpui::test]
fn at_720_the_header_line_keeps_the_sprint_and_its_end_day_on_one_line(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();
    let mut ui = on_case(cx, &fake, 1600.);
    let whole = ["board-line-sprint-name", "board-line-ends"].map(|id| ui.bounds(id).size.width);

    ui.resize(720., 800.);

    same_line(
        &mut ui,
        &[
            "board-tab-board",
            "board-line",
            "board-line-sprint-name",
            "board-line-ends",
        ],
    );
    let now = ["board-line-sprint-name", "board-line-ends"].map(|id| ui.bounds(id).size.width);
    assert_eq!(now, whole);
    assert!(ui.bounds("board-line-ends").right() <= px(720.));
    assert!(ui.bounds("board-line-ends").bottom() <= ui.bounds(COLUMNS).top());
    assert_eq!(ui.label("board-line"), LINE);
}

#[gpui::test]
fn a_long_name_gives_way_before_the_sprint_and_the_end_day_never_does(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();
    let name = "N".repeat(LONG);
    let sprint = "S".repeat(LONG);
    let mut boards = listed_boards(&fake, &[1]);
    name.clone_into(&mut boards[0].name);
    set_boards(&fake, "CASE", boards);
    fake.with_world(|world| {
        if let Some(held) = world.sprint_mut(14) {
            sprint.clone_into(&mut held.name);
        }
    });
    let mut ui = on_case(cx, &fake, 1600.);
    let ends = ui.bounds("board-line-ends").size.width;

    ui.resize(640., 800.);

    same_line(
        &mut ui,
        &[
            "board-tab-board",
            "board-line-sprint-name",
            "board-line-ends",
        ],
    );
    let line = ui.bounds("board-line");
    let kept = ui.bounds("board-line-sprint-name");
    assert!(line.size.width < px(30.), "{line:?}");
    assert!(kept.size.width >= px(59.), "{kept:?}");
    assert_eq!(ui.bounds("board-line-ends").size.width, ends);
    assert!(ui.bounds("board-line-ends").right() <= px(640.));
    for tab in ["board-tab-board", "board-tab-backlog"] {
        assert!(ui.bounds(tab).size.width > px(30.), "{tab}");
    }
    assert!(ui.label("board-line").contains(&name));
}

#[gpui::test]
fn the_board_picker_stays_reachable_on_one_line_at_640(cx: &mut TestAppContext) {
    let (fake, _) = scenarios::squad_world();
    let mut ui = signed_in_to_board(cx, &fake, "MULTI");
    ui.resize(640., 800.);

    same_line(
        &mut ui,
        &["board-tab-board", "board-picker", "board-picker-ends"],
    );
    let picker = ui.bounds("board-picker");
    assert!(picker.size.width >= px(120.), "{picker:?}");
    assert!(picker.right() <= px(640.));

    ui.click("board-picker");
    let list = ui.bounds("board-picker-list");
    assert!(list.size.width <= px(608.), "{list:?}");
    assert!(
        list.left() >= px(0.) && list.right() <= px(640.),
        "{list:?}"
    );
    for option in ["board-option-4", "board-option-5", "board-option-6"] {
        some(ui.find(option));
    }
}

fn kept_parts(ui: &mut Ui<'_>, key: &str) -> Vec<&'static str> {
    let id = row_of(key);
    [
        ("priority", format!("{id}-priority")),
        ("type", format!("{id}-type")),
        ("labels", format!("{id}-label-0")),
        ("epic", format!("{id}-epic")),
        ("age", format!("{id}-age")),
    ]
    .into_iter()
    .filter(|(_, part)| ui.shown(part))
    .map(|(name, _)| name)
    .collect()
}

fn section_parts(ui: &mut Ui<'_>, suffix: &str) -> Vec<String> {
    ui.nodes()
        .into_iter()
        .map(|node| node.id)
        .filter(|id| id.starts_with("backlog-") && id.ends_with(suffix))
        .filter(|id| ui.shown(id))
        .collect()
}

#[gpui::test]
fn at_720_the_backlog_sections_show_their_headers_counts_and_rows(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    ui.resize(1440., 800.);
    let key = mix.keys[1].clone();
    let wide = kept_parts(&mut ui, &key);
    let goals = section_parts(&mut ui, "-goal");
    let subtitles = section_parts(&mut ui, "-subtitle");
    let categories = section_parts(&mut ui, "-count-todo");
    assert!(!goals.is_empty() && !categories.is_empty());
    let label = ui.label(SPRINT_14);

    ui.resize(720., 800.);

    let narrow: Vec<&str> = wide
        .iter()
        .copied()
        .filter(|part| !matches!(*part, "age" | "labels"))
        .collect();
    assert_eq!(kept_parts(&mut ui, &key), narrow);
    for part in ["status", "summary", "assignee"] {
        ui.assert_inside(&format!("{}-{part}", row_of(&key)), &row_of(&key));
    }
    assert_eq!(section_parts(&mut ui, "-goal"), goals);
    assert_eq!(section_parts(&mut ui, "-subtitle"), subtitles);
    for head in [SPRINT_14, SPRINT_15] {
        for part in ["name", "state", "dates", "count"] {
            let id = format!("{head}-{part}");
            if ui.shown(&id) {
                ui.assert_inside(&id, head);
            }
        }
        assert!(ui.shown(&format!("{head}-count")), "{head}");
    }
    ui.assert_backlog_lines("backlog at 720");

    ui.resize(699., 800.);
    assert_eq!(section_parts(&mut ui, "-goal"), Vec::<String>::new());
    assert_eq!(section_parts(&mut ui, "-subtitle"), subtitles);
    assert_eq!(ui.label(SPRINT_14), label);

    ui.resize(1000., 800.);
    ui.pointer_click_id(&row_of(&key));
    assert_eq!(section_parts(&mut ui, "-goal"), Vec::<String>::new());
    assert_eq!(section_parts(&mut ui, "-subtitle"), Vec::<String>::new());
    assert_eq!(section_parts(&mut ui, "-count-todo"), Vec::<String>::new());
    assert!(ui.shown(&format!("{SPRINT_14}-count")));
    ui.assert_backlog_lines("backlog beside a pane");
    assert_eq!(ui.label(SPRINT_14), label);
}

#[gpui::test]
fn at_720_the_selection_bar_fits_with_its_count_move_to_and_clear(cx: &mut TestAppContext) {
    let (_fake, keys, mut ui) = long_backlog(cx, 1000);
    send(
        &mut ui,
        BoardIntent::ToggleSelect {
            key: keys[0].clone(),
        },
    );
    send(
        &mut ui,
        BoardIntent::RangeSelect {
            key: keys[999].clone(),
        },
    );

    assert_eq!(ui.label("backlog-selection-count"), "1,000 selected");
    let bar = ui.bounds(BAR);
    near(f32::from(bar.size.width), 620., "the bar's width");
    assert!(bar.size.height <= px(40.), "{bar:?}");
    let list = ui.bounds(LIST);
    near(
        f32::from(list.bottom() - bar.bottom()),
        12.,
        "the gap under the bar",
    );
    assert!(bar.top() >= list.top(), "{bar:?} {list:?}");
    for id in [
        "backlog-selection-count",
        "backlog-selection-move",
        "backlog-selection-clear",
    ] {
        ui.assert_inside(id, BAR);
    }
    assert_eq!(
        ui.label("backlog-selection-move"),
        copy::MOVE_SELECTION_LABEL
    );
    ui.assert_backlog_lines("1,000 selected");

    ui.resize(1000., 800.);
    ui.pointer_click_id(&row_of(&keys[0]));
    let bar = ui.bounds(BAR);
    near(f32::from(bar.size.width), 332., "the bar beside a pane");
    for id in ["backlog-selection-move", "backlog-selection-clear"] {
        ui.assert_inside(id, BAR);
    }
}

#[gpui::test]
fn the_create_dialog_from_the_board_or_the_backlog_fits_the_window(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();
    let mut ui = on_case(cx, &fake, 720.);
    ui.resize(720., 480.);
    for tab in ["board-tab-board", "board-tab-backlog"] {
        ui.click(tab);
        ui.press("c");

        let dialog = ui.bounds("create-dialog");
        assert!(dialog.size.width <= px(688.), "{tab} {dialog:?}");
        assert!(
            dialog.left() >= px(0.) && dialog.right() <= px(720.),
            "{tab}"
        );
        assert!(
            dialog.size.height <= px(480. * 0.84 + 1.),
            "{tab} {dialog:?}"
        );
        let submit = ui.bounds("create-submit");
        assert!(submit.bottom() <= dialog.bottom(), "{tab}");
        ui.press("escape");
        assert!(!ui.shown("create-dialog"), "{tab}");
    }
}

#[gpui::test]
fn below_1000_a_card_opens_over_the_board_and_esc_returns_to_it(cx: &mut TestAppContext) {
    let (fake, keys) = ops_world();
    let mut ui = on_ops(cx, &fake, 640.);
    ui.tab_to(&card(&keys[0]));
    ui.press("l");
    ui.press("l");
    let offset = ui.board_offset();
    assert!(offset > 0.);

    ui.activate("enter");

    assert_eq!(ui.label("pane-back"), copy::BACK_TO_BOARD);
    assert!(!ui.shown(COLUMNS));
    ui.press("escape");
    focus_is(&mut ui, &card(&keys[2]));
    near(ui.board_offset(), offset, "the offset after Esc");
}

#[gpui::test]
fn below_1000_a_backlog_row_opens_over_the_list_and_esc_returns_to_it(cx: &mut TestAppContext) {
    let (_fake, keys, mut ui) = long_backlog(cx, 200);
    ui.resize(999., 800.);
    let at = ui.bounds(LIST).center();
    ui.wheel_at(at, 0., 2000.);
    let offset = ui.backlog_offset();
    let key = keys
        .iter()
        .find(|key| in_list(&mut ui, &row_of(key)))
        .unwrap()
        .clone();

    ui.pointer_click_id(&row_of(&key));

    assert_eq!(ui.label("pane-back"), copy::BACK_TO_BACKLOG);
    assert!(!ui.shown(LIST));
    ui.press("escape");
    focus_is(&mut ui, &row_of(&key));
    near(ui.backlog_offset(), offset, "the list offset after Esc");
}

#[gpui::test]
fn esc_from_a_pane_beside_brings_a_scrolled_away_card_back_into_view(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();
    let mut ui = on_case(cx, &fake, 1100.);
    let key = card_keys(&mut ui, 0)[0].clone();
    ui.tab_to(&card(&key));
    ui.activate("enter");
    assert!(ui.shown(COLUMNS));
    ui.pointer_click_id("pane-header");
    focus_is(&mut ui, "pane-header");
    let at = ui.bounds(COLUMNS).center();
    ui.wheel_at(at, 100_000., 0.);
    assert!(!whole_in_view(&mut ui, 0));

    ui.press("escape");

    assert!(!ui.shown("pane-close"));
    focus_is(&mut ui, &card(&key));
    assert!(whole_in_view(&mut ui, 0));
}

#[gpui::test]
fn esc_from_a_pane_beside_brings_a_scrolled_away_row_back_into_view(cx: &mut TestAppContext) {
    let (_fake, keys, mut ui) = long_backlog(cx, 200);
    ui.resize(1440., 800.);
    let key = keys
        .iter()
        .find(|key| in_list(&mut ui, &row_of(key)))
        .unwrap()
        .clone();
    ui.pointer_click_id(&row_of(&key));
    assert!(ui.shown("pane-close"));
    assert!(ui.shown(LIST));
    ui.pointer_click_id("pane-header");
    focus_is(&mut ui, "pane-header");
    let at = ui.bounds(LIST).center();
    ui.wheel_at(at, 0., 4000.);
    assert!(!in_list(&mut ui, &row_of(&key)));

    ui.press("escape");

    focus_is(&mut ui, &row_of(&key));
    assert!(in_list(&mut ui, &row_of(&key)));
}

#[gpui::test]
fn a_pane_beside_the_board_keeps_the_opened_cards_column_in_view(cx: &mut TestAppContext) {
    let (fake, keys) = ops_world();
    let mut ui = on_ops(cx, &fake, 1000.);
    let at = ui.bounds(COLUMNS).center();
    ui.wheel_at(at, 100_000., 0.);
    assert!(whole_in_view(&mut ui, 2));

    ui.pointer_click_id(&card(&keys[2]));

    assert!(ui.shown("pane-close"));
    assert!(whole_in_view(&mut ui, 2));
}

#[gpui::test]
fn a_resize_sends_nothing_and_keeps_the_board_state(cx: &mut TestAppContext) {
    let (fake, keys) = ops_world();
    let mut ui = on_ops(cx, &fake, 640.);
    ui.tab_to(&card(&keys[0]));
    ui.press("l");
    ui.press("l");
    let sent = ui.rig.request_total();
    let held = ui.board_offset();
    assert!(held > 0.);

    let mut kept = held;
    for width in [900., 1000., 720., 640.] {
        ui.resize(width, 800.);

        assert_eq!(ui.rig.request_total(), sent, "{width}");
        focus_is(&mut ui, &card(&keys[2]));
        let wanted = kept.min(live_max(&mut ui, 2));
        near(ui.board_offset(), wanted, &format!("the offset at {width}"));
        assert!(ui.shown(&card(&keys[2])), "{width}");
        kept = ui.board_offset();
    }
}

#[gpui::test]
fn the_scroll_bar_thumb_follows_a_resize_that_keeps_the_overflow(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();
    let mut ui = on_case(cx, &fake, 720.);
    let at = ui.bounds(COLUMNS).center();
    ui.wheel_at(at, 100., 0.);

    for width in [900., 760., 640.] {
        ui.resize_with_no_extra_frame(width, 800.);

        let viewport = f32::from(ui.bounds(COLUMNS).size.width);
        let max = live_max(&mut ui, 3);
        assert!(max > 0., "{width}");
        let offset = ui.board_offset();
        let track = ui.bounds(SCROLLBAR);
        let thumb = ui.bounds(THUMB);
        let width_wanted = viewport * viewport / (viewport + max);
        let left_wanted = (viewport - width_wanted) * offset / max;
        near(
            f32::from(thumb.size.width),
            width_wanted,
            &format!("the thumb width at {width}"),
        );
        near(
            f32::from(thumb.left() - track.left()),
            left_wanted,
            &format!("the thumb place at {width}"),
        );
    }
}

#[gpui::test]
fn a_resize_keeps_the_backlog_selection_bar_and_scroll(cx: &mut TestAppContext) {
    let (_fake, keys, mut ui) = long_backlog(cx, 300);
    ui.resize(1440., 800.);
    select(&mut ui, &keys[..3]);
    let at = ui.bounds(LIST).center();
    ui.wheel_at(at, 0., 3000.);
    let top = ui.backlog_top();
    let sent = ui.rig.request_total();

    for width in [720., 1000., 1440.] {
        ui.resize(width, 800.);

        assert_eq!(ui.rig.request_total(), sent, "{width}");
        assert_eq!(ui.label("backlog-selection-count"), "3 selected", "{width}");
        assert_eq!(ui.backlog_top(), top, "{width}");
    }
}

#[gpui::test]
fn a_tab_switch_keeps_the_board_offset_and_a_project_switch_resets_it(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();
    let mut ui = on_case(cx, &fake, 900.);
    let at = ui.bounds(COLUMNS).center();
    ui.wheel_at(at, 200., 0.);
    near(ui.board_offset(), 200., "the scrolled board");

    ui.click("board-tab-backlog");
    await_backlog(&mut ui);
    ui.click("board-tab-board");
    await_loaded(&mut ui);
    near(ui.board_offset(), 200., "after the tab switch");

    ui.click("project-OPS");
    ui.show_board("OPS");
    await_loaded(&mut ui);
    ui.click("project-CASE");
    ui.show_board("CASE");
    await_loaded(&mut ui);
    assert!(ui.board_offset().abs() < 0.5, "{}", ui.board_offset());
}

#[gpui::test]
fn every_board_and_backlog_element_keeps_its_role_label_and_id(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = on_case(cx, &fake, 1440.);
    let mut wide = ui.identities();
    ui.click("board-tab-backlog");
    await_backlog(&mut ui);
    select(&mut ui, &mix.keys[..3]);
    wide.extend(ui.identities());
    ui.click("board-tab-board");
    await_loaded(&mut ui);

    for width in [900., 720.] {
        ui.resize(width, 800.);
        let mut narrow = ui.identities();
        ui.click("board-tab-backlog");
        await_backlog(&mut ui);
        narrow.extend(ui.identities());
        ui.click("board-tab-board");
        await_loaded(&mut ui);

        for id in ["board-column-0", BAR, "backlog-selection-move"] {
            assert!(narrow.contains_key(id), "{id} at {width}");
        }
        for (id, seen) in &narrow {
            if let Some(before) = wide.get(id) {
                assert_eq!(seen, before, "{id} at {width}");
            }
        }
    }
}
