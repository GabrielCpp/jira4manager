use jira_api::{CreateField, FieldError, JiraError, Person};
use serde_json::{Value, json};

use super::create::{
    created, creates, field_row, open, open_in, read_of, refused, screen_of, sent_create, submit,
    switch, typed, view,
};
use super::{send, settled};
use crate::app_model::{AppModel, Cmd, Msg, PickOwner};
use crate::copy;
use crate::snapshot::{CreateView, FieldControl, Intent};
use crate::state::option_list::{NEW_LABEL_TOKEN, NONE_TOKEN};
use crate::state::pick_list::{PickAnswer, PickRead, PickWhat, label_picks, people_picks};
use crate::test_rows::{
    assignee_field, labels_field, options_field, parent_field, people_field, person_field,
    scalar_field, sprint_field,
};

const SPRINT: &str = "customfield_10000";
const REVIEWER: &str = "customfield_10101";
const APPROVERS: &str = "customfield_10102";

fn components() -> CreateField {
    options_field(
        "components",
        "Components",
        "component",
        &[("61", "Review queue"), ("62", "Audit"), ("63", "intake")],
    )
}

fn versions() -> CreateField {
    options_field(
        "fixVersions",
        "Fix versions",
        "version",
        &[("71", "2027.01"), ("72", "2026.12")],
    )
}

fn story() -> Vec<CreateField> {
    screen_of(vec![
        assignee_field(false),
        person_field(REVIEWER, "Reviewer", false),
        people_field(APPROVERS, "Approvers"),
        parent_field(false),
        sprint_field(false),
        labels_field(),
        components(),
        versions(),
        scalar_field(
            "customfield_10008",
            "Root cause",
            "cascadingselect",
            "option-with-child",
        ),
    ])
}

fn person(id: &str, name: &str, email: Option<&str>) -> Person {
    Person {
        account_id: id.to_owned(),
        display_name: name.to_owned(),
        email_address: email.map(str::to_owned),
    }
}

fn people(list: &[Person]) -> PickAnswer {
    PickAnswer::Picks(people_picks(list))
}

fn labels(list: &[&str]) -> PickAnswer {
    let owned: Vec<String> = list.iter().map(|label| (*label).to_owned()).collect();
    PickAnswer::Picks(label_picks(&owned))
}

fn shown(model: &AppModel, id: &str) -> (String, Option<String>) {
    match field_row(model, id).control {
        FieldControl::Picker { text, detail, .. } => (text, detail),
        other => panic!("not a picker: {other:?}"),
    }
}

pub(super) fn picked(model: &AppModel, id: &str) -> String {
    shown(model, id).0
}

fn read_in(cmds: &[Cmd]) -> Option<PickRead> {
    let mut reads = cmds.iter().filter_map(|cmd| match cmd {
        Cmd::LoadPicks { read, .. } => Some(read.clone()),
        _ => None,
    });
    let first = reads.next();
    assert!(reads.next().is_none(), "more than one read");
    first
}

pub(super) fn open_list(model: &mut AppModel, id: &str) -> Option<PickRead> {
    read_in(&send(model, Intent::OpenCreateList { id: id.to_owned() }))
}

fn search(model: &mut AppModel, text: &str) -> Option<PickRead> {
    read_in(&send(
        model,
        Intent::SetCreateListSearch {
            text: text.to_owned(),
        },
    ))
}

pub(super) fn choose_row(model: &mut AppModel, token: &str) {
    send(
        model,
        Intent::ChooseCreateListRow {
            token: token.to_owned(),
        },
    );
}

fn answer(model: &mut AppModel, serial: u64, result: Result<PickAnswer, JiraError>) {
    let generation = model.create.as_ref().unwrap().generation;
    model.update(Msg::PicksLoaded {
        epoch: model.epoch,
        owner: PickOwner::Create(generation),
        serial,
        result,
    });
}

pub(super) fn answered(model: &mut AppModel, read: &PickRead, result: PickAnswer) {
    answer(model, read.serial, Ok(result));
}

fn list_of(model: &AppModel) -> crate::snapshot::ListView {
    view(model).list.unwrap()
}

fn labels_in(model: &AppModel) -> Vec<String> {
    list_of(model)
        .rows
        .into_iter()
        .map(|row| row.label)
        .collect()
}

fn body(model: &mut AppModel) -> Vec<(String, Value)> {
    typed(model, "Fix login", "");
    sent_create(&submit(model)).values.clone()
}

fn value<'a>(values: &'a [(String, Value)], id: &str) -> Option<&'a Value> {
    values
        .iter()
        .find_map(|(own, value)| (own == id).then_some(value))
}

