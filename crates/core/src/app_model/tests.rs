use std::collections::HashMap;

use jira_api::{
    FieldError, IssueDetail, IssueRow, IssueStatus, IssueType, JiraError, LoopbackHttp, ParentRef,
    Project, ScreenField, Site, Status, StatusCategory, StatusFields, Token, Transition,
    TypeStatuses,
};

use super::{AppModel, Cmd, DeleteReason, Msg, Opened, PageQuery};
use crate::copy::{self, ListPlace};
use crate::copy_folder::{CopyFile, Wrote};
use crate::jql::ListQuery;
use crate::snapshot::{
    GroupView, HeaderView, Indicator, Intent, IssuesState as Shown, MainView, PaneView,
    ProjectsView, Screen, ToolbarView,
};
use crate::snapshot::{ListId, ViewKind};
use crate::state::groups::{Category, ListKind};
use crate::state::issue_filter::IssueFilter;
use crate::state::kept_copy::{Keeping, KeptCopy};
use crate::test_rows::{row_with, status};

fn head_count(head: &crate::snapshot::GroupHead) -> usize {
    head.count_text.replace(',', "").parse().unwrap()
}

mod attach;
mod backlog;
mod board;
mod comments;
mod content;
mod create;
mod create_child;
mod create_defaults;
mod create_epic;
mod create_errors;
mod create_picks;
mod create_screen;
mod create_values;
mod epic_edit;
mod go_to_issue;
mod issue_lists;
mod jira_times;
mod kanban_backlog;
mod members;
mod properties;
mod property_edit;
mod remove;
mod scrum_board;
mod sprint_move;
mod switch_board;
mod title;

fn row(key: &str, status_name: &str) -> IssueRow {
    row_with(key, &format!("Summary of {key}"), status_name)
}

pub(super) struct IssuesPage {
    pub rows: Vec<IssueRow>,
}

fn page(keys: &[&str]) -> IssuesPage {
    IssuesPage {
        rows: keys.iter().map(|key| row(key, "In Progress")).collect(),
    }
}

fn done_rows(keys: &[&str]) -> IssuesPage {
    IssuesPage {
        rows: keys.iter().map(|key| row(key, "Done")).collect(),
    }
}

fn listed(name: &str, category: &str) -> Status {
    Status {
        id: name.to_string(),
        name: name.to_string(),
        status_category: Some(StatusCategory {
            key: category.to_string(),
        }),
    }
}

fn flow() -> Vec<TypeStatuses> {
    vec![TypeStatuses {
        id: "1".to_string(),
        name: "Task".to_string(),
        subtask: false,
        statuses: vec![
            listed("To Do", "new"),
            listed("In Progress", "indeterminate"),
            listed("Done", "done"),
        ],
    }]
}

fn kind(id: &str, name: &str) -> IssueType {
    IssueType {
        id: id.to_string(),
        name: name.to_string(),
        hierarchy_level: Some(0),
        subtask: false,
    }
}

fn ask_the_list(model: &mut AppModel) -> u64 {
    select(model, "B");
    select(model, "A");
    model.issues.as_ref().unwrap().generation
}

fn server_error() -> JiraError {
    JiraError::status(503, vec!["Down for maintenance.".to_owned()])
}

fn opened() -> Opened {
    Opened {
        statuses: flow(),
        types: Some(vec![kind("1", "Task")]),
        epics: HashMap::new(),
        epic_types: Some(Vec::new()),
    }
}

fn answered(model: &mut AppModel, project: &str, generation: u64, page: IssuesPage) -> Vec<Cmd> {
    answered_listing(model, project, generation, page, &[])
}

fn issues_opened(model: &mut AppModel, project: &str, generation: u64) -> Vec<Cmd> {
    model.update(Msg::IssuesOpened {
        epoch: model.epoch,
        project: project.to_string(),
        generation,
        result: Ok(opened()),
    })
}

pub(super) fn done_page(cmds: &[Cmd]) -> Option<(&ListQuery, Option<&str>)> {
    cmds.iter().find_map(|cmd| match cmd {
        Cmd::ListPage {
            list: ListId::Issues(ListKind::Done),
            query: PageQuery::Issues(query),
            token,
            ..
        } => Some((query, token.as_deref())),
        _ => None,
    })
}

fn answered_listing(
    model: &mut AppModel,
    project: &str,
    generation: u64,
    page: IssuesPage,
    more: &[IssueRow],
) -> Vec<Cmd> {
    let cmds = issues_opened(model, project, generation);
    let mut rows = page.rows;
    rows.extend(more.iter().cloned());
    echo_groups(model, cmds, &rows)
}

fn to_do_page(keys: &[&str]) -> IssuesPage {
    IssuesPage {
        rows: keys.iter().map(|key| row(key, "To Do")).collect(),
    }
}

fn jira_category(model: &AppModel, project: &str, row: &IssueRow) -> Category {
    match Category::of(&row.fields.status) {
        Category::Unknown => model
            .memories
            .get(project)
            .map_or(Category::Unknown, |memory| memory.category_of(row)),
        known => known,
    }
}

fn jira_takes(model: &AppModel, project: &str, query: &ListQuery, row: &IssueRow) -> bool {
    let in_kind = ListKind::of(jira_category(model, project, row)) == query.kind;
    let type_id = row.fields.issuetype.as_ref().map(|kind| kind.id.as_str());
    let typed = model.filters.type_ids.is_empty()
        || type_id.is_none_or(|id| query.type_ids.iter().any(|taken| taken == id));
    let worded = query
        .text
        .as_ref()
        .is_none_or(|text| text.matches(&row.key, &row.fields.summary));
    in_kind && typed && worded && query.picks.passes(row)
}

fn echo_groups(model: &mut AppModel, cmds: Vec<Cmd>, rows: &[IssueRow]) -> Vec<Cmd> {
    let mut rest = Vec::new();
    for cmd in cmds {
        let Cmd::ListPage {
            epoch,
            project,
            list,
            generation,
            asked,
            query,
            token,
            ..
        } = cmd
        else {
            rest.push(cmd);
            continue;
        };
        let PageQuery::Issues(query) = query else {
            continue;
        };
        let found = rows
            .iter()
            .filter(|row| jira_takes(model, &project, &query, row))
            .cloned()
            .collect();
        let more = model.update(Msg::ListPage {
            epoch,
            project,
            list,
            generation,
            asked,
            token,
            result: Ok((found, None)),
        });
        rest.extend(echo_groups(model, more, rows));
    }
    rest
}

pub(super) fn load_generation(model: &AppModel) -> u64 {
    model.issues.as_ref().map_or(0, |load| load.generation)
}

fn answer(model: &mut AppModel, project: &str, generation: u64, page: IssuesPage) {
    answered(model, project, generation, page);
}

fn land_page(
    model: &mut AppModel,
    cmds: &[Cmd],
    kind: ListKind,
    result: Result<(Vec<IssueRow>, Option<String>), JiraError>,
) -> Vec<Cmd> {
    let Some(Cmd::ListPage {
        epoch,
        project,
        list,
        generation,
        asked,
        token,
        ..
    }) = cmds
        .iter()
        .find(|cmd| matches!(cmd, Cmd::ListPage { list, .. } if *list == ListId::Issues(kind)))
    else {
        panic!("expected a page read of {kind:?}");
    };
    model.update(Msg::ListPage {
        epoch: *epoch,
        project: project.clone(),
        list: *list,
        generation: *generation,
        asked: *asked,
        token: token.clone(),
        result,
    })
}

