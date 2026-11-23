#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use adf::{Block, DescriptionView, Inline};
use j4m_core::Intent;
use j4m_core::copy;
use j4m_core::snapshot::{IssuesState, MessageKind, PaneBody, PickerView, RowView};
use j4m_core::test_support::CoreHarness;
use jira_api::fake::{Call, FakeJira, Held, Recorded, scenarios};
use serde_json::{Value, json};
use support::{issues_view, main_view, pane_view, row_keys, signed_in};

const IN_PROGRESS: &str = "20001";
const DONE: &str = "20003";

fn settled(harness: CoreHarness) -> CoreHarness {
    harness.advance(Duration::from_secs(3));
    harness
}

fn ready() -> CoreHarness {
    settled(signed_in())
}

fn ready_with(jira: FakeJira) -> CoreHarness {
    let harness = CoreHarness::builder().jira(jira).start();
    harness.sign_in();
    settled(harness)
}

fn select(harness: &CoreHarness, key: &str) {
    harness.send(Intent::SelectIssue {
        key: key.to_string(),
    });
}

fn pick(harness: &CoreHarness, key: &str, status_id: &str) {
    harness.send(Intent::PickStatus {
        key: key.to_string(),
        status_id: status_id.to_string(),
    });
}

fn rows(harness: &CoreHarness) -> Vec<RowView> {
    match issues_view(harness).state {
        IssuesState::Rows { rows, .. } => rows,
        other => panic!("expected rows, got {other:?}"),
    }
}

fn row(harness: &CoreHarness, key: &str) -> RowView {
    rows(harness)
        .into_iter()
        .find(|row| row.key == key)
        .unwrap_or_else(|| panic!("expected a row for {key}"))
}

fn shown(harness: &CoreHarness) -> (DescriptionView, PickerView) {
    match pane_view(harness).body {
        PaneBody::Shown {
            description,
            picker,
        } => (description, picker),
        other => panic!("expected the loaded pane, got {other:?}"),
    }
}

fn picker(harness: &CoreHarness) -> PickerView {
    shown(harness).1
}

fn description(harness: &CoreHarness) -> DescriptionView {
    shown(harness).0
}

fn option_names(harness: &CoreHarness) -> Vec<String> {
    match picker(harness) {
        PickerView::Ready { options, .. } => {
            options.into_iter().map(|option| option.name).collect()
        }
        other => panic!("expected a ready picker, got {other:?}"),
    }
}

fn picker_disabled(harness: &CoreHarness) -> bool {
    match picker(harness) {
        PickerView::Ready { disabled, .. } => disabled,
        other => panic!("expected a ready picker, got {other:?}"),
    }
}

fn retry_held(harness: &CoreHarness, call: Call, intent: Intent) -> Held {
    let held = harness.jira.hold_on(call, "CASE-3");
    harness.send(intent);
    held
}

fn assert_reading_again(harness: &CoreHarness) {
    assert_eq!(pane_view(harness).body, PaneBody::Loading);
}

fn assert_loading_statuses(harness: &CoreHarness) {
    assert_eq!(picker(harness), PickerView::Loading);
}

fn requests_of(harness: &CoreHarness, call: Call) -> Vec<Recorded> {
    harness
        .jira
        .requests()
        .into_iter()
        .filter(|request| request.call == call)
        .collect()
}

fn message_text(harness: &CoreHarness) -> Option<String> {
    harness.snapshot().message.map(|message| message.text)
}

fn assert_restored_to_do(harness: &CoreHarness, key: &str) {
    let row = row(harness, key);
    assert_eq!(row.status, "To Do");
    assert!(!row.saving);
    let pane = pane_view(harness);
    assert_eq!(pane.status, "To Do");
    assert!(!pane.saving);
}

fn failure_message(harness: &CoreHarness) -> String {
    let message = harness.snapshot().message.unwrap();
    assert_eq!(message.kind, MessageKind::Failure);
    message.text
}

fn assert_message_lasts_4_2_seconds(harness: &CoreHarness) {
    harness.advance(Duration::from_millis(4100));
    assert!(harness.snapshot().message.is_some());
    harness.advance(Duration::from_millis(100));
    assert!(harness.snapshot().message.is_none());
}

fn text(value: &str) -> Value {
    json!({"type": "text", "text": value})
}

fn paragraph(inlines: &[Value]) -> Value {
    json!({"type": "paragraph", "content": inlines})
}

