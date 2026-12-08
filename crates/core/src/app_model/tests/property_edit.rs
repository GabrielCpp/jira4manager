use jira_api::{
    IssueContent, IssueDetail, IssueRow, IssueSummary, JiraError, Myself, ParentRef, Person,
    Priority, SummaryFields,
};
use serde_json::{Map, Value, json};

use super::pills::tick;
use super::{
    Shown, answer, ask_the_list, detail, done_cmd, groups, later, main, opened, page, paged, pane,
    request, row, select_issue, send, server_error, toggle,
};
use crate::app_model::{AppModel, Cmd, IssuesPage, Msg, PageRequest, PickOwner};
use crate::copy;
use crate::snapshot::{
    ContentControl, EpicChip, Intent, LineKind, ListView, MessageView, PaneBody, PickerView,
    PropertiesView, PropertyControl, PropertyRow, Reading, RowView, Screen, TitleControl,
    ValueStyle,
};
use crate::state::content::SaveKey;
use crate::state::field_value::Pick;
use crate::state::pick_list::{PickAnswer, PickRead, PickWhat, people_picks};
use crate::state::properties::Lead;
use crate::state::value_filters::Pill;

const NOW: i64 = 1_000_000;
pub(super) const KEY: &str = "A-1";
pub(super) const OTHER: &str = "A-2";
const REVIEWER: &str = "customfield_1";
const POINTS: &str = "customfield_2";
const TICKET: &str = "customfield_3";
const RUNBOOK: &str = "customfield_4";
const SEVERITY: &str = "customfield_5";
const ESCALATION: &str = "customfield_6";
const REGIONS: &str = "customfield_7";
const APPROVERS: &str = "customfield_8";
const ROOT_CAUSE: &str = "customfield_9";
const NO_SET: &str = "customfield_10";
pub(super) const SPRINT: &str = "customfield_11";
const GO_LIVE: &str = "customfield_12";
const CRITERIA: &str = "customfield_13";
const CFT: &str = "com.atlassian.jira.plugin.system.customfieldtypes:";

fn system(name: &str, kind: &str, system: &str, operations: &[&str]) -> Value {
    json!({"name": name, "schema": {"type": kind, "system": system}, "operations": operations})
}

fn custom(name: &str, kind: &str, suffix: &str) -> Value {
    json!({"name": name, "operations": ["set"],
        "schema": {"type": kind, "custom": format!("{CFT}{suffix}")}})
}

fn with_choices(mut field: Value, choices: &Value) -> Value {
    field["allowedValues"] = choices.clone();
    field
}

fn editmeta() -> Value {
    let labels = json!({"name": "Labels", "operations": ["add", "set", "remove"],
        "schema": {"type": "array", "items": "string", "system": "labels"}});
    let options = |prefix: &str, base: u32| {
        json!([
            {"id": base.to_string(), "value": format!("{prefix}1")},
            {"id": (base + 1).to_string(), "value": format!("{prefix}2")},
        ])
    };
    let mut regions = custom("Regions", "array", "multiselect");
    regions["schema"]["items"] = json!("option");
    let mut approvers = custom("Approvers", "array", "multiuserpicker");
    approvers["schema"]["items"] = json!("user");
    approvers["required"] = json!(true);
    let mut sprint = custom("Sprint", "array", "textfield");
    sprint["schema"]["custom"] = json!("com.pyxis.greenhopper.jira:gh-sprint");
    let mut no_set = custom("Frozen points", "number", "float");
    no_set["operations"] = json!([]);
    json!({"fields": {
        "summary": system("Summary", "string", "summary", &["set"]),
        "description": system("Description", "string", "description", &["set"]),
        "priority": with_choices(system("Priority", "priority", "priority", &["set"]), &json!([
            {"id": "1", "name": "Highest"}, {"id": "2", "name": "High"},
            {"id": "4", "name": "Low"},
        ])),
        "assignee": system("Assignee", "user", "assignee", &["set"]),
        "parent": system("Parent", "issuelink", "parent", &["set"]),
        "labels": labels,
        "reporter": system("Reporter", "user", "reporter", &["set"]),
        "components": with_choices(
            system("Components", "array", "components", &["add", "set", "remove"]),
            &json!([]),
        ),
        "duedate": system("Due date", "date", "duedate", &["set"]),
        REVIEWER: custom("Reviewer", "user", "userpicker"),
        POINTS: custom("Story Points", "number", "float"),
        TICKET: custom("Ticket ref", "string", "textfield"),
        RUNBOOK: custom("Runbook", "string", "url"),
        SEVERITY: with_choices(custom("Severity", "option", "select"), &options("S", 10)),
        ESCALATION: with_choices(
            custom("Escalation", "option", "radiobuttons"),
            &options("E", 20),
        ),
        REGIONS: with_choices(regions, &options("R", 30)),
        APPROVERS: approvers,
        ROOT_CAUSE: custom("Root cause", "option-with-child", "cascadingselect"),
        NO_SET: no_set,
        SPRINT: sprint,
        GO_LIVE: custom("Go-live", "date", "datepicker"),
        CRITERIA: custom("Acceptance criteria", "string", "textarea"),
    }})
}

fn user(account: &str, name: &str) -> Value {
    json!({"accountId": account, "displayName": name})
}

fn ana() -> Value {
    user("acc-ana", "Ana")
}

fn epic(key: &str, summary: &str) -> Value {
    json!({"key": key, "fields": {"summary": summary}})
}

pub(super) fn values() -> Value {
    json!({
        "priority": {"id": "4", "name": "Low"},
        "assignee": ana(),
        "parent": epic("A-9", "Old epic"),
        "labels": ["triaged"],
        "reporter": ana(),
        "components": [],
        "duedate": "2026-11-25",
        REVIEWER: user("acc-ben", "Ben"),
        POINTS: 5,
        TICKET: "OPS-1",
        RUNBOOK: "https://a.test",
        SEVERITY: {"id": "10", "value": "S1"},
        ESCALATION: {"id": "20", "value": "E1"},
        REGIONS: [{"id": "30", "value": "R1"}],
        APPROVERS: [ana()],
        ROOT_CAUSE: null,
        NO_SET: 3,
        SPRINT: null,
        GO_LIVE: null,
        CRITERIA: null,
    })
}

pub(super) fn read_of(key: &str, values: &Value) -> IssueDetail {
    let mut read = detail(key, &format!("Summary of {key}"));
    read.fields.values = values.as_object().unwrap().clone();
    read.editmeta = serde_json::from_value(editmeta()).unwrap();
    read
}

fn listed_row(key: &str) -> IssueRow {
    let mut listed = row(key, "In Progress");
    listed.fields.priority = Some(Priority {
        id: "4".to_owned(),
        name: "Low".to_owned(),
    });
    listed.fields.assignee = Some(Myself {
        account_id: "acc-ana".to_owned(),
        display_name: "Ana".to_owned(),
    });
    listed.fields.parent = serde_json::from_value::<ParentRef>(epic("A-9", "Old epic")).ok();
    listed.fields.labels = vec!["triaged".to_owned()];
    listed
}

fn listing() -> IssuesPage {
    IssuesPage {
        rows: vec![listed_row(KEY), listed_row(OTHER)],
        next: None,
    }
}

pub(super) fn answer_read(
    model: &mut AppModel,
    generation: u64,
    result: Result<IssueDetail, JiraError>,
) {
    let epoch = model.epoch;
    let cmds = model.update(Msg::IssueRead {
        epoch,
        generation,
        result,
    });
    assert_eq!(cmds.len(), 0);
}

fn open_with(model: &mut AppModel, key: &str, values: &Value) {
    let asked = select_issue(model, key);
    answer_read(model, asked, Ok(read_of(key, values)));
}

pub(super) fn open(model: &mut AppModel, key: &str) {
    open_with(model, key, &values());
}

pub(super) fn listed_model() -> AppModel {
    let mut model = super::model();
    model.set_now(NOW);
    let mut first = opened(listing());
    first.epic_types = Some(vec!["10000".to_owned()]);
    let rows = first.page.rows.clone();
    let cmds = model.update(Msg::IssuesOpened {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation: 1,
        result: Ok(first),
    });
    super::echo_todo(&mut model, cmds, &rows);
    model
}

pub(super) fn ready_with(values: &Value) -> AppModel {
    let mut model = listed_model();
    open_with(&mut model, KEY, values);
    model
}

fn ready() -> AppModel {
    ready_with(&values())
}

pub(super) fn with_value(field: &str, value: Value) -> Value {
    let mut changed = values();
    changed[field] = value;
    changed
}

pub(super) fn open_field(model: &mut AppModel, field: &str) -> Vec<Cmd> {
    send(
        model,
        Intent::OpenProperty {
            key: KEY.to_owned(),
            field: field.to_owned(),
        },
    )
}

pub(super) fn choose(model: &mut AppModel, token: &str) -> Vec<Cmd> {
    send(
        model,
        Intent::ChoosePropertyRow {
            token: token.to_owned(),
        },
    )
}

fn pick(model: &mut AppModel, field: &str, token: &str) -> Vec<Cmd> {
    open_field(model, field);
    choose(model, token)
}

pub(super) fn search(model: &mut AppModel, text: &str) -> Vec<Cmd> {
    send(
        model,
        Intent::SetPropertySearch {
            text: text.to_owned(),
        },
    )
}

pub(super) fn close(model: &mut AppModel) -> Vec<Cmd> {
    send(model, Intent::ClosePropertyControl)
}

fn submit_on(model: &mut AppModel, key: &str, field: &str, text: &str) -> Vec<Cmd> {
    send(
        model,
        Intent::SubmitProperty {
            key: key.to_owned(),
            field: field.to_owned(),
            text: text.to_owned(),
        },
    )
}

fn submit(model: &mut AppModel, field: &str, text: &str) -> Vec<Cmd> {
    submit_on(model, KEY, field, text)
}

fn enter(model: &mut AppModel, field: &str, text: &str) -> Vec<Cmd> {
    open_field(model, field);
    submit(model, field, text)
}

fn type_text(model: &mut AppModel, field: &str) {
    send(
        model,
        Intent::SetPropertyText {
            key: KEY.to_owned(),
            field: field.to_owned(),
        },
    );
}

fn cancel(model: &mut AppModel, field: &str) -> Vec<Cmd> {
    send(
        model,
        Intent::CancelProperty {
            key: KEY.to_owned(),
            field: field.to_owned(),
        },
    )
}

pub(super) fn lead(model: &mut AppModel, lead: Lead) -> Vec<Cmd> {
    send(model, Intent::OpenLead { lead })
}

pub(super) fn sent_on(
    model: &mut AppModel,
    key: &str,
    field: &str,
    result: Result<(), JiraError>,
) -> Vec<Cmd> {
    model.update(Msg::PropertySent {
        epoch: model.epoch,
        key: key.to_owned(),
        field: field.to_owned(),
        result,
    })
}

fn sent(model: &mut AppModel, field: &str, result: Result<(), JiraError>) -> Vec<Cmd> {
    sent_on(model, KEY, field, result)
}

