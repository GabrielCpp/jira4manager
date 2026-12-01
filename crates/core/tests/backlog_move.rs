#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::Intent;
use j4m_core::copy;
use j4m_core::snapshot::{
    BoardIntent, BoardTab, Indicator, MoveControl, MoveMenuView, PropertyControl, RowView,
    SectionKey, SectionView, Snapshot, ViewKind,
};
use j4m_core::test_support::{
    CoreHarness, TEST_TOKEN, await_sent, backlog_loaded, backlog_of, backlog_open,
    backlog_sections, backlog_view, board_content, board_loaded, board_open, board_sync,
    choose_board, column_keys, drawn_columns, drawn_section, empty_line, project_open, sections_of,
    sent_calls, sent_details, show_backlog, show_board, show_tab, tab_label,
};
use jira_api::JiraError;
use jira_api::fake::scenarios::{
    BacklogMix, BacklogShape, add_issue, backlog_shape, cap_issues, date_sprint, done_future,
    empty_backlog, fake_year, in_sprint, section_cap, set_boards, set_status, single_active,
    utc_noon,
};
use jira_api::fake::{BoardDef, Call, FakeJira, Held};
use serde_json::{Value, json};
use support::backlog::{counts, drawn, mix_sections, mix_world};
use support::property::{choose, done, list, list_labels, named, open_field, pick, saving};
use support::{
    IN_PROGRESS, assert_toast_clears_after, assert_toast_clears_at_four_seconds, captured_log,
    count, message_text, open_row, pane_view, pick_status, rate_limited, refresh_done, select,
    select_project, settle_refresh, signed_out_quietly, type_id,
};

const SPRINT: &str = "Sprint";
const TO_15: SectionKey = SectionKey::Sprint(15);
const TO_16: SectionKey = SectionKey::Sprint(16);
const TO_14: SectionKey = SectionKey::Sprint(14);
const BACKLOG: SectionKey = SectionKey::Backlog;
const DONE: &str = "20003";

type Sections = Vec<(String, Vec<String>)>;

fn opened() -> (FakeJira, BacklogMix, CoreHarness) {
    let (fake, mix) = mix_world();
    let harness = backlog_open(&fake, "CASE");
    fake.clear_requests();
    (fake, mix, harness)
}

fn intent(harness: &CoreHarness, intent: BoardIntent) {
    harness.send(Intent::Board(intent));
}

fn open_menu(harness: &CoreHarness, key: &str) {
    intent(
        harness,
        BoardIntent::OpenMoveMenu {
            key: key.to_owned(),
            by_key: false,
        },
    );
}

fn move_to(harness: &CoreHarness, key: &str, to: SectionKey) {
    intent(
        harness,
        BoardIntent::MoveRow {
            key: key.to_owned(),
            to,
        },
    );
}

fn folded(harness: &CoreHarness, section: &str) -> Vec<(String, bool)> {
    drawn_section(harness, section)
        .folded
        .into_iter()
        .map(|row| (row.key, row.saving))
        .collect()
}

fn past_cap(harness: &CoreHarness) -> Sections {
    backlog_sections(harness)
        .into_iter()
        .filter(|section| !section.past_cap.is_empty())
        .map(|section| (section.name, section.past_cap))
        .collect()
}

fn menu(harness: &CoreHarness) -> Option<MoveMenuView> {
    backlog_view(harness).menu
}

fn items(harness: &CoreHarness) -> Vec<(String, String)> {
    menu(harness)
        .unwrap()
        .items
        .into_iter()
        .map(|item| (item.name, item.detail))
        .collect()
}

fn highlighted(harness: &CoreHarness) -> Vec<String> {
    menu(harness)
        .unwrap()
        .items
        .into_iter()
        .filter(|item| item.highlighted)
        .map(|item| item.name)
        .collect()
}

fn offered(names: &[(&str, &str)]) -> Vec<(String, String)> {
    names
        .iter()
        .map(|(name, detail)| ((*name).to_owned(), (*detail).to_owned()))
        .collect()
}

fn sections(held: [Vec<&String>; 4]) -> Sections {
    ["Sprint 14", "Sprint 15", "Sprint 16", "Backlog"]
        .into_iter()
        .zip(held)
        .map(|(name, keys)| (name.to_owned(), keys.into_iter().cloned().collect()))
        .collect()
}

fn at<'a>(mix: &'a BacklogMix, held: &[usize]) -> Vec<&'a String> {
    held.iter().map(|&index| &mix.keys[index]).collect()
}

fn row(harness: &CoreHarness, key: &str) -> RowView {
    backlog_sections(harness)
        .into_iter()
        .flat_map(|section| section.rows)
        .find(|row| row.key == key)
        .unwrap_or_else(|| panic!("no row {key}"))
}

fn tallies(section: &SectionView) -> (String, String) {
    (counts(section).join(" "), section.count_text.clone())
}

fn tally(harness: &CoreHarness, name: &str) -> (String, String) {
    tallies(&drawn_section(harness, name))
}

fn text(counts: &str, total: &str) -> (String, String) {
    (counts.to_owned(), total.to_owned())
}

fn moves(harness: &CoreHarness) -> usize {
    count(harness, Call::MoveToSprint) + count(harness, Call::MoveToBacklog)
}

fn answered(harness: &CoreHarness, key: &str) {
    let unmarked = |snapshot: &Snapshot| {
        backlog_of(snapshot).is_some_and(|view| {
            sections_of(&view.content)
                .iter()
                .flat_map(|section| &section.rows)
                .all(|row| row.key != key || !row.saving)
        })
    };
    harness.settle_until(unmarked);
    harness.settle();
    assert!(
        unmarked(&harness.snapshot()),
        "the move of {key} was not answered"
    );
}

fn did_not_move(key: &str, former: &str) -> String {
    format!("1 issue did not move. {key} is back in {former}.")
}

#[test]
fn a_row_menu_offers_the_other_destinations_with_their_details() {
    let (_, mix, harness) = opened();
    let active = ("Sprint 14", "active, on the board");
    let dated = ("Sprint 15", "Nov 30 to Dec 12");
    let undated = ("Sprint 16", "No dates yet");

    open_menu(&harness, &mix.keys[6]);

    let held = menu(&harness).unwrap();
    assert_eq!(held.title, format!("Move {} to", mix.keys[6]));
    assert!(!held.by_key);
    assert_eq!(
        held.items[0].id,
        format!("move-menu-{}-sprint-14", mix.keys[6])
    );
    assert_eq!(items(&harness), offered(&[active, dated, undated]));
    open_menu(&harness, &mix.keys[5]);
    assert_eq!(
        items(&harness),
        offered(&[active, undated, ("Backlog", "no sprint")])
    );
    assert_eq!(
        menu(&harness).unwrap().items[2].id,
        format!("move-menu-{}-backlog", mix.keys[5])
    );
    assert_eq!(sent_calls(&harness.jira), Vec::<Call>::new());
}

