use jira_api::{IssueRow, IssueType, JiraError};

use super::create::{
    answer_screen, created, level, read_of, refused, sent_create, submit, typed, view,
};
use super::{main, model, select, send, server_error, sign_in};
use crate::app_model::{AppModel, Cmd, EpicsOpened, Msg, NewRow};
use crate::copy::{self, ListPlace};
use crate::snapshot::{
    CreateReturn, EpicRowView, EpicsContent, EpicsView, Intent, ListEnd, ListEndView, ListId,
    NewEpic, Opens, ProgressView, Screen, ViewKind,
};
use crate::state::groups::ListKind;
use crate::state::paged_list::{Phase, RUN_PAGES};
use crate::test_rows::row_with;

const EARLIER: &str = "2026-01-01T10:00:00.000+0000";
const LATER: &str = "2026-01-02T10:00:00.000+0000";

pub(super) fn level_one(id: &str, name: &str) -> IssueType {
    level(id, name, Some(1), false)
}

fn epic(key: &str, updated: &str) -> IssueRow {
    let mut row = row_with(key, &format!("Summary of {key}"), "To Do");
    row.fields.updated = updated.to_owned();
    row
}

pub(super) fn load_of(cmds: &[Cmd]) -> Option<u64> {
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

pub(super) fn types_read(model: &mut AppModel, project: &str, types: Vec<IssueType>) {
    model.update(Msg::EpicTypesRead {
        epoch: model.epoch,
        project: project.to_owned(),
        types,
        standard: Vec::new(),
    });
}

pub(super) struct Listing {
    rows: Vec<IssueRow>,
    cut_off: bool,
}

pub(super) fn listing(rows: Vec<IssueRow>, cut_off: bool) -> Listing {
    Listing { rows, cut_off }
}

pub(super) fn failed_first_page(list: ListId, place: ListPlace<'_>) -> ListEndView {
    ListEndView {
        list,
        end: ListEnd::PageFailed {
            line: copy::page_failed_line(0),
            name: copy::try_again_in(place, 0),
        },
    }
}

pub(super) fn open_page(model: &AppModel, project: &str) -> Option<(u64, Option<String>)> {
    let kept = model.epic_memories.get(project)?.kept(ListKind::Open)?;
    let list = kept.restart.as_ref().unwrap_or(&kept.shown);
    let token = match &list.phase {
        Phase::Running { token, .. } => token.clone(),
        _ => None,
    };
    Some((list.generation, token))
}

pub(super) fn answer_open_page_next(
    model: &mut AppModel,
    project: &str,
    result: Result<Vec<IssueRow>, JiraError>,
    next: Option<&str>,
) -> Vec<Cmd> {
    let Some((generation, token)) = open_page(model, project) else {
        return Vec::new();
    };
    model.update(Msg::ListPage {
        epoch: model.epoch,
        project: project.to_owned(),
        list: ListId::Epics(ListKind::Open),
        generation,
        asked: model.generation,
        token,
        result: result.map(|rows| (rows, next.map(str::to_owned))),
    })
}

pub(super) fn answer_open_page(
    model: &mut AppModel,
    project: &str,
    result: Result<Vec<IssueRow>, JiraError>,
) -> Vec<Cmd> {
    answer_open_page_next(model, project, result, None)
}

pub(super) fn run_out_open_list(
    model: &mut AppModel,
    project: &str,
    rows: &[IssueRow],
) -> Vec<Cmd> {
    let mut cmds = Vec::new();
    for at in 0..RUN_PAGES {
        let page = if at == 0 { rows.to_vec() } else { Vec::new() };
        let next = format!("t{at}");
        cmds.extend(answer_open_page_next(model, project, Ok(page), Some(&next)));
    }
    cmds
}

pub(super) fn opened_without_type(
    model: &mut AppModel,
    project: &str,
    generation: u64,
) -> Vec<Cmd> {
    model.update(Msg::EpicsOpened {
        epoch: model.epoch,
        project: project.to_owned(),
        generation,
        result: Ok(EpicsOpened::NoType),
    })
}

pub(super) fn load_answered(
    model: &mut AppModel,
    project: &str,
    generation: u64,
    result: Result<Listing, JiraError>,
) -> Vec<Cmd> {
    let (opened, listed) = match result {
        Ok(listed) => (
            Ok(EpicsOpened::Listed {
                type_ids: vec!["10".to_owned()],
            }),
            Some(listed),
        ),
        Err(error) => (Err(error), None),
    };
    let mut cmds = model.update(Msg::EpicsOpened {
        epoch: model.epoch,
        project: project.to_owned(),
        generation,
        result: opened,
    });
    match listed {
        Some(Listing {
            rows,
            cut_off: true,
        }) => cmds.extend(run_out_open_list(model, project, &rows)),
        Some(Listing { rows, .. }) => cmds.extend(answer_open_page(model, project, Ok(rows))),
        None => {}
    }
    cmds
}

fn listed_with(model: &mut AppModel, generation: u64, keys: &[&str]) {
    let rows = keys.iter().map(|key| epic(key, EARLIER)).collect();
    load_answered(model, "A", generation, Ok(listing(rows, false)));
}

pub(super) fn typed_epics() -> (AppModel, u64) {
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

pub(super) fn epics_view(model: &AppModel) -> EpicsView {
    main(model).epics.unwrap()
}

pub(super) fn rows(model: &AppModel) -> Vec<EpicRowView> {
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
    model.update(Msg::NewRowRead {
        epoch: model.epoch,
        project: project.to_owned(),
        key: "A-9".to_owned(),
        of: NewRow::Epic,
        result,
    })
}

fn new_row(model: &mut AppModel, project: &str) -> Vec<Cmd> {
    row_read(model, project, Ok(epic("A-9", LATER)))
}

fn sent(model: &mut AppModel) -> u64 {
    let cmds = open(model, "epics-new-epic");
    assert!(matches!(cmds.as_slice(), [Cmd::LoadCreateFields { .. }]));
    let (_, read) = read_of(&cmds);
    let generation = view(model).revision;
    answer_screen(model, generation, read, Vec::new());
    typed(model, "Checkout", "");
    sent_create(&submit(model));
    generation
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
        standard: Vec::new(),
    });
    assert_eq!(epics_view(&model).new_epic, NewEpic::Disabled);

    types_read(&mut model, "A", vec![level_one("10", "Epic")]);
    assert_eq!(epics_view(&model).content, EpicsContent::Loading);
    assert_eq!(epics_view(&model).new_epic, NewEpic::Enabled);

    load_answered(&mut model, "A", generation, Err(server_error()));
    assert!(matches!(
        epics_view(&model).content,
        EpicsContent::Groups { groups, ends, .. }
            if groups.is_empty() && ends == [failed_first_page(
                    ListId::Epics(ListKind::Open),
                    ListPlace::Epics(ListKind::Open),
                )]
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
    let again = send(
        &mut model,
        Intent::LoadMore {
            list: ListId::Epics(ListKind::Open),
        },
    );
    assert!(load_of(&again).is_some());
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
    opened_without_type(&mut model, "A", generation);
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
    let dialog = view(&model);
    assert_eq!(dialog.heading, "Alpha › New epic");
    assert_eq!(dialog.line, "A · Initiative");
    assert_eq!(dialog.types, vec![]);
    assert_eq!(dialog.landing, None);
    assert_eq!(dialog.outcome, None);
    assert!(open(&mut model, "epics-empty-new-epic").is_empty());
    assert_eq!(view(&model).revision, dialog.revision);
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

    let cmds = created(&mut model, generation, "A-9");

    assert!(matches!(
        cmds.as_slice(),
        [Cmd::ReadNewRow { project, key, of: NewRow::Epic, .. }, Cmd::StartTimer { duration, .. }]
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

    created(&mut model, generation, "A-9");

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
fn a_new_row_joins_a_cut_off_list_and_leaves_its_end_as_it_was() {
    let (mut model, generation) = typed_epics();
    let rows = (1..=20)
        .map(|at| epic(&format!("A-{}", at + 100), EARLIER))
        .collect();
    load_answered(&mut model, "A", generation, Ok(listing(rows, true)));
    let end = ListEndView {
        list: ListId::Epics(ListKind::Open),
        end: ListEnd::More {
            line: copy::cut_off_line(20),
            name: copy::load_more_in(ListPlace::Epics(ListKind::Open), 20),
            busy: false,
        },
    };
    assert!(matches!(
        epics_view(&model).content,
        EpicsContent::Groups { ends, .. } if ends == [end.clone()]
    ));

    new_row(&mut model, "A");

    assert_eq!(keys(&model).len(), 21);
    assert_eq!(keys(&model)[0], "A-9");
    assert_eq!(
        epics_view(&model).count.as_deref(),
        Some(copy::epic_count(21, true).as_str())
    );
    let end = ListEndView {
        end: ListEnd::More {
            line: copy::cut_off_line(21),
            name: copy::load_more_in(ListPlace::Epics(ListKind::Open), 21),
            busy: false,
        },
        ..end
    };
    assert!(matches!(
        epics_view(&model).content,
        EpicsContent::Groups { ends, .. } if ends == [end]
    ));
}

#[test]
fn a_failed_first_page_offers_try_again_and_pressing_it_asks_the_page_again() {
    let (mut model, generation) = typed_epics();
    model.update(Msg::EpicsOpened {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation,
        result: Ok(EpicsOpened::Listed {
            type_ids: vec!["10".to_owned()],
        }),
    });

    answer_open_page(&mut model, "A", Err(server_error()));

    let view = epics_view(&model);
    assert_eq!(view.count.as_deref(), Some(copy::NO_COUNT));
    assert!(matches!(
        view.content,
        EpicsContent::Groups { groups, ends, .. }
            if groups.is_empty() && ends == [failed_first_page(
                    ListId::Epics(ListKind::Open),
                    ListPlace::Epics(ListKind::Open),
                )]
    ));
    let cmds = send(
        &mut model,
        Intent::LoadMore {
            list: ListId::Epics(ListKind::Open),
        },
    );
    assert!(matches!(
        cmds.as_slice(),
        [Cmd::ListPage {
            list: ListId::Epics(ListKind::Open),
            token: None,
            ..
        }]
    ));
    answer_open_page(&mut model, "A", Ok(vec![epic("A-1", EARLIER)]));
    assert_eq!(keys(&model), ["A-1"]);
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
fn a_new_row_over_a_failed_types_read_reads_the_list_again() {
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
    opened_without_type(&mut model, "A", generation);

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

        let cmds = refused(&mut model, generation, error.clone());

        assert!(cmds.is_empty(), "{error:?}");
        let dialog = view(&model);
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
    created(&mut model, generation, "A-9");

    let cmds = send(
        &mut model,
        Intent::OpenCreatedEpic {
            project: "A".to_owned(),
            key: "A-9".to_owned(),
        },
    );

    assert!(
        cmds.iter()
            .any(|cmd| matches!(cmd, Cmd::ReadIssue { key, .. } if key == "A-9"))
    );
    assert_eq!(model.snapshot().message, None);
    let pane = main(&model).pane.unwrap();
    assert_eq!(
        (pane.key.as_str(), pane.epic_parts.is_some()),
        ("A-9", true)
    );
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
    created(&mut model, generation, "A-9");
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
    let pane = main(&model).pane.unwrap();
    assert_eq!(
        (pane.key.as_str(), pane.epic_parts.is_some()),
        ("A-9", true)
    );
    assert_eq!(
        rows(&model)
            .into_iter()
            .filter(|row| row.selected)
            .map(|row| row.key)
            .collect::<Vec<_>>(),
        ["A-9"]
    );
}