pub(super) fn content_of(key: &str, field: &str, value: Option<Value>) -> IssueContent {
    let mut fields = Map::new();
    if let Some(value) = value {
        fields.insert(field.to_owned(), value);
    }
    IssueContent {
        key: key.to_owned(),
        fields,
    }
}

pub(super) fn asked_save(model: &AppModel, key: &str, field: &str) -> u64 {
    model
        .property_saves
        .get(&SaveKey::new(key, field))
        .map_or(0, |save| save.id)
}

pub(super) fn read_back_on(
    model: &mut AppModel,
    key: &str,
    field: &str,
    result: Result<IssueContent, JiraError>,
) -> Vec<Cmd> {
    let save = asked_save(model, key, field);
    model.update(Msg::PropertyRead {
        epoch: model.epoch,
        key: key.to_owned(),
        field: field.to_owned(),
        save,
        result,
    })
}

fn read_back(model: &mut AppModel, field: &str, value: Value) -> Vec<Cmd> {
    read_back_on(model, KEY, field, Ok(content_of(KEY, field, Some(value))))
}

fn confirm(model: &mut AppModel, field: &str, value: Value) {
    sent(model, field, Ok(()));
    read_back(model, field, value);
}

fn unconfirmed(model: &mut AppModel, field: &str) {
    sent(model, field, Ok(()));
    read_back_on(model, KEY, field, Err(server_error()));
}

fn refused(model: &mut AppModel, field: &str) -> Vec<Cmd> {
    sent(model, field, Err(server_error()))
}

pub(super) fn unauthorized() -> JiraError {
    JiraError::status(401, Vec::new())
}

pub(super) fn shown(model: &AppModel) -> PropertiesView {
    match pane(model).body {
        PaneBody::Shown { properties, .. } => properties,
        other => panic!("expected the loaded pane, got {other:?}"),
    }
}

pub(super) fn find(model: &AppModel, field: &str) -> Option<PropertyRow> {
    shown(model).rows.into_iter().find(|row| row.id == field)
}

pub(super) fn prop(model: &AppModel, field: &str) -> PropertyRow {
    find(model, field).unwrap_or_else(|| panic!("{field} is not in sight"))
}

fn value(model: &AppModel, field: &str) -> Reading {
    prop(model, field).value
}

pub(super) fn control(model: &AppModel, field: &str) -> PropertyControl {
    prop(model, field).control
}

pub(super) fn text(value: &str) -> Reading {
    Reading::Text(value.to_owned())
}

fn chips<const N: usize>(values: [&str; N]) -> Reading {
    Reading::Chips(values.map(str::to_owned).into())
}

pub(super) fn list(model: &AppModel) -> Option<Box<ListView>> {
    shown(model).list
}

pub(super) fn open_list(model: &AppModel) -> Box<ListView> {
    list(model).unwrap_or_else(|| panic!("no list is open"))
}

pub(super) fn labels_of_list(model: &AppModel) -> Vec<String> {
    open_list(model)
        .rows
        .into_iter()
        .map(|row| row.label)
        .collect()
}

pub(super) fn ticked(model: &AppModel) -> Vec<String> {
    open_list(model)
        .rows
        .into_iter()
        .filter(|row| row.chosen)
        .map(|row| row.label)
        .collect()
}

pub(super) fn highlighted(model: &AppModel) -> Option<String> {
    open_list(model)
        .rows
        .into_iter()
        .find(|row| row.highlighted)
        .map(|row| row.label)
}

fn body(cmds: &[Cmd]) -> Value {
    match cmds {
        [Cmd::SaveProperty { edit, .. }] => edit.body(),
        other => panic!("expected one property save, got {} commands", other.len()),
    }
}

fn read_in(cmds: &[Cmd]) -> Option<PickRead> {
    match cmds {
        [] => None,
        [Cmd::LoadPicks { read, .. }] => Some(read.clone()),
        other => panic!("expected one picker read, got {} commands", other.len()),
    }
}

pub(super) fn picks_answered(
    model: &mut AppModel,
    generation: u64,
    serial: u64,
    result: Result<PickAnswer, JiraError>,
) -> Vec<Cmd> {
    model.update(Msg::PicksLoaded {
        epoch: model.epoch,
        owner: PickOwner::Pane(generation),
        serial,
        result,
    })
}

pub(super) fn pane_generation(model: &AppModel) -> u64 {
    model.pane.as_ref().unwrap().generation
}

pub(super) fn hold(model: &mut AppModel, read: &PickRead, result: PickAnswer) {
    let generation = pane_generation(model);
    picks_answered(model, generation, read.serial, Ok(result));
}

fn people(list: &[(&str, &str)]) -> PickAnswer {
    let found: Vec<Person> = list
        .iter()
        .map(|(account, name)| Person {
            account_id: (*account).to_owned(),
            display_name: (*name).to_owned(),
            email_address: None,
        })
        .collect();
    PickAnswer::Picks(people_picks(&found))
}

fn label_answer(list: &[&str]) -> PickAnswer {
    PickAnswer::Picks(list.iter().map(|label| Pick::label(label)).collect())
}

fn assign(model: &mut AppModel, account: &str, name: &str) -> Vec<Cmd> {
    let read = read_in(&open_field(model, "assignee")).unwrap();
    hold(model, &read, people(&[(account, name)]));
    choose(model, account)
}

pub(super) fn row_of(model: &AppModel, key: &str) -> RowView {
    groups(model)
        .into_iter()
        .flat_map(|group| group.rows)
        .find(|row| row.key == key)
        .unwrap_or_else(|| panic!("no row {key}"))
}

fn row_keys(model: &AppModel) -> Vec<String> {
    super::keys(model)
}

pub(super) fn message(model: &AppModel) -> Option<MessageView> {
    model.snapshot().message
}

pub(super) fn toast(model: &AppModel) -> Option<String> {
    message(model).map(|message| message.text)
}

fn toggle_empty(model: &mut AppModel) {
    send(model, Intent::ToggleEmptyFields);
}

fn line(model: &AppModel) -> Option<(String, bool)> {
    shown(model).line.map(|line| (line.text, line.revealed))
}

fn counted(count: &str) -> (String, bool) {
    (count.to_owned(), false)
}

fn hide_line() -> (String, bool) {
    (copy::HIDE_EMPTY_FIELDS.to_owned(), true)
}

fn ids(model: &AppModel) -> Vec<String> {
    shown(model).rows.into_iter().map(|row| row.id).collect()
}

pub(super) fn signed_out(model: &AppModel) {
    let snapshot = model.snapshot();
    assert!(matches!(snapshot.screen, Screen::SignIn(_)));
    assert_eq!(snapshot.message, None);
    assert!(!model.property_saving(KEY));
}

#[test]
fn each_field_of_the_edit_screen_gets_the_control_of_its_kind() {
    let mut model = ready();
    toggle_empty(&mut model);

    for field in [
        "priority",
        "assignee",
        "parent",
        "labels",
        "components",
        REVIEWER,
        SEVERITY,
        ESCALATION,
        REGIONS,
        APPROVERS,
        SPRINT,
    ] {
        assert_eq!(control(&model, field), PropertyControl::Pick, "{field}");
    }
    for field in ["duedate", POINTS, TICKET, RUNBOOK, GO_LIVE] {
        assert_eq!(control(&model, field), PropertyControl::Input, "{field}");
    }
    for field in ["status", "reporter", ROOT_CAUSE, NO_SET] {
        assert_eq!(control(&model, field), PropertyControl::None, "{field}");
    }
    assert_eq!(
        prop(&model, "assignee").style,
        ValueStyle::Person { empty: false }
    );
    assert_eq!(
        prop(&model, REVIEWER).style,
        ValueStyle::Person { empty: false }
    );
    assert_eq!(prop(&model, "parent").style, ValueStyle::Chip);
    assert_eq!(prop(&model, "priority").style, ValueStyle::Plain);
    assert_eq!(prop(&model, GO_LIVE).style, ValueStyle::Muted);
}

#[test]
fn a_read_only_or_unknown_field_opens_nothing_and_sends_nothing() {
    let mut model = ready();
    toggle_empty(&mut model);
    let before = shown(&model);

    for field in [
        "status",
        "reporter",
        ROOT_CAUSE,
        NO_SET,
        CRITERIA,
        "summary",
        "customfield_99",
    ] {
        assert!(open_field(&mut model, field).is_empty(), "{field}");
        assert!(choose(&mut model, "1").is_empty(), "{field}");
        assert!(submit(&mut model, field, "8").is_empty(), "{field}");
    }

    assert_eq!(shown(&model), before);
}

#[test]
fn labels_without_remove_have_no_control() {
    let mut model = listed_model();
    let generation = select_issue(&mut model, KEY);
    let mut read = read_of(KEY, &values());
    for field in &mut read.editmeta.fields {
        if field.id == "labels" {
            field.operations.retain(|own| own != "remove");
        }
    }
    answer_read(&mut model, generation, Ok(read));

    assert!(lead(&mut model, Lead::Labels).is_empty());
    assert_eq!(control(&model, "labels"), PropertyControl::None);
    assert_eq!(list(&model), None);
}

#[test]
fn an_edit_screen_list_opens_on_the_held_choice_with_no_read() {
    let mut model = ready();

    assert!(open_field(&mut model, "priority").is_empty());

    let priority = open_list(&model);
    assert_eq!(priority.field, "priority");
    assert!(!priority.multi && !priority.radio);
    assert_eq!(priority.footer, None);
    assert_eq!(labels_of_list(&model), ["Highest", "High", "Low"]);
    assert_eq!(ticked(&model), ["Low"]);
    assert_eq!(highlighted(&model).as_deref(), Some("Low"));

    open_field(&mut model, SEVERITY);
    assert_eq!(labels_of_list(&model), ["None", "S1", "S2"]);
    assert_eq!(highlighted(&model).as_deref(), Some("S1"));

    open_field(&mut model, ESCALATION);
    assert!(open_list(&model).radio);
    assert_eq!(labels_of_list(&model), ["E1", "E2"]);

    open_field(&mut model, REGIONS);
    assert!(open_list(&model).multi);
    assert_eq!(ticked(&model), ["R1"]);
}

#[test]
fn a_held_value_the_list_lacks_stays_ticked() {
    let mut model = ready_with(&with_value(
        REGIONS,
        json!([{"id": "99", "value": "Retired"}]),
    ));

    open_field(&mut model, REGIONS);
    assert_eq!(ticked(&model), ["Retired"]);
    let cmds = choose(&mut model, "31");

    assert_eq!(
        body(&cmds),
        json!({"fields": {REGIONS: [{"value": "R2"}, {"value": "Retired"}]}})
    );
}

#[test]
fn the_assignee_list_reads_the_people_assignable_to_the_issue() {
    let mut model = ready();

    let cmds = open_field(&mut model, "assignee");

    let generation = pane_generation(&model);
    assert!(matches!(
        cmds.as_slice(),
        [Cmd::LoadPicks { owner: PickOwner::Pane(owner), .. }] if *owner == generation
    ));
    assert_eq!(
        read_in(&cmds).unwrap().what,
        PickWhat::Assignable {
            project: "A".to_owned(),
            issue: Some(KEY.to_owned()),
            text: None,
        }
    );
    assert!(open_list(&model).loading);
    let typed = read_in(&search(&mut model, "an")).unwrap();
    assert_eq!(
        typed.what,
        PickWhat::Assignable {
            project: "A".to_owned(),
            issue: Some(KEY.to_owned()),
            text: Some("an".to_owned()),
        }
    );
}

