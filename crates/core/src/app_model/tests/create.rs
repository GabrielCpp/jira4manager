use jira_api::{Board, CreateField, Created, FieldError, IssueType, JiraError, TypeStatuses};
use serde_json::json;

use super::{
    Shown, answer, answered, detail, flow, groups, keys, kind, listed, main, model, page, pane_key,
    request, retried_refresh, row, send, settled, shown,
};
use crate::app_model::{AppModel, Cmd, IssuesPage, Msg};
use crate::copy;
use crate::snapshot::{CreateView, FieldRow, Intent, Opens, Screen};
use crate::test_rows::create_field;

pub(super) fn level(id: &str, name: &str, level: Option<i32>, subtask: bool) -> IssueType {
    IssueType {
        id: id.to_string(),
        name: name.to_string(),
        hierarchy_level: level,
        subtask,
    }
}

pub(super) fn types() -> Vec<IssueType> {
    vec![
        kind("1", "Task"),
        kind("2", "Story"),
        level("3", "Epic", Some(1), false),
        level("4", "Sub-task", Some(-1), true),
    ]
}

fn screen(description: bool) -> Vec<CreateField> {
    let mut fields = vec![create_field("summary", "Summary", true)];
    if description {
        fields.push(create_field("description", "Description", false));
    }
    fields
}

type Landing = (
    Result<Vec<Board>, JiraError>,
    Result<Vec<TypeStatuses>, JiraError>,
);

pub(super) fn board(kind: &str) -> Vec<Board> {
    vec![Board {
        id: 1,
        name: "board".to_string(),
        kind: kind.to_string(),
    }]
}

pub(super) fn view(model: &AppModel) -> CreateView {
    main(model).create.unwrap()
}

pub(super) fn generation(cmds: &[Cmd]) -> u64 {
    cmds.iter()
        .find_map(|cmd| match cmd {
            Cmd::LoadCreateTypes { generation, .. } => Some(*generation),
            _ => None,
        })
        .unwrap()
}

pub(super) fn read_of(cmds: &[Cmd]) -> (String, u64) {
    cmds.iter()
        .find_map(|cmd| match cmd {
            Cmd::LoadCreateFields { type_id, read, .. } => Some((type_id.clone(), *read)),
            _ => None,
        })
        .unwrap()
}

pub(super) fn answer_types(
    model: &mut AppModel,
    generation: u64,
    types: Vec<IssueType>,
) -> Vec<Cmd> {
    model.update(Msg::CreateTypesLoaded {
        epoch: model.epoch,
        generation,
        result: Ok(types),
    })
}

pub(super) fn answer_screen(
    model: &mut AppModel,
    generation: u64,
    read: u64,
    fields: Vec<CreateField>,
) {
    model.update(Msg::CreateFieldsLoaded {
        epoch: model.epoch,
        generation,
        read,
        result: Ok(fields),
    });
}

pub(super) fn fail_with(model: &mut AppModel, generation: u64, read: u64, error: JiraError) {
    model.update(Msg::CreateFieldsLoaded {
        epoch: model.epoch,
        generation,
        read,
        result: Err(error),
    });
}

fn answer_fields(model: &mut AppModel, generation: u64, read: u64, description: bool) {
    answer_screen(model, generation, read, screen(description));
}

pub(super) fn answer_landing(
    model: &mut AppModel,
    generation: u64,
    boards: Result<Vec<Board>, JiraError>,
    statuses: Result<Vec<TypeStatuses>, JiraError>,
) {
    model.update(Msg::LandingLoaded {
        epoch: model.epoch,
        generation,
        boards,
        statuses,
    });
}

fn lead() -> Vec<CreateField> {
    vec![
        create_field("summary", "Summary", true),
        create_field("issuetype", "Issue Type", true),
        create_field("project", "Project", true),
        create_field("description", "Description", false),
    ]
}

pub(super) fn screen_of(fields: Vec<CreateField>) -> Vec<CreateField> {
    let mut all = lead();
    all.extend(fields);
    all
}

pub(super) fn open(fields: Vec<CreateField>) -> (AppModel, u64) {
    open_in(settled(&["A-1"]), fields)
}

pub(super) fn open_in(mut model: AppModel, fields: Vec<CreateField>) -> (AppModel, u64) {
    let generation = generation(&send(&mut model, Intent::OpenCreate));
    let (_, read) = read_of(&answer_types(&mut model, generation, types()));
    answer_screen(&mut model, generation, read, fields);
    answer_landing(&mut model, generation, Ok(board("scrum")), Ok(flow()));
    (model, generation)
}

pub(super) fn switch(model: &mut AppModel, generation: u64, id: &str, fields: Vec<CreateField>) {
    let (_, read) = read_of(&send(model, Intent::ChooseCreateType { id: id.to_owned() }));
    answer_screen(model, generation, read, fields);
}

