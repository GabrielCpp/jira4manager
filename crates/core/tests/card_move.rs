#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::snapshot::{
    BoardContent, BoardIntent, CardView, ColumnView, PaneBody, PickerView, Screen, Snapshot,
    ViewKind,
};
use j4m_core::test_support::{
    CoreHarness, NO_ANSWER, TEST_SITE, TEST_TOKEN, await_sent, board_card as card,
    board_content as content, board_loaded as loaded, board_of, board_open as open_board,
    column_counts as counts, column_keys, drawn_card, drawn_columns as columns, empty_line,
    named_columns, open_board_card, sent_calls as calls, sent_details,
};
use j4m_core::{CoreEvent, Intent, copy};
use jira_api::fake::scenarios::{self, add_issue, set_status};
use jira_api::fake::world::ScreenKind;
use jira_api::fake::{Call, FakeJira};
use jira_api::{FieldError, JiraError};
use support::{
    MILLI, assert_token_stays_out, captured_log, count, just_under, message_text, pane_view,
    pick_status, picker_disabled, token_echoes, type_text,
};

const TO_DO: usize = 0;
const IN_PROGRESS: usize = 1;
const DONE: usize = 2;
const SIGN_IN_TOAST: Duration = Duration::from_secs(5);

struct Board {
    fake: FakeJira,
    harness: CoreHarness,
    keys: [String; 3],
}

fn ranked() -> Board {
    let fake = FakeJira::mockup_world();
    let keys = scenarios::card_move_rank(&fake);
    let harness = open_board(&fake, "CASE1");
    harness.advance(SIGN_IN_TOAST);
    fake.clear_requests();
    Board {
        fake,
        harness,
        keys,
    }
}

fn ops(arrange: impl FnOnce(&FakeJira)) -> (FakeJira, CoreHarness) {
    let fake = FakeJira::mockup_world();
    scenarios::ops_tasks(&fake, 4);
    arrange(&fake);
    let harness = open_board(&fake, "OPS");
    harness.advance(SIGN_IN_TOAST);
    fake.clear_requests();
    (fake, harness)
}

fn move_to(harness: &CoreHarness, key: &str, column: usize) {
    harness.send(Intent::Board(BoardIntent::MoveCard {
        key: key.to_owned(),
        column,
    }));
}

fn drawn(board: &Board, held: [&[usize]; 3]) -> Vec<(String, Vec<String>)> {
    let keys = held.map(|column| {
        column
            .iter()
            .map(|at| board.keys[*at].as_str())
            .collect::<Vec<_>>()
    });
    named_columns(&[
        ("To Do", &keys[0]),
        ("In Progress", &keys[1]),
        ("Done", &keys[2]),
    ])
}

fn column_views(snapshot: &Snapshot) -> Vec<ColumnView> {
    match board_of(snapshot).map(|board| &board.content) {
        Some(BoardContent::Columns { columns, .. }) => columns.clone(),
        _ => Vec::new(),
    }
}

fn card_in(snapshot: &Snapshot, key: &str) -> Option<(String, CardView)> {
    column_views(snapshot).into_iter().find_map(|column| {
        let card = column.cards.into_iter().find(|card| card.key == key)?;
        Some((column.name, card))
    })
}

fn drop_lines(harness: &CoreHarness) -> Vec<Option<String>> {
    column_views(&harness.snapshot())
        .into_iter()
        .map(|column| column.drop_line)
        .collect()
}

fn movable(harness: &CoreHarness) -> bool {
    matches!(
        content(harness),
        BoardContent::Columns { movable: true, .. }
    )
}

fn settled(harness: &CoreHarness, key: &str) {
    harness.settle_until(|snapshot| card_in(snapshot, key).is_none_or(|(_, card)| !card.saving));
    harness.settle();
}

