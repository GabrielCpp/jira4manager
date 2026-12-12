use jira_api::local_jira::{World, status_400};
use jira_api::{CreateField, IssueType, JiraError};
use serde_json::{Value, json};

use super::create::{
    answer_screen, answer_types, created, creates, field_row, generation, read_of, refused,
    sent_create, submit, switch, toast, typed, view,
};
use super::{send, settled};
use crate::app_model::{AppModel, Cmd};
use crate::copy;
use crate::snapshot::{CreateView, Intent, Submit};
use crate::test_rows::scalar_field;

fn world_types(key: &str) -> Vec<IssueType> {
    let body = World::mockup()
        .creatable_types(key, None, None)
        .unwrap()
        .body;
    serde_json::from_value(body["issueTypes"].clone()).unwrap()
}

fn world_screen(key: &str, type_id: &str) -> Vec<CreateField> {
    let body = World::mockup()
        .create_fields(key, type_id, None, None)
        .unwrap()
        .body;
    serde_json::from_value(body["fields"].clone()).unwrap()
}

fn type_id(types: &[IssueType], name: &str) -> String {
    types
        .iter()
        .find(|kind| kind.name == name)
        .unwrap()
        .id
        .clone()
}

pub(super) fn open_on(key: &str, name: &str) -> (AppModel, u64, Vec<CreateField>) {
    let types = world_types(key);
    let mut model = settled(&["A-1"]);
    let generation = generation(&send(&mut model, Intent::OpenCreate));
    let (first, read) = read_of(&answer_types(&mut model, generation, types.clone()));
    answer_screen(&mut model, generation, read, world_screen(key, &first));
    let wanted = type_id(&types, name);
    let screen = world_screen(key, &wanted);
    if wanted != first {
        switch(&mut model, generation, &wanted, screen.clone());
    }
    (model, generation, screen)
}

fn id_named(screen: &[CreateField], name: &str) -> String {
    screen
        .iter()
        .find(|field| field.name == name)
        .unwrap_or_else(|| panic!("no field named {name}"))
        .field_id
        .clone()
}

fn first_option(screen: &[CreateField], name: &str) -> String {
    screen
        .iter()
        .find(|field| field.name == name)
        .unwrap()
        .allowed_values[0]
        .id
        .clone()
}

fn choose_severity(model: &mut AppModel, screen: &[CreateField]) {
    send(
        model,
        Intent::ChooseCreateOption {
            id: id_named(screen, "Severity"),
            option: Some(first_option(screen, "Severity")),
        },
    );
}

fn set_text(model: &mut AppModel, id: &str, text: &str) {
    send(
        model,
        Intent::SetCreateFieldText {
            id: id.to_owned(),
            text: text.to_owned(),
        },
    );
}

fn summary(model: &mut AppModel, text: &str) {
    send(
        model,
        Intent::SetCreateSummary {
            text: text.to_owned(),
        },
    );
}

fn describe(model: &mut AppModel, text: &str) {
    send(
        model,
        Intent::SetCreateDescription {
            text: text.to_owned(),
        },
    );
}

fn target(view: &CreateView) -> Option<&str> {
    view.focus.as_ref().map(|(_, target)| target.as_str())
}

fn marked(model: &AppModel, id: &str) -> Option<String> {
    field_row(model, id).mark
}

fn with_description_required(screen: &[CreateField]) -> Vec<CreateField> {
    screen
        .iter()
        .cloned()
        .map(|mut field| {
            field.required = field.required || field.field_id == "description";
            field
        })
        .collect()
}

fn with_release_note(screen: &[CreateField]) -> Vec<CreateField> {
    let mut note = scalar_field("customfield_10900", "Release note", "textfield", "string");
    note.required = true;
    note.has_default_value = true;
    note.default_value = Some(json!("n/a"));
    let mut all = screen.to_vec();
    all.push(note);
    all
}

fn reload(model: &mut AppModel, generation: u64, screen: Vec<CreateField>) {
    answer_screen(
        model,
        generation,
        model.create.as_ref().unwrap().fields_read,
        screen,
    );
}

