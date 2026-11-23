use jira_api::{
    FieldError, IssueDetail, IssueRow, IssueStatus, JiraError, LoopbackHttp, OpenIssuesQuery,
    Project, ScreenField, Site, StatusFields, Token, Transition,
};

use super::{AppModel, Cmd, DeleteReason, IssuesPage, Msg, NextPage};
use crate::copy;
use crate::snapshot::{HeaderView, Intent, IssuesState as Shown, MainView, ProjectsView, Screen};
use crate::test_rows::{row_with, status};

fn row(key: &str, status_name: &str) -> IssueRow {
    row_with(key, &format!("Summary of {key}"), status_name)
}

fn page(keys: &[&str]) -> IssuesPage {
    IssuesPage {
        rows: keys.iter().map(|key| row(key, "To Do")).collect(),
        next: None,
    }
}

fn token(value: &str) -> NextPage {
    NextPage {
        query: OpenIssuesQuery {
            project_key: "A".to_string(),
            type_ids: vec!["1".to_string()],
        },
        token: value.to_string(),
    }
}

fn paged(keys: &[&str], next: &str) -> IssuesPage {
    IssuesPage {
        next: Some(token(next)),
        ..page(keys)
    }
}

fn answered(model: &mut AppModel, project: &str, generation: u64, page: IssuesPage) -> Vec<Cmd> {
    model.update(Msg::IssuesLoaded {
        epoch: model.epoch,
        project: project.to_string(),
        generation,
        result: Ok(page),
    })
}