pub(super) fn field_row(model: &AppModel, id: &str) -> FieldRow {
    view(model)
        .fields
        .unwrap()
        .rows
        .into_iter()
        .find(|row| row.id == id)
        .unwrap()
}

pub(super) fn ready(model: &mut AppModel) -> u64 {
    let cmds = send(model, Intent::OpenCreate);
    let generation = generation(&cmds);
    let cmds = answer_types(model, generation, types());
    let (_, read) = read_of(&cmds);
    answer_fields(model, generation, read, true);
    answer_landing(model, generation, Ok(board("scrum")), Ok(flow()));
    generation
}

pub(super) fn typed(model: &mut AppModel, summary: &str, description: &str) {
    send(
        model,
        Intent::SetCreateSummary {
            text: summary.to_string(),
        },
    );
    send(
        model,
        Intent::SetCreateDescription {
            text: description.to_string(),
        },
    );
}

pub(super) fn submit(model: &mut AppModel) -> Vec<Cmd> {
    send(model, Intent::SubmitCreate)
}

pub(super) fn created(model: &mut AppModel, generation: u64, key: &str) -> Vec<Cmd> {
    model.update(Msg::IssueCreated {
        epoch: model.epoch,
        generation,
        result: Ok(Created {
            key: key.to_string(),
        }),
    })
}

pub(super) fn refused(model: &mut AppModel, generation: u64, error: JiraError) -> Vec<Cmd> {
    model.update(Msg::IssueCreated {
        epoch: model.epoch,
        generation,
        result: Err(error),
    })
}

pub(super) fn sent_create(cmds: &[Cmd]) -> &jira_api::NewIssue {
    let [Cmd::CreateIssue { issue, .. }] = cmds else {
        panic!("expected one create");
    };
    issue
}

pub(super) fn creates(cmds: &[Cmd]) -> usize {
    cmds.iter()
        .filter(|cmd| matches!(cmd, Cmd::CreateIssue { .. }))
        .count()
}

pub(super) fn toast(model: &AppModel) -> Option<(String, Option<Opens>, bool)> {
    model
        .snapshot()
        .message
        .map(|message| (message.text, message.open, message.dismiss))
}

#[test]
fn opening_reads_the_types_and_the_landing_and_names_the_project_at_once() {
    let mut model = settled(&["A-1"]);

    let cmds = send(&mut model, Intent::OpenCreate);

    assert!(matches!(
        cmds.as_slice(),
        [Cmd::LoadCreateTypes { project, .. }, Cmd::LoadLanding { project: landing, .. }]
            if project == "A" && landing == "A"
    ));
    let shown = view(&model);
    assert_eq!(shown.project_key, "A");
    assert_eq!(shown.project_name, "Alpha");
    assert_eq!(shown.line, "A");
    assert!(shown.loading);
    assert!(!shown.can_create());
    assert_eq!(shown.types.len(), 0);
}

#[test]
fn a_second_open_changes_nothing_and_opening_from_no_project_opens_nothing() {
    let mut model = settled(&["A-1"]);
    let first = generation(&send(&mut model, Intent::OpenCreate));

    let again = send(&mut model, Intent::OpenCreate);

    assert!(again.is_empty());
    assert_eq!(view(&model).revision, first);
    let mut bare = AppModel::new(None);
    assert!(send(&mut bare, Intent::OpenCreate).is_empty());
    assert!(matches!(bare.snapshot().screen, Screen::Checking));
}

#[test]
fn while_the_types_read_is_out_create_is_unavailable_and_submit_sends_nothing() {
    let mut model = settled(&["A-1"]);
    send(&mut model, Intent::OpenCreate);
    typed(&mut model, "Fix login", "");

    assert!(submit(&mut model).is_empty());
    assert!(!view(&model).can_create());
}

#[test]
fn while_the_chosen_types_fields_are_out_create_is_unavailable() {
    let mut model = settled(&["A-1"]);
    let generation = generation(&send(&mut model, Intent::OpenCreate));
    answer_types(&mut model, generation, types());
    typed(&mut model, "Fix login", "");

    assert!(view(&model).loading);
    assert_eq!(creates(&submit(&mut model)), 0);
}

#[test]
fn a_failed_types_read_shows_the_error_with_try_again_and_close_still_works() {
    let mut model = settled(&["A-1"]);
    let generation = generation(&send(&mut model, Intent::OpenCreate));
    model.update(Msg::CreateTypesLoaded {
        epoch: model.epoch,
        generation,
        result: Err(JiraError::Status {
            code: 500,
            messages: vec!["Boom".to_string()],
            fields: Vec::new(),
        }),
    });
    let shown = view(&model);
    assert_eq!(shown.load_error.as_deref(), Some("Jira answered 500. Boom"));
    assert!(!shown.loading);
    assert!(!shown.can_create());
    assert_eq!(creates(&submit(&mut model)), 0);

    let again = send(&mut model, Intent::RetryCreateRead);

    assert!(matches!(again.as_slice(), [Cmd::LoadCreateTypes { .. }]));
    assert!(view(&model).loading);
    assert!(view(&model).load_error.is_none());
    send(&mut model, Intent::CloseCreate);
    assert!(main(&model).create.is_none());
}

