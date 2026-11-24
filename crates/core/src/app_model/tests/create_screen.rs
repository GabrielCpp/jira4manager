use jira_api::{CreateField, FieldError, JiraError, TypeStatuses};

use super::create::{
    answer_landing, answer_screen, answer_types, board, creates, fail_with, generation, press,
    read_of, ready, refused, submit, typed, types, view,
};
use super::{flow, listed, main, settled};
use crate::app_model::{AppModel, Cmd};
use crate::snapshot::{CreateView, Intent};
use crate::test_rows::{create_field, rank_field};

fn bug_screen() -> Vec<CreateField> {
    vec![
        create_field("summary", "Summary", true),
        create_field("issuetype", "Issue Type", true),
        create_field("project", "Project", true),
        create_field("description", "Description", false),
        create_field("customfield_10005", "Severity", true),
        create_field("priority", "Priority", false),
        create_field("assignee", "Assignee", false),
    ]
}

fn plain_screen() -> Vec<CreateField> {
    vec![
        create_field("summary", "Summary", true),
        create_field("description", "Description", false),
        create_field("priority", "Priority", false),
        create_field("duedate", "Due date", false),
    ]
}

fn fail(model: &mut AppModel, generation: u64, read: u64, code: u16) {
    fail_with(
        model,
        generation,
        read,
        JiraError::Status {
            code,
            messages: vec!["Boom".to_string()],
            fields: Vec::<FieldError>::new(),
        },
    );
}

fn choose(model: &mut AppModel, id: &str) -> Vec<Cmd> {
    press(model, Intent::ChooseCreateType { id: id.to_string() })
}

fn row_names(view: &CreateView) -> Vec<String> {
    view.fields
        .as_ref()
        .map(|list| list.rows.iter().map(|row| row.name.clone()).collect())
        .unwrap_or_default()
}

fn opened(model: &mut AppModel) -> (u64, u64) {
    let generation = generation(&press(model, Intent::OpenCreate));
    let (_, read) = read_of(&answer_types(model, generation, types()));
    (generation, read)
}

#[test]
fn the_first_types_screen_draws_after_its_read_in_jiras_order_with_the_marks() {
    let mut model = settled(&["A-1"]);
    let (generation, read) = opened(&mut model);
    let loading = view(&model);
    assert!(loading.loading && loading.fields.is_none());
    assert_eq!(loading.line, "A · Task");

    answer_screen(&mut model, generation, read, bug_screen());

    let shown = view(&model);
    assert!(!shown.loading);
    let list = shown.fields.as_ref().unwrap();
    assert_eq!(
        list.header,
        "Fields on the A create screen for a Task · * required"
    );
    assert_eq!(row_names(&shown), ["Severity", "Priority", "Assignee"]);
    let marks: Vec<bool> = list.rows.iter().map(|row| row.required).collect();
    assert_eq!(marks, [true, false, false]);
}

#[test]
fn a_failed_first_read_shows_the_error_and_no_list_and_try_again_reads_the_same_type() {
    let mut model = settled(&["A-1"]);
    let (generation, read) = opened(&mut model);

    fail(&mut model, generation, read, 500);

    let shown = view(&model);
    assert_eq!(shown.load_error.as_deref(), Some("Jira answered 500. Boom"));
    assert!(shown.fields.is_none() && !shown.can_create());
    let again = press(&mut model, Intent::RetryCreateRead);
    assert_eq!(read_of(&again).0, "1");
    let after = view(&model);
    assert!(after.load_error.is_none() && after.loading && after.fields.is_none());
}

#[test]
fn a_switch_shows_the_new_types_own_rows_in_place_of_the_old() {
    let mut model = settled(&["A-1"]);
    let (generation, read) = opened(&mut model);
    answer_screen(&mut model, generation, read, bug_screen());

    let cmds = choose(&mut model, "2");
    let switching = view(&model);
    assert_eq!(switching.line, "A · Story");
    assert!(switching.loading && switching.fields.is_none());
    answer_screen(&mut model, generation, read_of(&cmds).1, plain_screen());

    let shown = view(&model);
    assert_eq!(row_names(&shown), ["Priority", "Due date"]);
    assert_eq!(
        shown.fields.as_ref().unwrap().header,
        "Fields on the A create screen for a Story"
    );
}

#[test]
fn a_screen_of_only_owned_fields_shows_the_header_and_no_rows() {
    let mut model = settled(&["A-1"]);
    let (generation, read) = opened(&mut model);

    answer_screen(
        &mut model,
        generation,
        read,
        vec![
            create_field("summary", "Summary", true),
            create_field("issuetype", "Issue Type", true),
            create_field("project", "Project", true),
            create_field("description", "Description", false),
            rank_field(
                "customfield_10019",
                "Rank",
                "com.pyxis.greenhopper.jira:gh-lexo-rank",
            ),
        ],
    );

    let shown = view(&model);
    let list = shown.fields.as_ref().unwrap();
    assert_eq!(list.rows, []);
    assert_eq!(list.header, "Fields on the A create screen for a Task");
    assert!(shown.can_create());
}

