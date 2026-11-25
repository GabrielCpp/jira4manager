#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use adf::from_markdown;
use j4m_core::Intent;
use j4m_core::copy;
use j4m_core::snapshot::{
    ListView, PaneBody, PickerView, PropertiesView, PropertyControl, PropertyRow, Reading, Screen,
};
use j4m_core::test_support::{CoreHarness, TEST_TOKEN, labelled_world};
use jira_api::JiraError;
use jira_api::fake::{Call, FakeJira, descriptions, scenarios, status_400};
use serde_json::{Value, json};
use support::{
    MILLI, assert_toast_clears_at_four_seconds, assert_waits, count, just_under, message_text,
    pane_view, pick_status, picker, rate_limited, ready_with, requests_of, row_view, select,
    select_project,
};

const KEY: &str = "CASE-2";
const OTHER: &str = "CASE-4";

fn world() -> FakeJira {
    let jira = labelled_world((KEY, "triaged"), (OTHER, "bug"));
    scenarios::with_rich_description(&jira, KEY, from_markdown("Untouched words").unwrap());
    jira
}

fn open(jira: FakeJira, key: &str) -> CoreHarness {
    let harness = ready_with(jira);
    harness.advance(Duration::from_secs(3));
    select(&harness, key);
    harness.send(Intent::ToggleEmptyFields);
    harness.jira.clear_requests();
    harness
}

fn ready() -> CoreHarness {
    open(world(), KEY)
}

fn reopen(harness: &CoreHarness, key: &str) {
    harness.send(Intent::ClosePane);
    select(harness, key);
    harness.send(Intent::ToggleEmptyFields);
}

fn properties(harness: &CoreHarness) -> PropertiesView {
    match pane_view(harness).body {
        PaneBody::Shown { properties, .. } => properties,
        other => panic!("expected the loaded pane, got {other:?}"),
    }
}

fn named(harness: &CoreHarness, name: &str) -> PropertyRow {
    properties(harness)
        .rows
        .into_iter()
        .find(|row| row.name == name)
        .unwrap_or_else(|| panic!("{name} is not in sight"))
}

fn id_of(harness: &CoreHarness, name: &str) -> String {
    named(harness, name).id
}

fn value(harness: &CoreHarness, name: &str) -> Reading {
    named(harness, name).value
}

fn text(value: &str) -> Reading {
    Reading::Text(value.to_owned())
}

fn chips(values: &[&str]) -> Reading {
    Reading::Chips(values.iter().map(|value| (*value).to_owned()).collect())
}

fn saving(harness: &CoreHarness, name: &str) -> bool {
    named(harness, name).control == PropertyControl::Saving
}

fn open_field(harness: &CoreHarness, name: &str) {
    let key = pane_view(harness).key;
    harness.send(Intent::OpenProperty {
        key,
        field: id_of(harness, name),
    });
}

fn list(harness: &CoreHarness) -> ListView {
    *properties(harness)
        .list
        .unwrap_or_else(|| panic!("no list is open"))
}

fn list_labels(harness: &CoreHarness) -> Vec<String> {
    list(harness)
        .rows
        .into_iter()
        .map(|row| row.label)
        .collect()
}

fn token_of(harness: &CoreHarness, label: &str) -> String {
    list(harness)
        .rows
        .into_iter()
        .find(|row| row.label == label)
        .unwrap_or_else(|| panic!("no row {label}"))
        .token
}

fn choose(harness: &CoreHarness, label: &str) {
    harness.send(Intent::ChoosePropertyRow {
        token: token_of(harness, label),
    });
}

fn search(harness: &CoreHarness, text: &str) {
    harness.send(Intent::SetPropertySearch {
        text: text.to_owned(),
    });
}

fn pick(harness: &CoreHarness, name: &str, label: &str) {
    open_field(harness, name);
    choose(harness, label);
}

fn enter(harness: &CoreHarness, name: &str, text: &str) {
    open_field(harness, name);
    let key = pane_view(harness).key;
    harness.send(Intent::SubmitProperty {
        key,
        field: id_of(harness, name),
        text: text.to_owned(),
    });
}

fn done(harness: &CoreHarness, name: &str) {
    harness.settle_until(|_| !saving(harness, name));
    assert!(!saving(harness, name), "the save of {name} did not end");
}

fn edits(harness: &CoreHarness) -> Vec<(String, Value)> {
    requests_of(harness, Call::EditIssue)
        .into_iter()
        .map(|request| {
            (
                request.target,
                serde_json::from_str(&request.detail).unwrap(),
            )
        })
        .collect()
}

fn bodies(harness: &CoreHarness) -> Vec<Value> {
    edits(harness).into_iter().map(|(_, body)| body).collect()
}

fn details(harness: &CoreHarness, call: Call) -> Vec<(String, String)> {
    requests_of(harness, call)
        .into_iter()
        .map(|request| (request.target, request.detail))
        .collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(target, detail)| ((*target).to_owned(), (*detail).to_owned()))
        .collect()
}