fn document(blocks: &[Value]) -> Value {
    json!({"type": "doc", "version": 1, "content": blocks})
}

fn plain(value: &str) -> Block {
    Block::Paragraph(vec![Inline::Text(value.to_string())])
}

#[test]
fn selecting_a_row_marks_it_and_shows_the_pane_while_the_read_loads() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::ReadIssue, "CASE-3");
    select(&harness, "CASE-3");
    let marked: Vec<String> = rows(&harness)
        .into_iter()
        .filter(|row| row.selected)
        .map(|row| row.key)
        .collect();
    assert_eq!(marked, vec!["CASE-3".to_string()]);
    let pane = pane_view(&harness);
    assert_eq!(pane.key, "CASE-3");
    assert_eq!(pane.summary, "Archive closed cases");
    assert_eq!(pane.body, PaneBody::Loading);
    held.release();
    harness.settle();
    let (description, picker) = shown(&harness);
    assert_eq!(description, DescriptionView::Empty);
    assert!(matches!(
        picker,
        PickerView::Ready {
            disabled: false,
            ..
        }
    ));
}

#[test]
fn closing_the_pane_clears_the_selection() {
    let harness = ready();
    select(&harness, "CASE-3");
    harness.send(Intent::ClosePane);
    assert!(main_view(&harness).pane.is_none());
    assert!(rows(&harness).iter().all(|row| !row.selected));
}

#[test]
fn a_refused_read_shows_the_status_and_retry_loads_the_issue() {
    let harness = ready();
    harness.jira.refuse_next_on(Call::ReadIssue, "CASE-3", 404);
    select(&harness, "CASE-3");
    let PaneBody::Failed(error) = pane_view(&harness).body else {
        panic!("expected a failed pane");
    };
    assert!(error.contains("404"));
    let held = retry_held(&harness, Call::ReadIssue, Intent::RetryIssue);
    assert_reading_again(&harness);
    held.release();
    harness.settle();
    assert_eq!(description(&harness), DescriptionView::Empty);
    assert_eq!(requests_of(&harness, Call::ReadIssue).len(), 2);
}

#[test]
fn a_late_read_for_another_row_is_dropped() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::ReadIssue, "CASE-1");
    select(&harness, "CASE-1");
    select(&harness, "CASE-3");
    assert_eq!(pane_view(&harness).key, "CASE-3");
    held.release();
    harness.settle();
    assert_eq!(requests_of(&harness, Call::ReadIssue).len(), 2);
    let pane = pane_view(&harness);
    assert_eq!(pane.key, "CASE-3");
    assert_eq!(pane.summary, "Archive closed cases");
    assert_eq!(description(&harness), DescriptionView::Empty);
    assert!(row(&harness, "CASE-3").selected);
    assert!(!row(&harness, "CASE-1").selected);
}

#[test]
fn a_late_read_after_the_pane_closed_is_dropped() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::ReadIssue, "CASE-1");
    select(&harness, "CASE-1");
    harness.send(Intent::ClosePane);
    held.release();
    harness.settle();
    assert!(main_view(&harness).pane.is_none());
}

#[test]
fn rich_descriptions_reach_the_snapshot_as_the_converter_reads_them() {
    let jira = FakeJira::mockup_world();
    let doc = document(&[
        json!({"type": "heading", "attrs": {"level": 2}, "content": [
            {"type": "text", "text": "Plan", "marks": [{"type": "strong"}]}
        ]}),
        json!({"type": "bulletList", "content": [{"type": "listItem", "content": [
            paragraph(&[text("outer")]),
            {"type": "orderedList", "content": [
                {"type": "listItem", "content": [paragraph(&[text("inner")])]}
            ]}
        ]}]}),
        json!({"type": "codeBlock", "content": [text("let a = 1;")]}),
        paragraph(&[
            text("see "),
            json!({"type": "text", "text": "the docs", "marks": [
                {"type": "link", "attrs": {"href": "https://example.test"}}
            ]}),
            json!({"type": "hardBreak"}),
            json!({"type": "emoji", "attrs": {"shortName": ":smile:", "text": ":smile:"}}),
        ]),
    ]);
    scenarios::with_rich_description(&jira, "CASE-3", doc);
    let harness = ready_with(jira);
    select(&harness, "CASE-3");
    let expected = DescriptionView::Blocks(vec![
        Block::Heading {
            level: 2,
            inlines: vec![Inline::Text("Plan".to_string())],
        },
        Block::List {
            ordered: false,
            items: vec![vec![
                plain("outer"),
                Block::List {
                    ordered: true,
                    items: vec![vec![plain("inner")]],
                },
            ]],
        },
        Block::CodeBlock("let a = 1;".to_string()),
        Block::Paragraph(vec![
            Inline::Text("see ".to_string()),
            Inline::Text("the docs".to_string()),
            Inline::HardBreak,
            Inline::Unsupported,
        ]),
    ]);
    assert_eq!(description(&harness), expected);
}