#[test]
fn the_epic_and_labels_lists_read_once_on_open_and_another_user_waits_for_text() {
    let mut model = ready();

    let epics = read_in(&open_field(&mut model, "parent")).unwrap();
    assert_eq!(
        epics.what,
        PickWhat::Epics {
            project: "A".to_owned(),
            types: Some(vec!["10000".to_owned()]),
        }
    );
    assert!(search(&mut model, "au").is_empty());

    let labels = read_in(&open_field(&mut model, "labels")).unwrap();
    assert_eq!(labels.what, PickWhat::Labels);

    assert!(open_field(&mut model, REVIEWER).is_empty());
    assert_eq!(
        open_list(&model).nothing.as_deref(),
        Some("Type a name to search people")
    );
    let people = read_in(&search(&mut model, "ana")).unwrap();
    assert_eq!(
        people.what,
        PickWhat::People {
            text: "ana".to_owned()
        }
    );
}

#[test]
fn each_empty_list_says_what_it_lacks_and_then_no_matches() {
    let mut model = ready();
    let cases = [
        ("assignee", "No people to assign"),
        ("parent", "No epics"),
        ("labels", "No labels"),
    ];
    for (field, empty) in cases {
        let mut values = values();
        values["labels"] = json!([]);
        open_with(&mut model, KEY, &values);
        let read = read_in(&open_field(&mut model, field)).unwrap();
        hold(&mut model, &read, PickAnswer::Picks(Vec::new()));
        assert_eq!(open_list(&model).nothing.as_deref(), Some(empty));

        if let Some(read) = read_in(&search(&mut model, "zz")) {
            hold(&mut model, &read, PickAnswer::Picks(Vec::new()));
        }

        assert_eq!(open_list(&model).nothing.as_deref(), Some("No matches"));
    }

    open_field(&mut model, "components");
    assert_eq!(open_list(&model).nothing.as_deref(), Some("No options"));
    search(&mut model, "zz");
    assert_eq!(open_list(&model).nothing.as_deref(), Some("No matches"));
    assert!(send(&mut model, Intent::ChoosePropertyHighlight).is_empty());
}

#[test]
fn a_choice_list_with_no_choices_says_no_options_for_every_kind() {
    for field in ["priority", ESCALATION] {
        let mut model = listed_model();
        let generation = select_issue(&mut model, KEY);
        let mut read = read_of(KEY, &with_value(field, Value::Null));
        for own in &mut read.editmeta.fields {
            own.allowed_values.clear();
        }
        answer_read(&mut model, generation, Ok(read));
        toggle_empty(&mut model);

        open_field(&mut model, field);

        assert_eq!(
            open_list(&model).nothing.as_deref(),
            Some("No options"),
            "{field}"
        );
    }
}

#[test]
fn a_typed_space_in_the_labels_search_shows_the_note_alone() {
    let mut model = ready();
    let read = read_in(&open_field(&mut model, "labels")).unwrap();
    hold(&mut model, &read, label_answer(&["bug"]));

    assert!(search(&mut model, "two words").is_empty());

    let view = open_list(&model);
    assert_eq!(view.spaces.as_deref(), Some("A label can't contain spaces"));
    assert_eq!(view.rows, []);
    assert!(!view.loading);
    assert!(send(&mut model, Intent::ChoosePropertyHighlight).is_empty());
}

#[test]
fn a_create_row_with_no_match_is_picked_only_after_a_move() {
    let mut model = ready();
    let read = read_in(&open_field(&mut model, "labels")).unwrap();
    hold(&mut model, &read, label_answer(&[]));
    assert!(read_in(&search(&mut model, "zzz")).is_none());

    assert_eq!(open_list(&model).nothing.as_deref(), Some("No matches"));
    assert_eq!(labels_of_list(&model), ["Create zzz"]);
    assert!(send(&mut model, Intent::ChoosePropertyHighlight).is_empty());
    send(&mut model, Intent::MovePropertyHighlight { down: true });
    let cmds = send(&mut model, Intent::ChoosePropertyHighlight);

    assert_eq!(body(&cmds), json!({"update": {"labels": [{"add": "zzz"}]}}));
    assert_eq!(value(&model, "labels"), chips(["triaged", "zzz"]));
}

#[test]
fn a_failed_picker_read_offers_to_try_again_and_keeps_the_value() {
    for error in [server_error(), JiraError::Unreachable] {
        let mut model = ready();
        let read = read_in(&open_field(&mut model, "assignee")).unwrap();
        let generation = pane_generation(&model);

        picks_answered(&mut model, generation, read.serial, Err(error.clone()));

        let view = open_list(&model);
        assert_eq!(view.error, Some(copy::answer_text(&error)));
        assert!(!view.loading);
        assert_eq!(value(&model, "assignee"), text("Ana"));
        assert_eq!(message(&model), None);
        let again = read_in(&send(&mut model, Intent::RetryPropertyList)).unwrap();
        assert_eq!(again.what, read.what);
        assert_ne!(again.serial, read.serial);
        assert!(open_list(&model).loading);
        assert_eq!(open_list(&model).error, None);
    }
}

#[test]
fn an_answer_for_changed_text_a_closed_list_or_another_issue_is_dropped() {
    let mut model = ready();
    let older = read_in(&open_field(&mut model, "assignee")).unwrap();
    let newer = read_in(&search(&mut model, "an")).unwrap();
    hold(&mut model, &older, people(&[("acc-old", "Old")]));
    assert!(open_list(&model).loading);

    close(&mut model);
    hold(&mut model, &newer, people(&[("acc-new", "New")]));
    assert_eq!(list(&model), None);
    let reopened = read_in(&open_field(&mut model, "assignee")).unwrap();
    hold(&mut model, &newer, people(&[("acc-new", "New")]));
    assert!(open_list(&model).loading);

    let generation = pane_generation(&model);
    open(&mut model, OTHER);
    picks_answered(
        &mut model,
        generation,
        reopened.serial,
        Ok(people(&[("acc-late", "Late")])),
    );
    assert_eq!(list(&model), None);
}

#[test]
fn a_401_on_a_picker_read_ends_the_session() {
    let mut model = ready();
    let read = read_in(&open_field(&mut model, "assignee")).unwrap();
    let generation = pane_generation(&model);

    picks_answered(&mut model, generation, read.serial, Err(unauthorized()));

    signed_out(&model);
}

#[test]
fn a_click_on_the_open_control_changes_nothing() {
    let mut model = ready();
    let read = read_in(&open_field(&mut model, "assignee")).unwrap();
    hold(&mut model, &read, people(&[("acc-cy", "Cy")]));
    let before = shown(&model);
    assert!(open_field(&mut model, "assignee").is_empty());
    assert_eq!(shown(&model), before);

    enter(&mut model, POINTS, "abc");
    let before = shown(&model);
    assert!(open_field(&mut model, POINTS).is_empty());
    assert_eq!(shown(&model), before);
}

#[test]
fn opening_another_control_closes_the_open_one_and_sends_nothing() {
    let mut model = ready();
    open_field(&mut model, "priority");

    assert!(open_field(&mut model, POINTS).is_empty());
    assert_eq!(list(&model), None);
    assert!(matches!(
        control(&model, POINTS),
        PropertyControl::Open { .. }
    ));

    assert!(open_field(&mut model, TICKET).is_empty());
    assert_eq!(control(&model, POINTS), PropertyControl::Input);

    open_field(&mut model, "priority");
    assert_eq!(control(&model, TICKET), PropertyControl::Input);
    assert_eq!(open_list(&model).field, "priority");
}

#[test]
fn a_property_control_and_the_title_or_content_editor_close_each_other() {
    let title = |model: &mut AppModel| {
        send(
            model,
            Intent::StartTitleEdit {
                key: KEY.to_owned(),
            },
        );
    };
    let content = |model: &mut AppModel| {
        send(
            model,
            Intent::StartContentEdit {
                key: KEY.to_owned(),
                field: "description".to_owned(),
            },
        );
    };
    let editor_open = |model: &AppModel| match pane(model).body {
        PaneBody::Shown { description, .. } => {
            matches!(description.control, ContentControl::Open(_))
        }
        other => panic!("expected the loaded pane, got {other:?}"),
    };
    let mut model = ready();

    title(&mut model);
    open_field(&mut model, "priority");
    assert_eq!(pane(&model).title_control, TitleControl::Editable);
    title(&mut model);
    assert_eq!(list(&model), None);

    content(&mut model);
    open_field(&mut model, POINTS);
    assert!(!editor_open(&model));
    content(&mut model);
    assert!(editor_open(&model));
    assert_eq!(control(&model, POINTS), PropertyControl::Input);
}

#[test]
fn closing_a_list_keeps_the_value_and_the_pane_and_sends_nothing() {
    let mut model = ready();
    open_field(&mut model, "priority");
    send(&mut model, Intent::MovePropertyHighlight { down: false });

    assert!(close(&mut model).is_empty());

    assert_eq!(list(&model), None);
    assert_eq!(value(&model, "priority"), text("Low"));
    assert_eq!(control(&model, "priority"), PropertyControl::Pick);
    assert_eq!(message(&model), None);
}

#[test]
fn another_issue_or_a_closed_pane_drops_the_open_control_and_sends_nothing() {
    for field in ["priority", POINTS] {
        let mut model = ready();
        open_field(&mut model, field);
        open(&mut model, OTHER);
        assert_eq!(list(&model), None);
        assert!(!matches!(
            control(&model, field),
            PropertyControl::Open { .. }
        ));
        assert!(submit(&mut model, field, "8").is_empty());
        assert_eq!(value(&model, POINTS), text("5"));

        open(&mut model, KEY);
        open_field(&mut model, field);
        send(&mut model, Intent::ClosePane);
        assert!(main(&model).pane.is_none());
        assert!(choose(&mut model, "1").is_empty());
        open(&mut model, KEY);
        assert_eq!(list(&model), None);
        assert!(!matches!(
            control(&model, field),
            PropertyControl::Open { .. }
        ));
    }
}

#[test]
fn a_one_choice_pick_closes_the_list_and_shows_the_pending_value_with_the_mark() {
    let mut model = ready();

    let cmds = pick(&mut model, "priority", "2");

    assert_eq!(body(&cmds), json!({"fields": {"priority": {"id": "2"}}}));
    assert_eq!(list(&model), None);
    assert_eq!(value(&model, "priority"), text("High"));
    assert_eq!(control(&model, "priority"), PropertyControl::Saving);
    assert!(pane(&model).saving);
    assert!(row_of(&model, KEY).saving);
    assert_eq!(row_of(&model, KEY).priority.as_deref(), Some("High"));
    assert_eq!(row_of(&model, KEY).age, "");
    assert_eq!(control(&model, "assignee"), PropertyControl::Pick);
}

