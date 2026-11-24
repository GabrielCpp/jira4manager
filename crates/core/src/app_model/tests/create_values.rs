use jira_api::{CreateField, JiraError};
use serde_json::json;

use super::create::{
    answer_landing, answer_screen, answer_types, board, created, creates, fail_with, generation,
    press, read_of, refused, sent_create, submit, typed, types, view,
};
use super::{flow, main, settled};
use crate::app_model::AppModel;
use crate::snapshot::{CreateView, FieldControl, FieldRow, Intent};
use crate::test_rows::{choice_field, create_field, scalar_field};

const PRIORITIES: [(&str, &str); 3] = [("1", "Highest"), ("2", "High"), ("3", "Medium")];
const SEVERITIES: [(&str, &str); 3] = [
    ("11", "S1 Critical"),
    ("12", "S2 Major"),
    ("13", "S3 Minor"),
];
const REGIONS: [(&str, &str); 3] = [("21", "EMEA"), ("22", "APAC"), ("23", "Nordics")];
const ESCALATIONS: [(&str, &str); 3] = [("31", "Routine"), ("32", "Urgent"), ("33", "Critical")];

fn priority(default: Option<&str>) -> CreateField {
    choice_field(
        "priority",
        "Priority",
        false,
        "",
        "priority",
        &PRIORITIES,
        default,
    )
}

fn severity(required: bool) -> CreateField {
    choice_field(
        "customfield_10005",
        "Severity",
        required,
        "select",
        "option",
        &SEVERITIES,
        None,
    )
}

fn regions() -> CreateField {
    choice_field(
        "customfield_10011",
        "Regions",
        false,
        "multiselect",
        "array",
        &REGIONS,
        None,
    )
}

fn escalation(required: bool, default: Option<&str>) -> CreateField {
    choice_field(
        "customfield_10012",
        "Escalation",
        required,
        "radiobuttons",
        "option",
        &ESCALATIONS,
        default,
    )
}

fn browsers() -> CreateField {
    choice_field(
        "customfield_10006",
        "Browsers",
        false,
        "multicheckboxes",
        "array",
        &[("41", "Chrome"), ("42", "Safari")],
        None,
    )
}

fn points() -> CreateField {
    scalar_field("customfield_10004", "Story Points", "float", "number")
}

fn due() -> CreateField {
    scalar_field("duedate", "Due date", "datepicker", "date")
}

fn ticket() -> CreateField {
    scalar_field("customfield_10014", "Ticket ref", "textfield", "string")
}

fn runbook() -> CreateField {
    scalar_field("customfield_10015", "Runbook", "url", "string")
}

fn criteria() -> CreateField {
    scalar_field(
        "customfield_10007",
        "Acceptance criteria",
        "textarea",
        "string",
    )
}

fn root_cause() -> CreateField {
    scalar_field(
        "customfield_10008",
        "Root cause",
        "cascadingselect",
        "option-with-child",
    )
}

fn assignee() -> CreateField {
    let mut field = create_field("assignee", "Assignee", false);
    field.schema.kind = Some("user".to_owned());
    field
}

fn lead() -> Vec<CreateField> {
    vec![
        create_field("summary", "Summary", true),
        create_field("issuetype", "Issue Type", true),
        create_field("project", "Project", true),
        create_field("description", "Description", false),
    ]
}

fn screen(fields: Vec<CreateField>) -> Vec<CreateField> {
    let mut all = lead();
    all.extend(fields);
    all
}

fn full() -> Vec<CreateField> {
    screen(vec![
        priority(Some("3")),
        severity(false),
        regions(),
        browsers(),
        escalation(false, Some("31")),
        points(),
        due(),
        ticket(),
        runbook(),
        criteria(),
        root_cause(),
        assignee(),
    ])
}

fn open(fields: Vec<CreateField>) -> (AppModel, u64) {
    let mut model = settled(&["A-1"]);
    let generation = generation(&press(&mut model, Intent::OpenCreate));
    let (_, read) = read_of(&answer_types(&mut model, generation, types()));
    answer_screen(&mut model, generation, read, fields);
    answer_landing(&mut model, generation, Ok(board("scrum")), Ok(flow()));
    (model, generation)
}