#[test]
fn a_sprint_with_one_date_reads_it_alone() {
    let (_, mix, harness) = opened();
    let year = fake_year();

    for (start, end, detail) in [
        (Some(utc_noon(year, 1, 11)), None, "starts Jan 11"),
        (None, Some(utc_noon(year, 1, 22)), "ends Jan 22"),
    ] {
        date_sprint(&harness.jira, 16, start, end);
        refresh_done(&harness);

        open_menu(&harness, &mix.keys[6]);

        assert_eq!(items(&harness)[2].1, detail);
    }
}

#[test]
fn a_row_with_no_destination_offers_no_move_and_takes_none() {
    let (fake, mix) = mix_world();
    backlog_shape(&fake, &mix, BacklogShape::Neither);
    let harness = backlog_open(&fake, "CASE");
    fake.clear_requests();

    let rows = drawn_section(&harness, "Backlog").rows;
    assert_ne!(rows, []);
    for row in &rows {
        assert_eq!(
            (row.move_to, row.targets.as_slice()),
            (MoveControl::Hidden, &[][..])
        );
    }
    open_menu(&harness, &mix.keys[6]);
    assert_eq!(menu(&harness), None);
    move_to(&harness, &mix.keys[6], TO_15);
    assert_eq!(moves(&harness), 0);

    let (fake, mix) = mix_world();
    backlog_shape(&fake, &mix, BacklogShape::NoFuture);
    let harness = backlog_open(&fake, "CASE");
    open_menu(&harness, &mix.keys[6]);
    assert_eq!(
        items(&harness),
        offered(&[("Sprint 14", "active, on the board")])
    );
}

#[test]
fn the_menu_highlight_stops_at_the_ends_and_moves_the_highlighted_row() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[6];

    open_menu(&harness, key);
    intent(&harness, BoardIntent::StepMoveMenu { down: false });
    assert_eq!(highlighted(&harness), ["Sprint 14"]);
    intent(&harness, BoardIntent::CloseMoveMenu);
    assert_eq!(menu(&harness), None);
    intent(&harness, BoardIntent::ChooseMoveHighlight);
    assert_eq!(moves(&harness), 0);

    open_menu(&harness, key);
    for _ in 0..3 {
        intent(&harness, BoardIntent::StepMoveMenu { down: true });
    }
    assert_eq!(highlighted(&harness), ["Sprint 16"]);
    let held = fake.hold_on(Call::MoveToSprint, key);
    intent(&harness, BoardIntent::ChooseMoveHighlight);

    assert_eq!(menu(&harness), None);
    assert_eq!(drawn_section(&harness, "Sprint 16").rows[0].key, *key);
    held.release();
    answered(&harness, key);
    assert_eq!(moves(&harness), 1);
}

#[test]
fn a_move_draws_the_row_last_in_its_destination_with_every_count_before_the_answer() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[6];
    let held = fake.hold_on(Call::MoveToSprint, key);

    move_to(&harness, key, TO_15);

    assert_eq!(
        drawn(&harness),
        sections([
            at(&mix, &[0, 1, 2, 3, 4]),
            vec![&mix.keys[5], &mix.working, key],
            Vec::new(),
            Vec::new(),
        ])
    );
    let moving = row(&harness, key);
    assert!(moving.saving);
    assert_eq!(
        (moving.move_to, moving.targets.len()),
        (MoveControl::Saving, 0)
    );
    assert_eq!(tally(&harness, "Sprint 15"), text("2 1 0", "3 issues"));
    assert_eq!(tally(&harness, "Backlog"), text("0 0 0", "0 issues"));
    assert_eq!(
        drawn_section(&harness, "Backlog").empty.as_deref(),
        Some(copy::BACKLOG_EMPTY)
    );
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 0"));
    assert_eq!(
        sent_details(&fake, Call::MoveToSprint),
        [format!(r#"15 {{"issues":["{key}"]}}"#)]
    );
    assert_eq!(sent_calls(&fake), [Call::MoveToSprint]);
    held.release();
}

#[test]
fn a_confirmed_move_rereads_its_two_lists_alone_and_settles_in_rank_order() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[1];
    let sprint = fake.hold_on(Call::SprintIssues, "14");
    let backlog = fake.hold(Call::BoardBacklog);

    move_to(&harness, key, BACKLOG);

    let lists = |backlog: &[usize]| {
        sections([
            at(&mix, &[0, 2, 3, 4]),
            vec![&mix.keys[5], &mix.working],
            Vec::new(),
            at(&mix, backlog),
        ])
    };
    assert_eq!(drawn(&harness), lists(&[6, 1]));
    assert!(!row(&harness, key).saving);
    assert_eq!(
        message_text(&harness),
        Some(format!("{key} moved to the backlog"))
    );
    sprint.release();
    backlog.release();
    harness.settle();

    assert_eq!(drawn(&harness), lists(&[1, 6]));
    let mut calls = sent_calls(&fake);
    calls.sort_by_key(|call| format!("{call:?}"));
    assert_eq!(
        calls,
        [Call::BoardBacklog, Call::MoveToBacklog, Call::SprintIssues]
    );
    assert_eq!(board_sync(&harness), Some(Indicator::Updated));
    let settled = backlog_sections(&harness);
    refresh_done(&harness);
    assert_eq!(board_sync(&harness), Some(Indicator::Updated));
    assert_eq!(backlog_sections(&harness), settled);
}

#[test]
fn the_success_toast_clears_after_the_confirmation_time() {
    let (_, mix, harness) = opened();

    move_to(&harness, &mix.keys[6], TO_15);

    assert_eq!(
        message_text(&harness),
        Some(format!("{} moved to Sprint 15", mix.keys[6]))
    );
    assert_toast_clears_after(&harness, Duration::from_millis(2_600));
}

