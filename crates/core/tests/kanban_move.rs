#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::Intent;
use j4m_core::copy;
use j4m_core::snapshot::{BoardIntent, BoardTab, MoveControl, RowView, SelectionView};
use j4m_core::test_support::{
    CoreHarness, backlog_open, backlog_view, board_content, board_loaded, column_keys,
    kanban_backlog, kanban_keys, sent_calls, sent_details, show_tab, tab_strip,
};
use jira_api::fake::scenarios::{self, KanbanRank, forget_issue, kanban_rank, set_boards};
use jira_api::fake::world::ScreenKind;
use jira_api::fake::{BoardDef, Call, FakeJira, Held};
use support::backlog::{range, toggle};
use support::{
    count, message_text, offered_id, pane_view, rate_limited, signed_out_quietly, type_text,
};

const SIGN_IN_TOAST: Duration = Duration::from_secs(5);
const NO_ANSWER: Duration = Duration::from_secs(30);

struct Kanban {
    fake: FakeJira,
    harness: CoreHarness,
    keys: [String; 3],
}

fn opened_with(arrange: impl FnOnce(&FakeJira)) -> Kanban {
    let fake = FakeJira::mockup_world();
    let rank: KanbanRank = kanban_rank(&fake);
    arrange(&fake);
    let harness = backlog_open(&fake, "CASE1");
    harness.advance(SIGN_IN_TOAST);
    fake.clear_requests();
    Kanban {
        fake,
        harness,
        keys: [rank.low, rank.highest, rank.medium],
    }
}

fn opened() -> Kanban {
    opened_with(|_| {})
}

fn intent(harness: &CoreHarness, intent: BoardIntent) {
    harness.send(Intent::Board(intent));
}

fn move_row(harness: &CoreHarness, key: &str) {
    intent(
        harness,
        BoardIntent::MoveToBoard {
            key: key.to_owned(),
        },
    );
}

fn move_selection(harness: &CoreHarness) {
    intent(harness, BoardIntent::MoveSelectionToBoard);
}

fn selection(harness: &CoreHarness) -> Option<SelectionView> {
    backlog_view(harness).selection
}

fn row(harness: &CoreHarness, key: &str) -> RowView {
    kanban_backlog(harness)
        .rows
        .into_iter()
        .find(|row| row.key == key)
        .unwrap_or_else(|| panic!("{key} is not drawn"))
}

fn settled(harness: &CoreHarness) {
    harness.settle_until(|_| kanban_backlog(harness).rows.iter().all(|row| !row.saving));
    harness.settle();
}

fn tab_count(harness: &CoreHarness) -> Option<String> {
    tab_strip(harness).and_then(|(_, backlog)| backlog.flatten())
}

fn calls(fake: &FakeJira) -> Vec<Call> {
    sent_calls(fake)
}

fn writes(fake: &FakeJira) -> usize {
    fake.requests()
        .iter()
        .filter(|request| request.call == Call::RunTransition)
        .count()
}

fn without(keys: &[String; 3], gone: &[usize]) -> Vec<String> {
    keys.iter()
        .enumerate()
        .filter(|(at, _)| !gone.contains(at))
        .map(|(_, key)| key.clone())
        .collect()
}

fn show_board_tab(harness: &CoreHarness) {
    harness.send(show_tab(BoardTab::Board));
    board_loaded(harness);
}

#[test]
fn a_kanban_row_is_selected_by_key_and_a_range_takes_the_drawn_rows_between() {
    let held = opened();
    let [first, second, third] = held.keys.clone();

    assert!(selection(&held.harness).is_none());
    assert_eq!(row(&held.harness, &first).checkbox, Some(false));
    toggle(&held.harness, &second);
    range(&held.harness, &third);
    toggle(&held.harness, &first);

    let bar = selection(&held.harness).unwrap();
    assert_eq!((bar.count, bar.text.as_str()), (3, "3 selected"));
    assert_eq!(bar.keys, held.keys);
    assert!(bar.can_move && bar.to_board);
    assert_eq!(row(&held.harness, &second).checkbox, Some(true));

    toggle(&held.harness, &second);
    assert_eq!(selection(&held.harness).unwrap().count, 2);
    for key in &held.keys {
        toggle(&held.harness, key);
    }
    toggle(&held.harness, &first);
    assert!(selection(&held.harness).is_some());
    intent(&held.harness, BoardIntent::ClearSelection);
    assert!(selection(&held.harness).is_none());
}

