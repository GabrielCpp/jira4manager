use std::collections::HashMap;

use jira_api::{
    FieldError, IssueDetail, IssueRow, IssueStatus, IssueType, JiraError, ListScope, LoopbackHttp,
    ParentRef, Project, Scope, ScreenField, Site, Status, StatusCategory, StatusFields, Token,
    Transition, TypeStatuses,
};

use super::{AppModel, Cmd, DeleteReason, IssuesPage, Msg, Opened, PageRequest};
use crate::copy;
use crate::jql::ListQuery;
use crate::snapshot::ViewKind;
use crate::snapshot::{
    GroupView, HeaderView, Indicator, Intent, IssuesState as Shown, MainView, PaneView,
    ProjectsView, Screen, ToolbarView,
};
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
mod create_preselect;
mod create_screen;
mod create_values;
mod epic_edit;
mod filters;
mod go_to_issue;
mod kanban_backlog;
mod members;
mod pills;
mod properties;
mod property_edit;
mod remove;
mod scrum_board;
mod sprint_move;
mod switch_board;
mod title;
mod todo;

fn row(key: &str, status_name: &str) -> IssueRow {
    row_with(key, &format!("Summary of {key}"), status_name)
}

fn page(keys: &[&str]) -> IssuesPage {
    IssuesPage {
        rows: keys.iter().map(|key| row(key, "In Progress")).collect(),
        next: None,
    }
}

fn done_rows(keys: &[&str]) -> IssuesPage {
    IssuesPage {
        rows: keys.iter().map(|key| row(key, "Done")).collect(),
        next: None,
    }
}

fn request(token: &str) -> PageRequest {
    PageRequest {
        query: crate::jql::issues_search("A", &["1".to_string()], ListScope::Open),
        token: Some(token.to_string()),
    }
}

fn done_request(token: Option<&str>) -> PageRequest {
    PageRequest {
        query: crate::jql::issues_search("A", &["1".to_string()], ListScope::DoneRecent),
        token: token.map(str::to_string),
    }
}