fn landing(model: &AppModel) -> Option<String> {
    let created: CreateView = view(model);
    created.landing
}

fn pick(model: &mut AppModel, list: &str, search_text: &str, answer_with: PickAnswer, token: &str) {
    let read = open_list(model, list);
    if let Some(read) = read {
        answered(model, &read, answer_with.clone());
    }
    if !search_text.is_empty()
        && let Some(read) = search(model, search_text)
    {
        answered(model, &read, answer_with);
    }
    choose_row(model, token);
}

fn sprints() -> PickAnswer {
    PickAnswer::Picks(vec![
        crate::state::field_value::Pick {
            token: "14".to_owned(),
            label: "Sprint 14".to_owned(),
            detail: Some(copy::ACTIVE_SPRINT.to_owned()),
        },
        crate::state::field_value::Pick {
            token: "15".to_owned(),
            label: "Sprint 15".to_owned(),
            detail: None,
        },
    ])
}

pub(super) fn epics() -> PickAnswer {
    PickAnswer::Picks(vec![
        crate::state::field_value::Pick::epic("CASE-3", "Audit trail"),
        crate::state::field_value::Pick::epic("CASE-9", "Intake form"),
    ])
}

#[test]
fn each_new_kind_draws_a_picker_in_the_screens_order_and_a_cascading_select_stays_locked() {
    let (model, _) = open(story());
    let rows = view(&model).fields.unwrap().rows;
    let drawn: Vec<(String, String)> = rows
        .iter()
        .map(|row| {
            let text = match &row.control {
                FieldControl::Picker { text, .. } => text.clone(),
                FieldControl::Locked => "locked".to_owned(),
                other => panic!("unexpected {other:?}"),
            };
            (row.name.clone(), text)
        })
        .collect();
    assert_eq!(
        drawn,
        [
            ("Assignee", copy::UNASSIGNED),
            ("Reviewer", copy::NONE),
            ("Approvers", ""),
            ("Parent", copy::NO_EPIC),
            ("Sprint", copy::BACKLOG),
            ("Labels", ""),
            ("Components", ""),
            ("Fix versions", ""),
            ("Root cause", "locked"),
        ]
        .map(|(name, text)| (name.to_owned(), text.to_owned()))
    );
}

#[test]
fn the_assignee_reads_the_assignable_people_and_lists_them_in_the_order_answered() {
    let (mut model, _) = open(story());
    let read = open_list(&mut model, "assignee").unwrap();
    let project = view(&model).project_key;
    assert_eq!(
        read.what,
        PickWhat::Assignable {
            issue: None,
            project,
            text: None
        }
    );
    let loading = list_of(&model);
    assert!(loading.loading);
    assert_eq!(labels_in(&model), [copy::UNASSIGNED]);
    let list = [
        person("acc-c", "Cleo", Some("c@x.test")),
        person("acc-a", "Alan", None),
        person("acc-b", "Bea", Some("b@x.test")),
    ];
    answered(&mut model, &read, people(&list));
    assert!(!list_of(&model).loading);
    assert_eq!(labels_in(&model), [copy::UNASSIGNED, "Cleo", "Alan", "Bea"]);
}

#[test]
fn an_assignable_read_with_nobody_shows_the_empty_text_under_the_clearing_row() {
    let (mut model, _) = open(story());
    let read = open_list(&mut model, "assignee").unwrap();
    answered(&mut model, &read, people(&[]));
    let list = list_of(&model);
    assert_eq!(labels_in(&model), [copy::UNASSIGNED]);
    assert_eq!(list.nothing.as_deref(), Some(copy::NO_PEOPLE_TO_ASSIGN));
}

#[test]
fn another_person_field_waits_for_text_then_reads_the_sites_people_for_it() {
    let (mut model, _) = open(story());
    assert_eq!(open_list(&mut model, REVIEWER), None);
    assert_eq!(
        list_of(&model).nothing.as_deref(),
        Some(copy::TYPE_TO_SEARCH_PEOPLE)
    );
    let read = search(&mut model, "Da").unwrap();
    assert_eq!(
        read.what,
        PickWhat::People {
            text: "Da".to_owned()
        }
    );
    assert!(list_of(&model).loading);
    assert_eq!(search(&mut model, ""), None);
    assert_eq!(
        list_of(&model).nothing.as_deref(),
        Some(copy::TYPE_TO_SEARCH_PEOPLE)
    );
}

