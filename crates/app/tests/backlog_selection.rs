#![allow(clippy::unwrap_used)]

use gpui::{Modifiers, Role, TestAppContext};
use j4m_app::views::sidebar::view_id;
use j4m_core::snapshot::{BoardIntent, SectionKey, ViewKind};
use jira_api::local_jira::{Call, FakeJira, Held, move_target};
use jira_api::scenario::{BacklogMix, unplanned_cap};
use support::Ui;
use support::board::{
    FILTER, SPRINT_14, SPRINT_15, SPRINT_16, UNPLANNED, await_that, bar, calls_sent, held_click,
    kanban_world, marked_sections, marks_nothing, menu_open, mix_world, move_button,
    opened_backlog as opened, row_of, send, signed_in_to_backlog, ticked,
};
use support::epics::{assert_role, focus_is};

mod support;

const BAR: &str = "backlog-selection";
const COUNT: &str = "backlog-selection-count";
const MOVE: &str = "backlog-selection-move";
const CLEAR: &str = "backlog-selection-clear";
const FOOTER: &str = "backlog-open-in-browser";

fn check(key: &str) -> String {
    format!("backlog-row-{key}-select")
}

fn item(to: &str) -> String {
    format!("move-menu-selection-{to}")
}

fn tick(ui: &mut Ui<'_>, key: &str) {
    ui.pointer_click_id(&check(key));
}

fn tick_all(ui: &mut Ui<'_>, keys: &[&String]) {
    for key in keys {
        tick(ui, key);
    }
}

fn held_by(mix: &BacklogMix, at: &[usize]) -> Vec<String> {
    at.iter().map(|&at| mix.keys[at].clone()).collect()
}

fn hold_move(fake: &FakeJira, keys: &[String]) -> Held {
    fake.hold_on(Call::MoveToSprint, &move_target(keys))
}

fn sent_targets(fake: &FakeJira) -> Vec<String> {
    fake.requests()
        .into_iter()
        .filter(|held| matches!(held.call, Call::MoveToSprint | Call::MoveToBacklog))
        .map(|held| held.target)
        .collect()
}

fn await_unmarked(ui: &mut Ui<'_>, keys: &[String]) {
    for key in keys {
        ui.await_move_of(key);
    }
}

fn choose_from_bar(ui: &mut Ui<'_>, to: &str) {
    ui.pointer_click_id(MOVE);
    ui.pointer_click_id(&item(to));
}

fn save_one(ui: &mut Ui<'_>, fake: &FakeJira, key: &str) -> Held {
    let held = fake.hold_on(Call::MoveToSprint, key);
    send(
        ui,
        BoardIntent::MoveRow {
            key: key.to_owned(),
            to: SectionKey::Sprint(16),
        },
    );
    fake.clear_requests();
    held
}

#[gpui::test]
fn a_movable_scrum_row_has_a_named_checkbox_and_a_done_or_saving_row_none(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let held = save_one(&mut ui, &fake, &mix.keys[0]);

    for key in held_by(&mix, &[1, 2, 3, 5, 6]) {
        assert_role(
            &mut ui,
            &check(&key),
            Role::CheckBox,
            &format!("Select {key}"),
        );
        assert_eq!(ui.node(&check(&key)).toggled, Some(false), "{key}");
    }
    for key in held_by(&mix, &[0, 4]) {
        assert!(!ui.has(&check(&key)), "{key}");
    }
    held.release();
}

#[gpui::test]
fn a_kanban_backlog_row_has_a_named_checkbox_until_it_is_saving(cx: &mut TestAppContext) {
    let (fake, rank) = kanban_world();
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE1");
    let held = fake.hold_on(Call::Transitions, &rank.low);

    for key in [&rank.low, &rank.highest, &rank.medium] {
        assert_role(
            &mut ui,
            &check(key),
            Role::CheckBox,
            &format!("Select {key}"),
        );
    }
    send(
        &mut ui,
        BoardIntent::MoveToBoard {
            key: rank.low.clone(),
        },
    );

    assert!(!ui.has(&check(&rank.low)));
    assert!(ui.has(&check(&rank.highest)));
    held.release();
}

