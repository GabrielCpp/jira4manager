use jira_api::{CreateField, FieldError, IssueRow, JiraError};
use serde_json::{Value, json};

use super::create::{
    created, open_in, press, refused, screen_of, sent_create, submit, switch, toast, typed, view,
};
use super::create_picks::{answered, choose_row, epics, open_list, picked};
use super::pills::{open as open_rows, tick, ticked, under};
use super::{keys, row};
use crate::app_model::{AppModel, Cmd, Msg};
use crate::copy;
use crate::snapshot::{Intent, Pill};
use crate::state::create::NONE_TOKEN;
use crate::test_rows::parent_field;

const ALPHA: &str = "A-100 Alpha launch";
const GAMMA: &str = "A-102 Gamma";

fn rows() -> Vec<IssueRow> {
    let mut backend = row("A-3", "To Do");
    backend.fields.labels = vec!["backend".to_owned()];
    vec![
        under(row("A-1", "To Do"), "A-100", Some("Alpha launch")),
        under(row("A-2", "To Do"), "A-101", None),
        backend,
        under(row("A-4", "To Do"), "A-102", Some("Gamma")),
    ]
}

fn filtered(ticks: &[&str]) -> AppModel {
    let mut model = open_rows(rows());
    for text in ticks {
        tick(&mut model, Pill::Epic, text);
    }
    model
}

fn with_default() -> Vec<CreateField> {
    let mut parent = parent_field(false);
    parent.has_default_value = true;
    parent.default_value = Some(json!({"key": "CASE-3", "fields": {"summary": "Default epic"}}));
    screen_of(vec![parent])
}

fn with_parent() -> Vec<CreateField> {
    screen_of(vec![parent_field(false)])
}

fn without_parent() -> Vec<CreateField> {
    screen_of(Vec::new())
}

fn parent_text(model: &AppModel) -> String {
    picked(model, "parent")
}

fn started(ticks: &[&str], screen: Vec<CreateField>) -> (AppModel, u64) {
    open_in(filtered(ticks), screen)
}

fn sent_parent(model: &mut AppModel) -> Option<Value> {
    typed(model, "Fix login", "");
    let cmds = submit(model);
    sent_create(&cmds)
        .values
        .iter()
        .find_map(|(id, value)| (id == "parent").then(|| value.clone()))
}

fn choose_other(model: &mut AppModel) {
    let read = open_list(model, "parent").unwrap();
    answered(model, &read, epics());
    choose_row(model, "CASE-9");
}

fn clear_parent(model: &mut AppModel) {
    open_list(model, "parent");
    choose_row(model, NONE_TOKEN);
}

fn toast_text(model: &AppModel) -> Option<String> {
    toast(model).map(|(text, _, _)| text)
}

#[test]
fn one_ticked_epic_starts_parent_with_its_key_and_summary() {
    let (model, _) = started(&[ALPHA], with_parent());

    assert_eq!(parent_text(&model), ALPHA);
}

#[test]
fn every_other_filter_state_starts_parent_as_without_the_story() {
    let states: [&[&str]; 5] = [
        &[],
        &["No epic"],
        &[ALPHA, "No epic"],
        &[ALPHA, GAMMA],
        &[ALPHA, GAMMA, "No epic"],
    ];
    for ticks in states {
        let (model, _) = started(ticks, with_parent());
        assert_eq!(parent_text(&model), copy::NO_EPIC, "{ticks:?}");
        let (model, _) = started(ticks, with_default());
        assert_eq!(parent_text(&model), "CASE-3 Default epic", "{ticks:?}");
    }
}

#[test]
fn the_preselect_wins_over_a_parent_default_and_is_sent() {
    let (mut model, _) = started(&[ALPHA], with_default());

    assert_eq!(parent_text(&model), ALPHA);
    assert_eq!(sent_parent(&mut model), Some(json!({"key": "A-100"})));
}

#[test]
fn a_parent_is_sent_as_its_key_only_and_no_epic_link_goes_out() {
    let (mut model, _) = started(&[ALPHA], with_parent());
    typed(&mut model, "Fix login", "");

    let cmds = submit(&mut model);

    let ids: Vec<&str> = sent_create(&cmds)
        .values
        .iter()
        .map(|(id, _)| id.as_str())
        .collect();
    assert_eq!(ids, ["parent"]);
}