#[test]
fn two_people_with_one_name_are_two_rows_and_the_chosen_one_is_the_one_sent() {
    let (mut model, _) = open(story());
    open_list(&mut model, REVIEWER);
    let read = search(&mut model, "Dana").unwrap();
    let dana = [
        person("acc-dana-1", "Dana Lee", Some("dana.lee@example.com")),
        person("acc-dana-2", "Dana Lee", None),
    ];
    answered(&mut model, &read, people(&dana));
    let list = list_of(&model);
    let tokens: Vec<&str> = list.rows.iter().map(|row| row.token.as_str()).collect();
    assert_eq!(tokens, ["acc-dana-1", "acc-dana-2"]);
    assert_eq!(list.rows[0].detail.as_deref(), Some("dana.lee@example.com"));
    assert_eq!(list.rows[1].detail.as_deref(), Some("acc-dana"));
    choose_row(&mut model, "acc-dana-2");
    assert_eq!(
        shown(&model, REVIEWER),
        ("Dana Lee".to_owned(), Some("acc-dana".to_owned()))
    );
    assert!(view(&model).list.is_none());
    let values = body(&mut model);
    assert_eq!(
        value(&values, REVIEWER),
        Some(&json!({"accountId": "acc-dana-2"}))
    );
}

#[test]
fn a_label_list_offers_create_keeps_case_apart_and_ticks_the_new_label_first() {
    let (mut model, _) = open(story());
    let read = open_list(&mut model, "labels").unwrap();
    assert_eq!(read.what, PickWhat::Labels { prefix: None });
    answered(&mut model, &read, labels(&["beta", "Alpha", "gamma"]));
    assert_eq!(labels_in(&model), ["Alpha", "beta", "gamma"]);
    let read = search(&mut model, "Bug").unwrap();
    assert_eq!(
        read.what,
        PickWhat::Labels {
            prefix: Some("Bug".to_owned())
        }
    );
    answered(&mut model, &read, labels(&["bug"]));
    assert_eq!(
        labels_in(&model),
        ["bug", copy::create_label("Bug").as_str()]
    );
    choose_row(&mut model, NEW_LABEL_TOKEN);
    assert_eq!(picked(&model, "labels"), "Bug");
    assert_eq!(labels_in(&model), ["Bug", "bug"]);
    let ticked: Vec<bool> = list_of(&model).rows.iter().map(|row| row.chosen).collect();
    assert_eq!(ticked, [true, false]);
    choose_row(&mut model, "Bug");
    assert_eq!(picked(&model, "labels"), "");
}

#[test]
fn a_label_with_a_space_is_refused_with_a_note_and_no_read() {
    let (mut model, _) = open(story());
    let read = open_list(&mut model, "labels").unwrap();
    answered(&mut model, &read, labels(&["bug"]));
    assert_eq!(search(&mut model, "two words"), None);
    let list = list_of(&model);
    assert_eq!(list.spaces.as_deref(), Some(copy::LABEL_NO_SPACES));
    assert_eq!(list.rows, []);
    choose_row(&mut model, NEW_LABEL_TOKEN);
    assert_eq!(picked(&model, "labels"), "");
}

#[test]
fn a_multi_list_counts_what_is_ticked_clears_it_and_stays_open() {
    let (mut model, _) = open(story());
    open_list(&mut model, APPROVERS);
    let read = search(&mut model, "o").unwrap();
    let list = [
        person("acc-omar", "Omar Haddad", Some("omar@example.com")),
        person("acc-ola", "Ola", None),
    ];
    answered(&mut model, &read, people(&list));
    let footer = list_of(&model).footer.unwrap();
    assert_eq!(
        (footer.text.as_str(), footer.clear),
        (copy::PICK_ONE_OR_MORE, false)
    );
    assert_eq!(list_of(&model).hint, copy::ENTER_TOGGLES);
    choose_row(&mut model, "acc-omar");
    choose_row(&mut model, "acc-ola");
    let footer = list_of(&model).footer.unwrap();
    assert_eq!((footer.text, footer.clear), (copy::selected_count(2), true));
    assert_eq!(
        list_of(&model).search_label,
        copy::list_search_label("Approvers")
    );
    assert_eq!(picked(&model, APPROVERS), "Omar Haddad, Ola");
    send(&mut model, Intent::ClearCreateList);
    let after = list_of(&model);
    assert_eq!(after.footer.unwrap().text, copy::PICK_ONE_OR_MORE);
    assert_eq!(picked(&model, APPROVERS), "");
}

#[test]
fn a_single_list_has_no_footer_and_says_enter_chooses() {
    let (mut model, _) = open(story());
    open_list(&mut model, "assignee");
    let list = list_of(&model);
    assert!(list.footer.is_none());
    assert_eq!(list.hint, copy::ENTER_CHOOSES);
}