#[gpui::test]
fn the_checkbox_space_modifier_clicks_and_x_toggle_without_opening_the_pane(
    cx: &mut TestAppContext,
) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let (clicked, held) = (&mix.keys[6], &mix.keys[5]);
    let state = |ui: &mut Ui<'_>, key: &str| {
        (
            ui.node(&check(key)).toggled == Some(true),
            ui.node(&row_of(key)).selected,
        )
    };

    tick(&mut ui, clicked);
    assert_eq!(state(&mut ui, clicked), (true, true));
    ui.focus_node(&check(clicked));
    ui.activate("space");
    assert_eq!(state(&mut ui, clicked), (false, false));
    held_click(&mut ui, &row_of(held), Modifiers::control());
    assert_eq!(state(&mut ui, held), (true, true));
    held_click(&mut ui, &row_of(held), Modifiers::command());
    assert_eq!(state(&mut ui, held), (false, false));
    held_click(&mut ui, &check(held), Modifiers::control());
    assert_eq!(state(&mut ui, held), (true, true));
    assert!(ui.pane_key().is_none());

    ui.pointer_click_id(&row_of(&mix.keys[2]));
    assert_eq!(ui.pane_key().as_deref(), Some(mix.keys[2].as_str()));
    ui.focus_node(&row_of(&mix.keys[1]));
    ui.press("x");
    assert!(state(&mut ui, &mix.keys[1]).0);
    ui.focus_node(&move_button(&mix.keys[1]));
    ui.press("shift-x");
    assert!(!state(&mut ui, &mix.keys[1]).0);
    for keys in ["ctrl-x", "alt-x", "cmd-x"] {
        ui.focus_node(&row_of(&mix.keys[1]));
        ui.press(keys);
        assert!(!state(&mut ui, &mix.keys[1]).0, "{keys}");
    }
    assert_eq!(ui.pane_key().as_deref(), Some(mix.keys[2].as_str()));

    ui.pointer_click_id(&row_of(&mix.keys[3]));
    assert_eq!(ui.pane_key().as_deref(), Some(mix.keys[3].as_str()));
    assert_eq!(ticked(&mut ui), held_by(&mix, &[5]));
}

#[gpui::test]
fn shift_click_on_a_row_or_its_checkbox_takes_the_range(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);

    tick(&mut ui, &mix.keys[0]);
    held_click(&mut ui, &row_of(&mix.keys[2]), Modifiers::shift());
    assert_eq!(ticked(&mut ui), held_by(&mix, &[0, 1, 2]));
    held_click(&mut ui, &check(&mix.keys[5]), Modifiers::shift());

    assert_eq!(ticked(&mut ui), held_by(&mix, &[0, 1, 2, 3, 5]));
    assert_eq!(bar(&mut ui).as_deref(), Some("5 selected"));
    assert!(ui.pane_key().is_none());
}

#[gpui::test]
fn x_in_the_filter_enter_on_a_checkbox_and_gestures_on_fixed_rows_change_nothing(
    cx: &mut TestAppContext,
) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let held = save_one(&mut ui, &fake, &mix.keys[0]);
    tick(&mut ui, &mix.keys[1]);

    ui.focus_node(&check(&mix.keys[2]));
    ui.activate("enter");
    for key in held_by(&mix, &[4, 0]) {
        held_click(&mut ui, &row_of(&key), Modifiers::control());
        held_click(&mut ui, &row_of(&key), Modifiers::shift());
        ui.focus_node(&row_of(&key));
        ui.press("x");
    }

    assert_eq!(ticked(&mut ui), held_by(&mix, &[1]));
    assert!(ui.pane_key().is_none());
    held_click(&mut ui, &row_of(&mix.keys[3]), Modifiers::shift());
    assert_eq!(ticked(&mut ui), held_by(&mix, &[1, 2, 3]));
    ui.focus_node(FILTER);
    ui.press("x");
    assert_eq!(ui.filter_value(), "x");
    ui.advance(j4m_core::PAUSE);
    ui.settle();
    assert_eq!(ticked(&mut ui), Vec::<String>::new());
    ui.press("ctrl-a cmd-a backspace");
    ui.advance(j4m_core::PAUSE);
    ui.settle();
    ui.pointer_click_id(&row_of(&mix.keys[4]));
    assert_eq!(ui.pane_key().as_deref(), Some(mix.keys[4].as_str()));
    held.release();
}

