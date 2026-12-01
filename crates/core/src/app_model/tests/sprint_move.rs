use jira_api::{IssueDetail, JiraError, Transition};
use serde_json::{Value, json};

use super::property_edit::{
    KEY, OTHER, SPRINT, answer_read, choose, content_of, control, find, highlighted, hold,
    labels_of_list, lead, list, listed_model, message, open, open_field, open_list,
    pane_generation, picks_answered, prop, read_back_on, read_of, refused_with, row_of, search,
    shown, signed_out, ticked, toast, unauthorized, values, with_value,
};
use super::{pane, select_issue, send, server_error};
use crate::app_model::{AppModel, Cmd, Msg};
use crate::copy;
use crate::snapshot::{Intent, MessageKind, PropertyControl, Reading};
use crate::state::pick_list::{PickAnswer, PickRead, PickWhat};
use crate::state::properties::Lead;
use crate::test_rows::{dated_sprint, sprint};

fn sprints() -> PickAnswer {
    PickAnswer::Sprints(vec![
        dated_sprint(
            14,
            "Sprint 14",
            "active",
            "1970-01-17T09:00:00.000Z",
            "1970-01-28T09:00:00.000Z",
        ),
        sprint(15, "Sprint 15", "future"),
        sprint(16, "Sprint 16", "future"),
    ])
}

pub(super) fn held(id: u64, name: &str, state: &str) -> Value {
    json!({"id": id, "name": name, "state": state})
}

pub(super) fn in_sprint_14() -> Value {
    with_value(SPRINT, json!([held(14, "Sprint 14", "active")]))
}

fn detail_in(values: &Value, change: impl FnOnce(&mut IssueDetail)) -> AppModel {
    let mut model = listed_model();
    let generation = select_issue(&mut model, KEY);
    let mut read = read_of(KEY, values);
    change(&mut read);
    answer_read(&mut model, generation, Ok(read));
    model
}

fn ready_in(values: &Value) -> AppModel {
    detail_in(values, |_| {})
}

fn backlog() -> AppModel {
    ready_in(&values())
}

fn done_status() -> jira_api::Status {
    serde_json::from_value(json!({
        "id": "3", "name": "Done", "statusCategory": {"key": "done"},
    }))
    .unwrap()
}

fn sprint_read(cmds: &[Cmd]) -> PickRead {
    match cmds {
        [Cmd::LoadPicks { read, .. }] => read.clone(),
        other => panic!("expected one sprint read, got {} commands", other.len()),
    }
}

pub(super) fn open_sprints(model: &mut AppModel) -> PickRead {
    let read = sprint_read(&open_field(model, SPRINT));
    hold(model, &read, sprints());
    read
}

fn moved(cmds: &[Cmd]) -> (String, Option<u64>) {
    match cmds {
        [Cmd::MoveIssues { keys, to, .. }] => (keys.join(","), *to),
        other => panic!("expected one move, got {} commands", other.len()),
    }
}

fn pick_sprint(model: &mut AppModel, token: &str) -> Vec<Cmd> {
    open_sprints(model);
    choose(model, token)
}

fn answered(model: &mut AppModel, key: &str, result: Result<(), JiraError>) -> Vec<Cmd> {
    let run = model
        .move_runs
        .iter()
        .find(|(_, run)| run.keys.iter().any(|held| held == key))
        .map_or(0, |(run, _)| *run);
    model.update(Msg::IssuesMoved {
        epoch: model.epoch,
        run,
        result,
    })
}

pub(super) fn accepted(model: &mut AppModel) -> Vec<Cmd> {
    answered(model, KEY, Ok(()))
}

pub(super) fn read_back(model: &mut AppModel, value: Value) -> Vec<Cmd> {
    read_back_on(model, KEY, SPRINT, Ok(content_of(KEY, SPRINT, Some(value))))
}

pub(super) fn refused(model: &mut AppModel, error: JiraError) -> Vec<Cmd> {
    answered(model, KEY, Err(error))
}

fn row(model: &AppModel) -> (Reading, Option<String>, Option<String>) {
    let row = prop(model, SPRINT);
    (row.value, row.mark, row.note)
}

fn plain(text: &str) -> (Reading, Option<String>, Option<String>) {
    (Reading::Text(text.to_owned()), None, None)
}

fn active(text: &str) -> (Reading, Option<String>, Option<String>) {
    (
        Reading::Text(text.to_owned()),
        Some(copy::ACTIVE_MARK.to_owned()),
        None,
    )
}