#[test]
fn a_switch_keeps_summary_and_description_and_clears_the_notices() {
    let mut model = settled(&["A-1"]);
    let generation = ready(&mut model);
    typed(&mut model, "   ", "Steps");
    submit(&mut model);
    assert!(view(&model).mark.is_some());

    choose(&mut model, "2");

    let shown = view(&model);
    assert!(shown.mark.is_none());
    typed(&mut model, "Fix login", "Steps");
    let (_, read) = read_of(&choose(&mut model, "1"));
    answer_screen(&mut model, generation, read, plain_screen());
    let sent = submit(&mut model);
    let [Cmd::CreateIssue { issue, .. }] = sent.as_slice() else {
        panic!("expected one create");
    };
    assert_eq!(issue.summary, "Fix login");
    assert!(issue.description.is_some());
}

#[test]
fn a_switch_clears_a_create_error_and_keeps_the_text_and_the_chosen_type() {
    let mut model = settled(&["A-1"]);
    let generation = ready(&mut model);
    typed(&mut model, "Fix login", "Steps");
    submit(&mut model);
    refused(
        &mut model,
        generation,
        JiraError::Plain {
            code: 502,
            line: "Bad gateway".to_string(),
        },
    );
    assert!(view(&model).error.is_some());

    choose(&mut model, "2");

    let shown = view(&model);
    assert!(shown.error.is_none());
    assert_eq!(shown.line, "A · Story");
    assert!(
        shown
            .types
            .iter()
            .any(|kind| kind.id == "2" && kind.selected)
    );
}

#[test]
fn description_stays_hidden_while_a_later_read_loads_and_its_text_returns() {
    let mut model = settled(&["A-1"]);
    let (generation, first) = opened(&mut model);
    assert!(view(&model).description_visible);
    answer_screen(&mut model, generation, first, bug_screen());
    typed(&mut model, "Fix login", "Steps");

    let (_, story) = read_of(&choose(&mut model, "2"));
    assert!(view(&model).description_visible, "kept while loading");
    answer_screen(
        &mut model,
        generation,
        story,
        vec![create_field("priority", "Priority", false)],
    );
    assert!(!view(&model).description_visible);

    let (_, back) = read_of(&choose(&mut model, "1"));
    assert!(
        !view(&model).description_visible,
        "kept hidden while loading"
    );
    fail(&mut model, generation, back, 500);
    assert!(!view(&model).description_visible, "kept hidden on failure");
    let (_, retry) = read_of(&press(&mut model, Intent::RetryCreateRead));
    answer_screen(&mut model, generation, retry, bug_screen());

    assert!(view(&model).description_visible);
    let sent = submit(&mut model);
    let [Cmd::CreateIssue { issue, .. }] = sent.as_slice() else {
        panic!("expected one create");
    };
    assert!(issue.description.is_some(), "the held text returned");
}

#[test]
fn description_stays_shown_through_a_failed_read_and_a_later_one_in_flight() {
    let mut model = settled(&["A-1"]);
    let (generation, first) = opened(&mut model);
    fail(&mut model, generation, first, 500);
    assert!(
        view(&model).description_visible,
        "a failed first read keeps the opening state"
    );
    let (_, retry) = read_of(&press(&mut model, Intent::RetryCreateRead));
    answer_screen(&mut model, generation, retry, bug_screen());
    assert!(view(&model).description_visible);

    let (_, story) = read_of(&choose(&mut model, "2"));
    assert!(view(&model).description_visible, "kept while loading");
    fail(&mut model, generation, story, 500);
    assert!(
        view(&model).description_visible,
        "kept after a failed read of a later type"
    );
}

#[test]
fn a_hidden_description_sends_no_description_though_text_is_held() {
    let mut model = settled(&["A-1"]);
    let (generation, first) = opened(&mut model);
    answer_screen(&mut model, generation, first, bug_screen());
    typed(&mut model, "Fix login", "Steps");
    let (_, second) = read_of(&choose(&mut model, "2"));
    answer_screen(
        &mut model,
        generation,
        second,
        vec![create_field("priority", "Priority", false)],
    );

    let sent = submit(&mut model);

    let [Cmd::CreateIssue { issue, .. }] = sent.as_slice() else {
        panic!("expected one create");
    };
    assert_eq!(issue.type_id, "2");
    assert_eq!(issue.description, None);
    assert_eq!(
        issue.body()["fields"].as_object().map(serde_json::Map::len),
        Some(3)
    );
}