fn switch(model: &mut AppModel, generation: u64, id: &str, fields: Vec<CreateField>) {
    let (_, read) = read_of(&press(
        model,
        Intent::ChooseCreateType { id: id.to_owned() },
    ));
    answer_screen(model, generation, read, fields);
}

fn row(model: &AppModel, id: &str) -> FieldRow {
    view(model)
        .fields
        .unwrap()
        .rows
        .into_iter()
        .find(|row| row.id == id)
        .unwrap()
}

fn text(model: &mut AppModel, id: &str, value: &str) {
    press(
        model,
        Intent::SetCreateFieldText {
            id: id.to_owned(),
            text: value.to_owned(),
        },
    );
}

fn choose(model: &mut AppModel, id: &str, option: Option<&str>) {
    press(
        model,
        Intent::ChooseCreateOption {
            id: id.to_owned(),
            option: option.map(str::to_owned),
        },
    );
}

fn toggle(model: &mut AppModel, id: &str, option: &str) {
    press(
        model,
        Intent::ToggleCreateOption {
            id: id.to_owned(),
            option: option.to_owned(),
        },
    );
}

fn open_list(model: &mut AppModel, id: &str) {
    press(model, Intent::OpenCreateList { id: id.to_owned() });
}

fn search(model: &mut AppModel, text: &str) {
    press(
        model,
        Intent::SetCreateListSearch {
            text: text.to_owned(),
        },
    );
}

fn picker_text(model: &AppModel, id: &str) -> String {
    match row(model, id).control {
        FieldControl::Picker { text, .. } => text,
        other => panic!("not a picker: {other:?}"),
    }
}

fn line_text(model: &AppModel, id: &str) -> String {
    match row(model, id).control {
        FieldControl::Line { text, .. } | FieldControl::Paragraph { text } => text,
        other => panic!("not a text control: {other:?}"),
    }
}

fn highlighted(view: &CreateView) -> Option<String> {
    view.list
        .as_ref()?
        .rows
        .iter()
        .find(|row| row.highlighted)
        .map(|row| row.label.clone())
}

fn list_labels(view: &CreateView) -> Vec<String> {
    view.list
        .as_ref()
        .map(|list| list.rows.iter().map(|row| row.label.clone()).collect())
        .unwrap_or_default()
}

fn sent(model: &mut AppModel) -> Vec<(String, serde_json::Value)> {
    typed(model, "Fix login", "");
    let cmds = submit(model);
    sent_create(&cmds).values.clone()
}

#[test]
fn each_kind_draws_its_control_and_a_sibling_row_stays_bare() {
    let (model, _) = open(full());
    let kinds: Vec<(String, &str)> = view(&model)
        .fields
        .unwrap()
        .rows
        .iter()
        .map(|row| {
            let kind = match &row.control {
                FieldControl::Picker { multi: false, .. } => "picker",
                FieldControl::Picker { multi: true, .. } => "multi",
                FieldControl::Radio(_) => "radio",
                FieldControl::Checkbox(_) => "checkbox",
                FieldControl::Line { .. } => "line",
                FieldControl::Paragraph { .. } => "paragraph",
                FieldControl::Locked => "locked",
                FieldControl::Bare => "bare",
            };
            (row.name.clone(), kind)
        })
        .collect();
    assert_eq!(
        kinds,
        [
            ("Priority".to_owned(), "picker"),
            ("Severity".to_owned(), "picker"),
            ("Regions".to_owned(), "multi"),
            ("Browsers".to_owned(), "checkbox"),
            ("Escalation".to_owned(), "radio"),
            ("Story Points".to_owned(), "line"),
            ("Due date".to_owned(), "line"),
            ("Ticket ref".to_owned(), "line"),
            ("Runbook".to_owned(), "line"),
            ("Acceptance criteria".to_owned(), "paragraph"),
            ("Root cause".to_owned(), "locked"),
            ("Assignee".to_owned(), "bare"),
        ]
    );
}

