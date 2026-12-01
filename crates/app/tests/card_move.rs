#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{Role, TestAppContext};
use j4m_app::strings;
use j4m_core::copy;
use jira_api::fake::scenarios::{self, add_issue, set_status};
use jira_api::fake::{Call, FakeJira};
use support::board::{
    await_that, calls_sent, card, card_keys, column_body, column_headers, headers,
    signed_in_to_board,
};
use support::epics::{assert_role, focus_is};
use support::{TOKEN, Ui};

mod support;

const SIGN_IN_TOAST: Duration = Duration::from_secs(5);
const TO_DO: usize = 0;
const IN_PROGRESS: usize = 1;
const DONE: usize = 2;

fn ranked() -> (FakeJira, [String; 3]) {
    let fake = FakeJira::mockup_world();
    let keys = scenarios::card_move_rank(&fake);
    (fake, keys)
}

fn open<'c>(cx: &'c mut TestAppContext, fake: &FakeJira, project: &str) -> Ui<'c> {
    let mut ui = signed_in_to_board(cx, fake, project);
    ui.advance(SIGN_IN_TOAST);
    fake.clear_requests();
    ui
}

fn ops_board(cx: &mut TestAppContext, arrange: impl FnOnce(&FakeJira)) -> (FakeJira, Ui<'_>) {
    let fake = FakeJira::mockup_world();
    scenarios::ops_tasks(&fake, 4);
    arrange(&fake);
    let ui = open(cx, &fake, "OPS");
    (fake, ui)
}

fn columns(ui: &mut Ui<'_>) -> [Vec<String>; 3] {
    [TO_DO, IN_PROGRESS, DONE].map(|at| card_keys(ui, at))
}

fn held(keys: &[String; 3], columns: [&[usize]; 3]) -> [Vec<String>; 3] {
    columns.map(|column| column.iter().map(|at| keys[*at].clone()).collect())
}

fn counts(ui: &mut Ui<'_>) -> Vec<String> {
    column_headers(ui)
        .into_iter()
        .map(|(_, count)| count)
        .collect()
}

fn settled(ui: &mut Ui<'_>, key: &str) {
    await_that(ui, "the end of the move", |ui| !ui.card_saving(key));
}

fn select_card(ui: &mut Ui<'_>, key: &str) {
    ui.tab_to(&card(key));
}

fn assert_selected(ui: &mut Ui<'_>, key: &str, column: usize) {
    focus_is(ui, &card(key));
    let shown = ui.bounds(&card(key));
    let body = ui.bounds(&column_body(column));
    assert!(
        shown.top() >= body.top() && shown.bottom() <= body.bottom(),
        "{key} is out of sight: {shown:?} in {body:?}"
    );
}

fn card_label(ui: &mut Ui<'_>, key: &str) -> String {
    ui.label(&card(key))
}

#[gpui::test]
fn shift_with_right_moves_a_resting_card_at_once_and_the_read_back_settles_it(
    cx: &mut TestAppContext,
) {
    let (fake, keys) = ranked();
    let mut ui = open(cx, &fake, "CASE1");
    let first = keys[0].clone();
    select_card(&mut ui, &first);
    let offer = fake.hold_on(Call::Transitions, &first);

    ui.press("shift-right");

    let moved = held(&keys, [&[2], &[0, 1], &[]]);
    assert_eq!(columns(&mut ui), moved);
    assert_eq!(counts(&mut ui), ["1", "2", "0"]);
    assert_role(
        &mut ui,
        &format!("card-{first}-saving"),
        Role::Status,
        strings::SAVING,
    );
    assert!(card_label(&mut ui, &first).ends_with(", saving"));
    assert_selected(&mut ui, &first, IN_PROGRESS);

    offer.release();
    settled(&mut ui, &first);

    assert_eq!(columns(&mut ui), moved);
    assert!(!card_label(&mut ui, &first).ends_with(", saving"));
    assert_selected(&mut ui, &first, IN_PROGRESS);
    assert_eq!(
        calls_sent(&ui),
        [Call::Transitions, Call::RunTransition, Call::ReadStatus]
    );
    assert_eq!(ui.message(), None);

    ui.activate("enter");
    assert_eq!(ui.board_pane_status().as_deref(), Some("In Progress"));
}