fn group_page_failed(model: &mut AppModel, cmds: &[Cmd], kind: ListKind, code: u16) -> Vec<Cmd> {
    land_page(model, cmds, kind, Err(JiraError::status(code, Vec::new())))
}

fn answered_cut(
    model: &mut AppModel,
    project: &str,
    generation: u64,
    page: IssuesPage,
    next: &str,
) -> Vec<Cmd> {
    let cmds = issues_opened(model, project, generation);
    let is_progress = |cmd: &Cmd| matches!(cmd, Cmd::ListPage { list, .. } if *list == ListId::Issues(ListKind::Open));
    let (progress, others): (Vec<Cmd>, Vec<Cmd>) = cmds.into_iter().partition(is_progress);
    let mut pending = land_page(
        model,
        &progress,
        ListKind::Open,
        Ok((page.rows, Some(next.to_owned()))),
    );
    pending.extend(echo_groups(model, others, &[]));
    pending
}

fn later_page(model: &mut AppModel, pending: &[Cmd], page: IssuesPage) -> Vec<Cmd> {
    land_page(model, pending, ListKind::Open, Ok((page.rows, None)))
}

fn project(key: &str, name: &str) -> Project {
    Project {
        id: format!("id-{key}"),
        key: key.to_string(),
        name: name.to_string(),
        style: None,
        simplified: None,
    }
}

fn projects() -> Vec<Project> {
    vec![
        project("A", "Alpha"),
        project("B", "Bravo"),
        project("C", "Charlie"),
    ]
}

fn sign_in(model: &mut AppModel) {
    let site = Site::parse("acme.atlassian.net", LoopbackHttp::Refused).unwrap();
    model.enter_main(
        site,
        "me@example.com".to_string(),
        false,
        Token::new("secret"),
    );
    model.update(Msg::ProjectsLoaded {
        epoch: model.epoch,
        result: Ok(projects()),
    });
}

fn model() -> AppModel {
    let mut model = AppModel::new(None);
    sign_in(&mut model);
    model
}

fn turn_copy_on(model: &mut AppModel) {
    let site = "https://jira.example".to_owned();
    let keeping = Keeping::new(1, "/notes".into(), site, false);
    model.kept_copy = KeptCopy::On(Box::new(keeping));
}

fn copied(model: &mut AppModel, mut cmds: Vec<Cmd>) -> Vec<CopyFile> {
    let mut files = Vec::new();
    while let Some(cmd) = cmds.pop() {
        if let Cmd::WriteCopy {
            serial,
            files: written,
            ..
        } = cmd
        {
            let outcomes = vec![Ok(Wrote::Written); written.len()];
            files.extend(written);
            cmds.extend(model.update(Msg::CopyWritten { serial, outcomes }));
        }
    }
    files
}

fn settled(keys: &[&str]) -> AppModel {
    let mut model = model();
    answer(&mut model, "A", 1, page(keys));
    model
}

fn answer_shows(model: &mut AppModel, project: &str, generation: u64, expected: &[&str]) {
    answer(model, project, generation, page(expected));
    assert_eq!(keys(model), expected);
}

fn refuse(model: &mut AppModel, project: &str, generation: u64) {
    fail_with(model, project, generation, 500);
}

fn fail_with(model: &mut AppModel, project: &str, generation: u64, code: u16) {
    model.update(Msg::IssuesOpened {
        epoch: model.epoch,
        project: project.to_string(),
        generation,
        result: Err(JiraError::status(code, Vec::new())),
    });
}

fn failure_line(code: u16) -> String {
    copy::issues_failure_line(&JiraError::status(code, Vec::new()))
}

fn select(model: &mut AppModel, key: &str) {
    model.update(Msg::Intent(Intent::SelectProject {
        key: key.to_string(),
    }));
}

fn main(model: &AppModel) -> MainView {
    match model.snapshot().screen {
        Screen::Main(view) => *view,
        other => panic!("expected the main screen, got {other:?}"),
    }
}

fn shown(model: &AppModel) -> (String, Shown) {
    let view = main(model).issues.unwrap();
    (view.project_key, view.state)
}

fn toolbar(model: &AppModel) -> ToolbarView {
    main(model).issues.unwrap().toolbar
}

fn groups(model: &AppModel) -> Vec<GroupView> {
    match shown(model).1 {
        Shown::Groups { groups, .. } => groups,
        other => panic!("expected groups, got {other:?}"),
    }
}

fn ends(model: &AppModel) -> Vec<crate::snapshot::ListEndView> {
    match shown(model).1 {
        Shown::Groups { ends, .. } => ends,
        other => panic!("expected groups, got {other:?}"),
    }
}

fn group_names(model: &AppModel) -> Vec<String> {
    groups(model)
        .into_iter()
        .map(|group| group.head.name)
        .collect()
}

fn keys(model: &AppModel) -> Vec<String> {
    groups(model)
        .into_iter()
        .flat_map(|group| group.rows)
        .map(|row| row.key)
        .collect()
}

fn statuses(model: &AppModel) -> Vec<String> {
    groups(model)
        .into_iter()
        .flat_map(|group| group.rows)
        .map(|row| row.status)
        .collect()
}

fn banner(model: &AppModel) -> Option<String> {
    match shown(model).1 {
        Shown::Groups { banner, .. } | Shown::Empty { banner } => banner,
        other => panic!("expected a list, got {other:?}"),
    }
}

fn toggle(model: &mut AppModel) -> Vec<Cmd> {
    model.update(Msg::Intent(Intent::ToggleShowDone))
}

fn toggle_done(model: &mut AppModel, rows: IssuesPage) -> Vec<Cmd> {
    let cmds = toggle(model);
    let rows = rows.rows;
    echo_groups(model, cmds, &rows)
}

#[test]
fn the_sidebar_states_are_exclusive_and_the_header_and_list_follow_the_loaded_one() {
    let mut model = AppModel::new(None);
    let site = Site::parse("acme.atlassian.net", LoopbackHttp::Refused).unwrap();
    model.enter_main(
        site,
        "me@example.com".to_string(),
        false,
        Token::new("secret"),
    );
    let loading = main(&model);
    assert_eq!(loading.projects, ProjectsView::Loading);
    assert_eq!(loading.header, None);
    assert!(loading.issues.is_none());

    model.update(Msg::ProjectsLoaded {
        epoch: model.epoch,
        result: Err(JiraError::status(503, Vec::new())),
    });
    let failed = main(&model);
    assert!(matches!(failed.projects, ProjectsView::Failed(_)));
    assert_eq!(failed.header, None);
    assert!(failed.issues.is_none());

    model.update(Msg::Intent(Intent::RetryProjects));
    model.update(Msg::ProjectsLoaded {
        epoch: model.epoch,
        result: Ok(Vec::new()),
    });
    let none = main(&model);
    assert_eq!(none.projects, ProjectsView::NoProject);
    assert_eq!(none.header, None);
    assert!(none.issues.is_none());

    let loaded = main(&self::model());
    assert!(matches!(loaded.projects, ProjectsView::Loaded(_)));
    assert_eq!(
        loaded.header,
        Some(HeaderView {
            key: "A".to_string(),
            name: "Alpha".to_string(),
            view: ViewKind::Issues,
            sync: None,
            refresh: true,
            board_line: None,
            tabs: None,
        })
    );
    assert!(loaded.issues.is_some());
}