#[test]
fn a_move_keeps_the_row_in_place_with_a_saving_mark_until_jira_confirms_then_removes_it() {
    let held = opened();
    let [first, second, third] = held.keys.clone();
    let id = column_offer(&held.fake, &first);
    let offer = held.fake.hold_on(Call::Transitions, &first);

    move_row(&held.harness, &first);

    let moving = row(&held.harness, &first);
    assert!(moving.saving);
    assert_eq!(moving.checkbox, None);
    assert_eq!(moving.move_to, MoveControl::Hidden);
    assert_eq!(kanban_keys(&held.harness), held.keys);
    assert_eq!(row(&held.harness, &second).move_to, MoveControl::Ready);
    assert_eq!(tab_count(&held.harness).as_deref(), Some("3"));
    offer.release();
    settled(&held.harness);

    assert_eq!(kanban_keys(&held.harness), [second.clone(), third]);
    assert_eq!(tab_count(&held.harness).as_deref(), Some("2"));
    assert_eq!(
        calls(&held.fake),
        [Call::Transitions, Call::RunTransition, Call::ReadStatus]
    );
    assert_eq!(sent_details(&held.fake, Call::RunTransition), [id]);
    let toast = held.harness.snapshot().message.unwrap();
    assert_eq!(toast.text, format!("{first} moved to To Do"));
    assert!(toast.dismiss && toast.browse.is_none());
    support::assert_toast_clears_after(&held.harness, copy::FAILURE_TIME);

    show_board_tab(&held.harness);
    assert!(column_keys(&held.harness, "To Do").contains(&first));
}

fn column_offer(fake: &FakeJira, key: &str) -> String {
    offered_id(fake, key, "To Do")
}

#[test]
fn moving_the_selection_clears_it_at_the_start_and_names_the_count_and_column_once() {
    let held = opened();
    let [first, second, third] = held.keys.clone();
    toggle(&held.harness, &first);
    toggle(&held.harness, &third);
    let release = held.fake.hold_on(Call::Transitions, &first);
    let other = held.fake.hold_on(Call::Transitions, &third);

    move_selection(&held.harness);

    assert!(selection(&held.harness).is_none());
    assert!(row(&held.harness, &first).saving && row(&held.harness, &third).saving);
    assert!(!row(&held.harness, &second).saving);
    release.release();
    other.release();
    settled(&held.harness);

    assert_eq!(kanban_keys(&held.harness), [second]);
    assert_eq!(
        message_text(&held.harness).as_deref(),
        Some("2 issues moved to To Do")
    );
    assert_eq!(writes(&held.fake), 2);
    show_board_tab(&held.harness);
    assert_eq!(
        column_keys(&held.harness, "To Do")
            .into_iter()
            .filter(|key| *key == first || *key == third)
            .collect::<Vec<_>>(),
        [first, third]
    );
}

#[test]
fn a_move_of_a_row_inside_the_selection_moves_the_whole_selection_and_one_outside_moves_alone() {
    let held = opened();
    let [first, second, third] = held.keys.clone();
    toggle(&held.harness, &first);
    toggle(&held.harness, &second);

    move_row(&held.harness, &third);
    settled(&held.harness);

    assert_eq!(selection(&held.harness).unwrap().count, 2);
    assert_eq!(kanban_keys(&held.harness), [first.clone(), second.clone()]);

    move_row(&held.harness, &second);
    settled(&held.harness);

    assert!(selection(&held.harness).is_none());
    assert_eq!(kanban_keys(&held.harness), Vec::<String>::new());
    assert_eq!(writes(&held.fake), 3);
}

