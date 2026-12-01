#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::Intent;
use j4m_core::copy;
use j4m_core::snapshot::{
    BoardIntent, BoardTab, MenuSubject, MoveControl, PropertyControl, SectionKey, SectionView,
    ViewKind,
};
use j4m_core::test_support::{
    CoreHarness, TEST_TOKEN, await_sent, backlog_loaded, backlog_open, backlog_sections,
    backlog_view, board_content, board_loaded, choose_board, column_keys, drawn_section,
    empty_line, sent_calls, sent_details, show_backlog, show_board, show_tab, tab_label, toggle_of,
};
use jira_api::fake::scenarios::{
    BacklogMix, capped_destination, forget_issue, set_boards, set_status, unplanned_cap,
};
use jira_api::fake::{BoardDef, Call, FakeJira, Held, move_target};
use jira_api::{JiraError, MOVE_LIMIT};
use serde_json::{Value, json};
use support::backlog::{
    assert_backlog_emptied, drawn, intent, items, menu, mix_sections, mix_world, move_to, moves,
    offered, opened, row, single_active_after_the_board, tally, text, two_board_world,
};
use support::property::{done, named, open_field, pick, saving, text as field_text, value};
use support::{
    assert_toast_clears_after, assert_toast_clears_at_four_seconds, captured_log, message_text,
    open_row, pane_view, rate_limited, refresh_done, select_project, settle_refresh,
    signed_out_quietly, type_id,
};

const SPRINT: &str = "Sprint";
const TO_14: SectionKey = SectionKey::Sprint(14);
const TO_15: SectionKey = SectionKey::Sprint(15);
const TO_16: SectionKey = SectionKey::Sprint(16);
const BACKLOG: SectionKey = SectionKey::Backlog;
const CAP: usize = 1_250;
const BATCHED: usize = 120;

fn toggle(harness: &CoreHarness, key: &str) {
    intent(
        harness,
        BoardIntent::ToggleSelect {
            key: key.to_owned(),
        },
    );
}

fn range(harness: &CoreHarness, key: &str) {
    intent(
        harness,
        BoardIntent::RangeSelect {
            key: key.to_owned(),
        },
    );
}

fn clear(harness: &CoreHarness) {
    intent(harness, BoardIntent::ClearSelection);
}

fn move_selection(harness: &CoreHarness, to: SectionKey) {
    intent(harness, BoardIntent::MoveSelection { to });
}

fn row_menu(harness: &CoreHarness, key: &str) {
    intent(
        harness,
        BoardIntent::OpenMoveMenu {
            key: key.to_owned(),
            by_key: false,
        },
    );
}

fn selection_menu(harness: &CoreHarness, by_key: bool) {
    intent(harness, BoardIntent::OpenSelectionMenu { by_key });
}

fn select_all(harness: &CoreHarness, keys: &[&String]) {
    for key in keys {
        toggle(harness, key);
    }
}

fn picked(mix: &BacklogMix, held: &[usize]) -> Vec<String> {
    held.iter().map(|&at| mix.keys[at].clone()).collect()
}

fn ticked(harness: &CoreHarness) -> Vec<String> {
    backlog_sections(harness)
        .into_iter()
        .flat_map(|section| section.rows)
        .filter(|row| row.checkbox == Some(true))
        .map(|row| row.key)
        .collect()
}

fn bar(harness: &CoreHarness) -> Option<String> {
    backlog_view(harness).selection.map(|held| held.text)
}

fn keys_in(harness: &CoreHarness, name: &str) -> Vec<String> {
    drawn_section(harness, name)
        .rows
        .into_iter()
        .map(|row| row.key)
        .collect()
}

fn marked(harness: &CoreHarness) -> Vec<String> {
    backlog_sections(harness)
        .into_iter()
        .flat_map(|section| section.rows)
        .filter(|row| row.saving)
        .map(|row| row.key)
        .collect()
}

fn answered(harness: &CoreHarness) {
    harness.settle_until(|snapshot| {
        j4m_core::test_support::backlog_of(snapshot).is_some_and(|view| {
            j4m_core::test_support::sections_of(&view.content)
                .iter()
                .flat_map(|section| &section.rows)
                .all(|row| !row.saving)
        })
    });
    harness.settle();
    assert_eq!(
        marked(harness),
        Vec::<String>::new(),
        "a move was not answered"
    );
}

fn writes(fake: &FakeJira) -> Vec<Vec<String>> {
    fake.requests()
        .into_iter()
        .filter(|held| matches!(held.call, Call::MoveToSprint | Call::MoveToBacklog))
        .map(|held| held.target.split(',').map(str::to_owned).collect())
        .collect()
}

fn capped() -> (FakeJira, Vec<String>, CoreHarness) {
    let fake = FakeJira::mockup_world();
    let keys = unplanned_cap(&fake, CAP);
    let harness = backlog_open(&fake, "CASE");
    fake.clear_requests();
    (fake, keys, harness)
}

fn select_batched(harness: &CoreHarness, keys: &[String]) {
    toggle(harness, &keys[0]);
    range(harness, &keys[BATCHED - 1]);
}

