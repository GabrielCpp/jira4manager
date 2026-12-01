#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{Modifiers, Role, TestAppContext};
use j4m_app::strings;
use j4m_core::snapshot::BoardIntent;
use jira_api::fake::scenarios::KanbanRank;
use jira_api::fake::world::ScreenKind;
use jira_api::fake::{Call, FakeJira, Held};
use support::board::{
    SIGN_IN_TOAST, await_that, bar, calls_sent, held_click, kanban_world, row_of, send,
    signed_in_to_backlog, ticked,
};
use support::epics::assert_role;
use support::{Ui, none};

mod support;

const BAR: &str = "backlog-selection";
const MOVE: &str = "backlog-selection-move";
const CLEAR: &str = "backlog-selection-clear";

fn check(key: &str) -> String {
    format!("backlog-row-{key}-select")
}

fn move_id(key: &str) -> String {
    format!("backlog-row-{key}-move")
}

fn opened<'c>(cx: &'c mut TestAppContext, fake: &FakeJira) -> Ui<'c> {
    let mut ui = signed_in_to_backlog(cx, fake, "CASE1");
    ui.advance(SIGN_IN_TOAST);
    fake.clear_requests();
    ui
}

fn world() -> (FakeJira, [String; 3]) {
    let (
        fake,
        KanbanRank {
            low,
            highest,
            medium,
            ..
        },
    ) = kanban_world();
    (fake, [low, highest, medium])
}

fn drawn(ui: &mut Ui<'_>) -> Vec<String> {
    ui.nodes()
        .into_iter()
        .filter(|node| node.role == Role::ListItem && node.id.starts_with("backlog-row-"))
        .filter_map(|node| {
            let key = node.id.strip_prefix("backlog-row-")?;
            (!key.contains('-') || key.matches('-').count() == 1).then(|| key.to_owned())
        })
        .collect()
}

fn tick(ui: &mut Ui<'_>, key: &str) {
    ui.pointer_click_id(&check(key));
}

fn writes(ui: &Ui<'_>) -> usize {
    calls_sent(ui)
        .iter()
        .filter(|call| **call == Call::RunTransition)
        .count()
}

fn settled_moves(ui: &mut Ui<'_>) {
    await_that(ui, "every saving mark cleared", |ui| {
        !ui.nodes().iter().any(|node| node.id.ends_with("-saving"))
    });
}

fn hold_offers(fake: &FakeJira, keys: &[String]) -> Vec<Held> {
    keys.iter()
        .map(|key| fake.hold_on(Call::Transitions, key))
        .collect()
}

#[gpui::test]
fn a_kanban_row_has_a_named_checkbox_and_a_named_move_to_board_button(cx: &mut TestAppContext) {
    let (fake, keys) = world();
    let mut ui = opened(cx, &fake);

    for key in &keys {
        assert_role(
            &mut ui,
            &check(key),
            Role::CheckBox,
            &format!("Select {key}"),
        );
        assert_eq!(ui.node(&check(key)).toggled, Some(false));
        assert_role(
            &mut ui,
            &move_id(key),
            Role::Button,
            &format!("Move {key} to board"),
        );
    }
    assert!(!ui.has(BAR));
}

#[gpui::test]
fn the_checkbox_ctrl_click_x_and_shift_click_select_and_the_bar_counts(cx: &mut TestAppContext) {
    let (fake, keys) = world();
    let mut ui = opened(cx, &fake);

    tick(&mut ui, &keys[0]);
    held_click(&mut ui, &row_of(&keys[1]), Modifiers::control());
    assert_eq!(ticked(&mut ui), [keys[0].clone(), keys[1].clone()]);
    ui.focus_node(&row_of(&keys[2]));
    ui.press("x");
    assert_eq!(bar(&mut ui).as_deref(), Some("3 selected"));
    ui.press("x");
    assert_eq!(bar(&mut ui).as_deref(), Some("2 selected"));
    held_click(&mut ui, &check(&keys[2]), Modifiers::shift());
    assert_eq!(bar(&mut ui).as_deref(), Some("3 selected"));
    assert!(ui.pane_key().is_none());
    assert_role(&mut ui, MOVE, Role::Button, "Move to board");
    assert_role(&mut ui, CLEAR, Role::Button, "Clear");
}

#[gpui::test]
fn clear_and_escape_empty_the_selection_and_escape_closes_an_open_pane_first(
    cx: &mut TestAppContext,
) {
    let (fake, keys) = world();
    let mut ui = opened(cx, &fake);
    tick(&mut ui, &keys[0]);
    tick(&mut ui, &keys[1]);

    ui.pointer_click_id(&row_of(&keys[2]));
    assert_eq!(ui.pane_key().as_deref(), Some(keys[2].as_str()));
    ui.press("escape");
    assert!(ui.pane_key().is_none());
    assert_eq!(bar(&mut ui).as_deref(), Some("2 selected"));
    ui.press("escape");
    assert!(!ui.has(BAR));
    tick(&mut ui, &keys[0]);
    ui.pointer_click_id(CLEAR);
    assert!(!ui.has(BAR));
}