#[gpui::test]
fn a_dragged_card_moves_as_a_key_move_does(cx: &mut TestAppContext) {
    let (fake, keys) = ranked();
    let mut ui = open(cx, &fake, "CASE1");
    let second = keys[1].clone();
    let offer = fake.hold_on(Call::Transitions, &second);

    ui.drag_card(&second, TO_DO);

    let moved = held(&keys, [&[0, 1, 2], &[], &[]]);
    assert_eq!(columns(&mut ui), moved);
    assert!(ui.card_saving(&second));
    assert_eq!(calls_sent(&ui), [Call::Transitions]);
    assert!(!ui.has("pane-status"));

    offer.release();
    settled(&mut ui, &second);
    assert_eq!(columns(&mut ui), moved);
    assert_selected(&mut ui, &second, TO_DO);
}

#[gpui::test]
fn escape_ends_a_drag_without_a_move_and_leaves_the_pane_open(cx: &mut TestAppContext) {
    let (fake, keys) = ranked();
    let mut ui = open(cx, &fake, "CASE1");
    let first = keys[0].clone();
    ui.click(&card(&first));
    fake.clear_requests();
    ui.drag_start(&card(&first));
    ui.drag_over(&column_body(DONE));
    assert!(ui.dragging());
    assert!(ui.shown("card-drag-preview"));

    ui.press("escape");

    assert!(!ui.dragging());
    assert!(ui.has("pane-status"));
    ui.release_over(&column_body(DONE));
    assert_eq!(calls_sent(&ui), []);
    assert_eq!(columns(&mut ui), held(&keys, [&[0, 2], &[1], &[]]));
}

#[gpui::test]
fn a_drop_on_the_own_column_or_a_header_sends_nothing(cx: &mut TestAppContext) {
    let (fake, keys) = ranked();
    let mut ui = open(cx, &fake, "CASE1");
    let first = keys[0].clone();

    ui.drag_card(&first, TO_DO);
    ui.drag_start(&card(&first));
    ui.drag_over("board-column-1-header");
    ui.release_over("board-column-1-header");

    assert!(!ui.dragging());
    assert_eq!(calls_sent(&ui), []);
    assert_eq!(columns(&mut ui), held(&keys, [&[0, 2], &[1], &[]]));
    assert_eq!(counts(&mut ui), ["2", "1", "0"]);
    assert!(!ui.has("pane-status"));
}

#[gpui::test]
fn shift_moves_into_an_empty_column_stops_at_the_ends_and_ignores_a_saving_card(
    cx: &mut TestAppContext,
) {
    let (fake, keys) = ranked();
    let mut ui = open(cx, &fake, "CASE1");
    let [first, second, _] = keys.clone();
    select_card(&mut ui, &first);
    ui.press("shift-left");
    assert_eq!(calls_sent(&ui), []);

    select_card(&mut ui, &second);
    let offer = fake.hold_on(Call::Transitions, &second);
    ui.press("shift-right");
    assert_eq!(card_keys(&mut ui, DONE), [second.as_str()]);
    assert!(ui.card_saving(&second));

    ui.press("shift-left");
    ui.drag_start(&card(&second));
    assert!(!ui.dragging());
    ui.release_over(&column_body(TO_DO));
    assert_eq!(calls_sent(&ui), [Call::Transitions]);
    assert_eq!(card_keys(&mut ui, DONE), [second.as_str()]);

    offer.release();
    settled(&mut ui, &second);
    fake.clear_requests();
    ui.focus_node(&card(&second));
    ui.press("shift-right");
    assert_eq!(calls_sent(&ui), []);
    assert_eq!(card_keys(&mut ui, DONE), [second.as_str()]);
}

#[gpui::test]
fn an_empty_column_draws_the_drop_line_as_soon_as_its_last_card_leaves(cx: &mut TestAppContext) {
    let (fake, keys) = ranked();
    let mut ui = open(cx, &fake, "CASE1");
    assert_eq!(ui.drop_lines(), [DONE]);
    assert_role(
        &mut ui,
        "board-column-2-drop",
        Role::Label,
        copy::DROP_ISSUES_HERE,
    );
    let second = keys[1].clone();
    let offer = fake.hold_on(Call::Transitions, &second);

    ui.drag_card(&second, TO_DO);

    assert_eq!(ui.drop_lines(), [IN_PROGRESS, DONE]);
    offer.release();
    settled(&mut ui, &second);
    ui.drag_card(&second, DONE);
    settled(&mut ui, &second);
    assert_eq!(card_keys(&mut ui, DONE), [second.as_str()]);
    assert_eq!(ui.drop_lines(), [IN_PROGRESS]);
}