fn assert_one_property_each(harness: &CoreHarness) {
    for body in bodies(harness) {
        let parts = body.as_object().unwrap();
        assert_eq!(parts.len(), 1, "{body}");
        let (part, members) = parts.iter().next().unwrap();
        assert!(part == "fields" || part == "update", "{body}");
        let members = members.as_object().unwrap();
        assert_eq!(members.len(), 1, "{body}");
        let (field, sent) = members.iter().next().unwrap();
        assert!(field != "description" && field != "status", "{body}");
        if part == "update" {
            assert_eq!(sent.as_array().unwrap().len(), 1, "{body}");
        }
    }
}

fn stored(harness: &CoreHarness, key: &str, field: &str) -> Value {
    let answer = harness
        .jira
        .with_world(|world| world.read_issue(key, Some(field), None))
        .unwrap();
    answer.body["fields"][field].clone()
}

fn assert_no_token(harness: &CoreHarness) {
    let published = harness.published();
    assert_ne!(published.len(), 0);
    for snapshot in published.into_iter().chain([harness.snapshot()]) {
        assert!(!format!("{snapshot:?}").contains(TEST_TOKEN));
    }
}

#[test]
fn five_properties_of_a_story_change_one_at_a_time_and_read_back() {
    let harness = ready();
    let description = stored(&harness, KEY, "description");
    let reviewer = id_of(&harness, "Reviewer");
    let points = id_of(&harness, "Story Points");

    pick(&harness, "Priority", "Low");
    done(&harness, "Priority");
    open_field(&harness, "Assignee");
    search(&harness, "omar");
    choose(&harness, "Omar Haddad");
    done(&harness, "Assignee");
    open_field(&harness, "Labels");
    choose(&harness, "bug");
    done(&harness, "Labels");
    harness.send(Intent::ClosePropertyControl);
    open_field(&harness, "Reviewer");
    search(&harness, "dana.lee");
    choose(&harness, "Dana Lee");
    done(&harness, "Reviewer");
    enter(&harness, "Story Points", "8");
    done(&harness, "Story Points");

    assert_eq!(
        bodies(&harness),
        [
            json!({"fields": {"priority": {"id": "4"}}}),
            json!({"fields": {"assignee": {"accountId": "acc-omar"}}}),
            json!({"update": {"labels": [{"add": "bug"}]}}),
            json!({"fields": {reviewer.as_str(): {"accountId": "acc-dana-1"}}}),
            json!({"fields": {points.as_str(): 8}}),
        ]
    );
    assert_one_property_each(&harness);
    assert_eq!(
        details(&harness, Call::ReadContent),
        pairs(&[
            (KEY, "priority"),
            (KEY, "assignee"),
            (KEY, "labels"),
            (KEY, &reviewer),
            (KEY, &points),
        ])
    );
    assert_eq!(count(&harness, Call::Search), 0);
    assert_eq!(count(&harness, Call::RunTransition), 0);
    assert_eq!(stored(&harness, KEY, "description"), description);
    assert_eq!(message_text(&harness), None);
    reopen(&harness, KEY);
    assert_eq!(value(&harness, "Priority"), text("Low"));
    assert_eq!(value(&harness, "Assignee"), text("Omar Haddad"));
    assert_eq!(value(&harness, "Labels"), chips(&["triaged", "bug"]));
    assert_eq!(value(&harness, "Reviewer"), text("Dana Lee"));
    assert_eq!(value(&harness, "Story Points"), text("8"));
    let row = row_view(&harness, KEY);
    assert_eq!(row.priority.as_deref(), Some("Low"));
    assert_eq!(row.assignee.as_deref(), Some("Omar Haddad"));
    assert_eq!(row.labels, ["triaged", "bug"]);
    assert_eq!(row.age, "now");
    assert!(!row.saving);
    assert_no_token(&harness);
}

#[test]
fn confirmed_values_read_the_same_after_a_relaunch() {
    let harness = ready();
    pick(&harness, "Priority", "Low");
    done(&harness, "Priority");
    enter(&harness, "Due date", "2026-12-15");
    done(&harness, "Due date");

    let harness = harness.relaunch();
    harness.settle();
    select(&harness, KEY);

    assert_eq!(value(&harness, "Priority"), text("Low"));
    assert_eq!(
        stored(&harness, KEY, "duedate"),
        Value::String("2026-12-15".to_owned())
    );
    assert!(!row_view(&harness, KEY).saving);
    assert_eq!(count(&harness, Call::EditIssue), 2);
}

#[test]
fn each_component_tick_sends_the_new_set_and_a_tick_during_the_save_is_ignored() {
    let harness = ready();
    harness.jira.with_world(|world| {
        world
            .edit_issue(
                KEY,
                &json!({"fields": {"components": [{"name": "Intake"}]}}),
            )
            .unwrap();
    });
    reopen(&harness, KEY);
    let held = harness.jira.hold_on(Call::EditIssue, KEY);
    open_field(&harness, "Components");

    choose(&harness, "Audit");
    choose(&harness, "Intake");
    held.release();
    done(&harness, "Components");
    choose(&harness, "Intake");
    done(&harness, "Components");

    assert_eq!(
        bodies(&harness),
        [
            json!({"fields": {"components": [{"id": "10300"}, {"id": "10302"}]}}),
            json!({"fields": {"components": [{"id": "10302"}]}}),
        ]
    );
    assert_eq!(value(&harness, "Components"), chips(&["Audit"]));
    assert!(properties(&harness).list.is_some());
}

