use adf::DescriptionView;
use jira_api::{IssueDetail, IssueStatus, JiraError, StatusFields};
use serde_json::{Value, json};

use super::{detail, main, pane, settled};
use crate::app_model::{AppModel, Msg};
use crate::copy;
use crate::snapshot::{
    ContentControl, ContentView, Intent, PaneBody, PropertiesView, PropertyRow, Reading,
};
use crate::test_rows::status;

const CFT: &str = "com.atlassian.jira.plugin.system.customfieldtypes:";

fn text(value: &str) -> Reading {
    Reading::Text(value.to_owned())
}

fn field(name: &str, schema: &Value) -> Value {
    json!({"name": name, "schema": schema})
}

fn editmeta() -> Value {
    json!({
        "summary": field("Summary", &json!({"type": "string", "system": "summary"})),
        "labels": field("Labels", &json!({"type": "array", "items": "string", "system": "labels"})),
        "customfield_1": field("Ticket ref", &json!({"type": "string", "custom": format!("{CFT}textfield")})),
        "priority": field("Priority", &json!({"type": "priority", "system": "priority"})),
        "customfield_2": field("Go-live", &json!({"type": "date", "custom": format!("{CFT}datepicker")})),
        "customfield_3": field("Runbook", &json!({"type": "string", "custom": format!("{CFT}url")})),
        "customfield_4": field("Acceptance criteria", &json!({"type": "string", "custom": format!("{CFT}textarea")})),
        "customfield_5": field("Root cause", &json!({"type": "option-with-child", "custom": format!("{CFT}cascadingselect")})),
    })
}

fn read_of(values: &Value) -> IssueDetail {
    let mut base = detail("A-1", "Summary of A-1");
    base.fields.values = values.as_object().unwrap().clone();
    base.editmeta = serde_json::from_value(json!({ "fields": editmeta() })).unwrap();
    base
}

fn partly_filled() -> Value {
    json!({
        "priority": {"id": "2", "name": "High"},
        "labels": [],
        "customfield_1": "OPS-4412",
        "customfield_2": null,
        "customfield_3": "",
        "customfield_4": null,
        "customfield_5": null,
    })
}

fn open(key: &str) -> AppModel {
    let mut model = settled(&["A-1", "A-2"]);
    model.update(Msg::Intent(Intent::SelectIssue {
        key: key.to_owned(),
    }));
    model
}

fn answer(model: &mut AppModel, result: Result<IssueDetail, JiraError>) {
    let generation = model.pane.as_ref().unwrap().generation;
    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation,
        result,
    });
}

fn loaded(values: &Value) -> AppModel {
    let mut model = open("A-1");
    answer(&mut model, Ok(read_of(values)));
    model
}

fn shown(model: &AppModel) -> (PropertiesView, Vec<ContentView>) {
    match pane(model).body {
        PaneBody::Shown {
            properties,
            paragraphs,
            ..
        } => (properties, paragraphs),
        other => panic!("expected the loaded pane, got {other:?}"),
    }
}

fn names(rows: &[PropertyRow]) -> Vec<&str> {
    rows.iter().map(|row| row.name.as_str()).collect()
}

fn toggle(model: &mut AppModel) {
    let cmds = model.update(Msg::Intent(Intent::ToggleEmptyFields));
    assert!(cmds.is_empty());
}

#[test]
fn status_leads_and_the_leading_rows_show_their_empty_texts() {
    let model = loaded(&partly_filled());

    let (properties, _) = shown(&model);

    assert_eq!(
        names(&properties.rows)[..3],
        ["Status", "Priority", "Labels"]
    );
    assert_eq!(properties.rows[0].value, text("To Do"));
    assert_eq!(properties.rows[1].value, text("High"));
    assert_eq!(properties.rows[2].value, text(copy::NONE));
    assert!(properties.rows[..3].iter().all(|row| row.leading));
}

#[test]
fn the_populated_other_fields_follow_in_the_screens_order_and_empty_ones_are_hidden_and_counted() {
    let model = loaded(&partly_filled());

    let (properties, paragraphs) = shown(&model);

    assert_eq!(
        names(&properties.rows),
        ["Status", "Priority", "Labels", "Ticket ref"]
    );
    let line = properties.line.unwrap();
    assert_eq!(line.text, "4 empty fields");
    assert!(!line.revealed);
    assert_eq!(paragraphs, []);
}

#[test]
fn activating_the_line_lists_the_empty_fields_after_the_filled_ones_and_again_hides_them() {
    let mut model = loaded(&partly_filled());

    toggle(&mut model);
    let (revealed, paragraphs) = shown(&model);

    assert_eq!(
        names(&revealed.rows),
        [
            "Status",
            "Priority",
            "Labels",
            "Ticket ref",
            "Go-live",
            "Runbook",
            "Root cause"
        ]
    );
    assert_eq!(revealed.rows[4].value, text(copy::NONE));
    assert!(revealed.rows[6].locked);
    assert!(!revealed.rows[4].locked);
    assert_eq!(revealed.line.unwrap().text, copy::HIDE_EMPTY_FIELDS);
    let [criteria] = paragraphs.as_slice() else {
        panic!("expected the criteria block alone, got {paragraphs:?}");
    };
    assert_eq!(criteria.field, "customfield_4");
    assert_eq!(criteria.name, "Acceptance criteria");
    assert_eq!(criteria.view, DescriptionView::Empty);
    assert_eq!(criteria.empty_text, copy::EMPTY_PARAGRAPH);
    assert_eq!(criteria.control, ContentControl::Add);

    toggle(&mut model);
    let (collapsed, paragraphs) = shown(&model);

    assert_eq!(names(&collapsed.rows).len(), 4);
    assert_eq!(collapsed.line.unwrap().text, "4 empty fields");
    assert_eq!(paragraphs, []);
}