#[gpui::test]
fn a_scrum_board_has_no_selection_keys_no_drag_and_no_drop_line(cx: &mut TestAppContext) {
    let (fake, mix) = scenarios::sprint_mix_world();
    let mut ui = open(cx, &fake, "CASE");
    let first = mix.keys[0].clone();
    let drawn = columns(&mut ui);
    select_card(&mut ui, &first);

    for keys in ["shift-right", "j", "down", "right"] {
        ui.press(keys);
        focus_is(&mut ui, &card(&first));
    }
    ui.drag_start(&card(&first));

    assert!(!ui.dragging());
    ui.release_over(&column_body(DONE));
    assert_eq!(ui.drop_lines(), Vec::<usize>::new());
    assert_eq!(columns(&mut ui), drawn);
    assert_eq!(calls_sent(&ui), []);
}

#[gpui::test]
fn the_arrows_and_h_j_k_l_select_skipping_empty_columns_and_stopping_at_the_edges(
    cx: &mut TestAppContext,
) {
    let (fake, keys) = ranked();
    set_status(&fake, &keys[1], "Done");
    let mut ui = open(cx, &fake, "CASE1");
    let [first, second, third] = keys.each_ref().map(|key| card(key));
    ui.focus_node("board");

    for (keys, selected) in [
        ("down", &first),
        ("up", &first),
        ("j", &third),
        ("j", &third),
        ("l", &second),
        ("right", &second),
        ("h", &first),
        ("left", &first),
        ("shift-down", &third),
        ("k", &first),
        ("shift-up", &first),
        ("shift-j", &first),
        ("shift-h", &first),
        ("ctrl-down", &first),
        ("alt-j", &first),
    ] {
        ui.press(keys);
        focus_is(&mut ui, selected);
    }
    ui.press("tab");
    focus_is(&mut ui, &third);
    assert_eq!(calls_sent(&ui), []);
    assert!(!ui.has("pane-status"));

    ui.focus_node("board-filter-text");
    ui.press("down");
    focus_is(&mut ui, "board-filter-text");
}

#[gpui::test]
fn a_card_stays_selected_and_in_view_after_it_moves_settles_elsewhere_or_returns(
    cx: &mut TestAppContext,
) {
    let (fake, keys) = ranked();
    for at in 0..30 {
        add_issue(&fake, "CASE1", "Task", &format!("Filler {at}"), "Done");
    }
    let last = add_issue(&fake, "CASE1", "Task", "Ranked last", "To Do");
    let mut ui = open(cx, &fake, "CASE1");
    select_card(&mut ui, &keys[0]);
    ui.press("down");
    ui.press("down");
    focus_is(&mut ui, &card(&last));

    ui.press("shift-right");
    settled(&mut ui, &last);
    assert_selected(&mut ui, &last, IN_PROGRESS);

    ui.press("shift-right");
    settled(&mut ui, &last);
    await_that(&mut ui, "the card in sight", |ui| ui.has(&card(&last)));
    assert_selected(&mut ui, &last, DONE);

    let read = fake.hold_on(Call::ReadStatus, &last);
    ui.press("shift-left");
    set_status(&fake, &last, "To Do");
    read.release();
    settled(&mut ui, &last);
    assert_selected(&mut ui, &last, TO_DO);

    fake.refuse_next_on(Call::RunTransition, &last, 503);
    ui.press("shift-right");
    settled(&mut ui, &last);
    assert!(ui.message().is_some());
    assert_selected(&mut ui, &last, TO_DO);
}

#[gpui::test]
fn a_move_that_returns_after_the_board_body_took_focus_leaves_it_there(cx: &mut TestAppContext) {
    let (fake, keys) = ranked();
    let mut ui = open(cx, &fake, "CASE1");
    let first = keys[0].clone();
    select_card(&mut ui, &first);
    fake.refuse_next_on(Call::RunTransition, &first, 503);
    let write = fake.hold_on(Call::RunTransition, &first);
    ui.press("shift-right");

    ui.focus_node("board");
    write.release();
    settled(&mut ui, &first);

    focus_is(&mut ui, "board");
}