#[gpui::test]
fn the_bar_counts_offers_move_and_clear_and_belongs_to_the_backlog(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let three = [&mix.keys[0], &mix.keys[2], &mix.keys[6]];
    assert!(!ui.has(BAR));

    tick_all(&mut ui, &three);
    assert_eq!(bar(&mut ui).as_deref(), Some("3 selected"));
    tick(&mut ui, three[0]);
    assert_eq!(bar(&mut ui).as_deref(), Some("2 selected"));
    tick(&mut ui, three[1]);
    tick(&mut ui, three[2]);
    assert!(!ui.has(BAR));

    for clear in ["button", "escape"] {
        tick_all(&mut ui, &three);
        assert_eq!(bar(&mut ui).as_deref(), Some("3 selected"));
        if clear == "button" {
            ui.pointer_click_id(CLEAR);
        } else {
            ui.press("escape");
        }
        assert!(!ui.has(BAR), "{clear}");
        assert_eq!(ticked(&mut ui), Vec::<String>::new(), "{clear}");
        for key in three {
            assert!(!ui.node(&row_of(key)).selected, "{clear} {key}");
        }
    }

    tick_all(&mut ui, &three);
    ui.click("board-tab-board");
    assert!(!ui.has(BAR));
    ui.press("m");
    assert!(!menu_open(&mut ui));
    ui.press("escape");
    ui.show_backlog();
    assert_eq!(bar(&mut ui).as_deref(), Some("3 selected"));
    assert_eq!(calls_sent_writes(&ui), 0);
}

fn calls_sent_writes(ui: &Ui<'_>) -> usize {
    calls_sent(ui)
        .into_iter()
        .filter(|call| matches!(call, Call::MoveToSprint | Call::MoveToBacklog))
        .count()
}

#[gpui::test]
fn a_drag_of_a_selected_row_carries_the_selection_and_its_count(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let three = held_by(&mix, &[0, 2, 6]);
    tick_all(&mut ui, &three.iter().collect::<Vec<_>>());

    ui.drag_start(&row_of(&mix.keys[1]));
    assert!(ui.shown("row-drag-preview"));
    assert!(!ui.has("row-drag-count"));
    ui.press("escape");
    ui.release_over(SPRINT_15);
    let alone = hold_move(&fake, &held_by(&mix, &[1]));
    ui.drag_row(&mix.keys[1], SPRINT_16);
    assert_eq!(sent_targets(&fake), held_by(&mix, &[1]));
    assert_eq!(bar(&mut ui).as_deref(), Some("3 selected"));
    alone.release();
    await_unmarked(&mut ui, &held_by(&mix, &[1]));
    fake.clear_requests();

    ui.drag_start(&row_of(&mix.keys[2]));
    assert_role(&mut ui, "row-drag-count", Role::Label, "3 issues");
    for section in [SPRINT_14, SPRINT_15, SPRINT_16, UNPLANNED] {
        ui.drag_over(section);
        assert_eq!(marked_sections(&mut ui), [section]);
    }
    let held = hold_move(&fake, &three);
    ui.release_over(SPRINT_15);

    marks_nothing(&mut ui);
    assert_eq!(sent_targets(&fake), [move_target(&three)]);
    assert!(!ui.has(BAR));
    focus_is(&mut ui, &row_of(&mix.keys[0]));
    held.release();
    await_unmarked(&mut ui, &three);
}

#[gpui::test]
fn a_drop_where_every_dragged_issue_already_is_sends_nothing(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    tick_all(&mut ui, &[&mix.keys[1], &mix.keys[2]]);

    ui.drag_start(&row_of(&mix.keys[1]));
    ui.drag_over(SPRINT_14);
    marks_nothing(&mut ui);
    ui.release_over(SPRINT_14);
    ui.drag_start(&row_of(&mix.keys[1]));
    ui.drag_over(FOOTER);
    marks_nothing(&mut ui);
    ui.release_over(FOOTER);

    assert!(!ui.dragging());
    assert_eq!(calls_sent(&ui), []);
    assert_eq!(bar(&mut ui).as_deref(), Some("2 selected"));
}

#[gpui::test]
fn a_drag_of_the_only_selected_row_shows_no_issue_count(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    tick_all(&mut ui, &[&mix.keys[6]]);

    ui.drag_start(&row_of(&mix.keys[6]));

    assert!(ui.shown("row-drag-preview"));
    assert!(!ui.has("row-drag-count"));
}