fn batches(keys: &[String]) -> Vec<Vec<String>> {
    keys[..BATCHED]
        .chunks(MOVE_LIMIT)
        .map(<[String]>::to_vec)
        .collect()
}

fn hold_batch(fake: &FakeJira, batch: &[String]) -> Held {
    fake.hold_on(Call::MoveToSprint, &move_target(batch))
}

fn headers(harness: &CoreHarness, name: &str) -> (String, bool) {
    let section = drawn_section(harness, name);
    (section.count_text, section.capped)
}

fn many_returned(count: usize) -> String {
    copy::many_did_not_move(count)
}

#[test]
fn a_range_takes_the_drawn_movable_rows_between_the_anchor_and_the_click() {
    let (fake, mix, harness) = opened();

    toggle(&harness, &mix.keys[0]);
    range(&harness, &mix.keys[5]);

    assert_eq!(ticked(&harness), picked(&mix, &[0, 1, 2, 3, 5]));
    assert_eq!(bar(&harness).as_deref(), Some("5 selected"));

    clear(&harness);
    toggle(&harness, &mix.keys[0]);
    harness.send(toggle_of(TO_15));
    range(&harness, &mix.keys[6]);
    harness.send(toggle_of(TO_15));

    assert_eq!(ticked(&harness), picked(&mix, &[0, 1, 2, 3, 6]));

    clear(&harness);
    toggle(&harness, &mix.keys[5]);
    range(&harness, &mix.keys[1]);

    assert_eq!(ticked(&harness), picked(&mix, &[1, 2, 3, 5]));

    clear(&harness);
    let _held = fake.hold_on(Call::MoveToSprint, &mix.keys[2]);
    move_to(&harness, &mix.keys[2], TO_16);
    toggle(&harness, &mix.keys[0]);
    range(&harness, &mix.keys[3]);

    assert_eq!(ticked(&harness), picked(&mix, &[0, 1, 3]));
}

#[derive(Debug, Clone, Copy)]
enum Reset {
    Clear,
    SelectionMove,
    RowMove,
    PanePick,
    Filter,
    Refresh,
}

#[test]
fn every_event_that_drops_the_anchor_makes_the_next_range_take_one_row() {
    for (reset, held) in [
        (Reset::Clear, vec![3]),
        (Reset::SelectionMove, vec![3]),
        (Reset::RowMove, vec![0, 3]),
        (Reset::PanePick, vec![0, 3]),
        (Reset::Filter, vec![3]),
        (Reset::Refresh, vec![3]),
    ] {
        let (fake, mix, harness) = opened();
        let anchor = mix.keys[0].clone();
        toggle(&harness, &anchor);

        match reset {
            Reset::Clear => clear(&harness),
            Reset::SelectionMove => move_selection(&harness, TO_15),
            Reset::RowMove => move_to(&harness, &mix.keys[6], TO_16),
            Reset::PanePick => {
                open_row(&harness, &mix.keys[6]);
                pick(&harness, SPRINT, "Sprint 16");
                done(&harness, SPRINT);
            }
            Reset::Filter => {
                harness.send(Intent::SetFilterText {
                    text: "rollout".to_owned(),
                });
                harness.send(Intent::ClearFilters);
            }
            Reset::Refresh => {
                forget_issue(&fake, &anchor);
                refresh_done(&harness);
            }
        }
        answered(&harness);
        range(&harness, &mix.keys[3]);

        assert_eq!(ticked(&harness), picked(&mix, &held), "{reset:?}");
    }
}

#[test]
fn a_board_switch_drops_the_selection_and_its_anchor() {
    let (fake, mix) = two_board_world();
    let harness = backlog_open(&fake, "CASE");
    choose_named(&harness, "CASE board");
    toggle(&harness, &mix.keys[6]);

    choose_named(&harness, "Other board");
    assert!(keys_in(&harness, "Backlog").contains(&mix.keys[6]));
    assert_eq!(bar(&harness), None);
    choose_named(&harness, "CASE board");

    assert_eq!(bar(&harness), None);
    range(&harness, &mix.keys[3]);
    assert_eq!(ticked(&harness), picked(&mix, &[3]));
}

fn choose_named(harness: &CoreHarness, name: &str) {
    harness.send(Intent::Board(BoardIntent::OpenPicker));
    choose_board(harness, name);
    backlog_loaded(harness);
}

#[test]
fn a_collapsed_anchor_stays_and_a_range_over_a_selected_row_fills_the_gap() {
    let (_, mix, harness) = opened();
    toggle(&harness, &mix.keys[0]);
    harness.send(toggle_of(TO_14));

    range(&harness, &mix.keys[5]);
    harness.send(toggle_of(TO_14));

    assert_eq!(ticked(&harness), picked(&mix, &[0, 5]));

    clear(&harness);
    toggle(&harness, &mix.keys[3]);
    toggle(&harness, &mix.keys[0]);
    range(&harness, &mix.keys[3]);

    assert_eq!(ticked(&harness), picked(&mix, &[0, 1, 2, 3]));
}

