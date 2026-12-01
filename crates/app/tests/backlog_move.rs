#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{Pixels, Point, Role, TestAppContext, point, px};
use j4m_app::a11y::query;
use j4m_app::strings;
use j4m_app::views::sidebar::view_id;
use j4m_core::snapshot::{BoardIntent, SectionKey, ViewKind};
use j4m_core::{Intent, copy};
use jira_api::fake::scenarios::{
    BacklogMix, BacklogShape, add_issue, backlog_shape, cap_issues, in_sprint,
};
use jira_api::fake::{Call, FakeJira, Held, SprintDef};
use support::board::{
    SPRINT_14, SPRINT_15, SPRINT_16, UNPLANNED, await_backlog, await_loaded, await_that,
    calls_sent, hold_section_reads, mix_world, replay, row_of, section_counts,
    signed_in_to_backlog, signed_in_to_board, tab_label,
};
use support::epics::{assert_role, focus_is};
use support::{Ui, none, screen_field, value_button};

mod support;

const SIGN_IN_TOAST: Duration = Duration::from_secs(5);
const FILTER: &str = "board-filter-text";

fn opened<'c>(cx: &'c mut TestAppContext, fake: &FakeJira) -> Ui<'c> {
    let mut ui = signed_in_to_backlog(cx, fake, "CASE");
    ui.advance(SIGN_IN_TOAST);
    fake.clear_requests();
    ui
}

fn move_button(key: &str) -> String {
    format!("backlog-row-{key}-move")
}

fn item(key: &str, to: &str) -> String {
    format!("move-menu-{key}-{to}")
}

fn menu_open(ui: &mut Ui<'_>) -> bool {
    ui.has("move-menu")
}

fn settled(ui: &mut Ui<'_>, key: &str) {
    await_that(ui, "the end of the move", |ui| !ui.row_saving(key));
}

fn counts(ui: &mut Ui<'_>, section: &str) -> [String; 4] {
    section_counts(ui, section)
}

fn tally(held: [&str; 4]) -> [String; 4] {
    held.map(str::to_owned)
}

fn send(ui: &mut Ui<'_>, intent: BoardIntent) {
    ui.rig.handle.send(Intent::Board(intent));
    ui.settle();
}

fn toggle(ui: &mut Ui<'_>, section: SectionKey) {
    send(ui, BoardIntent::ToggleSection { section });
}

fn move_with_keys(ui: &mut Ui<'_>, key: &str, steps: usize) {
    ui.focus_node(&row_of(key));
    ui.press("m");
    for _ in 0..steps {
        ui.press("down");
    }
    ui.activate("enter");
}