#[test]
fn an_unseen_custom_field_of_a_supported_kind_gets_the_same_control_and_value() {
    let blast = choice_field(
        "customfield_19999",
        "Blast radius",
        false,
        "select",
        "option",
        &[("51", "Local"), ("52", "Global")],
        None,
    );
    let (mut model, _) = open(screen(vec![blast]));
    choose(&mut model, "customfield_19999", Some("52"));
    assert_eq!(picker_text(&model, "customfield_19999"), "Global");
    assert_eq!(
        sent(&mut model),
        [("customfield_19999".to_owned(), json!({"value": "Global"}))]
    );
}

#[test]
fn defaults_start_chosen_and_are_sent_while_a_screen_without_one_starts_empty() {
    let (mut model, _) = open(full());
    assert_eq!(picker_text(&model, "priority"), "Medium");
    assert_eq!(picker_text(&model, "customfield_10005"), "None");
    let values = sent(&mut model);
    assert_eq!(
        values,
        [
            ("priority".to_owned(), json!({"id": "3"})),
            ("customfield_10012".to_owned(), json!({"value": "Routine"})),
        ]
    );
    let (mut bare, _) = open(screen(vec![priority(None), escalation(true, None)]));
    assert_eq!(picker_text(&bare, "priority"), "None");
    let FieldControl::Radio(options) = row(&bare, "customfield_10012").control else {
        panic!("not a radio");
    };
    assert!(options.iter().all(|option| !option.chosen), "{options:?}");
    assert_eq!(sent(&mut bare), vec![]);
}

#[test]
fn a_filled_form_sends_each_kind_in_the_shape_jira_takes_in_the_screens_order() {
    let (mut model, _) = open(full());
    choose(&mut model, "priority", Some("2"));
    choose(&mut model, "customfield_10005", Some("13"));
    toggle(&mut model, "customfield_10011", "23");
    toggle(&mut model, "customfield_10011", "21");
    toggle(&mut model, "customfield_10006", "42");
    choose(&mut model, "customfield_10012", Some("32"));
    text(&mut model, "customfield_10004", " -7 ");
    text(&mut model, "duedate", " 2026-12-01 ");
    text(&mut model, "customfield_10014", "OPS-4412");
    text(
        &mut model,
        "customfield_10015",
        "https://wiki.example.com/r",
    );
    text(&mut model, "customfield_10007", "# Plan\n\n- one\n- two");
    let values = sent(&mut model);
    let ids: Vec<&str> = values.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "priority",
            "customfield_10005",
            "customfield_10011",
            "customfield_10006",
            "customfield_10012",
            "customfield_10004",
            "duedate",
            "customfield_10014",
            "customfield_10015",
            "customfield_10007",
        ]
    );
    assert_eq!(values[0].1, json!({"id": "2"}));
    assert_eq!(values[1].1, json!({"value": "S3 Minor"}));
    assert_eq!(
        values[2].1,
        json!([{"value": "EMEA"}, {"value": "Nordics"}])
    );
    assert_eq!(values[3].1, json!([{"value": "Safari"}]));
    assert_eq!(values[4].1, json!({"value": "Urgent"}));
    assert_eq!(values[5].1, json!(-7));
    assert_eq!(values[6].1, json!("2026-12-01"));
    assert_eq!(values[7].1, json!("OPS-4412"));
    assert_eq!(values[8].1, json!("https://wiki.example.com/r"));
    assert_eq!(values[9].1["content"][0]["type"], "heading");
}

#[test]
fn a_locked_and_a_sibling_field_send_nothing_and_a_choice_never_takes_a_foreign_option() {
    let (mut model, _) = open(full());
    text(&mut model, "customfield_10008", "x");
    text(&mut model, "assignee", "x");
    choose(&mut model, "priority", Some("999"));
    toggle(&mut model, "customfield_10011", "999");
    assert_eq!(picker_text(&model, "priority"), "Medium");
    assert_eq!(picker_text(&model, "customfield_10011"), "");
    let ids: Vec<String> = sent(&mut model).into_iter().map(|(id, _)| id).collect();
    assert_eq!(ids, ["priority", "customfield_10012"]);
}