fn sent_values(cmds: &[Cmd]) -> Vec<(String, Value)> {
    sent_create(cmds).values.clone()
}

#[test]
fn an_empty_required_severity_blocks_the_create_and_is_named_with_focus() {
    let (mut model, _, screen) = open_on("CASE", "Bug");
    let severity = id_named(&screen, "Severity");
    typed(&mut model, "Fix login", "");

    let cmds = submit(&mut model);

    assert!(cmds.is_empty());
    let shown = view(&model);
    let line = "A requires Severity on a Bug";
    assert_eq!(marked(&model, &severity).as_deref(), Some(line));
    assert_eq!(shown.error.as_deref(), Some(line));
    assert_eq!(target(&shown), Some(severity.as_str()));
    assert_eq!(shown.mark, None);
}

#[test]
fn several_empty_required_fields_are_named_in_screen_order_with_summary_first() {
    let (mut model, generation, screen) = open_on("CASE", "Bug");
    let severity = id_named(&screen, "Severity");

    assert!(submit(&mut model).is_empty());
    let shown = view(&model);
    assert_eq!(
        shown.error.as_deref(),
        Some("A requires Summary and Severity on a Bug")
    );
    assert_eq!(target(&shown), Some("summary"));
    assert!(shown.mark.is_some());
    assert!(marked(&model, &severity).is_some());

    reload(&mut model, generation, with_description_required(&screen));
    assert!(submit(&mut model).is_empty());
    assert_eq!(
        view(&model).error.as_deref(),
        Some("A requires Summary, Description and Severity on a Bug")
    );
}

#[test]
fn filling_a_marked_field_drops_its_name_and_the_next_press_sends_one_request() {
    let (mut model, generation, screen) = open_on("CASE", "Bug");
    let severity = id_named(&screen, "Severity");
    assert!(submit(&mut model).is_empty());

    choose_severity(&mut model, &screen);
    let shown = view(&model);
    assert_eq!(marked(&model, &severity), None);
    assert_eq!(shown.error.as_deref(), Some("A requires Summary on a Bug"));

    summary(&mut model, "Fix login");
    let shown = view(&model);
    assert_eq!(shown.error, None);
    assert_eq!(shown.mark, None);

    let cmds = submit(&mut model);
    let values = sent_values(&cmds);
    assert!(
        values
            .iter()
            .any(|(id, value)| *id == severity && value.get("value").is_some())
    );
    created(&mut model, generation, "A-9");
    assert!(model.create.is_none());
}

#[test]
fn summary_alone_empty_shows_one_line_under_summary_and_in_the_dialog_and_typing_clears_both() {
    let (mut model, _, screen) = open_on("CASE", "Bug");
    choose_severity(&mut model, &screen);

    assert!(submit(&mut model).is_empty());
    let shown = view(&model);
    assert_eq!(shown.mark.as_deref(), Some("A requires Summary on a Bug"));
    assert_eq!(shown.error.as_deref(), Some("A requires Summary on a Bug"));
    assert_eq!(target(&shown), Some("summary"));

    summary(&mut model, "L");
    let shown = view(&model);
    assert_eq!(shown.mark, None);
    assert_eq!(shown.error, None);
}

#[test]
fn spaces_count_as_empty_for_summary_and_for_a_required_description() {
    let (mut model, generation, screen) = open_on("CASE", "Bug");
    choose_severity(&mut model, &screen);
    typed(&mut model, "   ", "");
    assert!(submit(&mut model).is_empty());
    assert!(view(&model).mark.is_some());

    reload(&mut model, generation, with_description_required(&screen));
    choose_severity(&mut model, &screen);
    typed(&mut model, "   ", "   ");
    assert!(submit(&mut model).is_empty());
    let shown = view(&model);
    assert_eq!(
        shown.error.as_deref(),
        Some("A requires Summary and Description on a Bug")
    );
    assert_eq!(
        shown.description_mark.as_deref(),
        Some("A requires Description on a Bug")
    );
    assert_eq!(target(&shown), Some("summary"));

    describe(&mut model, "Steps");
    assert_eq!(view(&model).description_mark, None);
    assert_eq!(
        view(&model).error.as_deref(),
        Some("A requires Summary on a Bug")
    );
}

