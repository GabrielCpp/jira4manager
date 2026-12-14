use jira_api::JiraError;
use serde_json::{Value, json};

use super::board::{
    NO_BOARD, answer_kind, board, columns, content, counts_loud, empty_columns, header_line,
    held_cards, line, line_text, load_of, loaded, open_card, refresh, retry, show, show_board,
    sync,
};
use super::property_edit::{
    KEY, SPRINT, answer_read, asked_save, choose, pane_generation, prop, read_of, text, values,
};
use super::sprint_move::{accepted, held, in_sprint_14, open_sprints, read_back, refused};
use super::{model, server_error};
use crate::app_model::{AppModel, Msg};
use crate::copy;
use crate::snapshot::{BoardContent, Indicator, ViewKind};
use crate::state::board::{BoardKind, BoardResult, ShownSprint};
use crate::test_support::named_columns;

const NOW: i64 = 1_795_867_200;

fn scrum_model() -> AppModel {
    let mut model = model();
    model.set_now(NOW);
    model
}

fn sprint(id: u64) -> ShownSprint {
    ShownSprint {
        id,
        name: format!("Sprint {id}"),
        end: Some("2026-11-30T09:00:00.000Z".to_owned()),
    }
}

fn sprint_cards(id: u64, keys: &[&str]) -> BoardResult {
    held_cards(line(1, BoardKind::Scrum), keys, Some(sprint(id)))
}

fn no_sprint() -> BoardResult {
    BoardResult::NoSprint(line(1, BoardKind::Scrum))
}

fn drawn(keys: &[&str]) -> Vec<(String, Vec<String>)> {
    named_columns(&[("To Do", keys), ("Done", &[])])
}

fn sprint_text(id: u64) -> String {
    let suffix = [
        copy::sprint_suffix(&format!("Sprint {id}")),
        copy::sprint_end_suffix("Nov 30"),
    ]
    .concat();
    format!("{}{suffix}", line_text(1, "Scrum"))
}

fn empty_view(id: u64) -> BoardContent {
    empty_columns(copy::sprint_empty(&format!("Sprint {id}")), false)
}

fn kept_kind(kind: Option<BoardResult>) -> AppModel {
    let mut model = scrum_model();
    let generation = show_board(&mut model);
    answer_kind(&mut model, "A", generation, kind);
    model
}

fn kept(result: BoardResult) -> AppModel {
    kept_kind(Some(result))
}

fn answered(model: &mut AppModel, result: Result<BoardResult, JiraError>) {
    let generation = load_of(&refresh(model)).1;
    loaded(model, "A", generation, result);
}

#[test]
fn a_first_scrum_load_draws_no_line_until_it_succeeds() {
    let mut model = scrum_model();
    let generation = show_board(&mut model);
    assert_eq!(content(&model), BoardContent::Loading);
    assert_eq!(header_line(&model), None);

    loaded(&mut model, "A", generation, Err(server_error()));

    assert_eq!(header_line(&model), None);
    assert_eq!(sync(&model), Some(Indicator::RefreshFailed));
    let generation = load_of(&retry(&mut model)).1;
    assert_eq!(header_line(&model), None);
    loaded(&mut model, "A", generation, Ok(sprint_cards(14, &["A-1"])));
    assert_eq!(header_line(&model), Some(sprint_text(14)));
    assert_eq!(columns(&model), drawn(&["A-1"]));
    assert_eq!(sync(&model), Some(Indicator::Updated));
}

#[test]
fn a_revisit_shows_the_kept_sprint_line_at_once() {
    let mut model = kept(sprint_cards(14, &["A-1"]));
    show(&mut model, ViewKind::Issues);

    show(&mut model, ViewKind::Board);

    assert_eq!(header_line(&model), Some(sprint_text(14)));
    assert_eq!(columns(&model), drawn(&["A-1"]));
    assert_eq!(sync(&model), Some(Indicator::Refreshing));
}

#[test]
fn a_refresh_replaces_each_scrum_result_with_the_answered_one() {
    let kinds = || {
        [
            Some(sprint_cards(14, &["A-1"])),
            Some(sprint_cards(15, &[])),
            Some(no_sprint()),
            NO_BOARD,
        ]
    };
    for before in kinds() {
        for after in kinds() {
            let fresh = kept_kind(after.clone());
            let wanted = (board(&fresh), header_line(&fresh));
            let mut model = kept_kind(before.clone());

            let generation = load_of(&refresh(&mut model)).1;
            answer_kind(&mut model, "A", generation, after.clone());

            assert_eq!((board(&model), header_line(&model)), wanted, "{before:?}");
            assert_eq!(sync(&model), Some(Indicator::Updated));
        }
    }
}

