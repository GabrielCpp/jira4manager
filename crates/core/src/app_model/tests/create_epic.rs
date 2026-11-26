use jira_api::{Created, IssueRow, IssueType, JiraError};

use super::{main, model, select, send, server_error, sign_in};
use crate::app_model::{AppModel, Cmd, EpicsOpened, Gathered, IssuesPage, Msg};
use crate::copy;
use crate::snapshot::{
    CreateReturn, EpicRowView, EpicsContent, EpicsView, Intent, NewEpic, Opens, ProgressView,
    Screen, ViewKind,
};
use crate::state::issues::{ISSUE_CAP, IssueList};
use crate::test_rows::row_with;

const EARLIER: &str = "2026-01-01T10:00:00.000+0000";
const LATER: &str = "2026-01-02T10:00:00.000+0000";

fn level_one(id: &str, name: &str) -> IssueType {
    IssueType {
        id: id.to_owned(),
        name: name.to_owned(),
        hierarchy_level: Some(1),
        subtask: false,
    }
}

fn epic(key: &str, updated: &str) -> IssueRow {
    let mut row = row_with(key, &format!("Summary of {key}"), "To Do");
    row.fields.updated = updated.to_owned();
    row
}

fn load_of(cmds: &[Cmd]) -> Option<u64> {
    cmds.iter().find_map(|cmd| match cmd {
        Cmd::LoadEpics { generation, .. } => Some(*generation),
        _ => None,
    })
}

fn show_epics(model: &mut AppModel) -> u64 {
    let cmds = send(
        model,
        Intent::ShowView {
            view: ViewKind::Epics,
        },
    );
    load_of(&cmds).unwrap()
}

fn types_read(model: &mut AppModel, project: &str, types: Vec<IssueType>) {
    model.update(Msg::EpicTypesRead {
        epoch: model.epoch,
        project: project.to_owned(),
        types,
    });
}

fn load_answered(
    model: &mut AppModel,
    project: &str,
    generation: u64,
    result: Result<EpicsOpened, JiraError>,
) {
    model.update(Msg::EpicsOpened {
        epoch: model.epoch,
        project: project.to_owned(),
        generation,
        result,
    });
}

fn listing(rows: Vec<IssueRow>, capped: bool) -> EpicsOpened {
    let mut list = IssueList::default();
    list.append(IssuesPage { rows, next: None }, 0);
    EpicsOpened::Listed {
        type_ids: vec!["10".to_owned()],
        gathered: Gathered { list, capped },
    }
}

fn listed_with(model: &mut AppModel, generation: u64, keys: &[&str]) {
    let rows = keys.iter().map(|key| epic(key, EARLIER)).collect();
    load_answered(model, "A", generation, Ok(listing(rows, false)));
}

fn typed_epics() -> (AppModel, u64) {
    let mut model = model();
    let generation = show_epics(&mut model);
    types_read(&mut model, "A", vec![level_one("10", "Epic")]);
    (model, generation)
}

fn listed_epics(keys: &[&str]) -> AppModel {
    let (mut model, generation) = typed_epics();
    listed_with(&mut model, generation, keys);
    model
}

fn epics_view(model: &AppModel) -> EpicsView {
    main(model).epics.unwrap()
}

fn rows(model: &AppModel) -> Vec<EpicRowView> {
    match epics_view(model).content {
        EpicsContent::Groups { groups, .. } => {
            groups.into_iter().flat_map(|group| group.rows).collect()
        }
        _ => Vec::new(),
    }
}

fn keys(model: &AppModel) -> Vec<String> {
    rows(model).into_iter().map(|row| row.key).collect()
}

fn open(model: &mut AppModel, opener: &str) -> Vec<Cmd> {
    send(
        model,
        Intent::OpenEpicCreate {
            opener: Some(opener.to_owned()),
        },
    )
}

fn row_read(model: &mut AppModel, project: &str, result: Result<IssueRow, JiraError>) -> Vec<Cmd> {
    model.update(Msg::NewEpicRead {
        epoch: model.epoch,
        project: project.to_owned(),
        key: "A-9".to_owned(),
        result,
    })
}

fn new_row(model: &mut AppModel, project: &str) -> Vec<Cmd> {
    row_read(model, project, Ok(epic("A-9", LATER)))
}