fn project(key: &str, name: &str) -> Project {
    Project {
        id: key.to_string(),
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

fn answer_shows(model: &mut AppModel, project: &str, generation: u64, expected: &[&str]) {
    answer(model, project, generation, page(expected));
    assert_eq!(keys(model), expected);
}

fn answer(model: &mut AppModel, project: &str, generation: u64, page: IssuesPage) {
    model.update(Msg::IssuesLoaded {
        epoch: model.epoch,
        project: project.to_string(),
        generation,
        result: Ok(page),
    });
}

fn refuse(model: &mut AppModel, project: &str, generation: u64) {
    model.update(Msg::IssuesLoaded {
        epoch: model.epoch,
        project: project.to_string(),
        generation,
        result: Err(JiraError::status(500, Vec::new())),
    });
}

fn fail_with(model: &mut AppModel, project: &str, generation: u64, code: u16) {
    model.update(Msg::IssuesLoaded {
        epoch: model.epoch,
        project: project.to_string(),
        generation,
        result: Err(JiraError::status(code, Vec::new())),
    });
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

fn keys(model: &AppModel) -> Vec<String> {
    match shown(model).1 {
        Shown::Rows { rows, .. } => rows.into_iter().map(|row| row.key).collect(),
        other => panic!("expected rows, got {other:?}"),
    }
}

fn statuses(model: &AppModel) -> Vec<String> {
    match shown(model).1 {
        Shown::Rows { rows, .. } => rows.into_iter().map(|row| row.status).collect(),
        other => panic!("expected rows, got {other:?}"),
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
        })
    );
    assert!(loaded.issues.is_some());
}

#[test]
fn a_project_reload_hides_the_header_and_the_list_until_the_projects_answer() {
    let mut model = model();
    answer(&mut model, "A", 1, page(&["A-1"]));
    assert!(main(&model).header.is_some());
    model.projects = crate::state::projects::ProjectsState::Loading;
    let view = main(&model);
    assert_eq!(view.header, None);
    assert!(view.issues.is_none());
}

#[test]
fn a_switch_leaves_nothing_of_the_previous_projects_list_state() {
    let mut model = model();
    answer(&mut model, "A", 1, page(&["A-1", "A-2"]));
    select(&mut model, "B");
    assert_eq!(shown(&model), ("B".to_string(), Shown::Loading));

    refuse(&mut model, "B", 2);
    assert!(matches!(shown(&model), (_, Shown::Failed(_))));
    select(&mut model, "A");
    let (project, state) = shown(&model);
    assert_eq!(project, "A");
    assert!(matches!(state, Shown::Rows { .. }));
    select(&mut model, "C");
    assert_eq!(shown(&model), ("C".to_string(), Shown::Loading));

    answer(&mut model, "C", 4, page(&[]));
    assert_eq!(shown(&model), ("C".to_string(), Shown::Empty));
    select(&mut model, "B");
    assert_eq!(shown(&model), ("B".to_string(), Shown::Loading));
}

#[test]
fn a_visited_project_with_an_empty_earlier_result_shows_the_empty_state_at_once() {
    let mut model = model();
    answer(&mut model, "A", 1, page(&[]));
    select(&mut model, "B");
    select(&mut model, "A");
    assert_eq!(shown(&model), ("A".to_string(), Shown::Empty));
}

#[test]
fn a_visited_project_shows_its_earlier_rows_while_the_refresh_is_out_and_then_the_refresh() {
    let mut model = model();
    answer(&mut model, "A", 1, page(&["A-1"]));
    select(&mut model, "B");
    assert_eq!(shown(&model), ("B".to_string(), Shown::Loading));
    select(&mut model, "A");
    assert_eq!(keys(&model), ["A-1"]);
    answer_shows(&mut model, "A", 3, &["A-1", "A-2"]);
}

#[test]
fn a_failed_refresh_shows_the_error_and_keeps_the_earlier_rows_for_the_next_visit() {
    let mut model = model();
    answer(&mut model, "A", 1, page(&["A-1"]));
    select(&mut model, "B");
    select(&mut model, "A");
    refuse(&mut model, "A", 3);
    assert!(matches!(shown(&model), (_, Shown::Failed(_))));
    select(&mut model, "B");
    select(&mut model, "A");
    assert_eq!(keys(&model), ["A-1"]);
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
    let mut model = model();
    answer(&mut model, "A", 1, page(&["A-1", "A-2"]));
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
    assert_eq!(statuses(&model), ["To Do"]);
    assert_eq!(keys(&model), ["B-1"]);
    select(&mut model, "A");
    assert_eq!(statuses(&model), ["Done", "To Do"]);
}

#[test]
fn signing_out_and_in_again_forgets_every_visited_project() {
    let mut model = model();
    answer(&mut model, "A", 1, page(&["A-1"]));
    sign_in(&mut model);
    assert_eq!(shown(&model), ("A".to_string(), Shown::Loading));
}

#[test]
fn selecting_the_current_project_sends_no_read() {
    let mut model = model();
    answer(&mut model, "A", 1, page(&["A-1"]));
    let cmds = model.update(Msg::Intent(Intent::SelectProject {
        key: "A".to_string(),
    }));
    assert!(cmds.is_empty());
    assert_eq!(keys(&model), ["A-1"]);
}

#[test]
fn a_page_of_the_current_load_with_a_token_asks_for_the_next_page_with_that_token() {
    let mut model = model();

    let cmds = answered(&mut model, "A", 1, paged(&["A-1"], "t2"));

    let [
        Cmd::LoadMoreIssues {
            project,
            generation,
            next,
            ..
        },
    ] = cmds.as_slice()
    else {
        panic!("expected one LoadMoreIssues, got {} commands", cmds.len());
    };
    assert_eq!((project.as_str(), *generation), ("A", 1));
    assert_eq!(next, &token("t2"));
    assert_eq!(keys(&model), ["A-1"]);
}

#[test]
fn a_page_of_an_older_generation_changes_nothing_and_asks_for_nothing() {
    let mut model = model();
    select(&mut model, "B");
    select(&mut model, "A");
    answered(&mut model, "A", 3, paged(&["A-1"], "t2"));
    let before = main(&model);

    let cmds = answered(&mut model, "A", 1, paged(&["A-9"], "old"));

    assert_eq!(cmds.len(), 0);
    assert_eq!(main(&model), before);
}

#[test]
fn a_page_after_sign_out_changes_nothing_and_asks_for_nothing() {
    let mut model = model();
    answered(&mut model, "A", 1, paged(&["A-1"], "t2"));
    let epoch = model.epoch;
    model.update(Msg::Intent(Intent::SignOut));

    let cmds = model.update(Msg::IssuesLoaded {
        epoch,
        project: "A".to_string(),
        generation: 1,
        result: Ok(paged(&["A-2"], "t3")),
    });

    assert_eq!(cmds.len(), 0);
    assert!(matches!(model.snapshot().screen, Screen::SignIn(_)));
}

#[test]
fn an_error_before_the_first_page_is_a_failed_list() {
    let mut model = model();

    refuse(&mut model, "A", 1);

    assert!(matches!(shown(&model), (_, Shown::Failed(_))));
}

#[test]
fn an_error_after_the_first_page_keeps_the_rows_and_shows_the_error() {
    let mut model = model();
    answered(&mut model, "A", 1, paged(&["A-1", "A-2"], "t2"));

    refuse(&mut model, "A", 1);

    match shown(&model).1 {
        Shown::Rows {
            rows,
            cap_notice,
            loading_more,
            error,
        } => {
            assert_eq!(rows.len(), 2);
            assert!(!cap_notice);
            assert!(!loading_more);
            assert!(error.is_some_and(|text| text.contains("500")));
        }
        other => panic!("expected rows, got {other:?}"),
    }
}

#[test]
fn trying_again_after_a_later_error_clears_rows_and_pane_and_loads_from_page_one() {
    let mut model = model();
    answered(&mut model, "A", 1, paged(&["A-1", "A-2"], "t2"));
    model.update(Msg::Intent(Intent::SelectIssue {
        key: "A-1".to_string(),
    }));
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
fn a_capped_list_shows_the_notice_and_its_interim_rows_do_not() {
    let mut model = model();
    let many: Vec<String> = (1..=1000).map(|n| format!("A-{n}")).collect();
    let names: Vec<&str> = many.iter().map(String::as_str).collect();

    let cmds = answered(&mut model, "A", 1, paged(&names, "t2"));
    assert_eq!(cmds.len(), 0);
    assert!(matches!(
        shown(&model).1,
        Shown::Rows {
            cap_notice: true,
            loading_more: false,
            ..
        }
    ));

    select(&mut model, "B");
    select(&mut model, "A");
    assert!(matches!(
        shown(&model).1,
        Shown::Rows {
            cap_notice: false,
            loading_more: false,
            ..
        }
    ));
}

#[test]
fn an_empty_first_page_with_a_token_stays_loading_and_asks_for_the_next_page() {
    let mut model = model();

    let cmds = answered(&mut model, "A", 1, paged(&[], "t2"));

    assert!(matches!(cmds.as_slice(), [Cmd::LoadMoreIssues { .. }]));
    assert_eq!(shown(&model), ("A".to_string(), Shown::Loading));
}

#[test]
fn the_page_after_an_empty_first_page_decides_the_state() {
    let mut rows = model();
    answered(&mut rows, "A", 1, paged(&[], "t2"));
    answered(&mut rows, "A", 1, paged(&["A-1", "A-2"], "t3"));
    match shown(&rows).1 {
        Shown::Rows {
            rows, loading_more, ..
        } => {
            assert_eq!(rows.len(), 2);
            assert!(loading_more);
        }
        other => panic!("expected rows, got {other:?}"),
    }

    let mut empty = model();
    answered(&mut empty, "A", 1, paged(&[], "t2"));
    answered(&mut empty, "A", 1, page(&[]));
    assert_eq!(shown(&empty), ("A".to_string(), Shown::Empty));

    let mut failed = model();
    answered(&mut failed, "A", 1, paged(&[], "t2"));
    fail_with(&mut failed, "A", 1, 503);
    assert_eq!(
        shown(&failed),
        (
            "A".to_string(),
            Shown::Failed("Jira answered with HTTP 503.".to_string())
        )
    );
}

#[test]
fn a_refresh_with_an_empty_first_page_and_a_token_keeps_the_earlier_rows() {
    let mut model = model();
    answered(&mut model, "A", 1, page(&["A-1", "A-2", "A-3"]));
    select(&mut model, "B");
    select(&mut model, "A");

    let cmds = answered(&mut model, "A", 3, paged(&[], "t2"));

    assert!(matches!(cmds.as_slice(), [Cmd::LoadMoreIssues { .. }]));
    assert_eq!(keys(&model), ["A-1", "A-2", "A-3"]);
    match shown(&model).1 {
        Shown::Rows { loading_more, .. } => assert!(!loading_more),
        other => panic!("expected rows, got {other:?}"),
    }
    answered(&mut model, "A", 3, page(&["A-9"]));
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
    let cmds = first.update(Msg::IssuesLoaded {
        epoch: first.epoch,
        project: "A".to_string(),
        generation: 1,
        result: Err(JiraError::status(401, Vec::new())),
    });
    assert!(matches!(first.snapshot().screen, Screen::SignIn(_)));
    assert!(matches!(cmds.first(), Some(Cmd::EndSession)));

    let mut later = model();
    answered(&mut later, "A", 1, paged(&["A-1"], "t2"));
    fail_with(&mut later, "A", 1, 401);
    assert!(matches!(later.snapshot().screen, Screen::SignIn(_)));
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
        Shown::Rows { loading_more, .. } => assert!(loading_more),
        other => panic!("expected rows, got {other:?}"),
    }
    answered(&mut model, "A", 1, page(&["A-2"]));
    match shown(&model).1 {
        Shown::Rows { loading_more, .. } => assert!(!loading_more),
        other => panic!("expected rows, got {other:?}"),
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
        Msg::IssuesLoaded {
            epoch: old,
            project: "A".to_string(),
            generation: 1,
            result: Ok(page(&["A-9"])),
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
        Cmd::LoadMoreIssues {
            epoch: 1,
            project: "A".to_string(),
            generation: 1,
            next: token("t"),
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
        result: Ok(IssueDetail {
            key: "A-1".to_string(),
            fields: jira_api::DetailFields {
                summary: "Summary of A-1".to_string(),
                status: status("To Do"),
                description: None,
            },
        }),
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