#[test]
fn a_failed_fields_read_retries_with_a_new_read_and_drops_the_older_answer() {
    let mut model = settled(&["A-1"]);
    let generation = generation(&send(&mut model, Intent::OpenCreate));
    let (_, first) = read_of(&answer_types(&mut model, generation, types()));
    fail_with(&mut model, generation, first, JiraError::Unreachable);
    assert_eq!(
        view(&model).load_error.as_deref(),
        Some("Jira could not be reached.")
    );

    let again = send(&mut model, Intent::RetryCreateRead);
    let (id, second) = read_of(&again);

    assert_eq!(id, "1");
    assert_ne!(first, second);
    answer_fields(&mut model, generation, first, false);
    assert!(view(&model).loading);
    answer_fields(&mut model, generation, second, true);
    assert!(!view(&model).loading);
}

#[test]
fn only_level_zero_types_are_offered_in_jiras_order_and_the_first_is_selected() {
    let mut model = settled(&["A-1"]);
    ready(&mut model);

    let shown = view(&model);

    let names: Vec<_> = shown.types.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Task", "Story"]);
    assert!(shown.types[0].selected && !shown.types[1].selected);
    assert_eq!(shown.line, "A · Task");
    assert!(shown.can_create());
}

#[test]
fn a_type_with_no_level_is_offered_only_when_it_is_not_a_sub_task_and_not_epic() {
    let mut model = settled(&["A-1"]);
    let generation = generation(&send(&mut model, Intent::OpenCreate));

    answer_types(
        &mut model,
        generation,
        vec![
            level("1", "Task", None, false),
            level("2", "Epic", None, false),
            level("3", "Sub-task", None, true),
        ],
    );

    let names: Vec<_> = view(&model).types.into_iter().map(|t| t.name).collect();
    assert_eq!(names, ["Task"]);
}

#[test]
fn choosing_another_type_moves_the_line_keeps_the_text_and_reads_its_fields() {
    let mut model = settled(&["A-1"]);
    let generation = ready(&mut model);
    typed(&mut model, "Fix login", "**now**");

    let cmds = send(
        &mut model,
        Intent::ChooseCreateType {
            id: "2".to_string(),
        },
    );

    let (id, _) = read_of(&cmds);
    assert_eq!(id, "2");
    let shown = view(&model);
    assert_eq!(shown.line, "A · Story");
    assert!(shown.loading && !shown.can_create());
    answer_fields(&mut model, generation, read_of(&cmds).1, true);
    let sent = submit(&mut model);
    let issue = sent_create(&sent);
    assert_eq!(issue.type_id, "2");
    assert_eq!(issue.summary, "Fix login");
    assert_eq!(
        issue.description.as_ref().unwrap()["content"][0]["content"][0]["marks"][0]["type"],
        "strong"
    );
    assert!(
        send(
            &mut model,
            Intent::ChooseCreateType {
                id: "2".to_string()
            }
        )
        .is_empty(),
        "the chosen type is a no-op",
    );
    assert!(
        send(
            &mut model,
            Intent::ChooseCreateType {
                id: "3".to_string()
            }
        )
        .is_empty(),
        "an epic is not offered",
    );
}

#[test]
fn a_project_with_no_standard_type_shows_the_none_text_and_no_create() {
    let mut model = settled(&["A-1"]);
    let generation = generation(&send(&mut model, Intent::OpenCreate));

    answer_types(
        &mut model,
        generation,
        vec![level("3", "Epic", Some(1), false)],
    );

    let shown = view(&model);
    assert_eq!(
        shown.none.as_deref(),
        Some("A offers no standard issue type to create.")
    );
    assert!(shown.types.is_empty() && !shown.loading && !shown.can_create());
    assert!(shown.landing.is_none());
    assert!(submit(&mut model).is_empty());
    send(&mut model, Intent::CloseCreate);
    assert!(main(&model).create.is_none());
}

#[test]
fn a_screen_with_no_description_hides_the_field_and_the_request_leaves_it_out() {
    let mut model = settled(&["A-1"]);
    let generation = generation(&send(&mut model, Intent::OpenCreate));
    let (_, read) = read_of(&answer_types(&mut model, generation, types()));
    answer_fields(&mut model, generation, read, false);
    assert!(!view(&model).description_visible);
    typed(&mut model, "Fix login", "# Plan");

    let cmds = submit(&mut model);

    let issue = sent_create(&cmds);
    assert_eq!(issue.description, None);
}