#[test]
fn a_project_reload_hides_the_header_and_the_list_until_the_projects_answer() {
    let mut model = settled(&["A-1"]);
    assert!(main(&model).header.is_some());
    model.projects = crate::state::project::ProjectsState::Loading;
    let view = main(&model);
    assert_eq!(view.header, None);
    assert!(view.issues.is_none());
}

#[test]
fn a_switch_leaves_nothing_of_the_previous_projects_list_state() {
    let mut model = settled(&["A-1", "A-2"]);
    select(&mut model, "B");
    assert_eq!(shown(&model), ("B".to_string(), Shown::Loading));

    let generation = load_generation(&model);
    refuse(&mut model, "B", generation);
    assert!(matches!(shown(&model), (_, Shown::Failed(_))));
    select(&mut model, "A");
    let (project, state) = shown(&model);
    assert_eq!(project, "A");
    assert!(matches!(state, Shown::Groups { .. }));
    select(&mut model, "C");
    assert_eq!(shown(&model), ("C".to_string(), Shown::Loading));

    let generation = load_generation(&model);
    answer(&mut model, "C", generation, page(&[]));
    assert_eq!(
        shown(&model),
        ("C".to_string(), Shown::Empty { banner: None })
    );
    select(&mut model, "B");
    assert_eq!(shown(&model), ("B".to_string(), Shown::Loading));
}

#[test]
fn a_visited_project_with_an_empty_earlier_result_shows_the_empty_state_at_once() {
    let mut model = settled(&[]);
    select(&mut model, "B");
    select(&mut model, "A");
    assert_eq!(
        shown(&model),
        ("A".to_string(), Shown::Empty { banner: None })
    );

    let generation = load_generation(&model);
    answer(&mut model, "A", generation, page(&[]));

    assert_eq!(
        shown(&model),
        ("A".to_string(), Shown::Empty { banner: None })
    );
}

#[test]
fn a_visited_project_shows_its_earlier_rows_while_the_refresh_is_out_and_then_the_refresh() {
    let mut model = settled(&["A-1"]);
    select(&mut model, "B");
    assert_eq!(shown(&model), ("B".to_string(), Shown::Loading));
    select(&mut model, "A");
    assert_eq!(keys(&model), ["A-1"]);
    assert_eq!(toolbar(&model).indicator, Indicator::Refreshing);
    let generation = load_generation(&model);
    answer_shows(&mut model, "A", generation, &["A-1", "A-2"]);
    assert_eq!(toolbar(&model).indicator, Indicator::Updated);
}

#[test]
fn a_failed_refresh_keeps_the_earlier_rows_and_offers_to_try_again() {
    let mut model = settled(&["A-1"]);
    select(&mut model, "B");
    select(&mut model, "A");
    let generation = load_generation(&model);
    refuse(&mut model, "A", generation);
    assert_eq!(keys(&model), ["A-1"]);
    assert_eq!(
        banner(&model),
        Some(copy::refresh_banner(&failure_line(500)))
    );
    assert_eq!(toolbar(&model).indicator, Indicator::RefreshFailed);

    let cmds = model.update(Msg::Intent(Intent::RetryIssues));
    assert!(matches!(
        cmds.as_slice(),
        [Cmd::LoadIssues { project, generation, .. }] if project == "A" && *generation > 3
    ));
    assert_eq!(banner(&model), None);
    assert_eq!(keys(&model), ["A-1"]);
    assert_eq!(toolbar(&model).indicator, Indicator::Refreshing);
}

#[test]
fn a_late_answer_for_a_project_the_user_left_changes_nothing_and_leaves_it_unvisited() {
    for late in [Ok(page(&["A-1"])), Ok(page(&[])), Err(500)] {
        let mut model = model();
        select(&mut model, "B");
        let before = main(&model);
        match late {
            Ok(page) => answer(&mut model, "A", 1, page),
            Err(_) => refuse(&mut model, "A", 1),
        }
        assert_eq!(main(&model), before);
        select(&mut model, "C");
        select(&mut model, "A");
        assert_eq!(shown(&model), ("A".to_string(), Shown::Loading));
    }
}

#[test]
fn going_back_to_a_project_drops_the_answer_of_its_earlier_visit() {
    let mut model = model();
    select(&mut model, "B");
    select(&mut model, "A");
    answer(&mut model, "A", 1, page(&["A-1"]));
    assert_eq!(shown(&model), ("A".to_string(), Shown::Loading));
    let generation = load_generation(&model);
    answer_shows(&mut model, "A", generation, &["A-1", "A-2"]);
}

#[test]
fn going_back_to_a_project_drops_the_earlier_answer_when_the_new_one_landed_first() {
    let mut model = model();
    select(&mut model, "B");
    select(&mut model, "A");
    let generation = load_generation(&model);
    answer(&mut model, "A", generation, page(&["A-1", "A-2"]));
    answer(&mut model, "A", 1, page(&["A-1"]));
    assert_eq!(keys(&model), ["A-1", "A-2"]);
}

#[test]
fn a_failure_of_an_older_read_of_the_current_project_is_dropped() {
    let mut model = model();
    select(&mut model, "B");
    select(&mut model, "A");
    refuse(&mut model, "A", 1);
    assert_eq!(shown(&model), ("A".to_string(), Shown::Loading));
    let generation = load_generation(&model);
    answer(&mut model, "A", generation, page(&["A-1"]));
    refuse(&mut model, "A", 1);
    assert_eq!(keys(&model), ["A-1"]);
}

#[test]
fn a_status_read_back_for_another_project_updates_only_its_cached_row() {
    let mut model = settled(&["A-1", "A-2"]);
    select(&mut model, "B");
    let generation = load_generation(&model);
    answer(&mut model, "B", generation, page(&["B-1"]));
    model.update(Msg::StatusRead {
        epoch: model.epoch,
        key: "A-1".to_string(),
        result: Ok(IssueStatus {
            key: "A-1".to_string(),
            fields: StatusFields {
                status: status("Done"),
                updated: String::new(),
            },
        }),
    });
    assert_eq!(statuses(&model), ["In Progress"]);
    assert_eq!(keys(&model), ["B-1"]);
    select(&mut model, "A");
    assert_eq!(statuses(&model), ["In Progress"]);
    assert_eq!(keys(&model), ["A-2"]);
}

#[test]
fn signing_out_and_in_again_forgets_every_visited_project() {
    let mut model = settled(&["A-1"]);
    sign_in(&mut model);
    assert_eq!(shown(&model), ("A".to_string(), Shown::Loading));
}

#[test]
fn selecting_the_current_project_sends_no_read() {
    let mut model = settled(&["A-1"]);
    let cmds = model.update(Msg::Intent(Intent::SelectProject {
        key: "A".to_string(),
    }));
    assert!(cmds.is_empty());
    assert_eq!(keys(&model), ["A-1"]);
}

#[test]
fn an_error_before_the_first_page_is_a_failed_list() {
    let mut model = model();

    refuse(&mut model, "A", 1);

    assert_eq!(
        shown(&model),
        ("A".to_string(), Shown::Failed(failure_line(500)))
    );
}