#[test]
fn a_pick_of_the_held_value_sends_one_edit() {
    let mut model = ready();

    let cmds = pick(&mut model, "priority", "4");

    assert_eq!(body(&cmds), json!({"fields": {"priority": {"id": "4"}}}));
    assert_eq!(control(&model, "priority"), PropertyControl::Saving);
}

#[test]
fn enter_picks_the_highlighted_row() {
    let mut model = ready();
    open_field(&mut model, "priority");
    send(&mut model, Intent::MovePropertyHighlight { down: false });

    let cmds = send(&mut model, Intent::ChoosePropertyHighlight);

    assert_eq!(body(&cmds), json!({"fields": {"priority": {"id": "2"}}}));
}

#[test]
fn a_tick_keeps_the_list_open_and_sends_the_new_set() {
    let mut model = ready();

    let cmds = pick(&mut model, REGIONS, "31");

    assert_eq!(
        body(&cmds),
        json!({"fields": {REGIONS: [{"value": "R1"}, {"value": "R2"}]}})
    );
    assert_eq!(ticked(&model), ["R1", "R2"]);
    assert_eq!(highlighted(&model).as_deref(), Some("R2"));
    assert_eq!(value(&model, REGIONS), chips(["R1", "R2"]));
    assert_eq!(control(&model, REGIONS), PropertyControl::Saving);
}

#[test]
fn a_saving_list_ignores_ticks_and_still_searches() {
    let mut model = ready();
    pick(&mut model, REGIONS, "31");

    assert!(choose(&mut model, "30").is_empty());
    assert!(send(&mut model, Intent::ChoosePropertyHighlight).is_empty());
    assert_eq!(ticked(&model), ["R1", "R2"]);
    assert!(search(&mut model, "r2").is_empty());
    assert_eq!(labels_of_list(&model), ["R2"]);
    assert!(close(&mut model).is_empty());

    assert_eq!(list(&model), None);
    assert_eq!(control(&model, REGIONS), PropertyControl::Saving);
    assert!(open_field(&mut model, REGIONS).is_empty());
    assert_eq!(list(&model), None);
    send(&mut model, Intent::ClosePane);
    assert!(matches!(
        sent(&mut model, REGIONS, Ok(())).as_slice(),
        [Cmd::ReadProperty { .. }]
    ));
}

#[test]
fn a_saving_labels_list_ignores_the_create_row() {
    let mut model = ready();
    let read = read_in(&open_field(&mut model, "labels")).unwrap();
    hold(&mut model, &read, label_answer(&["bug"]));
    choose(&mut model, "bug");
    assert!(read_in(&search(&mut model, "zzz")).is_none());
    let create = open_list(&model).rows[0].token.clone();

    assert!(choose(&mut model, &create).is_empty());

    assert_eq!(value(&model, "labels"), chips(["triaged", "bug"]));
}

type Ending = fn(&mut AppModel, &Value);

#[test]
fn a_save_that_ends_under_an_open_list_shows_how_it_ended() {
    let jiras = json!([{"id": "31", "value": "R2"}]);
    let cases: [(Ending, &[&str]); 3] = [
        (
            |model, jiras| confirm(model, REGIONS, jiras.clone()),
            &["R2"],
        ),
        (|model, _| unconfirmed(model, REGIONS), &["R1", "R2"]),
        (
            |model, _| {
                refused(model, REGIONS);
            },
            &["R1"],
        ),
    ];
    for (end, expected) in cases {
        let mut model = ready();
        pick(&mut model, REGIONS, "31");

        end(&mut model, &jiras);

        assert_eq!(ticked(&model), expected);
        assert_eq!(control(&model, REGIONS), PropertyControl::Pick);
        let cmds = choose(&mut model, "30");
        assert_eq!(cmds.len(), 1);
    }
}

#[test]
fn a_tick_after_a_failed_read_back_is_a_new_edit_and_clears_the_note() {
    let mut model = ready();
    pick(&mut model, REGIONS, "31");
    unconfirmed(&mut model, REGIONS);
    assert_eq!(prop(&model, REGIONS).note.as_deref(), Some(copy::REREAD));

    let cmds = choose(&mut model, "30");

    assert_eq!(body(&cmds), json!({"fields": {REGIONS: [{"value": "R2"}]}}));
    assert_eq!(prop(&model, REGIONS).note, None);
}

#[test]
fn a_save_that_ends_with_its_list_closed_opens_nothing() {
    for confirmed in [true, false] {
        let mut model = ready();
        pick(&mut model, REGIONS, "31");
        close(&mut model);

        if confirmed {
            confirm(&mut model, REGIONS, json!([{"value": "R2"}]));
        } else {
            refused(&mut model, REGIONS);
        }

        assert_eq!(list(&model), None);
        assert_eq!(control(&model, REGIONS), PropertyControl::Pick);
    }
}

#[test]
fn unticking_the_last_value_sends_the_empty_set_or_one_remove() {
    let mut model = ready();

    let regions = pick(&mut model, REGIONS, "30");
    let read = read_in(&open_field(&mut model, "labels")).unwrap();
    hold(&mut model, &read, label_answer(&["triaged"]));
    let labels = choose(&mut model, "triaged");

    assert_eq!(body(&regions), json!({"fields": {REGIONS: []}}));
    assert_eq!(
        body(&labels),
        json!({"update": {"labels": [{"remove": "triaged"}]}})
    );
}

#[test]
fn a_required_multi_value_field_keeps_its_last_value() {
    let mut model = ready();
    let read = open_field(&mut model, APPROVERS);
    assert!(read.is_empty());
    let read = read_in(&search(&mut model, "an")).unwrap();
    hold(&mut model, &read, people(&[("acc-ana", "Ana")]));

    let cmds = choose(&mut model, "acc-ana");

    assert!(cmds.is_empty());
    assert_eq!(ticked(&model), ["Ana"]);
    assert!(!pane(&model).saving);
}

#[test]
fn unassigned_none_and_no_epic_show_their_empty_values_at_once_and_after_the_confirm() {
    let mut model = ready();

    let assignee = pick(&mut model, "assignee", "none");
    let reviewer = pick(&mut model, REVIEWER, "none");
    let severity = pick(&mut model, SEVERITY, "none");
    let parent = pick(&mut model, "parent", "none");

    assert_eq!(body(&assignee), json!({"fields": {"assignee": null}}));
    assert_eq!(body(&reviewer), json!({"fields": {REVIEWER: null}}));
    assert_eq!(body(&severity), json!({"fields": {SEVERITY: null}}));
    assert_eq!(body(&parent), json!({"fields": {"parent": null}}));
    for confirmed in [false, true] {
        if confirmed {
            for field in ["assignee", REVIEWER, SEVERITY] {
                confirm(&mut model, field, Value::Null);
            }
            sent(&mut model, "parent", Ok(()));
            read_back_on(
                &mut model,
                KEY,
                "parent",
                Ok(content_of(KEY, "parent", None)),
            );
            toggle_empty(&mut model);
        }
        assert_eq!(value(&model, "assignee"), text("Unassigned"));
        assert_eq!(
            prop(&model, "assignee").style,
            ValueStyle::Person { empty: true }
        );
        assert_eq!(value(&model, "parent"), text("None"));
        assert_eq!(prop(&model, "parent").style, ValueStyle::Muted);
        assert_eq!(value(&model, REVIEWER), text("None"));
        assert_eq!(
            prop(&model, REVIEWER).style,
            ValueStyle::Person { empty: true }
        );
        assert_eq!(value(&model, SEVERITY), text("None"));
        assert_eq!(prop(&model, SEVERITY).style, ValueStyle::Muted);
        assert_eq!(row_of(&model, KEY).assignee, None);
        assert_eq!(row_of(&model, KEY).epic, None);
    }
}

#[test]
fn a_refused_clear_brings_the_value_and_the_epic_chip_back() {
    let mut model = ready();
    let row_before = row_of(&model, KEY);
    pick(&mut model, "assignee", "none");
    pick(&mut model, "parent", "none");

    refused(&mut model, "assignee");
    refused(&mut model, "parent");

    assert_eq!(value(&model, "assignee"), text("Ana"));
    assert_eq!(prop(&model, "parent").style, ValueStyle::Chip);
    assert_eq!(row_of(&model, KEY), row_before);
}

#[test]
fn an_input_opens_on_the_stored_value_and_sends_nothing() {
    let mut model = ready();
    toggle_empty(&mut model);
    for (field, held, kind) in [
        (POINTS, "5", LineKind::Number),
        ("duedate", "2026-11-25", LineKind::Date),
        (TICKET, "OPS-1", LineKind::Text),
        (RUNBOOK, "https://a.test", LineKind::Url),
        (GO_LIVE, "", LineKind::Date),
    ] {
        assert!(open_field(&mut model, field).is_empty());

        match control(&model, field) {
            PropertyControl::Open {
                text,
                kind: shown,
                message,
                ..
            } => {
                assert_eq!((text.as_str(), shown, message), (held, kind, None));
            }
            other => panic!("expected the open input, got {other:?}"),
        }
    }
}

#[test]
fn each_open_of_an_input_gets_a_new_revision() {
    let mut model = ready();
    open_field(&mut model, POINTS);
    let first = control(&model, POINTS);
    assert!(cancel(&mut model, POINTS).is_empty());
    assert_eq!(control(&model, POINTS), PropertyControl::Input);

    open_field(&mut model, POINTS);

    assert_ne!(control(&model, POINTS), first);
}

#[test]
fn an_unchanged_enter_closes_the_input_and_sends_nothing() {
    for (field, text) in [
        (POINTS, " 5.0 "),
        ("duedate", " 2026-11-25 "),
        (TICKET, "OPS-1"),
        (RUNBOOK, " https://a.test "),
        (GO_LIVE, "  "),
    ] {
        let mut model = ready();
        toggle_empty(&mut model);

        let cmds = enter(&mut model, field, text);

        assert!(cmds.is_empty(), "{field}");
        assert_eq!(control(&model, field), PropertyControl::Input);
        assert!(!pane(&model).saving);
        assert_eq!(message(&model), None);
    }
}

#[test]
fn a_changed_enter_sends_the_value_and_locks_the_property() {
    for (field, text, sent_value, shown_value) in [
        (POINTS, "8", json!(8), "8"),
        (TICKET, " ops 2", json!(" ops 2"), " ops 2"),
        (
            RUNBOOK,
            " http://b.test ",
            json!("http://b.test"),
            "http://b.test",
        ),
        (POINTS, "", Value::Null, "None"),
    ] {
        let mut model = ready();

        let cmds = enter(&mut model, field, text);

        assert_eq!(body(&cmds), json!({"fields": {field: sent_value}}));
        assert_eq!(control(&model, field), PropertyControl::Saving);
        assert_eq!(value(&model, field), self::text(shown_value));
        assert!(submit(&mut model, field, "9").is_empty());
        assert!(open_field(&mut model, field).is_empty());
        assert_eq!(control(&model, field), PropertyControl::Saving);
    }
}

