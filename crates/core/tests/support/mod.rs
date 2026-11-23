#![allow(dead_code)]

use j4m_core::Intent;
use j4m_core::snapshot::{
    IssuesState, IssuesView, MainView, PaneView, ProjectsView, RowView, Screen, SignInView,
};
use j4m_core::test_support::CoreHarness;
use jira_api::JiraError;

pub fn sign_in_view(harness: &CoreHarness) -> SignInView {
    match harness.snapshot().screen {
        Screen::SignIn(view) => view,
        other => panic!("expected the sign-in screen, got {other:?}"),
    }
}

pub fn main_view(harness: &CoreHarness) -> MainView {
    match harness.snapshot().screen {
        Screen::Main(view) => *view,
        other => panic!("expected the main screen, got {other:?}"),
    }
}

pub fn issues_view(harness: &CoreHarness) -> IssuesView {
    main_view(harness)
        .issues
        .unwrap_or_else(|| panic!("expected an issues view"))
}

pub fn pane_view(harness: &CoreHarness) -> PaneView {
    main_view(harness)
        .pane
        .unwrap_or_else(|| panic!("expected an open pane"))
}

pub fn row_keys(harness: &CoreHarness) -> Vec<String> {
    match issues_view(harness).state {
        IssuesState::Rows { rows, .. } => rows.into_iter().map(|row| row.key).collect(),
        other => panic!("expected rows, got {other:?}"),
    }
}

pub fn project_keys(harness: &CoreHarness) -> Vec<String> {
    match main_view(harness).projects {
        ProjectsView::Loaded(entries) => entries.into_iter().map(|entry| entry.key).collect(),
        other => panic!("expected loaded projects, got {other:?}"),
    }
}

pub fn signed_in() -> CoreHarness {
    let harness = CoreHarness::builder().start();
    harness.sign_in();
    harness
}

pub fn open_first_issue(harness: &CoreHarness) -> String {
    let key = row_keys(harness)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("expected at least one row"));
    harness.send(Intent::SelectIssue { key: key.clone() });
    key
}

pub fn current_projects(harness: &CoreHarness) -> Vec<String> {
    match main_view(harness).projects {
        ProjectsView::Loaded(entries) => entries
            .into_iter()
            .filter(|entry| entry.current)
            .map(|entry| entry.key)
            .collect(),
        other => panic!("expected loaded projects, got {other:?}"),
    }
}

pub fn issue_states(harness: &CoreHarness) -> Vec<IssuesState> {
    harness
        .published()
        .into_iter()
        .filter_map(|snapshot| match snapshot.screen {
            Screen::Main(main) => main.issues.map(|issues| issues.state),
            _ => None,
        })
        .collect()
}

pub fn state_kinds(states: &[IssuesState]) -> Vec<&'static str> {
    let mut kinds: Vec<&'static str> = Vec::new();
    for state in states {
        let kind = match state {
            IssuesState::Loading => "Loading",
            IssuesState::Rows { .. } => "Rows",
            IssuesState::Empty => "Empty",
            IssuesState::Failed(_) => "Failed",
        };
        if kinds.last() != Some(&kind) {
            kinds.push(kind);
        }
    }
    kinds
}

pub fn showed_loading_more(states: &[IssuesState]) -> bool {
    states.iter().any(|state| {
        matches!(
            state,
            IssuesState::Rows {
                loading_more: true,
                ..
            }
        )
    })
}

pub const IN_PROGRESS: &str = "20001";

pub fn select(harness: &CoreHarness, key: &str) {
    harness.send(Intent::SelectIssue {
        key: key.to_string(),
    });
}

pub fn pick(harness: &CoreHarness, key: &str) {
    harness.send(Intent::PickStatus {
        key: key.to_string(),
        status_id: IN_PROGRESS.to_string(),
    });
}

pub fn rate_limited(seconds: Option<u64>) -> JiraError {
    JiraError::RateLimited {
        retry_after: seconds,
    }
}

pub fn select_project(harness: &CoreHarness, key: &str) {
    harness.send(Intent::SelectProject {
        key: key.to_string(),
    });
}

pub fn row_view(harness: &CoreHarness, key: &str) -> RowView {
    match issues_view(harness).state {
        IssuesState::Rows { rows, .. } => rows
            .into_iter()
            .find(|row| row.key == key)
            .unwrap_or_else(|| panic!("expected a row for {key}")),
        other => panic!("expected rows, got {other:?}"),
    }
}