#[test]
fn trying_again_after_a_failed_first_read_clears_the_pane_and_loads_from_page_one() {
    let mut model = model();
    refuse(&mut model, "A", 1);

    let cmds = model.update(Msg::Intent(Intent::RetryIssues));

    assert!(matches!(
        cmds.as_slice(),
        [Cmd::LoadIssues { project, .. }] if project == "A"
    ));
    assert_eq!(shown(&model), ("A".to_string(), Shown::Loading));
    assert!(main(&model).pane.is_none());
}

#[test]
fn an_update_that_leaves_main_stops_the_paging() {
    let mut model = model();
    answered(&mut model, "A", 1, page(&["A-1"]));

    let cmds = model.update(Msg::Intent(Intent::SignOut));

    assert!(cmds.iter().any(|cmd| matches!(cmd, Cmd::StopIssues { .. })));
}

#[test]
fn an_update_that_stays_in_main_does_not_stop_the_paging() {
    let mut model = model();

    let cmds = answered(&mut model, "A", 1, page(&["A-1"]));

    assert!(!cmds.iter().any(|cmd| matches!(cmd, Cmd::StopIssues { .. })));
}

#[test]
fn trying_again_twice_starts_only_one_load() {
    let mut model = model();
    refuse(&mut model, "A", 1);

    let first = model.update(Msg::Intent(Intent::RetryIssues));
    let second = model.update(Msg::Intent(Intent::RetryIssues));

    assert_eq!(first.len(), 1);
    assert!(second.is_empty());
    assert_eq!(shown(&model), ("A".to_string(), Shown::Loading));
}

#[test]
fn a_401_on_the_reads_or_on_a_groups_page_ends_the_session() {
    let mut first = model();
    let cmds = first.update(Msg::IssuesOpened {
        epoch: first.epoch,
        project: "A".to_string(),
        generation: 1,
        result: Err(JiraError::status(401, Vec::new())),
    });
    assert!(matches!(first.snapshot().screen, Screen::SignIn(_)));
    assert!(matches!(cmds.first(), Some(Cmd::EndSession)));

    let mut group = model();
    let cmds = group.update(Msg::IssuesOpened {
        epoch: group.epoch,
        project: "A".to_string(),
        generation: 1,
        result: Ok(opened()),
    });
    group_page_failed(&mut group, &cmds, ListKind::Open, 401);
    assert!(matches!(group.snapshot().screen, Screen::SignIn(_)));

    let mut done = settled(&["A-1"]);
    let cmds = toggle(&mut done);
    group_page_failed(&mut done, &cmds, ListKind::Done, 401);
    assert!(matches!(done.snapshot().screen, Screen::SignIn(_)));
}

#[test]
fn rows_land_in_the_in_progress_and_to_do_groups_and_done_waits_for_show_done() {
    let mut model = model();
    answer(
        &mut model,
        "A",
        1,
        IssuesPage {
            rows: vec![
                row("A-1", "Done"),
                row("A-2", "In Progress"),
                row("A-3", "To Do"),
            ],
        },
    );

    assert_eq!(group_names(&model), ["In Progress", "To Do"]);
    assert_eq!(keys(&model), ["A-2", "A-3"]);
    assert!(
        groups(&model)
            .iter()
            .all(|group| head_count(&group.head) == 1 && group.head.expanded)
    );
    assert_eq!(toolbar(&model).count, Some(copy::issue_count(2)));
}

#[test]
fn turning_show_done_on_starts_the_done_group_and_shows_it_when_its_page_lands() {
    let mut model = settled(&["A-1"]);

    let cmds = toggle(&mut model);

    let (query, token) = done_page(&cmds).unwrap();
    assert_eq!(token, None);
    assert!(query.jql().contains("statusCategory = Done"));
    assert!(toolbar(&model).show_done.pending);
    assert!(toolbar(&model).show_done.on);

    echo_groups(&mut model, cmds, &done_rows(&["A-9"]).rows);

    assert!(toolbar(&model).show_done.on);
    assert!(!toolbar(&model).show_done.pending);
    assert_eq!(group_names(&model), ["In Progress", "Done"]);
    assert_eq!(keys(&model), ["A-1", "A-9"]);
    assert_eq!(toolbar(&model).count, Some(copy::issue_count(2)));
}

#[test]
fn turning_show_done_off_hides_the_done_group_and_on_again_shows_the_kept_rows_without_a_read() {
    let mut model = settled(&["A-1"]);
    toggle_done(&mut model, done_rows(&["A-9"]));

    let off = toggle(&mut model);
    assert!(matches!(
        off.as_slice(),
        [Cmd::StopList {
            list: ListId::Issues(ListKind::Done),
        }]
    ));
    assert_eq!(keys(&model), ["A-1"]);
    assert!(!toolbar(&model).show_done.on);

    let on = toggle(&mut model);
    assert!(on.is_empty());
    assert!(!toolbar(&model).show_done.pending);
    assert_eq!(keys(&model), ["A-1", "A-9"]);
}

#[test]
fn turning_show_done_off_drops_the_done_page_still_on_its_way() {
    let mut model = settled(&["A-1"]);
    let on = toggle(&mut model);
    toggle(&mut model);

    let cmds = echo_groups(&mut model, on, &done_rows(&["A-9"]).rows);

    assert!(cmds.is_empty());
    assert_eq!(keys(&model), ["A-1"]);
    assert!(!toolbar(&model).show_done.on);
    assert!(!toolbar(&model).show_done.pending);
}

#[test]
fn a_failed_done_page_shows_in_the_done_group_and_trying_again_reads_it_again() {
    let mut model = settled(&["A-1"]);
    let cmds = toggle(&mut model);

    group_page_failed(&mut model, &cmds, ListKind::Done, 503);

    let done = ends(&model).into_iter().last().unwrap();
    assert_eq!(done.list, ListId::Issues(ListKind::Done));
    assert!(matches!(
        done.end,
        crate::snapshot::ListEnd::Unreadable { ref name, .. }
            if *name == copy::try_again_in(ListPlace::Issues(ListKind::Done), 0)
    ));
    assert!(toolbar(&model).show_done.on);
    assert_eq!(keys(&model), ["A-1"]);

    let again = model.update(Msg::Intent(Intent::RetryList {
        list: ListId::Issues(ListKind::Done),
    }));
    assert!(again.iter().any(|cmd| matches!(
        cmd,
        Cmd::ListPage {
            list: ListId::Issues(ListKind::Done),
            token: None,
            ..
        }
    )));
}

#[test]
fn a_group_collapses_keeping_its_count_and_stays_collapsed_on_the_next_visit() {
    let mut model = settled(&["A-1", "A-2"]);
    let id = groups(&model)[0].head.id.clone();

    model.update(Msg::Intent(Intent::ToggleGroup { id: id.clone() }));
    let collapsed = groups(&model);
    assert!(!collapsed[0].head.expanded);
    assert_eq!(head_count(&collapsed[0].head), 2);
    assert_eq!(collapsed[0].rows, Vec::new());
    assert_eq!(toolbar(&model).count, Some(copy::issue_count(2)));

    select(&mut model, "B");
    select(&mut model, "A");
    assert!(!groups(&model)[0].head.expanded);

    model.update(Msg::Intent(Intent::ToggleGroup { id }));
    assert!(groups(&model)[0].head.expanded);
    assert_eq!(groups(&model)[0].rows.len(), 2);
}