#[test]
fn components_and_versions_list_what_the_screen_offers_with_no_read() {
    let (mut model, _) = open(story());
    assert_eq!(open_list(&mut model, "components"), None);
    assert_eq!(labels_in(&model), ["Audit", "intake", "Review queue"]);
    assert_eq!(open_list(&mut model, "fixVersions"), None);
    assert_eq!(labels_in(&model), ["2027.01", "2026.12"]);
    choose_row(&mut model, "72");
    choose_row(&mut model, "71");
    assert_eq!(picked(&model, "fixVersions"), "2027.01, 2026.12");
}

#[test]
fn a_screen_that_offers_no_components_shows_no_options() {
    let empty = options_field("components", "Components", "component", &[]);
    let (mut model, _) = open(screen_of(vec![empty]));
    assert_eq!(open_list(&mut model, "components"), None);
    assert_eq!(list_of(&model).nothing.as_deref(), Some(copy::NO_OPTIONS));
}

#[test]
fn the_parent_list_reads_open_epics_and_narrows_locally() {
    let (mut model, _) = open(story());
    let read = open_list(&mut model, "parent").unwrap();
    let project = view(&model).project_key;
    assert_eq!(
        read.what,
        PickWhat::Epics {
            project,
            types: Some(vec!["3".to_owned()])
        }
    );
    answered(&mut model, &read, epics());
    assert_eq!(
        labels_in(&model),
        [copy::NO_EPIC, "CASE-3 Audit trail", "CASE-9 Intake form"]
    );
    assert_eq!(search(&mut model, "AUD"), None);
    assert_eq!(labels_in(&model), ["CASE-3 Audit trail"]);
    assert_eq!(search(&mut model, "zzz"), None);
    assert_eq!(list_of(&model).nothing.as_deref(), Some(copy::NO_MATCHES));
    choose_row(&mut model, "CASE-3");
    assert!(view(&model).list.is_some());
}

#[test]
fn a_parent_read_with_no_epic_shows_the_empty_text() {
    let (mut model, _) = open(story());
    let read = open_list(&mut model, "parent").unwrap();
    answered(&mut model, &read, PickAnswer::Picks(Vec::new()));
    assert_eq!(list_of(&model).nothing.as_deref(), Some(copy::NO_EPICS));
}

#[test]
fn the_sprint_list_marks_the_active_sprint_and_says_when_there_is_no_scrum_board() {
    let (mut model, _) = open(story());
    let read = open_list(&mut model, "customfield_10000").unwrap();
    assert!(matches!(read.what, PickWhat::Sprints { .. }));
    answered(&mut model, &read, sprints());
    let list = list_of(&model);
    assert_eq!(labels_in(&model), [copy::BACKLOG, "Sprint 14", "Sprint 15"]);
    assert_eq!(list.rows[1].detail.as_deref(), Some(copy::ACTIVE_SPRINT));
    send(&mut model, Intent::CloseCreateList);
    let read = open_list(&mut model, SPRINT).unwrap();
    answered(&mut model, &read, PickAnswer::NoBoard);
    assert_eq!(labels_in(&model), [copy::BACKLOG]);
    assert_eq!(
        list_of(&model).nothing.as_deref(),
        Some(copy::NO_SCRUM_BOARD)
    );
}

#[test]
fn a_required_sprint_has_no_clearing_row_and_shows_only_the_no_board_text() {
    let mut required = sprint_field(true);
    required.required = true;
    let (mut model, _) = open(screen_of(vec![required]));
    let read = open_list(&mut model, SPRINT).unwrap();
    answered(&mut model, &read, PickAnswer::NoBoard);
    assert_eq!(labels_in(&model), Vec::<String>::new());
    assert_eq!(
        list_of(&model).nothing.as_deref(),
        Some(copy::NO_SCRUM_BOARD)
    );
}

#[test]
fn choosing_a_clearing_row_empties_a_single_field() {
    let (mut model, _) = open(story());
    let read = open_list(&mut model, SPRINT).unwrap();
    answered(&mut model, &read, sprints());
    choose_row(&mut model, "15");
    assert_eq!(picked(&model, SPRINT), "Sprint 15");
    let read = open_list(&mut model, SPRINT).unwrap();
    answered(&mut model, &read, sprints());
    choose_row(&mut model, NONE_TOKEN);
    assert_eq!(picked(&model, SPRINT), copy::BACKLOG);
}