#[gpui::test]
fn a_click_on_blank_space_outside_the_board_keeps_focus_away_from_a_moved_card(
    cx: &mut TestAppContext,
) {
    let (fake, keys) = ranked();
    let mut ui = open(cx, &fake, "CASE1");
    let first = keys[0].clone();
    select_card(&mut ui, &first);
    ui.press("shift-right");
    settled(&mut ui, &first);

    ui.click_blank_above("sign-out");

    assert_ne!(ui.focused_id(), Some(card(&first)));

    fake.refuse_next_on(Call::RunTransition, &first, 503);
    select_card(&mut ui, &first);
    ui.press("shift-right");
    settled(&mut ui, &first);
    ui.focus_node("message-dismiss");
    ui.click_blank_above("sign-out");
    ui.advance(copy::FAILURE_TIME);

    assert_eq!(ui.message(), None);
    assert_ne!(ui.focused_id(), Some(card(&first)));
}

#[gpui::test]
fn another_cards_return_leaves_focus_on_the_chip_of_a_moved_card(cx: &mut TestAppContext) {
    let (fake, keys) = ranked();
    let [first, _, third] = keys;
    fake.with_world(|world| world.issue_mut(&third).unwrap().labels = vec!["web".to_owned()]);
    let mut ui = open(cx, &fake, "CASE1");
    fake.refuse_next_on(Call::Transitions, &first, 503);
    let offer = fake.hold_on(Call::Transitions, &first);
    select_card(&mut ui, &first);
    ui.press("shift-right");
    select_card(&mut ui, &third);
    ui.press("shift-right");
    settled(&mut ui, &third);
    let chip = format!("{}-label-0", card(&third));
    ui.tab_to(&chip);
    let before = ui.bounds(&card(&third)).top();

    offer.release();
    settled(&mut ui, &first);

    assert!(ui.bounds(&card(&third)).top() < before);
    focus_is(&mut ui, &chip);
}

#[gpui::test]
fn a_drag_ends_when_its_card_leaves_the_board(cx: &mut TestAppContext) {
    let (fake, keys) = ranked();
    let mut ui = open(cx, &fake, "CASE1");
    let first = keys[0].clone();
    let list = fake.hold(Call::BoardIssues);
    ui.click("refresh");
    ui.drag_start(&card(&first));
    ui.drag_over(&column_body(DONE));
    assert!(ui.dragging());

    set_status(&fake, &first, "Backlog");
    list.release();
    await_that(&mut ui, "the card gone", |ui| !ui.has(&card(&first)));

    assert!(!ui.dragging());
    assert!(!ui.shown("card-drag-preview"));
    ui.release_over(&column_body(DONE));
    assert!(!calls_sent(&ui).contains(&Call::Transitions));
}

#[gpui::test]
fn a_drag_ends_when_the_session_ends(cx: &mut TestAppContext) {
    let (fake, keys) = ranked();
    let mut ui = open(cx, &fake, "CASE1");
    let first = keys[0].clone();
    fake.refuse_next(Call::BoardIssues, 401);
    let list = fake.hold(Call::BoardIssues);
    ui.click("refresh");
    ui.drag_start(&card(&first));
    assert!(ui.dragging());

    list.release();
    await_that(&mut ui, "the sign-in view", |ui| ui.has("sign-in-form"));

    assert!(!ui.dragging());
    assert!(!ui.shown("card-drag-preview"));
}

#[gpui::test]
fn a_selected_card_that_is_no_longer_drawn_leaves_the_selection_on_the_board_body(
    cx: &mut TestAppContext,
) {
    let (fake, keys) = ranked();
    let mut ui = open(cx, &fake, "CASE1");
    let first = keys[0].clone();
    select_card(&mut ui, &first);
    let read = fake.hold_on(Call::ReadStatus, &first);
    ui.press("shift-right");

    set_status(&fake, &first, "Backlog");
    read.release();
    await_that(&mut ui, "the card gone", |ui| !ui.has(&card(&first)));

    focus_is(&mut ui, "board");
    ui.press("down");
    focus_is(&mut ui, &card(&keys[2]));
}