#[test]
fn selecting_sends_nothing_and_changes_no_header() {
    let (fake, mix, harness) = opened();
    let before = backlog_sections(&harness);
    let tallies = |sections: &[SectionView]| -> Vec<String> {
        sections
            .iter()
            .map(|section| section.count_text.clone())
            .collect()
    };

    toggle(&harness, &mix.keys[0]);
    toggle(&harness, &mix.keys[1]);
    toggle(&harness, &mix.keys[1]);
    range(&harness, &mix.keys[6]);
    selection_menu(&harness, false);
    intent(&harness, BoardIntent::CloseMoveMenu);
    clear(&harness);

    assert_eq!(sent_calls(&fake), Vec::<Call>::new());
    assert_eq!(drawn(&harness), mix_sections(&mix));
    assert_eq!(tallies(&backlog_sections(&harness)), tallies(&before));
    assert_eq!(backlog_sections(&harness), before);
}

#[test]
fn the_menu_of_several_lists_every_destination_that_moves_something() {
    let (_, mix, harness) = opened();
    let all = offered(&[
        ("Sprint 14", "active, on the board"),
        ("Sprint 15", "Nov 30 to Dec 12"),
        ("Sprint 16", "No dates yet"),
        ("Backlog", "no sprint"),
    ]);
    let three = [&mix.keys[0], &mix.keys[2], &mix.keys[6]];
    select_all(&harness, &three);

    selection_menu(&harness, false);
    let from_bar = menu(&harness).unwrap();
    row_menu(&harness, &mix.keys[2]);
    let from_row = menu(&harness).unwrap();
    selection_menu(&harness, true);
    let from_key = menu(&harness).unwrap();

    for held in [&from_bar, &from_row, &from_key] {
        assert_eq!(held.title, "Move 3 issues to");
    }
    assert_eq!(
        (&from_bar.subject, from_bar.by_key),
        (&MenuSubject::Selection { row: None }, false)
    );
    assert_eq!(
        from_row.subject,
        MenuSubject::Selection {
            row: Some(mix.keys[2].clone())
        }
    );
    assert!(from_key.by_key);
    assert_eq!(from_bar.items[0].id, "move-menu-selection-sprint-14");
    assert_eq!(items(&harness), all);

    intent(&harness, BoardIntent::StepMoveMenu { down: true });
    intent(&harness, BoardIntent::CloseMoveMenu);
    assert_eq!(menu(&harness), None);
    assert_eq!(bar(&harness).as_deref(), Some("3 selected"));

    selection_menu(&harness, true);
    intent(&harness, BoardIntent::StepMoveMenu { down: true });
    intent(&harness, BoardIntent::ChooseMoveHighlight);
    answered(&harness);
    assert_eq!(
        keys_in(&harness, "Sprint 15"),
        picked(&mix, &[0, 2, 5, 6])
            .into_iter()
            .chain([mix.working.clone()])
            .collect::<Vec<_>>()
    );

    clear(&harness);
    select_all(&harness, &[&mix.keys[6], &mix.keys[5]]);
    selection_menu(&harness, false);
    assert_eq!(menu(&harness).unwrap().title, "Move 2 issues to");
}

#[test]
fn a_menu_over_two_sections_offers_each_of_them() {
    let (_, mix, harness) = opened();
    select_all(&harness, &[&mix.keys[6], &mix.keys[5]]);

    selection_menu(&harness, false);

    let names: Vec<String> = items(&harness).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["Sprint 14", "Sprint 15", "Sprint 16", "Backlog"]);
}

#[test]
fn the_selection_menu_closes_when_the_selection_changes() {
    let (_, mix, harness) = opened();
    select_all(&harness, &[&mix.keys[0], &mix.keys[6]]);
    selection_menu(&harness, false);

    toggle(&harness, &mix.keys[1]);

    assert_eq!(menu(&harness), None);
    intent(&harness, BoardIntent::ChooseMoveHighlight);
    assert_eq!(moves(&harness), 0);
}

#[test]
fn a_selection_of_one_moves_like_a_single_issue_and_clears() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[6];
    toggle(&harness, key);

    selection_menu(&harness, false);
    let from_bar = menu(&harness).unwrap();
    row_menu(&harness, key);
    let from_row = menu(&harness).unwrap();

    for held in [&from_bar, &from_row] {
        assert_eq!(held.title, format!("Move {key} to"));
    }
    let names: Vec<String> = items(&harness).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["Sprint 14", "Sprint 15", "Sprint 16"]);

    move_selection(&harness, TO_15);
    answered(&harness);

    assert_eq!(
        message_text(&harness),
        Some(format!("{key} moved to Sprint 15"))
    );
    assert_eq!(bar(&harness), None);
    assert_eq!(ticked(&harness), Vec::<String>::new());

    toggle(&harness, key);
    fake.clear_requests();
    move_to(&harness, &mix.keys[1], TO_16);
    answered(&harness);

    assert_eq!(writes(&fake), [vec![mix.keys[1].clone()]]);
    assert_eq!(ticked(&harness), picked(&mix, &[6]));
}

