#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{Role, TestAppContext};
use gpui_component::theme::ThemeMode;
use j4m_app::strings;
use j4m_core::copy;
use jira_api::local_jira::{Call, FakeJira, status_400};
use jira_api::{JiraError, days_from_civil};
use serde_json::{Value, json};
use support::epics::assert_role;
use support::screen_fields::{ScreenChanges, signed_in_with_screen};
use support::{
    LIST_SEARCH, Ui, assert_list_closed, assert_marked, assert_no_token, assert_saving,
    assert_settled, assert_toast_clears_after, assert_unmarked, click_row, highlighted_row,
    list_labels, none, nothing, opened_issue, pick_row, screen_field, stored_field, theme,
    ticked_labels, value_button,
};

mod support;

const KEY: &str = "CASE-2";
const OTHER: &str = "CASE-4";
const DONE: &str = "CASE-6";
const ACTIVE_ROW: &str = "Sprint 14, active, on the board";
const FUTURE_ROW: &str = "Sprint 15, No dates yet";
const LAST_ROW: &str = "Sprint 16, No dates yet";
const BACKLOG_ROW: &str = "Backlog, no sprint";
const CONFIRMATION: Duration = Duration::from_millis(2600);
const MOVED: &str = "CASE-2 moved to Sprint 15";

fn world(sprint: Option<&str>) -> (FakeJira, String) {
    let fake = FakeJira::mockup_world();
    if let Some(sprint) = sprint {
        fake.with_world(|world| {
            world
                .move_to_sprint(sprint, &json!({"issues": [KEY]}))
                .unwrap();
        });
    }
    let field = screen_field(&fake, KEY, "Sprint");
    (fake, field)
}

fn opened<'c>(cx: &'c mut TestAppContext, fake: &FakeJira) -> Ui<'c> {
    let ui = opened_issue(cx, fake, KEY);
    ui.rig
        .clock
        .set_now_unix(days_from_civil(2026, 11, 20) * 86_400);
    ui
}

fn open_picker(ui: &mut Ui<'_>, field: &str) {
    ui.click(&value_button(field));
    assert!(ui.has(LIST_SEARCH));
}

fn mark(ui: &mut Ui<'_>, field: &str) -> Option<String> {
    ui.find(&format!("prop-{field}-mark"))
        .map(|chip| chip.label)
}

fn row_label(ui: &mut Ui<'_>, field: &str) -> String {
    ui.label(&format!("prop-{field}"))
}

fn moves(ui: &Ui<'_>) -> usize {
    ui.rig.requests_of(Call::MoveToSprint).len() + ui.rig.requests_of(Call::MoveToBacklog).len()
}

fn stored(fake: &FakeJira, field: &str) -> Value {
    stored_field(fake, KEY, field)
}

#[gpui::test]
fn an_active_sprint_reads_with_its_mark_in_the_tree_and_a_future_one_without(
    cx: &mut TestAppContext,
) {
    let (fake, field) = world(Some("14"));
    let mut ui = opened(cx, &fake);

    assert_eq!(mark(&mut ui, &field).as_deref(), Some(copy::ACTIVE_MARK));
    assert_eq!(row_label(&mut ui, &field), "Sprint: Sprint 14, active");
    assert_settled(&mut ui, &field, "Sprint: Sprint 14, active");
    assert_eq!(ui.node(&value_button(&field)).role, Role::ComboBox);
    ui.assert_unique_ids();

    open_picker(&mut ui, &field);
    click_row(&mut ui, FUTURE_ROW);

    assert_eq!(mark(&mut ui, &field), None);
    assert_settled(&mut ui, &field, "Sprint: Sprint 15");
}

#[gpui::test]
fn the_open_picker_lists_the_other_destinations_with_the_first_highlighted(
    cx: &mut TestAppContext,
) {
    let (fake, field) = world(Some("14"));
    let mut ui = opened(cx, &fake);

    open_picker(&mut ui, &field);

    assert_eq!(ui.node(&value_button(&field)).expanded, Some(true));
    assert_eq!(list_labels(&mut ui), [FUTURE_ROW, LAST_ROW, BACKLOG_ROW]);
    none(ticked_labels(&mut ui));
    assert_eq!(
        highlighted_row(&mut ui).as_deref(),
        Some("prop-list-option-15")
    );
    assert_eq!(ui.label(LIST_SEARCH), copy::list_search_label("Sprint"));
    assert_eq!(ui.label("prop-list-hint"), copy::ENTER_CHOOSES);
    assert_eq!(ui.focused_id().as_deref(), Some(LIST_SEARCH));
    ui.assert_unique_ids();
    assert_no_token(&mut ui);

    ui.press("escape");

    assert_list_closed(&mut ui);
    assert_eq!(moves(&ui), 0);
    assert_eq!(ui.focused_id(), Some(value_button(&field)));
}

#[gpui::test]
fn the_picker_of_a_backlog_issue_lists_the_active_sprint_first(cx: &mut TestAppContext) {
    let (fake, field) = world(None);
    let mut ui = opened(cx, &fake);

    open_picker(&mut ui, &field);

    assert_eq!(list_labels(&mut ui), [ACTIVE_ROW, FUTURE_ROW, LAST_ROW]);
}