#[test]
fn a_required_text_with_a_default_is_sent_untouched_and_marked_once_cleared() {
    let (mut model, generation, screen) = open_on("CASE", "Bug");
    reload(&mut model, generation, with_release_note(&screen));
    choose_severity(&mut model, &screen);
    typed(&mut model, "Fix login", "");

    let cmds = submit(&mut model);
    assert!(
        sent_values(&cmds)
            .iter()
            .any(|(id, value)| id == "customfield_10900" && value == "n/a")
    );

    let (mut model, generation, screen) = open_on("CASE", "Bug");
    reload(&mut model, generation, with_release_note(&screen));
    choose_severity(&mut model, &screen);
    typed(&mut model, "Fix login", "");
    for cleared in ["", "   "] {
        set_text(&mut model, "customfield_10900", cleared);
        assert_eq!(creates(&submit(&mut model)), 0);
        let shown = view(&model);
        assert_eq!(
            marked(&model, "customfield_10900").as_deref(),
            Some("A requires Release note on a Bug")
        );
        assert_eq!(
            shown.error.as_deref(),
            Some("A requires Release note on a Bug")
        );
    }
}

#[test]
fn a_number_that_fails_its_check_alone_shows_no_required_message_and_no_dialog_error() {
    let (mut model, _, screen) = open_on("CASE", "Story");
    let points = id_named(&screen, "Story Points");
    typed(&mut model, "Plan the quarter", "");
    set_text(&mut model, &points, "1e5");

    assert!(submit(&mut model).is_empty());

    let shown = view(&model);
    assert_eq!(
        marked(&model, &points).as_deref(),
        Some(copy::must_be_number("Story Points").as_str())
    );
    assert_eq!(shown.error, None);
    assert_eq!(target(&shown), Some(points.as_str()));
}

#[test]
fn a_required_mark_and_a_number_mark_come_from_one_press_and_clear_apart() {
    let (mut model, _, screen) = open_on("CASE", "Story");
    let points = id_named(&screen, "Story Points");
    set_text(&mut model, &points, "1e5");

    assert!(submit(&mut model).is_empty());
    let shown = view(&model);
    assert_eq!(shown.mark.as_deref(), Some("A requires Summary on a Story"));
    assert!(marked(&model, &points).is_some());
    assert_eq!(
        shown.error.as_deref(),
        Some("A requires Summary on a Story")
    );
    assert_eq!(target(&shown), Some("summary"));

    summary(&mut model, "Plan");
    let shown = view(&model);
    assert_eq!((shown.mark, shown.error), (None, None));
    assert!(marked(&model, &points).is_some());

    summary(&mut model, "");
    assert!(submit(&mut model).is_empty());
    set_text(&mut model, &points, "5");
    let shown = view(&model);
    assert_eq!(marked(&model, &points), None);
    assert_eq!(shown.mark.as_deref(), Some("A requires Summary on a Story"));
    assert_eq!(
        shown.error.as_deref(),
        Some("A requires Summary on a Story")
    );
}

fn url_of(cmds: &[Cmd]) -> String {
    let [Cmd::OpenUrl(url)] = cmds else {
        panic!("expected one address, got {} commands", cmds.len());
    };
    url.clone()
}

#[test]
fn a_required_locked_field_turns_the_action_into_the_browser_with_its_explanation() {
    let (mut model, _, screen) = open_on("OPS", "Bug");
    let service = id_named(&screen, "Affected service");
    typed(&mut model, "Backups stop", "At night");

    let shown = view(&model);
    assert_eq!(shown.submit, Submit::Browser);
    assert!(shown.can_create() && shown.browser());
    assert_eq!(
        field_row(&model, &service).stop.as_deref(),
        Some("Affected service is required on a Bug in A, and this app cannot fill it")
    );

    let kind = type_id(&world_types("OPS"), "Bug");
    for _ in 0..2 {
        let url = url_of(&submit(&mut model));
        assert_eq!(
            url,
            format!(
                "https://acme.atlassian.net/secure/CreateIssueDetails!init.jspa?pid=id-A&issuetype={kind}"
            )
        );
    }
    let shown = view(&model);
    assert!(model.create.is_some());
    assert_eq!(shown.error, None);
    assert_eq!(model.create.as_ref().unwrap().summary, "Backups stop");
    assert_eq!(model.create.as_ref().unwrap().description, "At night");
}