#[test]
fn a_row_carries_its_epic_labels_and_age_and_the_epic_falls_back_to_its_key() {
    let mut with_epic = row("A-1", "In Progress");
    with_epic.fields.parent = Some(ParentRef {
        key: "A-100".to_string(),
        fields: None,
    });
    with_epic.fields.labels = vec!["x".to_string(), "y".to_string(), "z".to_string()];
    let mut without_name = row("A-2", "In Progress");
    without_name.fields.parent = Some(ParentRef {
        key: "A-200".to_string(),
        fields: None,
    });
    let mut model = model();
    let cmds = model.update(Msg::IssuesOpened {
        epoch: model.epoch,
        project: "A".to_string(),
        generation: 1,
        result: Ok(Opened {
            epics: HashMap::from([("A-100".to_string(), "Onboarding".to_string())]),
            ..opened()
        }),
    });
    echo_groups(&mut model, cmds, &[with_epic, without_name]);

    let rows = groups(&model).remove(0).rows;
    let chip = rows[0].epic.clone().unwrap();
    assert_eq!(
        (chip.key.as_str(), chip.summary.as_str()),
        ("A-100", "Onboarding")
    );
    assert_eq!(rows[0].labels, ["x", "y"]);
    assert_eq!(rows[1].epic.clone().unwrap().summary, "A-200");
    assert_eq!(rows[1].age, "");
}

fn assert_session_ended_and_lists_stopped(cmds: &[Cmd]) {
    assert!(matches!(
        cmds,
        [
            Cmd::EndSession,
            Cmd::StopIssues { .. },
            Cmd::StopList { .. },
            Cmd::StopList { .. },
            Cmd::StopList { .. },
            Cmd::StopList { .. }
        ]
    ));
}

fn rejected_projects(model: &mut AppModel, epoch: u64) -> Vec<Cmd> {
    model.update(Msg::ProjectsLoaded {
        epoch,
        result: Err(JiraError::status(401, Vec::new())),
    })
}

#[test]
fn a_401_in_a_persisted_session_removes_the_rejected_token_once() {
    let mut model = persisted_model();
    let epoch = model.epoch;
    let cmds = rejected_projects(&mut model, epoch);
    assert!(matches!(
        cmds.as_slice(),
        [
            Cmd::EndSession,
            Cmd::DeleteToken {
                reason: DeleteReason::Stale,
                issued_for,
                ..
            },
            Cmd::StopIssues { .. },
            Cmd::StopList { .. },
            Cmd::StopList { .. },
            Cmd::StopList { .. },
            Cmd::StopList { .. }
        ] if *issued_for == Token::new("secret")
    ));
    assert_eq!(rejected_projects(&mut model, epoch).len(), 0);
}

#[test]
fn a_401_in_a_session_that_never_stored_its_token_removes_nothing() {
    let mut model = model();
    let epoch = model.epoch;
    let cmds = rejected_projects(&mut model, epoch);
    assert_session_ended_and_lists_stopped(&cmds);
}

#[test]
fn a_401_on_the_sign_in_place_changes_nothing() {
    let mut model = persisted_model();
    let epoch = model.epoch;
    rejected_projects(&mut model, epoch);
    let before = model.snapshot();
    let now = model.epoch;
    assert_eq!(rejected_projects(&mut model, now).len(), 0);
    assert_eq!(model.snapshot(), before);
}

#[test]
fn a_401_of_an_ended_session_does_not_end_the_next_one() {
    let mut model = persisted_model();
    let old = model.epoch;
    rejected_projects(&mut model, old);
    sign_in(&mut model);
    let before = model.snapshot();
    assert_ne!(model.epoch, old);
    assert_eq!(rejected_projects(&mut model, old).len(), 0);
    assert_eq!(model.snapshot(), before);
    assert!(matches!(model.snapshot().screen, Screen::Main(_)));
}

#[test]
fn a_401_while_the_removal_of_a_sign_out_is_out_sends_no_second_removal() {
    let mut model = persisted_model();
    model.update(Msg::Intent(Intent::SignOut));
    let epoch = model.epoch;
    let cmds = rejected_projects(&mut model, epoch);
    assert_session_ended_and_lists_stopped(&cmds);
    assert!(matches!(model.snapshot().screen, Screen::SignIn(_)));
}

fn persisted_model() -> AppModel {
    let mut model = AppModel::new(None);
    let site = Site::parse("acme.atlassian.net", LoopbackHttp::Refused).unwrap();
    model.enter_main(
        site,
        "me@example.com".to_string(),
        true,
        Token::new("secret"),
    );
    model.update(Msg::ProjectsLoaded {
        epoch: model.epoch,
        result: Ok(projects()),
    });
    model
}

#[test]
fn answers_of_an_earlier_epoch_change_nothing_and_ask_for_nothing() {
    let mut model = model();
    let old = model.epoch;
    model.update(Msg::Intent(Intent::SignOut));
    sign_in(&mut model);
    assert_ne!(model.epoch, old);
    let before = model.snapshot();

    let stale = [
        Msg::ProjectsLoaded {
            epoch: old,
            result: Ok(vec![project("Z", "Zulu")]),
        },
        Msg::IssuesOpened {
            epoch: old,
            project: "A".to_string(),
            generation: 1,
            result: Ok(opened()),
        },
        Msg::ListPage {
            epoch: old,
            project: "A".to_string(),
            list: ListId::Issues(ListKind::Open),
            generation: 1,
            asked: 1,
            token: None,
            result: Ok((page(&["A-8"]).rows, None)),
        },
        Msg::TransitionRan {
            epoch: old,
            key: "A-1".to_string(),
            result: Ok(()),
        },
        Msg::StatusRead {
            epoch: old,
            key: "A-1".to_string(),
            result: Ok(IssueStatus {
                key: "A-1".to_string(),
                fields: StatusFields {
                    status: status("Done"),
                    updated: String::new(),
                },
            }),
        },
    ];
    for msg in stale {
        assert_eq!(model.update(msg).len(), 0);
        assert_eq!(model.snapshot(), before);
    }
}

#[test]
fn a_successful_removal_ends_the_session_before_the_toast_timer() {
    let mut model = persisted_model();
    let sent = model.update(Msg::Intent(Intent::SignOut));
    assert!(matches!(
        sent.as_slice(),
        [Cmd::DeleteToken {
            reason: DeleteReason::SignOut,
            ..
        }]
    ));
    assert!(main(&model).signing_out);

    let cmds = model.update(Msg::TokenDeleted {
        epoch: model.epoch,
        reason: DeleteReason::SignOut,
        result: Ok(()),
    });

    assert!(matches!(cmds.first(), Some(Cmd::EndSession)));
    assert!(cmds.iter().any(|cmd| matches!(cmd, Cmd::StartTimer { .. })));
    assert!(matches!(model.snapshot().screen, Screen::SignIn(_)));
}

#[test]
fn a_second_sign_out_press_while_the_removal_is_out_sends_nothing() {
    let mut model = persisted_model();
    model.update(Msg::Intent(Intent::SignOut));
    assert_eq!(model.update(Msg::Intent(Intent::SignOut)).len(), 0);
    assert!(main(&model).signing_out);
}

