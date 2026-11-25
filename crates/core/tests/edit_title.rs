#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::Intent;
use j4m_core::copy;
use j4m_core::snapshot::{PaneBody, PropertiesView, RowView, Screen, TitleControl};
use j4m_core::test_support::{CoreHarness, TEST_TOKEN};
use jira_api::JiraError;
use jira_api::fake::{Call, FakeJira};
use serde_json::{Map, Value, json};
use support::{
    group_names, pane_view, rate_limited, ready_with, requests_of, row_keys, row_view, select,
    signed_in,
};

const KEY: &str = "CASE-3";
const NEW: &str = "Fix login page";
const MILLI: Duration = Duration::from_millis(1);

fn ready() -> CoreHarness {
    let harness = signed_in();
    harness.advance(Duration::from_secs(3));
    select(&harness, KEY);
    harness
}

fn ready_with_every_property() -> CoreHarness {
    let jira = FakeJira::mockup_world();
    jira.with_world(|world| {
        let epic = world.add_issue("CASE", "Epic", "Intake", "To Do", "Medium");
        world.add_person("ada-1", "Ada Probe");
        let story = world.issue_mut(KEY).unwrap();
        "Story".clone_into(&mut story.issue_type);
        story.assignee = Some("ada-1".to_owned());
        story.parent = Some(epic);
        story.labels = vec!["audit".to_owned(), "intake".to_owned()];
        story.extra.insert(
            "cf[Sprint]".to_owned(),
            json!([{"id": 14, "name": "Sprint 14", "state": "active", "boardId": 1}]),
        );
    });
    let harness = ready_with(jira);
    select(&harness, KEY);
    harness
}

fn properties(harness: &CoreHarness) -> PropertiesView {
    match pane_view(harness).body {
        PaneBody::Shown { properties, .. } => properties,
        other => panic!("expected the loaded pane, got {other:?}"),
    }
}

fn fields_but_title_and_time(harness: &CoreHarness) -> Map<String, Value> {
    let answer = harness
        .jira
        .with_world(|world| world.read_issue(KEY, Some("*all"), None))
        .unwrap();
    let mut fields = answer.body["fields"].as_object().unwrap().clone();
    fields.remove("summary");
    fields.remove("updated");
    fields
}

fn save(harness: &CoreHarness, key: &str, text: &str) {
    harness.send(Intent::StartTitleEdit {
        key: key.to_owned(),
    });
    harness.send(Intent::SubmitTitle {
        key: key.to_owned(),
        text: text.to_owned(),
    });
}

fn just_under(time: Duration) -> Duration {
    time.checked_sub(MILLI).unwrap()
}

fn count(harness: &CoreHarness, call: Call) -> usize {
    requests_of(harness, call).len()
}

fn row(harness: &CoreHarness) -> RowView {
    row_view(harness, KEY)
}

fn toast(harness: &CoreHarness) -> Option<String> {
    harness.snapshot().message.map(|message| message.text)
}

fn assert_saving(harness: &CoreHarness) {
    assert!(row(harness).saving);
    assert_eq!(pane_view(harness).title_control, TitleControl::Saving);
}

fn assert_saved(harness: &CoreHarness, title: &str) {
    assert_eq!(pane_view(harness).title.as_deref(), Some(title));
    assert_eq!(pane_view(harness).title_control, TitleControl::Editable);
    assert_eq!(row(harness).summary, title);
    assert!(!row(harness).saving);
    assert_eq!(toast(harness), None);
}

fn assert_restored(harness: &CoreHarness, before: &RowView, answer: &str) {
    assert_eq!(row(harness), *before);
    assert_eq!(
        pane_view(harness).title.as_deref(),
        Some(before.summary.as_str())
    );
    assert_eq!(pane_view(harness).title_control, TitleControl::Editable);
    let text = toast(harness).unwrap();
    assert_eq!(text, format!("{KEY} Summary not saved: {answer}"));
    assert!(!text.contains(TEST_TOKEN));
    assert_eq!(count(harness, Call::ReadSummary), 0);
}

