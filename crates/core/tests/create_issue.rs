#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::Intent;
use j4m_core::copy;
use j4m_core::snapshot::{CreateView, Screen};
use j4m_core::test_support::{CoreHarness, TEST_TOKEN};
use jira_api::JiraError;
use jira_api::fake::Call;
use support::{main_view, rate_limited, ready_with, requests_of, row_keys, signed_in};

fn dialog(harness: &CoreHarness) -> CreateView {
    main_view(harness).create.unwrap()
}

fn open_ready(harness: &CoreHarness) -> CreateView {
    harness.send(Intent::OpenCreate);
    harness.settle_until(|_| dialog(harness).can_create());
    dialog(harness)
}

fn open_on_task(harness: &CoreHarness) {
    let shown = open_ready(harness);
    let task = shown.types.iter().find(|kind| kind.name == "Task").unwrap();
    harness.send(Intent::ChooseCreateType {
        id: task.id.clone(),
    });
    harness
        .settle_until(|_| dialog(harness).can_create() && dialog(harness).line.ends_with("Task"));
}

fn type_summary(harness: &CoreHarness, text: &str) {
    harness.send(Intent::SetCreateSummary {
        text: text.to_string(),
    });
}

fn creates(harness: &CoreHarness) -> usize {
    requests_of(harness, Call::CreateIssue).len()
}

#[test]
fn a_create_reads_the_screens_then_adds_the_row_once_without_a_new_search() {
    let harness = signed_in();
    let before = requests_of(&harness, Call::Search).len();
    let listed = row_keys(&harness);

    let shown = open_ready(&harness);

    assert_eq!(shown.project_key, "CASE");
    assert_eq!(shown.line, "CASE · Bug");
    assert_eq!(
        shown
            .types
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>(),
        ["Bug", "Story", "Task"]
    );
    assert_eq!(
        shown.landing.as_deref(),
        Some("Created in CASE. It lands in the backlog.")
    );
    open_on_task(&harness);
    assert_eq!(dialog(&harness).line, "CASE · Task");
    type_summary(&harness, "Write the checklist");
    harness.send(Intent::SubmitCreate);
    harness.settle_until(
        |snapshot| matches!(&snapshot.screen, Screen::Main(main) if main.create.is_none()),
    );

    let keys = row_keys(&harness);
    let new: Vec<&String> = keys.iter().filter(|key| !listed.contains(key)).collect();
    assert_eq!(new.len(), 1);
    assert_eq!(creates(&harness), 1);
    assert_eq!(requests_of(&harness, Call::Search).len(), before);
    let toast = harness.snapshot().message.unwrap();
    assert_eq!(toast.text, format!("Created {}.", new[0]));
    assert_eq!(toast.open.as_deref(), Some(new[0].as_str()));
}

#[test]
fn a_held_create_is_one_request_and_a_second_press_sends_nothing_more() {
    let harness = signed_in();
    open_on_task(&harness);
    type_summary(&harness, "Held");
    let held = harness.jira.hold(Call::CreateIssue);

    harness.send_without_settling(Intent::SubmitCreate);
    harness.settle_until(|_| creates(&harness) == 1);
    harness.send(Intent::SubmitCreate);
    harness.send(Intent::SubmitCreate);

    assert_eq!(creates(&harness), 1);
    assert!(dialog(&harness).busy());
    held.release();
    harness.settle_until(
        |snapshot| matches!(&snapshot.screen, Screen::Main(main) if main.create.is_none()),
    );
    assert_eq!(creates(&harness), 1);
}

#[test]
fn a_429_on_the_create_is_shown_and_never_retried_after_the_wait() {
    let harness = signed_in();
    open_on_task(&harness);
    type_summary(&harness, "Rate limited");
    harness
        .jira
        .fail_next(Call::CreateIssue, rate_limited(Some(1)));

    harness.send(Intent::SubmitCreate);
    harness.advance(Duration::from_secs(60));

    let shown = dialog(&harness);
    assert_eq!(shown.error.as_deref(), Some("Jira answered 429."));
    assert!(!shown.busy() && shown.can_create());
    assert_eq!(creates(&harness), 1);
    assert!(!row_keys(&harness).iter().any(|key| key.len() > 7));
}

#[test]
fn a_create_with_no_answer_for_thirty_seconds_shows_could_not_be_reached_and_stays_one_request() {
    let harness = signed_in();
    open_on_task(&harness);
    type_summary(&harness, "Silent");
    let _held = harness.jira.hold(Call::CreateIssue);

    harness.send(Intent::SubmitCreate);
    harness.settle_until(|_| creates(&harness) == 1);
    harness.advance(copy::NO_ANSWER_TIME);

    harness.settle_until(|_| dialog(&harness).error.is_some());
    let shown = dialog(&harness);
    assert_eq!(shown.error.as_deref(), Some("Jira could not be reached."));
    assert!(!shown.busy());
    assert_eq!(creates(&harness), 1);
}

#[test]
fn a_refusal_keeps_the_dialog_and_the_next_press_sends_one_new_request() {
    let harness = signed_in();
    open_on_task(&harness);
    type_summary(&harness, "Refused");
    harness.jira.fail_next(
        Call::CreateIssue,
        JiraError::Plain {
            code: 502,
            line: "Bad gateway".to_string(),
        },
    );

    harness.send(Intent::SubmitCreate);

    assert_eq!(
        dialog(&harness).error.as_deref(),
        Some("Jira answered 502: Bad gateway")
    );
    harness.send(Intent::SubmitCreate);
    harness.settle_until(
        |snapshot| matches!(&snapshot.screen, Screen::Main(main) if main.create.is_none()),
    );
    assert_eq!(creates(&harness), 2);
}

#[test]
fn a_401_on_the_create_returns_to_sign_in_and_the_token_is_nowhere_in_the_snapshot() {
    let harness = signed_in();
    open_on_task(&harness);
    type_summary(&harness, "Revoked");
    harness.jira.fail_next(
        Call::CreateIssue,
        JiraError::Plain {
            code: 401,
            line: "Unauthorized".to_string(),
        },
    );

    harness.send(Intent::SubmitCreate);

    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    assert!(!format!("{:?}", harness.published()).contains(TEST_TOKEN));
}

#[test]
fn the_dialog_reads_one_screen_per_chosen_type_the_boards_once_and_sends_one_create() {
    let harness = ready_with(jira_api::fake::FakeJira::mockup_world());
    open_on_task(&harness);
    type_summary(&harness, "Fields");

    harness.send(Intent::SubmitCreate);

    let sent = requests_of(&harness, Call::CreateIssue);
    assert_eq!(sent.len(), 1);
    assert_eq!(requests_of(&harness, Call::CreateFields).len(), 2);
    assert_eq!(requests_of(&harness, Call::Boards).len(), 1);
    assert_eq!(requests_of(&harness, Call::CreatableTypes).len(), 2);
}