#[test]
fn a_saving_issue_takes_no_second_move_from_the_row_or_the_pane() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[6];
    let _held = fake.hold_on(Call::MoveToSprint, key);
    move_to(&harness, key, TO_15);

    open_menu(&harness, key);
    assert_eq!(menu(&harness), None);
    move_to(&harness, key, TO_16);
    open_row(&harness, key);

    assert!(saving(&harness, SPRINT));
    open_field(&harness, SPRINT);
    assert_eq!(support::properties(&harness).list, None);
    assert_eq!(moves(&harness), 1);
}

#[test]
fn a_refused_or_failed_move_returns_the_row_in_one_snapshot_and_is_sent_once() {
    #[derive(Debug)]
    enum Failure {
        Status(u16),
        Error(JiraError),
        NoAnswer,
    }
    for failure in [
        Failure::Status(404),
        Failure::Status(500),
        Failure::Error(JiraError::Unreachable),
        Failure::Error(rate_limited(Some(1))),
        Failure::NoAnswer,
    ] {
        let (fake, mix, harness) = opened();
        let key = &mix.keys[6];
        let before = backlog_sections(&harness);
        let mut held = None;
        match &failure {
            Failure::Status(status) => fake.refuse_next_on(Call::MoveToSprint, key, *status),
            Failure::Error(error) => fake.fail_next(Call::MoveToSprint, error.clone()),
            Failure::NoAnswer => held = Some(fake.hold_on(Call::MoveToSprint, key)),
        }

        move_to(&harness, key, TO_15);
        if held.is_some() {
            harness.advance(copy::NO_ANSWER_TIME);
        }
        answered(&harness, key);

        let toast = did_not_move(key, "Backlog");
        let returned: Vec<Snapshot> = harness
            .published()
            .into_iter()
            .filter(|snapshot| {
                snapshot
                    .message
                    .as_ref()
                    .is_some_and(|message| message.text == toast)
            })
            .collect();
        assert!(!returned.is_empty(), "{failure:?}");
        for snapshot in returned {
            let view = backlog_of(&snapshot).unwrap();
            assert_eq!(sections_of(&view.content), before, "{failure:?}");
        }
        assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 1"));
        assert_toast_clears_at_four_seconds(&harness);
        harness.advance(Duration::from_secs(60));
        assert_eq!(moves(&harness), 1, "{failure:?}");
        assert_eq!(count(&harness, Call::SprintIssues), 0, "{failure:?}");
    }
}

#[test]
fn a_refused_move_from_a_sprint_names_that_sprint() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[5];
    fake.refuse_next_on(Call::MoveToSprint, key, 404);

    move_to(&harness, key, TO_16);
    answered(&harness, key);

    assert_eq!(message_text(&harness), Some(did_not_move(key, "Sprint 15")));
    assert_eq!(drawn(&harness), mix_sections(&mix));
}

#[test]
fn a_new_move_clears_every_move_failure_toast() {
    let (fake, mix, harness) = opened();
    let (first, second) = (&mix.keys[6], &mix.keys[5]);
    let holds = [first, second].map(|key| {
        fake.refuse_next_on(Call::MoveToSprint, key, 404);
        fake.hold_on(Call::MoveToSprint, key)
    });
    for key in [first, second] {
        move_to(&harness, key, TO_16);
    }
    for (held, key) in holds.into_iter().zip([first, second]) {
        held.release();
        answered(&harness, key);
    }
    assert_eq!(message_text(&harness), Some(did_not_move(first, "Backlog")));
    let held = fake.hold_on(Call::MoveToSprint, first);

    move_to(&harness, first, TO_16);

    assert_eq!(message_text(&harness), None);
    assert_eq!(drawn_section(&harness, "Sprint 16").rows[0].key, *first);
    assert_eq!(moves(&harness), 3);
    held.release();
}

#[test]
fn a_new_move_keeps_a_pane_failure_toast() {
    let (fake, mix, harness) = opened();
    open_row(&harness, &mix.keys[0]);
    fake.refuse_next(Call::EditIssue, 500);
    pick(&harness, "Priority", "High");
    done(&harness, "Priority");
    let pane_toast = message_text(&harness).unwrap();
    let key = &mix.keys[6];
    fake.refuse_next_on(Call::MoveToSprint, key, 404);
    move_to(&harness, key, TO_15);
    answered(&harness, key);
    let held = fake.hold_on(Call::MoveToSprint, key);

    move_to(&harness, key, TO_15);

    assert_eq!(message_text(&harness), Some(pane_toast));
    assert_toast_clears_at_four_seconds(&harness);
    held.release();
}

#[test]
fn a_401_returns_the_app_to_sign_in_with_no_move_toast() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[6];
    fake.refuse_next_on(Call::MoveToSprint, key, 401);

    move_to(&harness, key, TO_15);

    signed_out_quietly(&harness);
    assert_eq!(harness.keychain.token(), None);
    assert_eq!(sent_calls(&fake), [Call::MoveToSprint]);
}

#[test]
fn a_reread_refused_with_401_ends_the_session() {
    let (fake, mix, harness) = opened();
    fake.refuse_next_on(Call::SprintIssues, "15", 401);

    move_to(&harness, &mix.keys[6], TO_15);

    signed_out_quietly(&harness);
    assert_eq!(harness.keychain.token(), None);
}

#[test]
fn a_reread_that_fails_leaves_the_confirmed_move_as_it_was() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[6];
    fake.refuse_next_on(Call::SprintIssues, "15", 500);
    let reread = fake.hold_on(Call::SprintIssues, "15");
    move_to(&harness, key, TO_15);
    answered(&harness, key);
    let before = backlog_sections(&harness);
    let toast = Some(format!("{key} moved to Sprint 15"));
    assert_eq!(message_text(&harness), toast);

    reread.release();
    harness.settle();

    assert_eq!(count(&harness, Call::SprintIssues), 1);
    assert_eq!(backlog_sections(&harness), before);
    assert_eq!(drawn_section(&harness, "Sprint 15").rows[2].key, *key);
    assert_eq!(message_text(&harness), toast);
    assert_eq!(backlog_view(&harness).banner, None);
    assert_eq!(board_sync(&harness), Some(Indicator::Updated));
}