#[test]
fn the_browser_address_names_the_type_chosen_now_never_the_one_left() {
    let (mut model, generation, _) = open_on("OPS", "Bug");
    let types = world_types("OPS");
    let (bug, task) = (type_id(&types, "Bug"), type_id(&types, "Task"));
    switch(&mut model, generation, &task, world_screen("OPS", &task));
    assert_eq!(view(&model).submit, Submit::Available);
    switch(&mut model, generation, &bug, world_screen("OPS", &bug));

    let url = url_of(&submit(&mut model));

    assert!(url.ends_with(&format!("issuetype={bug}")), "{url}");
}

#[test]
fn the_browser_route_ignores_an_empty_summary_and_marks_nothing() {
    let (mut model, _, _) = open_on("OPS", "Bug");

    let cmds = submit(&mut model);

    assert_eq!(cmds.len(), 1);
    let shown = view(&model);
    assert_eq!((shown.mark, shown.error, shown.focus), (None, None, None));
}

#[test]
fn a_failed_open_shows_in_the_dialog_and_the_next_press_clears_it_first() {
    let (mut model, _, _) = open_on("OPS", "Bug");
    typed(&mut model, "Backups stop", "");
    let url = url_of(&submit(&mut model));

    send(&mut model, Intent::BrowserFailed { url: url.clone() });
    let shown = view(&model);
    assert_eq!(shown.error.as_deref(), Some(copy::BROWSER_NOT_OPENED));
    assert!(shown.can_create());
    assert_eq!(toast(&model), None, "no toast");

    submit(&mut model);
    assert_eq!(view(&model).error, None);
}

#[test]
fn a_switch_and_a_reopen_remove_the_browser_error() {
    let (mut model, generation, _) = open_on("OPS", "Bug");
    let url = url_of(&submit(&mut model));
    send(&mut model, Intent::BrowserFailed { url });
    let types = world_types("OPS");
    let task = type_id(&types, "Task");
    switch(&mut model, generation, &task, world_screen("OPS", &task));
    assert_eq!(view(&model).error, None);

    let (mut model, _, _) = open_on("OPS", "Bug");
    let url = url_of(&submit(&mut model));
    send(&mut model, Intent::BrowserFailed { url });
    send(&mut model, Intent::CloseCreate);
    send(&mut model, Intent::OpenCreate);
    assert_eq!(view(&model).error, None);
}

#[test]
fn a_late_failure_for_the_type_left_shows_neither_a_dialog_error_nor_a_toast() {
    let (mut model, generation, _) = open_on("OPS", "Bug");
    let url = url_of(&submit(&mut model));
    let types = world_types("OPS");
    let task = type_id(&types, "Task");
    switch(&mut model, generation, &task, world_screen("OPS", &task));

    send(&mut model, Intent::BrowserFailed { url });

    assert_eq!(view(&model).error, None);
    assert_eq!(toast(&model), None);
}

#[test]
fn a_type_without_a_required_locked_field_is_create_with_no_explanation_and_the_bug_returns() {
    let (mut model, generation, screen) = open_on("OPS", "Bug");
    let service = id_named(&screen, "Affected service");
    let types = world_types("OPS");
    let (bug, task) = (type_id(&types, "Bug"), type_id(&types, "Task"));

    switch(&mut model, generation, &task, world_screen("OPS", &task));
    assert_eq!(view(&model).submit, Submit::Available);
    typed(&mut model, "Rotate keys", "");
    assert_eq!(creates(&submit(&mut model)), 1);
    refused(&mut model, generation, JiraError::Unreachable);

    switch(&mut model, generation, &bug, world_screen("OPS", &bug));
    assert_eq!(view(&model).submit, Submit::Browser);
    assert!(field_row(&model, &service).stop.is_some());
}