#[test]
fn a_failed_read_keeps_the_chosen_rows_and_try_again_reads_with_a_new_serial() {
    let (mut model, _) = open(story());
    let read = open_list(&mut model, "labels").unwrap();
    answered(&mut model, &read, labels(&["bug"]));
    choose_row(&mut model, "bug");
    send(&mut model, Intent::CloseCreateList);
    let read = open_list(&mut model, "labels").unwrap();
    answer(
        &mut model,
        read.serial,
        Err(JiraError::status(403, Vec::new())),
    );
    let list = list_of(&model);
    assert_eq!(list.error.as_deref(), Some("Jira answered 403."));
    assert_eq!(labels_in(&model), ["bug"]);
    assert!(list.rows[0].chosen);
    let again = read_in(&send(&mut model, Intent::RetryCreateList)).unwrap();
    assert!(again.serial > read.serial);
    let list = list_of(&model);
    assert!(list.loading && list.error.is_none());
}

#[test]
fn an_answer_for_old_text_or_a_closed_list_is_dropped() {
    let (mut model, _) = open(story());
    let first = open_list(&mut model, "labels").unwrap();
    let second = search(&mut model, "bu").unwrap();
    answer(
        &mut model,
        first.serial,
        Err(JiraError::status(500, Vec::new())),
    );
    let list = list_of(&model);
    assert!(list.loading && list.error.is_none());
    send(&mut model, Intent::CloseCreateList);
    answered(&mut model, &second, labels(&["bug"]));
    assert!(view(&model).list.is_none());
    let reopened = open_list(&mut model, "labels").unwrap();
    assert!(reopened.serial > second.serial);
    answered(&mut model, &second, labels(&["stale"]));
    assert!(list_of(&model).loading);
}

#[test]
fn reopening_after_an_answer_reads_again() {
    let (mut model, _) = open(story());
    let read = open_list(&mut model, "assignee").unwrap();
    answered(&mut model, &read, people(&[]));
    send(&mut model, Intent::CloseCreateList);
    let again = open_list(&mut model, "assignee").unwrap();
    assert!(again.serial > read.serial);
}

fn fill_every_kind(model: &mut AppModel) {
    pick(
        model,
        "assignee",
        "",
        people(&[person("acc-ana", "Ana Ruiz", None)]),
        "acc-ana",
    );
    pick(
        model,
        REVIEWER,
        "Dana",
        people(&[person("acc-dana-2", "Dana Lee", None)]),
        "acc-dana-2",
    );
    pick(
        model,
        APPROVERS,
        "Om",
        people(&[person("acc-omar", "Omar", None)]),
        "acc-omar",
    );
    send(model, Intent::CloseCreateList);
    pick(model, "labels", "", labels(&["bug", "backend"]), "bug");
    let read = search(model, "j4m-new").unwrap();
    answered(model, &read, labels(&[]));
    choose_row(model, NEW_LABEL_TOKEN);
    send(model, Intent::CloseCreateList);
    open_list(model, "components");
    choose_row(model, "63");
    choose_row(model, "62");
    send(model, Intent::CloseCreateList);
    open_list(model, "fixVersions");
    choose_row(model, "72");
    send(model, Intent::CloseCreateList);
    pick(model, "parent", "", epics(), "CASE-3");
    pick(model, SPRINT, "", sprints(), "15");
}

#[test]
fn the_create_body_holds_each_kind_in_jiras_shape() {
    let (mut model, _) = open(story());
    fill_every_kind(&mut model);
    let values = body(&mut model);
    assert_eq!(
        values,
        [
            ("assignee", json!({"accountId": "acc-ana"})),
            (REVIEWER, json!({"accountId": "acc-dana-2"})),
            (APPROVERS, json!([{"accountId": "acc-omar"}])),
            ("parent", json!({"key": "CASE-3"})),
            (SPRINT, json!(15)),
            ("labels", json!(["bug", "j4m-new"])),
            ("components", json!([{"id": "63"}, {"id": "62"}])),
            ("fixVersions", json!([{"id": "72"}])),
        ]
        .map(|(id, value)| (id.to_owned(), value))
    );
}

#[test]
fn an_untouched_screen_sends_null_for_each_empty_optional_person_and_leaves_the_rest_out() {
    let (mut model, _) = open(story());
    let values = body(&mut model);
    assert_eq!(
        values,
        [("assignee", Value::Null), (REVIEWER, Value::Null),]
            .map(|(id, value)| (id.to_owned(), value))
    );
}