#[test]
fn the_row_marks_an_active_sprint_alone_and_reads_backlog_without_one() {
    assert_eq!(row(&backlog()), plain("Backlog"));
    assert_eq!(row(&ready_in(&in_sprint_14())), active("Sprint 14"));
    let future = with_value(SPRINT, json!([held(15, "Sprint 15", "future")]));
    assert_eq!(row(&ready_in(&future)), plain("Sprint 15"));
    let kept = with_value(SPRINT, json!([held(13, "Sprint 13", "closed")]));
    assert_eq!(row(&ready_in(&kept)), plain("Backlog"));
}

#[test]
fn only_a_screen_holding_the_field_on_an_issue_not_done_offers_the_picker() {
    let mut absent = detail_in(&values(), |read| {
        read.editmeta.fields.retain(|field| field.id != SPRINT);
    });
    assert!(find(&absent, SPRINT).is_none_or(|row| row.control == PropertyControl::None));
    assert!(open_field(&mut absent, SPRINT).is_empty());

    let mut done = detail_in(&in_sprint_14(), |read| {
        read.fields.status = done_status();
    });
    assert_eq!(control(&done, SPRINT), PropertyControl::None);
    assert!(open_field(&mut done, SPRINT).is_empty());
    assert_eq!(list(&done), None);

    let ignoring_operations = detail_in(&values(), |read| {
        for field in &mut read.editmeta.fields {
            field.operations.clear();
        }
    });
    assert_eq!(control(&ignoring_operations, SPRINT), PropertyControl::Pick);
}

#[test]
fn opening_reads_the_projects_sprints_and_offers_backlog_alone_while_loading() {
    let mut model = ready_in(&in_sprint_14());

    let read = sprint_read(&open_field(&mut model, SPRINT));

    assert_eq!(
        read.what,
        PickWhat::Sprints {
            project: "A".to_owned()
        }
    );
    let view = open_list(&model);
    assert_eq!(
        (view.name.as_str(), view.search_label.as_str()),
        ("Sprint", copy::list_search_label("Sprint").as_str())
    );
    assert!(view.loading && !view.multi && !view.radio);
    assert_eq!(view.hint, copy::ENTER_CHOOSES);
    assert_eq!(view.footer, None);
    assert_eq!(labels_of_list(&model), ["Backlog"]);
    assert_eq!(ticked(&model), Vec::<String>::new());
    assert_eq!(highlighted(&model), None);
    assert!(open_field(&mut model, SPRINT).is_empty());
}

#[test]
fn the_lead_shortcut_opens_the_sprint_picker() {
    let mut model = backlog();

    sprint_read(&lead(&mut model, Lead::Sprint));

    assert_eq!(open_list(&model).field, SPRINT);
}

#[test]
fn the_rows_list_the_other_destinations_and_highlight_the_first() {
    let mut model = ready_in(&in_sprint_14());

    open_sprints(&mut model);

    assert_eq!(
        labels_of_list(&model),
        ["Sprint 15", "Sprint 16", "Backlog"]
    );
    assert_eq!(ticked(&model), Vec::<String>::new());
    assert_eq!(highlighted(&model).as_deref(), Some("Sprint 15"));
    let details: Vec<Option<String>> = open_list(&model)
        .rows
        .into_iter()
        .map(|row| row.detail)
        .collect();
    assert_eq!(
        details,
        [
            copy::NO_DATES_YET,
            copy::NO_DATES_YET,
            copy::NO_SPRINT_DETAIL
        ]
        .map(|detail| Some(detail.to_owned()))
    );
}

#[test]
fn a_required_sprint_field_offers_no_backlog_row() {
    let mut model = detail_in(&in_sprint_14(), |read| {
        for field in &mut read.editmeta.fields {
            field.required |= field.id == SPRINT;
        }
    });

    open_sprints(&mut model);

    assert_eq!(labels_of_list(&model), ["Sprint 15", "Sprint 16"]);
}

#[test]
fn the_current_sprint_is_not_offered_and_choosing_it_sends_nothing() {
    let mut model = ready_in(&in_sprint_14());

    assert!(pick_sprint(&mut model, "14").is_empty());

    assert!(list(&model).is_some());
    assert_eq!(row(&model), active("Sprint 14"));
}

#[test]
fn the_arrows_and_enter_move_the_issue_to_the_highlighted_sprint() {
    let mut model = backlog();
    open_sprints(&mut model);

    send(&mut model, Intent::MovePropertyHighlight { down: true });
    let cmds = send(&mut model, Intent::ChoosePropertyHighlight);

    assert_eq!(moved(&cmds), (KEY.to_owned(), Some(15)));
}