#[test]
fn a_move_of_several_shows_at_once_with_every_count() {
    let (fake, mix, harness) = opened();
    let moving = picked(&mix, &[0, 2, 6]);
    select_all(&harness, &moving.iter().collect::<Vec<_>>());
    let held = hold_batch(&fake, &moving);

    move_selection(&harness, TO_15);

    assert_eq!(bar(&harness), None);
    assert_eq!(backlog_view(&harness).selection, None);
    assert_eq!(
        keys_in(&harness, "Sprint 15"),
        [
            mix.keys[5].clone(),
            mix.working.clone(),
            moving[0].clone(),
            moving[1].clone(),
            moving[2].clone(),
        ]
    );
    assert_eq!(marked(&harness), moving);
    assert_eq!(tally(&harness, "Sprint 15"), text("4 1 0", "5 issues"));
    assert_eq!(tally(&harness, "Sprint 14"), text("1 1 1", "3 issues"));
    assert_backlog_emptied(&harness);
    held.release();
}

#[test]
fn the_empty_lines_follow_a_move_and_its_return() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[6];
    let lines = |harness: &CoreHarness| {
        ["Sprint 16", "Backlog"].map(|name| drawn_section(harness, name).empty)
    };
    let sprint_empty = Some(copy::sprint_section_empty("Sprint 16"));
    let backlog_empty = Some(copy::BACKLOG_EMPTY.to_owned());
    let loaded = [sprint_empty.clone(), None];
    assert_eq!(lines(&harness), loaded);

    toggle(&harness, key);
    move_selection(&harness, TO_16);

    assert_eq!(lines(&harness), [None, backlog_empty.clone()]);
    answered(&harness);
    toggle(&harness, key);
    move_selection(&harness, BACKLOG);
    assert_eq!(lines(&harness), loaded);
    answered(&harness);

    let held = hold_batch(&fake, std::slice::from_ref(key));
    fake.refuse_next_on(Call::MoveToSprint, key, 404);
    toggle(&harness, key);
    move_selection(&harness, TO_16);
    assert_eq!(lines(&harness), [None, backlog_empty]);
    held.release();
    answered(&harness);

    assert_eq!(lines(&harness), loaded);
}

#[test]
fn a_capped_source_keeps_the_plus_through_a_move_of_many() {
    let (fake, keys, harness) = capped();
    let held = hold_batch(&fake, &batches(&keys)[0]);
    select_batched(&harness, &keys);

    move_selection(&harness, TO_16);

    assert_eq!(
        headers(&harness, "Backlog"),
        ("880+ issues".to_owned(), true)
    );
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 880+"));
    held.release();
    answered(&harness);
    settle_refresh(&harness);

    assert_eq!(
        headers(&harness, "Backlog"),
        ("1,000+ issues".to_owned(), true)
    );
    assert_eq!(keys_in(&harness, "Backlog"), keys[BATCHED..BATCHED + 1_000]);
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 1,000+"));
}

#[test]
fn a_refused_move_out_of_a_capped_source_reads_the_cap_again() {
    let (fake, keys, harness) = capped();
    fake.refuse_next_on(Call::MoveToSprint, &move_target(&batches(&keys)[0]), 404);
    select_batched(&harness, &keys);

    move_selection(&harness, TO_16);
    answered(&harness);

    assert_eq!(
        headers(&harness, "Backlog"),
        ("1,000+ issues".to_owned(), true)
    );
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 1,000+"));
}

#[test]
fn a_row_moved_into_a_capped_sprint_shows_while_saving_then_leaves() {
    let fake = FakeJira::mockup_world();
    let (moved, _) = capped_destination(&fake, CAP);
    let harness = backlog_open(&fake, "CASE");
    let held = fake.hold_on(Call::MoveToSprint, &moved);
    toggle(&harness, &moved);

    move_selection(&harness, TO_15);

    assert_eq!(
        headers(&harness, "Sprint 15"),
        ("1,001+ issues".to_owned(), true)
    );
    assert_eq!(keys_in(&harness, "Sprint 15").last(), Some(&moved));
    held.release();
    answered(&harness);
    settle_refresh(&harness);

    assert_eq!(
        headers(&harness, "Sprint 15"),
        ("1,000+ issues".to_owned(), true)
    );
    assert!(!keys_in(&harness, "Sprint 15").contains(&moved));
    assert_eq!(
        message_text(&harness),
        Some(format!("{moved} moved to Sprint 15"))
    );
}

#[test]
fn filtered_headers_change_both_numbers_and_come_back_on_a_refusal() {
    for refused in [false, true] {
        let (fake, mix, harness) = opened();
        let filters = backlog_view(&harness).bar.unwrap().filters;
        harness.send(Intent::ChooseType {
            id: type_id(filters, "Task"),
        });
        let read = |harness: &CoreHarness| {
            ["Sprint 14", "Sprint 15", "Backlog"]
                .map(|name| drawn_section(harness, name).count_text)
        };
        let before = ["2 of 5 issues", "0 of 2 issues", "1 of 1 issue"].map(str::to_owned);
        assert_eq!(read(&harness), before);
        let moving = picked(&mix, &[2, 6]);
        select_all(&harness, &moving.iter().collect::<Vec<_>>());
        if refused {
            fake.refuse_next_on(Call::MoveToSprint, &move_target(&moving), 404);
        }
        let held = hold_batch(&fake, &moving);

        move_selection(&harness, TO_15);

        assert_eq!(
            read(&harness),
            ["1 of 4 issues", "2 of 4 issues", "0 issues"].map(str::to_owned)
        );
        assert_eq!(tally(&harness, "Sprint 14").0, "0 0 1");
        assert_eq!(tally(&harness, "Sprint 15").0, "2 0 0");
        assert_eq!(
            drawn_section(&harness, "Backlog").empty.as_deref(),
            Some(copy::BACKLOG_EMPTY)
        );
        held.release();
        answered(&harness);
        if refused {
            assert_eq!(read(&harness), before);
        }
    }
}