#[test]
fn a_label_add_and_remove_keep_another_persons_label() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::ReadContent, KEY);
    open_field(&harness, "Labels");

    choose(&harness, "bug");
    harness.jira.with_world(|world| {
        world
            .edit_issue(KEY, &json!({"update": {"labels": [{"add": "theirs"}]}}))
            .unwrap();
    });
    held.release();
    done(&harness, "Labels");

    assert_eq!(
        value(&harness, "Labels"),
        chips(&["triaged", "bug", "theirs"])
    );
    assert_eq!(row_view(&harness, KEY).labels, ["triaged", "bug"]);
    assert_eq!(message_text(&harness), None);
    choose(&harness, "triaged");
    done(&harness, "Labels");
    assert_eq!(
        bodies(&harness),
        [
            json!({"update": {"labels": [{"add": "bug"}]}}),
            json!({"update": {"labels": [{"remove": "triaged"}]}}),
        ]
    );
    assert_eq!(stored(&harness, KEY, "labels"), json!(["bug", "theirs"]));
    assert_eq!(
        details(&harness, Call::ReadContent),
        pairs(&[(KEY, "labels"), (KEY, "labels")])
    );
}

#[test]
fn a_new_label_is_created_by_one_add() {
    let harness = ready();
    open_field(&harness, "Labels");
    search(&harness, "zzz");

    choose(&harness, "Create zzz");
    done(&harness, "Labels");

    assert_eq!(
        bodies(&harness),
        [json!({"update": {"labels": [{"add": "zzz"}]}})]
    );
    assert_eq!(value(&harness, "Labels"), chips(&["triaged", "zzz"]));
}

fn held_by_everyone() -> (CoreHarness, String) {
    let harness = ready();
    let reviewer = id_of(&harness, "Reviewer");
    let points = id_of(&harness, "Story Points");
    harness.jira.with_world(|world| {
        let epic = world.add_issue("CASE", "Epic", "Audit", "To Do", "Medium");
        world
            .edit_issue(
                KEY,
                &json!({"fields": {
                    "assignee": {"accountId": "acc-omar"},
                    "parent": {"key": epic},
                    "duedate": "2026-11-25",
                    reviewer.as_str(): {"accountId": "acc-dana-1"},
                    points.as_str(): 5,
                }}),
            )
            .unwrap();
    });
    reopen(&harness, KEY);
    harness.jira.clear_requests();
    (harness, reviewer)
}

#[test]
fn each_cleared_value_is_sent_empty_and_reads_back_empty() {
    let (harness, reviewer) = held_by_everyone();
    let points = id_of(&harness, "Story Points");

    pick(&harness, "Assignee", "Unassigned");
    done(&harness, "Assignee");
    pick(&harness, "Reviewer", "None");
    done(&harness, "Reviewer");
    enter(&harness, "Story Points", "");
    done(&harness, "Story Points");
    enter(&harness, "Due date", "  ");
    done(&harness, "Due date");
    pick(&harness, "Epic", "No epic");
    done(&harness, "Epic");

    assert_eq!(
        bodies(&harness),
        [
            json!({"fields": {"assignee": null}}),
            json!({"fields": {reviewer.as_str(): null}}),
            json!({"fields": {points.as_str(): null}}),
            json!({"fields": {"duedate": null}}),
            json!({"fields": {"parent": null}}),
        ]
    );
    assert_one_property_each(&harness);
    assert_eq!(value(&harness, "Assignee"), text("Unassigned"));
    assert_eq!(value(&harness, "Reviewer"), text("None"));
    assert_eq!(value(&harness, "Story Points"), text("None"));
    assert_eq!(value(&harness, "Due date"), text("None"));
    assert_eq!(value(&harness, "Epic"), text("None"));
    let row = row_view(&harness, KEY);
    assert_eq!((row.assignee, row.epic), (None, None));
    assert_eq!(message_text(&harness), None);
    assert_eq!(named(&harness, "Epic").note, None);
}

#[test]
fn a_refused_no_epic_brings_the_chip_back_and_names_the_epic() {
    let (harness, _) = held_by_everyone();
    let before = (named(&harness, "Epic"), row_view(&harness, KEY));
    harness.jira.fail_next(
        Call::EditIssue,
        status_400(&[], &[("parent", "The parent cannot be removed.")]),
    );

    pick(&harness, "Epic", "No epic");
    done(&harness, "Epic");

    assert_eq!(named(&harness, "Epic"), before.0);
    assert_eq!(row_view(&harness, KEY), before.1);
    assert_eq!(
        message_text(&harness).as_deref(),
        Some("CASE-2 Epic not saved: The parent cannot be removed. (HTTP 400)")
    );
}