fn paged(keys: &[&str], next: &str) -> IssuesPage {
    IssuesPage {
        next: Some(request(next)),
        ..page(keys)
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

fn opened(page: IssuesPage) -> Opened {
    Opened {
        statuses: flow(),
        types: Some(vec![kind("1", "Task")]),
        epics: HashMap::new(),
        epic_types: Some(Vec::new()),
        page,
    }
}

fn answered(model: &mut AppModel, project: &str, generation: u64, page: IssuesPage) -> Vec<Cmd> {
    let rows = page.rows.clone();
    answered_listing(model, project, generation, page, &rows)
}

fn answered_listing(
    model: &mut AppModel,
    project: &str,
    generation: u64,
    page: IssuesPage,
    to_do: &[IssueRow],
) -> Vec<Cmd> {
    let cmds = model.update(Msg::IssuesOpened {
        epoch: model.epoch,
        project: project.to_string(),
        generation,
        result: Ok(opened(page)),
    });
    echo_todo(model, cmds, to_do)
}

fn to_do_page(keys: &[&str]) -> IssuesPage {
    IssuesPage {
        rows: keys.iter().map(|key| row(key, "To Do")).collect(),
        next: None,
    }
}

fn jira_takes(model: &AppModel, project: &str, query: &ListQuery, row: &IssueRow) -> bool {
    let memory = model.memories.get(project);
    let to_do = memory.is_some_and(|memory| super::todo::todo_category(memory, row));
    let scoped = memory
        .and_then(|memory| memory.todo.as_ref())
        .is_some_and(|todo| todo.scope == query.type_ids);
    let type_id = row.fields.issuetype.as_ref().map(|kind| kind.id.as_str());
    let typed = scoped
        || query.type_ids.is_empty()
        || type_id.is_none_or(|id| query.type_ids.iter().any(|taken| taken == id));
    let summary = row.fields.summary.to_lowercase();
    let worded = query.text.as_ref().is_none_or(|text| {
        text.to_lowercase()
            .split_whitespace()
            .all(|word| summary.contains(word))
    });
    to_do && typed && worded
}

fn echo_todo(model: &mut AppModel, cmds: Vec<Cmd>, rows: &[IssueRow]) -> Vec<Cmd> {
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
        rest.extend(echo_todo(model, more, rows));
    }
    rest
}

fn answer(model: &mut AppModel, project: &str, generation: u64, page: IssuesPage) {
    answered(model, project, generation, page);
}

fn later(
    model: &mut AppModel,
    project: &str,
    generation: u64,
    request: &PageRequest,
    page: IssuesPage,
) -> Vec<Cmd> {
    model.update(Msg::PageLoaded {
        epoch: model.epoch,
        project: project.to_string(),
        generation,
        request: request.clone(),
        result: Ok(page),
    })
}

fn later_refused(
    model: &mut AppModel,
    project: &str,
    generation: u64,
    request: &PageRequest,
    code: u16,
) -> Vec<Cmd> {
    model.update(Msg::PageLoaded {
        epoch: model.epoch,
        project: project.to_string(),
        generation,
        request: request.clone(),
        result: Err(JiraError::status(code, Vec::new())),
    })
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

fn done_cmd(cmds: &[Cmd]) -> (u64, PageRequest) {
    match cmds {
        [
            Cmd::LoadPage {
                generation, page, ..
            },
        ] if page.query.scope == Scope::DoneRecent => (*generation, page.clone()),
        other => panic!("expected one Done page read, got {} commands", other.len()),
    }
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
    model.projects = crate::state::projects::ProjectsState::Loading;
    let view = main(&model);
    assert_eq!(view.header, None);
    assert!(view.issues.is_none());
}

#[test]
fn a_switch_leaves_nothing_of_the_previous_projects_list_state() {
    let mut model = settled(&["A-1", "A-2"]);
    select(&mut model, "B");
    assert_eq!(shown(&model), ("B".to_string(), Shown::Loading));

    refuse(&mut model, "B", 2);
    assert!(matches!(shown(&model), (_, Shown::Failed(_))));
    select(&mut model, "A");
    let (project, state) = shown(&model);
    assert_eq!(project, "A");
    assert!(matches!(state, Shown::Groups { .. }));
    select(&mut model, "C");
    assert_eq!(shown(&model), ("C".to_string(), Shown::Loading));

    answer(&mut model, "C", 4, page(&[]));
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

    answer(&mut model, "A", 3, page(&[]));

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
    answer_shows(&mut model, "A", 3, &["A-1", "A-2"]);
    assert_eq!(toolbar(&model).indicator, Indicator::Updated);
}

#[test]
fn a_failed_refresh_keeps_the_earlier_rows_and_offers_to_try_again() {
    let mut model = settled(&["A-1"]);
    select(&mut model, "B");
    select(&mut model, "A");
    refuse(&mut model, "A", 3);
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
    answer_shows(&mut model, "A", 3, &["A-1", "A-2"]);
}

#[test]
fn going_back_to_a_project_drops_the_earlier_answer_when_the_new_one_landed_first() {
    let mut model = model();
    select(&mut model, "B");
    select(&mut model, "A");
    answer(&mut model, "A", 3, page(&["A-1", "A-2"]));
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
    answer(&mut model, "A", 3, page(&["A-1"]));
    refuse(&mut model, "A", 1);
    assert_eq!(keys(&model), ["A-1"]);
}

#[test]
fn a_status_read_back_for_another_project_updates_only_its_cached_row() {
    let mut model = settled(&["A-1", "A-2"]);
    select(&mut model, "B");
    answer(&mut model, "B", 2, page(&["B-1"]));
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
    assert_eq!(statuses(&model), ["In Progress", "Done"]);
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
fn the_first_page_with_a_token_asks_for_the_next_page_with_that_token() {
    let mut model = model();

    let cmds = answered(&mut model, "A", 1, paged(&["A-1"], "t2"));

    let [
        Cmd::LoadPage {
            project,
            generation,
            page,
            ..
        },
    ] = cmds.as_slice()
    else {
        panic!("expected one LoadPage, got {} commands", cmds.len());
    };
    assert_eq!((project.as_str(), *generation), ("A", 1));
    assert_eq!(page, &request("t2"));
    assert_eq!(keys(&model), ["A-1"]);
}

#[test]
fn a_page_of_an_older_generation_changes_nothing_and_asks_for_nothing() {
    let mut model = model();
    select(&mut model, "B");
    select(&mut model, "A");
    answered(&mut model, "A", 3, paged(&["A-1"], "t2"));
    let before = main(&model);

    let stale_open = answered(&mut model, "A", 1, paged(&["A-9"], "old"));
    let stale_page = later(&mut model, "A", 1, &request("t2"), paged(&["A-8"], "t3"));

    assert_eq!(stale_open.len() + stale_page.len(), 0);
    assert_eq!(main(&model), before);
}

#[test]
fn a_page_after_sign_out_changes_nothing_and_asks_for_nothing() {
    let mut model = model();
    answered(&mut model, "A", 1, paged(&["A-1"], "t2"));
    let epoch = model.epoch;
    model.update(Msg::Intent(Intent::SignOut));

    let cmds = model.update(Msg::PageLoaded {
        epoch,
        project: "A".to_string(),
        generation: 1,
        request: request("t2"),
        result: Ok(paged(&["A-2"], "t3")),
    });

    assert_eq!(cmds.len(), 0);
    assert!(matches!(model.snapshot().screen, Screen::SignIn(_)));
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
fn an_error_after_the_first_page_keeps_the_rows_and_shows_the_banner() {
    let mut model = model();
    answered(&mut model, "A", 1, paged(&["A-1", "A-2"], "t2"));

    later_refused(&mut model, "A", 1, &request("t2"), 500);

    match shown(&model).1 {
        Shown::Groups {
            groups,
            cap_notice,
            loading_more,
            banner,
        } => {
            assert_eq!(
                groups
                    .iter()
                    .map(|group| head_count(&group.head))
                    .sum::<usize>(),
                2
            );
            assert!(!cap_notice);
            assert!(!loading_more);
            assert_eq!(banner, Some(copy::incomplete_banner(&failure_line(500))));
        }
        other => panic!("expected groups, got {other:?}"),
    }
    assert_eq!(toolbar(&model).indicator, Indicator::RefreshFailed);
}

#[test]
fn trying_again_after_a_later_error_resumes_that_page_and_keeps_rows_and_pane() {
    let mut model = model();
    answered(&mut model, "A", 1, paged(&["A-1", "A-2"], "t2"));
    model.update(Msg::Intent(Intent::SelectIssue {
        key: "A-1".to_string(),
    }));
    later_refused(&mut model, "A", 1, &request("t2"), 500);

    let cmds = model.update(Msg::Intent(Intent::RetryIssues));

    assert!(matches!(
        cmds.as_slice(),
        [Cmd::LoadPage { project, page, .. }] if project == "A" && page == &request("t2")
    ));
    assert_eq!(keys(&model), ["A-1", "A-2"]);
    assert_eq!(banner(&model), None);
    assert!(main(&model).pane.is_some());
    match shown(&model).1 {
        Shown::Groups { loading_more, .. } => assert!(loading_more),
        other => panic!("expected groups, got {other:?}"),
    }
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
    answered(&mut model, "A", 1, paged(&["A-1"], "t2"));

    let cmds = model.update(Msg::Intent(Intent::SignOut));

    assert!(cmds.iter().any(|cmd| matches!(cmd, Cmd::StopIssues)));
}

#[test]
fn an_update_that_stays_in_main_does_not_stop_the_paging() {
    let mut model = model();

    let cmds = answered(&mut model, "A", 1, paged(&["A-1"], "t2"));

    assert!(!cmds.iter().any(|cmd| matches!(cmd, Cmd::StopIssues)));
}

#[test]
fn a_capped_list_shows_the_notice_and_keeps_it_on_the_next_visit() {
    let mut model = model();
    let many: Vec<String> = (1..=1000).map(|n| format!("A-{n}")).collect();
    let names: Vec<&str> = many.iter().map(String::as_str).collect();

    let cmds = answered(&mut model, "A", 1, paged(&names, "t2"));
    assert_eq!(cmds.len(), 0);
    assert!(matches!(
        shown(&model).1,
        Shown::Groups {
            cap_notice: true,
            loading_more: false,
            ..
        }
    ));

    select(&mut model, "B");
    select(&mut model, "A");
    assert!(matches!(
        shown(&model).1,
        Shown::Groups {
            cap_notice: true,
            loading_more: false,
            ..
        }
    ));
}

#[test]
fn an_empty_first_page_with_a_token_stays_loading_and_asks_for_the_next_page() {
    let mut model = model();

    let cmds = answered(&mut model, "A", 1, paged(&[], "t2"));

    assert!(matches!(cmds.as_slice(), [Cmd::LoadPage { .. }]));
    assert_eq!(shown(&model), ("A".to_string(), Shown::Loading));
}

#[test]
fn the_page_after_an_empty_first_page_decides_the_state() {
    let mut rows = model();
    answered(&mut rows, "A", 1, paged(&[], "t2"));
    later(
        &mut rows,
        "A",
        1,
        &request("t2"),
        paged(&["A-1", "A-2"], "t3"),
    );
    match shown(&rows).1 {
        Shown::Groups {
            groups,
            loading_more,
            ..
        } => {
            assert_eq!(
                groups
                    .iter()
                    .map(|group| head_count(&group.head))
                    .sum::<usize>(),
                2
            );
            assert!(loading_more);
        }
        other => panic!("expected groups, got {other:?}"),
    }

    let mut empty = model();
    answered(&mut empty, "A", 1, paged(&[], "t2"));
    later(&mut empty, "A", 1, &request("t2"), page(&[]));
    assert_eq!(
        shown(&empty),
        ("A".to_string(), Shown::Empty { banner: None })
    );

    let mut failed = model();
    answered(&mut failed, "A", 1, paged(&[], "t2"));
    later_refused(&mut failed, "A", 1, &request("t2"), 503);
    assert_eq!(
        shown(&failed),
        ("A".to_string(), Shown::Failed(failure_line(503)))
    );
}

#[test]
fn a_refresh_with_an_empty_first_page_and_a_token_keeps_the_earlier_rows() {
    let mut model = settled(&["A-1", "A-2", "A-3"]);
    select(&mut model, "B");
    select(&mut model, "A");

    let cmds = answered(&mut model, "A", 3, paged(&[], "t2"));

    assert!(matches!(cmds.as_slice(), [Cmd::LoadPage { .. }]));
    assert_eq!(keys(&model), ["A-1", "A-2", "A-3"]);
    match shown(&model).1 {
        Shown::Groups { loading_more, .. } => assert!(!loading_more),
        other => panic!("expected groups, got {other:?}"),
    }
    later(&mut model, "A", 3, &request("t2"), page(&["A-9"]));
    assert_eq!(keys(&model), ["A-9"]);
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
fn a_401_on_the_first_page_and_on_a_later_page_ends_the_session() {
    let mut first = model();
    let cmds = first.update(Msg::IssuesOpened {
        epoch: first.epoch,
        project: "A".to_string(),
        generation: 1,
        result: Err(JiraError::status(401, Vec::new())),
    });
    assert!(matches!(first.snapshot().screen, Screen::SignIn(_)));
    assert!(matches!(cmds.first(), Some(Cmd::EndSession)));

    let mut later_one = model();
    answered(&mut later_one, "A", 1, paged(&["A-1"], "t2"));
    later_refused(&mut later_one, "A", 1, &request("t2"), 401);
    assert!(matches!(later_one.snapshot().screen, Screen::SignIn(_)));

    let mut done = settled(&["A-1"]);
    let (generation, done_page) = done_cmd(&toggle(&mut done));
    later_refused(&mut done, "A", generation, &done_page, 401);
    assert!(matches!(done.snapshot().screen, Screen::SignIn(_)));
}

#[test]
fn rows_group_by_status_in_the_category_order() {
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
                row("A-4", "Blocked"),
            ],
            next: None,
        },
    );

    assert_eq!(
        group_names(&model),
        ["In Progress", "To do", "Blocked", "Done"]
    );
    assert!(
        groups(&model)
            .iter()
            .all(|group| head_count(&group.head) == 1 && group.head.expanded)
    );
    assert_eq!(toolbar(&model).count, Some(copy::issue_count(4)));
}

#[test]
fn turning_show_done_on_reads_the_first_done_page_and_shows_it_when_it_lands() {
    let mut model = settled(&["A-1"]);

    let (generation, done_page) = done_cmd(&toggle(&mut model));

    assert_eq!(done_page, done_request(None));
    assert!(toolbar(&model).show_done.pending);
    assert!(!toolbar(&model).show_done.on);
    assert_eq!(group_names(&model), ["In Progress"]);

    later(&mut model, "A", generation, &done_page, done_rows(&["A-9"]));

    assert!(toolbar(&model).show_done.on);
    assert!(!toolbar(&model).show_done.pending);
    assert_eq!(group_names(&model), ["In Progress", "Done"]);
    assert_eq!(toolbar(&model).count, Some(copy::issue_count(2)));
}

#[test]
fn turning_show_done_off_hides_the_rows_and_on_again_shows_them_while_it_refreshes() {
    let mut model = settled(&["A-1"]);
    let (generation, done_page) = done_cmd(&toggle(&mut model));
    later(&mut model, "A", generation, &done_page, done_rows(&["A-9"]));

    assert!(toggle(&mut model).is_empty());
    assert_eq!(group_names(&model), ["In Progress"]);
    assert!(!toolbar(&model).show_done.on);

    let (generation, refresh) = done_cmd(&toggle(&mut model));
    assert_eq!(group_names(&model), ["In Progress", "Done"]);
    assert!(toolbar(&model).show_done.on);

    later(
        &mut model,
        "A",
        generation,
        &refresh,
        done_rows(&["A-9", "A-10"]),
    );
    assert_eq!(keys(&model), ["A-1", "A-9", "A-10"]);
}

#[test]
fn show_done_waits_for_the_open_pages_and_then_reads_the_done_ones() {
    let mut model = model();
    answered(&mut model, "A", 1, paged(&["A-1"], "t2"));

    assert!(toggle(&mut model).is_empty());
    assert!(toolbar(&model).show_done.pending);

    let cmds = later(&mut model, "A", 1, &request("t2"), page(&["A-2"]));

    let (_, done_page) = done_cmd(&cmds);
    assert_eq!(done_page, done_request(None));
}

#[test]
fn show_done_is_ignored_while_the_list_is_a_skeleton_or_failed() {
    let mut model = model();
    assert!(toggle(&mut model).is_empty());
    assert!(!toolbar(&model).show_done.enabled);
    assert!(!toolbar(&model).show_done.pending);

    refuse(&mut model, "A", 1);
    assert!(toggle(&mut model).is_empty());
    assert!(!toolbar(&model).show_done.enabled);
}

#[test]
fn turning_show_done_off_drops_the_done_page_still_on_its_way() {
    let mut model = settled(&["A-1"]);
    let (generation, done_page) = done_cmd(&toggle(&mut model));

    assert!(toggle(&mut model).is_empty());
    let cmds = later(&mut model, "A", generation, &done_page, done_rows(&["A-9"]));

    assert!(cmds.is_empty());
    assert_eq!(group_names(&model), ["In Progress"]);
    assert!(!toolbar(&model).show_done.on);
    assert!(!toolbar(&model).show_done.pending);

    let (_, again) = done_cmd(&toggle(&mut model));
    assert_eq!(again, done_request(None));
}

#[test]
fn a_failed_done_read_turns_the_toggle_off_and_trying_again_reads_it_again() {
    let mut model = settled(&["A-1"]);
    let (generation, done_page) = done_cmd(&toggle(&mut model));

    later_refused(&mut model, "A", generation, &done_page, 503);

    assert_eq!(banner(&model), Some(copy::done_banner(&failure_line(503))));
    assert!(!toolbar(&model).show_done.on);
    assert!(!toolbar(&model).show_done.pending);
    assert_eq!(toolbar(&model).indicator, Indicator::RefreshFailed);
    assert_eq!(keys(&model), ["A-1"]);

    let cmds = model.update(Msg::Intent(Intent::RetryIssues));
    let (_, again) = done_cmd(&cmds);
    assert_eq!(again, done_request(None));
    assert_eq!(banner(&model), None);
    assert!(toolbar(&model).show_done.pending);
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
    model.update(Msg::IssuesOpened {
        epoch: model.epoch,
        project: "A".to_string(),
        generation: 1,
        result: Ok(Opened {
            epics: HashMap::from([("A-100".to_string(), "Onboarding".to_string())]),
            ..opened(IssuesPage {
                rows: vec![with_epic, without_name],
                next: None,
            })
        }),
    });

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
            Cmd::StopIssues
        ] if *issued_for == Token::new("secret")
    ));
    assert_eq!(rejected_projects(&mut model, epoch).len(), 0);
}