#[test]
fn the_landing_line_follows_the_first_board_and_the_first_status_as_returned() {
    let mut model = settled(&["A-1"]);
    let generation = generation(&send(&mut model, Intent::OpenCreate));
    assert!(view(&model).landing.is_none(), "reading shows no line");
    answer_types(&mut model, generation, types());

    answer_landing(
        &mut model,
        generation,
        Ok(board("scrum")),
        Err(JiraError::Unreachable),
    );
    assert_eq!(
        view(&model).landing.as_deref(),
        Some("Created in A. It lands in the backlog.")
    );

    let backward = vec![TypeStatuses {
        id: "1".to_string(),
        name: "Task".to_string(),
        subtask: false,
        statuses: vec![
            listed("Zeta", "new"),
            listed("Finished", "done"),
            listed("Alpha", "new"),
        ],
    }];
    answer_landing(&mut model, generation, Ok(board("kanban")), Ok(backward));
    assert_eq!(
        view(&model).landing.as_deref(),
        Some("Created in A. It starts in Zeta.")
    );
    assert!(view(&model).can_create() || view(&model).loading);
}

#[test]
fn the_landing_line_is_left_out_when_it_cannot_name_a_place_and_create_stays_available() {
    let leave_out: Vec<Landing> = vec![
        (Err(JiraError::Unreachable), Ok(flow())),
        (Ok(Vec::new()), Ok(flow())),
        (Ok(board("simple")), Ok(flow())),
        (Ok(board("kanban")), Err(JiraError::Unreachable)),
        (Ok(board("kanban")), Ok(Vec::new())),
        (
            Ok(board("kanban")),
            Ok(vec![TypeStatuses {
                id: "1".to_string(),
                name: "Task".to_string(),
                subtask: false,
                statuses: Vec::new(),
            }]),
        ),
        (
            Ok(board("kanban")),
            Ok(vec![TypeStatuses {
                id: "1".to_string(),
                name: "Task".to_string(),
                subtask: false,
                statuses: vec![listed("Working", "indeterminate"), listed("Done", "done")],
            }]),
        ),
        (
            Ok(board("kanban")),
            Ok(vec![TypeStatuses {
                id: "1".to_string(),
                name: "Task".to_string(),
                subtask: false,
                statuses: vec![listed("Working", "indeterminate"), listed("Zeta", "new")],
            }]),
        ),
    ];
    for (boards, statuses) in leave_out {
        let mut model = settled(&["A-1"]);
        let generation = generation(&send(&mut model, Intent::OpenCreate));
        let (_, read) = read_of(&answer_types(&mut model, generation, types()));
        answer_fields(&mut model, generation, read, true);
        answer_landing(&mut model, generation, boards, statuses);

        let shown = view(&model);

        assert!(shown.landing.is_none());
        assert!(shown.can_create());
    }
}

#[test]
fn changing_type_recomputes_the_landing_line_from_the_new_types_entry() {
    let mut model = settled(&["A-1"]);
    let generation = generation(&send(&mut model, Intent::OpenCreate));
    let (_, read) = read_of(&answer_types(&mut model, generation, types()));
    answer_fields(&mut model, generation, read, true);
    let entries = vec![
        TypeStatuses {
            id: "1".to_string(),
            name: "Task".to_string(),
            subtask: false,
            statuses: vec![listed("To Do", "new")],
        },
        TypeStatuses {
            id: "2".to_string(),
            name: "Story".to_string(),
            subtask: false,
            statuses: vec![listed("Idea", "new")],
        },
    ];
    answer_landing(&mut model, generation, Ok(board("kanban")), Ok(entries));
    assert_eq!(
        view(&model).landing.as_deref(),
        Some("Created in A. It starts in To Do.")
    );

    send(
        &mut model,
        Intent::ChooseCreateType {
            id: "2".to_string(),
        },
    );

    assert_eq!(
        view(&model).landing.as_deref(),
        Some("Created in A. It starts in Idea.")
    );
}

#[test]
fn closing_sends_nothing_and_opening_again_starts_a_fresh_dialog() {
    let mut model = settled(&["A-1"]);
    let first = ready(&mut model);
    typed(&mut model, "Fix login", "text");

    let closed = send(&mut model, Intent::CloseCreate);
    assert!(closed.is_empty());
    assert!(main(&model).create.is_none());
    let second = generation(&send(&mut model, Intent::OpenCreate));

    assert_ne!(first, second);
    assert!(view(&model).loading);
    assert_eq!(view(&model).line, "A");
    assert!(submit(&mut model).is_empty());
}