fn assert_waits(harness: &CoreHarness, call: Call, seconds: u64, sent: usize) {
    harness.advance(just_under(Duration::from_secs(seconds)));
    assert_eq!(count(harness, call), sent);
    assert_saving(harness);
    harness.advance(Duration::from_secs(1) + MILLI);
    harness.settle_until(|_| count(harness, call) > sent);
    harness.settle();
}

fn fail_times(harness: &CoreHarness, call: Call, times: usize, error: &JiraError) {
    for _ in 0..times {
        harness.jira.fail_next(call, error.clone());
    }
}

#[test]
fn a_confirmed_save_changes_the_title_alone_and_reads_no_list() {
    let harness = ready_with_every_property();
    let before = row(&harness);
    let groups = group_names(&harness);
    let keys = row_keys(&harness);
    let shown = properties(&harness);
    let held_in_jira = fields_but_title_and_time(&harness);
    assert!(before.assignee.is_some() && before.epic.is_some());
    assert_eq!(before.labels.len(), 2);
    let searches = count(&harness, Call::Search);

    save(&harness, KEY, &format!("  {NEW}  "));
    harness.settle();

    assert_saved(&harness, NEW);
    assert_eq!(
        row(&harness),
        RowView {
            summary: NEW.to_owned(),
            age: "now".to_owned(),
            ..before
        }
    );
    assert_eq!(group_names(&harness), groups);
    assert_eq!(row_keys(&harness), keys);
    assert_eq!(properties(&harness), shown);
    assert_eq!(fields_but_title_and_time(&harness), held_in_jira);
    let edits = requests_of(&harness, Call::EditIssue);
    assert_eq!(edits.len(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&edits[0].detail).unwrap(),
        json!({"fields": {"summary": NEW}})
    );
    assert_eq!(count(&harness, Call::ReadSummary), 1);
    assert_eq!(count(&harness, Call::Search), searches);
    assert_eq!(count(&harness, Call::RunTransition), 0);
}

#[test]
fn the_title_jira_kept_replaces_the_sent_one_and_the_row_ages_from_the_204() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::ReadSummary, KEY);
    save(&harness, KEY, NEW);
    assert_saving(&harness);
    harness.jira.with_world(|world| {
        world
            .edit_issue(KEY, &json!({"fields": {"summary": "Fix login (kept)"}}))
            .unwrap();
    });

    held.release();
    harness.settle();

    assert_saved(&harness, "Fix login (kept)");
    assert_eq!(pane_view(&harness).note, None);
    assert_eq!(row(&harness).age, "now");
    harness.advance(Duration::from_secs(61));
    select(&harness, "CASE-4");
    assert_eq!(row(&harness).age, "1m");
}

#[test]
fn a_row_confirmed_after_a_minute_of_waits_reads_now() {
    let harness = ready();
    fail_times(&harness, Call::EditIssue, 2, &rate_limited(Some(30)));

    save(&harness, KEY, NEW);

    assert_waits(&harness, Call::EditIssue, 30, 1);
    assert_waits_then_saved(&harness, Call::EditIssue, 30, 2);
    assert_eq!(row(&harness).age, "now");
}

#[test]
fn a_429_on_the_edit_waits_longer_each_time_and_then_confirms() {
    let harness = ready();
    fail_times(&harness, Call::EditIssue, 2, &rate_limited(Some(1)));

    save(&harness, KEY, NEW);

    assert_waits(&harness, Call::EditIssue, 1, 1);
    assert_waits_then_saved(&harness, Call::EditIssue, 2, 2);
    assert_eq!(count(&harness, Call::ReadSummary), 1);
}