#[test]
fn a_done_issue_in_any_sprint_offers_no_move() {
    let (fake, mix) = mix_world();
    done_future(&fake, &mix);
    let harness = backlog_open(&fake, "CASE");
    fake.clear_requests();

    for key in [&mix.keys[4], &mix.working] {
        let held = row(&harness, key);
        assert_eq!(
            (held.move_to, held.targets.len()),
            (MoveControl::Hidden, 0),
            "{key}"
        );
        open_menu(&harness, key);
        assert_eq!(menu(&harness), None);
        move_to(&harness, key, TO_16);
    }
    assert_eq!(moves(&harness), 0);
    assert_eq!(tally(&harness, "Sprint 15"), text("1 0 1", "2 issues"));
    let open = row(&harness, &mix.keys[5]);
    assert_eq!(open.move_to, MoveControl::Ready);
    assert_eq!(open.targets, [TO_14, TO_16, BACKLOG]);
}

#[test]
fn a_section_that_gains_or_loses_its_only_issue_changes_its_line() {
    let (_, mix, harness) = opened();
    assert!(drawn_section(&harness, "Sprint 16").empty.is_some());

    move_to(&harness, &mix.keys[6], TO_16);

    assert_eq!(drawn_section(&harness, "Sprint 16").empty, None);
    let backlog = drawn_section(&harness, "Backlog");
    assert_eq!(backlog.empty.as_deref(), Some(copy::BACKLOG_EMPTY));
    assert_eq!(tallies(&backlog), text("0 0 0", "0 issues"));
}

#[test]
fn a_filtered_backlog_changes_both_numbers_on_both_headers() {
    let (fake, mix) = mix_world();
    empty_backlog(&fake, &mix);
    let harness = backlog_open(&fake, "CASE");
    let filters = backlog_view(&harness).bar.unwrap().filters;
    harness.send(Intent::ChooseType {
        id: type_id(filters, "Task"),
    });
    let key = &mix.keys[6];

    move_to(&harness, key, BACKLOG);
    answered(&harness, key);

    let sprint = drawn_section(&harness, "Sprint 15");
    assert_eq!(sprint.count_text, "0 of 2 issues");
    assert_eq!(sprint.no_match.as_deref(), Some(copy::SECTION_NO_MATCH));
    assert_eq!(sprint.rows, []);
    assert_eq!(
        drawn_section(&harness, "Backlog").count_text,
        "1 of 1 issue"
    );

    move_to(&harness, key, TO_15);
    answered(&harness, key);

    assert_eq!(
        drawn_section(&harness, "Sprint 15").count_text,
        "1 of 3 issues"
    );
    let backlog = drawn_section(&harness, "Backlog");
    assert_eq!(backlog.count_text, "0 issues");
    assert_eq!(backlog.empty.as_deref(), Some(copy::BACKLOG_EMPTY));
}

#[test]
fn the_board_follows_a_confirmed_move_into_and_out_of_the_active_sprint() {
    let (fake, mix) = mix_world();
    single_active(&fake, &mix);
    let harness = project_open(&fake, "CASE");
    show_board(&harness);
    board_loaded(&harness);
    show_backlog(&harness);
    backlog_loaded(&harness);
    let board = |harness: &CoreHarness| {
        harness.send(show_tab(BoardTab::Board));
        board_loaded(harness);
    };
    let backlog = |harness: &CoreHarness| {
        harness.send(show_tab(BoardTab::Backlog));
        backlog_loaded(harness);
    };
    let out = &mix.keys[3];

    let held = fake.hold(Call::BoardIssues);
    move_to(&harness, out, TO_15);
    answered(&harness, out);
    harness.send(show_tab(BoardTab::Board));

    assert!(
        drawn_columns(&harness)
            .iter()
            .all(|(_, cards)| cards.is_empty())
    );
    assert_eq!(empty_line(&harness), Some(copy::sprint_empty("Sprint 14")));
    held.release();
    board_loaded(&harness);
    backlog(&harness);
    let into = &mix.keys[6];

    let moving = fake.hold_on(Call::MoveToSprint, into);
    move_to(&harness, into, TO_14);
    board(&harness);
    assert!(
        drawn_columns(&harness)
            .iter()
            .all(|(_, cards)| cards.is_empty())
    );
    let held = fake.hold(Call::BoardIssues);
    moving.release();
    backlog(&harness);
    answered(&harness, into);
    harness.send(show_tab(BoardTab::Board));

    assert_eq!(drawn_columns(&harness)[0].1, std::slice::from_ref(into));
    assert_eq!(empty_line(&harness), None);
    held.release();
}

#[test]
fn a_pane_pick_offers_the_row_destinations_and_moves_the_row() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[5];
    open_row(&harness, key);
    open_field(&harness, SPRINT);
    harness.settle();
    assert_eq!(list_labels(&harness), ["Sprint 14", "Sprint 16", "Backlog"]);
    let details: Vec<Option<String>> = list(&harness)
        .rows
        .into_iter()
        .map(|row| row.detail)
        .collect();
    assert_eq!(
        details,
        ["active, on the board", "No dates yet", "no sprint"].map(|text| Some(text.to_owned()))
    );
    let held = fake.hold_on(Call::MoveToSprint, key);
    fake.clear_requests();

    choose(&harness, "Sprint 16");

    assert_eq!(drawn_section(&harness, "Sprint 16").rows[0].key, *key);
    assert!(row(&harness, key).saving);
    assert!(saving(&harness, SPRINT));
    held.release();
    done(&harness, SPRINT);
    harness.settle();

    assert_eq!(count(&harness, Call::ReadContent), 1);
    assert_eq!(moves(&harness), 1);
    assert_eq!(drawn_section(&harness, "Sprint 16").rows[0].key, *key);
    assert_eq!(named(&harness, SPRINT).control, PropertyControl::Pick);
}

#[test]
fn a_row_move_settles_the_open_panes_sprint_with_no_read_back() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[6];
    open_row(&harness, key);
    fake.clear_requests();
    let held = fake.hold_on(Call::MoveToSprint, key);

    move_to(&harness, key, TO_15);
    assert!(saving(&harness, SPRINT));
    held.release();
    answered(&harness, key);

    assert_eq!(
        support::property::value(&harness, SPRINT),
        support::property::text("Sprint 15")
    );
    assert_eq!(named(&harness, SPRINT).control, PropertyControl::Pick);
    assert_eq!(count(&harness, Call::ReadContent), 0);
}