fn sent(model: &mut AppModel) -> u64 {
    let cmds = open(model, "epics-new-epic");
    let [
        Cmd::LoadCreateFields {
            generation, read, ..
        },
    ] = cmds.as_slice()
    else {
        panic!("expected one screen read");
    };
    let (generation, read) = (*generation, *read);
    model.update(Msg::CreateFieldsLoaded {
        epoch: model.epoch,
        generation,
        read,
        result: Ok(Vec::new()),
    });
    send(
        model,
        Intent::SetCreateSummary {
            text: "Checkout".to_owned(),
        },
    );
    let cmds = send(model, Intent::SubmitCreate);
    assert!(matches!(cmds.as_slice(), [Cmd::CreateIssue { .. }]));
    generation
}

fn create_answered(
    model: &mut AppModel,
    generation: u64,
    result: Result<Created, JiraError>,
) -> Vec<Cmd> {
    model.update(Msg::IssueCreated {
        epoch: model.epoch,
        generation,
        result,
    })
}

fn made(model: &mut AppModel, generation: u64) -> Vec<Cmd> {
    create_answered(
        model,
        generation,
        Ok(Created {
            key: "A-9".to_owned(),
        }),
    )
}

#[test]
fn new_epic_is_disabled_until_the_types_answer_and_stays_enabled_over_later_failures() {
    let mut model = model();
    let generation = show_epics(&mut model);
    assert_eq!(epics_view(&model).new_epic, NewEpic::Disabled);
    assert!(open(&mut model, "epics-new-epic").is_empty());
    model.update(Msg::EpicTypesRead {
        epoch: model.epoch + 1,
        project: "A".to_owned(),
        types: vec![level_one("10", "Epic")],
    });
    assert_eq!(epics_view(&model).new_epic, NewEpic::Disabled);

    types_read(&mut model, "A", vec![level_one("10", "Epic")]);
    assert_eq!(epics_view(&model).content, EpicsContent::Loading);
    assert_eq!(epics_view(&model).new_epic, NewEpic::Enabled);

    load_answered(&mut model, "A", generation, Err(server_error()));
    assert!(matches!(
        epics_view(&model).content,
        EpicsContent::Failed(_)
    ));
    assert_eq!(epics_view(&model).new_epic, NewEpic::Enabled);
}

#[test]
fn a_failed_first_types_read_keeps_new_epic_disabled_until_try_again_answers() {
    let mut model = model();
    let generation = show_epics(&mut model);

    load_answered(&mut model, "A", generation, Err(server_error()));

    assert_eq!(epics_view(&model).new_epic, NewEpic::Disabled);
    assert!(open(&mut model, "epics-new-epic").is_empty());
    assert!(main(&model).create.is_none());
    assert!(load_of(&send(&mut model, Intent::RetryEpics)).is_some());
    assert_eq!(epics_view(&model).new_epic, NewEpic::Disabled);
    types_read(&mut model, "A", vec![level_one("10", "Epic")]);
    assert_eq!(epics_view(&model).new_epic, NewEpic::Enabled);
}

#[test]
fn a_refresh_keeps_the_cached_type_until_an_answer_names_none() {
    let mut model = listed_epics(&["A-1"]);

    let generation = load_of(&send(&mut model, Intent::Refresh)).unwrap();
    assert_eq!(epics_view(&model).new_epic, NewEpic::Enabled);
    load_answered(&mut model, "A", generation, Err(server_error()));
    assert_eq!(epics_view(&model).new_epic, NewEpic::Enabled);

    let generation = load_of(&send(&mut model, Intent::Refresh)).unwrap();
    types_read(&mut model, "A", Vec::new());
    assert_eq!(epics_view(&model).new_epic, NewEpic::Absent);
    assert!(open(&mut model, "epics-new-epic").is_empty());
    load_answered(&mut model, "A", generation, Ok(EpicsOpened::NoType));
    assert_eq!(epics_view(&model).content, EpicsContent::NoType);
    assert_eq!(epics_view(&model).new_epic, NewEpic::Absent);
    assert!(main(&model).create.is_none());
}