#[test]
fn a_refused_removal_clears_the_busy_flag() {
    let mut model = persisted_model();
    model.update(Msg::Intent(Intent::SignOut));
    model.update(Msg::TokenDeleted {
        epoch: model.epoch,
        reason: DeleteReason::SignOut,
        result: Err(crate::credential_store::KeychainError::Refused),
    });
    assert!(!main(&model).signing_out);
}

#[test]
fn only_commands_that_reach_jira_report_it() {
    use crate::config_store::Config;
    let site = Site::parse("acme.atlassian.net", LoopbackHttp::Refused).unwrap();
    let credentials = || {
        jira_api::Credentials::new(
            site.clone(),
            "me@example.com".to_string(),
            jira_api::Token::new("t"),
        )
    };
    let jira = [
        Cmd::CheckAccount {
            credentials: credentials(),
            origin: super::Origin::Interactive,
        },
        Cmd::LoadProjects { epoch: 1 },
        Cmd::LoadIssues {
            epoch: 1,
            project: "A".to_string(),
            generation: 1,
        },
        Cmd::ListPage {
            epoch: 1,
            project: "A".to_string(),
            list: ListId::Issues(ListKind::Open),
            generation: 1,
            asked: 1,
            query: PageQuery::Issues(ListQuery::of(
                ListKind::Open,
                "A",
                &[],
                &IssueFilter::default(),
            )),
            token: None,
        },
        Cmd::ReadIssue {
            epoch: 1,
            key: "A-1".to_string(),
            generation: 1,
        },
        Cmd::LoadTransitions {
            epoch: 1,
            key: "A-1".to_string(),
            generation: 1,
        },
        Cmd::RunTransition {
            epoch: 1,
            key: "A-1".to_string(),
            transition_id: "1".to_string(),
        },
        Cmd::ReadStatus {
            epoch: 1,
            key: "A-1".to_string(),
        },
    ];
    for cmd in jira {
        assert!(cmd.uses_jira());
    }
    let local = [
        Cmd::LoadConfig,
        Cmd::ReadToken,
        Cmd::SaveSignIn {
            credentials: credentials(),
            copy_folder: None,
        },
        Cmd::SaveConfig(Config {
            site: "acme.atlassian.net".to_string(),
            email: "me@example.com".to_string(),
            last_project: None,
            last_view: None,
            copy_folder: None,
            boards: std::collections::BTreeMap::new(),
        }),
        Cmd::DeleteToken {
            epoch: 1,
            reason: DeleteReason::SignOut,
            issued_for: Token::new("secret"),
        },
        Cmd::StopIssues { keep: Vec::new() },
        Cmd::EndSession,
        Cmd::StartTimer {
            generation: 1,
            duration: std::time::Duration::from_secs(1),
        },
        Cmd::OpenUrl("https://example.com".to_string()),
    ];
    for cmd in local {
        assert!(!cmd.uses_jira());
    }
}

fn screen_field(id: &str, name: &str, required: bool, has_default_value: bool) -> ScreenField {
    ScreenField {
        id: id.to_string(),
        name: name.to_string(),
        required,
        has_default_value,
    }
}

fn transition_into_done(id: &str, fields: Vec<ScreenField>) -> Transition {
    Transition {
        id: id.to_string(),
        name: "Done".to_string(),
        to: status("Done"),
        has_screen: !fields.is_empty(),
        is_available: true,
        fields,
    }
}

fn model_offering(transitions: Vec<Transition>) -> AppModel {
    let mut model = model();
    answer(&mut model, "A", 1, page(&["A-1"]));
    model.update(Msg::Intent(Intent::SelectIssue {
        key: "A-1".to_string(),
    }));
    let generation = model.pane.as_ref().unwrap().generation;
    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation,
        result: Ok(detail("A-1", "Summary of A-1")),
    });
    model.update(Msg::TransitionsLoaded {
        epoch: model.epoch,
        generation,
        result: Ok(transitions),
    });
    model
}

fn pick_done(model: &mut AppModel) -> Vec<Cmd> {
    model.update(Msg::Intent(Intent::PickStatus {
        key: "A-1".to_string(),
        status_id: "Done".to_string(),
    }))
}

fn sent_transition(cmds: &[Cmd]) -> Option<&str> {
    cmds.iter().find_map(|cmd| match cmd {
        Cmd::RunTransition { transition_id, .. } => Some(transition_id.as_str()),
        _ => None,
    })
}

#[test]
fn every_blocking_field_is_named_in_screen_order_and_nothing_is_sent() {
    let mut model = model_offering(vec![transition_into_done(
        "t1",
        vec![
            screen_field("customfield_10020", "Sprint", true, false),
            screen_field("comment", "Comment", false, false),
            screen_field("resolution", "Resolution", true, true),
            screen_field("fixVersions", "Fix versions", true, false),
        ],
    )]);
    let cmds = pick_done(&mut model);
    assert_eq!(sent_transition(&cmds), None);
    assert_eq!(
        model.snapshot().message.unwrap().text,
        copy::screen_fields("A-1", "Done", &["Sprint", "Fix versions"])
    );
}

#[test]
fn the_first_transition_into_a_status_decides_the_stop() {
    let free = transition_into_done("free", Vec::new());
    let blocked = transition_into_done(
        "blocked",
        vec![screen_field("resolution", "Resolution", true, false)],
    );

    let mut free_first = model_offering(vec![free.clone(), blocked.clone()]);
    let cmds = pick_done(&mut free_first);
    assert_eq!(sent_transition(&cmds), Some("free"));
    assert_eq!(free_first.snapshot().message, None);

    let mut blocked_first = model_offering(vec![blocked, free]);
    let cmds = pick_done(&mut blocked_first);
    assert_eq!(sent_transition(&cmds), None);
    assert!(blocked_first.snapshot().message.is_some());
}

#[test]
fn late_field_errors_use_the_offers_name_else_the_key_in_error_order() {
    let mut model = model_offering(vec![transition_into_done(
        "t1",
        vec![screen_field("resolution", "Resolution", true, true)],
    )]);
    let cmds = pick_done(&mut model);
    assert_eq!(sent_transition(&cmds), Some("t1"));
    model.update(Msg::TransitionRan {
        epoch: model.epoch,
        key: "A-1".to_string(),
        result: Err(JiraError::Status {
            code: 400,
            messages: Vec::new(),
            fields: vec![
                FieldError {
                    id: "customfield_10020".to_string(),
                    text: "Sprint is required.".to_string(),
                },
                FieldError {
                    id: "resolution".to_string(),
                    text: "Resolution is required.".to_string(),
                },
            ],
        }),
    });
    assert_eq!(
        model.snapshot().message.unwrap().text,
        copy::screen_fields("A-1", "Done", &["customfield_10020", "Resolution"])
    );
}

fn highlight_next(model: &mut AppModel) -> Vec<Cmd> {
    model.update(Msg::Intent(Intent::HighlightNext))
}

fn highlight_previous(model: &mut AppModel) -> Vec<Cmd> {
    model.update(Msg::Intent(Intent::HighlightPrevious))
}