#[test]
fn two_moves_in_flight_end_on_their_own_answers() {
    let (fake, mix, harness) = opened();
    let slow = picked(&mix, &[0, 1]);
    let quick = &mix.keys[6];
    let held = hold_batch(&fake, &slow);
    fake.refuse_next_on(Call::MoveToSprint, quick, 404);
    select_all(&harness, &slow.iter().collect::<Vec<_>>());
    move_selection(&harness, TO_16);
    move_to(&harness, quick, TO_15);
    harness.settle_until(|_| marked(&harness) == slow);

    refresh_done(&harness);

    assert_eq!(keys_in(&harness, "Backlog"), std::slice::from_ref(quick));
    assert_eq!(keys_in(&harness, "Sprint 16"), slow);
    assert_eq!(marked(&harness), slow);
    for key in &slow {
        let held_row = row(&harness, key);
        assert_eq!(held_row.checkbox, None);
        assert_eq!(
            (held_row.move_to, held_row.targets.len()),
            (MoveControl::Saving, 0)
        );
        toggle(&harness, key);
        row_menu(&harness, key);
        move_to(&harness, key, BACKLOG);
    }
    selection_menu(&harness, true);
    assert_eq!(menu(&harness), None);
    assert_eq!(bar(&harness), None);
    assert_eq!(moves(&harness), 2);
    held.release();
}

#[test]
fn a_second_selection_moves_while_the_first_saves_and_each_ends_alone() {
    for refused in [false, true] {
        let (fake, mix, harness) = opened();
        let first = picked(&mix, &[0, 2, 6]);
        let second = picked(&mix, &[1, 3]);
        let held = hold_batch(&fake, &first);
        if refused {
            fake.refuse_next_on(Call::MoveToSprint, &move_target(&first), 404);
        }
        select_all(&harness, &first.iter().collect::<Vec<_>>());
        move_selection(&harness, TO_15);
        let other = hold_batch(&fake, &second);
        select_all(&harness, &second.iter().collect::<Vec<_>>());
        move_selection(&harness, TO_16);

        await_sent(&harness, Call::MoveToSprint, 2);
        assert_eq!(marked(&harness).len(), 5);
        toggle(&harness, &mix.keys[5]);
        held.release();
        harness.settle_until(|_| marked(&harness) == second);

        if refused {
            assert_eq!(message_text(&harness), Some(many_returned(3)));
            assert_eq!(
                ticked(&harness),
                picked(&mix, &[0, 2, 5, 6]),
                "the returned rows are ticked beside the one picked meanwhile"
            );
        } else {
            assert_eq!(
                message_text(&harness),
                Some("Moved 3 issues to Sprint 15".to_owned())
            );
            assert_eq!(ticked(&harness), picked(&mix, &[5]));
        }
        other.release();
        answered(&harness);
        assert_eq!(keys_in(&harness, "Sprint 16"), second);
    }
}

#[test]
fn a_confirmed_move_of_several_rereads_once_and_settles_in_rank_order() {
    let (fake, mix, harness) = opened();
    let moving = picked(&mix, &[0, 2, 6]);
    select_all(&harness, &moving.iter().collect::<Vec<_>>());

    move_selection(&harness, TO_15);
    answered(&harness);

    let mut calls = sent_calls(&fake);
    calls.sort_by_key(|call| format!("{call:?}"));
    assert_eq!(
        calls,
        [
            Call::BoardBacklog,
            Call::MoveToSprint,
            Call::SprintIssues,
            Call::SprintIssues
        ]
    );
    assert_eq!(
        keys_in(&harness, "Sprint 15"),
        [
            mix.keys[0].clone(),
            mix.keys[2].clone(),
            mix.keys[5].clone(),
            mix.keys[6].clone(),
            mix.working.clone(),
        ]
    );
    assert_eq!(
        message_text(&harness),
        Some("Moved 3 issues to Sprint 15".to_owned())
    );
    assert_toast_clears_after(&harness, Duration::from_millis(2_600));
    let settled = backlog_sections(&harness);
    let reloaded = backlog_open(&fake, "CASE");
    assert_eq!(backlog_sections(&reloaded), settled);

    select_all(&reloaded, &moving.iter().collect::<Vec<_>>());
    move_selection(&reloaded, BACKLOG);
    answered(&reloaded);
    assert_eq!(
        message_text(&reloaded),
        Some("Moved 3 issues to the backlog".to_owned())
    );
    assert_eq!(keys_in(&reloaded, "Backlog"), moving);
    let again = backlog_open(&fake, "CASE");
    assert_eq!(keys_in(&again, "Backlog"), moving);
}