#[test]
fn while_the_read_is_out_the_list_is_replaced_create_is_unavailable_and_text_is_taken() {
    let mut model = settled(&["A-1"]);
    let (generation, first) = opened(&mut model);
    answer_screen(&mut model, generation, first, bug_screen());
    choose(&mut model, "2");

    typed(&mut model, "Fix login", "Steps");

    let shown = view(&model);
    assert!(shown.loading && shown.fields.is_none() && shown.load_error.is_none());
    assert!(!shown.can_create());
    assert_eq!(creates(&submit(&mut model)), 0);
}

#[test]
fn try_again_and_a_type_choice_each_clear_the_error_and_read() {
    let mut model = settled(&["A-1"]);
    let (generation, first) = opened(&mut model);
    let (_, story) = read_of(&choose(&mut model, "2"));
    answer_screen(&mut model, generation, first, bug_screen());
    fail(&mut model, generation, story, 500);
    assert!(view(&model).load_error.is_some());

    assert!(
        choose(&mut model, "2").is_empty(),
        "the failed type again reads nothing"
    );
    assert!(view(&model).load_error.is_some());
    let again = press(&mut model, Intent::RetryCreateRead);
    assert_eq!(read_of(&again).0, "2");
    assert!(view(&model).load_error.is_none());

    let failing = read_of(&again).1;
    fail(&mut model, generation, failing, 500);
    let other = choose(&mut model, "1");
    assert_eq!(read_of(&other).0, "1");
    assert!(view(&model).load_error.is_none() && view(&model).loading);
}

#[test]
fn only_the_last_choices_answer_draws_whatever_order_jira_answers_in() {
    let orders: [[usize; 3]; 3] = [[2, 1, 0], [0, 1, 2], [1, 2, 0]];
    for order in orders {
        let mut model = settled(&["A-1"]);
        let (generation, first) = opened(&mut model);
        let (_, second) = read_of(&choose(&mut model, "2"));
        let (_, third) = read_of(&choose(&mut model, "1"));
        let reads = [first, second, third];
        let screens = [
            bug_screen(),
            plain_screen(),
            vec![create_field("labels", "Labels", false)],
        ];
        let mut last_answered = false;
        for at in order {
            answer_screen(&mut model, generation, reads[at], screens[at].clone());
            last_answered |= reads[at] == third;
            let shown = view(&model);
            assert_eq!(shown.loading, !last_answered);
            if shown.loading {
                assert!(shown.fields.is_none() && !shown.can_create());
            } else {
                assert_eq!(row_names(&shown), ["Labels"]);
            }
        }
        assert_eq!(row_names(&view(&model)), ["Labels"]);
    }
}

#[test]
fn a_stale_failure_never_shows_and_the_latest_failure_does() {
    let mut model = settled(&["A-1"]);
    let (generation, first) = opened(&mut model);
    let (_, second) = read_of(&choose(&mut model, "2"));

    fail(&mut model, generation, first, 500);
    let shown = view(&model);
    assert!(shown.load_error.is_none() && shown.loading && !shown.can_create());

    fail(&mut model, generation, second, 503);
    assert_eq!(
        view(&model).load_error.as_deref(),
        Some("Jira answered 503. Boom")
    );
}

#[test]
fn a_switch_back_reads_again_and_the_earlier_read_of_that_type_is_stale() {
    let mut model = settled(&["A-1"]);
    let (generation, first_task) = opened(&mut model);
    let (_, story) = read_of(&choose(&mut model, "2"));
    let back = choose(&mut model, "1");
    let (id, second_task) = read_of(&back);
    assert_eq!(id, "1");
    assert_eq!(
        back.iter()
            .filter(|cmd| matches!(cmd, Cmd::LoadCreateFields { .. }))
            .count(),
        1
    );
    assert_ne!(first_task, second_task);
    answer_screen(&mut model, generation, story, plain_screen());

    answer_screen(&mut model, generation, first_task, bug_screen());
    assert!(view(&model).loading, "the earlier read of Task is stale");
    assert!(!view(&model).can_create());

    answer_screen(&mut model, generation, second_task, plain_screen());
    let shown = view(&model);
    assert!(!shown.loading && shown.can_create());
    assert_eq!(row_names(&shown), ["Priority", "Due date"]);
}

fn kanban_flow() -> Vec<TypeStatuses> {
    vec![
        TypeStatuses {
            id: "1".to_string(),
            name: "Task".to_string(),
            subtask: false,
            statuses: vec![listed("Backlog", "new"), listed("Done", "done")],
        },
        TypeStatuses {
            id: "2".to_string(),
            name: "Story".to_string(),
            subtask: false,
            statuses: vec![listed("Triage", "new")],
        },
    ]
}