fn highlighted(model: &AppModel) -> Vec<String> {
    groups(model)
        .into_iter()
        .flat_map(|group| group.rows)
        .filter(|row| row.selected)
        .map(|row| row.key)
        .collect()
}

fn pane_key(model: &AppModel) -> Option<String> {
    main(model).pane.map(|pane| pane.key)
}

fn read_cmds(cmds: &[Cmd]) -> Vec<&str> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::ReadIssue { key, .. } => Some(key.as_str()),
            _ => None,
        })
        .collect()
}

fn mixed() -> AppModel {
    let mut model = model();
    answer(
        &mut model,
        "A",
        1,
        IssuesPage {
            rows: vec![
                row("A-1", "To Do"),
                row("A-2", "In Progress"),
                row("A-3", "To Do"),
            ],
        },
    );
    model
}

#[test]
fn the_first_move_highlights_the_first_visible_row_in_group_order_and_opens_nothing() {
    let mut model = mixed();
    assert_eq!(keys(&model), ["A-2", "A-1", "A-3"]);

    let cmds = highlight_next(&mut model);

    assert!(cmds.is_empty());
    assert_eq!(highlighted(&model), ["A-2"]);
    assert!(main(&model).pane.is_none());
}

#[test]
fn a_move_goes_down_the_displayed_order_and_stops_at_both_ends() {
    let mut model = mixed();
    highlight_next(&mut model);
    highlight_next(&mut model);
    assert_eq!(highlighted(&model), ["A-1"]);
    highlight_next(&mut model);
    highlight_next(&mut model);
    highlight_next(&mut model);
    assert_eq!(highlighted(&model), ["A-3"]);
    highlight_previous(&mut model);
    assert_eq!(highlighted(&model), ["A-1"]);
    highlight_previous(&mut model);
    highlight_previous(&mut model);
    highlight_previous(&mut model);
    assert_eq!(highlighted(&model), ["A-2"]);
}

#[test]
fn a_move_with_no_visible_rows_does_nothing() {
    let mut model = model();
    answer(&mut model, "A", 1, page(&[]));
    assert!(highlight_next(&mut model).is_empty());
    assert!(highlight_previous(&mut model).is_empty());
    assert!(main(&model).pane.is_none());
}

#[test]
fn a_move_skips_the_rows_of_a_collapsed_group() {
    let mut model = mixed();
    let first = groups(&model)[0].head.id.clone();
    model.update(Msg::Intent(Intent::ToggleGroup { id: first }));
    assert_eq!(keys(&model), ["A-1", "A-3"]);

    highlight_next(&mut model);

    assert_eq!(highlighted(&model), ["A-1"]);
}

#[test]
fn a_move_with_a_pane_open_makes_the_pane_follow_with_a_new_read() {
    let mut model = mixed();
    select_issue(&mut model, "A-2");
    let first = model.pane.as_ref().unwrap().generation;

    let cmds = highlight_next(&mut model);

    assert_eq!(highlighted(&model), ["A-1"]);
    assert_eq!(pane_key(&model).as_deref(), Some("A-1"));
    assert_eq!(read_cmds(&cmds), ["A-1"]);
    assert!(
        cmds.iter()
            .any(|cmd| matches!(cmd, Cmd::LoadTransitions { key, .. } if key == "A-1"))
    );
    assert!(model.pane.as_ref().unwrap().generation > first);
    assert_eq!(main(&model).pane.unwrap().title, None);
}

#[test]
fn a_move_that_stays_on_the_pane_issue_sends_nothing() {
    let mut model = mixed();
    select_issue(&mut model, "A-3");

    let cmds = highlight_next(&mut model);

    assert!(cmds.is_empty());
    assert_eq!(highlighted(&model), ["A-3"]);
    assert_eq!(pane_key(&model).as_deref(), Some("A-3"));
}

#[test]
fn the_late_answer_of_the_issue_the_pane_left_changes_nothing() {
    let mut model = mixed();
    select_issue(&mut model, "A-2");
    let stale = model.pane.as_ref().unwrap().generation;
    highlight_next(&mut model);

    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation: stale,
        result: Ok(detail("A-2", "Late title")),
    });

    assert_eq!(pane_key(&model).as_deref(), Some("A-1"));
    assert_eq!(main(&model).pane.unwrap().title, None);
}

#[test]
fn opening_the_highlighted_row_reads_it_and_a_second_press_sends_nothing() {
    let mut model = mixed();
    highlight_next(&mut model);

    let cmds = model.update(Msg::Intent(Intent::OpenHighlighted));
    assert_eq!(read_cmds(&cmds), ["A-2"]);
    assert_eq!(pane_key(&model).as_deref(), Some("A-2"));

    assert!(
        model
            .update(Msg::Intent(Intent::OpenHighlighted))
            .is_empty()
    );
}

#[test]
fn opening_with_no_highlight_does_nothing() {
    let mut model = mixed();
    assert!(
        model
            .update(Msg::Intent(Intent::OpenHighlighted))
            .is_empty()
    );
    assert!(main(&model).pane.is_none());
}

#[test]
fn closing_the_pane_keeps_the_highlight_and_the_next_move_continues_from_it() {
    let mut model = mixed();
    select_issue(&mut model, "A-1");
    model.update(Msg::Intent(Intent::ClosePane));
    assert!(main(&model).pane.is_none());
    assert_eq!(highlighted(&model), ["A-1"]);

    let cmds = highlight_next(&mut model);

    assert!(cmds.is_empty());
    assert_eq!(highlighted(&model), ["A-3"]);
}

#[test]
fn clicking_a_row_highlights_it_and_a_move_continues_from_there() {
    let mut model = mixed();
    select_issue(&mut model, "A-1");
    assert_eq!(highlighted(&model), ["A-1"]);
    highlight_previous(&mut model);
    assert_eq!(highlighted(&model), ["A-2"]);
}

#[test]
fn collapsing_the_highlighted_rows_group_drops_the_highlight_and_keeps_the_pane() {
    let mut model = mixed();
    select_issue(&mut model, "A-2");
    let id = groups(&model)[0].head.id.clone();

    model.update(Msg::Intent(Intent::ToggleGroup { id }));

    assert_eq!(highlighted(&model), Vec::<String>::new());
    assert_eq!(pane_key(&model).as_deref(), Some("A-2"));
    highlight_next(&mut model);
    assert_eq!(highlighted(&model), ["A-1"]);
}

#[test]
fn turning_done_rows_off_drops_a_highlight_on_a_done_row() {
    let mut model = settled(&["A-1"]);
    toggle_done(&mut model, done_rows(&["A-9"]));
    highlight_next(&mut model);
    highlight_next(&mut model);
    assert_eq!(highlighted(&model), ["A-9"]);

    toggle(&mut model);

    assert_eq!(highlighted(&model), Vec::<String>::new());
}

fn retried_refresh(model: &mut AppModel) -> u64 {
    select(model, "B");
    select(model, "A");
    let generation = load_generation(model);
    refuse(model, "A", generation);
    let cmds = model.update(Msg::Intent(Intent::RetryIssues));
    let [Cmd::LoadIssues { generation, .. }] = cmds.as_slice() else {
        panic!("expected one load");
    };
    *generation
}