#[test]
fn the_dialog_opens_on_the_first_level_one_type_with_one_screen_read() {
    let mut model = model();
    show_epics(&mut model);
    types_read(
        &mut model,
        "A",
        vec![level_one("7", "Initiative"), level_one("8", "Epic")],
    );
    assert!(send(&mut model, Intent::OpenCreate).is_empty());
    assert!(main(&model).create.is_none());

    let cmds = open(&mut model, "epics-new-epic");

    assert!(matches!(
        cmds.as_slice(),
        [Cmd::LoadCreateFields { project, type_id, .. }] if project == "A" && type_id == "7"
    ));
    let dialog = main(&model).create.unwrap();
    assert_eq!(dialog.heading, "Alpha › New epic");
    assert_eq!(dialog.line, "A · Initiative");
    assert_eq!(dialog.types, vec![]);
    assert_eq!(dialog.landing, None);
    assert_eq!(dialog.outcome, None);
    assert!(open(&mut model, "epics-empty-new-epic").is_empty());
    assert_eq!(main(&model).create.unwrap().revision, dialog.revision);
}

#[test]
fn the_issues_view_opens_no_epic_dialog() {
    let mut model = listed_epics(&["A-1"]);
    send(
        &mut model,
        Intent::ShowView {
            view: ViewKind::Issues,
        },
    );

    assert!(open(&mut model, "epics-new-epic").is_empty());

    assert!(main(&model).create.is_none());
}

#[test]
fn cancel_returns_to_the_opener_and_names_no_epic() {
    let mut model = listed_epics(&["A-1"]);
    open(&mut model, "epic-A-1");
    assert_eq!(main(&model).create_return, None);

    send(&mut model, Intent::CloseCreate);

    let first = main(&model).create_return.unwrap();
    assert_eq!(first.opener.as_deref(), Some("epic-A-1"));
    assert_eq!(first.created, None);
    open(&mut model, "epic-A-1");
    send(&mut model, Intent::CloseCreate);
    assert!(main(&model).create_return.unwrap().serial > first.serial);
}

#[test]
fn an_epic_made_here_closes_the_dialog_toasts_and_reads_the_row_before_listing_it() {
    let mut model = listed_epics(&["A-1"]);
    let generation = sent(&mut model);

    let cmds = made(&mut model, generation);

    assert!(matches!(
        cmds.as_slice(),
        [Cmd::ReadNewEpic { project, key, .. }, Cmd::StartTimer { duration, .. }]
            if project == "A" && key == "A-9" && *duration == copy::CREATE_TOAST_TIME
    ));
    assert!(main(&model).create.is_none());
    assert_eq!(keys(&model), ["A-1"]);
    let toast = model.snapshot().message.unwrap();
    assert_eq!(toast.text, "Created A-9.");
    assert_eq!(
        toast.open,
        Some(Opens::Epic {
            project: "A".to_owned(),
            key: "A-9".to_owned(),
        })
    );
    let returned = main(&model).create_return.unwrap();
    assert_eq!(returned.opener.as_deref(), Some("epics-new-epic"));
    assert_eq!(returned.created.as_deref(), Some("A-9"));
}

#[test]
fn an_epic_answered_after_the_user_left_names_its_project_and_returns_nowhere() {
    let mut model = listed_epics(&["A-1"]);
    let generation = sent(&mut model);
    select(&mut model, "B");

    made(&mut model, generation);

    assert_eq!(model.snapshot().message.unwrap().text, "Created A-9 in A.");
    let serial = main(&model).create_return.as_ref().unwrap().serial;
    assert_eq!(
        main(&model).create_return,
        Some(CreateReturn {
            serial,
            opener: None,
            created: None,
        })
    );
}

#[test]
fn a_new_row_shows_first_in_its_group_opens_it_and_counts_no_issues() {
    let mut model = listed_epics(&["A-1", "A-2"]);
    let group = match epics_view(&model).content {
        EpicsContent::Groups { groups, .. } => groups[0].head.id.clone(),
        other => panic!("expected groups, got {other:?}"),
    };
    send(&mut model, Intent::ToggleGroup { id: group });
    assert_eq!(keys(&model), Vec::<String>::new());

    let cmds = new_row(&mut model, "A");

    assert!(cmds.is_empty());
    assert_eq!(keys(&model)[0], "A-9");
    assert_eq!(keys(&model).len(), 3);
    assert_eq!(epics_view(&model).count.as_deref(), Some("3 epics"));
    assert_eq!(rows(&model)[0].progress, ProgressView::NoIssues);
}

#[test]
fn a_new_row_replaces_the_empty_state() {
    let mut model = listed_epics(&[]);
    assert!(matches!(
        epics_view(&model).content,
        EpicsContent::Empty { .. }
    ));

    new_row(&mut model, "A");

    assert_eq!(keys(&model), ["A-9"]);
}