#[test]
fn an_invalid_entry_stays_open_with_its_message_until_the_text_changes() {
    let message_of = |model: &AppModel, field: &str| match control(model, field) {
        PropertyControl::Open { message, .. } => message,
        other => panic!("expected the open input, got {other:?}"),
    };
    for (field, text, message) in [
        (POINTS, "1e5", "Enter a number"),
        ("duedate", "2023-02-29", "Enter a date as YYYY-MM-DD"),
        (RUNBOOK, "www.example.com", "Enter a full web address"),
    ] {
        let mut model = ready();

        assert!(enter(&mut model, field, text).is_empty());
        assert!(submit(&mut model, field, text).is_empty());
        assert_eq!(message_of(&model, field).as_deref(), Some(message));
        type_text(&mut model, field);
        assert_eq!(message_of(&model, field), None);
        submit(&mut model, field, text);
        assert!(cancel(&mut model, field).is_empty());

        assert_eq!(control(&model, field), PropertyControl::Input);
        assert_eq!(self::message(&model), None);
        assert!(!pane(&model).saving);
    }
}

#[test]
fn emptying_a_required_input_is_refused_in_place() {
    let mut model = listed_model();
    let generation = select_issue(&mut model, KEY);
    let mut read = read_of(KEY, &values());
    for field in &mut read.editmeta.fields {
        field.required |= field.id == POINTS;
    }
    answer_read(&mut model, generation, Ok(read));

    let cmds = enter(&mut model, POINTS, "  ");

    assert!(cmds.is_empty());
    assert!(matches!(
        control(&model, POINTS),
        PropertyControl::Open { message: Some(message), .. }
            if message == "Story Points is required"
    ));
}

#[test]
fn a_save_that_ends_after_an_input_leaves_it_closed() {
    for confirmed in [true, false] {
        let mut model = ready();
        enter(&mut model, POINTS, "8");

        if confirmed {
            confirm(&mut model, POINTS, json!(8));
        } else {
            refused(&mut model, POINTS);
        }

        assert_eq!(control(&model, POINTS), PropertyControl::Input);
        assert_eq!(
            value(&model, POINTS),
            text(if confirmed { "8" } else { "5" })
        );
    }
}

#[test]
fn a_204_reads_the_property_back_with_the_value_and_the_mark_kept() {
    let mut model = ready();
    pick(&mut model, "priority", "2");

    let cmds = sent(&mut model, "priority", Ok(()));

    assert!(matches!(
        cmds.as_slice(),
        [Cmd::ReadProperty { key, field, .. }] if key == KEY && field == "priority"
    ));
    assert_eq!(value(&model, "priority"), text("High"));
    assert_eq!(control(&model, "priority"), PropertyControl::Saving);
    assert!(row_of(&model, KEY).saving);
    assert!(pane(&model).saving);
}

#[test]
fn the_read_back_shows_jiras_value_at_the_confirmation_time_with_no_toast_or_note() {
    let mut model = ready();
    pick(&mut model, "priority", "2");
    sent(&mut model, "priority", Ok(()));
    model.set_now(NOW + 61);

    let cmds = read_back(
        &mut model,
        "priority",
        json!({"id": "1", "name": "Highest"}),
    );

    assert!(cmds.is_empty());
    assert_eq!(value(&model, "priority"), text("Highest"));
    assert_eq!(control(&model, "priority"), PropertyControl::Pick);
    assert_eq!(prop(&model, "priority").note, None);
    assert_eq!(row_of(&model, KEY).priority.as_deref(), Some("Highest"));
    assert_eq!(row_of(&model, KEY).age, "1m");
    assert!(!row_of(&model, KEY).saving);
    assert!(!pane(&model).saving);
    assert_eq!(message(&model), None);
}

#[test]
fn an_empty_read_back_confirms_the_empty_value() {
    for answer in [Some(Value::Null), Some(json!([])), None] {
        let mut model = ready();
        pick(&mut model, REGIONS, "31");
        sent(&mut model, REGIONS, Ok(()));
        close(&mut model);
        toggle_empty(&mut model);

        read_back_on(
            &mut model,
            KEY,
            REGIONS,
            Ok(content_of(KEY, REGIONS, answer.clone())),
        );

        assert_eq!(value(&model, REGIONS), text("None"), "{answer:?}");
        assert_eq!(prop(&model, REGIONS).note, None);
    }
}

#[test]
fn a_read_back_that_fails_or_cannot_be_read_keeps_the_sent_value_with_the_note() {
    let answers = [
        Err(server_error()),
        Err(JiraError::Unreachable),
        Err(JiraError::rate_limited(Some(1))),
        Err(JiraError::Decode("not json".to_owned())),
        Ok(content_of(KEY, POINTS, Some(json!("eight")))),
    ];
    for answer in answers {
        let mut model = ready();
        enter(&mut model, POINTS, "8");
        sent(&mut model, POINTS, Ok(()));

        read_back_on(&mut model, KEY, POINTS, answer.clone());

        assert_eq!(value(&model, POINTS), text("8"), "{answer:?}");
        assert_eq!(control(&model, POINTS), PropertyControl::Input);
        assert_eq!(prop(&model, POINTS).note.as_deref(), Some(copy::REREAD));
        assert_eq!(row_of(&model, KEY).age, "now");
        assert!(!row_of(&model, KEY).saving);
        assert_eq!(message(&model), None);
    }
}

#[test]
fn a_refusal_restores_the_value_and_the_row_toasts_and_reads_nothing() {
    let mut model = ready();
    let row_before = row_of(&model, KEY);
    pick(&mut model, "priority", "2");

    let cmds = refused(&mut model, "priority");

    assert!(matches!(
        cmds.as_slice(),
        [Cmd::StartTimer { duration, .. }] if *duration == copy::SAVE_FAILURE_TIME
    ));
    assert_eq!(value(&model, "priority"), text("Low"));
    assert_eq!(control(&model, "priority"), PropertyControl::Pick);
    assert_eq!(prop(&model, "priority").note, None);
    assert_eq!(row_of(&model, KEY), row_before);
    assert!(!pane(&model).saving);
    assert_eq!(pick(&mut model, "priority", "2").len(), 1);
}

#[test]
fn a_401_on_the_edit_or_the_read_back_ends_the_session_without_a_toast() {
    let mut on_edit = ready();
    pick(&mut on_edit, "priority", "2");
    let mut on_read = ready();
    pick(&mut on_read, "priority", "2");
    sent(&mut on_read, "priority", Ok(()));

    sent(&mut on_edit, "priority", Err(unauthorized()));
    read_back_on(&mut on_read, KEY, "priority", Err(unauthorized()));

    signed_out(&on_edit);
    signed_out(&on_read);
}

#[test]
fn an_answer_with_no_save_changes_nothing() {
    let mut model = ready();
    let before = model.snapshot();

    assert!(sent(&mut model, "priority", Ok(())).is_empty());
    assert!(refused(&mut model, "priority").is_empty());
    assert!(read_back(&mut model, "priority", Value::Null).is_empty());

    assert_eq!(model.snapshot(), before);
}

#[test]
fn signing_out_drops_the_pending_values_and_ignores_late_answers() {
    let mut model = ready();
    pick(&mut model, "priority", "2");
    let epoch = model.epoch;
    send(&mut model, Intent::SignOut);
    signed_out(&model);

    let cmds = model.update(Msg::PropertySent {
        epoch,
        key: KEY.to_owned(),
        field: "priority".to_owned(),
        result: Err(server_error()),
    });

    assert!(cmds.is_empty());
    assert_eq!(message(&model), None);
}

fn title_save(model: &mut AppModel) {
    send(
        model,
        Intent::StartTitleEdit {
            key: KEY.to_owned(),
        },
    );
    send(
        model,
        Intent::SubmitTitle {
            key: KEY.to_owned(),
            text: "Renamed".to_owned(),
        },
    );
}

fn end_title_save(model: &mut AppModel) {
    model.update(Msg::TitleSent {
        epoch: model.epoch,
        key: KEY.to_owned(),
        result: Ok(()),
    });
    model.update(Msg::TitleRead {
        epoch: model.epoch,
        key: KEY.to_owned(),
        result: Ok(IssueSummary {
            key: KEY.to_owned(),
            fields: SummaryFields {
                summary: Some("Renamed".to_owned()),
                updated: String::new(),
            },
        }),
    });
}

fn content_save(model: &mut AppModel) {
    send(
        model,
        Intent::StartContentEdit {
            key: KEY.to_owned(),
            field: "description".to_owned(),
        },
    );
    send(
        model,
        Intent::SubmitContent {
            key: KEY.to_owned(),
            field: "description".to_owned(),
            text: "New words".to_owned(),
        },
    );
}

#[test]
fn the_row_mark_lasts_until_the_last_edit_of_the_issue_ends() {
    let mut model = ready();
    pick(&mut model, "priority", "2");
    title_save(&mut model);
    content_save(&mut model);
    pick(&mut model, SEVERITY, "11");

    refused(&mut model, "priority");
    assert!(row_of(&model, KEY).saving);
    end_title_save(&mut model);
    assert!(row_of(&model, KEY).saving);
    confirm(&mut model, SEVERITY, json!({"value": "S2"}));

    assert!(!row_of(&model, KEY).saving);
    assert!(!pane(&model).saving);
    assert!(!row_of(&model, OTHER).saving);
}

#[test]
fn the_pane_mark_stays_off_for_a_title_or_a_content_save() {
    let mut model = ready();

    title_save(&mut model);
    content_save(&mut model);

    assert!(!pane(&model).saving);
}

#[test]
fn a_property_save_leaves_the_status_picker_enabled() {
    let mut model = ready();
    let generation = pane_generation(&model);
    model.update(Msg::TransitionsLoaded {
        epoch: model.epoch,
        generation,
        result: Ok(Vec::new()),
    });

    pick(&mut model, "priority", "2");

    match pane(&model).body {
        PaneBody::Shown { picker, .. } => assert!(
            !matches!(picker, PickerView::Ready { disabled: true, .. }),
            "{picker:?}"
        ),
        other => panic!("expected the loaded pane, got {other:?}"),
    }
    assert!(pane(&model).saving);
}

#[test]
fn two_properties_save_apart_and_a_refusal_restores_only_its_own() {
    let mut model = ready();
    let first = pick(&mut model, "priority", "2");
    let second = assign(&mut model, "acc-cy", "Cy");
    assert_eq!(body(&first), json!({"fields": {"priority": {"id": "2"}}}));
    assert_eq!(
        body(&second),
        json!({"fields": {"assignee": {"accountId": "acc-cy"}}})
    );
    assert_eq!(row_of(&model, KEY).assignee.as_deref(), Some("Cy"));

    confirm(&mut model, "priority", json!({"id": "2", "name": "High"}));
    assert!(row_of(&model, KEY).saving);
    refused(&mut model, "assignee");

    assert_eq!(value(&model, "priority"), text("High"));
    assert_eq!(value(&model, "assignee"), text("Ana"));
    assert_eq!(row_of(&model, KEY).priority.as_deref(), Some("High"));
    assert_eq!(row_of(&model, KEY).assignee.as_deref(), Some("Ana"));
    assert!(!row_of(&model, KEY).saving);
}