#[test]
fn a_late_answer_of_a_closed_or_older_dialog_changes_nothing() {
    let mut model = settled(&["A-1"]);
    let old = generation(&send(&mut model, Intent::OpenCreate));
    send(&mut model, Intent::CloseCreate);
    let new = generation(&send(&mut model, Intent::OpenCreate));

    let late = answer_types(&mut model, old, types());

    assert!(late.is_empty());
    assert!(view(&model).loading);
    assert_eq!(view(&model).types.len(), 0);
    assert_ne!(old, new);
}

#[test]
fn create_sends_one_request_with_the_trimmed_summary_the_type_and_the_description() {
    let mut model = settled(&["A-1"]);
    let generation = ready(&mut model);
    typed(&mut model, "  Fix login  ", "# Plan\n\nShip **now**");

    let cmds = submit(&mut model);

    let [
        Cmd::CreateIssue {
            issue,
            generation: sent,
            ..
        },
    ] = cmds.as_slice()
    else {
        panic!("expected one create");
    };
    assert_eq!(*sent, generation);
    assert_eq!(issue.project_key, "A");
    assert_eq!(issue.type_id, "1");
    assert_eq!(issue.summary, "Fix login");
    let description = issue.description.as_ref().unwrap();
    assert_eq!(description["content"][0]["type"], "heading");
    assert_eq!(
        description["content"][1]["content"][1]["marks"][0]["type"],
        "strong"
    );
    assert!(view(&model).busy());
}

#[test]
fn a_blank_description_is_left_out_of_the_request() {
    let mut model = settled(&["A-1"]);
    ready(&mut model);
    typed(&mut model, "Fix login", "  \n ");

    let cmds = submit(&mut model);

    let issue = sent_create(&cmds);
    assert_eq!(issue.description, None);
}

#[test]
fn a_construct_outside_the_subset_is_sent_as_the_literal_text_typed() {
    let mut model = settled(&["A-1"]);
    ready(&mut model);
    typed(&mut model, "Fix login", "| a | b |\n|---|---|\n| 1 | 2 |");

    let cmds = submit(&mut model);

    let issue = sent_create(&cmds);
    assert_eq!(
        issue.description.as_ref().unwrap()["content"][0]["content"][0],
        json!({ "type": "text", "text": "| a | b |" })
    );
}

#[test]
fn while_sending_a_second_press_sends_nothing_and_close_does_nothing() {
    let mut model = settled(&["A-1"]);
    let generation = ready(&mut model);
    typed(&mut model, "Fix login", "");
    assert_eq!(creates(&submit(&mut model)), 1);

    assert!(submit(&mut model).is_empty());
    assert!(send(&mut model, Intent::CloseCreate).is_empty());
    assert!(
        send(
            &mut model,
            Intent::ChooseCreateType {
                id: "2".to_string()
            }
        )
        .is_empty()
    );
    assert!(view(&model).busy());
    assert_eq!(view(&model).revision, generation);
}

#[test]
fn a_blank_summary_marks_the_field_names_the_type_and_sends_nothing() {
    let mut model = settled(&["A-1"]);
    let generation = ready(&mut model);
    typed(&mut model, "   ", "text");

    assert!(submit(&mut model).is_empty());

    let shown = view(&model);
    assert!(shown.mark.is_some());
    assert_eq!(shown.mark.as_deref(), Some("A requires Summary on a Task"));
    send(
        &mut model,
        Intent::SetCreateDescription {
            text: "more".to_string(),
        },
    );
    assert!(
        view(&model).mark.is_some(),
        "typing in Description keeps the mark"
    );
    let cmds = send(
        &mut model,
        Intent::ChooseCreateType {
            id: "2".to_string(),
        },
    );
    assert!(
        view(&model).mark.is_none(),
        "a switch clears the mark and its message"
    );
    let (_, read) = read_of(&cmds);
    answer_fields(&mut model, generation, read, true);
    assert!(submit(&mut model).is_empty());
    assert_eq!(
        view(&model).mark.as_deref(),
        Some("A requires Summary on a Story")
    );
    send(
        &mut model,
        Intent::SetCreateSummary {
            text: "x".to_string(),
        },
    );
    let cleared = view(&model);
    assert!(cleared.mark.is_none());
}

#[test]
fn the_key_closes_the_dialog_adds_the_row_once_without_a_search_and_toasts() {
    let mut model = model();
    answer(&mut model, "A", 1, super::to_do_page(&["A-1", "A-2"]));
    let generation = ready(&mut model);
    typed(&mut model, "Fix login", "");
    submit(&mut model);

    let cmds = created(&mut model, generation, "A-9");

    assert!(matches!(cmds.as_slice(), [Cmd::StartTimer { .. }]));
    assert!(main(&model).create.is_none());
    assert_eq!(keys(&model), ["A-1", "A-2", "A-9"]);
    let group = &groups(&model)[0];
    assert_eq!(super::head_count(&group.head), 3);
    let added = group.rows.last().unwrap();
    assert_eq!(added.summary, "Fix login");
    assert_eq!(added.issue_type.as_deref(), Some("Task"));
    assert_eq!(added.priority, None);
    assert_eq!(
        toast(&model),
        Some((
            "Created A-9.".to_string(),
            Some(Opens::Issue("A-9".to_string())),
            false
        ))
    );
}