#[gpui::test]
fn the_bar_and_checkboxes_are_absent_on_board_and_come_back_with_the_same_count(
    cx: &mut TestAppContext,
) {
    let (fake, keys) = world();
    let mut ui = opened(cx, &fake);
    tick(&mut ui, &keys[0]);
    tick(&mut ui, &keys[1]);

    ui.show_board("CASE1");
    await_that(&mut ui, "the board", |ui| !ui.has(BAR));
    assert!(!ui.has(&check(&keys[0])));
    ui.press("x");
    ui.press("m");
    ui.press("escape");
    assert_eq!(writes(&ui), 0);
    ui.show_backlog();
    await_that(&mut ui, "the bar", |ui| ui.has(BAR));

    assert_eq!(bar(&mut ui).as_deref(), Some("2 selected"));
}

#[gpui::test]
fn a_move_from_the_bar_marks_every_row_saving_clears_the_bar_then_removes_the_rows_and_toasts_once(
    cx: &mut TestAppContext,
) {
    let (fake, keys) = world();
    let mut ui = opened(cx, &fake);
    tick(&mut ui, &keys[0]);
    tick(&mut ui, &keys[2]);
    let holds = hold_offers(&fake, &[keys[0].clone(), keys[2].clone()]);

    ui.pointer_click_id(MOVE);

    assert!(!ui.has(BAR));
    for key in [&keys[0], &keys[2]] {
        assert!(ui.has(&format!("backlog-row-{key}-saving")));
        assert!(!ui.has(&check(key)));
        assert!(!ui.has(&move_id(key)));
        assert!(ui.label(&row_of(key)).ends_with(", saving"));
    }
    assert!(ui.has(&check(&keys[1])));
    holds.into_iter().for_each(Held::release);
    settled_moves(&mut ui);

    assert_eq!(drawn(&mut ui), [keys[1].clone()]);
    assert_eq!(ui.message().as_deref(), Some("2 issues moved to To Do"));
    assert_role(&mut ui, "message-dismiss", Role::Button, strings::DISMISS);
    assert!(!ui.has("message-open-in-browser"));
    ui.press("escape");
    assert!(ui.message().is_some());
    ui.advance(Duration::from_millis(4100));
    assert!(ui.message().is_some());
    ui.advance(Duration::from_millis(100));
    assert_eq!(ui.message(), None);
}

#[gpui::test]
fn m_moves_the_selection_or_the_highlighted_row_with_no_menu_and_does_nothing_on_a_saving_row(
    cx: &mut TestAppContext,
) {
    let (fake, keys) = world();
    let mut ui = opened(cx, &fake);
    let hold = fake.hold_on(Call::Transitions, &keys[0]);

    ui.focus_node(&row_of(&keys[0]));
    ui.press("m");
    assert!(ui.has(&format!("backlog-row-{}-saving", keys[0])));
    assert!(!ui.has("move-menu"));
    ui.press("m");
    assert_eq!(calls_sent(&ui), [Call::Transitions]);
    hold.release();
    settled_moves(&mut ui);

    tick(&mut ui, &keys[1]);
    ui.focus_node(&row_of(&keys[2]));
    ui.press("m");
    settled_moves(&mut ui);

    assert_eq!(drawn(&mut ui), [keys[2].clone()]);
    ui.focus_node(&row_of(&keys[2]));
    ui.press("m");
    settled_moves(&mut ui);

    assert_eq!(drawn(&mut ui), Vec::<String>::new());
    assert_eq!(writes(&ui), 3);
}

#[gpui::test]
fn the_row_button_moves_a_row_outside_the_selection_alone_and_keeps_the_selection(
    cx: &mut TestAppContext,
) {
    let (fake, keys) = world();
    let mut ui = opened(cx, &fake);
    tick(&mut ui, &keys[0]);
    tick(&mut ui, &keys[1]);

    ui.pointer_click_id(&move_id(&keys[2]));
    settled_moves(&mut ui);

    assert_eq!(bar(&mut ui).as_deref(), Some("2 selected"));
    assert_eq!(writes(&ui), 1);
    assert_eq!(ui.message(), Some(format!("{} moved to To Do", keys[2])));
    ui.pointer_click_id(&move_id(&keys[0]));
    settled_moves(&mut ui);
    assert!(!ui.has(BAR));
    assert_eq!(writes(&ui), 3);
}