#[test]
fn empty_none_blank_and_spaces_only_values_are_left_out() {
    let (mut model, _) = open(full());
    choose(&mut model, "priority", None);
    choose(&mut model, "customfield_10012", None);
    text(&mut model, "customfield_10004", "   ");
    text(&mut model, "duedate", "");
    text(&mut model, "customfield_10014", "  ");
    text(&mut model, "customfield_10015", " ");
    text(&mut model, "customfield_10007", " \n ");
    toggle(&mut model, "customfield_10011", "21");
    toggle(&mut model, "customfield_10011", "21");
    assert_eq!(sent(&mut model), vec![]);
}

#[test]
fn none_is_offered_only_for_a_field_that_is_not_required_and_never_for_a_set() {
    let (mut model, _) = open(screen(vec![
        priority(Some("3")),
        severity(true),
        escalation(true, None),
        regions(),
    ]));
    choose(&mut model, "customfield_10005", Some("12"));
    choose(&mut model, "customfield_10005", None);
    assert_eq!(picker_text(&model, "customfield_10005"), "S2 Major");
    choose(&mut model, "customfield_10012", Some("33"));
    choose(&mut model, "customfield_10012", None);
    let FieldControl::Radio(options) = row(&model, "customfield_10012").control else {
        panic!("not a radio");
    };
    assert_eq!(options.len(), 3, "a required radio offers no None");
    assert!(
        options
            .iter()
            .any(|option| option.label == "Critical" && option.chosen)
    );
    open_list(&mut model, "customfield_10005");
    assert_eq!(
        list_labels(&view(&model)),
        ["S1 Critical", "S2 Major", "S3 Minor"]
    );
    open_list(&mut model, "priority");
    assert_eq!(list_labels(&view(&model))[0], "None");
    open_list(&mut model, "customfield_10011");
    assert_eq!(list_labels(&view(&model)), ["EMEA", "APAC", "Nordics"]);
}

#[test]
fn a_radio_that_is_not_required_starts_at_none_and_choosing_one_clears_the_others() {
    let (mut model, _) = open(screen(vec![escalation(false, None)]));
    let chosen = |model: &AppModel| -> Vec<String> {
        let FieldControl::Radio(options) = row(model, "customfield_10012").control else {
            panic!("not a radio");
        };
        options
            .into_iter()
            .filter(|option| option.chosen)
            .map(|option| option.label)
            .collect()
    };
    assert_eq!(chosen(&model), ["None"]);
    choose(&mut model, "customfield_10012", Some("31"));
    assert_eq!(chosen(&model), ["Routine"]);
    choose(&mut model, "customfield_10012", Some("32"));
    assert_eq!(chosen(&model), ["Urgent"]);
    choose(&mut model, "customfield_10012", Some("none"));
    assert_eq!(chosen(&model), ["None"]);
}

#[test]
fn a_checkbox_set_checks_only_the_box_chosen() {
    let (mut model, _) = open(screen(vec![browsers()]));
    toggle(&mut model, "customfield_10006", "41");
    let FieldControl::Checkbox(options) = row(&model, "customfield_10006").control else {
        panic!("not a checkbox");
    };
    let chosen: Vec<&str> = options
        .iter()
        .filter(|option| option.chosen)
        .map(|option| option.label.as_str())
        .collect();
    assert_eq!(chosen, ["Chrome"]);
}