#[test]
fn a_person_chosen_then_cleared_goes_as_null_and_a_required_empty_person_blocks_the_create_until_picked()
 {
    let required = person_field("customfield_10103", "QA engineer", true);
    let (mut model, _) = open(screen_of(vec![
        person_field(REVIEWER, "Reviewer", false),
        required,
    ]));
    pick(
        &mut model,
        REVIEWER,
        "Da",
        people(&[person("acc-dana-1", "Dana Lee", None)]),
        "acc-dana-1",
    );
    open_list(&mut model, REVIEWER);
    choose_row(&mut model, NONE_TOKEN);
    typed(&mut model, "Fix login", "");
    assert_eq!(
        creates(&submit(&mut model)),
        0,
        "a required person left empty blocks the create"
    );
    assert!(field_row(&model, "customfield_10103").mark.is_some());
    pick(
        &mut model,
        "customfield_10103",
        "Da",
        people(&[person("acc-dana-1", "Dana Lee", None)]),
        "acc-dana-1",
    );
    let values = body(&mut model);
    assert_eq!(value(&values, REVIEWER), Some(&Value::Null));
    assert_eq!(
        value(&values, "customfield_10103"),
        Some(&json!({"accountId": "acc-dana-1"}))
    );
}

#[test]
fn a_people_set_emptied_after_a_default_sends_an_empty_list_and_an_untouched_default_is_sent() {
    let mut approvers = people_field(APPROVERS, "Approvers");
    approvers.has_default_value = true;
    approvers.default_value = Some(json!([
        {"accountId": "acc-omar", "displayName": "Omar Haddad", "emailAddress": "omar@example.com"}
    ]));
    let (mut model, _) = open(screen_of(vec![approvers]));
    assert_eq!(picked(&model, APPROVERS), "Omar Haddad");
    let values = body(&mut model);
    assert_eq!(
        value(&values, APPROVERS),
        Some(&json!([{"accountId": "acc-omar"}]))
    );
    let (mut model, _) = open(screen_of(vec![{
        let mut field = people_field(APPROVERS, "Approvers");
        field.has_default_value = true;
        field.default_value =
            Some(json!([{"accountId": "acc-omar", "displayName": "Omar Haddad"}]));
        field
    }]));
    open_list(&mut model, APPROVERS);
    send(&mut model, Intent::ClearCreateList);
    let values = body(&mut model);
    assert_eq!(value(&values, APPROVERS), Some(&json!([])));
}

#[test]
fn defaults_for_a_person_a_parent_and_a_sprint_start_chosen_and_are_sent_untouched() {
    let mut assignee = assignee_field(false);
    assignee.has_default_value = true;
    assignee.default_value = Some(
        json!({"accountId": "acc-dana-1", "displayName": "Dana Lee", "emailAddress": "dana.lee@example.com"}),
    );
    let mut parent = parent_field(false);
    parent.has_default_value = true;
    parent.default_value = Some(json!({"key": "CASE-3", "fields": {"summary": "Audit trail"}}));
    let mut sprint = sprint_field(false);
    sprint.has_default_value = true;
    sprint.default_value = Some(json!({"id": 15, "name": "Sprint 15"}));
    let (mut model, _) = open(screen_of(vec![assignee, parent, sprint]));
    assert_eq!(
        shown(&model, "assignee"),
        (
            "Dana Lee".to_owned(),
            Some("dana.lee@example.com".to_owned())
        )
    );
    assert_eq!(picked(&model, "parent"), "CASE-3 Audit trail");
    assert_eq!(picked(&model, SPRINT), "Sprint 15");
    let values = body(&mut model);
    assert_eq!(
        value(&values, "assignee"),
        Some(&json!({"accountId": "acc-dana-1"}))
    );
    assert_eq!(value(&values, "parent"), Some(&json!({"key": "CASE-3"})));
    assert_eq!(value(&values, SPRINT), Some(&json!(15)));
}

#[test]
fn an_untouched_person_takes_the_new_screens_default_and_a_changed_one_keeps_its_value() {
    let defaulted = |account: &str, name: &str| {
        let mut field = assignee_field(false);
        field.has_default_value = true;
        field.default_value = Some(json!({"accountId": account, "displayName": name}));
        field
    };
    let (mut model, generation) = open(screen_of(vec![defaulted("acc-dana-1", "Dana Lee")]));
    switch(
        &mut model,
        generation,
        "2",
        screen_of(vec![defaulted("acc-omar", "Omar Haddad")]),
    );
    assert_eq!(picked(&model, "assignee"), "Omar Haddad");
    pick(
        &mut model,
        "assignee",
        "",
        people(&[person("acc-ana", "Ana Ruiz", None)]),
        "acc-ana",
    );
    switch(
        &mut model,
        generation,
        "1",
        screen_of(vec![defaulted("acc-dana-1", "Dana Lee")]),
    );
    assert_eq!(picked(&model, "assignee"), "Ana Ruiz");
}

