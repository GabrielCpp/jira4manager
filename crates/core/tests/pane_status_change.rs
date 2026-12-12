#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use adf::{Block, Description, DescriptionView, Held as HeldKind, Inline, Link, Marks, Style};
use j4m_core::Intent;
use j4m_core::copy;
use j4m_core::snapshot::{IssuesState, MessageKind, PaneBody, PickerView, RowView};
use j4m_core::test_support::{CoreHarness, TEST_TOKEN};
use jira_api::JiraError;
use jira_api::local_jira::{Call, Ending, FakeJira, Held, Recorded};
use jira_api::scenario;
use serde_json::{Value, json};
use support::{
    group_views, issues_view, main_view, message_text, option_names, pane_view, pick_status,
    picker, picker_disabled, ready_with, requests_of, select, signed_in,
};

const IN_PROGRESS: &str = "20001";
const DONE: &str = "20003";

fn settled(harness: CoreHarness) -> CoreHarness {
    harness.advance(Duration::from_secs(3));
    harness
}

fn ready() -> CoreHarness {
    settled(signed_in())
}

fn rows(harness: &CoreHarness) -> Vec<RowView> {
    match issues_view(harness).state {
        IssuesState::Groups { groups, .. } => {
            groups.into_iter().flat_map(|group| group.rows).collect()
        }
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
            ..
        } => (description.view, picker),
        other => panic!("expected the loaded pane, got {other:?}"),
    }
}