#[test]
fn a_result_never_touches_another_issue_and_the_toast_names_the_edited_one() {
    for confirmed in [true, false] {
        let mut model = ready();
        pick(&mut model, "priority", "2");
        open(&mut model, OTHER);
        assert_eq!(control(&model, "priority"), PropertyControl::Pick);
        let other = shown(&model);

        if confirmed {
            confirm(
                &mut model,
                "priority",
                json!({"id": "1", "name": "Highest"}),
            );
            assert_eq!(row_of(&model, KEY).priority.as_deref(), Some("Highest"));
        } else {
            assert!(row_of(&model, KEY).saving);
            refused(&mut model, "priority");
            assert_eq!(row_of(&model, KEY).priority.as_deref(), Some("Low"));
            assert!(toast(&model).unwrap().starts_with("A-1 Priority"));
        }

        assert_eq!(shown(&model), other);
        assert_eq!(row_of(&model, OTHER).priority.as_deref(), Some("Low"));
        assert!(!row_of(&model, KEY).saving);
    }
}

#[test]
fn the_same_property_of_another_issue_saves_on_its_own() {
    let mut model = ready();
    pick(&mut model, "priority", "2");
    open(&mut model, OTHER);
    send(
        &mut model,
        Intent::OpenProperty {
            key: OTHER.to_owned(),
            field: "priority".to_owned(),
        },
    );

    let cmds = choose(&mut model, "1");

    assert!(matches!(
        cmds.as_slice(),
        [Cmd::SaveProperty { key, .. }] if key == OTHER
    ));
    sent(&mut model, "priority", Err(server_error()));
    assert_eq!(control(&model, "priority"), PropertyControl::Saving);
    assert_eq!(value(&model, "priority"), text("Highest"));
    assert!(row_of(&model, OTHER).saving);
}

#[test]
fn a_reopened_pane_shows_the_pending_value_locked_over_what_its_read_answers() {
    for reading_back in [false, true] {
        let mut model = ready();
        pick(&mut model, "priority", "2");
        if reading_back {
            sent(&mut model, "priority", Ok(()));
        }
        send(&mut model, Intent::ClosePane);
        let generation = select_issue(&mut model, KEY);
        assert!(pane(&model).saving);

        let mut newer = with_value("priority", json!({"id": "1", "name": "Highest"}));
        newer[POINTS] = json!(13);
        answer_read(&mut model, generation, Ok(read_of(KEY, &newer)));

        assert_eq!(value(&model, "priority"), text("High"));
        assert_eq!(control(&model, "priority"), PropertyControl::Saving);
        assert_eq!(value(&model, POINTS), text("13"));
        assert!(open_field(&mut model, "priority").is_empty());
        assert_eq!(list(&model), None);
    }
}