fn assert_waits_then_saved(harness: &CoreHarness, call: Call, seconds: u64, sent: usize) {
    harness.advance(just_under(Duration::from_secs(seconds)));
    assert_eq!(count(harness, call), sent);
    assert_saving(harness);
    harness.advance(Duration::from_secs(1) + MILLI);
    harness.settle_until(|_| !row(harness).saving);
    assert_eq!(count(harness, call), sent + 1);
    assert_saved(harness, NEW);
}

#[test]
fn a_fourth_429_on_the_edit_restores_the_title_and_sends_no_fifth() {
    let harness = ready();
    let before = row(&harness);
    fail_times(&harness, Call::EditIssue, 5, &rate_limited(Some(1)));

    save(&harness, KEY, NEW);
    assert_waits(&harness, Call::EditIssue, 1, 1);
    assert_waits(&harness, Call::EditIssue, 2, 2);
    harness.advance(Duration::from_secs(5));
    harness.settle_until(|_| !row(&harness).saving);

    assert_restored(&harness, &before, "Jira answered 429.");
    harness.advance(Duration::from_secs(60));
    assert_eq!(count(&harness, Call::EditIssue), 4);
}

#[test]
fn a_429_with_no_wait_refuses_the_edit_at_once() {
    let harness = ready();
    let before = row(&harness);
    harness.jira.fail_next(Call::EditIssue, rate_limited(None));

    save(&harness, KEY, NEW);

    assert_restored(&harness, &before, "Jira answered 429.");
    assert_eq!(count(&harness, Call::EditIssue), 1);
}

#[test]
fn a_429_on_the_read_back_keeps_the_mark_and_confirms_on_the_third_read() {
    let harness = ready();
    fail_times(&harness, Call::ReadSummary, 2, &rate_limited(Some(1)));

    save(&harness, KEY, NEW);

    assert_waits(&harness, Call::ReadSummary, 1, 1);
    assert_waits_then_saved(&harness, Call::ReadSummary, 2, 2);
    assert_eq!(pane_view(&harness).note, None);
    assert_eq!(count(&harness, Call::EditIssue), 1);
}

#[test]
fn a_fourth_429_on_the_read_back_ends_with_the_note_and_no_toast() {
    let harness = ready();
    fail_times(&harness, Call::ReadSummary, 5, &rate_limited(Some(2)));

    save(&harness, KEY, NEW);
    assert_waits(&harness, Call::ReadSummary, 2, 1);
    assert_waits(&harness, Call::ReadSummary, 2, 2);
    harness.advance(Duration::from_secs(5));
    harness.settle_until(|_| !row(&harness).saving);

    assert_saved(&harness, NEW);
    assert_eq!(
        pane_view(&harness).note.as_deref(),
        Some(copy::TITLE_REREAD)
    );
    harness.advance(Duration::from_secs(60));
    assert_eq!(count(&harness, Call::ReadSummary), 4);
}

#[test]
fn a_read_back_with_no_answer_keeps_the_sent_title_with_the_note() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::ReadSummary, KEY);
    save(&harness, KEY, NEW);

    harness.advance(copy::NO_ANSWER_TIME);
    harness.settle_until(|_| !row(&harness).saving);

    assert_saved(&harness, NEW);
    assert_eq!(
        pane_view(&harness).note.as_deref(),
        Some(copy::TITLE_REREAD)
    );
    assert_eq!(row(&harness).age, "now");
    drop(held);
}

#[test]
fn each_failed_edit_restores_the_title_and_says_what_jira_answered() {
    let gone = "Issue does not exist or you do not have permission to see it.";
    let too_long = "Summary must be less than 255 characters.";
    for (error, answer) in [
        (
            JiraError::status(404, vec![gone.to_owned()]),
            format!("{gone} (HTTP 404)"),
        ),
        (
            JiraError::status(400, vec![too_long.to_owned()]),
            format!("{too_long} (HTTP 400)"),
        ),
        (
            JiraError::status(503, Vec::new()),
            "Jira answered 503.".to_owned(),
        ),
        (
            JiraError::status(200, Vec::new()),
            "Jira answered 200.".to_owned(),
        ),
        (JiraError::Unreachable, "no response from Jira.".to_owned()),
    ] {
        let harness = ready();
        let before = row(&harness);
        harness.jira.fail_next(Call::EditIssue, error);

        save(&harness, KEY, NEW);

        assert_restored(&harness, &before, &answer);
        assert_eq!(count(&harness, Call::EditIssue), 1);
    }
}