#[gpui::test]
fn the_keyboard_alone_moves_an_issue_and_focus_returns_to_the_row(cx: &mut TestAppContext) {
    assert_keyboard_alone_moves(cx, ThemeMode::Light);
}

#[gpui::test]
fn the_keyboard_alone_moves_an_issue_in_the_dark_theme(cx: &mut TestAppContext) {
    assert_keyboard_alone_moves(cx, ThemeMode::Dark);
}

fn assert_keyboard_alone_moves(cx: &mut TestAppContext, mode: ThemeMode) {
    let (fake, field) = world(None);
    let mut ui = opened(cx, &fake);
    theme(&mut ui, mode);
    assert_settled(&mut ui, &field, "Sprint: Backlog");
    ui.tab_to(&value_button(&field));
    let held = fake.hold_on(Call::MoveToSprint, KEY);

    ui.activate("enter");
    ui.type_text("15");
    assert_eq!(list_labels(&mut ui), [FUTURE_ROW]);
    assert_eq!(
        highlighted_row(&mut ui).as_deref(),
        Some("prop-list-option-15")
    );
    ui.press("enter");

    assert_list_closed(&mut ui);
    assert_saving(&mut ui, &field, "Sprint: Sprint 15");
    assert_marked(&mut ui, KEY);
    assert_eq!(ui.focused_id(), Some(value_button(&field)));
    ui.activate("enter");
    assert_list_closed(&mut ui);
    assert!(!ui.has("message-dismiss"));
    ui.press("escape");
    assert!(!ui.has("issue-pane"));
    ui.press("j");
    assert_eq!(ui.selected_rows().len(), 1);
    ui.open_issue(KEY);
    assert_saving(&mut ui, &field, "Sprint: Sprint 15");

    held.release();
    ui.settle();

    assert_eq!(ui.message().as_deref(), Some(MOVED));
    assert_eq!(ui.node("message").role, Role::Status);
    assert_eq!(ui.node("message-dismiss").role, Role::Button);
    assert_unmarked(&mut ui, KEY);
    assert_settled(&mut ui, &field, "Sprint: Sprint 15");
    ui.assert_unique_ids();
    assert_eq!(stored(&fake, &field)[0]["name"], "Sprint 15");
    ui.tab_to("message-dismiss");
    assert_toast_clears_after(&mut ui, CONFIRMATION, "issue-pane");
    assert_eq!(moves(&ui), 1);
}

#[gpui::test]
fn the_arrows_pick_backlog_and_dismiss_clears_the_confirmation(cx: &mut TestAppContext) {
    let (fake, field) = world(Some("14"));
    let mut ui = opened(cx, &fake);
    open_picker(&mut ui, &field);

    ui.press("down");
    ui.press("down");
    ui.press("enter");
    ui.settle();

    assert_eq!(ui.message().as_deref(), Some("CASE-2 moved to the backlog"));
    assert_settled(&mut ui, &field, "Sprint: Backlog");
    assert_eq!(stored(&fake, &field), Value::Null);
    ui.click("message-dismiss");
    assert!(!ui.has("message-dismiss"));
}

#[gpui::test]
fn escape_and_a_press_outside_close_the_picker_alone_and_move_nothing(cx: &mut TestAppContext) {
    let (fake, field) = world(Some("14"));
    let mut ui = opened(cx, &fake);

    open_picker(&mut ui, &field);
    ui.press("escape");
    assert_list_closed(&mut ui);
    assert!(ui.has("issue-pane"));
    assert_eq!(ui.focused_id(), Some(value_button(&field)));

    ui.activate("space");
    assert!(ui.has(LIST_SEARCH));
    ui.pointer_click_id("pane-status");
    assert_list_closed(&mut ui);
    assert!(ui.has("issue-pane"));
    assert_eq!(ui.focused_id(), Some(value_button(&field)));
    assert_eq!(moves(&ui), 0);
    assert_eq!(ui.writes(), 0);
}

#[gpui::test]
fn a_done_issue_and_a_screen_without_the_field_offer_no_picker(cx: &mut TestAppContext) {
    let (fake, field) = world(None);
    let mut ui = opened(cx, &fake);
    ui.click("issues-show-done");
    ui.open_issue(DONE);
    support::reveal_empty_fields(&mut ui);

    assert_eq!(row_label(&mut ui, &field), "Sprint: Backlog");
    assert!(!ui.has(&value_button(&field)));
    none(
        ui.within(&format!("prop-{field}"))
            .into_iter()
            .filter(|node| node.handler.is_some()),
    );
    ui.click("pane-close");
    let changes = ScreenChanges {
        removed: vec![field.clone()],
        ..ScreenChanges::default()
    };
    let mut ui = signed_in_with_screen(cx, &fake, changes);
    ui.open_issue(KEY);
    support::reveal_empty_fields(&mut ui);
    assert!(!ui.has(&format!("prop-{field}")));
}