fn refreshing_on_the_second_row() -> (AppModel, u64) {
    let mut model = settled(&["A-1", "A-2"]);
    let generation = retried_refresh(&mut model);
    highlight_next(&mut model);
    highlight_next(&mut model);
    assert_eq!(highlighted(&model), ["A-2"]);
    (model, generation)
}

#[test]
fn a_refresh_without_the_highlighted_issue_drops_the_highlight_and_keeps_the_pane() {
    let (mut model, generation) = refreshing_on_the_second_row();
    select_issue(&mut model, "A-2");

    let cmds = answered(&mut model, "A", generation, page(&["A-1"]));

    assert_eq!(keys(&model), ["A-1"]);
    assert_eq!(highlighted(&model), Vec::<String>::new());
    assert_eq!(pane_key(&model).as_deref(), Some("A-2"));
    assert_eq!(read_cmds(&cmds), Vec::<&str>::new());
    assert!(
        model
            .update(Msg::Intent(Intent::OpenHighlighted))
            .is_empty()
    );
}

#[test]
fn a_refresh_that_still_lists_the_highlighted_issue_keeps_the_highlight() {
    let (mut model, generation) = refreshing_on_the_second_row();

    let cmds = answered(&mut model, "A", generation, page(&["A-2", "A-3"]));

    assert_eq!(highlighted(&model), ["A-2"]);
    assert_eq!(read_cmds(&cmds), Vec::<&str>::new());
}

#[test]
fn switching_project_clears_the_highlight() {
    let mut model = mixed();
    highlight_next(&mut model);
    select(&mut model, "B");
    select(&mut model, "A");
    assert_eq!(highlighted(&model), Vec::<String>::new());
}

#[test]
fn the_pane_names_its_crumb_from_the_row_and_its_title_from_the_read() {
    let mut model = mixed();
    select_issue(&mut model, "A-2");

    let loading = main(&model).pane.unwrap();
    assert_eq!(loading.crumb.key, "A-2");
    assert_eq!(loading.crumb.project, model.project_name("A"));
    assert_eq!(loading.crumb.issue_type.as_deref(), Some("Task"));
    assert_eq!(loading.title, None);

    let generation = model.pane.as_ref().unwrap().generation;
    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation,
        result: Ok(detail("A-2", "Real title")),
    });

    assert_eq!(
        main(&model).pane.unwrap().title.as_deref(),
        Some("Real title")
    );
}

#[test]
fn a_failed_read_shows_the_failure_line_and_retry_loads_again() {
    let mut model = mixed();
    select_issue(&mut model, "A-2");
    let generation = model.pane.as_ref().unwrap().generation;
    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation,
        result: Err(JiraError::status(
            404,
            vec!["Issue does not exist".to_string()],
        )),
    });
    match main(&model).pane.unwrap().body {
        crate::snapshot::PaneBody::Failed(line) => {
            assert_eq!(line, "HTTP 404: Issue does not exist");
        }
        other => panic!("expected a failed body, got {other:?}"),
    }

    let cmds = model.update(Msg::Intent(Intent::RetryIssue));

    assert_eq!(read_cmds(&cmds), ["A-2"]);
    assert_eq!(
        main(&model).pane.unwrap().body,
        crate::snapshot::PaneBody::Loading
    );
}

fn open_link(model: &mut AppModel, url: &str) -> Vec<Cmd> {
    model.update(Msg::Intent(Intent::OpenLink {
        url: url.to_string(),
    }))
}

#[test]
fn a_web_link_opens_the_address_as_written() {
    let mut model = mixed();
    for url in [
        "https://example.com/runbook",
        "HTTPS://example.com/upper",
        "http://example.com/plain",
    ] {
        let cmds = open_link(&mut model, url);
        let [Cmd::OpenUrl(opened)] = cmds.as_slice() else {
            panic!("expected one open for {url}");
        };
        assert_eq!(opened, url);
    }
}

#[test]
fn a_link_of_any_other_scheme_opens_nothing_and_says_nothing() {
    let mut model = mixed();
    for url in [
        "mailto:team@example.com",
        "ftp://example.com/file",
        "javascript:alert(1)",
        "/browse/CASE-1",
        "example.com/runbook",
        "",
    ] {
        let cmds = open_link(&mut model, url);
        assert!(cmds.is_empty(), "{url:?}");
        assert!(model.snapshot().message.is_none(), "{url:?}");
    }
}

#[test]
fn a_link_opens_nothing_before_sign_in() {
    let mut model = AppModel::new(None);
    let cmds = open_link(&mut model, "https://example.com/runbook");
    assert!(cmds.is_empty());
}

#[test]
fn a_browser_failure_shows_a_dismissable_toast_for_four_seconds_and_a_newer_one_waits() {
    let mut model = mixed();

    let first = model.update(Msg::Intent(Intent::BrowserFailed {
        url: "https://x.atlassian.net/browse/A-1".to_string(),
    }));
    let message = model.snapshot().message.unwrap();
    assert_eq!(
        message.text,
        copy::browser_failed("https://x.atlassian.net/browse/A-1")
    );
    assert!(message.dismiss);
    assert_eq!(message.browse, None);
    let Some(Cmd::StartTimer {
        generation: one,
        duration,
    }) = first.into_iter().next()
    else {
        panic!("expected a timer");
    };
    assert_eq!(duration, copy::BROWSER_FAILURE_TIME);

    let second = model.update(Msg::Intent(Intent::BrowserFailed {
        url: "https://x.atlassian.net/browse/A-2".to_string(),
    }));
    assert!(second.is_empty());
    assert_eq!(model.snapshot().message.unwrap().text, message.text);
    let waited = model.update(Msg::Timer { generation: one });
    let Some(Cmd::StartTimer {
        generation: two,
        duration,
    }) = waited.into_iter().next()
    else {
        panic!("expected a timer");
    };
    assert!(two > one);
    assert_eq!(duration, copy::BROWSER_FAILURE_TIME);
    assert_eq!(
        model.snapshot().message.unwrap().text,
        copy::browser_failed("https://x.atlassian.net/browse/A-2")
    );
    model.update(Msg::Timer { generation: one });
    assert!(model.snapshot().message.is_some());
    model.update(Msg::Timer { generation: two });
    assert!(model.snapshot().message.is_none());
}

fn send(model: &mut AppModel, intent: Intent) -> Vec<Cmd> {
    model.update(Msg::Intent(intent))
}

fn select_issue(model: &mut AppModel, key: &str) -> u64 {
    send(
        model,
        Intent::SelectIssue {
            key: key.to_string(),
        },
    );
    model.pane.as_ref().unwrap().generation
}

fn pane(model: &AppModel) -> PaneView {
    main(model).pane.unwrap()
}

fn detail(key: &str, summary: &str) -> IssueDetail {
    IssueDetail {
        key: key.to_string(),
        fields: jira_api::DetailFields {
            summary: summary.to_string(),
            status: status("To Do"),
            description: None,
            values: serde_json::Map::new(),
        },
        names: std::collections::HashMap::new(),
        editmeta: jira_api::EditMeta::default(),
    }
}

fn screen_holding(key: &str, title: &str) -> IssueDetail {
    let mut read = detail(key, title);
    read.editmeta = serde_json::from_value(serde_json::json!({"fields": {
        "summary": {"name": "Summary", "schema": {"type": "string", "system": "summary"}},
    }}))
    .unwrap();
    read
}