#[gpui::test]
fn the_window_answers_while_a_move_runs_and_a_second_move_runs_beside_the_first(
    cx: &mut TestAppContext,
) {
    let (fake, keys) = world();
    let mut ui = opened(cx, &fake);
    let hold = fake.hold_on(Call::Transitions, &keys[0]);
    ui.pointer_click_id(&move_id(&keys[0]));

    ui.pointer_click_id(&row_of(&keys[1]));
    assert_eq!(ui.pane_key().as_deref(), Some(keys[1].as_str()));
    tick(&mut ui, &keys[2]);
    assert_eq!(bar(&mut ui).as_deref(), Some("1 selected"));
    ui.pointer_click_id(&move_id(&keys[1]));
    await_that(&mut ui, "the second move", |ui| {
        ui.message()
            .is_some_and(|text| text.contains("moved to To Do"))
    });
    assert!(ui.has(&format!("backlog-row-{}-saving", keys[0])));
    hold.release();
    settled_moves(&mut ui);

    assert_eq!(drawn(&mut ui), [keys[2].clone()]);
    assert_eq!(bar(&mut ui).as_deref(), Some("1 selected"));
}

#[gpui::test]
fn a_screen_bound_failure_offers_open_in_browser_and_dismiss_by_keyboard(cx: &mut TestAppContext) {
    let (fake, keys) = world();
    fake.screen("To Do", ScreenKind::RequiredPair);
    let mut ui = opened(cx, &fake);

    ui.pointer_click_id(&move_id(&keys[0]));
    settled_moves(&mut ui);

    assert_eq!(
        ui.message(),
        Some(format!(
            "{} needs Resolution, Fix versions to move to To Do",
            keys[0]
        ))
    );
    assert_role(&mut ui, "message-dismiss", Role::Button, strings::DISMISS);
    assert_role(
        &mut ui,
        "message-open-in-browser",
        Role::Button,
        strings::OPEN_IN_BROWSER,
    );
    ui.press("escape");
    assert!(ui.message().is_some());
    ui.tab_to("message-open-in-browser");
    ui.activate("enter");
    assert_eq!(
        ui.opened_urls(),
        [format!(
            "https://acme-labs.atlassian.net/browse/{}",
            keys[0]
        )]
    );
    ui.tab_to("message-dismiss");
    ui.activate("space");
    assert_eq!(ui.message(), None);
    assert!(ui.has(&check(&keys[0])));
}

#[gpui::test]
fn no_status_reachable_names_the_status_and_column_with_dismiss_only(cx: &mut TestAppContext) {
    let (fake, keys) = world();
    jira_api::fake::scenarios::closed_route(&fake, "CASE1", "Backlog", "To Do");
    let mut ui = opened(cx, &fake);

    ui.pointer_click_id(&move_id(&keys[0]));
    settled_moves(&mut ui);

    assert_eq!(
        ui.message(),
        Some(format!("{} cannot move from Backlog to To Do", keys[0]))
    );
    assert!(ui.has("message-dismiss") && !ui.has("message-open-in-browser"));
    assert_eq!(calls_sent(&ui), [Call::Transitions]);
    none(
        ui.nodes()
            .into_iter()
            .filter(|node| node.id.ends_with("-saving"))
            .map(|node| node.id),
    );
}

#[gpui::test]
fn a_refused_token_returns_to_sign_in_with_no_toast(cx: &mut TestAppContext) {
    let (fake, keys) = world();
    fake.refuse_next_on(Call::RunTransition, &keys[0], 401);
    let mut ui = opened(cx, &fake);
    tick(&mut ui, &keys[0]);
    tick(&mut ui, &keys[1]);

    ui.pointer_click_id(MOVE);
    await_that(&mut ui, "the sign-in screen", |ui| ui.has("sign-in-form"));

    assert_eq!(ui.message(), None);
}

#[gpui::test]
fn every_new_control_is_named_once_and_operable_from_the_keyboard(cx: &mut TestAppContext) {
    let (fake, keys) = world();
    let mut ui = opened(cx, &fake);

    ui.tab_to(&check(&keys[0]));
    ui.activate("space");
    assert_eq!(ticked(&mut ui), [keys[0].clone()]);
    ui.tab_to(MOVE);
    ui.assert_unique_ids();
    ui.activate("enter");
    settled_moves(&mut ui);

    assert_eq!(writes(&ui), 1);
    ui.tab_to(&move_id(&keys[1]));
    ui.activate("space");
    settled_moves(&mut ui);
    assert_eq!(writes(&ui), 2);
    send(&mut ui, BoardIntent::ClearSelection);
}