#[test]
fn a_row_move_ends_a_pane_pick_that_still_waits_for_its_read_back() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[5];
    open_row(&harness, key);
    let read_back = fake.hold_on(Call::ReadContent, key);
    pick(&harness, SPRINT, "Sprint 16");
    harness.settle();
    assert!(saving(&harness, SPRINT));

    move_to(&harness, key, BACKLOG);
    answered(&harness, key);

    let destination = support::property::text("Backlog");
    assert_eq!(support::property::value(&harness, SPRINT), destination);
    assert_eq!(named(&harness, SPRINT).control, PropertyControl::Pick);
    in_sprint(&fake, key, 16);
    read_back.release();
    harness.settle();
    assert_eq!(support::property::value(&harness, SPRINT), destination);
    assert_eq!(named(&harness, SPRINT).control, PropertyControl::Pick);
}

#[test]
fn a_pane_read_that_lands_after_a_row_move_shows_the_destination() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[6];
    let read = fake.hold_on(Call::ReadIssue, key);
    open_row(&harness, key);
    move_to(&harness, key, TO_15);
    answered(&harness, key);
    fake.with_world(|world| drop(world.move_to_backlog(&json!({ "issues": [key] }))));

    read.release();
    harness.settle();

    assert_eq!(count(&harness, Call::ReadIssue), 1);
    assert_eq!(
        support::property::value(&harness, SPRINT),
        support::property::text("Sprint 15")
    );
}

#[test]
fn a_refused_pane_pick_restores_the_row_with_both_lines() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[5];
    open_row(&harness, key);
    fake.refuse_next_on(Call::MoveToSprint, key, 404);

    pick(&harness, SPRINT, "Sprint 16");
    done(&harness, SPRINT);
    harness.settle();

    assert_eq!(drawn(&harness), mix_sections(&mix));
    assert_eq!(
        support::property::value(&harness, SPRINT),
        support::property::text("Sprint 15")
    );
    assert_eq!(message_text(&harness), Some(did_not_move(key, "Sprint 15")));
    let failures = pane_view(&harness).failures;
    assert_eq!(failures.len(), 1);
    assert!(failures[0].starts_with("Sprint not saved:"), "{failures:?}");
}

#[test]
fn a_done_or_destinationless_issues_sprint_is_text() {
    let (_, mix, harness) = opened();
    open_row(&harness, &mix.keys[4]);
    assert_eq!(named(&harness, SPRINT).control, PropertyControl::None);

    let (fake, mix) = mix_world();
    backlog_shape(&fake, &mix, BacklogShape::Neither);
    let harness = backlog_open(&fake, "CASE");
    open_row(&harness, &mix.keys[6]);

    assert_eq!(named(&harness, SPRINT).control, PropertyControl::None);
    assert_eq!(
        support::property::value(&harness, SPRINT),
        support::property::text("Backlog")
    );
}

#[test]
fn a_pane_pick_before_any_backlog_reads_no_list_and_the_next_backlog_shows_it() {
    let (fake, mix) = mix_world();
    let harness = project_open(&fake, "CASE");
    let key = &mix.keys[6];
    select(&harness, key);
    harness.settle();
    fake.clear_requests();

    pick(&harness, SPRINT, "Sprint 15");
    done(&harness, SPRINT);
    harness.settle();

    assert_eq!(count(&harness, Call::SprintIssues), 0);
    assert_eq!(count(&harness, Call::BoardBacklog), 0);
    show_board(&harness);
    board_loaded(&harness);
    show_backlog(&harness);
    backlog_loaded(&harness);
    assert_eq!(
        drawn_section(&harness, "Sprint 15")
            .rows
            .iter()
            .filter(|row| row.key == *key)
            .count(),
        1
    );
}

#[test]
fn a_moved_issue_is_in_its_new_section_after_the_app_starts_again() {
    let (fake, mix, mut harness) = opened();
    let key = &mix.keys[6];

    for (to, held) in [
        (
            TO_15,
            sections([
                at(&mix, &[0, 1, 2, 3, 4]),
                vec![&mix.keys[5], &mix.keys[6], &mix.working],
                Vec::new(),
                Vec::new(),
            ]),
        ),
        (BACKLOG, mix_sections(&mix)),
    ] {
        move_to(&harness, key, to);
        answered(&harness, key);

        harness = backlog_open(&fake, "CASE");

        assert_eq!(drawn(&harness), held);
    }
}

#[test]
fn a_refresh_asked_before_the_answer_never_undoes_the_move() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[6];
    let moving = fake.hold_on(Call::MoveToSprint, key);
    move_to(&harness, key, TO_15);
    let held = fake.hold(Call::BoardBacklog);
    harness.send(Intent::Refresh);
    await_sent(&harness, Call::BoardBacklog, 1);
    let reread = fake.hold_on(Call::SprintIssues, "15");

    moving.release();
    answered(&harness, key);
    held.release();
    settle_refresh(&harness);

    assert_eq!(board_sync(&harness), Some(Indicator::Updated));
    assert_eq!(
        drawn_section(&harness, "Sprint 15")
            .rows
            .last()
            .map(|row| row.key.as_str()),
        Some(key.as_str())
    );
    assert_eq!(drawn_section(&harness, "Backlog").rows, []);
    reread.release();
}

#[test]
fn a_move_writes_its_own_board_alone() {
    let (fake, mix) = mix_world();
    let scrum = |id, name| BoardDef::new(id, name, "scrum", &[("To Do", &["10001"])]);
    set_boards(
        &fake,
        "CASE",
        vec![scrum(1, "CASE board"), scrum(7, "Other board")],
    );
    set_boards(&fake, "OPS", vec![scrum(9, "OPS board")]);
    let harness = backlog_open(&fake, "OPS");
    let elsewhere = backlog_sections(&harness);
    assert_ne!(elsewhere, []);
    harness.send(show_tab(BoardTab::Board));
    board_loaded(&harness);
    let elsewhere_board = board_content(&harness);
    select_project(&harness, "CASE");
    harness.settle();
    show_backlog(&harness);
    backlog_loaded(&harness);
    choose_board_named(&harness, "Other board");
    let other = backlog_sections(&harness);
    assert_ne!(other, []);
    choose_board_named(&harness, "CASE board");
    let key = &mix.keys[5];

    move_to(&harness, key, BACKLOG);
    answered(&harness, key);
    let held = fake.hold(Call::BoardBacklog);
    choose_board_named_without_waiting(&harness, "Other board");

    assert_eq!(backlog_sections(&harness), other);
    held.release();
    backlog_loaded(&harness);
    let boards = fake.hold(Call::Boards);
    select_project(&harness, "OPS");
    harness.settle();
    assert_eq!(board_content(&harness), elsewhere_board);
    show_backlog(&harness);
    assert_eq!(backlog_sections(&harness), elsewhere);
    boards.release();
}