#[test]
fn each_scrum_result_reads_as_its_own_view_and_line() {
    for (result, drawn_as, line_shown) in [
        (sprint_cards(15, &[]), empty_view(15), sprint_text(15)),
        (no_sprint(), BoardContent::NoSprint, line_text(1, "Scrum")),
    ] {
        let model = kept(result);

        assert_eq!(content(&model), drawn_as);
        assert_eq!(header_line(&model), Some(line_shown));
    }
}

#[test]
fn a_failed_refresh_keeps_each_scrum_result_and_line_under_the_message() {
    for result in [
        sprint_cards(14, &["A-1"]),
        sprint_cards(14, &[]),
        no_sprint(),
    ] {
        let mut model = kept(result.clone());
        let before = (content(&model), header_line(&model));
        let shown = |model: &AppModel| (counts_loud(content(model)), header_line(model));

        answered(&mut model, Err(server_error()));

        assert_eq!(shown(&model), before, "{result:?}");
        assert!(board(&model).banner.is_some());
        assert_eq!(sync(&model), Some(Indicator::RefreshFailed));
        let generation = load_of(&retry(&mut model)).1;
        assert_eq!(shown(&model), before, "{result:?}");
        assert_eq!(board(&model).banner, None);
        assert_eq!(sync(&model), Some(Indicator::Refreshing));
        loaded(&mut model, "A", generation, Ok(no_sprint()));
        assert_eq!(content(&model), BoardContent::NoSprint);
    }
}

#[test]
fn leaving_a_first_scrum_load_keeps_nothing_of_it() {
    let mut model = scrum_model();
    let generation = show_board(&mut model);
    show(&mut model, ViewKind::Issues);

    loaded(&mut model, "A", generation, Ok(sprint_cards(14, &["A-1"])));
    show(&mut model, ViewKind::Board);

    assert_eq!(content(&model), BoardContent::Loading);
    assert_eq!(header_line(&model), None);
}

fn open_in_sprint_14(value: &Value) -> AppModel {
    let mut model = kept(sprint_cards(14, &[KEY, "A-2"]));
    open_card(&mut model, KEY);
    let generation = pane_generation(&model);
    answer_read(&mut model, generation, Ok(read_of(KEY, value)));
    model
}

fn move_to(model: &mut AppModel, token: &str, name: &str) {
    open_sprints(model);
    choose(model, token);
    accepted(model);
    let id: u64 = token.parse().unwrap();
    read_back(model, json!([held(id, name, "future")]));
}

#[test]
fn a_confirmed_move_out_of_the_shown_sprint_removes_the_card_and_a_move_back_appends_it() {
    let mut model = open_in_sprint_14(&in_sprint_14());

    move_to(&mut model, "15", "Sprint 15");

    assert_eq!(columns(&model), drawn(&["A-2"]));
    assert!(model.pane.is_some());

    move_to(&mut model, "14", "Sprint 14");

    assert_eq!(columns(&model), drawn(&["A-2", KEY]));
}

#[test]
fn a_pending_or_refused_move_leaves_the_card_where_it_is() {
    let mut model = open_in_sprint_14(&in_sprint_14());
    open_sprints(&mut model);
    choose(&mut model, "15");
    assert_eq!(columns(&model), drawn(&[KEY, "A-2"]));

    refused(&mut model, server_error());

    assert_eq!(columns(&model), drawn(&[KEY, "A-2"]));
}

#[test]
fn a_failed_read_back_follows_the_destination_and_the_last_card_gone_leaves_the_empty_line() {
    let mut model = kept(sprint_cards(14, &[KEY]));
    open_card(&mut model, KEY);
    let generation = pane_generation(&model);
    answer_read(&mut model, generation, Ok(read_of(KEY, &in_sprint_14())));
    open_sprints(&mut model);
    choose(&mut model, "15");
    accepted(&mut model);

    let save = asked_save(&model, KEY, SPRINT);
    model.update(Msg::PropertyRead {
        epoch: model.epoch,
        key: KEY.to_owned(),
        field: SPRINT.to_owned(),
        save,
        result: Err(server_error()),
    });

    assert_eq!(content(&model), empty_view(14));
}

#[test]
fn a_refresh_asked_before_a_move_keeps_the_card_out_when_its_old_answer_lands() {
    let mut model = open_in_sprint_14(&in_sprint_14());
    let generation = load_of(&refresh(&mut model)).1;

    move_to(&mut model, "15", "Sprint 15");
    loaded(
        &mut model,
        "A",
        generation,
        Ok(sprint_cards(14, &[KEY, "A-2"])),
    );

    assert_eq!(columns(&model), drawn(&["A-2"]));
}

#[test]
fn a_move_into_the_shown_sprint_draws_no_card_for_an_issue_the_load_never_listed() {
    let mut model = open_in_sprint_14(&values());
    answered(&mut model, Ok(sprint_cards(14, &["A-2"])));

    move_to(&mut model, "14", "Sprint 14");

    assert_eq!(prop(&model, SPRINT).value, text("Sprint 14"));
    assert_eq!(columns(&model), drawn(&["A-2"]));
}