#[test]
fn every_case_type_is_create_with_no_explanation() {
    let types = world_types("CASE");
    for kind in types.iter().filter(|kind| kind.hierarchy_level == Some(0)) {
        let (model, _, _) = open_on("CASE", &kind.name);
        assert_eq!(view(&model).submit, Submit::Available, "{}", kind.name);
        let rows = view(&model).fields.unwrap().rows;
        assert!(rows.iter().all(|row| row.stop.is_none()), "{}", kind.name);
    }
}

#[test]
fn while_the_screen_is_held_or_failed_the_action_is_unavailable_and_hands_nothing_over() {
    let (mut model, generation, _) = open_on("OPS", "Task");
    let types = world_types("OPS");
    let bug = type_id(&types, "Bug");

    let (_, read) = read_of(&send(
        &mut model,
        Intent::ChooseCreateType { id: bug.clone() },
    ));
    let held = view(&model);
    assert_eq!(held.submit, Submit::Unavailable);
    assert!(submit(&mut model).is_empty());

    super::create::fail_with(&mut model, generation, read, JiraError::Unreachable);
    let failed = view(&model);
    assert_eq!(failed.submit, Submit::Unavailable);
    assert!(submit(&mut model).is_empty());
    assert!(failed.fields.is_none());
}

#[test]
fn an_optional_locked_field_changes_nothing_about_create() {
    let (model, _, screen) = open_on("CASE", "Bug");
    let root = id_named(&screen, "Root cause");

    assert_eq!(view(&model).submit, Submit::Available);
    let row = field_row(&model, &root);
    assert_eq!(row.stop, None);
    assert_eq!(row.control, crate::snapshot::FieldControl::Locked);
}

fn armed_bug() -> (AppModel, u64, Vec<CreateField>) {
    let (mut model, generation, screen) = open_on("CASE", "Bug");
    typed(&mut model, "Fix login", "Steps");
    choose_severity(&mut model, &screen);
    assert_eq!(creates(&submit(&mut model)), 1);
    (model, generation, screen)
}

#[test]
fn a_400_keyed_to_a_shown_row_marks_it_with_jiras_text_and_keeps_every_value() {
    let (mut model, generation, screen) = armed_bug();
    let severity = id_named(&screen, "Severity");

    refused(
        &mut model,
        generation,
        status_400(&[], &[(&severity, "Option id '10' is not valid.")]),
    );

    let shown = view(&model);
    assert_eq!(
        marked(&model, &severity).as_deref(),
        Some("Option id '10' is not valid.")
    );
    assert_eq!(shown.error.as_deref(), Some("Jira answered 400."));
    assert_eq!(target(&shown), Some(severity.as_str()));
    assert_eq!(shown.submit, Submit::Available);
    let dialog = model.create.as_ref().unwrap();
    assert_eq!(dialog.summary, "Fix login");
    assert_eq!(dialog.description, "Steps");
}

#[test]
fn two_keyed_entries_focus_the_first_in_screen_order_whatever_jiras_order() {
    let (mut model, generation, screen) = armed_bug();
    let severity = id_named(&screen, "Severity");

    refused(
        &mut model,
        generation,
        status_400(
            &[],
            &[(&severity, "Bad severity."), ("summary", "Bad summary.")],
        ),
    );

    let shown = view(&model);
    assert_eq!(shown.mark.as_deref(), Some("Bad summary."));
    assert!(marked(&model, &severity).is_some());
    assert_eq!(target(&shown), Some("summary"));
}

#[test]
fn a_refusal_that_marks_nothing_keeps_every_line_and_focus_returns_to_the_action() {
    let (mut model, _, _) = open_on("CASE", "Task");
    let generation = model.create.as_ref().unwrap().generation;
    typed(&mut model, "Announce", "");
    assert_eq!(creates(&submit(&mut model)), 1);
    let text = "Field 'attachment' cannot be set. It is not on the appropriate screen, or unknown.";

    refused(
        &mut model,
        generation,
        status_400(
            &["Issue creation is not permitted."],
            &[("attachment", text)],
        ),
    );

    let shown = view(&model);
    assert_eq!(
        shown.error,
        Some(format!(
            "Jira answered 400. Issue creation is not permitted. attachment: {text}"
        ))
    );
    assert_eq!(target(&shown), Some("submit"));
    assert_eq!(shown.mark, None);
}