#[test]
fn a_new_row_joins_a_capped_list_without_dropping_a_row() {
    let (mut model, generation) = typed_epics();
    let full = (1..=ISSUE_CAP)
        .map(|at| epic(&format!("A-{}", at + 100), EARLIER))
        .collect();
    load_answered(&mut model, "A", generation, Ok(listing(full, true)));

    new_row(&mut model, "A");

    assert_eq!(keys(&model).len(), ISSUE_CAP + 1);
    assert_eq!(keys(&model)[0], "A-9");
    assert_eq!(epics_view(&model).count.as_deref(), Some("1,000+ epics"));
}

#[test]
fn a_new_row_outlives_the_older_answer_of_a_refresh_in_flight() {
    let mut model = listed_epics(&["A-1"]);
    let generation = load_of(&send(&mut model, Intent::Refresh)).unwrap();

    new_row(&mut model, "A");
    assert_eq!(keys(&model), ["A-9", "A-1"]);
    listed_with(&mut model, generation, &["A-1"]);

    assert_eq!(keys(&model), ["A-9", "A-1"]);
    let generation = load_of(&send(&mut model, Intent::Refresh)).unwrap();
    listed_with(&mut model, generation, &["A-1"]);
    assert_eq!(keys(&model), ["A-1"]);
}

#[test]
fn a_new_row_after_a_failed_refresh_shows_and_is_not_held() {
    let mut model = listed_epics(&["A-1"]);
    let generation = load_of(&send(&mut model, Intent::Refresh)).unwrap();
    load_answered(&mut model, "A", generation, Err(server_error()));

    assert!(new_row(&mut model, "A").is_empty());

    assert_eq!(keys(&model), ["A-9", "A-1"]);
    let generation = load_of(&send(&mut model, Intent::Refresh)).unwrap();
    listed_with(&mut model, generation, &["A-1"]);
    assert_eq!(keys(&model), ["A-1"]);
}

#[test]
fn a_new_row_during_the_first_load_is_listed_once_when_it_lands() {
    for answer in [&["A-1"][..], &["A-1", "A-9"][..]] {
        let (mut model, generation) = typed_epics();

        assert!(new_row(&mut model, "A").is_empty());
        assert_eq!(epics_view(&model).content, EpicsContent::Loading);
        listed_with(&mut model, generation, answer);

        let mut shown = keys(&model);
        shown.sort();
        assert_eq!(shown, ["A-1", "A-9"]);
    }
}

#[test]
fn a_new_row_over_the_error_panel_loads_the_list_again() {
    let (mut model, generation) = typed_epics();
    load_answered(&mut model, "A", generation, Err(server_error()));

    let generation = load_of(&new_row(&mut model, "A")).unwrap();

    assert_eq!(epics_view(&model).content, EpicsContent::Loading);
    listed_with(&mut model, generation, &["A-1"]);
    assert_eq!(keys(&model), ["A-9", "A-1"]);
}

#[test]
fn a_new_row_adds_nothing_to_a_project_with_no_epic_type() {
    let mut model = model();
    let generation = show_epics(&mut model);
    types_read(&mut model, "A", Vec::new());
    load_answered(&mut model, "A", generation, Ok(EpicsOpened::NoType));

    assert!(new_row(&mut model, "A").is_empty());

    assert_eq!(epics_view(&model).content, EpicsContent::NoType);
}

#[test]
fn a_failed_row_read_reloads_the_origins_list_whatever_its_state() {
    let (mut first_load, first) = typed_epics();
    let reload = load_of(&row_read(&mut first_load, "A", Err(server_error()))).unwrap();
    assert_ne!(reload, first);

    let (mut failed, generation) = typed_epics();
    load_answered(&mut failed, "A", generation, Err(server_error()));
    assert!(load_of(&row_read(&mut failed, "A", Err(server_error()))).is_some());

    let mut shown = listed_epics(&["A-1"]);
    let reload = load_of(&row_read(&mut shown, "A", Err(server_error()))).unwrap();
    assert_eq!(keys(&shown), ["A-1"]);
    let again = load_of(&row_read(&mut shown, "A", Err(server_error()))).unwrap();
    assert_ne!(again, reload);
}