fn assert_returned_with(published: &[Snapshot], key: &str, home: &str, text: &str) {
    let saving = published
        .iter()
        .position(|snapshot| card_in(snapshot, key).is_some_and(|(_, card)| card.saving))
        .unwrap_or_else(|| panic!("{key} was never drawn saving"));
    let after = &published[saving..];
    let returned = after
        .iter()
        .position(|snapshot| card_in(snapshot, key).is_none_or(|(_, card)| !card.saving))
        .unwrap_or_else(|| panic!("{key} never returned"));
    for snapshot in &after[..returned] {
        assert_ne!(
            snapshot
                .message
                .as_ref()
                .map(|message| message.text.as_str()),
            Some(text)
        );
    }
    let frame = &after[returned];
    assert_eq!(
        (
            card_in(frame, key).map(|(column, _)| column),
            frame.message.as_ref().map(|message| message.text.as_str())
        ),
        (Some(home.to_owned()), Some(text))
    );
}

fn status_id(fake: &FakeJira, key: &str, status: &str) -> String {
    offered(fake, key, status)["to"]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn offered(fake: &FakeJira, key: &str, status: &str) -> serde_json::Value {
    let body = fake
        .with_world(|world| world.transitions(key))
        .map_or_else(|refusal| panic!("{}", refusal.status), |answer| answer.body);
    body["transitions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|held| held["to"]["name"] == status)
        .cloned()
        .unwrap_or_else(|| panic!("no transition to {status}"))
}

fn offered_id(fake: &FakeJira, key: &str, status: &str) -> String {
    offered(fake, key, status)["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn a_move_draws_the_card_in_the_destination_before_any_answer_and_the_read_back_settles_it() {
    let board = ranked();
    let [first, second, third] = board.keys.clone();
    assert_eq!(columns(&board.harness), drawn(&board, [&[0, 2], &[1], &[]]));
    let id = offered_id(&board.fake, &second, "To Do");
    let held = board.fake.hold_on(Call::Transitions, &second);

    move_to(&board.harness, &second, TO_DO);

    let moved = drawn(&board, [&[0, 1, 2], &[], &[]]);
    assert_eq!(columns(&board.harness), moved);
    assert_eq!(counts(&board.harness), ["3", "0", "0"]);
    let saving = card(&board.harness, &second);
    assert!(saving.saving);
    assert!(
        saving.label_text.ends_with(", saving"),
        "{}",
        saving.label_text
    );
    assert!(!card(&board.harness, &first).saving && !card(&board.harness, &third).saving);
    assert_eq!(
        drop_lines(&board.harness),
        [
            None,
            Some(copy::DROP_ISSUES_HERE.to_owned()),
            Some(copy::DROP_ISSUES_HERE.to_owned())
        ]
    );

    held.release();
    settled(&board.harness, &second);

    assert_eq!(columns(&board.harness), moved);
    let confirmed = card(&board.harness, &second);
    assert!(!confirmed.saving);
    assert!(!confirmed.label_text.ends_with(", saving"));
    assert_eq!(
        calls(&board.fake),
        [Call::Transitions, Call::RunTransition, Call::ReadStatus]
    );
    assert_eq!(sent_details(&board.fake, Call::RunTransition), [id]);
    assert_eq!(message_text(&board.harness), None);
    open_board_card(&board.harness, &second);
    board.harness.settle();
    assert_eq!(pane_view(&board.harness).status, "To Do");
}

#[test]
fn the_move_lands_on_the_first_status_of_the_column_that_an_offer_reaches() {
    let (fake, harness) = ops(|fake| scenarios::blocked_column(fake, "OPS"));
    let id = offered_id(&fake, "OPS-4", "In Progress");

    move_to(&harness, "OPS-4", IN_PROGRESS);
    settled(&harness, "OPS-4");

    assert_eq!(sent_details(&fake, Call::RunTransition), [id]);
    assert_eq!(column_keys(&harness, "In Progress"), ["OPS-4"]);
    assert_eq!(message_text(&harness), None);
}

#[test]
fn a_read_back_in_another_column_settles_the_card_there_and_an_undrawn_status_removes_it() {
    for (status, expected) in [("Done", Some("Done")), ("Backlog", None)] {
        let board = ranked();
        let third = board.keys[2].clone();
        let held = board.fake.hold_on(Call::ReadStatus, &third);
        move_to(&board.harness, &third, IN_PROGRESS);
        await_sent(&board.harness, Call::ReadStatus, 1);
        assert!(card(&board.harness, &third).saving);

        set_status(&board.fake, &third, status);
        held.release();
        settled(&board.harness, &third);

        let column = card_in(&board.harness.snapshot(), &third).map(|(column, _)| column);
        assert_eq!(column.as_deref(), expected, "{status}");
        assert_eq!(message_text(&board.harness), None, "{status}");
    }
}

#[test]
fn a_failed_read_back_returns_the_card_with_the_unconfirmed_toast_in_one_frame() {
    for answers in [true, false] {
        let board = ranked();
        let first = board.keys[0].clone();
        let held = if answers {
            board.fake.refuse_next_on(Call::ReadStatus, &first, 500);
            None
        } else {
            Some(board.fake.hold_on(Call::ReadStatus, &first))
        };
        let _ = board.harness.published();

        move_to(&board.harness, &first, DONE);
        if !answers {
            await_sent(&board.harness, Call::ReadStatus, 1);
            board.harness.advance(just_under(NO_ANSWER));
            assert!(card(&board.harness, &first).saving);
            board.harness.advance(MILLI);
        }
        settled(&board.harness, &first);

        let text = if answers {
            format!("The move of {first} could not be confirmed (HTTP 500).")
        } else {
            format!("The move of {first} could not be confirmed (Jira could not be reached).")
        };
        assert_returned_with(&board.harness.published(), &first, "To Do", &text);
        assert_eq!(columns(&board.harness), drawn(&board, [&[0, 2], &[1], &[]]));
        assert_eq!(counts(&board.harness), ["2", "1", "0"]);
        drop(held);
    }
}

#[test]
fn a_move_with_no_reachable_status_writes_nothing_and_returns_the_card() {
    let (fake, harness) = ops(|fake| {
        set_status(fake, "OPS-1", "Done");
        scenarios::closed_route(fake, "OPS", "Done", "To Do");
    });
    let before = (columns(&harness), counts(&harness));
    let _ = harness.published();

    move_to(&harness, "OPS-1", TO_DO);
    settled(&harness, "OPS-1");

    let text = "OPS-1 cannot move from Done to To Do";
    assert_returned_with(&harness.published(), "OPS-1", "Done", text);
    assert_eq!((columns(&harness), counts(&harness)), before);
    let message = harness.snapshot().message.unwrap();
    assert_eq!((message.dismiss, message.browse), (true, None));
    assert_eq!(calls(&fake), [Call::Transitions]);
}

#[derive(Debug, Clone, Copy)]
enum Fails {
    Deleted,
    Refused(u16),
    NoAnswer,
}

#[test]
fn a_failed_offer_read_returns_the_card_with_the_status_and_is_not_retried() {
    for (fails, said) in [
        (Fails::Deleted, " (HTTP 404)."),
        (Fails::Refused(429), " (HTTP 429)."),
        (Fails::Refused(503), " (HTTP 503)."),
        (Fails::NoAnswer, ": Jira could not be reached."),
    ] {
        let board = ranked();
        let first = board.keys[0].clone();
        let held = match fails {
            Fails::Deleted => {
                scenarios::forget_issue(&board.fake, &first);
                None
            }
            Fails::Refused(status) => {
                board.fake.refuse_next_on(Call::Transitions, &first, status);
                None
            }
            Fails::NoAnswer => Some(board.fake.hold_on(Call::Transitions, &first)),
        };
        let _ = board.harness.published();

        move_to(&board.harness, &first, DONE);
        if held.is_some() {
            board.harness.advance(just_under(NO_ANSWER));
            assert!(card(&board.harness, &first).saving);
            board.harness.advance(MILLI);
        }
        settled(&board.harness, &first);

        let text = format!("Could not move {first}{said}");
        assert_returned_with(&board.harness.published(), &first, "To Do", &text);
        assert_eq!(board.harness.snapshot().message.unwrap().browse, None);
        board.harness.advance(Duration::from_secs(60));
        assert_eq!(calls(&board.fake), [Call::Transitions], "{fails:?}");
        drop(held);

        move_to(&board.harness, &first, DONE);
        board.harness.settle();
        assert_eq!(count(&board.harness, Call::Transitions), 2, "{fails:?}");
    }
}

#[test]
fn a_refused_or_unanswered_write_returns_the_card_and_a_new_move_sends_anew() {
    for (fails, said) in [
        (Some(400), " (HTTP 400)."),
        (Some(429), " (HTTP 429)."),
        (Some(503), " (HTTP 503)."),
        (None, ": Jira could not be reached."),
    ] {
        let board = ranked();
        let first = board.keys[0].clone();
        let held = match fails {
            Some(status) if status != 400 => {
                board
                    .fake
                    .refuse_next_on(Call::RunTransition, &first, status);
                None
            }
            Some(_) | None => Some(board.fake.hold_on(Call::RunTransition, &first)),
        };
        let _ = board.harness.published();

        move_to(&board.harness, &first, IN_PROGRESS);
        await_sent(&board.harness, Call::RunTransition, 1);
        let held = match (fails, held) {
            (Some(400), Some(held)) => {
                set_status(&board.fake, &first, "In Progress");
                held.release();
                None
            }
            (None, held) => {
                board.harness.advance(NO_ANSWER);
                held
            }
            (_, held) => held,
        };
        settled(&board.harness, &first);

        let text = format!("Could not move {first}{said}");
        assert_returned_with(&board.harness.published(), &first, "To Do", &text);
        assert_eq!(board.harness.snapshot().message.unwrap().browse, None);
        board.harness.advance(Duration::from_secs(60));
        assert_eq!(
            calls(&board.fake),
            [Call::Transitions, Call::RunTransition],
            "{fails:?}"
        );
        drop(held);
        set_status(&board.fake, &first, "To Do");

        move_to(&board.harness, &first, IN_PROGRESS);
        settled(&board.harness, &first);
        assert_eq!(count(&board.harness, Call::Transitions), 2, "{fails:?}");
        assert_eq!(count(&board.harness, Call::RunTransition), 2, "{fails:?}");
        assert!(column_keys(&board.harness, "In Progress").contains(&first));
    }
}

#[test]
fn a_screen_with_required_fields_and_no_default_stops_the_move_with_a_browser_toast() {
    let (fake, harness) = ops(|fake| {
        set_status(fake, "OPS-2", "In Progress");
        scenarios::required_pair_screen(fake, "OPS");
    });
    let _ = harness.published();

    move_to(&harness, "OPS-2", DONE);
    settled(&harness, "OPS-2");

    let text = "OPS-2 needs Resolution, Fix versions to move to Done";
    assert_returned_with(&harness.published(), "OPS-2", "In Progress", text);
    let message = harness.snapshot().message.unwrap();
    assert_eq!(
        (message.dismiss, message.browse.as_deref()),
        (true, Some("OPS-2"))
    );
    assert_eq!(calls(&fake), [Call::Transitions]);

    harness.send(Intent::OpenInBrowser {
        key: "OPS-2".to_owned(),
    });
    assert_eq!(message_text(&harness).as_deref(), Some(text));
    assert!(
        harness
            .events()
            .contains(&CoreEvent::OpenUrl(format!("{TEST_SITE}/browse/OPS-2")))
    );
}

#[test]
fn a_screen_whose_required_fields_have_defaults_moves_with_the_offered_id_alone() {
    let board = ranked();
    let first = board.keys[0].clone();
    board.fake.screen("In Progress", ScreenKind::Defaulted);
    let id = offered_id(&board.fake, &first, "In Progress");

    move_to(&board.harness, &first, IN_PROGRESS);
    settled(&board.harness, &first);

    assert_eq!(sent_details(&board.fake, Call::RunTransition), [id]);
    assert!(column_keys(&board.harness, "In Progress").contains(&first));
    assert_eq!(message_text(&board.harness), None);
}

#[test]
fn a_400_naming_fields_gives_the_screen_toast_and_reads_no_issue() {
    for (screen, named) in [(true, "Resolution"), (false, "resolution")] {
        let board = ranked();
        let first = board.keys[0].clone();
        if screen {
            board.fake.screen("In Progress", ScreenKind::Optional);
        }
        board.fake.fail_next(
            Call::RunTransition,
            JiraError::Status {
                code: 400,
                messages: Vec::new(),
                fields: vec![FieldError {
                    id: "resolution".to_owned(),
                    text: "Resolution is required.".to_owned(),
                }],
            },
        );
        let _ = board.harness.published();

        move_to(&board.harness, &first, IN_PROGRESS);
        settled(&board.harness, &first);

        let text = format!("{first} needs {named} to move to In Progress");
        assert_returned_with(&board.harness.published(), &first, "To Do", &text);
        assert_eq!(
            board.harness.snapshot().message.unwrap().browse.as_deref(),
            Some(first.as_str())
        );
        assert_eq!(calls(&board.fake), [Call::Transitions, Call::RunTransition]);
    }
}

#[test]
fn a_board_toast_clears_after_its_time_or_on_dismiss_and_a_newer_one_replaces_it() {
    let (fake, harness) = ops(|fake| scenarios::required_pair_screen(fake, "OPS"));
    move_to(&harness, "OPS-2", DONE);
    settled(&harness, "OPS-2");
    harness.advance(Duration::from_secs(3));

    fake.refuse_next_on(Call::Transitions, "OPS-3", 503);
    move_to(&harness, "OPS-3", DONE);
    settled(&harness, "OPS-3");
    assert_eq!(
        message_text(&harness).as_deref(),
        Some("Could not move OPS-3 (HTTP 503).")
    );
    harness.advance(just_under(copy::FAILURE_TIME));
    assert!(message_text(&harness).is_some());
    harness.advance(MILLI);
    assert_eq!(message_text(&harness), None);

    move_to(&harness, "OPS-2", DONE);
    settled(&harness, "OPS-2");
    assert!(message_text(&harness).is_some());
    harness.send(Intent::DismissMessage);
    assert_eq!(message_text(&harness), None);
}

fn picker_ready(harness: &CoreHarness) {
    harness.settle_until(|_| {
        matches!(
            pane_view(harness).body,
            PaneBody::Shown {
                picker: PickerView::Ready { .. },
                ..
            }
        )
    });
    harness.settle();
}

fn pane_state(harness: &CoreHarness) -> (String, bool) {
    let pane = pane_view(harness);
    (pane.status, pane.saving)
}

#[test]
fn two_cards_move_independently_and_the_pane_takes_no_pick_on_a_moving_issue() {
    let board = ranked();
    let [first, _, third] = board.keys.clone();
    let done = status_id(&board.fake, &first, "Done");
    let offer = board.fake.hold_on(Call::Transitions, &first);
    move_to(&board.harness, &first, IN_PROGRESS);
    open_board_card(&board.harness, &first);
    board.harness.settle();
    assert_eq!(pane_state(&board.harness), ("To Do".to_owned(), true));

    let write = board.fake.hold_on(Call::RunTransition, &first);
    offer.release();
    await_sent(&board.harness, Call::RunTransition, 1);
    picker_ready(&board.harness);

    move_to(&board.harness, &third, DONE);
    settled(&board.harness, &third);
    assert_eq!(column_keys(&board.harness, "Done"), [third.as_str()]);
    assert!(card(&board.harness, &first).saving);
    assert_eq!(pane_state(&board.harness), ("In Progress".to_owned(), true));
    assert!(picker_disabled(&board.harness));
    pick_status(&board.harness, &first, &done);
    assert_eq!(count(&board.harness, Call::RunTransition), 2);

    let reads = count(&board.harness, Call::Transitions);
    write.release();
    settled(&board.harness, &first);
    picker_ready(&board.harness);
    assert_eq!(
        pane_state(&board.harness),
        ("In Progress".to_owned(), false)
    );
    assert!(!picker_disabled(&board.harness));
    assert_eq!(count(&board.harness, Call::Transitions), reads + 1);

    let pane_write = board.fake.hold_on(Call::RunTransition, &first);
    pick_status(&board.harness, &first, &done);
    let reads = count(&board.harness, Call::Transitions);
    move_to(&board.harness, &first, TO_DO);
    assert_eq!(count(&board.harness, Call::Transitions), reads);
    assert!(!card(&board.harness, &first).saving);
    pane_write.release();
}

#[test]
fn the_pane_takes_no_pick_while_a_move_reads_its_offer() {
    let board = ranked();
    let first = board.keys[0].clone();
    let done = status_id(&board.fake, &first, "Done");
    open_board_card(&board.harness, &first);
    picker_ready(&board.harness);
    let offer = board.fake.hold_on(Call::Transitions, &first);
    move_to(&board.harness, &first, IN_PROGRESS);
    board.harness.settle();

    assert!(picker_disabled(&board.harness));
    pick_status(&board.harness, &first, &done);
    board.harness.settle();
    assert_eq!(count(&board.harness, Call::RunTransition), 0);

    offer.release();
    settled(&board.harness, &first);
    assert_eq!(count(&board.harness, Call::RunTransition), 1);
}

#[test]
fn a_move_that_ends_without_a_write_leaves_the_pane_offer_unread() {
    let (fake, harness) = ops(|fake| scenarios::required_pair_screen(fake, "OPS"));
    open_board_card(&harness, "OPS-2");
    picker_ready(&harness);
    let reads = count(&harness, Call::Transitions);

    move_to(&harness, "OPS-2", DONE);
    settled(&harness, "OPS-2");

    assert_eq!(count(&harness, Call::Transitions), reads + 1);
    assert_eq!(
        sent_details(&fake, Call::RunTransition),
        Vec::<String>::new()
    );
    assert_eq!(pane_state(&harness), ("To Do".to_owned(), false));
}

#[test]
fn a_saving_card_its_own_column_and_a_column_out_of_range_send_nothing() {
    let board = ranked();
    let [first, second, _] = board.keys.clone();

    move_to(&board.harness, &first, TO_DO);
    move_to(&board.harness, &first, 3);
    move_to(&board.harness, "CASE1-999", DONE);
    assert_eq!(calls(&board.fake), []);

    let held = board.fake.hold_on(Call::Transitions, &second);
    move_to(&board.harness, &second, DONE);
    move_to(&board.harness, &second, TO_DO);
    move_to(&board.harness, &second, IN_PROGRESS);
    assert_eq!(calls(&board.fake), [Call::Transitions]);
    assert_eq!(column_keys(&board.harness, "Done"), [second.as_str()]);
    held.release();
}

#[test]
fn an_empty_column_shows_the_drop_line_only_while_another_column_draws_a_card() {
    let board = ranked();
    let line = Some(copy::DROP_ISSUES_HERE.to_owned());
    assert!(movable(&board.harness));
    assert_eq!(drop_lines(&board.harness), [None, None, line.clone()]);

    type_text(&board.harness, "Show the case timeline");
    assert_eq!(drop_lines(&board.harness), [None, None, line.clone()]);
    type_text(&board.harness, "nothing matches this");
    assert_eq!(drop_lines(&board.harness), [None, None, None]);

    let fake = FakeJira::mockup_world();
    fake.with_world(|world| world.remove_project_issues("CASE1"));
    let empty = open_board(&fake, "CASE1");
    assert_eq!(empty_line(&empty).as_deref(), Some(copy::BOARD_EMPTY));
    assert_eq!(drop_lines(&empty), [None, None, None]);
}

#[test]
fn a_scrum_board_is_not_movable_draws_no_drop_line_and_takes_no_move() {
    let (fake, mix) = scenarios::sprint_mix_world();
    let harness = open_board(&fake, "CASE");
    fake.clear_requests();
    let held = columns(&harness);

    move_to(&harness, &mix.keys[0], DONE);

    assert!(!movable(&harness));
    assert!(drop_lines(&harness).iter().all(Option::is_none));
    assert_eq!(columns(&harness), held);
    assert_eq!(calls(&fake), []);
}

#[test]
fn a_move_goes_on_after_the_board_is_left_and_the_revisit_shows_it() {
    let board = ranked();
    let first = board.keys[0].clone();
    let held = board.fake.hold_on(Call::Transitions, &first);
    move_to(&board.harness, &first, DONE);

    board.harness.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
    board.harness.send(Intent::ShowView {
        view: ViewKind::Board,
    });
    loaded(&board.harness);
    assert!(card(&board.harness, &first).saving);
    assert_eq!(column_keys(&board.harness, "Done"), [first.as_str()]);

    board.harness.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
    held.release();
    await_sent(&board.harness, Call::ReadStatus, 1);
    board.harness.send(Intent::ShowView {
        view: ViewKind::Board,
    });
    loaded(&board.harness);
    settled(&board.harness, &first);
    assert_eq!(column_keys(&board.harness, "Done"), [first.as_str()]);
}

#[test]
fn a_saving_card_the_refreshed_list_omits_stays_drawn_until_its_move_ends() {
    let board = ranked();
    let first = board.keys[0].clone();
    let late = add_issue(&board.fake, "CASE1", "Task", "Added later", "Done");
    let held = board.fake.hold_on(Call::Transitions, &first);
    move_to(&board.harness, &first, DONE);

    scenarios::forget_issue(&board.fake, &first);
    board.harness.send(Intent::Refresh);
    support::settle_refresh(&board.harness);

    assert_eq!(
        column_keys(&board.harness, "Done"),
        [late.as_str(), first.as_str()]
    );
    assert!(card(&board.harness, &first).saving);
    held.release();
    settled(&board.harness, &first);
    assert_eq!(drawn_card(&board.harness, &first), None);
    assert_eq!(
        message_text(&board.harness),
        Some(format!("Could not move {first} (HTTP 404)."))
    );
}

#[test]
fn a_401_on_the_offer_read_ends_the_session_with_no_toast() {
    let board = ranked();
    let first = board.keys[0].clone();
    board.fake.refuse_next_on(Call::Transitions, &first, 401);

    move_to(&board.harness, &first, DONE);
    board
        .harness
        .settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    board.harness.settle();

    assert!(matches!(board.harness.snapshot().screen, Screen::SignIn(_)));
    assert_eq!(message_text(&board.harness), None);
    assert_eq!(calls(&board.fake), [Call::Transitions]);
}

#[test]
fn no_move_toast_or_log_holds_the_token() {
    let log = captured_log();
    for call in [Call::Transitions, Call::RunTransition, Call::ReadStatus] {
        for error in token_echoes() {
            let board = ranked();
            let first = board.keys[0].clone();
            board.fake.fail_next(call, error);

            move_to(&board.harness, &first, DONE);
            settled(&board.harness, &first);

            assert!(message_text(&board.harness).is_some(), "{call:?}");
            assert_token_stays_out(&board.harness, log.path());
        }
    }
    let board = ranked();
    let first = board.keys[0].clone();
    board.fake.fail_next(
        Call::RunTransition,
        JiraError::Status {
            code: 400,
            messages: vec![TEST_TOKEN.to_owned()],
            fields: vec![FieldError {
                id: TEST_TOKEN.to_owned(),
                text: TEST_TOKEN.to_owned(),
            }],
        },
    );
    move_to(&board.harness, &first, DONE);
    settled(&board.harness, &first);
    assert!(message_text(&board.harness).unwrap().contains(&first));
    assert_token_stays_out(&board.harness, log.path());
}