#[test]
fn a_saving_row_is_passed_over_by_selection_and_takes_no_second_move() {
    let held = opened();
    let [first, second, third] = held.keys.clone();
    let offer = held.fake.hold_on(Call::Transitions, &second);
    move_row(&held.harness, &second);

    toggle(&held.harness, &second);
    range(&held.harness, &third);
    toggle(&held.harness, &first);
    range(&held.harness, &third);
    move_row(&held.harness, &second);
    intent(
        &held.harness,
        BoardIntent::MoveToBoard {
            key: second.clone(),
        },
    );

    let bar = selection(&held.harness).unwrap();
    assert_eq!(bar.keys, [first.clone(), third.clone()]);
    assert_eq!(count(&held.harness, Call::Transitions), 1);

    let others = [
        held.fake.hold_on(Call::Transitions, &first),
        held.fake.hold_on(Call::Transitions, &third),
    ];
    move_selection(&held.harness);
    assert_eq!(
        kanban_backlog(&held.harness)
            .rows
            .iter()
            .filter(|row| row.saving)
            .count(),
        3
    );
    offer.release();
    others.into_iter().for_each(Held::release);
    settled(&held.harness);
    assert_eq!(writes(&held.fake), 3);
    assert_eq!(count(&held.harness, Call::Transitions), 3);
}

#[test]
fn a_confirmed_issue_leaves_while_another_is_saving_and_one_toast_waits_for_the_last() {
    let held = opened();
    let [first, second, third] = held.keys.clone();
    toggle(&held.harness, &first);
    toggle(&held.harness, &second);
    let read_back = held.fake.hold_on(Call::ReadStatus, &second);

    move_selection(&held.harness);
    held.harness
        .settle_until(|_| !kanban_keys(&held.harness).contains(&first));

    assert_eq!(kanban_keys(&held.harness), [second.clone(), third]);
    assert!(row(&held.harness, &second).saving);
    assert_eq!(message_text(&held.harness), None);
    assert_eq!(tab_count(&held.harness).as_deref(), Some("2"));
    read_back.release();
    settled(&held.harness);

    assert_eq!(
        message_text(&held.harness).as_deref(),
        Some("2 issues moved to To Do")
    );
}

#[test]
fn the_move_to_the_last_row_leaves_the_empty_state_and_no_bar() {
    let held = opened();
    for key in held.keys.clone() {
        toggle(&held.harness, &key);
    }

    move_selection(&held.harness);
    settled(&held.harness);

    let view = kanban_backlog(&held.harness);
    assert_eq!(view.empty.as_deref(), Some(copy::KANBAN_BACKLOG_EMPTY));
    assert!(selection(&held.harness).is_none());
    assert_eq!(
        message_text(&held.harness).as_deref(),
        Some("3 issues moved to To Do")
    );
}

#[test]
fn no_status_of_the_first_column_reachable_writes_nothing_and_names_the_status_and_column() {
    let held = opened_with(|fake| scenarios::closed_route(fake, "CASE1", "Backlog", "To Do"));
    let [first, ..] = held.keys.clone();

    move_row(&held.harness, &first);
    settled(&held.harness);

    assert_eq!(calls(&held.fake), [Call::Transitions]);
    assert_eq!(kanban_keys(&held.harness), held.keys);
    assert!(!row(&held.harness, &first).saving);
    let toast = held.harness.snapshot().message.unwrap();
    assert_eq!(
        toast.text,
        format!("{first} cannot move from Backlog to To Do")
    );
    assert!(toast.dismiss && toast.browse.is_none());
}

fn two_status_first_column(fake: &FakeJira) {
    fake.with_world(|world| {
        world.add_status("CASE1", "Selected", "new");
        let columns: [(&str, &[&str]); 4] = [
            ("Backlog", &["Backlog"]),
            ("Selected", &["Selected", "To Do"]),
            ("In Progress", &["In Progress"]),
            ("Done", &["Done"]),
        ];
        world.set_boards(
            "CASE1",
            vec![BoardDef::new(2, "CASE1 board", "kanban", &columns)],
        );
    });
}