#[test]
fn unsupported_nodes_show_in_place_and_empty_descriptions_are_empty() {
    let jira = FakeJira::mockup_world();
    let doc = document(&[
        json!({"type": "table", "content": []}),
        json!({"type": "panel", "content": []}),
        json!({"type": "blockquote", "content": []}),
        json!({"type": "mediaSingle", "content": []}),
        json!({"type": "rule"}),
        paragraph(&[
            text("hi "),
            json!({"type": "mention", "attrs": {"id": "u1"}}),
        ]),
    ]);
    scenarios::with_rich_description(&jira, "CASE-3", doc);
    scenarios::with_rich_description(&jira, "CASE-5", document(&[]));
    scenarios::with_no_description(&jira, "CASE-1");
    let harness = ready_with(jira);
    select(&harness, "CASE-3");
    let mut expected = vec![Block::Unsupported; 5];
    expected.push(Block::Paragraph(vec![
        Inline::Text("hi ".to_string()),
        Inline::Unsupported,
    ]));
    assert_eq!(description(&harness), DescriptionView::Blocks(expected));
    select(&harness, "CASE-5");
    assert_eq!(description(&harness), DescriptionView::Empty);
    select(&harness, "CASE-1");
    assert_eq!(description(&harness), DescriptionView::Empty);
}

#[test]
fn the_pane_is_read_only_and_sends_only_reads() {
    let jira = FakeJira::mockup_world();
    scenarios::with_rich_description(
        &jira,
        "CASE-3",
        document(&[json!({"type": "table", "content": []})]),
    );
    scenarios::with_no_description(&jira, "CASE-4");
    let harness = ready_with(jira);
    harness.jira.clear_requests();
    select(&harness, "CASE-3");
    assert_eq!(
        description(&harness),
        DescriptionView::Blocks(vec![Block::Unsupported])
    );
    select(&harness, "CASE-4");
    assert_eq!(description(&harness), DescriptionView::Empty);
    let requests = harness.jira.requests();
    assert_eq!(requests.len(), 4);
    assert_eq!(requests_of(&harness, Call::ReadIssue).len(), 2);
    assert_eq!(requests_of(&harness, Call::Transitions).len(), 2);
}

#[test]
fn the_picker_lists_each_status_once_in_jiras_order_without_the_current_one() {
    let jira = FakeJira::mockup_world();
    scenarios::with_duplicate_transitions(&jira, "CASE-3");
    let harness = ready_with(jira);
    select(&harness, "CASE-3");
    assert_eq!(option_names(&harness), vec!["In Progress", "Done"]);
    pick(&harness, "CASE-3", IN_PROGRESS);
    let sent = requests_of(&harness, Call::RunTransition);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].detail, "21");
}

#[test]
fn the_picker_is_disabled_with_a_mark_while_the_transitions_load() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::Transitions, "CASE-3");
    select(&harness, "CASE-3");
    assert_eq!(picker(&harness), PickerView::Loading);
    held.release();
    harness.settle();
    assert_eq!(
        option_names(&harness),
        vec!["In Progress", "In Review", "Done"]
    );
}

#[test]
fn a_refused_transition_list_names_the_status_and_retry_loads_it_again() {
    let harness = ready();
    harness
        .jira
        .refuse_next_on(Call::Transitions, "CASE-3", 500);
    select(&harness, "CASE-3");
    let PickerView::Failed(error) = picker(&harness) else {
        panic!("expected a failed picker");
    };
    assert!(error.contains("500"));
    let held = retry_held(&harness, Call::Transitions, Intent::RetryTransitions);
    assert_loading_statuses(&harness);
    held.release();
    harness.settle();
    assert_eq!(
        option_names(&harness),
        vec!["In Progress", "In Review", "Done"]
    );
}