#[test]
fn a_list_opens_on_the_current_value_narrows_by_part_of_a_value_and_chooses_the_highlight() {
    let (mut model, _) = open(full());
    open_list(&mut model, "priority");
    let opened = view(&model);
    assert_eq!(highlighted(&opened).as_deref(), Some("Medium"));
    assert_eq!(list_labels(&opened), ["None", "Highest", "High", "Medium"]);
    search(&mut model, "HIG");
    assert_eq!(list_labels(&view(&model)), ["Highest", "High"]);
    assert_eq!(highlighted(&view(&model)).as_deref(), Some("Highest"));
    press(&mut model, Intent::MoveCreateListHighlight { down: true });
    press(&mut model, Intent::MoveCreateListHighlight { down: true });
    assert_eq!(highlighted(&view(&model)).as_deref(), Some("High"));
    press(&mut model, Intent::MoveCreateListHighlight { down: false });
    press(&mut model, Intent::MoveCreateListHighlight { down: false });
    assert_eq!(highlighted(&view(&model)).as_deref(), Some("Highest"));
    press(&mut model, Intent::MoveCreateListHighlight { down: true });
    press(&mut model, Intent::ChooseCreateListHighlight);
    assert!(view(&model).list.is_none());
    assert_eq!(picker_text(&model, "priority"), "High");
}

#[test]
fn a_cleared_priority_opens_on_none_and_a_field_with_no_value_on_its_first_row() {
    let (mut model, _) = open(full());
    choose(&mut model, "priority", None);
    open_list(&mut model, "priority");
    assert_eq!(highlighted(&view(&model)).as_deref(), Some("None"));
    open_list(&mut model, "customfield_10005");
    assert_eq!(highlighted(&view(&model)).as_deref(), Some("None"));
    let (mut required, _) = open(screen(vec![severity(true)]));
    open_list(&mut required, "customfield_10005");
    assert_eq!(
        highlighted(&view(&required)).as_deref(),
        Some("S1 Critical")
    );
}

#[test]
fn no_match_shows_no_matches_and_enter_chooses_nothing_and_a_none_row_needs_an_empty_search() {
    let (mut model, _) = open(full());
    open_list(&mut model, "priority");
    search(&mut model, "zzz");
    let none = view(&model);
    assert_eq!(
        none.list.as_ref().unwrap().nothing.as_deref(),
        Some("No matches")
    );
    press(&mut model, Intent::ChooseCreateListHighlight);
    assert!(view(&model).list.is_some());
    assert_eq!(picker_text(&model, "priority"), "Medium");
    search(&mut model, "none");
    assert_eq!(list_labels(&view(&model)), Vec::<String>::new());
    search(&mut model, "");
    assert_eq!(list_labels(&view(&model))[0], "None");
    let empty = choice_field(
        "customfield_10005",
        "Severity",
        false,
        "select",
        "option",
        &[],
        None,
    );
    let (mut bare, _) = open(screen(vec![empty]));
    open_list(&mut bare, "customfield_10005");
    assert_eq!(list_labels(&view(&bare)), ["None"]);
}

#[test]
fn a_multi_list_ticks_under_the_highlight_stays_open_and_shows_every_tick() {
    let (mut model, _) = open(full());
    open_list(&mut model, "customfield_10011");
    press(&mut model, Intent::ChooseCreateListHighlight);
    press(
        &mut model,
        Intent::ChooseCreateListRow {
            token: "23".to_owned(),
        },
    );
    assert!(view(&model).list.is_some());
    assert_eq!(picker_text(&model, "customfield_10011"), "EMEA, Nordics");
    press(
        &mut model,
        Intent::ChooseCreateListRow {
            token: "21".to_owned(),
        },
    );
    assert_eq!(picker_text(&model, "customfield_10011"), "Nordics");
    let ticked: Vec<bool> = view(&model)
        .list
        .unwrap()
        .rows
        .iter()
        .map(|row| row.chosen)
        .collect();
    assert_eq!(ticked, [false, false, true]);
}

#[test]
fn only_one_list_is_open_and_a_close_leaves_the_values() {
    let (mut model, _) = open(full());
    open_list(&mut model, "priority");
    open_list(&mut model, "customfield_10005");
    assert_eq!(view(&model).list.unwrap().field, "customfield_10005");
    press(&mut model, Intent::CloseCreateList);
    assert!(view(&model).list.is_none());
    assert_eq!(picker_text(&model, "priority"), "Medium");
}