#[test]
fn a_later_status_of_the_first_column_is_chosen_when_the_first_is_unreachable() {
    let held = opened_with(|fake| {
        two_status_first_column(fake);
        fake.with_world(|world| world.make_unreachable("CASE1", "Selected"));
    });
    let [first, ..] = held.keys.clone();
    let id = column_offer(&held.fake, &first);

    move_row(&held.harness, &first);
    settled(&held.harness);

    assert_eq!(sent_details(&held.fake, Call::RunTransition), [id]);
    assert_eq!(
        message_text(&held.harness),
        Some(format!("{first} moved to Selected"))
    );
}

#[test]
fn the_first_status_of_the_first_column_wins_when_a_later_one_is_also_reachable() {
    let held = opened_with(two_status_first_column);
    let [first, ..] = held.keys.clone();
    let selected = offered_id(&held.fake, &first, "Selected");

    move_row(&held.harness, &first);
    settled(&held.harness);

    assert_eq!(sent_details(&held.fake, Call::RunTransition), [selected]);
}

#[derive(Debug, Clone, Copy)]
enum Fails {
    Deleted,
    Refused(u16),
    Spent429,
    NoAnswer,
}

#[test]
fn a_failed_offer_read_keeps_the_row_names_the_status_and_a_new_move_sends_new_requests() {
    for (fails, said) in [
        (Fails::Deleted, " (HTTP 404)."),
        (Fails::Refused(403), " (HTTP 403)."),
        (Fails::Refused(503), " (HTTP 503)."),
        (Fails::Spent429, " (HTTP 429)."),
        (Fails::NoAnswer, ": Jira could not be reached."),
    ] {
        let held = opened();
        let first = held.keys[0].clone();
        let gate = match fails {
            Fails::Deleted => {
                forget_issue(&held.fake, &first);
                None
            }
            Fails::Refused(status) => {
                held.fake.refuse_next_on(Call::Transitions, &first, status);
                None
            }
            Fails::Spent429 => {
                held.fake
                    .fail_next_on(Call::Transitions, &first, rate_limited(None));
                None
            }
            Fails::NoAnswer => Some(held.fake.hold_on(Call::Transitions, &first)),
        };

        move_row(&held.harness, &first);
        if gate.is_some() {
            held.harness.advance(NO_ANSWER);
        }
        settled(&held.harness);

        let toast = held.harness.snapshot().message.unwrap();
        assert_eq!(
            toast.text,
            format!("Could not move {first}{said}"),
            "{fails:?}"
        );
        assert!(toast.dismiss && toast.browse.is_none(), "{fails:?}");
        assert_eq!(calls(&held.fake), [Call::Transitions], "{fails:?}");
        if !matches!(fails, Fails::Deleted) {
            assert!(kanban_keys(&held.harness).contains(&first), "{fails:?}");
            assert!(!row(&held.harness, &first).saving, "{fails:?}");
            drop(gate);
            move_row(&held.harness, &first);
            settled(&held.harness);
            assert_eq!(count(&held.harness, Call::Transitions), 2, "{fails:?}");
        }
    }
}

#[test]
fn a_refused_write_keeps_the_row_is_never_retried_and_sends_no_read_back() {
    for status in [400, 429, 500] {
        let held = opened();
        let first = held.keys[0].clone();
        held.fake
            .refuse_next_on(Call::RunTransition, &first, status);

        move_row(&held.harness, &first);
        settled(&held.harness);

        assert_eq!(
            calls(&held.fake),
            [Call::Transitions, Call::RunTransition],
            "{status}"
        );
        assert_eq!(kanban_keys(&held.harness), held.keys, "{status}");
        assert_eq!(
            message_text(&held.harness),
            Some(format!("Could not move {first} (HTTP {status})."))
        );
        held.harness.advance(Duration::from_secs(60));
        assert_eq!(writes(&held.fake), 1);
    }
}