#[gpui::test]
fn a_saving_card_opens_with_its_held_status_and_other_cards_stay_operable(cx: &mut TestAppContext) {
    let (fake, keys) = ranked();
    let mut ui = open(cx, &fake, "CASE1");
    let [first, _, third] = keys.clone();
    let offer = fake.hold_on(Call::Transitions, &first);
    ui.drag_card(&first, DONE);

    ui.click(&card(&first));
    assert_eq!(ui.board_pane_status().as_deref(), Some("To Do"));
    assert!(ui.has("pane-saving"));

    ui.click(&card(&third));
    assert_eq!(ui.board_pane_status().as_deref(), Some("To Do"));
    ui.focus_node(&card(&third));
    ui.press("shift-right");
    settled(&mut ui, &third);

    assert_eq!(
        card_keys(&mut ui, IN_PROGRESS),
        [keys[1].as_str(), third.as_str()]
    );
    assert!(ui.card_saving(&first));
    offer.release();
    settled(&mut ui, &first);
}

#[gpui::test]
fn a_move_with_no_route_returns_in_one_frame_with_the_toast(cx: &mut TestAppContext) {
    let (fake, mut ui) = ops_board(cx, |fake| {
        set_status(fake, "OPS-1", "Done");
        scenarios::closed_route(fake, "OPS", "Done", "To Do");
    });
    let before = (columns(&mut ui), counts(&mut ui));
    let offer = fake.hold_on(Call::Transitions, "OPS-1");
    ui.drag_card("OPS-1", TO_DO);
    assert!(ui.card_saving("OPS-1"));

    offer.release();
    ui.settle();

    assert!(!ui.card_saving("OPS-1"));
    assert_eq!((columns(&mut ui), counts(&mut ui)), before);
    assert_eq!(
        ui.message().as_deref(),
        Some("OPS-1 cannot move from Done to To Do")
    );
    assert!(ui.has("message-dismiss"));
    assert!(!ui.has("message-open-in-browser"));
    assert_eq!(calls_sent(&ui), [Call::Transitions]);
}

#[gpui::test]
fn a_failed_read_and_a_refused_write_return_the_card_and_a_new_move_reads_again(
    cx: &mut TestAppContext,
) {
    let (fake, keys) = ranked();
    let mut ui = open(cx, &fake, "CASE1");
    let [first, second, _] = keys.clone();
    scenarios::forget_issue(&fake, &first);

    ui.drag_card(&first, DONE);
    settled(&mut ui, &first);

    assert_eq!(
        ui.message(),
        Some(format!("Could not move {first} (HTTP 404)."))
    );
    assert!(ui.has("message-dismiss"));
    assert!(!ui.has("message-open-in-browser"));
    assert_eq!(
        card_keys(&mut ui, TO_DO),
        [first.as_str(), keys[2].as_str()]
    );

    fake.clear_requests();
    select_card(&mut ui, &second);
    let write = fake.hold_on(Call::RunTransition, &second);
    ui.press("shift-right");
    await_that(&mut ui, "the write", |ui| {
        calls_sent(ui).contains(&Call::RunTransition)
    });
    set_status(&fake, &second, "Done");
    write.release();
    settled(&mut ui, &second);
    assert_eq!(
        ui.message(),
        Some(format!("Could not move {second} (HTTP 400)."))
    );
    assert_eq!(card_keys(&mut ui, IN_PROGRESS), [second.as_str()]);

    ui.press("shift-left");
    settled(&mut ui, &second);
    assert_eq!(
        calls_sent(&ui)
            .iter()
            .filter(|call| **call == Call::Transitions)
            .count(),
        2
    );
}

#[gpui::test]
fn the_screen_toast_opens_the_issue_page_and_keeps_its_time(cx: &mut TestAppContext) {
    let (_fake, mut ui) = ops_board(cx, |fake| {
        set_status(fake, "OPS-2", "In Progress");
        scenarios::required_pair_screen(fake, "OPS");
    });
    select_card(&mut ui, "OPS-2");

    ui.press("shift-right");
    settled(&mut ui, "OPS-2");

    let line = "OPS-2 needs Resolution, Fix versions to move to Done";
    assert_eq!(ui.message().as_deref(), Some(line));
    let open = strings::OPEN_IN_BROWSER;
    assert_role(&mut ui, "message-open-in-browser", Role::Button, open);
    assert_role(&mut ui, "message-dismiss", Role::Button, strings::DISMISS);
    ui.assert_unique_ids();
    ui.tab_to("message-open-in-browser");
    ui.activate("enter");
    assert_eq!(
        ui.opened_urls(),
        ["https://acme-labs.atlassian.net/browse/OPS-2"]
    );
    assert_eq!(ui.message().as_deref(), Some(line));
    assert!(!format!("{:?}", ui.message()).contains(TOKEN));
}