#[test]
fn the_other_kinds_are_sent_in_their_own_shapes_and_read_back() {
    let jira = world();
    jira.with_world(|world| {
        world.add_issue("OPS", "Story", "Rotate the keys", "To Do", "Low");
    });
    let harness = open(jira, "CASE-1");
    let regions = id_of(&harness, "Regions");
    let go_live = id_of(&harness, "Go-live");
    let ticket = id_of(&harness, "Ticket ref");
    let runbook = id_of(&harness, "Runbook");

    open_field(&harness, "Regions");
    let region = list_labels(&harness)[0].clone();
    choose(&harness, &region);
    done(&harness, "Regions");
    choose(&harness, &region);
    done(&harness, "Regions");
    harness.send(Intent::ClosePropertyControl);
    enter(&harness, "Go-live", "2024-02-29");
    done(&harness, "Go-live");
    enter(&harness, "Ticket ref", " OPS-9 ");
    done(&harness, "Ticket ref");
    enter(&harness, "Runbook", " https://a.test/run ");
    done(&harness, "Runbook");
    select_project(&harness, "OPS");
    harness.settle();
    select(&harness, "OPS-2");
    harness.send(Intent::ToggleEmptyFields);
    let escalation = id_of(&harness, "Escalation");
    open_field(&harness, "Escalation");
    assert!(list(&harness).radio);
    let level = list_labels(&harness)[1].clone();
    choose(&harness, &level);
    done(&harness, "Escalation");

    assert_eq!(
        bodies(&harness),
        [
            json!({"fields": {regions.as_str(): [{"value": region}]}}),
            json!({"fields": {regions.as_str(): []}}),
            json!({"fields": {go_live.as_str(): "2024-02-29"}}),
            json!({"fields": {ticket.as_str(): " OPS-9 "}}),
            json!({"fields": {runbook.as_str(): "https://a.test/run"}}),
            json!({"fields": {escalation.as_str(): {"value": level}}}),
        ]
    );
    assert_one_property_each(&harness);
    assert_eq!(value(&harness, "Escalation"), text(&level));
    assert_eq!(named(&harness, "Escalation").note, None);
    assert_eq!(
        stored(&harness, "CASE-1", &ticket),
        Value::String(" OPS-9 ".to_owned())
    );
    assert_eq!(message_text(&harness), None);
}

#[test]
fn a_checkbox_tick_sends_the_values_of_the_new_set() {
    let jira = world();
    let bug = jira
        .with_world(|world| world.add_issue("CASE1", "Bug", "The portal fails", "Backlog", "Low"));
    let harness = ready_with(jira);
    select_project(&harness, "CASE1");
    harness.settle();
    select(&harness, &bug);
    harness.send(Intent::ToggleEmptyFields);
    harness.jira.clear_requests();
    let browsers = id_of(&harness, "Browsers");

    open_field(&harness, "Browsers");
    let browser = list_labels(&harness)[0].clone();
    choose(&harness, &browser);
    done(&harness, "Browsers");

    assert_eq!(
        bodies(&harness),
        [json!({"fields": {browsers.as_str(): [{"value": browser}]}})]
    );
    assert_eq!(value(&harness, "Browsers"), chips(&[&browser]));
    assert_eq!(named(&harness, "Browsers").note, None);
}

#[test]
fn each_failed_edit_restores_the_pane_and_the_row_and_says_what_jira_answered() {
    let refused = |code: u16| format!("The fake refused this call with {code}. (HTTP {code})");
    for (error, reason) in [
        (None, refused(400)),
        (
            Some(JiraError::status(403, vec!["You may not edit.".to_owned()])),
            "You may not edit. (HTTP 403)".to_owned(),
        ),
        (
            Some(JiraError::status(500, Vec::new())),
            "Jira answered 500.".to_owned(),
        ),
        (
            Some(JiraError::Plain {
                code: 503,
                line: "<html>".to_owned(),
            }),
            "Jira answered 503.".to_owned(),
        ),
        (
            Some(JiraError::Unreachable),
            "no response from Jira.".to_owned(),
        ),
    ] {
        let harness = ready();
        let before = (named(&harness, "Priority"), row_view(&harness, KEY));
        match error {
            Some(error) => harness.jira.fail_next(Call::EditIssue, error),
            None => harness.jira.refuse_next_on(Call::EditIssue, KEY, 400),
        }

        pick(&harness, "Priority", "Low");
        done(&harness, "Priority");

        assert_eq!(named(&harness, "Priority"), before.0);
        assert_eq!(row_view(&harness, KEY), before.1);
        assert_eq!(
            message_text(&harness),
            Some(format!("CASE-2 Priority not saved: {reason}"))
        );
        assert_eq!(count(&harness, Call::EditIssue), 1);
        assert_eq!(count(&harness, Call::ReadContent), 0);
        assert!(!pane_view(&harness).saving);
        assert_no_token(&harness);
        assert_toast_clears_at_four_seconds(&harness);
    }
}

#[test]
fn a_gone_issue_refuses_the_edit_with_404() {
    let harness = ready();
    harness.jira.refuse_next_on(Call::EditIssue, KEY, 404);

    pick(&harness, "Priority", "Low");
    done(&harness, "Priority");

    assert_eq!(
        message_text(&harness).as_deref(),
        Some("CASE-2 Priority not saved: The fake refused this call with 404. (HTTP 404)")
    );
    assert_eq!(value(&harness, "Priority"), text("Highest"));
}