#[test]
fn a_failed_read_back_keeps_the_row_says_it_moved_in_jira_and_never_repeats_the_write() {
    for fails in [Fails::Refused(500), Fails::Refused(404), Fails::NoAnswer] {
        let held = opened();
        let first = held.keys[0].clone();
        let gate = match fails {
            Fails::NoAnswer => Some(held.fake.hold_on(Call::ReadStatus, &first)),
            Fails::Refused(status) => {
                held.fake.refuse_next_on(Call::ReadStatus, &first, status);
                None
            }
            Fails::Deleted | Fails::Spent429 => None,
        };

        move_row(&held.harness, &first);
        if gate.is_some() {
            held.harness.advance(NO_ANSWER);
        }
        settled(&held.harness);

        let detail = match fails {
            Fails::NoAnswer => "Jira could not be reached".to_owned(),
            Fails::Refused(status) => format!("HTTP {status}"),
            Fails::Deleted | Fails::Spent429 => String::new(),
        };
        let toast = held.harness.snapshot().message.unwrap();
        assert_eq!(
            toast.text,
            format!("{first} moved in Jira, but the app could not read it back ({detail})."),
            "{fails:?}"
        );
        assert!(toast.dismiss && toast.browse.is_none());
        assert!(kanban_keys(&held.harness).contains(&first), "{fails:?}");
        assert!(!row(&held.harness, &first).saving);
        held.harness.advance(Duration::from_secs(60));
        assert_eq!(writes(&held.fake), 1, "{fails:?}");
        assert_eq!(count(&held.harness, Call::ReadStatus), 1, "{fails:?}");

        drop(gate);
        held.harness.send(Intent::Refresh);
        settled(&held.harness);
        held.harness
            .settle_until(|_| !kanban_keys(&held.harness).contains(&first));
        assert_eq!(kanban_keys(&held.harness), without(&held.keys, &[0]));
        assert_eq!(tab_count(&held.harness).as_deref(), Some("2"));
    }
}

#[test]
fn a_refused_token_on_any_request_ends_the_move_with_no_toast_and_no_more_requests() {
    for (call, sent) in [
        (Call::Transitions, 0),
        (Call::RunTransition, 1),
        (Call::ReadStatus, 1),
    ] {
        let held = opened();
        let [first, second, _] = held.keys.clone();
        toggle(&held.harness, &first);
        toggle(&held.harness, &second);
        held.fake.refuse_next_on(call, &first, 401);
        let refusal = held.fake.hold_on(call, &first);
        let gate = held.fake.hold_on(Call::Transitions, &second);

        move_selection(&held.harness);
        held.harness
            .settle_until(|_| count(&held.harness, Call::Transitions) == 2);
        refusal.release();
        signed_out_quietly(&held.harness);
        drop(gate);
        held.harness.advance(Duration::from_secs(60));

        assert_eq!(writes(&held.fake), sent, "{call:?}");
        assert_eq!(message_text(&held.harness), None, "{call:?}");
        assert!(count(&held.harness, Call::ReadStatus) <= 1, "{call:?}");
        assert_eq!(count(&held.harness, Call::Transitions), 2, "{call:?}");
    }
}

#[test]
fn a_required_screen_field_with_no_default_stops_the_write_and_offers_the_browser() {
    let held = opened_with(|fake| fake.screen("To Do", ScreenKind::RequiredPair));
    let first = held.keys[0].clone();

    move_row(&held.harness, &first);
    settled(&held.harness);

    assert_eq!(calls(&held.fake), [Call::Transitions]);
    let toast = held.harness.snapshot().message.unwrap();
    assert_eq!(
        toast.text,
        format!("{first} needs Resolution, Fix versions to move to To Do")
    );
    assert_eq!(toast.browse.as_deref(), Some(first.as_str()));
    assert!(toast.dismiss);
    assert!(kanban_keys(&held.harness).contains(&first));
    held.harness
        .send(Intent::OpenInBrowser { key: first.clone() });
    assert!(
        held.harness
            .events()
            .contains(&j4m_core::CoreEvent::OpenUrl(format!(
                "{}/browse/{first}",
                j4m_core::test_support::TEST_SITE
            )))
    );
}