#[test]
fn an_epic_no_shown_row_names_is_still_the_preselect_and_opening_adds_no_search() {
    let mut model = filtered(&[GAMMA]);
    model.update(Msg::Intent(Intent::SetFilterText {
        text: "A-1".to_owned(),
    }));

    let cmds = press(&mut model, Intent::OpenCreate);

    assert!(matches!(
        cmds.as_slice(),
        [Cmd::LoadCreateTypes { .. }, Cmd::LoadLanding { .. }]
    ));
    press(&mut model, Intent::CloseCreate);
    let (model, _) = open_in(model, with_parent());
    assert_eq!(parent_text(&model), GAMMA);
}

#[test]
fn a_ticked_epic_with_no_summary_shows_its_key_alone() {
    let (model, _) = started(&["A-101"], with_parent());

    assert_eq!(parent_text(&model), "A-101");
}

#[test]
fn the_next_open_follows_the_epic_filter_and_no_other_filter() {
    let (mut model, _) = started(&[ALPHA], with_parent());
    assert_eq!(parent_text(&model), ALPHA);
    press(&mut model, Intent::CloseCreate);

    tick(&mut model, Pill::Epic, ALPHA);
    tick(&mut model, Pill::Epic, GAMMA);
    model.update(Msg::Intent(Intent::SetFilterText {
        text: "A-4".to_owned(),
    }));
    model.update(Msg::Intent(Intent::ToggleShowDone));
    tick(&mut model, Pill::Label, "backend");
    let (model, _) = open_in(model, with_parent());

    assert_eq!(parent_text(&model), GAMMA);
}

#[test]
fn another_epic_or_a_cleared_parent_replaces_the_preselect_in_the_request() {
    let (mut model, _) = started(&[ALPHA], with_parent());
    choose_other(&mut model);
    assert_eq!(parent_text(&model), "CASE-9 Intake form");
    assert_eq!(sent_parent(&mut model), Some(json!({"key": "CASE-9"})));

    let (mut model, _) = started(&[ALPHA], with_parent());
    clear_parent(&mut model);
    assert_eq!(parent_text(&model), copy::NO_EPIC);
    assert_eq!(sent_parent(&mut model), None);
}

#[test]
fn the_new_issue_shows_under_the_epic_with_a_plain_toast_and_the_filter_stays() {
    let (mut model, generation) = started(&[ALPHA], with_parent());
    assert_eq!(sent_parent(&mut model), Some(json!({"key": "A-100"})));

    created(&mut model, generation, "A-9");

    assert_eq!(keys(&model), ["A-1", "A-9"]);
    assert_eq!(toast_text(&model).as_deref(), Some("Created A-9."));
    assert_eq!(ticked(&model, Pill::Epic), [ALPHA]);
}

#[test]
fn a_text_filter_or_another_pill_hides_the_new_issue_under_the_epic() {
    let mut model = filtered(&[ALPHA]);
    model.update(Msg::Intent(Intent::SetFilterText {
        text: "A-1".to_owned(),
    }));
    let (mut model, generation) = open_in(model, with_parent());
    sent_parent(&mut model);
    created(&mut model, generation, "A-9");
    assert_eq!(keys(&model), ["A-1"]);
    assert_eq!(
        toast_text(&model).as_deref(),
        Some("Created A-9. Hidden by the current filters.")
    );

    let mut model = filtered(&[ALPHA]);
    tick(&mut model, Pill::Label, "backend");
    let (mut model, generation) = open_in(model, with_parent());
    sent_parent(&mut model);
    created(&mut model, generation, "A-9");
    assert_eq!(
        toast_text(&model).as_deref(),
        Some("Created A-9. Hidden by the current filters.")
    );
}

#[test]
fn a_changed_or_cleared_parent_or_a_screen_without_parent_hides_the_new_issue() {
    let (mut model, generation) = started(&[ALPHA], with_parent());
    choose_other(&mut model);
    sent_parent(&mut model);
    created(&mut model, generation, "A-9");
    assert_eq!(keys(&model), ["A-1"]);
    assert_eq!(
        toast_text(&model).as_deref(),
        Some("Created A-9. Hidden by the current filters.")
    );

    let (mut model, generation) = started(&[ALPHA], with_parent());
    clear_parent(&mut model);
    sent_parent(&mut model);
    created(&mut model, generation, "A-9");
    assert_eq!(keys(&model), ["A-1"]);
    assert_eq!(
        toast_text(&model).as_deref(),
        Some("Created A-9. Hidden by the current filters.")
    );

    let (mut model, generation) = started(&[ALPHA], without_parent());
    assert_eq!(sent_parent(&mut model), None);
    created(&mut model, generation, "A-9");
    assert_eq!(keys(&model), ["A-1"]);
    assert_eq!(
        toast_text(&model).as_deref(),
        Some("Created A-9. Hidden by the current filters.")
    );
}