#[test]
fn a_row_read_for_a_project_not_shown_changes_only_that_projects_list() {
    let mut model = listed_epics(&["A-1"]);
    select(&mut model, "B");

    assert!(row_read(&mut model, "A", Err(server_error())).is_empty());
    assert!(new_row(&mut model, "A").is_empty());

    assert_eq!(epics_view(&model).project_key, "B");
    assert_eq!(epics_view(&model).content, EpicsContent::Loading);
    select(&mut model, "A");
    assert_eq!(keys(&model), ["A-9", "A-1"]);
}

#[test]
fn a_revoked_token_on_the_row_read_ends_the_session_and_forgets_the_epics() {
    let (mut model, _) = typed_epics();
    new_row(&mut model, "A");

    row_read(&mut model, "A", Err(JiraError::status(401, Vec::new())));

    assert!(matches!(model.snapshot().screen, Screen::SignIn(_)));
    assert_eq!(model.snapshot().message, None);
    sign_in(&mut model);
    let generation = show_epics(&mut model);
    assert_eq!(epics_view(&model).new_epic, NewEpic::Disabled);
    listed_with(&mut model, generation, &["A-1"]);
    assert_eq!(keys(&model), ["A-1"]);
}

#[test]
fn an_unreadable_success_leaves_the_outcome_unknown_and_a_status_means_nothing_was_made() {
    let cases = [
        (
            JiraError::Plain {
                code: 200,
                line: "ok".to_owned(),
            },
            copy::OUTCOME_UNKNOWN,
        ),
        (
            JiraError::Decode("no key".to_owned()),
            copy::OUTCOME_UNKNOWN,
        ),
        (JiraError::Unreachable, copy::OUTCOME_UNKNOWN),
        (JiraError::NoSuchHost, copy::OUTCOME_UNKNOWN),
        (
            JiraError::Plain {
                code: 404,
                line: "gone".to_owned(),
            },
            copy::NOTHING_CREATED,
        ),
        (JiraError::rate_limited(None), copy::NOTHING_CREATED),
        (server_error(), copy::NOTHING_CREATED),
        (
            JiraError::status(400, vec!["No.".to_owned()]),
            copy::NOTHING_CREATED,
        ),
    ];
    for (error, outcome) in cases {
        let mut model = listed_epics(&["A-1"]);
        let generation = sent(&mut model);

        let cmds = create_answered(&mut model, generation, Err(error.clone()));

        assert!(cmds.is_empty(), "{error:?}");
        let dialog = main(&model).create.unwrap();
        assert_eq!(dialog.outcome.as_deref(), Some(outcome), "{error:?}");
        assert!(dialog.error.is_some(), "{error:?}");
        assert!(dialog.can_create(), "{error:?}");
        assert_eq!(keys(&model), ["A-1"]);
        assert_eq!(model.snapshot().message, None);
    }
}

#[test]
fn open_on_the_toast_shows_the_epic_in_the_pane_before_its_row_is_listed() {
    let mut model = listed_epics(&["A-1"]);
    let generation = sent(&mut model);
    made(&mut model, generation);

    let cmds = send(
        &mut model,
        Intent::OpenCreatedEpic {
            project: "A".to_owned(),
            key: "A-9".to_owned(),
        },
    );

    assert!(
        cmds.iter()
            .any(|cmd| matches!(cmd, Cmd::ReadEpic { key, .. } if key == "A-9"))
    );
    assert_eq!(model.snapshot().message, None);
    assert_eq!(main(&model).epic_pane.unwrap().key, "A-9");
}

#[test]
fn open_on_the_toast_from_another_projects_issues_selects_the_project_and_shows_epics() {
    let mut model = listed_epics(&["A-1"]);
    let generation = sent(&mut model);
    select(&mut model, "B");
    send(
        &mut model,
        Intent::ShowView {
            view: ViewKind::Issues,
        },
    );
    made(&mut model, generation);
    new_row(&mut model, "A");

    send(
        &mut model,
        Intent::OpenCreatedEpic {
            project: "A".to_owned(),
            key: "A-9".to_owned(),
        },
    );

    assert_eq!(main(&model).view, ViewKind::Epics);
    assert_eq!(epics_view(&model).project_key, "A");
    let pane = main(&model).epic_pane.unwrap();
    assert_eq!(pane.key, "A-9");
    assert_eq!(
        rows(&model)
            .into_iter()
            .filter(|row| row.selected)
            .map(|row| row.key)
            .collect::<Vec<_>>(),
        ["A-9"]
    );
}