#[test]
fn the_kanban_footer_follows_the_chosen_type_and_not_the_create_fields_read() {
    let mut model = settled(&["A-1"]);
    let (generation, first) = opened(&mut model);
    answer_screen(&mut model, generation, first, plain_screen());
    answer_landing(
        &mut model,
        generation,
        Ok(board("kanban")),
        Ok(kanban_flow()),
    );
    assert_eq!(
        view(&model).landing.as_deref(),
        Some("Created in A. It starts in Backlog.")
    );

    let (_, story) = read_of(&choose(&mut model, "2"));
    assert!(view(&model).loading);
    assert_eq!(
        view(&model).landing.as_deref(),
        Some("Created in A. It starts in Triage."),
        "before the read answers"
    );
    fail(&mut model, generation, story, 500);
    assert_eq!(
        view(&model).landing.as_deref(),
        Some("Created in A. It starts in Triage."),
        "while the area shows an error"
    );
    choose(&mut model, "1");
    assert_eq!(
        view(&model).landing.as_deref(),
        Some("Created in A. It starts in Backlog.")
    );
}

#[test]
fn a_type_with_no_entry_or_no_status_leaves_the_footer_out_and_it_returns_on_a_type_with_one() {
    let mut model = settled(&["A-1"]);
    let (generation, first) = opened(&mut model);
    answer_screen(&mut model, generation, first, plain_screen());
    let entries = vec![
        kanban_flow().remove(0),
        TypeStatuses {
            id: "2".to_string(),
            name: "Story".to_string(),
            subtask: false,
            statuses: Vec::new(),
        },
    ];
    answer_landing(&mut model, generation, Ok(board("kanban")), Ok(entries));

    let (_, story) = read_of(&choose(&mut model, "2"));
    assert!(view(&model).landing.is_none());
    answer_screen(&mut model, generation, story, plain_screen());
    assert!(view(&model).landing.is_none() && view(&model).can_create());

    let (_, task) = read_of(&choose(&mut model, "1"));
    answer_screen(&mut model, generation, task, plain_screen());
    assert!(view(&model).landing.is_some());

    let mut missing = settled(&["A-1"]);
    let (generation, first) = opened(&mut missing);
    answer_screen(&mut missing, generation, first, plain_screen());
    answer_landing(&mut missing, generation, Ok(board("kanban")), Ok(flow()));
    let (_, story) = read_of(&choose(&mut missing, "2"));
    answer_screen(&mut missing, generation, story, plain_screen());
    assert!(view(&missing).landing.is_none() && view(&missing).can_create());
}

#[test]
fn the_scrum_footer_is_the_same_for_every_type_even_when_the_statuses_read_failed() {
    let mut model = settled(&["A-1"]);
    let (generation, first) = opened(&mut model);
    answer_screen(&mut model, generation, first, plain_screen());
    answer_landing(
        &mut model,
        generation,
        Ok(board("scrum")),
        Err(JiraError::Unreachable),
    );
    let line = "Created in A. It lands in the backlog.";
    assert_eq!(view(&model).landing.as_deref(), Some(line));
    choose(&mut model, "2");
    assert_eq!(view(&model).landing.as_deref(), Some(line));
}

#[test]
fn a_choice_while_a_create_is_in_flight_does_nothing() {
    let mut model = settled(&["A-1"]);
    let (generation, first) = opened(&mut model);
    answer_screen(&mut model, generation, first, bug_screen());
    typed(&mut model, "Fix login", "Steps");
    assert_eq!(creates(&submit(&mut model)), 1);

    let cmds = choose(&mut model, "2");

    assert!(cmds.is_empty());
    let shown = view(&model);
    assert_eq!(shown.line, "A · Task");
    assert_eq!(row_names(&shown), ["Severity", "Priority", "Assignee"]);
    assert!(shown.busy());
    assert!(main(&model).create.is_some());
}

#[test]
fn a_create_after_a_switch_holds_only_the_chosen_type_and_the_text_typed() {
    let mut model = settled(&["A-1"]);
    let (generation, first) = opened(&mut model);
    answer_screen(&mut model, generation, first, bug_screen());
    let (_, second) = read_of(&choose(&mut model, "2"));
    answer_screen(&mut model, generation, second, plain_screen());
    typed(&mut model, "Fix login", "Steps");

    let sent = submit(&mut model);

    let [Cmd::CreateIssue { issue, .. }] = sent.as_slice() else {
        panic!("expected one create");
    };
    let body = issue.body();
    let mut names: Vec<&String> = body["fields"].as_object().unwrap().keys().collect();
    names.sort();
    assert_eq!(names, ["description", "issuetype", "project", "summary"]);
    assert_eq!(body["fields"]["issuetype"]["id"], "2");
}