#[test]
fn the_new_row_shows_the_summary_that_was_sent_not_the_text_edited_in_flight() {
    let mut model = model();
    answer(&mut model, "A", 1, super::to_do_page(&["A-1"]));
    let generation = ready(&mut model);
    typed(&mut model, "  Fix login  ", "");
    submit(&mut model);
    send(
        &mut model,
        Intent::SetCreateSummary {
            text: "Edited while waiting".to_string(),
        },
    );

    created(&mut model, generation, "A-9");

    let shown = groups(&model);
    let added = shown[0].rows.last().unwrap();
    assert_eq!(added.key, "A-9");
    assert_eq!(added.summary, "Fix login");
}

#[test]
fn a_later_page_listing_the_new_key_keeps_one_row() {
    let mut model = settled(&["A-1"]);
    let refresh = retried_refresh(&mut model);
    let generation = ready(&mut model);
    typed(&mut model, "Fix login", "");
    submit(&mut model);
    created(&mut model, generation, "A-9");

    answered(&mut model, "A", refresh, page(&["A-1", "A-9"]));

    assert_eq!(keys(&model), ["A-1", "A-9"]);
}

#[test]
fn a_refresh_in_flight_keeps_the_new_row_when_its_page_was_read_before_the_create() {
    let mut model = settled(&["A-1"]);
    let refresh = retried_refresh(&mut model);
    let generation = ready(&mut model);
    typed(&mut model, "Fix login", "");
    submit(&mut model);
    created(&mut model, generation, "A-9");

    super::answered_listing(
        &mut model,
        "A",
        refresh,
        page(&["A-1"]),
        &[row("A-9", "To Do")],
    );

    assert_eq!(keys(&model), ["A-1", "A-9"]);
}

#[test]
fn a_status_group_that_does_not_exist_yet_appears_beside_the_others() {
    let mut model = model();
    answer(
        &mut model,
        "A",
        1,
        IssuesPage {
            rows: vec![row("A-1", "In Progress")],
            next: None,
        },
    );
    let generation = ready(&mut model);
    typed(&mut model, "Fix login", "");
    submit(&mut model);

    created(&mut model, generation, "A-9");

    let names: Vec<String> = groups(&model).iter().map(|g| g.head.name.clone()).collect();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&copy::TODO_GROUP.to_string()));
    assert_eq!(keys(&model).len(), 2);
}

#[test]
fn a_collapsed_group_expands_and_a_missing_group_appears() {
    let mut model = model();
    answer(&mut model, "A", 1, super::to_do_page(&["A-1"]));
    let id = groups(&model)[0].head.id.clone();
    send(&mut model, Intent::ToggleGroup { id });
    assert!(!groups(&model)[0].head.expanded);
    let generation = ready(&mut model);
    typed(&mut model, "Fix login", "");
    submit(&mut model);

    created(&mut model, generation, "A-9");

    assert!(groups(&model)[0].head.expanded);
    assert_eq!(keys(&model), ["A-1", "A-9"]);
}

#[test]
fn an_empty_project_gives_way_to_the_group_of_the_first_status() {
    let mut model = settled(&[]);
    assert!(matches!(shown(&model).1, Shown::Empty { .. }));
    let generation = ready(&mut model);
    typed(&mut model, "Fix login", "");
    submit(&mut model);

    created(&mut model, generation, "A-9");

    assert_eq!(keys(&model), ["A-9"]);
    assert_eq!(groups(&model)[0].head.name, copy::TODO_GROUP);
}

#[test]
fn a_filter_that_hides_the_new_issue_shows_the_hidden_toast_and_keeps_the_filtered_empty_state() {
    let mut model = settled(&["A-1"]);
    send(
        &mut model,
        Intent::SetFilterText {
            text: "A-1".to_string(),
        },
    );
    let generation = ready(&mut model);
    typed(&mut model, "Fix login", "");
    submit(&mut model);

    created(&mut model, generation, "A-9");

    assert_eq!(keys(&model), ["A-1"]);
    assert_eq!(
        toast(&model).map(|(text, _, _)| text),
        Some("Created A-9. Hidden by the current filters.".to_string())
    );
}

#[test]
fn filters_hiding_every_loaded_issue_keep_the_filtered_empty_state_with_clear() {
    let mut model = settled(&["A-1"]);
    send(
        &mut model,
        Intent::SetFilterText {
            text: "zzz".to_string(),
        },
    );
    let generation = ready(&mut model);
    typed(&mut model, "Fix login", "");
    submit(&mut model);

    created(&mut model, generation, "A-9");

    assert!(matches!(shown(&model).1, Shown::NoMatch { .. }));
    assert!(main(&model).issues.unwrap().toolbar.filters.clear.is_some());
}