#[test]
fn an_edit_with_no_answer_is_restored_after_30_seconds_and_not_sent_again() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::EditIssue, KEY);
    pick(&harness, "Priority", "Low");

    harness.advance(just_under(copy::NO_ANSWER_TIME));
    assert!(saving(&harness, "Priority"));
    assert_eq!(row_view(&harness, KEY).priority.as_deref(), Some("Low"));
    harness.advance(MILLI);
    done(&harness, "Priority");

    assert_eq!(
        message_text(&harness).as_deref(),
        Some("CASE-2 Priority not saved: no response from Jira.")
    );
    assert_eq!(value(&harness, "Priority"), text("Highest"));
    assert_eq!(row_view(&harness, KEY).priority.as_deref(), Some("Highest"));
    harness.advance(Duration::from_secs(60));
    assert_eq!(count(&harness, Call::EditIssue), 1);
    drop(held);
}

fn rate_limit(harness: &CoreHarness, call: Call, times: usize) {
    for _ in 0..times {
        harness.jira.fail_next(call, rate_limited(Some(1)));
    }
}

fn assert_priority_saving(harness: &CoreHarness) {
    assert!(saving(harness, "Priority"));
    assert!(row_view(harness, KEY).saving);
}

#[test]
fn three_429s_on_the_edit_send_the_same_body_and_the_fourth_attempt_confirms() {
    let harness = ready();
    rate_limit(&harness, Call::EditIssue, 3);

    pick(&harness, "Priority", "Low");

    assert_waits(&harness, Call::EditIssue, 1, 1, assert_priority_saving);
    assert_waits(&harness, Call::EditIssue, 2, 2, assert_priority_saving);
    harness.advance(Duration::from_secs(5));
    done(&harness, "Priority");
    assert_eq!(
        bodies(&harness),
        vec![json!({"fields": {"priority": {"id": "4"}}}); 4]
    );
    assert_eq!(value(&harness, "Priority"), text("Low"));
    assert_eq!(message_text(&harness), None);
    assert_no_token(&harness);
}

#[test]
fn a_fourth_429_on_the_edit_refuses_it_and_sends_no_fifth() {
    let harness = ready();
    rate_limit(&harness, Call::EditIssue, 5);

    pick(&harness, "Priority", "Low");
    assert_waits(&harness, Call::EditIssue, 1, 1, assert_priority_saving);
    assert_waits(&harness, Call::EditIssue, 2, 2, assert_priority_saving);
    harness.advance(Duration::from_secs(5));
    done(&harness, "Priority");

    assert_eq!(
        message_text(&harness).as_deref(),
        Some("CASE-2 Priority not saved: Jira answered 429.")
    );
    assert_eq!(value(&harness, "Priority"), text("Highest"));
    harness.advance(Duration::from_secs(60));
    assert_eq!(count(&harness, Call::EditIssue), 4);
    assert_eq!(count(&harness, Call::ReadContent), 0);
}

#[test]
fn a_429_with_no_wait_refuses_the_edit_at_once() {
    let harness = ready();
    harness.jira.fail_next(Call::EditIssue, rate_limited(None));

    pick(&harness, "Priority", "Low");
    done(&harness, "Priority");

    assert_eq!(
        message_text(&harness).as_deref(),
        Some("CASE-2 Priority not saved: Jira answered 429.")
    );
    assert_eq!(count(&harness, Call::EditIssue), 1);
}

#[test]
fn a_429_on_the_read_back_is_retried_and_confirms() {
    let harness = ready();
    rate_limit(&harness, Call::ReadContent, 1);

    pick(&harness, "Priority", "Low");
    assert_waits(&harness, Call::ReadContent, 1, 1, assert_priority_saving);
    done(&harness, "Priority");

    assert_eq!(count(&harness, Call::ReadContent), 2);
    assert_eq!(count(&harness, Call::EditIssue), 1);
    assert_eq!(named(&harness, "Priority").note, None);
}

#[test]
fn a_fourth_429_on_the_read_back_keeps_the_sent_value_with_the_note() {
    let harness = ready();
    rate_limit(&harness, Call::ReadContent, 5);

    pick(&harness, "Priority", "Low");
    assert_waits(&harness, Call::ReadContent, 1, 1, assert_priority_saving);
    assert_waits(&harness, Call::ReadContent, 2, 2, assert_priority_saving);
    harness.advance(Duration::from_secs(5));
    done(&harness, "Priority");

    assert_eq!(count(&harness, Call::ReadContent), 4);
    assert_eq!(value(&harness, "Priority"), text("Low"));
    assert_eq!(
        named(&harness, "Priority").note.as_deref(),
        Some(copy::REREAD)
    );
    assert_eq!(message_text(&harness), None);
}

#[test]
fn a_read_back_that_fails_or_never_answers_keeps_the_sent_value_with_the_note() {
    for failure in [
        Some(JiraError::status(503, Vec::new())),
        Some(JiraError::Unreachable),
        None,
    ] {
        let harness = ready();
        let held = failure
            .is_none()
            .then(|| harness.jira.hold_on(Call::ReadContent, KEY));
        if let Some(error) = failure {
            harness.jira.fail_next(Call::ReadContent, error);
        }

        pick(&harness, "Priority", "Low");
        if held.is_some() {
            assert_priority_saving(&harness);
            harness.advance(copy::NO_ANSWER_TIME);
        }
        done(&harness, "Priority");

        assert_eq!(value(&harness, "Priority"), text("Low"));
        assert_eq!(
            named(&harness, "Priority").note.as_deref(),
            Some(copy::REREAD)
        );
        let row = row_view(&harness, KEY);
        assert_eq!(row.priority.as_deref(), Some("Low"));
        assert_eq!((row.age.as_str(), row.saving), ("now", false));
        assert_eq!(message_text(&harness), None);
        open_field(&harness, "Priority");
        assert_eq!(named(&harness, "Priority").note, None);
    }
}