#[test]
fn issues_already_in_the_destination_stay_out_of_the_call() {
    let (fake, mix, harness) = opened();
    select_all(&harness, &[&mix.keys[5], &mix.keys[6]]);

    move_selection(&harness, TO_15);
    answered(&harness);

    assert_eq!(writes(&fake), [vec![mix.keys[6].clone()]]);
    assert_eq!(
        message_text(&harness),
        Some(format!("{} moved to Sprint 15", mix.keys[6]))
    );
}

#[test]
fn many_issues_go_in_calls_of_fifty_one_after_another() {
    let (fake, keys, harness) = capped();
    let sent = batches(&keys);
    let holds: Vec<Held> = sent.iter().map(|batch| hold_batch(&fake, batch)).collect();
    select_batched(&harness, &keys);
    assert_eq!(bar(&harness).as_deref(), Some("120 selected"));

    move_selection(&harness, TO_16);

    for (at, held) in holds.into_iter().enumerate() {
        await_sent(&harness, Call::MoveToSprint, at + 1);
        harness.settle();
        assert_eq!(writes(&fake), sent[..=at]);
        held.release();
    }
    answered(&harness);

    assert_eq!(writes(&fake), sent);
    assert_eq!(sent.iter().map(Vec::len).collect::<Vec<_>>(), [50, 50, 20]);
    assert_eq!(
        drawn_section(&harness, "Sprint 16").count_text,
        "120 issues"
    );
    assert_eq!(
        message_text(&harness),
        Some("Moved 120 issues to Sprint 16".to_owned())
    );
}

#[derive(Debug, Clone)]
enum Break {
    Refused(u16),
    Dropped(JiraError),
}

fn break_second_batch(fake: &FakeJira, keys: &[String], broken: &Break) {
    let target = move_target(&batches(keys)[1]);
    match broken {
        Break::Refused(status) => fake.refuse_next_on(Call::MoveToSprint, &target, *status),
        Break::Dropped(error) => fake.fail_next_on(Call::MoveToSprint, &target, error.clone()),
    }
}

#[test]
fn a_failed_batch_returns_the_whole_move_with_one_toast_and_no_more_calls() {
    for broken in [
        Break::Refused(404),
        Break::Dropped(JiraError::Unreachable),
        Break::Dropped(rate_limited(Some(1))),
    ] {
        let (fake, keys, harness) = capped();
        let before = backlog_sections(&harness);
        break_second_batch(&fake, &keys, &broken);
        select_batched(&harness, &keys);

        move_selection(&harness, TO_16);
        answered(&harness);

        assert_eq!(
            message_text(&harness),
            Some("120 issues did not move. They are back where they were.".to_owned()),
            "{broken:?}"
        );
        assert_eq!(
            sent_calls(&fake),
            [Call::MoveToSprint, Call::MoveToSprint],
            "{broken:?}"
        );
        let mut ticked_again = before.clone();
        for held_row in ticked_again
            .iter_mut()
            .flat_map(|section| &mut section.rows)
        {
            if keys[..BATCHED].contains(&held_row.key) {
                held_row.checkbox = Some(true);
                held_row.selected = true;
            }
        }
        assert_eq!(backlog_sections(&harness), ticked_again, "{broken:?}");
        assert_eq!(keys_in(&harness, "Backlog"), keys[..1_000]);
        assert_eq!(
            headers(&harness, "Backlog"),
            ("1,000+ issues".to_owned(), true)
        );
        assert_eq!(drawn_section(&harness, "Sprint 16").count_text, "0 issues");
        assert_eq!(ticked(&harness), keys[..BATCHED]);
        assert_eq!(bar(&harness).as_deref(), Some("120 selected"));
        assert_toast_clears_at_four_seconds(&harness);
        harness.advance(Duration::from_secs(60));
        assert_eq!(moves(&harness), 2, "{broken:?}");

        refresh_done(&harness);

        assert_eq!(keys_in(&harness, "Sprint 16"), keys[..MOVE_LIMIT]);
        assert_eq!(drawn_section(&harness, "Sprint 16").count_text, "50 issues");
        assert_eq!(keys_in(&harness, "Backlog")[0], keys[MOVE_LIMIT]);
    }
}

#[test]
fn a_401_on_a_later_batch_signs_out_with_no_move_toast() {
    let (fake, keys, harness) = capped();
    break_second_batch(&fake, &keys, &Break::Refused(401));
    select_batched(&harness, &keys);

    move_selection(&harness, TO_16);

    signed_out_quietly(&harness);
    assert_eq!(harness.keychain.token(), None);
    assert_eq!(sent_calls(&fake), [Call::MoveToSprint, Call::MoveToSprint]);
    harness.sign_in();
    harness.settle();
    show_board(&harness);
    show_backlog(&harness);
    backlog_loaded(&harness);
    assert_eq!(bar(&harness), None);
}