#[test]
fn a_switch_drops_what_the_new_screen_lacks_keeps_the_rest_and_sends_only_what_it_holds() {
    let (mut model, generation) = open(story());
    fill_every_kind(&mut model);
    open_list(&mut model, REVIEWER);
    choose_row(&mut model, NONE_TOKEN);
    switch(
        &mut model,
        generation,
        "2",
        screen_of(vec![
            assignee_field(false),
            person_field(REVIEWER, "Reviewer", false),
            sprint_field(false),
            labels_field(),
            components(),
        ]),
    );
    assert_eq!(picked(&model, "assignee"), "Ana Ruiz");
    assert_eq!(picked(&model, REVIEWER), copy::NONE);
    assert_eq!(picked(&model, SPRINT), "Sprint 15");
    assert_eq!(picked(&model, "labels"), "bug, j4m-new");
    let values = body(&mut model);
    assert_eq!(value(&values, APPROVERS), None);
    assert_eq!(value(&values, "fixVersions"), None);
    assert_eq!(value(&values, REVIEWER), Some(&Value::Null));
    assert_eq!(value(&values, SPRINT), Some(&json!(15)));
}

#[test]
fn a_switch_to_a_screen_without_a_sprint_drops_it_and_the_landing_goes_back_to_the_backlog() {
    let (mut model, generation) = open(story());
    let key = view(&model).project_key;
    assert_eq!(landing(&model), Some(copy::landing_backlog(&key)));
    pick(&mut model, SPRINT, "", sprints(), "15");
    assert_eq!(
        landing(&model),
        Some(copy::landing_sprint(&key, "Sprint 15"))
    );
    switch(&mut model, generation, "2", screen_of(vec![labels_field()]));
    assert_eq!(landing(&model), Some(copy::landing_backlog(&key)));
}

#[test]
fn the_landing_line_follows_the_sprint_the_moment_it_is_chosen_and_the_backlog_on_clearing() {
    let (mut model, _) = open(story());
    let key = view(&model).project_key;
    pick(&mut model, SPRINT, "", sprints(), "14");
    assert_eq!(
        landing(&model),
        Some(copy::landing_sprint(&key, "Sprint 14"))
    );
    open_list(&mut model, SPRINT);
    choose_row(&mut model, NONE_TOKEN);
    assert_eq!(landing(&model), Some(copy::landing_backlog(&key)));
}

#[test]
fn nothing_is_removed_while_a_screen_loads_or_after_it_failed() {
    let (mut model, generation) = open(story());
    fill_every_kind(&mut model);
    let (_, read) = read_of(&send(
        &mut model,
        Intent::ChooseCreateType { id: "2".to_owned() },
    ));
    let kept = |model: &AppModel| {
        let dialog = model.create.as_ref().unwrap();
        (
            dialog.ticked_count("labels"),
            dialog.ticked_count(APPROVERS),
            dialog
                .held(SPRINT)
                .and_then(|held| held.picked().first().map(|pick| pick.label.clone())),
        )
    };
    let before = kept(&model);
    assert_eq!(before, (2, 1, Some("Sprint 15".to_owned())));
    assert!(!view(&model).can_create());
    super::create::fail_with(&mut model, generation, read, JiraError::Unreachable);
    assert_eq!(kept(&model), before);
    assert!(!view(&model).can_create());
    typed(&mut model, "Fix login", "");
    assert!(submit(&mut model).is_empty());
}

#[test]
fn while_a_create_is_in_flight_no_list_opens_and_a_refusal_keeps_every_pick_for_one_retry() {
    let (mut model, generation) = open(story());
    fill_every_kind(&mut model);
    let first = body(&mut model);
    assert_eq!(open_list(&mut model, "assignee"), None);
    assert!(view(&model).list.is_none());
    send(&mut model, Intent::ClearCreateList);
    assert_eq!(picked(&model, "labels"), "bug, j4m-new");
    refused(
        &mut model,
        generation,
        JiraError::Status {
            code: 400,
            messages: Vec::new(),
            fields: vec![FieldError {
                id: REVIEWER.to_owned(),
                text: "No such person".to_owned(),
            }],
        },
    );
    assert_eq!(picked(&model, SPRINT), "Sprint 15");
    assert_eq!(picked(&model, APPROVERS), "Omar");
    let cmds = submit(&mut model);
    assert_eq!(sent_create(&cmds).values, first);
}