#[test]
fn a_401_on_the_edit_or_the_read_back_ends_the_session_without_a_toast() {
    for revoked_on in [Call::EditIssue, Call::ReadContent] {
        let harness = ready();
        harness
            .jira
            .fail_next(revoked_on, JiraError::status(401, Vec::new()));

        pick(&harness, "Priority", "Low");
        harness.settle();

        let accepted = revoked_on == Call::ReadContent;
        assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
        assert_eq!(message_text(&harness), None);
        assert_eq!(count(&harness, Call::ReadContent), usize::from(accepted));
        harness.sign_in();
        harness.advance(Duration::from_secs(3));
        select(&harness, KEY);
        let held = if accepted { "Low" } else { "Highest" };
        assert_eq!(value(&harness, "Priority"), text(held));
        assert_eq!(named(&harness, "Priority").control, PropertyControl::Pick);
        assert!(!row_view(&harness, KEY).saving);
        assert_eq!(count(&harness, Call::EditIssue), 1);
        assert_no_token(&harness);
    }
}

#[test]
fn a_failed_edit_is_never_sent_again() {
    let harness = ready();
    harness.jira.refuse_next_on(Call::EditIssue, KEY, 400);
    pick(&harness, "Priority", "Low");
    done(&harness, "Priority");

    reopen(&harness, KEY);
    select_project(&harness, "OPS");
    select_project(&harness, "CASE");
    harness.settle();
    harness.jira.revoke();
    select(&harness, KEY);
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    harness.jira.restore();
    harness.sign_in();
    harness.advance(Duration::from_secs(60));

    assert_eq!(count(&harness, Call::EditIssue), 1);
}

#[test]
fn a_revoked_token_ends_the_session_on_the_edit_and_jira_holds_the_prior_value() {
    let harness = ready();
    open_field(&harness, "Priority");
    harness.jira.revoke();

    choose(&harness, "Low");
    harness.settle();

    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    assert_eq!(message_text(&harness), None);
    assert_eq!(stored(&harness, KEY, "priority")["name"], "Highest");
}

#[test]
fn the_mark_and_the_lock_belong_to_the_issue_and_other_properties_stay_free() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::EditIssue, KEY);
    pick(&harness, "Priority", "Low");
    open_field(&harness, "Priority");
    assert_eq!(properties(&harness).list, None);
    pick(&harness, "Assignee", "Omar Haddad");
    select(&harness, OTHER);
    assert!(!pane_view(&harness).saving);
    assert!(!row_view(&harness, OTHER).saving);
    assert!(row_view(&harness, KEY).saving);
    pick(&harness, "Priority", "Medium");
    done(&harness, "Priority");
    select(&harness, KEY);

    assert!(pane_view(&harness).saving);
    assert_eq!(value(&harness, "Priority"), text("Low"));
    assert!(saving(&harness, "Priority"));
    assert_eq!(
        edits(&harness),
        [
            (KEY.to_owned(), json!({"fields": {"priority": {"id": "4"}}})),
            (
                KEY.to_owned(),
                json!({"fields": {"assignee": {"accountId": "acc-omar"}}})
            ),
            (
                OTHER.to_owned(),
                json!({"fields": {"priority": {"id": "3"}}})
            ),
        ]
    );
    held.release();
    harness.settle_until(|_| !row_view(&harness, KEY).saving);
    assert!(!pane_view(&harness).saving);
}

#[test]
fn a_refusal_that_arrives_over_another_issue_toasts_the_edited_key() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::EditIssue, KEY);
    harness.jira.refuse_next_on(Call::EditIssue, KEY, 400);
    pick(&harness, "Assignee", "Omar Haddad");
    select(&harness, OTHER);
    let other = properties(&harness);

    held.release();
    harness.settle_until(|snapshot| snapshot.message.is_some());

    assert!(
        message_text(&harness)
            .unwrap()
            .starts_with("CASE-2 Assignee not saved: ")
    );
    assert_eq!(properties(&harness), other);
    assert_eq!(row_view(&harness, KEY).assignee, None);
    assert!(!row_view(&harness, KEY).saving);
}

#[test]
fn a_status_change_beside_a_property_save_goes_by_its_transition() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::EditIssue, KEY);
    pick(&harness, "Priority", "Low");

    let offered = match picker(&harness) {
        PickerView::Ready { options, disabled } => {
            assert!(!disabled);
            options[0].status_id.clone()
        }
        other => panic!("expected a ready picker, got {other:?}"),
    };

    pick_status(&harness, KEY, &offered);
    held.release();
    done(&harness, "Priority");

    assert_eq!(count(&harness, Call::EditIssue), 1);
    assert_eq!(count(&harness, Call::RunTransition), 1);
    assert_one_property_each(&harness);
}