#[test]
fn a_list_refuses_to_open_for_a_radio_a_line_or_a_locked_field() {
    let (mut model, _) = open(full());
    for id in [
        "customfield_10012",
        "customfield_10004",
        "customfield_10008",
        "assignee",
    ] {
        open_list(&mut model, id);
        assert!(view(&model).list.is_none(), "{id}");
    }
}

#[test]
fn a_create_closes_the_list_and_the_dialog_takes_no_change_while_it_is_in_flight() {
    let (mut model, generation) = open(full());
    text(&mut model, "customfield_10004", "8");
    open_list(&mut model, "priority");
    typed(&mut model, "Fix login", "Steps");
    let cmds = submit(&mut model);
    assert_eq!(creates(&cmds), 1);
    assert!(view(&model).list.is_none());
    let seen = sent_create(&cmds).clone();
    typed(&mut model, "Other", "Other");
    text(&mut model, "customfield_10004", "9");
    choose(&mut model, "priority", Some("1"));
    toggle(&mut model, "customfield_10011", "21");
    open_list(&mut model, "priority");
    assert!(view(&model).list.is_none());
    assert_eq!(line_text(&model, "customfield_10004"), "8");
    assert_eq!(picker_text(&model, "priority"), "Medium");
    assert!(press(&mut model, Intent::ChooseCreateType { id: "2".to_owned() }).is_empty());
    refused(
        &mut model,
        generation,
        JiraError::Status {
            code: 400,
            messages: vec!["no".to_owned()],
            fields: Vec::new(),
        },
    );
    text(&mut model, "customfield_10004", "9");
    assert_eq!(line_text(&model, "customfield_10004"), "9");
    text(&mut model, "customfield_10004", "8");
    let again = submit(&mut model);
    assert_eq!(*sent_create(&again), seen);
}

#[test]
fn an_invalid_number_and_date_mark_every_field_at_once_and_send_nothing() {
    let (mut model, _) = open(full());
    text(&mut model, "customfield_10004", "1e5");
    text(&mut model, "duedate", "2023-02-29");
    text(&mut model, "customfield_10014", "anything");
    typed(&mut model, "Fix login", "");
    let cmds = submit(&mut model);
    assert_eq!(creates(&cmds), 0);
    let shown = view(&model);
    assert_eq!(shown.error, None);
    assert_eq!(shown.mark, None);
    assert_eq!(
        row(&model, "customfield_10004").mark.as_deref(),
        Some("Story Points must be a number")
    );
    assert_eq!(
        row(&model, "duedate").mark.as_deref(),
        Some("Due date must be a date as YYYY-MM-DD")
    );
    assert_eq!(row(&model, "customfield_10014").mark, None);
    assert_eq!(shown.focus, Some((1, "customfield_10004".to_owned())));
}

#[test]
fn a_blank_summary_marks_beside_the_field_marks_and_takes_the_focus() {
    let (mut model, _) = open(full());
    text(&mut model, "customfield_10004", "NaN");
    let cmds = submit(&mut model);
    assert_eq!(creates(&cmds), 0);
    let shown = view(&model);
    assert!(shown.mark.is_some());
    assert!(row(&model, "customfield_10004").mark.is_some());
    assert_eq!(shown.focus, Some((1, "summary".to_owned())));
}

#[test]
fn the_number_and_date_tables_are_checked_only_on_create() {
    let (mut model, _) = open(full());
    for bad in [
        "1e5", "1,5", "1 000", "+5", ".5", "5.", "NaN", "0x10", "-", "1.2.3",
    ] {
        text(&mut model, "customfield_10004", bad);
        assert_eq!(row(&model, "customfield_10004").mark, None, "typing {bad}");
        typed(&mut model, "Fix", "");
        assert_eq!(creates(&submit(&mut model)), 0, "{bad}");
    }
    for good in ["42", "-7", "0.5", "  3.25  ", "0", "1000000", "007"] {
        text(&mut model, "customfield_10004", good);
        typed(&mut model, "Fix", "");
        let cmds = submit(&mut model);
        assert_eq!(creates(&cmds), 1, "{good}");
        press(&mut model, Intent::CloseCreate);
        let (next, _) = open(full());
        model = next;
    }
    for bad in ["2023-02-29", "2026-13-01", "12/01/2026", "20261201"] {
        text(&mut model, "duedate", bad);
        typed(&mut model, "Fix", "");
        assert_eq!(creates(&submit(&mut model)), 0, "{bad}");
    }
    text(&mut model, "duedate", "  2024-02-29 ");
    typed(&mut model, "Fix", "");
    let cmds = submit(&mut model);
    assert_eq!(
        sent_create(&cmds)
            .values
            .iter()
            .find(|(id, _)| id == "duedate")
            .unwrap()
            .1,
        json!("2024-02-29")
    );
}