#[test]
fn a_summary_and_a_description_refusal_land_under_their_fields() {
    let (mut model, generation, _) = open_on("CASE", "Task");
    typed(&mut model, &"s".repeat(300), "Steps");
    assert_eq!(creates(&submit(&mut model)), 1);
    refused(
        &mut model,
        generation,
        status_400(
            &[],
            &[("summary", "Summary must be less than 255 characters.")],
        ),
    );
    let shown = view(&model);
    assert_eq!(
        shown.mark.as_deref(),
        Some("Summary must be less than 255 characters.")
    );
    assert_eq!(shown.error.as_deref(), Some("Jira answered 400."));
    assert_eq!(target(&shown), Some("summary"));
    assert_eq!(model.create.as_ref().unwrap().summary.len(), 300);

    typed(&mut model, "Short", "Steps");
    assert_eq!(creates(&submit(&mut model)), 1);
    refused(
        &mut model,
        generation,
        status_400(&[], &[("description", "Description is not valid.")]),
    );
    let shown = view(&model);
    assert_eq!(
        shown.description_mark.as_deref(),
        Some("Description is not valid.")
    );
    assert_eq!(target(&shown), Some("description"));
    assert_eq!(model.create.as_ref().unwrap().description, "Steps");
}

#[test]
fn a_description_refusal_on_a_screen_that_hides_description_stays_in_the_dialog_line() {
    let (mut model, generation, screen) = open_on("CASE", "Task");
    let without: Vec<CreateField> = screen
        .into_iter()
        .filter(|field| field.field_id != "description")
        .collect();
    reload(&mut model, generation, without);
    typed(&mut model, "Announce", "Typed before");
    assert_eq!(creates(&submit(&mut model)), 1);

    refused(
        &mut model,
        generation,
        status_400(&[], &[("description", "Description is not valid.")]),
    );

    let shown = view(&model);
    assert_eq!(
        shown.error.as_deref(),
        Some("Jira answered 400. description: Description is not valid.")
    );
    assert_eq!(target(&shown), Some("submit"));
    assert_eq!((shown.mark, shown.description_mark), (None, None));
}

#[test]
fn a_placed_and_an_unplaced_entry_split_between_the_row_and_the_line() {
    let (mut model, generation, screen) = armed_bug();
    let severity = id_named(&screen, "Severity");

    refused(
        &mut model,
        generation,
        status_400(
            &[],
            &[
                (&severity, "Bad severity."),
                ("customfield_99999", "Not on screen."),
            ],
        ),
    );

    assert_eq!(marked(&model, &severity).as_deref(), Some("Bad severity."));
    assert_eq!(
        view(&model).error.as_deref(),
        Some("Jira answered 400. customfield_99999: Not on screen.")
    );
}

#[test]
fn changing_a_refused_field_keeps_jiras_line_and_the_next_press_sends_one_request() {
    let (mut model, generation, screen) = armed_bug();
    let severity = id_named(&screen, "Severity");
    refused(
        &mut model,
        generation,
        status_400(&[], &[(&severity, "Bad severity.")]),
    );

    send(
        &mut model,
        Intent::ChooseCreateOption {
            id: severity.clone(),
            option: Some(
                screen
                    .iter()
                    .find(|field| field.field_id == severity)
                    .unwrap()
                    .allowed_values[1]
                    .id
                    .clone(),
            ),
        },
    );
    let shown = view(&model);
    assert_eq!(marked(&model, &severity), None);
    assert_eq!(shown.error.as_deref(), Some("Jira answered 400."));

    let cmds = submit(&mut model);
    assert_eq!(creates(&cmds), 1);
    assert_eq!(view(&model).error, None);
    created(&mut model, generation, "A-9");
    assert!(model.create.is_none());
}