#[test]
fn an_optional_or_defaulted_screen_is_written_with_the_transition_id_alone() {
    for kind in [ScreenKind::Optional, ScreenKind::Defaulted] {
        let held = opened_with(|fake| fake.screen("To Do", kind));
        let first = held.keys[0].clone();
        let id = column_offer(&held.fake, &first);

        move_row(&held.harness, &first);
        settled(&held.harness);

        assert_eq!(sent_details(&held.fake, Call::RunTransition), [id]);
        assert_eq!(
            message_text(&held.harness),
            Some(format!("{first} moved to To Do"))
        );
    }
}

#[test]
fn several_failures_share_one_toast_with_the_keys_and_browse_the_first_screen_bound_one() {
    let held = opened_with(|fake| fake.screen("To Do", ScreenKind::RequiredPair));
    let [first, second, third] = held.keys.clone();
    held.fake.with_world(|world| {
        world.set_issue_flow(&first, &[("Backlog", "Done")]);
    });
    for key in &held.keys {
        toggle(&held.harness, key);
    }

    move_selection(&held.harness);
    settled(&held.harness);

    let toast = held.harness.snapshot().message.unwrap();
    assert_eq!(
        toast.text,
        format!("3 of 3 issues did not move: {first}, {second}, {third}")
    );
    assert_eq!(toast.browse.as_deref(), Some(second.as_str()));
    assert_eq!(kanban_keys(&held.harness), held.keys);
    assert_eq!(writes(&held.fake), 0);
}

#[test]
fn a_move_with_a_failure_and_a_confirmation_keeps_the_confirmation_and_one_toast() {
    let held = opened();
    let [first, second, third] = held.keys.clone();
    forget_issue(&held.fake, &second);
    held.fake.refuse_next_on(Call::RunTransition, &third, 400);
    for key in &held.keys {
        toggle(&held.harness, key);
    }

    move_selection(&held.harness);
    settled(&held.harness);

    let toast = held.harness.snapshot().message.unwrap();
    assert_eq!(
        toast.text,
        format!("2 of 3 issues did not move: {second}, {third}")
    );
    assert!(toast.browse.is_none() && toast.dismiss);
    assert!(!kanban_keys(&held.harness).contains(&first));
    assert_eq!(tab_count(&held.harness).as_deref(), Some("2"));
    support::assert_toast_clears_after(&held.harness, copy::FAILURE_TIME);
}

#[test]
fn a_newer_toast_replaces_a_failure_showing_and_dismiss_clears_it() {
    let held = opened();
    let [first, second, _] = held.keys.clone();
    held.fake.refuse_next_on(Call::Transitions, &first, 503);
    move_row(&held.harness, &first);
    settled(&held.harness);
    assert!(
        message_text(&held.harness)
            .unwrap()
            .starts_with("Could not move")
    );

    move_row(&held.harness, &second);
    settled(&held.harness);
    assert_eq!(
        message_text(&held.harness),
        Some(format!("{second} moved to To Do"))
    );

    held.harness.send(Intent::DismissMessage);
    assert_eq!(message_text(&held.harness), None);
    held.fake.refuse_next_on(Call::Transitions, &first, 503);
    move_row(&held.harness, &first);
    settled(&held.harness);
    held.harness.send(Intent::DismissMessage);
    assert_eq!(message_text(&held.harness), None);
}