#[test]
fn a_mark_goes_away_on_an_edit_of_that_field_and_on_any_switch() {
    let (mut model, generation) = open(full());
    text(&mut model, "customfield_10004", "x");
    text(&mut model, "duedate", "y");
    typed(&mut model, "Fix", "");
    submit(&mut model);
    text(&mut model, "customfield_10004", "5");
    assert_eq!(row(&model, "customfield_10004").mark, None);
    assert!(row(&model, "duedate").mark.is_some());
    let (_, read) = read_of(&press(
        &mut model,
        Intent::ChooseCreateType { id: "2".to_owned() },
    ));
    assert_eq!(view(&model).fields.map(|list| list.rows.len()), None);
    answer_screen(&mut model, generation, read, full());
    assert_eq!(row(&model, "duedate").mark, None);
    assert_eq!(creates(&submit(&mut model)), 0);
    assert!(row(&model, "duedate").mark.is_some());
}

#[test]
fn a_switch_keeps_what_the_new_screen_holds_removes_the_rest_and_forgets_it() {
    let task = screen(vec![
        priority(Some("3")),
        regions(),
        escalation(false, Some("31")),
        due(),
    ]);
    let story = screen(vec![priority(Some("2")), escalation(true, None), due()]);
    let (mut model, generation) = open(task.clone());
    toggle(&mut model, "customfield_10011", "22");
    choose(&mut model, "priority", None);
    text(&mut model, "duedate", "2026-12-01");
    switch(&mut model, generation, "2", story);
    assert_eq!(picker_text(&model, "priority"), "None");
    assert_eq!(line_text(&model, "duedate"), "2026-12-01");
    let FieldControl::Radio(options) = row(&model, "customfield_10012").control else {
        panic!("not a radio");
    };
    assert!(options.iter().all(|option| !option.chosen));
    switch(&mut model, generation, "1", task);
    assert_eq!(picker_text(&model, "customfield_10011"), "");
    let FieldControl::Radio(options) = row(&model, "customfield_10012").control else {
        panic!("not a radio");
    };
    assert!(
        options
            .iter()
            .any(|option| option.label == "Routine" && option.chosen)
    );
}

#[test]
fn an_untouched_field_takes_the_default_of_the_screen_that_answers() {
    let (mut model, generation) = open(screen(vec![priority(Some("3"))]));
    switch(
        &mut model,
        generation,
        "2",
        screen(vec![priority(Some("1"))]),
    );
    assert_eq!(picker_text(&model, "priority"), "Highest");
    choose(&mut model, "priority", Some("2"));
    switch(
        &mut model,
        generation,
        "1",
        screen(vec![priority(Some("3"))]),
    );
    assert_eq!(picker_text(&model, "priority"), "High");
}

#[test]
fn a_kept_choice_the_new_screen_does_not_offer_is_removed_and_a_set_loses_only_those() {
    let narrow = choice_field(
        "customfield_10011",
        "Regions",
        false,
        "multiselect",
        "array",
        &[("21", "EMEA")],
        None,
    );
    let other = choice_field(
        "customfield_10005",
        "Severity",
        false,
        "select",
        "option",
        &[("11", "S1 Critical")],
        None,
    );
    let (mut model, generation) = open(screen(vec![severity(false), regions()]));
    choose(&mut model, "customfield_10005", Some("13"));
    toggle(&mut model, "customfield_10011", "21");
    toggle(&mut model, "customfield_10011", "23");
    switch(&mut model, generation, "2", screen(vec![other, narrow]));
    assert_eq!(picker_text(&model, "customfield_10005"), "None");
    assert_eq!(picker_text(&model, "customfield_10011"), "EMEA");
}