#[test]
fn a_read_between_batches_does_not_keep_the_accepted_rows_in_the_destination() {
    let (fake, keys, harness) = capped();
    let sent = batches(&keys);
    let held = hold_batch(&fake, &sent[1]);
    break_second_batch(&fake, &keys, &Break::Refused(404));
    select_batched(&harness, &keys);
    move_selection(&harness, TO_16);
    await_sent(&harness, Call::MoveToSprint, 2);
    refresh_done(&harness);

    held.release();
    answered(&harness);

    assert_eq!(keys_in(&harness, "Backlog")[..BATCHED], keys[..BATCHED]);
    assert_eq!(keys_in(&harness, "Sprint 16"), Vec::<String>::new());
    refresh_done(&harness);
    assert_eq!(keys_in(&harness, "Sprint 16"), sent[0]);
}

#[test]
fn the_pane_sprint_field_follows_a_move_of_several() {
    for refused in [false, true] {
        let (fake, mix, harness) = opened();
        let moving = picked(&mix, &[0, 2, 6]);
        open_row(&harness, &mix.keys[2]);
        select_all(&harness, &moving.iter().collect::<Vec<_>>());
        if refused {
            fake.refuse_next_on(Call::MoveToSprint, &move_target(&moving), 404);
        }
        let held = hold_batch(&fake, &moving);

        move_selection(&harness, TO_15);

        assert!(saving(&harness, SPRINT));
        open_field(&harness, SPRINT);
        assert_eq!(support::properties(&harness).list, None);
        held.release();
        done(&harness, SPRINT);
        answered(&harness);

        let held_in = if refused { "Sprint 14" } else { "Sprint 15" };
        assert_eq!(value(&harness, SPRINT), field_text(held_in));
        assert_eq!(named(&harness, SPRINT).control, PropertyControl::Pick);
        assert_eq!(pane_view(&harness).key, mix.keys[2]);
    }
}

#[test]
fn a_done_issue_of_the_active_sprint_stays_when_the_rest_leave() {
    let (fake, mix, harness) = opened();
    toggle(&harness, &mix.keys[0]);
    range(&harness, &mix.keys[4]);
    range(&harness, &mix.keys[3]);

    move_selection(&harness, TO_15);
    answered(&harness);

    assert_eq!(writes(&fake), [picked(&mix, &[0, 1, 2, 3])]);
    assert_eq!(keys_in(&harness, "Sprint 14"), picked(&mix, &[4]));
    assert_eq!(tally(&harness, "Sprint 14"), text("0 0 1", "1 issue"));
}

#[test]
fn the_board_follows_a_move_of_several_after_the_last_batch() {
    let (fake, mix, harness) = single_active_after_the_board();
    let into = [mix.keys[5].clone(), mix.working.clone()];
    let held = hold_batch(&fake, &into);
    select_all(&harness, &into.iter().collect::<Vec<_>>());
    move_selection(&harness, TO_14);
    harness.send(show_tab(BoardTab::Board));
    board_loaded(&harness);
    let on_board = |harness: &CoreHarness| -> Vec<String> {
        let mut keys: Vec<String> = ["To Do", "In Progress", "Done"]
            .into_iter()
            .flat_map(|name| column_keys(harness, name))
            .filter(|key| into.contains(key))
            .collect();
        keys.sort();
        keys
    };
    assert_eq!(on_board(&harness), Vec::<String>::new());
    let before = board_content(&harness);

    show_backlog(&harness);
    backlog_loaded(&harness);
    held.release();
    answered(&harness);
    harness.send(show_tab(BoardTab::Board));
    board_loaded(&harness);

    assert_ne!(board_content(&harness), before);
    let mut expected = into.to_vec();
    expected.sort();
    assert_eq!(on_board(&harness), expected);

    show_backlog(&harness);
    backlog_loaded(&harness);
    for key in keys_in(&harness, "Sprint 14") {
        toggle(&harness, &key);
    }
    move_selection(&harness, TO_16);
    answered(&harness);
    harness.send(show_tab(BoardTab::Board));
    board_loaded(&harness);

    assert_eq!(on_board(&harness), Vec::<String>::new());
    assert_eq!(empty_line(&harness), Some(copy::sprint_empty("Sprint 14")));
}

#[test]
fn the_selection_lives_through_tabs_refresh_and_collapse() {
    let (fake, mix, harness) = opened();
    select_all(&harness, &[&mix.keys[0], &mix.keys[1], &mix.keys[2]]);

    harness.send(show_tab(BoardTab::Board));
    board_loaded(&harness);
    harness.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
    show_board(&harness);
    show_backlog(&harness);
    backlog_loaded(&harness);
    assert_eq!(bar(&harness).as_deref(), Some("3 selected"));

    harness.send(toggle_of(TO_14));
    assert_eq!(bar(&harness).as_deref(), Some("3 selected"));
    assert!(
        drawn_section(&harness, "Sprint 14")
            .folded
            .iter()
            .take(3)
            .all(|held| held.picked)
    );
    harness.send(toggle_of(TO_14));

    set_status(&fake, &mix.keys[2], "Done");
    forget_issue(&fake, &mix.keys[1]);
    refresh_done(&harness);

    assert_eq!(bar(&harness).as_deref(), Some("1 selected"));
    assert_eq!(ticked(&harness), picked(&mix, &[0]));
}

#[test]
fn a_row_menu_stays_open_when_the_selection_changes() {
    let (_, mix, harness) = opened();
    row_menu(&harness, &mix.keys[1]);
    let open = menu(&harness);

    toggle(&harness, &mix.keys[0]);

    assert!(open.is_some());
    assert_eq!(menu(&harness), open);
}