fn marked_sections(ui: &mut Ui<'_>) -> Vec<&'static str> {
    [SPRINT_14, SPRINT_15, SPRINT_16, UNPLANNED]
        .into_iter()
        .filter(|section| ui.has(section) && ui.section_marked(section))
        .collect()
}

fn marks_nothing(ui: &mut Ui<'_>) {
    assert_eq!(ui.marked_slots(), Vec::<usize>::new());
    assert_eq!(marked_sections(ui), Vec::<&str>::new());
}

#[gpui::test]
fn move_to_opens_the_menu_and_a_click_on_an_item_moves_the_row(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let key = &mix.keys[6];
    assert_role(
        &mut ui,
        &move_button(key),
        Role::Button,
        &format!("Move to, {key}"),
    );

    ui.pointer_click_id(&move_button(key));

    assert_eq!(ui.label("move-menu-title"), format!("Move {key} to"));
    assert_eq!(
        ui.move_menu_items(),
        [
            "Sprint 14, active, on the board",
            "Sprint 15, Nov 30 to Dec 12",
            "Sprint 16, No dates yet",
        ]
    );
    assert_role(&mut ui, "move-menu", Role::Menu, &format!("Move {key} to"));
    focus_is(&mut ui, &item(key, "sprint-14"));

    let held = fake.hold_on(Call::MoveToSprint, key);
    ui.pointer_click_id(&item(key, "sprint-15"));

    assert!(!menu_open(&mut ui));
    assert_eq!(
        ui.row_in(SPRINT_15),
        [&mix.keys[5], &mix.working, key].map(String::as_str)
    );
    assert_role(
        &mut ui,
        &format!("backlog-row-{key}-saving"),
        Role::Status,
        strings::SAVING,
    );
    assert!(ui.label(&row_of(key)).ends_with(", saving"));
    assert!(ui.node(&move_button(key)).disabled);
    assert!(ui.pane_key().is_none());
    assert_eq!(calls_sent(&ui), [Call::MoveToSprint]);
    held.release();
    settled(&mut ui, key);
    assert!(!ui.label(&row_of(key)).ends_with(", saving"));
    assert_eq!(ui.message(), Some(format!("{key} moved to Sprint 15")));
    assert_role(&mut ui, "message-dismiss", Role::Button, strings::DISMISS);
}

#[gpui::test]
fn the_menu_opens_under_the_control_that_opened_it(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let key = &mix.keys[2];
    let beside = |edge: Pixels, other: Pixels| (edge - other).abs() <= px(24.);

    ui.pointer_click_id(&move_button(key));

    let button = ui.bounds(&move_button(key));
    let menu = ui.bounds("move-menu");
    assert!(beside(menu.right(), button.right()), "{menu:?} {button:?}");
    assert!(menu.top() >= button.bottom(), "{menu:?} {button:?}");
    assert!(
        menu.top() - button.bottom() <= px(60.),
        "{menu:?} {button:?}"
    );

    ui.press("escape");
    ui.focus_node(&row_of(key));
    ui.press("m");

    let row = ui.bounds(&row_of(key));
    let menu = ui.bounds("move-menu");
    assert!(beside(menu.left(), row.left()), "{menu:?} {row:?}");
    assert!(menu.top() >= row.bottom(), "{menu:?} {row:?}");
    assert!(menu.top() - row.bottom() <= px(60.), "{menu:?} {row:?}");
}

fn crowded_world() -> (FakeJira, BacklogMix) {
    let (fake, mix) = mix_world();
    fake.with_world(|world| {
        for id in 17..=40 {
            world.add_sprint(SprintDef::new(id, &format!("Sprint {id}"), "future"));
        }
    });
    (fake, mix)
}

fn in_the_menus_sight(ui: &mut Ui<'_>, id: &str) -> bool {
    let window = ui.cx.update(|window, _| window.viewport_size());
    let menu = ui.bounds("move-menu");
    let item = ui.bounds(id);
    menu.top() >= px(0.)
        && menu.bottom() <= window.height
        && item.top() >= menu.top()
        && item.bottom() <= menu.bottom()
}

#[gpui::test]
fn a_menu_taller_than_the_window_keeps_the_highlighted_destination_in_sight(
    cx: &mut TestAppContext,
) {
    let (fake, mix) = crowded_world();
    let mut ui = opened(cx, &fake);
    ui.resize(1200., 360.);
    let key = &mix.keys[0];
    ui.focus_node(&row_of(key));
    ui.press("m");
    let destinations = ui.move_menu_items().len();
    assert!(!in_the_menus_sight(&mut ui, &item(key, "backlog")));

    for _ in 1..destinations {
        ui.press("down");
        let highlighted = ui.focused_id().unwrap();
        assert!(in_the_menus_sight(&mut ui, &highlighted), "{highlighted}");
    }
    focus_is(&mut ui, &item(key, "backlog"));
    ui.press("escape");
    ui.press("m");
    assert!(in_the_menus_sight(&mut ui, &item(key, "sprint-15")));
    for _ in 1..destinations {
        ui.press("down");
    }
    let held = fake.hold_on(Call::MoveToBacklog, key);
    ui.activate("enter");

    assert!(!menu_open(&mut ui));
    assert_eq!(calls_sent(&ui), [Call::MoveToBacklog]);
    held.release();
    settled(&mut ui, key);
}

#[gpui::test]
fn the_wheel_scrolls_a_tall_menu_and_a_click_chooses_its_last_destination(cx: &mut TestAppContext) {
    let (fake, mix) = crowded_world();
    let mut ui = opened(cx, &fake);
    ui.resize(1200., 360.);
    let key = &mix.keys[0];
    let last = item(key, "backlog");
    ui.pointer_click_id(&move_button(key));
    let row = ui.bounds(&row_of(key));
    assert!(!in_the_menus_sight(&mut ui, &last));

    ui.wheel("move-menu", 0., 2_000.);

    assert!(in_the_menus_sight(&mut ui, &last));
    assert_eq!(ui.bounds(&row_of(key)), row);
    let held = fake.hold_on(Call::MoveToBacklog, key);
    ui.pointer_click_id(&last);

    assert!(!menu_open(&mut ui));
    assert_eq!(calls_sent(&ui), [Call::MoveToBacklog]);
    held.release();
    settled(&mut ui, key);
}

#[gpui::test]
fn m_opens_the_menu_only_on_a_focused_movable_row(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let key = &mix.keys[6];

    ui.pointer_click_id(&row_of(&mix.keys[0]));
    ui.press("m");
    assert!(menu_open(&mut ui));
    ui.press("escape");
    fake.clear_requests();

    ui.tab_to(&row_of(key));
    ui.press("m");
    assert!(menu_open(&mut ui));
    ui.press("escape");
    assert!(!menu_open(&mut ui));

    ui.focus_node(&move_button(key));
    ui.press("m");
    assert!(menu_open(&mut ui));
    ui.press("escape");

    ui.focus_node(&row_of(key));
    ui.press("shift-m");
    assert!(menu_open(&mut ui));
    ui.press("escape");

    for keys in ["ctrl-m", "alt-m"] {
        ui.focus_node(&row_of(key));
        ui.press(keys);
        assert!(!menu_open(&mut ui), "{keys}");
    }
    for control in [row_of(&mix.keys[4]), "backlog".to_owned()] {
        ui.focus_node(&control);
        ui.press("m");
        assert!(!menu_open(&mut ui), "{control}");
    }
    ui.focus_node(FILTER);
    ui.press("m");
    assert!(!menu_open(&mut ui));
    assert_eq!(calls_sent(&ui), []);
}

#[gpui::test]
fn the_menu_works_from_the_keyboard_alone_and_returns_focus_to_its_opener(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let key = &mix.keys[6];

    ui.tab_to(&row_of(key));
    ui.press("m");
    focus_is(&mut ui, &item(key, "sprint-14"));
    ui.press("up");
    focus_is(&mut ui, &item(key, "sprint-14"));
    ui.press("down");
    focus_is(&mut ui, &item(key, "sprint-15"));
    ui.press("up");
    focus_is(&mut ui, &item(key, "sprint-14"));
    ui.press("escape");
    assert!(!menu_open(&mut ui));
    focus_is(&mut ui, &row_of(key));

    for leave in ["escape", "tab", "shift-tab"] {
        ui.tab_to(&move_button(key));
        ui.activate("enter");
        focus_is(&mut ui, &item(key, "sprint-14"));
        ui.press(leave);
        assert!(!menu_open(&mut ui), "{leave}");
        focus_is(&mut ui, &move_button(key));
    }
    ui.focus_node(&row_of(key));
    ui.press("m");
    ui.press("tab");
    focus_is(&mut ui, &row_of(key));
    assert!(ui.pane_key().is_none());
    assert_eq!(calls_sent(&ui), []);

    move_with_keys(&mut ui, key, 2);
    settled(&mut ui, key);

    assert!(ui.row_in(SPRINT_16).contains(key));
    focus_is(&mut ui, &row_of(key));
    assert_eq!(
        calls_sent(&ui)
            .iter()
            .filter(|call| **call == Call::MoveToSprint)
            .count(),
        1
    );
    assert!(ui.pane_key().is_none());
}

#[gpui::test]
fn a_click_outside_the_menu_closes_it_and_does_nothing_else(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let key = &mix.keys[6];

    ui.pointer_click_id(&move_button(key));
    ui.pointer_click_id(&format!("{}-priority", row_of(&mix.keys[0])));

    assert!(!menu_open(&mut ui));
    assert!(ui.pane_key().is_none());
    assert_eq!(calls_sent(&ui), []);
    focus_is(&mut ui, &move_button(key));

    ui.focus_node(&row_of(key));
    ui.press("m");
    ui.pointer_click_id(SPRINT_14);

    assert!(!menu_open(&mut ui));
    assert_eq!(ui.node(SPRINT_14).expanded, Some(true));
    focus_is(&mut ui, &row_of(key));
    assert_eq!(calls_sent(&ui), []);
}

#[gpui::test]
fn a_drag_marks_the_whole_destination_section_and_clears(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let key = &mix.keys[6];
    let plain = ui.label(SPRINT_15);
    marks_nothing(&mut ui);

    ui.drag_start(&row_of(key));
    assert!(ui.dragging());
    assert!(ui.shown("row-drag-preview"));
    ui.drag_over(&row_of(&mix.working));

    assert_eq!(ui.label(SPRINT_15), format!("{plain}, drop target"));
    assert_eq!(ui.marked_slots().len(), 3);
    for other in [SPRINT_14, SPRINT_16, UNPLANNED] {
        assert!(!ui.section_marked(other), "{other}");
    }

    ui.drag_over(UNPLANNED);
    marks_nothing(&mut ui);
    ui.drag_over("board-tab-board");
    marks_nothing(&mut ui);
    ui.drag_over(SPRINT_15);
    assert_eq!(ui.marked_slots().len(), 3);

    ui.press("escape");

    assert!(!ui.dragging());
    marks_nothing(&mut ui);
    ui.release_over(SPRINT_15);
    assert_eq!(calls_sent(&ui), []);
}

#[gpui::test]
fn a_drop_on_a_destination_moves_and_a_drop_elsewhere_sends_nothing(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let key = &mix.keys[6];

    ui.drag_row(&mix.keys[5], SPRINT_15);
    ui.drag_row(key, "board-tab-board");
    assert!(!ui.dragging());
    marks_nothing(&mut ui);
    assert_eq!(calls_sent(&ui), []);

    let held = fake.hold_on(Call::MoveToSprint, key);
    ui.drag_row(key, SPRINT_16);

    marks_nothing(&mut ui);
    assert!(!ui.dragging());
    assert_eq!(ui.row_in(SPRINT_16), [key.as_str()]);
    assert!(ui.row_saving(key));
    assert!(ui.pane_key().is_none());
    focus_is(&mut ui, &row_of(key));
    assert_eq!(calls_sent(&ui), [Call::MoveToSprint]);
    held.release();
    settled(&mut ui, key);
}

fn scroll_under_the_pointer(ui: &mut Ui<'_>, at: Point<Pixels>, to: &str) {
    let down = ui.bounds(to).center().y - at.y;
    ui.wheel_at(at, 0., down.into());
    let drawn = ui.bounds(to);
    assert!(drawn.contains(&at), "{to} at {drawn:?} is not under {at:?}");
}

fn drag_to_a_point(ui: &mut Ui<'_>, key: &str, over: &str) -> Point<Pixels> {
    ui.drag_start(&row_of(key));
    ui.drag_over(over);
    ui.bounds(over).center()
}

#[gpui::test]
fn a_wheel_scroll_under_a_still_pointer_moves_the_mark_and_the_drop(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    ui.resize(1200., 560.);
    let key = &mix.keys[0];
    let at = drag_to_a_point(&mut ui, key, &row_of(&mix.keys[3]));
    marks_nothing(&mut ui);

    scroll_under_the_pointer(&mut ui, at, SPRINT_15);
    assert_eq!(marked_sections(&mut ui), [SPRINT_15]);
    assert_ne!(ui.marked_slots(), Vec::<usize>::new());

    scroll_under_the_pointer(&mut ui, at, SPRINT_16);
    assert_eq!(marked_sections(&mut ui), [SPRINT_16]);

    let held = fake.hold_on(Call::MoveToSprint, key);
    ui.release_at(at);

    marks_nothing(&mut ui);
    assert_eq!(ui.row_in(SPRINT_16), [key.as_str()]);
    assert_eq!(calls_sent(&ui), [Call::MoveToSprint]);
    held.release();
    settled(&mut ui, key);
}

#[gpui::test]
fn a_drop_after_scrolling_the_own_section_under_the_pointer_sends_nothing(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    ui.resize(1200., 560.);
    ui.wheel("backlog-sections", 0., 120.);
    let at = drag_to_a_point(&mut ui, &mix.keys[2], SPRINT_15);
    assert_eq!(marked_sections(&mut ui), [SPRINT_15]);

    scroll_under_the_pointer(&mut ui, at, &row_of(&mix.keys[3]));

    marks_nothing(&mut ui);
    ui.release_at(at);
    assert!(!ui.dragging());
    assert_eq!(calls_sent(&ui), []);
}

#[gpui::test]
fn a_drop_after_scrolling_no_section_under_the_pointer_sends_nothing(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    ui.resize(1200., 560.);
    let at = drag_to_a_point(&mut ui, &mix.keys[0], &row_of(&mix.keys[5]));
    assert_eq!(marked_sections(&mut ui), [SPRINT_15]);

    for _ in 0..2 {
        ui.wheel_at(at, 0., 2_000.);
    }

    let note = ui.bounds("backlog-note");
    assert!(
        note.top() <= at.y && at.y < note.bottom(),
        "{note:?} {at:?}"
    );
    marks_nothing(&mut ui);
    ui.release_at(at);
    assert!(!ui.dragging());
    assert_eq!(calls_sent(&ui), []);
}

#[gpui::test]
fn a_refresh_that_reflows_the_sections_mid_drag_moves_the_mark(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let key = &mix.keys[5];
    let at = drag_to_a_point(&mut ui, key, SPRINT_16);
    assert_eq!(marked_sections(&mut ui), [SPRINT_16]);
    let payload = serde_json::json!({ "issues": &mix.keys[..3] });
    fake.with_world(|world| drop(world.move_to_backlog(&payload)));

    ui.rig.handle.send(Intent::Refresh);
    await_backlog(&mut ui);

    assert!(ui.dragging());
    let row = ui.bounds(&row_of(&mix.keys[0]));
    assert!(row.contains(&at), "{row:?} {at:?}");
    assert_eq!(ui.row_in(UNPLANNED)[0], mix.keys[0]);
    assert_eq!(marked_sections(&mut ui), [UNPLANNED]);
    fake.clear_requests();
    let held = fake.hold_on(Call::MoveToBacklog, key);
    ui.release_at(at);

    assert_eq!(calls_sent(&ui), [Call::MoveToBacklog]);
    held.release();
    settled(&mut ui, key);
}

#[gpui::test]
fn the_drag_preview_is_under_the_pointer_wherever_the_row_was_grabbed(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let key = &mix.keys[0];
    let row = ui.bounds(&row_of(key));
    let (left, right) = (row.left() + px(3.), row.right() - px(3.));
    let (top, bottom) = (row.top() + px(3.), row.bottom() - px(3.));

    for (grab, inward) in [
        (point(left, top), px(6.)),
        (point(left, bottom), px(6.)),
        (point(right, top), px(-6.)),
        (point(right, bottom), px(-6.)),
        (row.center(), px(6.)),
    ] {
        ui.drag_from(grab, grab + point(inward, px(0.)));
        assert!(ui.dragging(), "{grab:?}");
        for at in [grab + point(inward, px(0.)), ui.bounds(SPRINT_15).center()] {
            ui.drag_to(at);

            let preview = ui.bounds("row-drag-preview");
            assert!(
                preview.contains(&at),
                "grabbed at {grab:?}: {preview:?} {at:?}"
            );
        }
        ui.press("escape");
        ui.release_over(SPRINT_14);
    }
    assert_eq!(calls_sent(&ui), []);
}

#[gpui::test]
fn a_saving_row_has_move_to_disabled_no_drag_and_no_m(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let key = &mix.keys[6];
    let held = fake.hold_on(Call::MoveToSprint, key);
    move_with_keys(&mut ui, key, 1);

    ui.pointer_click_id(&move_button(key));
    assert!(!menu_open(&mut ui));
    ui.focus_node(&row_of(key));
    ui.press("m");
    assert!(!menu_open(&mut ui));
    ui.drag_start(&row_of(key));
    assert!(!ui.dragging());
    ui.release_over(SPRINT_16);

    assert_eq!(calls_sent(&ui), [Call::MoveToSprint]);
    held.release();
    settled(&mut ui, key);
}

#[gpui::test]
fn a_row_that_starts_saving_while_dragged_ends_its_drag(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let key = &mix.keys[6];
    let held = fake.hold_on(Call::MoveToSprint, key);
    ui.drag_start(&row_of(key));
    assert!(ui.dragging());

    send(
        &mut ui,
        BoardIntent::MoveRow {
            key: key.clone(),
            to: SectionKey::Sprint(15),
        },
    );

    assert!(!ui.dragging());
    held.release();
    settled(&mut ui, key);
}

#[gpui::test]
fn a_done_row_shows_no_move_to_and_does_not_drag(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let done = &mix.keys[4];

    none(ui.find(&move_button(done)));
    ui.drag_start(&row_of(done));
    assert!(!ui.dragging());
    ui.release_over(SPRINT_16);

    assert_eq!(calls_sent(&ui), []);
}

#[gpui::test]
fn a_backlog_with_no_destination_shows_no_move_to_and_marks_nothing(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    backlog_shape(&fake, &mix, BacklogShape::Neither);
    let mut ui = opened(cx, &fake);
    let keys = ui.row_in(UNPLANNED);
    assert_ne!(keys, Vec::<String>::new());

    for key in &keys {
        none(ui.find(&move_button(key)));
    }
    ui.drag_start(&row_of(&keys[0]));
    assert!(!ui.dragging());
    ui.release_over(UNPLANNED);
    ui.focus_node(&row_of(&keys[0]));
    ui.press("m");

    assert!(!menu_open(&mut ui));
    assert_eq!(ui.marked_slots(), Vec::<usize>::new());
    assert_eq!(calls_sent(&ui), []);
}

#[gpui::test]
fn a_refused_move_returns_in_one_frame_with_its_toast(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let key = &mix.keys[6];
    let before = [counts(&mut ui, SPRINT_15), counts(&mut ui, UNPLANNED)];
    let tab = tab_label(&mut ui);
    fake.refuse_next_on(Call::MoveToSprint, key, 404);
    let held = fake.hold_on(Call::MoveToSprint, key);
    move_with_keys(&mut ui, key, 1);
    assert_eq!(
        counts(&mut ui, SPRINT_15),
        tally(["2", "1", "0", "3 issues"])
    );
    assert_eq!(tab_label(&mut ui), "Backlog, 0");

    let snapshots = ui.rig.handle.snapshots();
    held.release();
    ui.rig.quiet();
    let mut returned = false;
    replay(&mut ui, &snapshots, |ui| {
        if ui.row_saving(key) {
            return;
        }
        returned = true;
        assert_eq!(ui.row_in(UNPLANNED), [key.as_str()]);
        assert_eq!([counts(ui, SPRINT_15), counts(ui, UNPLANNED)], before);
        assert_eq!(tab_label(ui), tab);
        assert_eq!(
            ui.message(),
            Some(format!(
                "1 issue did not move. {key} is back in {}.",
                copy::BACKLOG
            ))
        );
    });

    assert!(returned);
}

#[gpui::test]
fn focus_follows_the_moved_row_into_its_destination_and_back(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let key = &mix.keys[6];
    fake.refuse_next_on(Call::MoveToSprint, key, 404);
    let held = fake.hold_on(Call::MoveToSprint, key);

    move_with_keys(&mut ui, key, 1);

    assert!(ui.row_in(SPRINT_15).contains(key));
    focus_is(&mut ui, &row_of(key));
    held.release();
    settled(&mut ui, key);
    assert_eq!(ui.row_in(UNPLANNED), [key.as_str()]);
    focus_is(&mut ui, &row_of(key));
    ui.press("tab");
    focus_is(&mut ui, &move_button(key));
}

#[gpui::test]
fn focus_goes_to_a_collapsed_destination_and_back_to_the_returned_row(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let key = &mix.keys[6];
    toggle(&mut ui, SectionKey::Sprint(15));
    fake.refuse_next_on(Call::MoveToSprint, key, 404);
    let held = fake.hold_on(Call::MoveToSprint, key);

    move_with_keys(&mut ui, key, 1);

    none(ui.find(&row_of(key)));
    focus_is(&mut ui, SPRINT_15);
    held.release();
    await_that(&mut ui, "the returned row", |ui| ui.has(&row_of(key)));
    focus_is(&mut ui, &row_of(key));
}

#[gpui::test]
fn focus_goes_to_a_collapsed_former_header_when_the_move_fails(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let key = &mix.keys[6];
    toggle(&mut ui, SectionKey::Sprint(15));
    fake.refuse_next_on(Call::MoveToSprint, key, 404);
    let held = fake.hold_on(Call::MoveToSprint, key);
    move_with_keys(&mut ui, key, 1);
    toggle(&mut ui, SectionKey::Backlog);
    focus_is(&mut ui, SPRINT_15);

    held.release();
    await_that(&mut ui, "the failure toast", |ui| ui.message().is_some());

    focus_is(&mut ui, UNPLANNED);
    ui.activate("enter");
    assert!(ui.has(&row_of(key)));
    focus_is(&mut ui, UNPLANNED);
}

#[gpui::test]
fn focus_moved_elsewhere_during_a_move_stays_there(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let key = &mix.keys[6];
    fake.refuse_next_on(Call::MoveToSprint, key, 404);
    let held = fake.hold_on(Call::MoveToSprint, key);
    move_with_keys(&mut ui, key, 1);
    ui.focus_node(FILTER);

    held.release();
    settled(&mut ui, key);

    focus_is(&mut ui, FILTER);
}

fn confirmed_with_the_reread_held(
    ui: &mut Ui<'_>,
    fake: &FakeJira,
    key: &str,
    steps: usize,
) -> [Held; 2] {
    let call = Call::MoveToSprint;
    let moved = [call, Call::MoveToBacklog].map(|call| fake.hold_on(call, key));
    move_with_keys(ui, key, steps);
    let reread = hold_section_reads(fake);
    for held in moved {
        held.release();
    }
    settled(ui, key);
    reread
}

fn ranked_past(rows: usize) -> (FakeJira, Vec<String>, String) {
    let (fake, _) = mix_world();
    let ahead = cap_issues(&fake, rows, Some(16));
    let key = add_issue(&fake, "CASE", "Task", "Ranked past the cap", "To Do");
    in_sprint(&fake, &key, 14);
    (fake, ahead, key)
}

fn past_the_cap() -> (FakeJira, String) {
    let (fake, _, key) = ranked_past(1_000);
    (fake, key)
}

fn dropped_to_its_destination_header(ui: &mut Ui<'_>, reread: [Held; 2], key: &str) {
    reread.into_iter().for_each(Held::release);
    await_that(ui, "the dropped row", |ui| !ui.has(&row_of(key)));
    focus_is(ui, SPRINT_16);
}

fn open_menu_from(ui: &mut Ui<'_>, key: &str, by_key: bool) -> String {
    let opener = if by_key {
        ui.focus_node(&row_of(key));
        ui.press("m");
        row_of(key)
    } else {
        ui.pointer_click_id(&move_button(key));
        move_button(key)
    };
    assert!(menu_open(ui), "{opener}");
    opener
}

#[gpui::test]
fn focus_on_a_moved_row_the_reread_drops_goes_to_the_destination_header(cx: &mut TestAppContext) {
    let (fake, key) = past_the_cap();
    let mut ui = opened(cx, &fake);
    let reread = confirmed_with_the_reread_held(&mut ui, &fake, &key, 1);
    focus_is(&mut ui, &row_of(&key));

    dropped_to_its_destination_header(&mut ui, reread, &key);
}

#[gpui::test]
fn focus_back_on_a_confirmed_row_the_reread_drops_goes_to_its_header(cx: &mut TestAppContext) {
    let (fake, key) = past_the_cap();
    let mut ui = opened(cx, &fake);
    let reread = confirmed_with_the_reread_held(&mut ui, &fake, &key, 1);
    ui.focus_node(FILTER);
    ui.focus_node(&row_of(&key));

    dropped_to_its_destination_header(&mut ui, reread, &key);
}

#[gpui::test]
fn a_menu_closed_on_a_confirmed_row_the_reread_drops_leaves_focus_to_its_header(
    cx: &mut TestAppContext,
) {
    for by_key in [true, false] {
        let (fake, key) = past_the_cap();
        let mut ui = opened(cx, &fake);
        let reread = confirmed_with_the_reread_held(&mut ui, &fake, &key, 1);
        let opener = open_menu_from(&mut ui, &key, by_key);
        ui.press("escape");
        focus_is(&mut ui, &opener);

        dropped_to_its_destination_header(&mut ui, reread, &key);
        drop(ui);
    }
}

#[gpui::test]
fn a_menu_open_on_a_row_the_reread_drops_closes_onto_its_header(cx: &mut TestAppContext) {
    for by_key in [true, false] {
        let (fake, key) = past_the_cap();
        let mut ui = opened(cx, &fake);
        let reread = confirmed_with_the_reread_held(&mut ui, &fake, &key, 1);
        let _ = open_menu_from(&mut ui, &key, by_key);

        dropped_to_its_destination_header(&mut ui, reread, &key);
        assert!(!menu_open(&mut ui), "{by_key}");
        drop(ui);
    }
}

#[gpui::test]
fn focus_on_a_row_a_pane_pick_placed_past_the_cap_goes_to_its_header(cx: &mut TestAppContext) {
    let (fake, key) = past_the_cap();
    let field = screen_field(&fake, &key, "Sprint");
    let mut ui = opened(cx, &fake);
    ui.click(&row_of(&key));
    await_that(&mut ui, "the Sprint field", |ui| {
        ui.has(&value_button(&field))
    });
    ui.focus_node(&value_button(&field));
    ui.activate("enter");
    await_that(&mut ui, "the sprint list", |ui| {
        ui.has("prop-list-option-16")
    });
    let moved = fake.hold_on(Call::MoveToSprint, &key);
    ui.click("prop-list-option-16");
    let reread = hold_section_reads(&fake);
    moved.release();
    await_that(&mut ui, "the confirmation", |ui| ui.message().is_some());
    ui.wheel("backlog-sections", 0., 100_000.);
    ui.focus_node(&row_of(&key));

    dropped_to_its_destination_header(&mut ui, reread, &key);
}

#[gpui::test]
fn a_confirmation_and_a_reread_applied_before_one_draw_land_on_the_header(cx: &mut TestAppContext) {
    let (fake, key) = past_the_cap();
    let mut ui = opened(cx, &fake);
    let moved = fake.hold_on(Call::MoveToSprint, &key);
    move_with_keys(&mut ui, &key, 1);
    focus_is(&mut ui, &row_of(&key));

    let applied = ui.before_a_draw(|_| moved.release());

    assert!(applied >= 2, "{applied} snapshots");
    none(ui.find(&row_of(&key)));
    focus_is(&mut ui, SPRINT_16);
}

#[gpui::test]
fn focus_on_a_dropped_row_no_move_placed_goes_to_the_list(cx: &mut TestAppContext) {
    let (fake, ahead, key) = ranked_past(1_001);
    let mut ui = opened(cx, &fake);
    let reread = confirmed_with_the_reread_held(&mut ui, &fake, &key, 1);
    dropped_to_its_destination_header(&mut ui, reread, &key);
    let unplaced = &ahead[0];
    ui.focus_node(&row_of(unplaced));
    fake.with_world(|world| drop(world.delete_issue(unplaced)));

    ui.rig.handle.send(Intent::Refresh);
    await_that(&mut ui, "the deleted row", |ui| !ui.has(&row_of(unplaced)));

    focus_is(&mut ui, "backlog");
}

#[gpui::test]
fn focus_moved_elsewhere_stays_when_the_reread_drops_the_moved_row(cx: &mut TestAppContext) {
    let (fake, key) = past_the_cap();
    let mut ui = opened(cx, &fake);
    let reread = confirmed_with_the_reread_held(&mut ui, &fake, &key, 1);
    ui.focus_node(FILTER);

    reread.into_iter().for_each(Held::release);
    await_that(&mut ui, "the dropped row", |ui| !ui.has(&row_of(&key)));

    focus_is(&mut ui, FILTER);
}

#[gpui::test]
fn focus_stays_on_a_moved_row_the_reread_puts_elsewhere_in_its_section(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let key = &mix.keys[1];
    let reread = confirmed_with_the_reread_held(&mut ui, &fake, key, 2);
    assert_eq!(ui.row_in(UNPLANNED), [mix.keys[6].as_str(), key]);
    focus_is(&mut ui, &row_of(key));

    reread.into_iter().for_each(Held::release);
    await_that(&mut ui, "Jira's order", |ui| {
        ui.row_in(UNPLANNED)
            .first()
            .is_some_and(|first| first == key)
    });

    focus_is(&mut ui, &row_of(key));
    ui.press("tab");
    focus_is(&mut ui, &move_button(key));
}

#[gpui::test]
fn expanding_a_destination_after_the_move_is_confirmed_keeps_focus_on_its_header(
    cx: &mut TestAppContext,
) {
    for by_click in [false, true] {
        let (fake, mix) = mix_world();
        let mut ui = opened(cx, &fake);
        let key = &mix.keys[6];
        toggle(&mut ui, SectionKey::Sprint(15));
        move_with_keys(&mut ui, key, 1);
        await_that(&mut ui, "the confirmation", |ui| ui.message().is_some());
        focus_is(&mut ui, SPRINT_15);

        if by_click {
            ui.pointer_click_id(SPRINT_15);
        } else {
            ui.activate("enter");
        }

        assert!(ui.has(&row_of(key)), "{by_click}");
        focus_is(&mut ui, SPRINT_15);
        drop(ui);
    }
}

#[gpui::test]
fn a_menu_opened_on_the_confirmed_row_returns_focus_to_its_opener(cx: &mut TestAppContext) {
    for by_key in [true, false] {
        let (fake, mix) = mix_world();
        let mut ui = opened(cx, &fake);
        let key = &mix.keys[6];
        let reread = confirmed_with_the_reread_held(&mut ui, &fake, key, 1);
        let opener = open_menu_from(&mut ui, key, by_key);

        ui.press("escape");

        assert!(!menu_open(&mut ui), "{opener}");
        focus_is(&mut ui, &opener);
        reread.into_iter().for_each(Held::release);
        await_backlog(&mut ui);
        focus_is(&mut ui, &opener);
        drop(ui);
    }
}

#[gpui::test]
fn a_frame_with_the_menu_still_open_after_a_choice_keeps_the_follow(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    let key = &mix.keys[6];
    ui.pointer_click_id(&move_button(key));

    assert!(query::click(ui.cx, &item(key, "sprint-15")));
    ui.redraw();
    assert!(menu_open(&mut ui));
    ui.settle();
    settled(&mut ui, key);

    focus_is(&mut ui, &row_of(key));
}

#[gpui::test]
fn focus_scrolls_to_a_destination_that_is_out_of_sight(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened(cx, &fake);
    ui.resize(1200., 360.);
    let key = &mix.keys[6];
    for _ in 0..40 {
        if ui.has(&row_of(key)) {
            break;
        }
        ui.wheel("backlog-sections", 0., 200.);
    }
    let held = fake.hold_on(Call::MoveToSprint, key);

    move_with_keys(&mut ui, key, 0);

    await_that(&mut ui, "focus on the moved row", |ui| {
        ui.focused_id() == Some(row_of(key))
    });
    let row = ui.bounds(&row_of(key));
    let list = ui.bounds("backlog-sections");
    assert!(
        row.top() >= list.top() && row.bottom() <= list.bottom(),
        "{row:?} in {list:?}"
    );
    held.release();
    settled(&mut ui, key);
    focus_is(&mut ui, &row_of(key));
}

#[gpui::test]
fn a_pane_pick_leaves_focus_in_the_pane(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let key = &mix.keys[6];
    let field = screen_field(&fake, key, "Sprint");
    let mut ui = opened(cx, &fake);
    ui.click(&row_of(key));
    await_that(&mut ui, "the Sprint field", |ui| {
        ui.has(&value_button(&field))
    });
    ui.tab_to(&value_button(&field));
    ui.activate("enter");
    await_that(&mut ui, "the sprint list", |ui| {
        ui.has("prop-list-option-14")
    });

    ui.press("enter");
    settled(&mut ui, key);

    assert!(ui.row_in(SPRINT_14).contains(key));
    focus_is(&mut ui, &value_button(&field));
}

#[gpui::test]
fn the_window_stays_operable_and_collapse_holds_while_a_move_saves(cx: &mut TestAppContext) {
    for status in [None, Some(500)] {
        let (fake, mix) = mix_world();
        let mut ui = opened(cx, &fake);
        let key = &mix.keys[6];
        toggle(&mut ui, SectionKey::Sprint(16));
        let line = ui.label("board-line");
        let sync = ui.label("refresh-status");
        if let Some(status) = status {
            fake.refuse_next_on(Call::MoveToSprint, key, status);
        }
        let held = fake.hold_on(Call::MoveToSprint, key);
        move_with_keys(&mut ui, key, 1);

        ui.wheel("backlog-sections", 0., 100.);
        ui.wheel("backlog-sections", 0., -100.);
        ui.click(UNPLANNED);
        assert_eq!(ui.node(UNPLANNED).expanded, Some(false));
        ui.click(&view_id("CASE", ViewKind::Issues));
        await_that(&mut ui, "the Issues view", |ui| !ui.has("backlog-sections"));
        ui.click(&view_id("CASE", ViewKind::Board));
        ui.click("board-tab-board");
        await_loaded(&mut ui);
        assert!(ui.node("board-tab-board").selected);
        ui.show_backlog();
        await_backlog(&mut ui);
        held.release();
        await_that(&mut ui, "the answer", |ui| ui.message().is_some());
        await_backlog(&mut ui);

        for section in [SPRINT_16, UNPLANNED] {
            assert_eq!(ui.node(section).expanded, Some(false), "{section}");
        }
        assert_eq!(ui.label("board-line"), line);
        assert_eq!(ui.label("refresh-status"), sync);
        assert!(ui.node("board-tab-backlog").selected);
        drop(ui);
    }
}

#[gpui::test]
fn opening_the_backlog_and_its_menu_sends_only_reads(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    ui.advance(SIGN_IN_TOAST);
    fake.clear_requests();
    ui.show_backlog();
    await_backlog(&mut ui);
    let key = &mix.keys[6];

    ui.pointer_click_id(&move_button(key));
    ui.press("escape");

    let reads = [
        Call::Boards,
        Call::BoardConfiguration,
        Call::Sprints,
        Call::SprintIssues,
        Call::BoardBacklog,
    ];
    assert_eq!(
        calls_sent(&ui)
            .into_iter()
            .filter(|call| !reads.contains(call))
            .collect::<Vec<_>>(),
        []
    );
}