#[test]
fn a_type_with_no_statuses_entry_is_not_placed_and_the_toast_is_plain() {
    let mut model = settled(&["A-1"]);
    let generation = generation(&send(&mut model, Intent::OpenCreate));
    let (_, read) = read_of(&answer_types(&mut model, generation, types()));
    answer_fields(&mut model, generation, read, true);
    answer_landing(
        &mut model,
        generation,
        Ok(board("scrum")),
        Err(JiraError::Unreachable),
    );
    typed(&mut model, "Fix login", "");
    submit(&mut model);

    created(&mut model, generation, "A-9");

    assert_eq!(keys(&model), ["A-1"]);
    assert_eq!(
        toast(&model).map(|(text, _, _)| text),
        Some("Created A-9.".to_string())
    );
}

#[test]
fn a_first_status_that_is_not_new_leaves_the_footer_out_and_the_row_goes_to_the_first_new_status() {
    let mut model = settled(&["A-1"]);
    let generation = generation(&send(&mut model, Intent::OpenCreate));
    let (_, read) = read_of(&answer_types(&mut model, generation, types()));
    answer_fields(&mut model, generation, read, true);
    let flow = vec![TypeStatuses {
        id: "1".to_string(),
        name: "Task".to_string(),
        subtask: false,
        statuses: vec![
            listed("En cours", "indeterminate"),
            listed("A faire", "new"),
        ],
    }];
    answer_landing(&mut model, generation, Ok(board("kanban")), Ok(flow));
    assert!(view(&model).landing.is_none());
    assert!(view(&model).can_create());
    typed(&mut model, "Fix login", "");
    submit(&mut model);

    created(&mut model, generation, "A-9");

    assert_eq!(keys(&model), ["A-1", "A-9"]);
}

#[test]
fn the_toast_open_opens_the_pane_of_an_issue_the_filters_hide() {
    let mut model = settled(&["A-1"]);
    send(
        &mut model,
        Intent::SetFilterText {
            text: "A-1".to_string(),
        },
    );
    let generation = ready(&mut model);
    typed(&mut model, "Fix login", "");
    submit(&mut model);
    created(&mut model, generation, "A-9");

    let cmds = send(
        &mut model,
        Intent::OpenCreated {
            key: "A-9".to_string(),
        },
    );

    assert!(toast(&model).is_none());
    assert!(matches!(
        cmds.as_slice(),
        [Cmd::ReadIssue { key, .. }, Cmd::LoadTransitions { .. }, Cmd::ReadComments { .. }] if key == "A-9"
    ));
    assert_eq!(main(&model).pane.unwrap().key, "A-9");
}

#[test]
fn the_toast_open_opens_the_pane_of_an_issue_that_was_never_placed_in_the_list() {
    let mut model = settled(&["A-1"]);
    let generation = generation(&send(&mut model, Intent::OpenCreate));
    let (_, read) = read_of(&answer_types(&mut model, generation, types()));
    answer_fields(&mut model, generation, read, true);
    answer_landing(
        &mut model,
        generation,
        Ok(board("scrum")),
        Err(JiraError::Unreachable),
    );
    typed(&mut model, "Fix login", "");
    submit(&mut model);
    created(&mut model, generation, "A-9");
    assert_eq!(keys(&model), ["A-1"]);

    let cmds = send(
        &mut model,
        Intent::OpenCreated {
            key: "A-9".to_string(),
        },
    );

    assert!(toast(&model).is_none());
    assert!(matches!(
        cmds.as_slice(),
        [Cmd::ReadIssue { key, .. }, Cmd::LoadTransitions { .. }, Cmd::ReadComments { .. }] if key == "A-9"
    ));
    assert_eq!(pane_key(&model).as_deref(), Some("A-9"));
    let read = model.pane.as_ref().unwrap().generation;
    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation: read,
        result: Ok(detail("A-9", "Fix login")),
    });
    let pane = main(&model).pane.unwrap();
    assert_eq!(pane.title.as_deref(), Some("Fix login"));
    assert_eq!(pane.status, "To Do");
}

#[test]
fn a_second_toast_replaces_the_first_and_the_first_timer_no_longer_clears_it() {
    let mut model = settled(&["A-1"]);
    let first = ready(&mut model);
    typed(&mut model, "One", "");
    submit(&mut model);
    let Some(Cmd::StartTimer {
        generation: first_timer,
        ..
    }) = created(&mut model, first, "A-8").into_iter().next()
    else {
        panic!("a timer");
    };
    let second = ready(&mut model);
    typed(&mut model, "Two", "");
    submit(&mut model);
    let Some(Cmd::StartTimer {
        generation: second_timer,
        duration,
    }) = created(&mut model, second, "A-9").into_iter().next()
    else {
        panic!("a timer");
    };

    assert_eq!(duration, copy::CREATE_TOAST_TIME);
    model.update(Msg::Timer {
        generation: first_timer,
    });
    assert_eq!(
        toast(&model).unwrap().1,
        Some(Opens::Issue("A-9".to_string()))
    );
    model.update(Msg::Timer {
        generation: second_timer,
    });
    assert!(toast(&model).is_none());
}