#[test]
fn a_500_and_a_missing_answer_mark_no_field_keep_every_value_and_send_nothing_more() {
    for error in [JiraError::status(500, Vec::new()), JiraError::Unreachable] {
        let (mut model, generation, _) = armed_bug();
        refused(&mut model, generation, error.clone());
        let shown = view(&model);
        assert_eq!(shown.error, Some(copy::answer_text(&error)));
        assert!(
            shown
                .fields
                .unwrap()
                .rows
                .iter()
                .all(|row| row.mark.is_none())
        );
        assert_eq!(model.create.as_ref().unwrap().summary, "Fix login");
        assert_eq!(shown.submit, Submit::Available);
    }
}

#[test]
fn a_type_switch_clears_marks_refusals_and_the_line_and_a_reopen_starts_clean() {
    let (mut model, generation, screen) = open_on("CASE", "Bug");
    assert!(submit(&mut model).is_empty());
    let types = world_types("CASE");
    let task = type_id(&types, "Task");
    switch(&mut model, generation, &task, world_screen("CASE", &task));
    let shown = view(&model);
    assert_eq!((shown.mark, shown.error), (None, None));

    let (mut model, generation, screen) = {
        drop(screen);
        armed_bug()
    };
    let severity = id_named(&world_screen("CASE", &type_id(&types, "Bug")), "Severity");
    refused(
        &mut model,
        generation,
        status_400(&[], &[(&severity, "Bad severity.")]),
    );
    switch(&mut model, generation, &task, world_screen("CASE", &task));
    let shown = view(&model);
    assert_eq!(shown.error, None);
    assert!(
        shown
            .fields
            .unwrap()
            .rows
            .iter()
            .all(|row| row.mark.is_none())
    );
    let _ = screen;

    send(&mut model, Intent::CloseCreate);
    send(&mut model, Intent::OpenCreate);
    let reopened = view(&model);
    assert_eq!((reopened.mark, reopened.error), (None, None));
}

#[test]
fn the_request_after_a_refusal_holds_only_fields_the_screen_has() {
    let (mut model, generation, _) = open_on("CASE", "Task");
    let task = type_id(&world_types("CASE"), "Task");
    let on_screen: Vec<String> = world_screen("CASE", &task)
        .into_iter()
        .map(|field| field.field_id)
        .collect();
    typed(&mut model, "Announce", "");
    assert_eq!(creates(&submit(&mut model)), 1);
    refused(
        &mut model,
        generation,
        status_400(
            &["Issue creation is not permitted."],
            &[("environment", "Not on screen.")],
        ),
    );

    let cmds = submit(&mut model);

    let Cmd::CreateIssue { issue, .. } = &cmds[0] else {
        panic!("no create");
    };
    assert!(
        issue.values.iter().all(|(id, _)| on_screen.contains(id)),
        "{:?}",
        issue.values
    );
}

#[test]
fn a_task_with_only_a_summary_creates_with_no_mark_and_no_line() {
    let (mut model, _, _) = open_on("CASE", "Task");
    typed(&mut model, "Write the checklist", "");

    let cmds = submit(&mut model);

    assert_eq!(creates(&cmds), 1);
    let shown = view(&model);
    assert_eq!((shown.mark, shown.error), (None, None));
}

#[test]
fn a_refusal_with_no_messages_shows_its_text_under_the_severity_row_else_on_the_dialog_line() {
    let (mut model, generation, screen) = armed_bug();
    let severity = id_named(&screen, "Severity");
    let by_severity = "Severity is required.";

    refused(
        &mut model,
        generation,
        status_400(&[], &[(&severity, by_severity)]),
    );

    let shown = view(&model);
    assert_eq!(marked(&model, &severity).as_deref(), Some(by_severity));
    assert_eq!(shown.error.as_deref(), Some("Jira answered 400."));

    let by_attachment =
        "Field 'attachment' cannot be set. It is not on the appropriate screen, or unknown.";
    assert_eq!(creates(&submit(&mut model)), 1);
    refused(
        &mut model,
        generation,
        status_400(&[], &[("attachment", by_attachment)]),
    );

    let shown = view(&model);
    assert_eq!(marked(&model, &severity), None);
    assert_eq!(
        shown.error,
        Some(format!("Jira answered 400. attachment: {by_attachment}"))
    );
    assert_eq!(target(&shown), Some("submit"));
}