#[test]
fn a_refused_create_keeps_the_preselected_or_changed_epic_and_the_typed_summary() {
    let refusal = || JiraError::Status {
        code: 400,
        messages: Vec::new(),
        fields: vec![FieldError {
            id: "parent".to_owned(),
            text: "Issue does not exist".to_owned(),
        }],
    };
    let (mut model, generation) = started(&[ALPHA], with_parent());
    typed(&mut model, "Fix login", "");
    submit(&mut model);

    refused(&mut model, generation, refusal());

    assert_eq!(parent_text(&model), ALPHA);
    assert_eq!(
        view(&model).fields.unwrap().rows[0].mark.as_deref(),
        Some("Issue does not exist")
    );
    assert_eq!(keys(&model), ["A-1"]);

    let (mut model, generation) = started(&[ALPHA], with_parent());
    choose_other(&mut model);
    typed(&mut model, "Fix login", "");
    submit(&mut model);

    refused(&mut model, generation, refusal());

    assert_eq!(parent_text(&model), "CASE-9 Intake form");
    assert!(model.create.is_some());
}

#[test]
fn a_switch_follows_the_parent_matrix() {
    let (mut model, generation) = started(&[ALPHA], with_parent());
    switch(&mut model, generation, "2", without_parent());
    assert!(
        view(&model)
            .fields
            .unwrap()
            .rows
            .iter()
            .all(|row| row.id != "parent")
    );
    switch(&mut model, generation, "1", with_default());
    assert_eq!(parent_text(&model), ALPHA);

    let (mut model, generation) = started(&[ALPHA], with_parent());
    choose_other(&mut model);
    switch(&mut model, generation, "2", with_default());
    assert_eq!(parent_text(&model), "CASE-9 Intake form");
    switch(&mut model, generation, "1", without_parent());
    switch(&mut model, generation, "2", with_default());
    assert_eq!(parent_text(&model), ALPHA);

    let (mut model, generation) = started(&[ALPHA], with_parent());
    clear_parent(&mut model);
    switch(&mut model, generation, "2", with_default());
    assert_eq!(parent_text(&model), copy::NO_EPIC);
    switch(&mut model, generation, "1", without_parent());
    switch(&mut model, generation, "2", with_parent());
    assert_eq!(parent_text(&model), ALPHA);
}

#[test]
fn without_a_preselect_a_switch_shows_the_new_screens_default() {
    let (mut model, generation) = started(&[], with_parent());
    assert_eq!(parent_text(&model), copy::NO_EPIC);

    switch(&mut model, generation, "2", with_default());

    assert_eq!(parent_text(&model), "CASE-3 Default epic");
}

#[test]
fn closing_and_opening_again_starts_again_with_the_epic_and_no_typed_value() {
    let (mut model, _) = started(&[ALPHA], with_parent());
    choose_other(&mut model);
    typed(&mut model, "Fix login", "text");

    let cmds = press(&mut model, Intent::CloseCreate);

    assert!(cmds.is_empty());
    let (model, _) = open_in(model, with_parent());
    assert_eq!(parent_text(&model), ALPHA);
    assert_eq!(view(&model).fields.unwrap().rows.len(), 1);
    assert_eq!(model.create.as_ref().unwrap().summary, "");
}

#[test]
fn removing_the_pill_or_clearing_the_filters_ends_the_preselect() {
    let mut model = filtered(&[ALPHA]);
    press(&mut model, Intent::RemovePill { pill: Pill::Epic });
    let (model, _) = open_in(model, with_parent());
    assert_eq!(parent_text(&model), copy::NO_EPIC);

    let mut model = filtered(&[ALPHA]);
    press(&mut model, Intent::ClearFilters);
    let (model, _) = open_in(model, with_parent());
    assert_eq!(parent_text(&model), copy::NO_EPIC);
}

#[test]
fn another_project_clears_the_epic_before_its_dialog_opens() {
    let mut model = filtered(&[ALPHA]);
    press(
        &mut model,
        Intent::SelectProject {
            key: "B".to_owned(),
        },
    );
    press(
        &mut model,
        Intent::SelectProject {
            key: "A".to_owned(),
        },
    );
    let (model, _) = open_in(model, with_parent());

    assert_eq!(parent_text(&model), copy::NO_EPIC);
}