#[test]
fn a_pick_closes_the_picker_and_shows_the_destination_saving() {
    let mut model = backlog();

    let cmds = pick_sprint(&mut model, "14");

    assert_eq!(moved(&cmds), (KEY.to_owned(), Some(14)));
    assert_eq!(list(&model), None);
    assert_eq!(row(&model), active("Sprint 14"));
    assert_eq!(control(&model, SPRINT), PropertyControl::Saving);
    assert!(pane(&model).saving);
    assert!(row_of(&model, KEY).saving);
    assert!(!row_of(&model, OTHER).saving);
    assert!(open_field(&mut model, SPRINT).is_empty());
    assert_eq!(list(&model), None);
    assert_eq!(message(&model), None);
}

#[test]
fn picking_backlog_moves_to_the_backlog() {
    let mut model = ready_in(&in_sprint_14());

    let cmds = pick_sprint(&mut model, "none");

    assert_eq!(moved(&cmds), (KEY.to_owned(), None));
    assert_eq!(row(&model), plain("Backlog"));
}

#[test]
fn a_confirmed_move_toasts_with_dismiss_and_reads_the_sprint_back() {
    for (token, text, back) in [
        (
            "15",
            "A-1 moved to Sprint 15",
            json!([held(15, "Sprint 15", "future")]),
        ),
        ("none", "A-1 moved to the backlog", Value::Null),
    ] {
        let mut model = ready_in(&in_sprint_14());
        pick_sprint(&mut model, token);

        let cmds = accepted(&mut model);

        assert!(matches!(
            &cmds[..],
            [Cmd::ReadProperty { field, .. }, Cmd::StartTimer { duration, .. }]
                if field == SPRINT && *duration == copy::CONFIRMATION_TIME
        ));
        let shown = message(&model).unwrap();
        assert_eq!(
            (shown.text.as_str(), shown.kind, shown.dismiss),
            (text, MessageKind::Confirmation, true)
        );
        assert_eq!(control(&model, SPRINT), PropertyControl::Saving);
        assert!(read_back(&mut model, back).is_empty());
        assert_eq!(control(&model, SPRINT), PropertyControl::Pick);
        assert!(!pane(&model).saving);
    }
}

#[test]
fn the_read_back_value_replaces_the_destination() {
    let mut model = backlog();
    pick_sprint(&mut model, "15");
    accepted(&mut model);

    read_back(&mut model, json!([held(15, "Sprint 15b", "active")]));

    assert_eq!(row(&model), active("Sprint 15b"));
}

#[test]
fn a_failed_read_back_keeps_the_destination_with_the_line_until_the_row_opens() {
    for result in [
        Err(server_error()),
        Ok(content_of(KEY, SPRINT, Some(json!("junk")))),
    ] {
        let mut model = backlog();
        pick_sprint(&mut model, "15");
        accepted(&mut model);

        read_back_on(&mut model, KEY, SPRINT, result);

        let kept = (
            Reading::Text("Sprint 15".to_owned()),
            None,
            Some(copy::REREAD.to_owned()),
        );
        assert_eq!(row(&model), kept);
        assert_eq!(toast(&model).as_deref(), Some("A-1 moved to Sprint 15"));

        open_sprints(&mut model);

        assert_eq!(row(&model), kept);
        assert_eq!(
            labels_of_list(&model),
            ["Sprint 14", "Sprint 16", "Backlog"]
        );
        choose(&mut model, "14");
        assert_eq!(row(&model), active("Sprint 14"));
    }
}

#[test]
fn a_refused_move_restores_the_row_with_the_move_toast_and_the_pane_line() {
    let cases = [
        (
            refused_with(400, &["No such sprint."], &[]),
            "HTTP 400: No such sprint.",
        ),
        (refused_with(500, &[], &[]), "HTTP 500"),
        (JiraError::rate_limited(Some(3)), "HTTP 429"),
        (
            JiraError::RateLimited {
                retry_after: Some(3),
                messages: vec!["Slow down.".to_owned()],
                fields: Vec::new(),
            },
            "HTTP 429: Slow down.",
        ),
        (JiraError::Unreachable, copy::ISSUES_NOT_REACHED),
    ];
    for (error, reason) in cases {
        let mut model = ready_in(&in_sprint_14());
        pick_sprint(&mut model, "15");

        refused(&mut model, error.clone());

        assert_eq!(
            toast(&model).as_deref(),
            Some("1 issue did not move. A-1 is back in Sprint 14."),
            "{error:?}"
        );
        let shown = message(&model).unwrap();
        assert_eq!(
            (shown.kind, shown.dismiss),
            (MessageKind::Failure, true),
            "{error:?}"
        );
        assert_eq!(
            pane(&model).failures,
            [format!("Sprint not saved: {reason}")],
            "{error:?}"
        );
        assert_eq!(row(&model), active("Sprint 14"));
        assert_eq!(control(&model, SPRINT), PropertyControl::Pick);
        assert!(!row_of(&model, KEY).saving);
    }
}