#[gpui::test]
fn loading_shows_backlog_and_the_window_keeps_taking_input(cx: &mut TestAppContext) {
    let (fake, field) = world(Some("14"));
    let mut ui = opened(cx, &fake);
    let held = fake.hold(Call::Sprints);

    open_picker(&mut ui, &field);

    let loading = ui.node("prop-list-loading");
    assert_eq!(
        (loading.role, loading.label.as_str()),
        (Role::Status, copy::LOADING)
    );
    assert_eq!(list_labels(&mut ui), [BACKLOG_ROW]);
    ui.type_text("x");
    none(list_labels(&mut ui));
    held.release();
    ui.settle();
    assert_eq!(nothing(&mut ui).as_deref(), Some(copy::NO_MATCHES));
    assert_eq!(moves(&ui), 0);
}

#[gpui::test]
fn a_board_without_sprints_and_a_project_without_current_ones_say_so(cx: &mut TestAppContext) {
    let (fake, field) = world(None);
    let mut ui = opened(cx, &fake);
    fake.fail_next(Call::Sprints, status_400(&["No sprints here."], &[]));

    open_picker(&mut ui, &field);

    assert_eq!(nothing(&mut ui).as_deref(), Some(copy::NO_SCRUM_BOARD));
    assert_eq!(ui.node("prop-list-nothing").role, Role::Status);
    ui.press("escape");
    fake.with_world(|world| world.sprints.clear());
    ui.click(&value_button(&field));
    ui.settle();
    assert_list_closed(&mut ui);
    assert!(!ui.has(&value_button(&field)));
    assert_eq!(row_label(&mut ui, &field), "Sprint: Backlog");
    ui.assert_unique_ids();
}

#[gpui::test]
fn a_failed_read_is_an_alert_with_try_again_reachable_by_keyboard(cx: &mut TestAppContext) {
    let (fake, field) = world(None);
    let mut ui = opened(cx, &fake);
    fake.refuse_next(Call::Sprints, 500);

    open_picker(&mut ui, &field);

    let error = ui.node("prop-list-error");
    assert_eq!(error.role, Role::Alert);
    assert!(error.label.contains("500"), "{}", error.label);
    assert_eq!(ui.label("prop-list-retry"), strings::TRY_AGAIN);
    ui.assert_unique_ids();
    ui.tab_to("prop-list-retry");
    ui.activate("enter");

    assert!(!ui.has("prop-list-error"));
    assert_eq!(list_labels(&mut ui).len(), 3);
    assert_eq!(ui.rig.requests_of(Call::Sprints).len(), 2);
}

#[gpui::test]
fn a_refused_move_restores_the_row_under_an_alert_with_dismiss(cx: &mut TestAppContext) {
    let (fake, field) = world(Some("14"));
    let mut ui = opened(cx, &fake);
    fake.fail_next(Call::MoveToSprint, status_400(&["Sprint is closed."], &[]));

    open_picker(&mut ui, &field);
    pick_row(&mut ui, FUTURE_ROW);

    assert_eq!(
        ui.message(),
        Some(format!("1 issue did not move. {KEY} is back in Sprint 14."))
    );
    assert_eq!(ui.node("message").role, Role::Alert);
    assert_role(
        &mut ui,
        "pane-save-failure-0",
        Role::Alert,
        "Sprint not saved: HTTP 400: Sprint is closed.",
    );
    assert_settled(&mut ui, &field, "Sprint: Sprint 14, active");
    assert_eq!(mark(&mut ui, &field).as_deref(), Some(copy::ACTIVE_MARK));
    assert_unmarked(&mut ui, KEY);
    assert_no_token(&mut ui);
    ui.assert_unique_ids();
    ui.tab_to("message-dismiss");
    ui.activate("enter");
    assert!(!ui.has("message-dismiss"));
    assert_eq!(moves(&ui), 1);
}

#[gpui::test]
fn a_failed_read_back_shows_the_reread_line_on_the_row(cx: &mut TestAppContext) {
    let (fake, field) = world(None);
    let mut ui = opened(cx, &fake);
    fake.refuse_next(Call::ReadContent, 503);

    open_picker(&mut ui, &field);
    pick_row(&mut ui, FUTURE_ROW);
    ui.settle();

    let note = ui.node(&format!("prop-{field}-note"));
    assert_eq!(
        (note.role, note.label.as_str()),
        (Role::Status, copy::REREAD)
    );
    assert_settled(&mut ui, &field, "Sprint: Sprint 15");
    assert_eq!(ui.message().as_deref(), Some(MOVED));
    ui.assert_unique_ids();
    ui.open_issue(OTHER);
    ui.open_issue(KEY);
    assert!(!ui.has(&format!("prop-{field}-note")));
}

#[gpui::test]
fn a_401_on_the_move_shows_sign_in_without_a_toast_or_the_token(cx: &mut TestAppContext) {
    let (fake, field) = world(None);
    let mut ui = opened(cx, &fake);
    open_picker(&mut ui, &field);
    fake.fail_next(Call::MoveToSprint, JiraError::status(401, Vec::new()));

    pick_row(&mut ui, FUTURE_ROW);
    ui.settle();

    assert!(ui.has("sign-in-form"));
    assert!(!ui.has("message-dismiss"));
    assert_no_token(&mut ui);
}