fn backlog_with_a_board_load_held(fake: &FakeJira) -> (CoreHarness, String, Held) {
    let harness = board_open(fake, "CASE");
    let cards = sent_details(fake, Call::SprintIssues).remove(0);
    show_backlog(&harness);
    backlog_loaded(&harness);
    let load = fake.hold_where(Call::SprintIssues, &cards);
    harness.send(show_tab(BoardTab::Board));
    show_backlog(&harness);
    backlog_loaded(&harness);
    (harness, cards, load)
}

fn choose_board_named(harness: &CoreHarness, name: &str) {
    choose_board_named_without_waiting(harness, name);
    backlog_loaded(harness);
}

fn choose_board_named_without_waiting(harness: &CoreHarness, name: &str) {
    harness.send(Intent::Board(BoardIntent::OpenPicker));
    choose_board(harness, name);
}

#[test]
fn a_move_sends_only_the_move_and_leaves_every_other_field() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[6];
    let fields = |fake: &FakeJira| -> Value {
        fake.with_world(|world| world.read_issue(key, Some("*all"), None).unwrap().body)
    };
    let before = fields(&fake);

    move_to(&harness, key, TO_15);
    answered(&harness, key);

    let after = fields(&fake);
    for name in [
        "status", "assignee", "labels", "parent", "priority", "summary",
    ] {
        assert_eq!(after["fields"][name], before["fields"][name], "{name}");
    }
    let calls = sent_calls(&fake);
    for written in [Call::EditIssue, Call::RankIssues, Call::RunTransition] {
        assert!(!calls.contains(&written), "{calls:?}");
    }
}

#[test]
fn a_refusal_that_quotes_the_token_never_shows_or_logs_it() {
    let log = captured_log();
    let (fake, mix, harness) = opened();
    let key = &mix.keys[6];
    fake.fail_next(
        Call::MoveToSprint,
        JiraError::status(500, vec![format!("Rejected {TEST_TOKEN}")]),
    );

    move_to(&harness, key, TO_15);
    answered(&harness, key);

    support::assert_token_stays_out(&harness, log.path());
    assert_eq!(message_text(&harness), Some(did_not_move(key, "Backlog")));
}

#[test]
fn opening_the_backlog_and_a_menu_sends_only_reads() {
    let (fake, mix) = mix_world();
    let harness = backlog_open(&fake, "CASE");

    open_menu(&harness, &mix.keys[6]);
    intent(&harness, BoardIntent::CloseMoveMenu);

    let calls = sent_calls(&fake);
    for written in [
        Call::MoveToSprint,
        Call::MoveToBacklog,
        Call::EditIssue,
        Call::RankIssues,
    ] {
        assert!(!calls.contains(&written), "{calls:?}");
    }
}

#[test]
fn the_menu_closes_when_its_row_leaves_the_screen() {
    let (_, mix, harness) = opened();
    open_menu(&harness, &mix.keys[6]);
    harness.send(Intent::Board(BoardIntent::ToggleSection {
        section: BACKLOG,
    }));
    assert_eq!(menu(&harness), None);
    harness.send(Intent::Board(BoardIntent::ToggleSection {
        section: BACKLOG,
    }));
    assert_eq!(menu(&harness), None);
    open_menu(&harness, &mix.keys[6]);
    harness.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
    harness.send(Intent::ShowView {
        view: ViewKind::Board,
    });
    board_loaded(&harness);
    show_backlog(&harness);
    backlog_loaded(&harness);
    assert_eq!(menu(&harness), None);
}

#[test]
fn a_collapsed_section_names_the_rows_it_holds_through_a_move_and_its_return() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[6];
    intent(&harness, BoardIntent::ToggleSection { section: TO_15 });
    fake.refuse_next_on(Call::MoveToSprint, key, 404);
    let held = fake.hold_on(Call::MoveToSprint, key);

    move_to(&harness, key, TO_15);

    assert_eq!(
        folded(&harness, "Sprint 15"),
        [
            (mix.keys[5].clone(), false),
            (mix.working.clone(), false),
            (key.clone(), true)
        ]
    );
    assert_eq!(folded(&harness, "Backlog"), []);
    intent(&harness, BoardIntent::ToggleSection { section: BACKLOG });
    held.release();
    harness.settle();

    assert_eq!(folded(&harness, "Backlog"), [(key.clone(), false)]);
}

#[test]
fn a_collapsed_destination_stops_naming_the_moved_row_as_saving_once_confirmed() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[6];
    intent(&harness, BoardIntent::ToggleSection { section: TO_15 });
    let reread = fake.hold(Call::SprintIssues);

    move_to(&harness, key, TO_15);
    harness.settle();

    assert_eq!(
        folded(&harness, "Sprint 15").last(),
        Some(&(key.clone(), false))
    );
    reread.release();
}

fn ranked_past_the_cap() -> (FakeJira, String, CoreHarness) {
    let (fake, _) = mix_world();
    let _ = cap_issues(&fake, 1_001, Some(16));
    let _ = section_cap(&fake, 1_001, Some(15));
    let key = add_issue(&fake, "CASE", "Task", "Ranked past the cap", "To Do");
    in_sprint(&fake, &key, 14);
    let harness = backlog_open(&fake, "CASE");
    (fake, key, harness)
}

#[test]
fn a_capped_section_names_a_row_placed_past_its_cap_until_the_row_moves_again() {
    let (fake, key, harness) = ranked_past_the_cap();
    open_row(&harness, &key);
    let reread = fake.hold(Call::SprintIssues);
    move_to(&harness, &key, TO_16);
    harness.settle();
    assert!(!row(&harness, &key).saving);
    assert_eq!(past_cap(&harness), []);

    reread.release();
    harness.settle();

    let named = [("Sprint 16".to_owned(), vec![key.clone()])];
    assert_eq!(past_cap(&harness), named);
    let held = fake.hold_on(Call::MoveToSprint, &key);
    open_field(&harness, SPRINT);
    harness.settle();
    choose(&harness, "Sprint 14");
    harness.settle();
    assert!(row(&harness, &key).saving);
    assert_eq!(past_cap(&harness), []);

    held.release();
    done(&harness, SPRINT);
    harness.settle();

    assert_eq!(past_cap(&harness), []);
}