#[test]
fn the_next_pick_removes_the_refusal_line() {
    let mut model = ready_in(&in_sprint_14());
    pick_sprint(&mut model, "15");
    refused(&mut model, server_error());

    pick_sprint(&mut model, "16");

    assert_eq!(pane(&model).failures, Vec::<String>::new());
    assert_eq!(message(&model), None);
}

#[test]
fn a_401_on_the_move_the_read_back_or_the_sprint_read_ends_the_session_without_a_toast() {
    let mut model = backlog();
    pick_sprint(&mut model, "15");
    refused(&mut model, unauthorized());
    signed_out(&model);

    let mut model = backlog();
    pick_sprint(&mut model, "15");
    accepted(&mut model);
    read_back_on(&mut model, KEY, SPRINT, Err(unauthorized()));
    signed_out(&model);

    let mut model = backlog();
    let read = sprint_read(&open_field(&mut model, SPRINT));
    let generation = pane_generation(&model);
    picks_answered(&mut model, generation, read.serial, Err(unauthorized()));
    signed_out(&model);
}

#[test]
fn a_result_for_the_issue_left_changes_its_row_alone_and_still_toasts() {
    let mut model = backlog();
    pick_sprint(&mut model, "15");
    open(&mut model, OTHER);
    let before = shown(&model);

    accepted(&mut model);
    read_back(&mut model, json!([held(15, "Sprint 15", "future")]));

    assert_eq!(shown(&model), before);
    assert!(!row_of(&model, KEY).saving);
    assert_eq!(toast(&model).as_deref(), Some("A-1 moved to Sprint 15"));
}

#[test]
fn a_destination_shows_over_a_reread_of_the_issue_while_saving() {
    let mut model = backlog();
    pick_sprint(&mut model, "15");

    open(&mut model, OTHER);
    open(&mut model, KEY);

    assert_eq!(row(&model), plain("Sprint 15"));
    assert_eq!(control(&model, SPRINT), PropertyControl::Saving);
}

#[test]
fn typing_never_reads_and_try_again_reads_once_after_a_failure() {
    let mut model = backlog();
    let read = sprint_read(&open_field(&mut model, SPRINT));
    assert!(search(&mut model, "15").is_empty());
    assert!(send(&mut model, Intent::RetryPropertyList).is_empty());

    let generation = pane_generation(&model);
    picks_answered(&mut model, generation, read.serial, Err(server_error()));
    assert!(open_list(&model).error.is_some());
    assert!(search(&mut model, "1").is_empty());
    let again = sprint_read(&send(&mut model, Intent::RetryPropertyList));

    assert_ne!(again.serial, read.serial);
    assert!(open_list(&model).loading);
    hold(&mut model, &read, sprints());
    assert!(open_list(&model).loading);
    hold(&mut model, &again, PickAnswer::NoBoard);
    assert_eq!(
        open_list(&model).nothing.as_deref(),
        Some(copy::NO_SCRUM_BOARD)
    );
}

#[test]
fn a_read_with_no_destination_closes_the_picker_and_leaves_the_field_as_text() {
    let mut model = backlog();
    let read = sprint_read(&open_field(&mut model, SPRINT));

    hold(&mut model, &read, PickAnswer::Sprints(Vec::new()));

    assert_eq!(list(&model), None);
    assert_eq!(control(&model, SPRINT), PropertyControl::None);
    assert!(open_field(&mut model, SPRINT).is_empty());
}

#[test]
fn a_search_that_matches_no_sprint_says_so() {
    let mut model = backlog();
    open_sprints(&mut model);

    search(&mut model, "zzz");

    assert_eq!(open_list(&model).nothing.as_deref(), Some(copy::NO_MATCHES));
}

fn offer_done(model: &mut AppModel) {
    let generation = pane_generation(model);
    let transitions: Vec<Transition> = serde_json::from_value(json!([
        {"id": "31", "name": "Done",
         "to": {"id": "3", "name": "Done", "statusCategory": {"key": "done"}}},
        {"id": "21", "name": "Doing",
         "to": {"id": "2", "name": "Doing", "statusCategory": {"key": "indeterminate"}}},
    ]))
    .unwrap();
    model.update(Msg::TransitionsLoaded {
        epoch: model.epoch,
        generation,
        result: Ok(transitions),
    });
}