#[test]
fn a_summary_past_255_characters_is_refused_by_jira_with_its_own_words() {
    let harness = ready();
    let before = row(&harness);

    save(&harness, KEY, &"t".repeat(256));
    harness.settle();

    assert_restored(
        &harness,
        &before,
        "Summary must be less than 255 characters. (HTTP 400)",
    );
}

#[test]
fn an_edit_with_no_answer_is_restored_after_30_seconds_and_not_sent_again() {
    let harness = ready();
    let before = row(&harness);
    let held = harness.jira.hold_on(Call::EditIssue, KEY);
    save(&harness, KEY, NEW);

    harness.advance(just_under(copy::NO_ANSWER_TIME));
    assert_saving(&harness);
    harness.advance(MILLI);
    harness.settle_until(|_| !row(&harness).saving);

    assert_restored(&harness, &before, "no response from Jira.");
    harness.advance(Duration::from_secs(60));
    assert_eq!(count(&harness, Call::EditIssue), 1);
    drop(held);
}

#[test]
fn the_failure_toast_clears_after_4_seconds_or_on_dismiss() {
    let harness = ready();
    harness
        .jira
        .fail_next(Call::EditIssue, JiraError::Unreachable);
    save(&harness, KEY, NEW);
    assert!(harness.snapshot().message.unwrap().dismiss);

    harness.advance(Duration::from_millis(3900));
    assert!(toast(&harness).is_some());
    harness.advance(Duration::from_millis(100));
    assert_eq!(toast(&harness), None);

    harness
        .jira
        .fail_next(Call::EditIssue, JiraError::Unreachable);
    save(&harness, KEY, NEW);
    harness.send(Intent::DismissMessage);
    assert_eq!(toast(&harness), None);
}

#[test]
fn a_revoked_token_on_the_edit_returns_to_sign_in_without_a_toast() {
    let harness = ready();
    let before = row(&harness);
    harness.jira.revoke();

    save(&harness, KEY, NEW);

    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    assert_eq!(toast(&harness), None);
    assert_eq!(count(&harness, Call::ReadSummary), 0);
    harness.jira.restore();
    harness.sign_in();
    harness.advance(Duration::from_secs(3));
    assert_eq!(row(&harness).summary, before.summary);
}

#[test]
fn a_revoked_token_on_the_read_back_returns_to_sign_in_and_jira_holds_the_new_title() {
    let harness = ready();
    harness
        .jira
        .fail_next(Call::ReadSummary, JiraError::status(401, Vec::new()));

    save(&harness, KEY, NEW);
    harness.settle();

    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    assert_eq!(toast(&harness), None);
    harness.sign_in();
    harness.advance(Duration::from_secs(3));
    assert_eq!(row(&harness).summary, NEW);
}

#[test]
fn a_refusal_names_its_issue_while_the_pane_shows_another() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::EditIssue, KEY);
    harness.jira.refuse_next_on(Call::EditIssue, KEY, 400);
    let before = row(&harness);
    save(&harness, KEY, NEW);
    select(&harness, "CASE-4");
    let other = row_view(&harness, "CASE-4");
    let title = pane_view(&harness).title;

    held.release();
    harness.settle_until(|_| !row(&harness).saving);

    assert_eq!(row(&harness).summary, before.summary);
    assert_eq!(row_view(&harness, "CASE-4"), other);
    assert_eq!(pane_view(&harness).title, title);
    assert!(
        toast(&harness)
            .unwrap()
            .starts_with("CASE-3 Summary not saved: ")
    );
}