#[test]
fn a_project_switch_keeps_the_save_and_the_row_shows_it_on_return() {
    let mut model = ready();
    pick(&mut model, "priority", "2");

    let generation = ask_the_list(&mut model);

    assert_eq!(row_of(&model, KEY).priority.as_deref(), Some("High"));
    assert!(row_of(&model, KEY).saving);
    answer(&mut model, "A", generation, listing());
    assert_eq!(row_of(&model, KEY).priority.as_deref(), Some("High"));
    assert!(row_of(&model, KEY).saving);
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum End {
    Confirmed,
    Unconfirmed,
    Refused,
}

const ENDS: [End; 3] = [End::Confirmed, End::Unconfirmed, End::Refused];

fn end_priority_save(model: &mut AppModel, end: End) {
    match end {
        End::Confirmed => confirm(model, "priority", json!({"id": "2", "name": "High"})),
        End::Unconfirmed => unconfirmed(model, "priority"),
        End::Refused => {
            refused(model, "priority");
        }
    }
}

fn highest() -> Value {
    json!({"id": "1", "name": "Highest"})
}

fn highest_listing() -> IssuesPage {
    let mut rows = listing();
    rows.rows[0].fields.priority = serde_json::from_value(highest()).ok();
    rows
}

#[test]
fn a_pane_read_asked_before_the_end_keeps_a_kept_value_and_wins_over_a_refusal() {
    for end in ENDS {
        let mut model = ready();
        pick(&mut model, "priority", "2");
        open(&mut model, OTHER);
        let generation = select_issue(&mut model, KEY);

        end_priority_save(&mut model, end);
        let older = with_value("priority", highest());
        answer_read(&mut model, generation, Ok(read_of(KEY, &older)));

        let expected = if end == End::Refused {
            "Highest"
        } else {
            "High"
        };
        assert_eq!(value(&model, "priority"), text(expected), "{end:?}");
        let note = (end == End::Unconfirmed).then_some(copy::REREAD);
        assert_eq!(prop(&model, "priority").note.as_deref(), note);
    }
}

#[test]
fn a_list_read_asked_before_the_end_keeps_a_kept_value_and_wins_over_a_refusal() {
    for end in ENDS {
        let mut model = ready();
        pick(&mut model, "priority", "2");
        let generation = ask_the_list(&mut model);

        end_priority_save(&mut model, end);
        answer(&mut model, "A", generation, highest_listing());

        let (expected, age) = if end == End::Refused {
            ("Highest", "")
        } else {
            ("High", "now")
        };
        let shown = row_of(&model, KEY);
        assert_eq!(shown.priority.as_deref(), Some(expected), "{end:?}");
        assert_eq!(shown.age, age, "{end:?}");
    }
}

#[test]
fn reads_asked_after_the_end_show_what_jira_holds() {
    for end in ENDS {
        let mut model = ready();
        pick(&mut model, "priority", "2");
        end_priority_save(&mut model, end);

        let generation = ask_the_list(&mut model);
        answer(&mut model, "A", generation, highest_listing());
        open_with(&mut model, KEY, &with_value("priority", highest()));

        assert_eq!(row_of(&model, KEY).priority.as_deref(), Some("Highest"));
        assert_eq!(value(&model, "priority"), text("Highest"));
        assert_eq!(prop(&model, "priority").note, None);
        assert!(!row_of(&model, KEY).saving);
    }
}

#[test]
fn a_status_change_leaves_the_lead_pickers_open_to_use() {
    let mut model = ready();
    let generation = pane_generation(&model);
    model.update(Msg::TransitionsLoaded {
        epoch: model.epoch,
        generation,
        result: Ok(vec![
            serde_json::from_value(json!({
                "id": "21", "name": "Go", "to": {"id": "In Progress", "name": "In Progress"},
            }))
            .unwrap(),
        ]),
    });
    let cmds = send(
        &mut model,
        Intent::PickStatus {
            key: KEY.to_owned(),
            status_id: "In Progress".to_owned(),
        },
    );
    assert!(!cmds.is_empty());

    for (own, field) in [
        (Lead::Priority, "priority"),
        (Lead::Assignee, "assignee"),
        (Lead::Epic, "parent"),
        (Lead::Labels, "labels"),
    ] {
        lead(&mut model, own);

        assert_eq!(open_list(&model).field, field);
    }
}

#[test]
fn a_shortcut_opens_nothing_with_no_pane_a_loading_or_a_failed_one() {
    let leads = [Lead::Priority, Lead::Assignee, Lead::Epic, Lead::Labels];
    let mut closed = listed_model();
    let mut loading = listed_model();
    select_issue(&mut loading, KEY);
    let mut failed = listed_model();
    let generation = select_issue(&mut failed, KEY);
    answer_read(&mut failed, generation, Err(server_error()));
    for model in [&mut closed, &mut loading, &mut failed] {
        for own in leads {
            assert!(lead(model, own).is_empty());
        }
        assert!(
            model
                .pane
                .as_ref()
                .is_none_or(|pane| pane.control.is_none())
        );
    }
}

#[test]
fn a_shortcut_for_a_field_off_the_screen_or_saving_opens_nothing() {
    let mut model = listed_model();
    let generation = select_issue(&mut model, KEY);
    let mut read = read_of(KEY, &values());
    read.editmeta.fields.retain(|field| field.id != "parent");
    answer_read(&mut model, generation, Ok(read));

    assert!(lead(&mut model, Lead::Epic).is_empty());
    assert_eq!(list(&model), None);

    pick(&mut model, "priority", "2");
    assert!(lead(&mut model, Lead::Priority).is_empty());
    assert_eq!(list(&model), None);
}

fn noted() -> AppModel {
    let mut model = ready();
    enter(&mut model, POINTS, "8");
    unconfirmed(&mut model, POINTS);
    model
}

fn note(model: &AppModel) -> Option<String> {
    prop(model, POINTS).note
}

#[test]
fn the_note_stays_through_other_edits_a_later_page_and_a_timer() {
    let mut model = listed_model();
    let mut first = paged(&[KEY], "t2");
    first.rows = listing().rows;
    let generation = ask_the_list(&mut model);
    super::answered(&mut model, "A", generation, first);
    open(&mut model, KEY);
    enter(&mut model, POINTS, "8");
    unconfirmed(&mut model, POINTS);

    pick(&mut model, "priority", "2");
    unconfirmed(&mut model, "priority");
    later(&mut model, "A", generation, &request("t2"), page(&["A-3"]));
    assert!(row_keys(&model).contains(&"A-3".to_owned()));
    model.update(Msg::Timer { generation: 1 });
    send(
        &mut model,
        Intent::SelectIssue {
            key: KEY.to_owned(),
        },
    );

    assert_eq!(note(&model).as_deref(), Some(copy::REREAD));
    assert_eq!(prop(&model, "priority").note.as_deref(), Some(copy::REREAD));
}

#[test]
fn the_note_clears_when_its_control_opens_or_the_issue_is_left() {
    let mut opened_control = noted();
    open_field(&mut opened_control, POINTS);
    cancel(&mut opened_control, POINTS);
    assert_eq!(note(&opened_control), None);

    let mut left = noted();
    open(&mut left, OTHER);
    assert_eq!(note(&left), None);
    open(&mut left, KEY);
    assert_eq!(note(&left), None);

    let mut closed = noted();
    send(&mut closed, Intent::ClosePane);
    open(&mut closed, KEY);
    assert_eq!(note(&closed), None);
}

#[test]
fn a_failed_read_back_with_the_pane_elsewhere_leaves_no_note() {
    let mut model = ready();
    enter(&mut model, POINTS, "8");
    open(&mut model, OTHER);

    unconfirmed(&mut model, POINTS);

    assert_eq!(note(&model), None);
    open_with(&mut model, KEY, &with_value(POINTS, json!(8)));
    assert_eq!(note(&model), None);
}

pub(super) fn refused_with(code: u16, messages: &[&str], fields: &[(&str, &str)]) -> JiraError {
    jira_api::JiraError::Status {
        code,
        messages: messages.iter().map(|text| (*text).to_owned()).collect(),
        fields: fields
            .iter()
            .map(|(id, text)| jira_api::FieldError {
                id: (*id).to_owned(),
                text: (*text).to_owned(),
            })
            .collect(),
    }
}

#[test]
fn each_failed_edit_toasts_the_reason_jira_gave() {
    let gone = "Issue does not exist or you do not have permission to see it.";
    let cases = [
        (
            refused_with(400, &[], &[(REVIEWER, "Not a user.")]),
            "Not a user. (HTTP 400)".to_owned(),
        ),
        (
            refused_with(
                400,
                &["General.", "Second."],
                &[("summary", "Too long."), (REVIEWER, "Not a user.")],
            ),
            "Not a user.; General.; Second.; summary: Too long. (HTTP 400)".to_owned(),
        ),
        (
            refused_with(400, &["General.", "Second."], &[]),
            "General.; Second. (HTTP 400)".to_owned(),
        ),
        (
            refused_with(400, &[], &[("summary", "Too long."), ("labels", "Bad.")]),
            "summary: Too long.; labels: Bad. (HTTP 400)".to_owned(),
        ),
        (
            refused_with(403, &["Not allowed."], &[]),
            "Not allowed. (HTTP 403)".to_owned(),
        ),
        (
            refused_with(404, &[gone], &[]),
            format!("{gone} (HTTP 404)"),
        ),
        (
            refused_with(500, &["Broken."], &[]),
            "Broken. (HTTP 500)".to_owned(),
        ),
        (refused_with(500, &[], &[]), "Jira answered 500.".to_owned()),
        (refused_with(200, &[], &[]), "Jira answered 200.".to_owned()),
        (
            JiraError::Plain {
                code: 502,
                line: "<html>".to_owned(),
            },
            "Jira answered 502.".to_owned(),
        ),
        (
            JiraError::rate_limited(None),
            "Jira answered 429.".to_owned(),
        ),
        (JiraError::Unreachable, "no response from Jira.".to_owned()),
    ];
    for (error, reason) in cases {
        let mut model = ready();
        pick(&mut model, REVIEWER, "none");

        sent(&mut model, REVIEWER, Err(error.clone()));

        assert_eq!(
            toast(&model),
            Some(format!("A-1 Reviewer not saved: {reason}")),
            "{error:?}"
        );
        assert_eq!(value(&model, REVIEWER), text("Ben"));
    }
}

#[test]
fn the_toast_names_the_parent_epic() {
    let mut model = ready();
    pick(&mut model, "parent", "none");

    sent(
        &mut model,
        "parent",
        Err(refused_with(400, &[], &[("parent", "No.")])),
    );

    assert_eq!(
        toast(&model).as_deref(),
        Some("A-1 Epic not saved: No. (HTTP 400)")
    );
}

fn two_failures() -> (AppModel, Vec<Cmd>, Vec<Cmd>) {
    let mut model = ready();
    pick(&mut model, "priority", "2");
    pick(&mut model, SEVERITY, "11");
    let older = refused(&mut model, "priority");
    let newer = refused(&mut model, SEVERITY);
    (model, older, newer)
}

fn fire(model: &mut AppModel, cmds: &[Cmd]) {
    let [Cmd::StartTimer { generation, .. }] = cmds else {
        panic!("expected a timer");
    };
    model.update(Msg::Timer {
        generation: *generation,
    });
}

#[test]
fn a_later_failure_waits_behind_the_first_and_lasts_its_own_time() {
    let (mut model, older, newer) = two_failures();
    assert!(toast(&model).unwrap().starts_with("A-1 Priority"));
    assert!(message(&model).unwrap().dismiss);
    assert!(newer.is_empty());

    let [Cmd::StartTimer { generation, .. }] = &older[..] else {
        panic!("expected a timer");
    };
    let waited = model.update(Msg::Timer {
        generation: *generation,
    });

    assert!(toast(&model).unwrap().starts_with("A-1 Severity"));
    fire(&mut model, &waited);
    assert_eq!(message(&model), None);
}

#[test]
fn dismiss_shows_the_waiting_toast_and_a_second_dismiss_clears() {
    let (mut model, _, _) = two_failures();

    let waited = send(&mut model, Intent::DismissMessage);

    assert!(toast(&model).unwrap().starts_with("A-1 Severity"));
    assert!(matches!(&waited[..], [Cmd::StartTimer { .. }]));
    assert!(send(&mut model, Intent::DismissMessage).is_empty());
    assert_eq!(message(&model), None);
}

#[test]
fn nothing_but_a_new_message_dismiss_or_time_changes_the_toast() {
    let mut model = ready();
    pick(&mut model, "priority", "2");
    refused(&mut model, "priority");
    let showing = toast(&model);

    pick(&mut model, SEVERITY, "11");
    confirm(&mut model, SEVERITY, json!({"value": "S2"}));
    enter(&mut model, POINTS, "abc");
    cancel(&mut model, POINTS);
    enter(&mut model, POINTS, "8");
    unconfirmed(&mut model, POINTS);

    assert_eq!(toast(&model), showing);
}

fn points_empty_and_go_live_empty() -> AppModel {
    ready_with(&with_value(POINTS, Value::Null))
}

fn bare() -> AppModel {
    let mut filled = with_value(GO_LIVE, json!("2026-12-01"));
    filled[CRITERIA] = json!("Done");
    filled[ROOT_CAUSE] = json!({"value": "Code"});
    filled[SPRINT] = json!([{"id": 1, "name": "One"}]);
    filled["components"] = json!([{"id": "1", "name": "Intake"}]);
    ready_with(&filled)
}

#[test]
fn a_populated_field_stays_in_place_while_its_clear_is_out_and_moves_on_the_confirm() {
    let mut model = bare();
    assert_eq!(line(&model), None);
    let order = ids(&model);

    enter(&mut model, POINTS, "");
    assert_eq!(value(&model, POINTS), text("None"));
    assert_eq!(ids(&model), order);
    assert_eq!(line(&model), None);
    confirm(&mut model, POINTS, Value::Null);

    assert_eq!(find(&model, POINTS), None);
    assert_eq!(line(&model), Some(counted("1 empty field")));
}

#[test]
fn a_cleared_field_joins_the_revealed_list_when_the_line_is_revealed() {
    let mut model = points_empty_and_go_live_empty();
    toggle_empty(&mut model);

    enter(&mut model, "duedate", "");
    confirm(&mut model, "duedate", Value::Null);

    assert_eq!(value(&model, "duedate"), text("None"));
    assert_eq!(line(&model), Some(hide_line()));
    toggle_empty(&mut model);
    assert_eq!(find(&model, "duedate"), None);
}

#[test]
fn a_refused_or_unconfirmed_clear_places_the_field_by_the_value_kept() {
    let mut refusal = bare();
    enter(&mut refusal, POINTS, "");
    refused(&mut refusal, POINTS);
    assert_eq!(value(&refusal, POINTS), text("5"));
    assert_eq!(line(&refusal), None);

    let mut unread = bare();
    enter(&mut unread, POINTS, "");
    unconfirmed(&mut unread, POINTS);
    assert_eq!(find(&unread, POINTS), None);
    assert_eq!(line(&unread), Some(counted("1 empty field")));
}

fn empty_group(model: &AppModel) -> Vec<String> {
    let all = ids(model);
    let first_empty = all
        .iter()
        .position(|id| id == CRITERIA || id == ROOT_CAUSE)
        .unwrap();
    all[first_empty..].to_vec()
}

#[test]
fn a_revealed_empty_field_stays_in_the_empty_group_until_its_value_is_confirmed() {
    for confirmed in [true, false] {
        let mut model = points_empty_and_go_live_empty();
        toggle_empty(&mut model);
        let order = ids(&model);
        enter(&mut model, POINTS, "8");

        assert_eq!(ids(&model), order);
        assert_eq!(value(&model, POINTS), text("8"));
        if confirmed {
            confirm(&mut model, POINTS, json!(8));
            assert_eq!(prop(&model, POINTS).note, None);
        } else {
            unconfirmed(&mut model, POINTS);
            assert_eq!(prop(&model, POINTS).note.as_deref(), Some(copy::REREAD));
        }

        assert!(!empty_group(&model).contains(&POINTS.to_owned()));
        assert_eq!(line(&model), Some(hide_line()));
        toggle_empty(&mut model);
        assert_eq!(value(&model, POINTS), text("8"));
    }
}

#[test]
fn the_count_follows_the_confirms_and_the_reveal_lasts_across_zero() {
    let mut filled = with_value(GO_LIVE, Value::Null);
    filled[POINTS] = Value::Null;
    filled[CRITERIA] = json!("Done");
    filled[ROOT_CAUSE] = json!({"value": "Code"});
    filled[SPRINT] = json!([{"id": 1, "name": "One"}]);
    filled["components"] = json!([{"id": "1", "name": "Intake"}]);
    let mut model = ready_with(&filled);
    assert_eq!(line(&model), Some(counted("2 empty fields")));
    toggle_empty(&mut model);

    enter(&mut model, POINTS, "8");
    toggle_empty(&mut model);
    assert_eq!(line(&model), Some(counted("2 empty fields")));
    toggle_empty(&mut model);
    confirm(&mut model, POINTS, json!(8));
    toggle_empty(&mut model);
    assert_eq!(line(&model), Some(counted("1 empty field")));
    toggle_empty(&mut model);
    enter(&mut model, GO_LIVE, "2026-12-01");
    confirm(&mut model, GO_LIVE, json!("2026-12-01"));
    assert_eq!(line(&model), None);
    enter(&mut model, GO_LIVE, "");
    confirm(&mut model, GO_LIVE, Value::Null);

    assert_eq!(line(&model), Some(hide_line()));
    assert_eq!(value(&model, GO_LIVE), text("None"));
}

#[test]
fn a_refused_fill_leaves_the_revealed_field_and_the_count_as_before() {
    let mut model = points_empty_and_go_live_empty();
    toggle_empty(&mut model);
    let before = (ids(&model), line(&model));
    enter(&mut model, POINTS, "8");

    refused(&mut model, POINTS);

    assert_eq!((ids(&model), line(&model)), before);
    assert_eq!(value(&model, POINTS), text("None"));
}

#[test]
fn hiding_keeps_an_open_list_and_a_saving_field_in_sight_until_the_edit_ends() {
    let mut model = ready_with(&with_value(REGIONS, json!([])));
    toggle_empty(&mut model);
    open_field(&mut model, REGIONS);

    toggle_empty(&mut model);
    assert_eq!(open_list(&model).field, REGIONS);
    assert!(find(&model, REGIONS).is_some());
    assert_eq!(find(&model, GO_LIVE), None);
    choose(&mut model, "31");
    close(&mut model);
    assert_eq!(control(&model, REGIONS), PropertyControl::Saving);

    refused(&mut model, REGIONS);

    assert_eq!(find(&model, REGIONS), None);
}

#[test]
fn hiding_leaves_and_cancels_an_open_input_on_an_empty_field_only() {
    let mut model = points_empty_and_go_live_empty();
    toggle_empty(&mut model);
    open_field(&mut model, POINTS);
    toggle_empty(&mut model);
    assert_eq!(find(&model, POINTS), None);
    toggle_empty(&mut model);
    assert_eq!(control(&model, POINTS), PropertyControl::Input);

    open_field(&mut model, TICKET);
    toggle_empty(&mut model);
    assert!(matches!(
        control(&model, TICKET),
        PropertyControl::Open { .. }
    ));
}

#[test]
fn a_save_begun_while_revealed_places_the_field_by_what_it_kept() {
    for confirmed in [true, false] {
        let mut model = points_empty_and_go_live_empty();
        toggle_empty(&mut model);
        enter(&mut model, POINTS, "8");
        toggle_empty(&mut model);
        assert!(find(&model, POINTS).is_some());

        if confirmed {
            confirm(&mut model, POINTS, json!(8));
            assert_eq!(value(&model, POINTS), text("8"));
        } else {
            refused(&mut model, POINTS);
            assert_eq!(find(&model, POINTS), None);
        }
    }
}

#[test]
fn a_pane_reopened_during_a_save_shows_the_empty_field_with_the_reveal_off() {
    let mut model = points_empty_and_go_live_empty();
    toggle_empty(&mut model);
    enter(&mut model, POINTS, "8");
    open(&mut model, OTHER);

    open_with(&mut model, KEY, &with_value(POINTS, Value::Null));

    assert_eq!(value(&model, POINTS), text("8"));
    assert_eq!(control(&model, POINTS), PropertyControl::Saving);
    assert_eq!(find(&model, GO_LIVE), None);
    assert!(!shown(&model).line.unwrap().revealed);
}

#[test]
fn a_custom_field_changes_only_the_rows_mark_and_time() {
    let mut model = ready();
    let before = row_of(&model, KEY);

    enter(&mut model, POINTS, "8");

    assert_eq!(
        row_of(&model, KEY),
        RowView {
            saving: true,
            ..before.clone()
        }
    );
    confirm(&mut model, POINTS, json!(8));
    assert_eq!(
        row_of(&model, KEY),
        RowView {
            age: "now".to_owned(),
            ..before
        }
    );
}

#[test]
fn the_row_shows_the_pending_labels_two_at_most_and_the_new_epic() {
    let mut model = ready();
    let read = read_in(&open_field(&mut model, "labels")).unwrap();
    hold(&mut model, &read, label_answer(&["bug", "ops"]));
    choose(&mut model, "bug");
    confirm(&mut model, "labels", json!(["triaged", "bug"]));
    choose(&mut model, "ops");
    let epics = read_in(&open_field(&mut model, "parent")).unwrap();
    hold(
        &mut model,
        &epics,
        PickAnswer::Picks(vec![Pick::epic("A-8", "New epic")]),
    );
    choose(&mut model, "A-8");

    let shown = row_of(&model, KEY);
    assert_eq!(shown.labels, ["triaged", "bug"]);
    assert_eq!(value(&model, "labels"), chips(["triaged", "bug", "ops"]));
    assert_eq!(
        shown.epic,
        Some(EpicChip {
            key: "A-8".to_owned(),
            summary: "New epic".to_owned(),
            opens: true,
        })
    );
}

#[test]
fn a_confirmed_value_reaches_the_row_in_the_same_group_and_position() {
    let mut model = ready();
    pick(&mut model, "priority", "1");
    let order = row_keys(&model);

    confirm(&mut model, "priority", highest());

    assert_eq!(row_keys(&model), order);
    assert_eq!(row_of(&model, KEY).priority.as_deref(), Some("Highest"));
    assert_eq!(row_of(&model, KEY).age, "now");
    assert_eq!(groups(&model).len(), 1);
}

#[test]
fn a_row_that_gains_a_priority_keeps_its_place_until_a_refresh() {
    let mut model = listed_model();
    let generation = ask_the_list(&mut model);
    let mut rows = listing();
    rows.rows[0].fields.priority = None;
    answer(&mut model, "A", generation, rows);
    assert_eq!(row_keys(&model), [OTHER, KEY]);
    open_with(&mut model, KEY, &with_value("priority", Value::Null));

    pick(&mut model, "priority", "2");
    assert_eq!(row_keys(&model), [OTHER, KEY]);
    confirm(&mut model, "priority", json!({"id": "2", "name": "High"}));
    assert_eq!(row_keys(&model), [OTHER, KEY]);
    assert_eq!(row_of(&model, KEY).priority.as_deref(), Some("High"));

    let generation = ask_the_list(&mut model);
    let mut rows = listing();
    rows.rows[0].fields.priority = serde_json::from_value(json!({"id": "2", "name": "High"})).ok();
    answer(&mut model, "A", generation, rows);

    assert_eq!(row_keys(&model), [KEY, OTHER]);
}

#[test]
fn a_row_that_loses_its_priority_keeps_its_place() {
    let mut model = ready();
    let order = row_keys(&model);

    pick(&mut model, "priority", "1");
    confirm(&mut model, "priority", Value::Null);

    assert_eq!(row_keys(&model), order);
    assert_eq!(row_of(&model, KEY).priority, None);
}

fn filtered_on_ana() -> AppModel {
    let mut model = ready();
    tick(&mut model, Pill::Assignee, "Ana");
    assert_eq!(row_keys(&model), [KEY, OTHER]);
    model
}

fn filter_change(model: &mut AppModel) {
    send(
        model,
        Intent::SetFilterText {
            text: "Summary".to_owned(),
        },
    );
}

fn ben() -> Value {
    user("acc-ben", "Ben")
}

#[test]
fn an_edited_row_stays_until_the_filter_changes() {
    let mut model = filtered_on_ana();

    assign(&mut model, "acc-ben", "Ben");
    assert_eq!(row_keys(&model), [KEY, OTHER]);
    assert_eq!(row_of(&model, KEY).assignee.as_deref(), Some("Ben"));
    confirm(&mut model, "assignee", ben());
    assert_eq!(row_keys(&model), [KEY, OTHER]);
    assert_eq!(row_of(&model, KEY).assignee.as_deref(), Some("Ben"));

    filter_change(&mut model);

    assert_eq!(row_keys(&model), [OTHER]);
}

#[test]
fn a_filter_change_during_a_save_filters_by_the_shown_value() {
    let mut model = filtered_on_ana();
    assign(&mut model, "acc-ben", "Ben");

    filter_change(&mut model);

    assert_eq!(row_keys(&model), [OTHER]);
    refused(&mut model, "assignee");
    assert_eq!(row_keys(&model), [KEY, OTHER]);
}

#[test]
fn a_row_listed_by_its_pending_value_stays_after_a_refusal_until_the_filter_changes() {
    let mut model = listed_model();
    let generation = ask_the_list(&mut model);
    let mut rows = listing();
    rows.rows[1].fields.priority = serde_json::from_value(json!({"id": "2", "name": "High"})).ok();
    answer(&mut model, "A", generation, rows);
    open(&mut model, KEY);
    tick(&mut model, Pill::Priority, "Low");
    pick(&mut model, "priority", "2");
    tick(&mut model, Pill::Priority, "High");
    tick(&mut model, Pill::Priority, "Low");
    assert!(row_keys(&model).contains(&KEY.to_owned()));

    refused(&mut model, "priority");

    assert!(row_keys(&model).contains(&KEY.to_owned()));
}

#[test]
fn a_list_refresh_drops_a_row_that_no_longer_matches() {
    let mut model = ready();
    assign(&mut model, "acc-ben", "Ben");
    confirm(&mut model, "assignee", ben());

    let generation = ask_the_list(&mut model);
    let mut rows = listing();
    rows.rows.reverse();
    answer(&mut model, "A", generation, rows);

    assert_eq!(row_keys(&model), [OTHER, KEY]);
    assert_eq!(row_of(&model, KEY).assignee.as_deref(), Some("Ana"));
    assert!(model.filters.pinned.is_empty());
}

fn retitle(model: &mut AppModel, text: &str) {
    send(
        model,
        Intent::StartTitleEdit {
            key: KEY.to_owned(),
        },
    );
    send(
        model,
        Intent::SubmitTitle {
            key: KEY.to_owned(),
            text: text.to_owned(),
        },
    );
}

fn title_sent(model: &mut AppModel, result: Result<(), JiraError>) {
    model.update(Msg::TitleSent {
        epoch: model.epoch,
        key: KEY.to_owned(),
        result,
    });
}

fn listed_keys(model: &AppModel) -> Vec<String> {
    match super::shown(model).1 {
        Shown::Groups { .. } => row_keys(model),
        _ => Vec::new(),
    }
}

fn filtered_on_the_title() -> AppModel {
    let mut model = ready();
    let title = row_of(&model, KEY).summary;
    send(&mut model, Intent::SetFilterText { text: title });
    assert!(row_keys(&model).contains(&KEY.to_owned()));
    model
}

#[test]
fn a_retitled_row_stays_until_the_filter_changes() {
    let mut model = filtered_on_the_title();

    retitle(&mut model, "Renamed");
    assert!(row_of(&model, KEY).saving);
    title_sent(&mut model, Ok(()));
    model.update(Msg::TitleRead {
        epoch: model.epoch,
        key: KEY.to_owned(),
        result: Ok(IssueSummary {
            key: KEY.to_owned(),
            fields: SummaryFields {
                summary: Some("Renamed".to_owned()),
                updated: String::new(),
            },
        }),
    });
    assert_eq!(row_of(&model, KEY).summary, "Renamed");

    let title = row_of(&model, KEY).summary;
    send(
        &mut model,
        Intent::SetFilterText {
            text: format!("{title} and more"),
        },
    );

    assert_eq!(listed_keys(&model), Vec::<String>::new());
}

#[test]
fn a_row_listed_by_its_pending_title_stays_after_a_refusal() {
    let mut model = ready();
    retitle(&mut model, "Renamed");
    send(
        &mut model,
        Intent::SetFilterText {
            text: "Renamed".to_owned(),
        },
    );
    assert_eq!(row_keys(&model), [KEY]);

    title_sent(&mut model, Err(server_error()));

    assert_eq!(row_keys(&model), [KEY]);
}

fn edited_while_the_done_page_is_out() -> (AppModel, u64, PageRequest) {
    let mut model = filtered_on_ana();
    let (generation, request) = done_cmd(&toggle(&mut model));
    assign(&mut model, "acc-ben", "Ben");
    confirm(&mut model, "assignee", ben());
    (model, generation, request)
}

#[test]
fn an_edited_row_stays_when_the_done_issues_arrive_or_fail() {
    for result in [
        Ok(IssuesPage {
            rows: Vec::new(),
            next: None,
        }),
        Err(server_error()),
    ] {
        let (mut model, generation, request) = edited_while_the_done_page_is_out();

        model.update(Msg::PageLoaded {
            epoch: model.epoch,
            project: "A".to_owned(),
            generation,
            request,
            result,
        });

        assert_eq!(row_keys(&model), [KEY, OTHER]);
    }
}

#[test]
fn turning_show_done_off_or_retrying_it_drops_a_row_that_no_longer_matches() {
    let (mut model, generation, request) = edited_while_the_done_page_is_out();
    toggle(&mut model);
    assert_eq!(row_keys(&model), [OTHER]);
    drop((generation, request));

    let (mut model, generation, request) = edited_while_the_done_page_is_out();
    model.update(Msg::PageLoaded {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation,
        request,
        result: Err(server_error()),
    });
    send(&mut model, Intent::RetryIssues);
    assert_eq!(row_keys(&model), [OTHER]);
}