#[test]
fn an_issue_with_no_other_status_says_so() {
    let jira = FakeJira::mockup_world();
    scenarios::with_no_transitions(&jira, "CASE-3");
    let harness = ready_with(jira);
    select(&harness, "CASE-3");
    assert_eq!(
        picker(&harness),
        PickerView::Empty(copy::NO_OTHER_STATUS.to_string())
    );
}

#[test]
fn picking_a_status_shows_it_at_once_and_blocks_a_second_pick() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::RunTransition, "CASE-3");
    select(&harness, "CASE-3");
    pick(&harness, "CASE-3", IN_PROGRESS);
    let row_now = row(&harness, "CASE-3");
    assert_eq!(row_now.status, "In Progress");
    assert!(row_now.saving);
    let pane = pane_view(&harness);
    assert_eq!(pane.status, "In Progress");
    assert!(pane.saving);
    assert!(picker_disabled(&harness));
    pick(&harness, "CASE-3", DONE);
    assert_eq!(requests_of(&harness, Call::RunTransition).len(), 1);
    assert_eq!(row(&harness, "CASE-3").status, "In Progress");
    drop(held);
}

#[test]
fn saving_survives_closing_the_pane_and_moving_to_another_row() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::RunTransition, "CASE-3");
    select(&harness, "CASE-3");
    pick(&harness, "CASE-3", IN_PROGRESS);
    harness.send(Intent::ClosePane);
    let closed = row(&harness, "CASE-3");
    assert!(closed.saving);
    assert_eq!(closed.status, "In Progress");
    select(&harness, "CASE-4");
    assert!(row(&harness, "CASE-3").saving);
    assert!(!pane_view(&harness).saving);
    assert!(!picker_disabled(&harness));
    select(&harness, "CASE-3");
    let pane = pane_view(&harness);
    assert_eq!(pane.key, "CASE-3");
    assert_eq!(pane.status, "In Progress");
    assert!(pane.saving);
    assert!(picker_disabled(&harness));
    assert!(row(&harness, "CASE-3").saving);
    drop(held);
}

#[test]
fn saving_survives_a_project_switch_and_finishes_on_return() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::RunTransition, "CASE-3");
    select(&harness, "CASE-3");
    pick(&harness, "CASE-3", IN_PROGRESS);
    harness.send(Intent::SelectProject {
        key: "CASE1".to_string(),
    });
    assert!(main_view(&harness).pane.is_none());
    harness.send(Intent::SelectProject {
        key: "CASE".to_string(),
    });
    let back = row(&harness, "CASE-3");
    assert!(back.saving);
    assert_eq!(back.status, "In Progress");
    held.release();
    harness.settle();
    let done = row(&harness, "CASE-3");
    assert!(!done.saving);
    assert_eq!(done.status, "In Progress");
}

#[test]
fn a_confirmed_change_is_read_back_and_shown_in_the_row_and_the_pane() {
    let harness = ready();
    select(&harness, "CASE-3");
    harness.jira.clear_requests();
    pick(&harness, "CASE-3", IN_PROGRESS);
    let writes: Vec<Recorded> = harness
        .jira
        .requests()
        .into_iter()
        .filter(|request| matches!(request.call, Call::RunTransition | Call::ReadStatus))
        .collect();
    let expected = vec![
        Recorded {
            call: Call::RunTransition,
            target: "CASE-3".to_string(),
            detail: "21".to_string(),
            token: None,
        },
        Recorded {
            call: Call::ReadStatus,
            target: "CASE-3".to_string(),
            detail: String::new(),
            token: None,
        },
    ];
    assert_eq!(writes, expected);
    let row_now = row(&harness, "CASE-3");
    assert!(!row_now.saving);
    assert_eq!(row_now.status, "In Progress");
    let pane = pane_view(&harness);
    assert!(!pane.saving);
    assert_eq!(pane.status, "In Progress");
    assert!(!picker_disabled(&harness));
    assert!(!option_names(&harness).contains(&"In Progress".to_string()));
}

#[test]
fn a_done_status_keeps_the_issue_on_screen() {
    let harness = ready();
    select(&harness, "CASE-3");
    pick(&harness, "CASE-3", DONE);
    let row_now = row(&harness, "CASE-3");
    assert_eq!(row_now.status, "Done");
    assert!(!row_now.saving);
    assert_eq!(pane_view(&harness).status, "Done");
    assert!(row_keys(&harness).contains(&"CASE-3".to_string()));
}