#[test]
fn a_read_back_that_leaves_the_status_in_the_backlog_column_keeps_the_row_and_names_that_column() {
    let held = opened();
    let first = held.keys[0].clone();
    let gate = held.fake.hold_on(Call::ReadStatus, &first);
    move_row(&held.harness, &first);
    held.harness.settle();
    scenarios::set_status(&held.fake, &first, "Backlog");
    gate.release();
    settled(&held.harness);

    assert!(kanban_keys(&held.harness).contains(&first));
    assert_eq!(
        message_text(&held.harness),
        Some(format!("{first} moved to Backlog"))
    );
}

#[test]
fn a_move_that_resolves_after_a_project_switch_updates_its_own_board_and_shows_its_toast() {
    let held = opened();
    let [first, second, third] = held.keys.clone();
    let read_back = held.fake.hold_on(Call::ReadStatus, &first);
    move_row(&held.harness, &first);
    held.harness.settle();

    support::select_project(&held.harness, "OPS");
    read_back.release();
    held.harness.settle();
    held.harness.settle();

    assert_eq!(
        message_text(&held.harness),
        Some(format!("{first} moved to To Do"))
    );
    support::select_project(&held.harness, "CASE1");
    held.harness.settle();
    show_backlog_again(&held.harness);
    assert_eq!(kanban_keys(&held.harness), [second, third]);
}

fn show_backlog_again(harness: &CoreHarness) {
    harness.send(show_tab(BoardTab::Backlog));
    j4m_core::test_support::backlog_loaded(harness);
}

#[test]
fn the_selection_survives_a_tab_switch_and_is_dropped_by_a_switch_of_board_project_or_relaunch() {
    let held = opened();
    let [first, second, _] = held.keys.clone();
    toggle(&held.harness, &first);
    toggle(&held.harness, &second);

    show_board_tab(&held.harness);
    assert!(j4m_core::test_support::backlog_of(&held.harness.snapshot()).is_none());
    harness_keys_do_nothing(&held.harness, &first);
    show_backlog_again(&held.harness);
    assert_eq!(selection(&held.harness).unwrap().count, 2);

    support::select_project(&held.harness, "OPS");
    support::select_project(&held.harness, "CASE1");
    held.harness.settle();
    show_board_tab(&held.harness);
    show_backlog_again(&held.harness);
    assert!(selection(&held.harness).is_none());
}

fn harness_keys_do_nothing(harness: &CoreHarness, key: &str) {
    toggle(harness, key);
    move_row(harness, key);
    harness.settle();
    assert!(matches!(
        board_content(harness),
        j4m_core::snapshot::BoardContent::Columns { .. }
    ));
}

#[test]
fn a_filter_drops_the_selected_rows_it_hides_and_the_move_takes_the_rest() {
    let held = opened();
    let [first, second, third] = held.keys.clone();
    for key in &held.keys {
        toggle(&held.harness, key);
    }
    let summary = row(&held.harness, &first).summary;

    type_text(&held.harness, &summary);
    held.harness.settle();

    let bar = selection(&held.harness).unwrap();
    assert_eq!(bar.keys, std::slice::from_ref(&first));
    assert_eq!(bar.count, 1);
    move_selection(&held.harness);
    settled(&held.harness);
    assert_eq!(writes(&held.fake), 1);
    held.harness.send(Intent::ClearFilters);
    held.harness.settle();
    assert_eq!(kanban_keys(&held.harness), [second, third]);
    assert!(selection(&held.harness).is_none());
}

#[test]
fn a_backlog_refresh_during_a_move_keeps_the_saving_row_until_it_resolves() {
    let held = opened();
    let [first, second, third] = held.keys.clone();
    let write = held.fake.hold_on(Call::RunTransition, &first);
    move_row(&held.harness, &first);
    held.harness.settle();

    held.harness.send(Intent::Refresh);
    held.harness.settle();
    assert_eq!(kanban_keys(&held.harness), held.keys);
    assert!(row(&held.harness, &first).saving);

    write.release();
    settled(&held.harness);
    assert_eq!(kanban_keys(&held.harness), [second, third]);
    assert!(!kanban_keys(&held.harness).contains(&first));
}