#[test]
fn a_priority_save_keeps_the_issue_selected_with_its_checkbox() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[6];
    toggle(&harness, key);
    open_row(&harness, key);
    let held = fake.hold_on(Call::EditIssue, key);

    pick(&harness, "Priority", "Low");

    assert!(saving(&harness, "Priority"));
    assert_eq!(ticked(&harness), picked(&mix, &[6]));
    assert_eq!(row(&harness, key).checkbox, Some(true));
    held.release();
    done(&harness, "Priority");
}

#[test]
fn a_pane_pick_and_a_filter_drop_an_issue_from_the_selection_for_good() {
    let (fake, mix, harness) = opened();
    select_all(&harness, &[&mix.keys[0], &mix.keys[6]]);
    let _held = fake.hold_on(Call::MoveToSprint, &mix.keys[6]);
    open_row(&harness, &mix.keys[6]);
    pick(&harness, SPRINT, "Sprint 16");

    assert_eq!(ticked(&harness), picked(&mix, &[0]));

    toggle(&harness, &mix.keys[2]);
    harness.send(Intent::SetFilterText {
        text: "rollout".to_owned(),
    });
    assert_eq!(bar(&harness).as_deref(), Some("1 selected"));
    harness.send(Intent::ClearFilters);

    assert_eq!(ticked(&harness), picked(&mix, &[2]));
}

#[test]
fn a_project_switch_drops_the_selection() {
    let (fake, mix) = mix_world();
    set_boards(
        &fake,
        "OPS",
        vec![BoardDef::new(
            9,
            "OPS board",
            "scrum",
            &[("To Do", &["10001"])],
        )],
    );
    let harness = backlog_open(&fake, "CASE");
    toggle(&harness, &mix.keys[0]);

    select_project(&harness, "OPS");
    harness.settle();
    show_backlog(&harness);
    backlog_loaded(&harness);
    assert_eq!(bar(&harness), None);
    select_project(&harness, "CASE");
    harness.settle();
    show_backlog(&harness);
    backlog_loaded(&harness);

    assert_eq!(bar(&harness), None);
}

#[test]
fn moves_write_only_the_two_move_calls_and_leave_every_field() {
    let (fake, mix, harness) = opened();
    let moving = picked(&mix, &[0, 2, 6]);
    let fields = |fake: &FakeJira, key: &str| -> Value {
        fake.with_world(|world| world.read_issue(key, Some("*all"), None).unwrap().body)
    };
    let before: Vec<Value> = moving.iter().map(|key| fields(&fake, key)).collect();

    for to in [TO_15, BACKLOG] {
        select_all(&harness, &moving.iter().collect::<Vec<_>>());
        move_selection(&harness, to);
        answered(&harness);
    }

    for (key, before) in moving.iter().zip(before) {
        let after = fields(&fake, key);
        for name in [
            "status", "assignee", "labels", "parent", "priority", "summary", "project",
        ] {
            assert_eq!(
                after["fields"][name], before["fields"][name],
                "{key} {name}"
            );
        }
    }
    for call in sent_calls(&fake) {
        assert!(
            matches!(
                call,
                Call::MoveToSprint | Call::MoveToBacklog | Call::SprintIssues | Call::BoardBacklog
            ),
            "{call:?}"
        );
    }
    assert!(writes(&fake).iter().all(|keys| keys.len() <= MOVE_LIMIT));
    assert_eq!(
        sent_details(&fake, Call::MoveToBacklog),
        [json!({ "issues": moving }).to_string()]
    );
}

#[test]
fn a_run_writes_its_own_project_and_goes_on_after_a_switch() {
    let (fake, keys, harness) = capped();
    set_boards(
        &fake,
        "OPS",
        vec![BoardDef::new(
            9,
            "OPS board",
            "scrum",
            &[("To Do", &["10001"])],
        )],
    );
    let sent = batches(&keys);
    let held = hold_batch(&fake, &sent[0]);
    select_batched(&harness, &keys);
    move_selection(&harness, TO_16);
    select_project(&harness, "OPS");
    harness.settle();
    show_backlog(&harness);
    backlog_loaded(&harness);
    let elsewhere = backlog_sections(&harness);

    held.release();
    await_sent(&harness, Call::MoveToSprint, 3);
    harness.settle();

    assert_eq!(writes(&fake), sent);
    assert_eq!(backlog_sections(&harness), elsewhere);
}

#[test]
fn a_refusal_of_several_that_quotes_the_token_never_shows_or_logs_it() {
    let log = captured_log();
    let (fake, mix, harness) = opened();
    let moving = picked(&mix, &[0, 6]);
    select_all(&harness, &moving.iter().collect::<Vec<_>>());
    fake.fail_next(
        Call::MoveToSprint,
        JiraError::status(500, vec![format!("Rejected {TEST_TOKEN}")]),
    );

    move_selection(&harness, TO_15);
    answered(&harness);

    support::assert_token_stays_out(&harness, log.path());
    assert_eq!(message_text(&harness), Some(many_returned(2)));
}