#[test]
fn the_new_row_and_the_toast_show_what_was_sent_and_name_the_sprint() {
    let (mut model, generation) = open(story());
    fill_every_kind(&mut model);
    typed(&mut model, "Fix login", "");
    submit(&mut model);
    created(&mut model, generation, "CASE-12");
    let row = model.last_created.clone().unwrap();
    assert_eq!(row.fields.assignee.unwrap().display_name, "Ana Ruiz");
    assert_eq!(row.fields.labels, ["bug", "j4m-new"]);
    assert_eq!(row.fields.parent.unwrap().key, "CASE-3");
    let toast = model.snapshot().message.unwrap();
    assert_eq!(toast.text, copy::created_in_sprint("CASE-12", "Sprint 15"));
}

#[test]
fn a_create_into_the_backlog_toasts_the_plain_text_and_shows_no_assignee() {
    let (mut model, generation) = open(story());
    typed(&mut model, "Fix login", "");
    submit(&mut model);
    created(&mut model, generation, "CASE-13");
    let row = model.last_created.clone().unwrap();
    assert!(row.fields.assignee.is_none() && row.fields.labels.is_empty());
    assert_eq!(
        model.snapshot().message.unwrap().text,
        copy::created_toast("CASE-13")
    );
}

#[test]
fn closing_the_dialog_drops_every_pick_and_a_new_one_starts_at_the_defaults() {
    let (mut model, _) = open(story());
    fill_every_kind(&mut model);
    send(&mut model, Intent::CloseCreate);
    assert!(model.create.is_none());
    let (model, _) = open(story());
    assert_eq!(picked(&model, "assignee"), copy::UNASSIGNED);
    assert_eq!(picked(&model, "labels"), "");
    assert_eq!(picked(&model, SPRINT), copy::BACKLOG);
}

#[test]
fn an_unreachable_sprint_read_shows_the_error_with_the_clearing_row_and_the_chosen_sprint() {
    let (mut model, _) = open(story());
    pick(&mut model, SPRINT, "", sprints(), "15");
    let read = open_list(&mut model, SPRINT).unwrap();
    answer(&mut model, read.serial, Err(JiraError::Unreachable));
    assert_eq!(
        list_of(&model).error.as_deref(),
        Some("Jira could not be reached.")
    );
    assert_eq!(labels_in(&model), [copy::BACKLOG, "Sprint 15"]);
    assert_eq!(picked(&model, SPRINT), "Sprint 15");
}

#[test]
fn a_filter_hiding_a_create_into_a_sprint_adds_the_hidden_sentence_after_the_sprint_toast() {
    let mut model = settled(&["A-1"]);
    send(
        &mut model,
        Intent::SetFilterText {
            text: "A-1".to_owned(),
        },
    );
    let (mut model, generation) = open_in(model, story());
    pick(&mut model, SPRINT, "", sprints(), "15");
    typed(&mut model, "Fix login", "");
    submit(&mut model);
    created(&mut model, generation, "A-9");
    assert_eq!(
        model.snapshot().message.unwrap().text,
        copy::created_in_sprint_hidden("A-9", "Sprint 15")
    );
}

#[test]
fn typing_into_a_failed_parent_or_sprint_list_drops_the_error_and_reads_again() {
    for (field, other) in [("parent", "CASE-3"), (SPRINT, "Sprint 15")] {
        let (mut model, _) = open(story());
        let read = open_list(&mut model, field).unwrap();
        answer(&mut model, read.serial, Err(JiraError::Unreachable));
        assert!(list_of(&model).error.is_some());
        let again = search(&mut model, other).unwrap();
        assert!(again.serial > read.serial);
        let list = list_of(&model);
        assert!(list.loading && list.error.is_none());
        let answer_with = if field == "parent" {
            epics()
        } else {
            sprints()
        };
        answered(&mut model, &again, answer_with);
        assert_eq!(search(&mut model, "zzz"), None);
        assert_eq!(list_of(&model).nothing.as_deref(), Some(copy::NO_MATCHES));
    }
}

#[test]
fn a_new_label_ticked_from_its_create_row_keeps_the_highlight_on_its_own_row() {
    let (mut model, _) = open(story());
    let read = open_list(&mut model, "labels").unwrap();
    answered(&mut model, &read, labels(&["bug"]));
    let read = search(&mut model, "Bug").unwrap();
    answered(&mut model, &read, labels(&["bug"]));
    choose_row(&mut model, NEW_LABEL_TOKEN);
    let highlighted: Vec<String> = list_of(&model)
        .rows
        .into_iter()
        .filter(|row| row.highlighted)
        .map(|row| row.label)
        .collect();
    assert_eq!(highlighted, ["Bug"]);
    send(&mut model, Intent::ChooseCreateListHighlight);
    assert_eq!(picked(&model, "labels"), "");
}