#[test]
fn the_pane_shows_the_status_the_read_back_reported() {
    let held = opened();
    let first = held.keys[0].clone();

    move_row(&held.harness, &first);
    settled(&held.harness);
    show_board_tab(&held.harness);
    j4m_core::test_support::open_board_card(&held.harness, &first);
    held.harness.settle();

    assert_eq!(pane_view(&held.harness).status, "To Do");
}

#[test]
fn a_board_with_no_column_after_backlog_keeps_selection_and_offers_no_move() {
    let held = opened_with(|fake| {
        let columns: [(&str, &[&str]); 1] = [("Backlog", &["Backlog"])];
        set_boards(
            fake,
            "CASE1",
            vec![BoardDef::new(2, "CASE1 board", "kanban", &columns)],
        );
    });
    let first = held.keys[0].clone();

    toggle(&held.harness, &first);
    let bar = selection(&held.harness).unwrap();
    assert!(bar.to_board && !bar.can_move);
    assert_eq!(row(&held.harness, &first).move_to, MoveControl::Hidden);
    move_row(&held.harness, &first);
    move_selection(&held.harness);

    assert_eq!(calls(&held.fake), []);
    assert_eq!(selection(&held.harness).unwrap().count, 1);
}

#[test]
fn every_issue_moves_once_whatever_the_size_of_the_selection_and_four_run_at_a_time() {
    let held = opened_with(|fake| {
        fake.with_world(|world| {
            for at in 0..5 {
                world.add_issue("CASE1", "Task", &format!("Extra {at}"), "Backlog", "Medium");
            }
        });
    });
    for key in kanban_keys(&held.harness) {
        toggle(&held.harness, &key);
    }
    let all = kanban_keys(&held.harness);
    let holds: Vec<Held> = all[..4]
        .iter()
        .map(|key| held.fake.hold_on(Call::Transitions, key))
        .collect();

    move_selection(&held.harness);
    held.harness.settle();

    assert_eq!(count(&held.harness, Call::Transitions), 4);
    assert!(
        kanban_backlog(&held.harness)
            .rows
            .iter()
            .all(|row| row.saving)
    );
    let mut holds = holds.into_iter();
    holds.next().unwrap().release();
    held.harness.settle();
    assert_eq!(count(&held.harness, Call::Transitions), 8);
    assert_eq!(
        kanban_backlog(&held.harness)
            .rows
            .iter()
            .filter(|row| row.saving)
            .count(),
        3
    );
    holds.for_each(Held::release);
    settled(&held.harness);
    assert_eq!(count(&held.harness, Call::Transitions), 8);
    assert_eq!(writes(&held.fake), 8);
    assert_eq!(
        message_text(&held.harness).as_deref(),
        Some("8 issues moved to To Do")
    );
}

#[test]
fn the_board_lists_the_moved_issues_in_jira_rank_whichever_was_confirmed_first() {
    let held = opened();
    let [first, second, third] = held.keys.clone();

    move_row(&held.harness, &third);
    settled(&held.harness);
    move_row(&held.harness, &first);
    settled(&held.harness);
    show_board_tab(&held.harness);

    let to_do = column_keys(&held.harness, "To Do");
    let at = |key: &String| to_do.iter().position(|held| held == key).unwrap();
    assert!(at(&first) < at(&third));
    assert!(!to_do.contains(&second));
}

#[test]
fn a_resolved_move_reads_the_board_again_when_its_board_tab_is_showing() {
    let held = opened();
    let first = held.keys[0].clone();
    let write = held.fake.hold_on(Call::RunTransition, &first);
    move_row(&held.harness, &first);
    held.harness.settle();
    show_board_tab(&held.harness);
    assert!(!column_keys(&held.harness, "To Do").contains(&first));

    write.release();
    held.harness
        .settle_until(|_| column_keys(&held.harness, "To Do").contains(&first));

    assert_eq!(
        message_text(&held.harness),
        Some(format!("{first} moved to To Do"))
    );
}