#[test]
fn a_capped_section_stops_naming_a_placed_row_a_later_load_lists_elsewhere() {
    let (fake, key, harness) = ranked_past_the_cap();
    move_to(&harness, &key, TO_16);
    answered(&harness, &key);
    assert_eq!(
        past_cap(&harness),
        [("Sprint 16".to_owned(), vec![key.clone()])]
    );
    in_sprint(&fake, &key, 14);

    harness.send(Intent::Refresh);
    harness.settle();

    assert!(
        drawn_section(&harness, "Sprint 14")
            .rows
            .iter()
            .any(|row| row.key == key)
    );
    assert_eq!(past_cap(&harness), []);
}

#[test]
fn a_section_under_its_cap_names_no_placed_row_it_no_longer_holds() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[6];
    move_to(&harness, key, TO_15);
    answered(&harness, key);
    in_sprint(&fake, key, 14);

    harness.send(Intent::Refresh);
    harness.settle();

    assert!(
        drawn_section(&harness, "Sprint 14")
            .rows
            .iter()
            .any(|row| row.key == *key)
    );
    assert_eq!(past_cap(&harness), []);
}

#[test]
fn a_reread_asked_before_a_pane_status_change_keeps_the_new_status() {
    for (moved, to, status, name, drawn_status, held, count_label) in [
        (
            6,
            TO_15,
            IN_PROGRESS,
            "Sprint 15",
            Some("In Progress"),
            text("1 2 0", "3 issues"),
            "Backlog, 0",
        ),
        (
            5,
            BACKLOG,
            DONE,
            "Backlog",
            None,
            text("1 0 0", "1 issue"),
            "Backlog, 1",
        ),
    ] {
        let (fake, mix, harness) = opened();
        let key = &mix.keys[moved];
        let reread = fake.hold_on(Call::SprintIssues, "15");
        move_to(&harness, key, to);
        answered(&harness, key);
        open_row(&harness, key);
        pick_status(&harness, key, status);
        harness.settle();
        set_status(&fake, key, "To Do");

        reread.release();
        harness.settle();

        assert_eq!(count(&harness, Call::BoardBacklog), 1, "{name}");
        let shown = drawn_section(&harness, name)
            .rows
            .into_iter()
            .find(|row| row.key == *key)
            .map(|row| row.status);
        assert_eq!(shown.as_deref(), drawn_status, "{name}");
        assert_eq!(tally(&harness, name), held, "{name}");
        assert_eq!(tab_label(&harness).as_deref(), Some(count_label), "{name}");
    }
}

#[test]
fn a_backlog_load_asked_before_a_move_lands_the_row_with_a_later_save() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[6];
    let load = fake.hold(Call::BoardBacklog);
    harness.send(Intent::Refresh);
    await_sent(&harness, Call::BoardBacklog, 1);
    let reread = fake.hold_on(Call::SprintIssues, "15");
    move_to(&harness, key, TO_15);
    answered(&harness, key);
    open_row(&harness, key);
    pick_status(&harness, key, IN_PROGRESS);
    harness.settle();

    load.release();
    settle_refresh(&harness);

    assert_eq!(board_sync(&harness), Some(Indicator::Updated));
    assert_eq!(row(&harness, key).status, "In Progress");
    assert_eq!(tally(&harness, "Sprint 15"), text("1 2 0", "3 issues"));
    reread.release();
}

#[test]
fn a_board_load_asked_before_a_move_lands_the_card_with_a_later_save() {
    let (fake, mix) = mix_world();
    let key = &mix.keys[6];
    let (harness, cards, load) = backlog_with_a_board_load_held(&fake);
    move_to(&harness, key, TO_14);
    answered(&harness, key);
    open_row(&harness, key);
    pick_status(&harness, key, IN_PROGRESS);
    harness.settle();
    fake.with_world(|world| drop(world.move_to_backlog(&json!({ "issues": [key] }))));
    set_status(&fake, key, "To Do");

    load.release();
    harness.settle();
    let next = fake.hold_where(Call::SprintIssues, &cards);
    harness.send(show_tab(BoardTab::Board));

    assert!(column_keys(&harness, "In Progress").contains(key));
    assert!(!column_keys(&harness, "To Do").contains(key));
    next.release();
}

#[test]
fn a_stale_sprint_read_back_leaves_a_newer_pane_pick_alone() {
    for refused in [true, false] {
        let (fake, mix, harness) = opened();
        let key = &mix.keys[5];
        let shown = |harness: &CoreHarness| support::property::value(harness, SPRINT);
        let read = support::property::text;
        open_row(&harness, key);
        let stale = fake.hold_on(Call::ReadContent, key);
        pick(&harness, SPRINT, "Sprint 16");
        harness.settle();
        move_to(&harness, key, BACKLOG);
        answered(&harness, key);
        if refused {
            fake.refuse_next_on(Call::MoveToSprint, key, 404);
        }
        let moving = fake.hold_on(Call::MoveToSprint, key);
        pick(&harness, SPRINT, "Sprint 14");
        let fresh = fake.hold_on(Call::ReadContent, key);
        let newer = if refused {
            Some(moving)
        } else {
            moving.release();
            harness.settle();
            None
        };
        in_sprint(&fake, key, 16);

        stale.release();
        harness.settle();

        assert_eq!(count(&harness, Call::ReadContent), 2 - usize::from(refused));
        assert!(saving(&harness, SPRINT), "{refused}");
        assert_eq!(shown(&harness), read("Sprint 14"), "{refused}");
        if let Some(moving) = newer {
            moving.release();
            done(&harness, SPRINT);
            harness.settle();

            assert_eq!(shown(&harness), read("Backlog"));
            let failures = pane_view(&harness).failures;
            assert_eq!(failures.len(), 1, "{failures:?}");
            assert!(failures[0].starts_with("Sprint not saved:"), "{failures:?}");
        } else {
            in_sprint(&fake, key, 14);
            fresh.release();
            done(&harness, SPRINT);
            harness.settle();

            assert_eq!(shown(&harness), read("Sprint 14"));
            assert_eq!(pane_view(&harness).failures, Vec::<String>::new());
        }
    }
}

