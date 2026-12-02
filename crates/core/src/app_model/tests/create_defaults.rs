use serde_json::json;

use super::create::{creates, field_row, sent_create, submit, typed, view};
use super::create_errors::open_on;
use super::create_picks::{answered, choose_row, open_list, people, person, search};
use crate::copy;
use crate::snapshot::FieldControl;
use crate::state::field_kind::LEFT_OUT_FIELD_IDS;
use crate::state::option_list::NONE_TOKEN;

#[test]
fn a_required_reporter_with_a_default_reads_as_set_by_jira_and_never_blocks_create() {
    let (mut model, _, _) = open_on("CASE", "Task");

    let row = field_row(&model, "reporter");

    assert!(!row.required);
    assert_eq!(row.stop, None);
    let FieldControl::Picker {
        text, defaulted, ..
    } = row.control
    else {
        panic!("Reporter is not a picker");
    };
    assert_eq!(text, copy::SET_BY_JIRA);
    assert!(defaulted);
    assert!(!view(&model).fields.unwrap().header.contains("required"));
    typed(&mut model, "Announce", "");

    let cmds = submit(&mut model);

    assert_eq!(creates(&cmds), 1);
    let sent = sent_create(&cmds);
    assert!(sent.values.iter().all(|(id, _)| id != "reporter"));
    assert_eq!(view(&model).error, None);
}

#[test]
fn a_picked_reporter_is_sent_and_the_default_row_takes_it_back() {
    let (mut model, _, _) = open_on("CASE", "Task");
    open_list(&mut model, "reporter");
    let read = search(&mut model, "Om").unwrap();
    answered(
        &mut model,
        &read,
        people(&[person("acc-omar", "Omar", None)]),
    );
    choose_row(&mut model, "acc-omar");

    let FieldControl::Picker {
        text, defaulted, ..
    } = field_row(&model, "reporter").control
    else {
        panic!("Reporter is not a picker");
    };
    assert_eq!(text, "Omar");
    assert!(!defaulted);
    let sent = model.create.as_ref().unwrap().request().unwrap();
    assert!(
        sent.values
            .contains(&("reporter".to_owned(), json!({"accountId": "acc-omar"})))
    );

    open_list(&mut model, "reporter");
    choose_row(&mut model, NONE_TOKEN);

    let FieldControl::Picker {
        text, defaulted, ..
    } = field_row(&model, "reporter").control
    else {
        panic!("Reporter is not a picker");
    };
    assert_eq!(text, copy::SET_BY_JIRA);
    assert!(defaulted);
    let sent = model.create.as_ref().unwrap().request().unwrap();
    assert!(sent.values.iter().all(|(id, _)| id != "reporter"));
}

#[test]
fn the_bug_screen_lists_team_locked_and_flagged_apart_from_the_fields_the_app_leaves_out() {
    let (model, _, screen) = open_on("CASE", "Bug");
    let rows = view(&model).fields.unwrap().rows;
    let named = |name: &str| {
        let id = screen
            .iter()
            .find(|field| field.name == name)
            .unwrap()
            .field_id
            .clone();
        rows.iter().find(|row| row.id == id).unwrap()
    };

    assert_eq!(named("Team").control, FieldControl::Locked);
    let FieldControl::Checkbox(options) = &named("Flagged").control else {
        panic!("Flagged is not a checkbox group");
    };
    assert_eq!(
        options
            .iter()
            .map(|option| (option.label.as_str(), option.chosen))
            .collect::<Vec<_>>(),
        [("Impediment", false)]
    );
    for id in LEFT_OUT_FIELD_IDS
        .into_iter()
        .chain(["issuetype", "project"])
    {
        assert!(screen.iter().any(|field| field.field_id == id), "{id}");
        assert!(rows.iter().all(|row| row.id != id), "{id}");
    }
}