#[gpui::test]
fn a_move_from_the_bar_focuses_the_first_moved_row_or_the_collapsed_header(
    cx: &mut TestAppContext,
) {
    for collapsed in [false, true] {
        let (fake, mix) = mix_world();
        let mut ui = opened(cx, &fake);
        if collapsed {
            ui.click(SPRINT_15);
        }
        let three = held_by(&mix, &[0, 2, 6]);
        tick_all(&mut ui, &three.iter().collect::<Vec<_>>());
        let held = hold_move(&fake, &three);
        let landed = if collapsed {
            SPRINT_15.to_owned()
        } else {
            row_of(&mix.keys[0])
        };

        choose_from_bar(&mut ui, "sprint-15");

        assert!(!menu_open(&mut ui));
        focus_is(&mut ui, &landed);
        held.release();
        await_that(&mut ui, "the confirmation", |ui| ui.message().is_some());
        focus_is(&mut ui, &landed);
        drop(ui);
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Watching {
    TheMovedRow,
    ACollapsedSource,
    TheFilter,
}

#[gpui::test]
fn a_refused_move_returns_focus_only_to_someone_still_on_it(cx: &mut TestAppContext) {
    for watching in [
        Watching::TheMovedRow,
        Watching::ACollapsedSource,
        Watching::TheFilter,
    ] {
        let (fake, mix) = mix_world();
        let mut ui = opened(cx, &fake);
        let moving = held_by(&mix, &[0, 2]);
        tick_all(&mut ui, &moving.iter().collect::<Vec<_>>());
        fake.refuse_next_on(Call::MoveToSprint, &move_target(&moving), 404);
        let held = hold_move(&fake, &moving);
        choose_from_bar(&mut ui, "sprint-15");
        focus_is(&mut ui, &row_of(&moving[0]));
        match watching {
            Watching::TheMovedRow => ui.focus_node(&row_of(&moving[1])),
            Watching::ACollapsedSource => send(
                &mut ui,
                BoardIntent::ToggleSection {
                    section: SectionKey::Sprint(14),
                },
            ),
            Watching::TheFilter => ui.focus_node(FILTER),
        }

        held.release();
        await_that(&mut ui, "the refusal", |ui| ui.message().is_some());

        let landed = match watching {
            Watching::TheMovedRow => row_of(&moving[0]),
            Watching::ACollapsedSource => SPRINT_14.to_owned(),
            Watching::TheFilter => FILTER.to_owned(),
        };
        focus_is(&mut ui, &landed);
        drop(ui);
    }
}

#[gpui::test]
fn the_returned_rows_work_at_once_and_a_new_move_clears_the_failure(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let moving = held_by(&mix, &[0, 2]);
    tick_all(&mut ui, &moving.iter().collect::<Vec<_>>());
    fake.refuse_next_on(Call::MoveToSprint, &move_target(&moving), 404);
    choose_from_bar(&mut ui, "sprint-15");
    await_that(&mut ui, "the refusal", |ui| ui.message().is_some());

    assert_eq!(ticked(&mut ui), moving);
    for key in &moving {
        assert!(!ui.node(&move_button(key)).disabled);
    }
    ui.focus_node(&row_of(&moving[0]));
    ui.press("m");
    assert_eq!(ui.label("move-menu-title"), "Move 2 issues to");
    ui.press("escape");
    ui.pointer_click_id(&move_button(&moving[1]));
    assert_eq!(ui.label("move-menu-title"), "Move 2 issues to");
    ui.press("escape");
    let held = hold_move(&fake, &moving);
    ui.drag_row(&moving[0], SPRINT_16);

    assert_eq!(ui.message(), None);
    held.release();
    await_unmarked(&mut ui, &moving);
}

#[gpui::test]
fn focus_stays_on_its_row_after_escape_and_clear(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let three = [&mix.keys[0], &mix.keys[2], &mix.keys[6]];
    let at = row_of(&mix.keys[2]);

    tick_all(&mut ui, &three);
    ui.focus_node(&at);
    ui.press("escape");
    assert!(!ui.has(BAR));
    focus_is(&mut ui, &at);

    tick_all(&mut ui, &three);
    ui.focus_node(&at);
    ui.pointer_click_id(CLEAR);
    assert!(!ui.has(BAR));
    focus_is(&mut ui, &at);

    for key in ["enter", "space"] {
        tick_all(&mut ui, &three);
        ui.focus_node(&at);
        ui.focus_node(CLEAR);
        ui.activate(key);
        assert!(!ui.has(BAR), "{key}");
        focus_is(&mut ui, &at);
    }

    tick_all(&mut ui, &three);
    ui.focus_node(&at);
    ui.focus_node(CLEAR);
    ui.press("escape");
    assert!(!ui.has(BAR));
    focus_is(&mut ui, &at);
}

#[gpui::test]
fn escape_closes_the_innermost_open_thing_before_it_clears(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    tick_all(&mut ui, &[&mix.keys[0], &mix.keys[6]]);
    let kept = |ui: &mut Ui<'_>| assert_eq!(bar(ui).as_deref(), Some("2 selected"));

    ui.pointer_click_id(MOVE);
    assert!(menu_open(&mut ui));
    ui.press("escape");
    assert!(!menu_open(&mut ui));
    kept(&mut ui);
    focus_is(&mut ui, MOVE);

    ui.pointer_click_id(&row_of(&mix.keys[2]));
    assert!(ui.pane_key().is_some());
    ui.press("escape");
    assert!(ui.pane_key().is_none());
    kept(&mut ui);

    ui.drag_start(&row_of(&mix.keys[0]));
    ui.press("escape");
    assert!(!ui.dragging());
    ui.release_over(SPRINT_16);
    kept(&mut ui);

    ui.click("issues-assignee");
    ui.settle();
    ui.focus_node("issues-assignee-find");
    ui.press("escape");
    assert!(!ui.has("issues-assignee-options"));
    kept(&mut ui);

    ui.focus_node(SPRINT_16);
    ui.press("c");
    assert!(ui.has("create-dialog"));
    ui.press("escape");
    assert!(!ui.has("create-dialog"));
    kept(&mut ui);

    ui.tab_to("backlog-count");
    assert!(ui.has("backlog-count-jql"));
    ui.press("escape");
    assert!(!ui.has("backlog-count-jql"));
    kept(&mut ui);

    ui.focus_node(FILTER);
    ui.press("escape");
    kept(&mut ui);

    ui.press("escape");
    assert!(!ui.has(BAR));
    assert_eq!(calls_sent_writes(&ui), 0);
}

#[gpui::test]
fn m_with_a_selection_opens_its_menu_from_anywhere_but_a_field_pane_or_menu(
    cx: &mut TestAppContext,
) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    tick_all(&mut ui, &[&mix.keys[0], &mix.keys[6]]);

    for control in [
        row_of(&mix.keys[4]),
        row_of(&mix.keys[1]),
        SPRINT_16.to_owned(),
        "backlog".to_owned(),
    ] {
        ui.focus_node(&control);
        ui.press("m");
        assert_eq!(ui.label("move-menu-title"), "Move 2 issues to", "{control}");
        focus_is(&mut ui, &item("sprint-14"));
        ui.press("m");
        assert!(menu_open(&mut ui));
        ui.press("escape");
        assert!(!menu_open(&mut ui));
        focus_is(&mut ui, &control);
    }

    ui.click("issues-assignee");
    ui.settle();
    ui.focus_node("issues-assignee-find");
    ui.press("m");
    assert!(!menu_open(&mut ui));
    ui.press("escape");
    ui.focus_node(SPRINT_16);
    ui.press("c");
    assert!(ui.has("create-dialog"));
    ui.press("m");
    assert!(!menu_open(&mut ui));
    ui.press("escape");
    assert!(!ui.has("create-dialog"));

    ui.focus_node(FILTER);
    ui.press("m");
    assert!(!menu_open(&mut ui));
    ui.press("ctrl-a cmd-a backspace");
    ui.advance(j4m_core::PAUSE);
    ui.settle();
    tick_all(&mut ui, &[&mix.keys[0], &mix.keys[6]]);
    ui.pointer_click_id(&row_of(&mix.keys[2]));
    await_that(&mut ui, "the pane", |ui| ui.has("pane-close"));
    ui.focus_node("pane-close");
    ui.press("m");
    assert!(!menu_open(&mut ui));
    assert_eq!(calls_sent_writes(&ui), 0);
}

#[gpui::test]
fn the_selection_menu_opens_over_the_bar_or_under_the_row_that_asked(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    tick_all(&mut ui, &[&mix.keys[0], &mix.keys[6]]);

    ui.pointer_click_id(MOVE);
    let button = ui.bounds(MOVE);
    let menu = ui.bounds("move-menu");
    assert!(menu.bottom() <= button.top(), "{menu:?} {button:?}");
    assert!(
        button.top() - menu.bottom() <= gpui::px(60.),
        "{menu:?} {button:?}"
    );
    assert!(menu.left() >= button.left(), "{menu:?} {button:?}");
    ui.press("escape");

    ui.pointer_click_id(&move_button(&mix.keys[6]));
    let button = ui.bounds(&move_button(&mix.keys[6]));
    let menu = ui.bounds("move-menu");
    assert!(menu.top() >= button.bottom(), "{menu:?} {button:?}");
    assert!(
        menu.top() - button.bottom() <= gpui::px(60.),
        "{menu:?} {button:?}"
    );
    ui.press("escape");
    focus_is(&mut ui, &move_button(&mix.keys[6]));
}

#[gpui::test]
fn the_window_stays_responsive_through_three_held_batches(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let keys = unplanned_cap(&fake, 1_250);
    let mut ui = opened(cx, &fake);
    let batches: Vec<Vec<String>> = keys[..120].chunks(50).map(<[String]>::to_vec).collect();
    let holds: Vec<Held> = batches
        .iter()
        .map(|batch| hold_move(&fake, batch))
        .collect();
    send(
        &mut ui,
        BoardIntent::ToggleSelect {
            key: keys[0].clone(),
        },
    );
    send(
        &mut ui,
        BoardIntent::RangeSelect {
            key: keys[119].clone(),
        },
    );

    choose_from_bar(&mut ui, "sprint-16");

    let targets: Vec<String> = batches.iter().map(|batch| move_target(batch)).collect();
    for (at, held) in holds.into_iter().enumerate() {
        await_that(&mut ui, "the next call", |_| {
            sent_targets(&fake).len() == at + 1
        });
        ui.wheel("backlog-sections", 0., 200.);
        ui.wheel("backlog-sections", 0., -2_000_000.);
        ui.click(SPRINT_14);
        assert_eq!(ui.node(SPRINT_14).expanded, Some(at % 2 == 1));
        ui.click("board-tab-board");
        assert!(!ui.has("backlog"));
        ui.click(&view_id("CASE", ViewKind::Issues));
        assert!(!ui.has("backlog"));
        ui.show_board("CASE");
        ui.show_backlog();
        assert!(ui.has("backlog"));
        assert_eq!(sent_targets(&fake), targets[..=at]);
        held.release();
    }
    await_that(&mut ui, "the confirmation", |ui| {
        ui.message().as_deref() == Some("Moved 120 issues to Sprint 16")
    });
}

#[gpui::test]
fn every_new_control_is_named_once_and_works_from_the_keyboard(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let (first, second) = (&mix.keys[0], &mix.keys[6]);

    ui.tab_to(&check(first));
    ui.activate("space");
    ui.tab_to(&check(second));
    ui.activate("space");

    assert_role(&mut ui, BAR, Role::Region, "Selected issues");
    assert_role(&mut ui, COUNT, Role::Status, "2 selected");
    assert_role(&mut ui, MOVE, Role::Button, "Move the selected issues to");
    assert_role(&mut ui, CLEAR, Role::Button, "Clear");
    assert_eq!(ui.node(CLEAR).shortcut.as_deref(), Some("Esc"));
    assert_eq!(ui.node(&check(first)).toggled, Some(true));
    ui.drag_start(&row_of(first));
    assert_role(&mut ui, "row-drag-count", Role::Label, "2 issues");
    ui.assert_unique_ids();
    ui.press("escape");
    ui.release_over(SPRINT_14);
    fake.clear_requests();

    ui.tab_to(MOVE);
    ui.activate("enter");
    focus_is(&mut ui, &item("sprint-14"));
    ui.assert_unique_ids();
    ui.press("down");
    let moving = [first.clone(), second.clone()];
    let held = hold_move(&fake, &moving);
    ui.activate("enter");

    assert_eq!(sent_targets(&fake), [move_target(&moving)]);
    focus_is(&mut ui, &row_of(first));
    held.release();
    await_unmarked(&mut ui, &moving);
}