fn description(harness: &CoreHarness) -> DescriptionView {
    shown(harness).0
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
    Block::Paragraph(vec![Inline::plain(value.to_string())])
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
    assert_eq!(pane.title, None);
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
fn closing_the_pane_keeps_the_row_highlighted() {
    let harness = ready();
    select(&harness, "CASE-3");
    harness.send(Intent::ClosePane);
    assert!(main_view(&harness).pane.is_none());
    let marked: Vec<String> = rows(&harness)
        .into_iter()
        .filter(|row| row.selected)
        .map(|row| row.key)
        .collect();
    assert_eq!(marked, vec!["CASE-3".to_string()]);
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
fn a_rate_limited_read_shows_jiras_message_without_the_token() {
    let harness = ready();
    harness.jira.fail_next(
        Call::ReadIssue,
        JiraError::RateLimited {
            retry_after: None,
            messages: vec![format!("Slow down, {TEST_TOKEN}.")],
            fields: Vec::new(),
        },
    );
    select(&harness, "CASE-3");
    harness.settle_until(|_| matches!(pane_view(&harness).body, PaneBody::Failed(_)));
    assert_eq!(
        pane_view(&harness).body,
        PaneBody::Failed("HTTP 429: Slow down, [token hidden].".to_string())
    );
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
    assert_eq!(pane.title.as_deref(), Some("Archive closed cases"));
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
    scenario::with_rich_description(&jira, "CASE-3", doc);
    let harness = ready_with(jira);
    select(&harness, "CASE-3");
    let expected = DescriptionView::Shown(Description {
        blocks: vec![
            Block::Heading {
                level: 2,
                inlines: vec![Inline::Text {
                    text: "Plan".to_string(),
                    marks: Marks {
                        styles: vec![Style::Strong],
                        link: None,
                    },
                }],
            },
            Block::BulletList(vec![vec![
                plain("outer"),
                Block::OrderedList {
                    start: 1,
                    items: vec![vec![plain("inner")]],
                },
            ]]),
            Block::CodeBlock {
                language: None,
                text: "let a = 1;".to_string(),
            },
            Block::Paragraph(vec![
                Inline::plain("see ".to_string()),
                Inline::Text {
                    text: "the docs".to_string(),
                    marks: Marks {
                        styles: Vec::new(),
                        link: Some(Link {
                            href: "https://example.test".to_string(),
                            web: true,
                        }),
                    },
                },
                Inline::HardBreak,
                Inline::Placeholder("Emoji".to_string()),
            ]),
        ],
        held: vec![HeldKind::Kind("Emoji".to_string())],
    });
    assert_eq!(description(&harness), expected);
}

#[test]
fn unsupported_nodes_hold_their_place_and_empty_descriptions_are_empty() {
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
    scenario::with_rich_description(&jira, "CASE-3", doc);
    scenario::with_rich_description(&jira, "CASE-5", document(&[]));
    scenario::with_no_description(&jira, "CASE-1");
    let harness = ready_with(jira);
    select(&harness, "CASE-3");
    let hidden = |name: &str| Block::Placeholder(name.to_string());
    let expected = DescriptionView::Shown(Description {
        blocks: vec![
            hidden("Table"),
            hidden("Panel"),
            Block::Quote(Vec::new()),
            hidden("Image"),
            Block::Rule,
            Block::Paragraph(vec![
                Inline::plain("hi ".to_string()),
                Inline::Mention("@".to_string()),
            ]),
        ],
        held: ["Table", "Panel", "Image"]
            .map(|name| HeldKind::Kind(name.to_string()))
            .to_vec(),
    });
    assert_eq!(description(&harness), expected);
    select(&harness, "CASE-5");
    assert_eq!(description(&harness), DescriptionView::Empty);
    select(&harness, "CASE-1");
    assert_eq!(description(&harness), DescriptionView::Empty);
}

#[test]
fn the_pane_is_read_only_and_sends_only_reads() {
    let jira = FakeJira::mockup_world();
    scenario::with_rich_description(
        &jira,
        "CASE-3",
        document(&[json!({"type": "table", "content": []})]),
    );
    scenario::with_no_description(&jira, "CASE-4");
    let harness = ready_with(jira);
    harness.jira.clear_requests();
    select(&harness, "CASE-3");
    assert_eq!(
        description(&harness),
        DescriptionView::Shown(Description {
            blocks: vec![Block::Placeholder("Table".to_string())],
            held: vec![HeldKind::Kind("Table".to_string())],
        })
    );
    select(&harness, "CASE-4");
    assert_eq!(description(&harness), DescriptionView::Empty);
    let requests = harness.jira.requests();
    assert_eq!(requests.len(), 6);
    assert_eq!(requests_of(&harness, Call::IssueComments).len(), 2);
    assert_eq!(requests_of(&harness, Call::ReadIssue).len(), 2);
    assert_eq!(requests_of(&harness, Call::Transitions).len(), 2);
}

#[test]
fn the_picker_lists_each_status_once_in_jiras_order_without_the_current_one() {
    let jira = FakeJira::mockup_world();
    scenario::with_duplicate_transitions(&jira, "CASE-3");
    let harness = ready_with(jira);
    select(&harness, "CASE-3");
    assert_eq!(option_names(&harness), vec!["In Progress", "Done"]);
    pick_status(&harness, "CASE-3", IN_PROGRESS);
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
    scenario::with_no_transitions(&jira, "CASE-3");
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
    pick_status(&harness, "CASE-3", IN_PROGRESS);
    let row_now = row(&harness, "CASE-3");
    assert_eq!(row_now.status, "In Progress");
    assert!(row_now.saving);
    let pane = pane_view(&harness);
    assert_eq!(pane.status, "In Progress");
    assert!(pane.saving);
    assert!(picker_disabled(&harness));
    pick_status(&harness, "CASE-3", DONE);
    assert_eq!(requests_of(&harness, Call::RunTransition).len(), 1);
    assert_eq!(row(&harness, "CASE-3").status, "In Progress");
    drop(held);
}

#[test]
fn saving_survives_closing_the_pane_and_moving_to_another_row() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::RunTransition, "CASE-3");
    select(&harness, "CASE-3");
    pick_status(&harness, "CASE-3", IN_PROGRESS);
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
    pick_status(&harness, "CASE-3", IN_PROGRESS);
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
    pick_status(&harness, "CASE-3", IN_PROGRESS);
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
            ending: Ending::Answered,
        },
        Recorded {
            call: Call::ReadStatus,
            target: "CASE-3".to_string(),
            detail: String::new(),
            token: None,
            ending: Ending::Answered,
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
fn a_done_status_keeps_the_issue_on_screen_in_the_done_group_while_show_done_is_on() {
    let harness = ready();
    harness.send(Intent::ToggleShowDone);
    harness.settle();
    select(&harness, "CASE-3");
    pick_status(&harness, "CASE-3", DONE);
    let row_now = row(&harness, "CASE-3");
    assert_eq!(row_now.status, "Done");
    assert!(!row_now.saving);
    assert_eq!(pane_view(&harness).status, "Done");
    let done = group_views(&harness)
        .into_iter()
        .find(|group| group.head.name == copy::DONE_GROUP)
        .unwrap();
    assert!(done.rows.iter().any(|row| row.key == "CASE-3"));
}

#[test]
fn a_refused_change_restores_the_status_and_names_the_issue_for_4_2_seconds() {
    let harness = ready();
    select(&harness, "CASE-3");
    harness
        .jira
        .refuse_next_on(Call::RunTransition, "CASE-3", 400);
    pick_status(&harness, "CASE-3", IN_PROGRESS);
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
    pick_status(&harness, "CASE-3", IN_PROGRESS);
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
    pick_status(&harness, "CASE-3", IN_PROGRESS);
    assert_restored_to_do(&harness, "CASE-3");
    let message = failure_message(&harness);
    assert!(message.contains("CASE-3"));
    assert!(message.contains("500"));
    assert!(message.contains("could not be confirmed"));
    assert_eq!(requests_of(&harness, Call::RunTransition).len(), 1);
}

#[test]
fn a_read_with_no_answer_fails_with_jira_could_not_be_reached_and_retry_loads_it() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::ReadIssue, "CASE-3");
    select(&harness, "CASE-3");
    harness.advance(copy::NO_ANSWER_TIME);
    let PaneBody::Failed(error) = pane_view(&harness).body else {
        panic!("expected a failed pane");
    };
    assert_eq!(error, copy::ISSUES_NOT_REACHED);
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
    pick_status(&harness, "CASE-3", IN_PROGRESS);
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