#[test]
fn a_refused_change_restores_the_status_and_names_the_issue_for_4_2_seconds() {
    let harness = ready();
    select(&harness, "CASE-3");
    harness
        .jira
        .refuse_next_on(Call::RunTransition, "CASE-3", 400);
    pick(&harness, "CASE-3", IN_PROGRESS);
    assert_restored_to_do(&harness, "CASE-3");
    let message = failure_message(&harness);
    assert!(message.contains("CASE-3"));
    assert!(message.contains("400"));
    assert_eq!(requests_of(&harness, Call::RunTransition).len(), 1);
    assert_eq!(requests_of(&harness, Call::ReadStatus).len(), 0);
    assert!(!picker_disabled(&harness));
    assert_message_lasts_4_2_seconds(&harness);
}

#[test]
fn a_transition_with_no_answer_is_restored_after_30_seconds_and_never_retried() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::RunTransition, "CASE-3");
    select(&harness, "CASE-3");
    pick(&harness, "CASE-3", IN_PROGRESS);
    assert!(row(&harness, "CASE-3").saving);
    harness.advance(copy::NO_ANSWER_TIME);
    assert_restored_to_do(&harness, "CASE-3");
    assert_eq!(
        message_text(&harness),
        Some(copy::could_not_reach_to_change("CASE-3"))
    );
    assert_message_lasts_4_2_seconds(&harness);
    harness.advance(Duration::from_secs(60));
    assert_eq!(requests_of(&harness, Call::RunTransition).len(), 1);
    assert_eq!(requests_of(&harness, Call::ReadStatus).len(), 0);
    drop(held);
}

#[test]
fn a_failed_read_back_is_unconfirmed_and_leaves_the_last_known_status() {
    let harness = ready();
    select(&harness, "CASE-3");
    harness.jira.refuse_next_on(Call::ReadStatus, "CASE-3", 500);
    pick(&harness, "CASE-3", IN_PROGRESS);
    assert_restored_to_do(&harness, "CASE-3");
    let message = failure_message(&harness);
    assert!(message.contains("CASE-3"));
    assert!(message.contains("500"));
    assert!(message.contains("could not be confirmed"));
    assert_eq!(requests_of(&harness, Call::RunTransition).len(), 1);
}

#[test]
fn a_read_with_no_answer_fails_with_could_not_reach_jira_and_retry_loads_it() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::ReadIssue, "CASE-3");
    select(&harness, "CASE-3");
    harness.advance(copy::NO_ANSWER_TIME);
    let PaneBody::Failed(error) = pane_view(&harness).body else {
        panic!("expected a failed pane");
    };
    assert!(error.contains(copy::COULD_NOT_REACH));
    assert!(!error.contains("HTTP"));
    held.release();
    let held = retry_held(&harness, Call::ReadIssue, Intent::RetryIssue);
    assert_reading_again(&harness);
    held.release();
    harness.settle();
    assert_eq!(description(&harness), DescriptionView::Empty);
}

#[test]
fn a_transition_list_with_no_answer_fails_with_could_not_reach_jira_and_retry_loads_it() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::Transitions, "CASE-3");
    select(&harness, "CASE-3");
    harness.advance(copy::NO_ANSWER_TIME);
    let PickerView::Failed(error) = picker(&harness) else {
        panic!("expected a failed picker");
    };
    assert!(error.contains(copy::COULD_NOT_REACH));
    assert!(!error.contains("HTTP"));
    held.release();
    let held = retry_held(&harness, Call::Transitions, Intent::RetryTransitions);
    assert_loading_statuses(&harness);
    held.release();
    harness.settle();
    assert_eq!(
        option_names(&harness),
        vec!["In Progress", "In Review", "Done"]
    );
}

#[test]
fn a_read_back_with_no_answer_is_unconfirmed_without_an_http_status() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::ReadStatus, "CASE-3");
    select(&harness, "CASE-3");
    pick(&harness, "CASE-3", IN_PROGRESS);
    assert!(row(&harness, "CASE-3").saving);
    harness.advance(copy::NO_ANSWER_TIME);
    assert_restored_to_do(&harness, "CASE-3");
    let message = failure_message(&harness);
    assert!(message.contains("CASE-3"));
    assert!(message.contains(copy::COULD_NOT_REACH));
    assert!(!message.contains("HTTP"));
    assert_eq!(requests_of(&harness, Call::RunTransition).len(), 1);
    drop(held);
}