#[test]
fn a_refusal_shows_its_text_keeps_every_value_and_the_next_press_sends_one_new_request() {
    let cases = [
        (
            JiraError::Status {
                code: 400,
                messages: Vec::new(),
                fields: vec![FieldError {
                    id: "severity".to_string(),
                    text: "Severity is required.".to_string(),
                }],
            },
            "Jira answered 400. severity: Severity is required.",
        ),
        (
            JiraError::Status {
                code: 400,
                messages: vec!["General".to_string()],
                fields: vec![FieldError {
                    id: "a".to_string(),
                    text: "b".to_string(),
                }],
            },
            "Jira answered 400. General a: b",
        ),
        (
            JiraError::Status {
                code: 400,
                messages: Vec::new(),
                fields: Vec::new(),
            },
            "Jira answered 400.",
        ),
        (
            JiraError::Plain {
                code: 502,
                line: "Bad gateway".to_string(),
            },
            "Jira answered 502: Bad gateway",
        ),
        (JiraError::Unreachable, "Jira could not be reached."),
        (JiraError::rate_limited(Some(3)), "Jira answered 429."),
    ];
    for (error, text) in cases {
        let mut model = settled(&["A-1"]);
        let generation = ready(&mut model);
        typed(&mut model, "Fix login", "body");
        submit(&mut model);

        refused(&mut model, generation, error);

        let shown = view(&model);
        assert_eq!(shown.error.as_deref(), Some(text));
        assert!(!shown.busy() && shown.can_create());
        assert_eq!(keys(&model), ["A-1"]);
        assert_eq!(shown.line, "A · Task");
        let again = submit(&mut model);
        assert_eq!(creates(&again), 1);
        assert!(view(&model).error.is_none());
    }
}

#[test]
fn typing_after_a_refusal_keeps_the_error_until_create_is_pressed_again() {
    let mut model = settled(&["A-1"]);
    let generation = ready(&mut model);
    typed(&mut model, "Fix login", "");
    submit(&mut model);
    refused(&mut model, generation, JiraError::Unreachable);

    send(
        &mut model,
        Intent::SetCreateSummary {
            text: "Fix login now".to_string(),
        },
    );

    assert!(view(&model).error.is_some());
    send(&mut model, Intent::CloseCreate);
    assert!(main(&model).create.is_none());
}

#[test]
fn a_blank_summary_after_a_refusal_clears_the_error_and_marks_the_field() {
    let mut model = settled(&["A-1"]);
    let generation = ready(&mut model);
    typed(&mut model, "Fix login", "");
    submit(&mut model);
    refused(&mut model, generation, JiraError::Unreachable);
    send(
        &mut model,
        Intent::SetCreateSummary {
            text: " ".to_string(),
        },
    );

    assert!(submit(&mut model).is_empty());

    let shown = view(&model);
    assert_eq!(shown.error.as_deref(), Some("A requires Summary on a Task"));
    assert!(shown.mark.is_some());
}

#[test]
fn a_401_on_the_create_ends_the_session_like_every_other_401() {
    let mut model = settled(&["A-1"]);
    let generation = ready(&mut model);
    typed(&mut model, "Fix login", "");
    submit(&mut model);

    model.update(Msg::IssueCreated {
        epoch: model.epoch,
        generation,
        result: Err(JiraError::Plain {
            code: 401,
            line: "Unauthorized".to_string(),
        }),
    });

    assert!(matches!(model.snapshot().screen, Screen::SignIn(_)));
}

#[test]
fn a_401_on_a_landing_or_types_read_ends_the_session() {
    let mut model = settled(&["A-1"]);
    let generation = generation(&send(&mut model, Intent::OpenCreate));

    answer_landing(
        &mut model,
        generation,
        Err(JiraError::Unreachable),
        Err(JiraError::status(401, Vec::new())),
    );

    assert!(matches!(model.snapshot().screen, Screen::SignIn(_)));
}

#[test]
fn the_dialog_is_gone_after_a_sign_out() {
    let mut model = settled(&["A-1"]);
    ready(&mut model);

    send(&mut model, Intent::SignOut);

    assert!(!matches!(model.snapshot().screen, Screen::Main(_)));
    let _ = (
        request("t"),
        row("A-1", "To Do"),
        IssuesPage {
            rows: Vec::new(),
            next: None,
        },
    );
}