#[test]
fn the_assignee_list_reads_by_issue_key_and_tells_two_equal_names_apart() {
    let harness = ready();

    open_field(&harness, "Assignee");
    search(&harness, "dana");

    assert_eq!(
        details(&harness, Call::AssignablePeople),
        pairs(&[(KEY, ""), (KEY, "dana")])
    );
    assert_eq!(list_labels(&harness), ["Dana Lee", "Dana Lee"]);
    let rows = list(&harness).rows;
    assert_ne!(rows[0].token, rows[1].token);
    assert_ne!(rows[0].detail, rows[1].detail);
    let second = rows[1].clone();
    harness.send(Intent::ChoosePropertyRow {
        token: second.token.clone(),
    });
    done(&harness, "Assignee");
    assert_eq!(
        bodies(&harness),
        [json!({"fields": {"assignee": {"accountId": second.token}}})]
    );
}

#[test]
fn another_user_field_reads_the_site_only_once_text_is_typed() {
    let harness = ready();

    open_field(&harness, "Reviewer");
    assert_eq!(count(&harness, Call::People), 0);
    assert_eq!(
        list(&harness).nothing.as_deref(),
        Some("Type a name to search people")
    );
    search(&harness, "omar");

    assert_eq!(details(&harness, Call::People), pairs(&[("", "omar")]));
    assert_eq!(list_labels(&harness), ["Omar Haddad"]);
}

#[test]
fn the_labels_list_reads_on_open_and_per_text_and_no_read_for_a_space() {
    let harness = ready();

    open_field(&harness, "Labels");
    assert_eq!(list_labels(&harness), ["bug", "triaged"]);
    search(&harness, "bu");
    assert_eq!(list_labels(&harness), ["bug", "Create bu"]);
    search(&harness, "bu ");

    assert_eq!(
        details(&harness, Call::Labels),
        pairs(&[("", ""), ("", "bu")])
    );
    assert_eq!(
        list(&harness).spaces.as_deref(),
        Some("A label can't contain spaces")
    );
}

#[test]
fn the_epic_list_reads_the_projects_open_epics_once_and_narrows_locally() {
    let jira = world();
    let (audit, intake, done_epic, elsewhere) = jira.with_world(|world| {
        let audit = world.add_issue("CASE", "Epic", "Audit trail", "To Do", "Medium");
        let intake = world.add_issue("CASE", "Epic", "Intake", "To Do", "Medium");
        let done_epic = world.add_issue("CASE", "Epic", "Retired", "Done", "Low");
        let elsewhere = world.add_issue("OPS", "Epic", "Audit of backups", "To Do", "Low");
        world.issue_mut(KEY).unwrap().parent = Some(done_epic.clone());
        (audit, intake, done_epic, elsewhere)
    });
    let harness = open(jira, KEY);

    open_field(&harness, "Epic");
    let all = list_labels(&harness);
    search(&harness, "aud");

    assert_eq!(
        all,
        [
            "No epic".to_owned(),
            format!("{audit} Audit trail"),
            format!("{intake} Intake"),
        ]
    );
    assert_eq!(list_labels(&harness), [format!("{audit} Audit trail")]);
    let reads = requests_of(&harness, Call::SearchOpenEpics);
    assert_eq!(reads.len(), 1);
    assert_eq!(reads[0].target, "CASE");
    assert!(reads[0].detail.ends_with("ORDER BY key ASC"));
    assert!(!all.iter().any(|row| row.starts_with(&done_epic)));
    assert!(!all.iter().any(|row| row.starts_with(&elsewhere)));
    assert_eq!(
        value(&harness, "Epic"),
        text(&format!("{done_epic} Retired"))
    );
    choose(&harness, &format!("{audit} Audit trail"));
    done(&harness, "Epic");
    assert_eq!(
        bodies(&harness),
        [json!({"fields": {"parent": {"key": audit}}})]
    );
    assert_eq!(row_view(&harness, KEY).epic.unwrap().key, audit);
}

fn picker_cases() -> [(&'static str, &'static str, Call); 4] {
    [
        ("Assignee", "", Call::AssignablePeople),
        ("Reviewer", "omar", Call::People),
        ("Labels", "", Call::Labels),
        ("Epic", "", Call::SearchOpenEpics),
    ]
}

fn start_read(harness: &CoreHarness, name: &str, typed: &str) {
    open_field(harness, name);
    if !typed.is_empty() {
        search(harness, typed);
    }
}

#[test]
fn a_picker_read_that_fails_offers_to_try_again_with_the_value_kept() {
    for (name, typed, call) in picker_cases() {
        for error in [JiraError::Unreachable, JiraError::status(500, Vec::new())] {
            let harness = ready();
            let before = value(&harness, name);
            harness.jira.fail_next(call, error);

            start_read(&harness, name, typed);

            let failed = list(&harness);
            assert!(failed.error.is_some(), "{name}");
            assert!(!failed.loading, "{name}");
            assert_eq!(value(&harness, name), before);
            assert_eq!(message_text(&harness), None);
            harness.send(Intent::RetryPropertyList);
            assert_eq!(list(&harness).error, None, "{name}");
            assert_eq!(count(&harness, call), 2, "{name}");
        }
    }
}