#[test]
fn the_menu_closes_when_a_refresh_moves_its_row_to_another_section() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[6];
    open_menu(&harness, key);
    fake.with_world(|world| world.sprint_mut(16).unwrap().state = "closed".to_owned());
    refresh_done(&harness);
    assert_eq!(
        items(&harness),
        offered(&[
            ("Sprint 14", "active, on the board"),
            ("Sprint 15", "Nov 30 to Dec 12"),
        ])
    );
    in_sprint(&fake, key, 15);
    fake.clear_requests();

    refresh_done(&harness);

    assert_eq!(row(&harness, key).move_to, MoveControl::Ready);
    assert_eq!(menu(&harness), None);
    intent(&harness, BoardIntent::ChooseMoveHighlight);
    assert_eq!(moves(&harness), 0);
}

#[test]
fn the_menu_closes_when_another_moves_reread_moves_its_row() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[5];
    let reread = fake.hold_on(Call::SprintIssues, "15");
    move_to(&harness, &mix.keys[6], TO_15);
    answered(&harness, &mix.keys[6]);
    open_menu(&harness, key);
    assert!(menu(&harness).is_some());
    fake.with_world(|world| drop(world.move_to_backlog(&json!({ "issues": [key] }))));

    reread.release();
    harness.settle();

    assert!(
        drawn_section(&harness, "Backlog")
            .rows
            .iter()
            .any(|row| row.key == *key)
    );
    assert_eq!(menu(&harness), None);
    intent(&harness, BoardIntent::ChooseMoveHighlight);
    assert_eq!(moves(&harness), 1);
}

#[test]
fn a_pane_pick_from_issues_updates_what_a_single_board_project_keeps() {
    for (moved, label, destination, on_board) in [
        (6, "Sprint 14", "Sprint 14", true),
        (0, "Sprint 16", "Sprint 16", false),
    ] {
        let (fake, mix, harness) = opened();
        let key = &mix.keys[moved];
        harness.send(Intent::ShowView {
            view: ViewKind::Issues,
        });
        select(&harness, key);
        harness.settle();
        let to = if on_board { "14" } else { "16" };
        let held = fake.hold_on(Call::MoveToSprint, key);

        pick(&harness, SPRINT, label);
        show_board(&harness);
        board_loaded(&harness);
        show_backlog(&harness);
        backlog_loaded(&harness);

        let rows = drawn_section(&harness, destination).rows;
        let last = rows.last().unwrap();
        assert_eq!((last.key.as_str(), last.saving), (key.as_str(), true));
        harness.send(Intent::ShowView {
            view: ViewKind::Issues,
        });
        fake.clear_requests();
        held.release();
        select(&harness, key);
        done(&harness, SPRINT);
        harness.settle();

        let reread = if on_board {
            [Call::BoardBacklog, Call::SprintIssues]
        } else {
            [Call::SprintIssues, Call::SprintIssues]
        };
        let mut lists: Vec<Call> = sent_calls(&fake)
            .into_iter()
            .filter(|call| matches!(call, Call::BoardBacklog | Call::SprintIssues))
            .collect();
        lists.sort_by_key(|call| format!("{call:?}"));
        assert_eq!(lists, reread, "{to}");
        fake.refuse_next(Call::Boards, 500);
        show_board(&harness);
        board_loaded(&harness);
        let carded = drawn_columns(&harness)
            .iter()
            .any(|(_, cards)| cards.contains(key));
        assert_eq!(carded, on_board, "{to}");
        fake.refuse_next(Call::Boards, 500);
        show_backlog(&harness);
        backlog_loaded(&harness);
        assert!(backlog_view(&harness).banner.is_some());
        let held: Vec<(String, Vec<String>)> = drawn(&harness)
            .into_iter()
            .filter(|(_, keys)| keys.contains(key))
            .collect();
        let names: Vec<&str> = held.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, [destination], "{to}");
    }
}

#[test]
fn an_earlier_moves_reread_landing_last_keeps_a_later_moves_placement() {
    let (fake, mix, harness) = opened();
    let (first, second) = (&mix.keys[6], &mix.keys[0]);
    let reread = fake.hold_on(Call::SprintIssues, "15");
    move_to(&harness, first, TO_15);
    answered(&harness, first);
    fake.refuse_next_on(Call::SprintIssues, "14", 500);
    move_to(&harness, second, BACKLOG);
    answered(&harness, second);
    in_sprint(&fake, second, 14);

    reread.release();
    harness.settle();

    assert_eq!(
        drawn(&harness),
        sections([
            at(&mix, &[1, 2, 3, 4]),
            vec![&mix.keys[5], first, &mix.working],
            Vec::new(),
            vec![second],
        ])
    );
}

#[test]
fn a_full_load_landing_after_a_newer_reread_keeps_the_reread_lists() {
    let (fake, mix, harness) = opened();
    let key = &mix.keys[6];
    let load = fake.hold_on(Call::SprintIssues, "14");
    harness.send(Intent::Refresh);
    await_sent(&harness, Call::SprintIssues, 1);
    move_to(&harness, key, TO_15);
    answered(&harness, key);
    let reread = sections([
        at(&mix, &[0, 1, 2, 3, 4]),
        vec![&mix.keys[5], key, &mix.working],
        Vec::new(),
        Vec::new(),
    ]);
    assert_eq!(drawn(&harness), reread);
    fake.with_world(|world| drop(world.move_to_backlog(&json!({ "issues": [key] }))));

    load.release();
    settle_refresh(&harness);

    assert_eq!(board_sync(&harness), Some(Indicator::Updated));
    assert_eq!(drawn(&harness), reread);
}

#[test]
fn a_load_of_a_board_no_longer_shown_lands_with_the_moved_card() {
    let (fake, mix) = mix_world();
    let first = fake.with_world(|world| world.board_def(1)).unwrap();
    let other = BoardDef::new(7, "Other board", "scrum", &[("To Do", &["10001"])]);
    set_boards(&fake, "CASE", vec![first, other]);
    let key = &mix.keys[6];
    let (harness, cards, load) = backlog_with_a_board_load_held(&fake);
    move_to(&harness, key, TO_14);
    answered(&harness, key);
    choose_board_named(&harness, "Other board");
    fake.with_world(|world| drop(world.move_to_backlog(&json!({ "issues": [key] }))));

    load.release();
    harness.settle();
    choose_board_named(&harness, "CASE board");
    let next = fake.hold_where(Call::SprintIssues, &cards);
    harness.send(show_tab(BoardTab::Board));

    assert!(column_keys(&harness, "To Do").contains(key));
    next.release();
}