fn pick_status(model: &mut AppModel, status: &str) {
    send(
        model,
        Intent::PickStatus {
            key: KEY.to_owned(),
            status_id: status.to_owned(),
        },
    );
}

#[test]
fn a_status_turning_done_closes_the_open_picker() {
    let mut model = backlog();
    offer_done(&mut model);
    let read = open_sprints(&mut model);

    pick_status(&mut model, "3");

    assert_eq!(list(&model), None);
    assert_eq!(control(&model, SPRINT), PropertyControl::None);
    hold(&mut model, &read, sprints());
    assert_eq!(list(&model), None);
}

#[test]
fn a_status_that_stays_open_keeps_the_picker_and_a_confirmed_done_closes_it() {
    let mut model = backlog();
    offer_done(&mut model);
    open_sprints(&mut model);
    pick_status(&mut model, "2");
    assert!(list(&model).is_some());

    let epoch = model.epoch;
    model.update(Msg::StatusRead {
        epoch,
        key: KEY.to_owned(),
        result: Ok(serde_json::from_value(json!({
            "key": KEY,
            "fields": {"status": {"id": "3", "name": "Done",
                "statusCategory": {"key": "done"}}},
        }))
        .unwrap()),
    });

    assert_eq!(list(&model), None);
    assert_eq!(control(&model, SPRINT), PropertyControl::None);
}

#[test]
fn a_change_out_of_done_that_fails_closes_the_picker_for_good() {
    let refused = |epoch| Msg::TransitionRan {
        epoch,
        key: KEY.to_owned(),
        result: Err(server_error()),
    };
    let unconfirmed = |epoch| Msg::StatusRead {
        epoch,
        key: KEY.to_owned(),
        result: Err(server_error()),
    };
    for failure in [
        &refused as &dyn Fn(u64) -> Msg,
        &unconfirmed as &dyn Fn(u64) -> Msg,
    ] {
        let mut model = detail_in(&values(), |read| read.fields.status = done_status());
        offer_done(&mut model);
        pick_status(&mut model, "2");
        let read = sprint_read(&open_field(&mut model, SPRINT));

        let epoch = model.epoch;
        model.update(failure(epoch));

        assert_eq!(control(&model, SPRINT), PropertyControl::None);
        hold(&mut model, &read, sprints());
        offer_done(&mut model);
        pick_status(&mut model, "2");
        assert_eq!(list(&model), None);
        assert_eq!(control(&model, SPRINT), PropertyControl::Pick);
        open_sprints(&mut model);
        assert!(list(&model).is_some());
    }
}

#[test]
fn a_confirmation_is_dropped_under_a_refusal_and_replaced_by_one() {
    let two_moves = || {
        let mut model = backlog();
        pick_sprint(&mut model, "15");
        open(&mut model, OTHER);
        let read = sprint_read(&send(
            &mut model,
            Intent::OpenProperty {
                key: OTHER.to_owned(),
                field: SPRINT.to_owned(),
            },
        ));
        hold(&mut model, &read, sprints());
        choose(&mut model, "16");
        model
    };
    let refuse = |model: &mut AppModel| {
        answered(model, OTHER, Err(server_error()));
    };
    let confirm = |model: &mut AppModel| {
        accepted(model);
        read_back(model, json!([held(15, "Sprint 15", "future")]))
    };
    let refusal = "1 issue did not move. A-2";

    let mut model = two_moves();
    refuse(&mut model);
    assert!(matches!(confirm(&mut model)[..], []));
    assert!(toast(&model).unwrap().starts_with(refusal));
    assert!(send(&mut model, Intent::DismissMessage).is_empty());
    assert_eq!(message(&model), None);

    let mut model = two_moves();
    confirm(&mut model);
    refuse(&mut model);
    assert!(toast(&model).unwrap().starts_with(refusal));
}

#[test]
fn a_move_keeps_the_rows_group_and_position_and_clears_the_mark_when_it_ends() {
    let mut model = backlog();
    let before = super::keys(&model);

    pick_sprint(&mut model, "15");
    assert_eq!(super::keys(&model), before);
    accepted(&mut model);
    read_back(&mut model, json!([held(15, "Sprint 15", "future")]));

    assert_eq!(super::keys(&model), before);
    assert!(!row_of(&model, KEY).saving);
}