#[test]
fn a_picker_read_with_no_answer_fails_after_30_seconds() {
    let harness = ready();
    let held = harness.jira.hold(Call::AssignablePeople);
    open_field(&harness, "Assignee");
    assert!(list(&harness).loading);

    harness.advance(copy::NO_ANSWER_TIME);
    harness.settle_until(|_| !list(&harness).loading);

    assert!(list(&harness).error.is_some());
    drop(held);
}

#[test]
fn a_rate_limited_picker_read_makes_four_requests_at_most() {
    for (name, typed, call) in picker_cases() {
        let harness = ready();
        rate_limit(&harness, call, 5);

        start_read(&harness, name, typed);
        for _ in 0..3 {
            harness.advance(Duration::from_secs(6));
        }
        harness.settle_until(|_| !list(&harness).loading);
        harness.advance(Duration::from_secs(60));

        assert!(list(&harness).error.is_some(), "{name}");
        assert_eq!(count(&harness, call), 4, "{name}");
    }
}

#[test]
fn a_401_on_a_picker_read_ends_the_session() {
    for (name, typed, call) in picker_cases() {
        let harness = ready();
        harness
            .jira
            .fail_next(call, JiraError::status(401, Vec::new()));

        start_read(&harness, name, typed);

        assert!(
            matches!(harness.snapshot().screen, Screen::SignIn(_)),
            "{name}"
        );
        assert_eq!(message_text(&harness), None);
        assert_no_token(&harness);
    }
}

#[test]
fn the_window_answers_during_a_held_search_and_the_older_answer_is_dropped() {
    let harness = ready();
    let saved = harness.jira.hold_on(Call::EditIssue, KEY);
    pick(&harness, "Priority", "Low");
    let older = harness.jira.hold_where(Call::People, "o");
    open_field(&harness, "Reviewer");
    search(&harness, "o");
    assert!(list(&harness).loading);

    search(&harness, "dana");
    older.release();
    harness.settle();

    assert_eq!(list_labels(&harness), ["Dana Lee", "Dana Lee"]);
    harness.send(Intent::MovePropertyHighlight { down: true });
    assert!(list(&harness).rows[1].highlighted);
    assert!(saving(&harness, "Priority"));
    saved.release();
    done(&harness, "Priority");
}

fn epic_world() -> FakeJira {
    let jira = world();
    jira.with_world(|world| world.add_issue("CASE", "Epic", "Audit", "To Do", "Medium"));
    jira
}

fn epic_rows() -> Vec<String> {
    let harness = open(epic_world(), KEY);
    open_field(&harness, "Epic");
    let rows = list_labels(&harness);
    assert!(rows.len() > 1, "{rows:?}");
    rows
}

fn with_a_failed_types_read(failures: usize) -> CoreHarness {
    let jira = epic_world();
    for _ in 0..failures {
        jira.refuse_next(Call::CreatableTypes, 500);
    }
    open(jira, KEY)
}

#[test]
fn the_epic_picker_reads_the_types_the_project_open_could_not() {
    let harness = with_a_failed_types_read(1);

    open_field(&harness, "Epic");

    assert_eq!(list_labels(&harness), epic_rows());
    assert_eq!(count(&harness, Call::CreatableTypes), 1);
}

#[test]
fn a_types_read_that_fails_in_the_epic_picker_offers_try_again() {
    let harness = with_a_failed_types_read(1);
    harness.jira.refuse_next(Call::CreatableTypes, 500);

    open_field(&harness, "Epic");
    let failed = list(&harness);
    harness.send(Intent::RetryPropertyList);

    assert!(failed.error.is_some(), "{failed:?}");
    assert_eq!(failed.nothing, None);
    assert_eq!(list_labels(&harness), epic_rows());
}

#[test]
fn a_refresh_with_a_failed_types_read_keeps_the_known_epic_types() {
    let harness = open(epic_world(), KEY);
    select_project(&harness, "CASE1");
    harness.jira.refuse_next(Call::CreatableTypes, 500);
    select_project(&harness, "CASE");
    harness.advance(Duration::from_secs(3));
    select(&harness, KEY);
    harness.send(Intent::ToggleEmptyFields);
    harness.jira.clear_requests();

    open_field(&harness, "Epic");

    assert_eq!(list_labels(&harness), epic_rows());
    assert_eq!(count(&harness, Call::CreatableTypes), 0);
}

#[test]
fn an_unsupported_description_is_neither_sent_nor_altered_by_a_property_edit() {
    let jira = world();
    scenarios::with_rich_description(
        &jira,
        KEY,
        descriptions::document("panel_table_image").unwrap(),
    );
    let harness = open(jira, KEY);
    let description = stored(&harness, KEY, "description");

    pick(&harness, "Priority", "Low");
    done(&harness, "Priority");
    open_field(&harness, "Labels");
    choose(&harness, "bug");
    done(&harness, "Labels");

    assert_eq!(bodies(&harness).len(), 2);
    assert_one_property_each(&harness);
    assert_eq!(stored(&harness, KEY, "description"), description);
}