#[test]
fn a_401_in_a_session_that_never_stored_its_token_removes_nothing() {
    let mut model = model();
    let epoch = model.epoch;
    let cmds = rejected_projects(&mut model, epoch);
    assert!(matches!(
        cmds.as_slice(),
        [Cmd::EndSession, Cmd::StopIssues]
    ));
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
    assert!(matches!(
        cmds.as_slice(),
        [Cmd::EndSession, Cmd::StopIssues]
    ));
    assert!(matches!(model.snapshot().screen, Screen::SignIn(_)));
}

#[test]
fn the_loading_more_line_shows_only_while_a_later_page_is_out() {
    let mut model = model();
    answered(&mut model, "A", 1, paged(&["A-1"], "t2"));
    match shown(&model).1 {
        Shown::Groups { loading_more, .. } => assert!(loading_more),
        other => panic!("expected groups, got {other:?}"),
    }
    later(&mut model, "A", 1, &request("t2"), page(&["A-2"]));
    match shown(&model).1 {
        Shown::Groups { loading_more, .. } => assert!(!loading_more),
        other => panic!("expected groups, got {other:?}"),
    }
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
            result: Ok(opened(page(&["A-9"]))),
        },
        Msg::PageLoaded {
            epoch: old,
            project: "A".to_string(),
            generation: 1,
            request: request("t2"),
            result: Ok(page(&["A-8"])),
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
        result: Err(crate::ports::KeychainError::Refused),
    });
    assert!(!main(&model).signing_out);
}

#[test]
fn only_commands_that_reach_jira_report_it() {
    use crate::ports::Config;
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
        Cmd::LoadPage {
            epoch: 1,
            project: "A".to_string(),
            generation: 1,
            page: request("t"),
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
        },
        Cmd::SaveConfig(Config {
            site: "acme.atlassian.net".to_string(),
            email: "me@example.com".to_string(),
            last_project: None,
            last_view: None,
            boards: std::collections::BTreeMap::new(),
        }),
        Cmd::DeleteToken {
            epoch: 1,
            reason: DeleteReason::SignOut,
            issued_for: Token::new("secret"),
        },
        Cmd::StopIssues,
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
            next: None,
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
    let (generation, request) = done_cmd(&toggle(&mut model));
    later(&mut model, "A", generation, &request, done_rows(&["A-9"]));
    highlight_next(&mut model);
    highlight_next(&mut model);
    assert_eq!(highlighted(&model), ["A-9"]);

    toggle(&mut model);

    assert_eq!(highlighted(&model), Vec::<String>::new());
}

fn retried_refresh(model: &mut AppModel) -> u64 {
    select(model, "B");
    select(model, "A");
    refuse(model, "A", 3);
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