#[test]
fn nothing_is_removed_while_a_screen_loads_or_after_its_read_failed() {
    let (mut model, generation) = open(full());
    text(&mut model, "customfield_10004", "8");
    let (_, read) = read_of(&press(
        &mut model,
        Intent::ChooseCreateType { id: "2".to_owned() },
    ));
    assert!(view(&model).fields.is_none());
    typed(&mut model, "Fix", "");
    assert_eq!(creates(&submit(&mut model)), 0);
    fail_with(
        &mut model,
        generation,
        read,
        JiraError::Status {
            code: 500,
            messages: vec!["Boom".to_owned()],
            fields: Vec::new(),
        },
    );
    assert_eq!(creates(&submit(&mut model)), 0);
    switch(&mut model, generation, "1", full());
    assert_eq!(line_text(&model, "customfield_10004"), "8");
}

#[test]
fn a_refusal_keeps_every_value_and_the_next_press_sends_the_same_body_once() {
    let (mut model, generation) = open(full());
    choose(&mut model, "customfield_10005", Some("12"));
    text(&mut model, "customfield_10004", "3");
    typed(&mut model, "Fix login", "");
    let first = sent_create(&submit(&mut model)).clone();
    refused(
        &mut model,
        generation,
        JiraError::Status {
            code: 400,
            messages: vec!["no".to_owned()],
            fields: Vec::new(),
        },
    );
    assert_eq!(picker_text(&model, "customfield_10005"), "S2 Major");
    assert_eq!(line_text(&model, "customfield_10004"), "3");
    let cmds = submit(&mut model);
    assert_eq!(creates(&cmds), 1);
    assert_eq!(*sent_create(&cmds), first);
}

#[test]
fn a_paragraph_with_a_table_is_sent_as_its_literal_text() {
    let (mut model, _) = open(screen(vec![criteria()]));
    text(
        &mut model,
        "customfield_10007",
        "| a | b |\n|---|---|\n| 1 | 2 |",
    );
    let values = sent(&mut model);
    assert_eq!(values[0].1["content"][0]["type"], "paragraph");
    assert!(values[0].1.to_string().contains("| a | b |"));
}

#[test]
fn the_new_row_shows_the_priority_the_create_sent_or_none() {
    let (mut model, generation) = open(full());
    choose(&mut model, "priority", Some("2"));
    typed(&mut model, "Fix login", "");
    submit(&mut model);
    created(&mut model, generation, "A-9");
    let row = model.last_created.clone().unwrap();
    assert_eq!(
        row.fields.priority.map(|priority| priority.name),
        Some("High".to_owned())
    );
    let (mut bare, generation) = open(screen(vec![priority(None)]));
    typed(&mut bare, "Fix login", "");
    submit(&mut bare);
    created(&mut bare, generation, "A-10");
    assert!(bare.last_created.clone().unwrap().fields.priority.is_none());
}

#[test]
fn the_create_sends_no_field_the_chosen_screen_lacks() {
    let (mut model, generation) = open(full());
    toggle(&mut model, "customfield_10011", "21");
    switch(
        &mut model,
        generation,
        "2",
        screen(vec![priority(Some("3"))]),
    );
    let ids: Vec<String> = sent(&mut model).into_iter().map(|(id, _)| id).collect();
    assert_eq!(ids, ["priority"]);
}

#[test]
fn closing_and_opening_again_starts_every_field_at_jiras_default() {
    let (mut model, _) = open(full());
    text(&mut model, "customfield_10004", "8");
    choose(&mut model, "priority", Some("1"));
    press(&mut model, Intent::CloseCreate);
    assert!(main(&model).create.is_none());
    let (again, _) = open(full());
    assert_eq!(picker_text(&again, "priority"), "Medium");
    assert_eq!(line_text(&again, "customfield_10004"), "");
}