#[gpui::test]
fn the_whole_move_works_without_a_pointer_and_dismiss_hands_the_selection_back(
    cx: &mut TestAppContext,
) {
    let (fake, keys) = ranked();
    let mut ui = open(cx, &fake, "CASE1");
    let first = keys[0].clone();
    fake.refuse_next_on(Call::Transitions, &first, 503);
    ui.focus_node("board");

    ui.press("down");
    ui.press("shift-right");
    settled(&mut ui, &first);
    assert!(ui.message().is_some());
    focus_is(&mut ui, &card(&first));
    ui.tab_to("message-dismiss");
    ui.press("escape");
    assert!(ui.message().is_some());
    ui.activate("space");

    assert_eq!(ui.message(), None);
    focus_is(&mut ui, &card(&keys[1]));
    ui.press("h");
    focus_is(&mut ui, &card(&first));
}

#[gpui::test]
fn a_toast_that_expires_under_the_focus_hands_it_back_or_leaves_it_on_the_body(
    cx: &mut TestAppContext,
) {
    let (fake, keys) = ranked();
    let mut ui = open(cx, &fake, "CASE1");
    let first = keys[0].clone();
    fake.refuse_next_on(Call::Transitions, &first, 503);
    select_card(&mut ui, &first);
    ui.press("shift-right");
    settled(&mut ui, &first);
    ui.focus_node("message-dismiss");

    ui.advance(copy::FAILURE_TIME);

    assert_eq!(ui.message(), None);
    focus_is(&mut ui, &card(&first));

    fake.refuse_next_on(Call::Transitions, &first, 503);
    ui.press("shift-right");
    settled(&mut ui, &first);
    ui.focus_node("board-filter-text");
    ui.focus_node("message-dismiss");
    ui.press("enter");
    ui.activate("enter");
    assert_eq!(ui.message(), None);
    focus_is(&mut ui, "board");
}

#[gpui::test]
fn the_pane_picker_still_sends_one_offered_id_and_the_card_follows(cx: &mut TestAppContext) {
    let (fake, keys) = ranked();
    let mut ui = open(cx, &fake, "CASE1");
    let first = keys[0].clone();
    ui.click(&card(&first));
    fake.clear_requests();

    assert!(ui.pick("In Progress"));
    await_that(&mut ui, "the card in progress", |ui| {
        card_keys(ui, IN_PROGRESS).contains(&keys[0])
    });

    let writes = calls_sent(&ui)
        .into_iter()
        .filter(|call| *call == Call::RunTransition)
        .count();
    assert_eq!(writes, 1);
    assert_eq!(
        column_headers(&mut ui),
        headers(&[("To Do", "1"), ("In Progress", "2"), ("Done", "0")])
    );
}

#[gpui::test]
fn every_moved_part_has_a_role_a_label_and_a_unique_id(cx: &mut TestAppContext) {
    let (fake, keys) = ranked();
    let mut ui = open(cx, &fake, "CASE1");
    let first = keys[0].clone();
    let offer = fake.hold_on(Call::Transitions, &first);
    ui.drag_card(&first, IN_PROGRESS);

    assert_eq!(ui.node(&card(&first)).role, Role::Button);
    assert!(card_label(&mut ui, &first).ends_with(", saving"));
    assert_role(
        &mut ui,
        &format!("card-{first}-saving"),
        Role::Status,
        strings::SAVING,
    );
    for (column, label) in [
        (0, "To Do cards"),
        (1, "In Progress cards"),
        (2, "Done cards"),
    ] {
        assert_role(&mut ui, &column_body(column), Role::Group, label);
    }
    assert_role(
        &mut ui,
        "board-column-2-drop",
        Role::Label,
        copy::DROP_ISSUES_HERE,
    );
    ui.assert_unique_ids();
    offer.release();
    settled(&mut ui, &first);
}