#[test]
fn one_empty_field_reads_in_the_singular() {
    let mut values = partly_filled();
    values["customfield_2"] = json!("2026-11-27");
    values["customfield_3"] = json!("https://a.test");
    values["customfield_4"] = json!({"type": "doc", "version": 1, "content": [
        {"type": "paragraph", "content": [{"type": "text", "text": "Done when it ships"}]}]});

    let model = loaded(&values);

    let (properties, paragraphs) = shown(&model);
    assert_eq!(properties.line.unwrap().text, "1 empty field");
    assert_eq!(
        paragraphs[0].view,
        adf::to_view(Some(&values["customfield_4"]))
    );
    assert_eq!(paragraphs[0].control, ContentControl::Edit);
}

#[test]
fn with_every_field_populated_there_is_no_line_and_toggling_changes_nothing() {
    let mut values = partly_filled();
    values["labels"] = json!(["a"]);
    values["customfield_2"] = json!("2026-11-27");
    values["customfield_3"] = json!("https://a.test");
    values["customfield_4"] = json!("text");
    values["customfield_5"] = json!({"value": "Backend", "child": {"value": "Database"}});
    let mut model = loaded(&values);
    let before = shown(&model);

    toggle(&mut model);

    assert_eq!(before.0.line, None);
    assert_eq!(shown(&model), before);
    assert_eq!(
        before.0.rows.last().unwrap().value,
        text("Backend > Database")
    );
}

#[test]
fn a_toggle_with_no_pane_a_loading_pane_or_a_failed_pane_changes_nothing() {
    let mut none = settled(&["A-1"]);
    toggle(&mut none);
    assert!(main(&none).pane.is_none());

    let mut loading = open("A-1");
    toggle(&mut loading);
    assert!(matches!(pane(&loading).body, PaneBody::Loading));
    assert!(!loading.pane.as_ref().unwrap().reveal);

    let mut failed = open("A-1");
    answer(&mut failed, Err(JiraError::Unreachable));
    toggle(&mut failed);
    assert!(matches!(pane(&failed).body, PaneBody::Failed(_)));
    assert!(!failed.pane.as_ref().unwrap().reveal);
}

#[test]
fn a_loading_or_failed_pane_holds_no_properties() {
    let mut model = open("A-1");
    assert!(matches!(pane(&model).body, PaneBody::Loading));

    answer(&mut model, Err(JiraError::status(404, Vec::new())));

    assert!(matches!(pane(&model).body, PaneBody::Failed(_)));
}

#[test]
fn an_answer_for_an_older_generation_never_draws_its_screen() {
    let mut model = open("A-1");
    let stale = model.pane.as_ref().unwrap().generation;
    model.update(Msg::Intent(Intent::SelectIssue {
        key: "A-2".to_owned(),
    }));

    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation: stale,
        result: Ok(read_of(&partly_filled())),
    });

    assert!(matches!(pane(&model).body, PaneBody::Loading));
    assert_eq!(pane(&model).key, "A-2");
}

#[test]
fn moving_to_another_issue_closing_and_trying_again_start_collapsed() {
    let mut model = loaded(&partly_filled());
    toggle(&mut model);

    model.update(Msg::Intent(Intent::SelectIssue {
        key: "A-2".to_owned(),
    }));
    assert!(matches!(pane(&model).body, PaneBody::Loading));
    answer(&mut model, Ok(read_of(&partly_filled())));
    assert!(!shown(&model).0.line.unwrap().revealed);

    toggle(&mut model);
    model.update(Msg::Intent(Intent::ClosePane));
    model.update(Msg::Intent(Intent::SelectIssue {
        key: "A-2".to_owned(),
    }));
    answer(&mut model, Ok(read_of(&partly_filled())));
    assert!(!shown(&model).0.line.unwrap().revealed);

    answer(&mut model, Err(JiraError::Unreachable));
    toggle(&mut model);
    model.update(Msg::Intent(Intent::RetryIssue));
    assert!(matches!(pane(&model).body, PaneBody::Loading));
    answer(&mut model, Ok(read_of(&partly_filled())));
    assert!(!shown(&model).0.line.unwrap().revealed);
}

#[test]
fn the_status_row_takes_the_status_the_read_holds() {
    let mut model = open("A-1");
    let mut read = read_of(&partly_filled());
    read.fields.status = crate::test_rows::status("In Review");

    answer(&mut model, Ok(read));

    assert_eq!(shown(&model).0.rows[0].value, text("In Review"));
}

fn confirm_status(model: &mut AppModel, name: &str) {
    model.update(Msg::StatusRead {
        epoch: model.epoch,
        key: "A-1".to_owned(),
        result: Ok(IssueStatus {
            key: "A-1".to_owned(),
            fields: StatusFields {
                status: status(name),
                updated: String::new(),
            },
        }),
    });
}

#[test]
fn a_status_confirmed_while_the_read_is_pending_is_not_undone_by_that_read() {
    let mut model = open("A-1");
    confirm_status(&mut model, "Done");

    answer(&mut model, Ok(read_of(&partly_filled())));

    assert_eq!(shown(&model).0.rows[0].value, text("Done"));
    assert_eq!(model.pane.as_ref().unwrap().status.name, "Done");
}

#[test]
fn a_read_issued_after_the_confirmation_sets_the_status_again() {
    let mut model = open("A-1");
    confirm_status(&mut model, "Done");
    answer(&mut model, Err(JiraError::status(503, Vec::new())));
    model.update(Msg::Intent(Intent::RetryIssue));

    answer(&mut model, Ok(read_of(&partly_filled())));

    assert_eq!(shown(&model).0.rows[0].value, text("To Do"));
}
