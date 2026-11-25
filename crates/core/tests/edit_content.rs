#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use adf::{DescriptionView, from_markdown, to_view};
use j4m_core::Intent;
use j4m_core::copy;
use j4m_core::snapshot::{ContentControl, ContentView, Screen};
use j4m_core::test_support::{CoreHarness, TEST_TOKEN, content_blocks};
use jira_api::JiraError;
use jira_api::fake::{Call, FakeJira, scenarios};
use serde_json::{Map, Value, json};
use support::{
    MILLI, assert_toast_clears_at_four_seconds, assert_waits, count, just_under, message_text,
    pane_view, rate_limited, ready_with, requests_of, row_view, select,
};

const KEY: &str = "CASE-2";
const DESCRIPTION: &str = "description";

fn doc(markdown: &str) -> Value {
    from_markdown(markdown).unwrap()
}

fn criteria_id(jira: &FakeJira) -> String {
    let read = jira
        .with_world(|world| world.read_issue(KEY, Some("*all"), Some("editmeta")))
        .unwrap();
    read.body["editmeta"]["fields"]
        .as_object()
        .unwrap()
        .iter()
        .find(|(_, field)| field["name"] == "Acceptance criteria")
        .unwrap()
        .0
        .clone()
}

struct Ready {
    harness: CoreHarness,
    criteria: String,
}

fn ready() -> Ready {
    let jira = FakeJira::mockup_world();
    let criteria = criteria_id(&jira);
    scenarios::with_rich_description(&jira, KEY, doc("Old words"));
    scenarios::with_rich_field(&jira, KEY, &criteria, &doc("- Old criterion"));
    let harness = ready_with(jira);
    harness.advance(Duration::from_secs(3));
    select(&harness, KEY);
    Ready { harness, criteria }
}

fn blocks(harness: &CoreHarness) -> Vec<ContentView> {
    content_blocks(pane_view(harness))
}

fn block(harness: &CoreHarness, field: &str) -> ContentView {
    blocks(harness)
        .into_iter()
        .find(|block| block.field == field)
        .unwrap()
}

fn saving(harness: &CoreHarness, field: &str) -> bool {
    matches!(block(harness, field).control, ContentControl::Saving { .. })
}

fn save(harness: &CoreHarness, field: &str, text: &str) {
    harness.send(Intent::StartContentEdit {
        key: KEY.to_owned(),
        field: field.to_owned(),
    });
    harness.send(Intent::SubmitContent {
        key: KEY.to_owned(),
        field: field.to_owned(),
        text: text.to_owned(),
    });
}

fn stored(harness: &CoreHarness) -> Map<String, Value> {
    let answer = harness
        .jira
        .with_world(|world| world.read_issue(KEY, Some("*all"), None))
        .unwrap();
    answer.body["fields"].as_object().unwrap().clone()
}

fn shows(markdown: &str) -> DescriptionView {
    to_view(Some(&doc(markdown)))
}

fn assert_content_saving(harness: &CoreHarness) {
    assert!(saving(harness, DESCRIPTION));
}

fn assert_restored(harness: &CoreHarness, reason: &str) {
    assert!(!saving(harness, DESCRIPTION));
    assert_eq!(block(harness, DESCRIPTION).view, shows("Old words"));
    let text = message_text(harness).unwrap();
    assert_eq!(text, format!("{KEY} Description not saved: {reason}"));
    match block(harness, DESCRIPTION).control {
        ContentControl::Open(editor) => {
            assert_eq!(editor.message.as_deref(), Some(reason));
            assert_eq!(editor.text, "New words");
        }
        other => panic!("expected the reopened editor, got {other:?}"),
    }
    assert_eq!(count(harness, Call::ReadContent), 0);
    assert!(!format!("{:?}", harness.snapshot()).contains(TEST_TOKEN));
}

#[test]
fn each_save_sends_one_field_and_changes_nothing_else() {
    let Ready { harness, criteria } = ready();
    let before = stored(&harness);
    harness.jira.clear_requests();

    save(&harness, DESCRIPTION, "# New\n\n- one");
    harness.settle_until(|_| !saving(&harness, DESCRIPTION));
    save(&harness, &criteria, "- New criterion");
    harness.settle_until(|_| !saving(&harness, &criteria));

    let sent: Vec<Value> = requests_of(&harness, Call::EditIssue)
        .iter()
        .map(|request| serde_json::from_str(&request.detail).unwrap())
        .collect();
    assert_eq!(
        sent,
        [
            json!({"fields": {"description": doc("# New\n\n- one")}}),
            json!({"fields": {criteria.as_str(): doc("- New criterion")}}),
        ]
    );
    assert!(
        harness
            .jira
            .requests()
            .iter()
            .all(|request| matches!(request.call, Call::EditIssue | Call::ReadContent))
    );
    let mut after = stored(&harness);
    assert_eq!(after.remove(DESCRIPTION), Some(doc("# New\n\n- one")));
    assert_eq!(after.remove(&criteria), Some(doc("- New criterion")));
    let mut before = before;
    for changed in [DESCRIPTION, criteria.as_str(), "updated"] {
        before.remove(changed);
    }
    after.remove("updated");
    assert_eq!(after, before);
    assert_eq!(row_view(&harness, KEY).age, "now");
    assert_eq!(message_text(&harness), None);
}

#[test]
fn a_clear_sends_null_and_jira_holds_nothing() {
    let Ready { harness, criteria } = ready();

    save(&harness, DESCRIPTION, " \n ");
    harness.settle_until(|_| !saving(&harness, DESCRIPTION));
    save(&harness, &criteria, "");
    harness.settle();

    assert_eq!(stored(&harness).get(DESCRIPTION), Some(&Value::Null));
    assert_eq!(
        stored(&harness).get(&criteria).filter(|v| !v.is_null()),
        None
    );
    assert_eq!(block(&harness, DESCRIPTION).control, ContentControl::Add);
}

#[test]
fn the_mark_stays_until_the_read_back_ends() {
    let Ready { harness, .. } = ready();
    let held = harness.jira.hold_on(Call::ReadContent, KEY);

    save(&harness, DESCRIPTION, "New words");
    harness.settle();
    select(&harness, "CASE-4");
    select(&harness, KEY);

    assert!(saving(&harness, DESCRIPTION));
    assert_eq!(block(&harness, DESCRIPTION).view, shows("New words"));
    held.release();
    harness.settle_until(|_| !saving(&harness, DESCRIPTION));
    assert_eq!(block(&harness, DESCRIPTION).view, shows("New words"));
}

#[test]
fn a_429_on_the_read_back_keeps_the_mark_until_the_fourth_answer() {
    let Ready { harness, .. } = ready();
    for _ in 0..3 {
        harness
            .jira
            .fail_next(Call::ReadContent, rate_limited(Some(1)));
    }

    save(&harness, DESCRIPTION, "New words");

    assert_waits(&harness, Call::ReadContent, 1, 1, assert_content_saving);
    assert_waits(&harness, Call::ReadContent, 2, 2, assert_content_saving);
    harness.advance(Duration::from_secs(5));
    harness.settle_until(|_| !saving(&harness, DESCRIPTION));
    assert_eq!(count(&harness, Call::ReadContent), 4);
    assert_eq!(block(&harness, DESCRIPTION).reread, None);
}

#[test]
fn a_read_back_that_fails_or_never_answers_keeps_the_sent_content_with_the_line() {
    for failure in [Some(JiraError::status(503, Vec::new())), None] {
        let Ready { harness, .. } = ready();
        let held = match failure {
            Some(error) => {
                harness.jira.fail_next(Call::ReadContent, error);
                None
            }
            None => Some(harness.jira.hold_on(Call::ReadContent, KEY)),
        };

        save(&harness, DESCRIPTION, "New words");
        if held.is_some() {
            harness.advance(copy::NO_ANSWER_TIME);
        }
        harness.settle_until(|_| !saving(&harness, DESCRIPTION));

        assert_eq!(block(&harness, DESCRIPTION).view, shows("New words"));
        assert_eq!(
            block(&harness, DESCRIPTION).reread.as_deref(),
            Some(copy::REREAD)
        );
        assert_eq!(message_text(&harness), None);
        assert_eq!(row_view(&harness, KEY).age, "now");
    }
}

#[test]
fn each_failed_edit_restores_the_content_and_says_what_jira_answered() {
    let gone = "Issue does not exist or you do not have permission to see it.";
    for (error, reason) in [
        (
            JiraError::status(404, vec![gone.to_owned()]),
            format!("{gone} (HTTP 404)"),
        ),
        (
            JiraError::Plain {
                code: 503,
                line: "<html>".to_owned(),
            },
            "Jira answered 503.".to_owned(),
        ),
        (
            JiraError::status(200, Vec::new()),
            "Jira answered 200.".to_owned(),
        ),
        (JiraError::Unreachable, "no response from Jira.".to_owned()),
    ] {
        let Ready { harness, .. } = ready();
        harness.jira.fail_next(Call::EditIssue, error);

        save(&harness, DESCRIPTION, "New words");
        harness.settle_until(|_| !saving(&harness, DESCRIPTION));

        assert_restored(&harness, &reason);
        assert_eq!(count(&harness, Call::EditIssue), 1);
    }
}

#[test]
fn an_edit_with_no_answer_is_restored_after_30_seconds_and_not_sent_again() {
    let Ready { harness, .. } = ready();
    let held = harness.jira.hold_on(Call::EditIssue, KEY);
    save(&harness, DESCRIPTION, "New words");

    harness.advance(just_under(copy::NO_ANSWER_TIME));
    assert!(saving(&harness, DESCRIPTION));
    harness.advance(MILLI);
    harness.settle_until(|_| !saving(&harness, DESCRIPTION));

    assert_restored(&harness, "no response from Jira.");
    harness.advance(Duration::from_secs(60));
    assert_eq!(count(&harness, Call::EditIssue), 1);
    drop(held);
}

#[test]
fn a_429_on_the_edit_waits_longer_each_time_and_then_confirms() {
    let Ready { harness, .. } = ready();
    for _ in 0..2 {
        harness
            .jira
            .fail_next(Call::EditIssue, rate_limited(Some(1)));
    }

    save(&harness, DESCRIPTION, "New words");

    assert_waits(&harness, Call::EditIssue, 1, 1, assert_content_saving);
    harness.advance(Duration::from_secs(3));
    harness.settle_until(|_| !saving(&harness, DESCRIPTION));
    assert_eq!(count(&harness, Call::EditIssue), 3);
    assert_eq!(block(&harness, DESCRIPTION).view, shows("New words"));
    assert_eq!(message_text(&harness), None);
}

#[test]
fn a_fourth_429_on_the_edit_refuses_it_and_sends_no_fifth() {
    let Ready { harness, .. } = ready();
    for _ in 0..5 {
        harness
            .jira
            .fail_next(Call::EditIssue, rate_limited(Some(1)));
    }

    save(&harness, DESCRIPTION, "New words");
    assert_waits(&harness, Call::EditIssue, 1, 1, assert_content_saving);
    assert_waits(&harness, Call::EditIssue, 2, 2, assert_content_saving);
    harness.advance(Duration::from_secs(5));
    harness.settle_until(|_| !saving(&harness, DESCRIPTION));

    assert_restored(&harness, "Jira answered 429.");
    harness.advance(Duration::from_secs(60));
    assert_eq!(count(&harness, Call::EditIssue), 4);
}

#[test]
fn a_429_with_no_wait_refuses_the_edit_at_once() {
    let Ready { harness, .. } = ready();
    harness.jira.fail_next(Call::EditIssue, rate_limited(None));

    save(&harness, DESCRIPTION, "New words");
    harness.settle_until(|_| !saving(&harness, DESCRIPTION));

    assert_restored(&harness, "Jira answered 429.");
    assert_eq!(count(&harness, Call::EditIssue), 1);
}

#[test]
fn a_revoked_token_returns_to_sign_in_without_a_toast_or_a_token_on_screen() {
    for revoked_on in [Call::EditIssue, Call::ReadContent] {
        let Ready { harness, .. } = ready();
        harness
            .jira
            .fail_next(revoked_on, JiraError::status(401, Vec::new()));

        save(&harness, DESCRIPTION, "New words");
        harness.settle();

        assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
        assert_eq!(message_text(&harness), None);
        assert!(!format!("{:?}", harness.snapshot()).contains(TEST_TOKEN));
        let reads = usize::from(revoked_on == Call::ReadContent);
        assert_eq!(count(&harness, Call::ReadContent), reads);
        harness.sign_in();
        harness.advance(Duration::from_secs(3));
        select(&harness, KEY);
        let held = if reads == 1 { "New words" } else { "Old words" };
        assert_eq!(block(&harness, DESCRIPTION).view, shows(held));
        assert_eq!(block(&harness, DESCRIPTION).control, ContentControl::Edit);
    }
}

#[test]
fn a_second_failure_waits_behind_the_first_and_gets_its_own_four_seconds() {
    let Ready { harness, criteria } = ready();
    harness
        .jira
        .fail_next(Call::EditIssue, JiraError::Unreachable);
    save(&harness, DESCRIPTION, "New words");
    harness.settle();
    assert!(harness.snapshot().message.unwrap().dismiss);
    harness.send(Intent::CancelContentEdit {
        key: KEY.to_owned(),
        field: DESCRIPTION.to_owned(),
    });
    harness.advance(Duration::from_secs(3));
    harness
        .jira
        .fail_next(Call::EditIssue, JiraError::Unreachable);

    save(&harness, &criteria, "- New");
    harness.settle();

    assert_eq!(
        message_text(&harness).as_deref(),
        Some("CASE-2 Description not saved: no response from Jira.")
    );
    harness.advance(Duration::from_secs(1));
    assert_eq!(
        message_text(&harness).as_deref(),
        Some("CASE-2 Acceptance criteria not saved: no response from Jira.")
    );
    assert_toast_clears_at_four_seconds(&harness);
}

#[test]
fn a_save_survives_a_project_switch_and_toasts_its_key() {
    let Ready { harness, .. } = ready();
    let held = harness.jira.hold_on(Call::EditIssue, KEY);
    harness.jira.refuse_next_on(Call::EditIssue, KEY, 400);
    save(&harness, DESCRIPTION, "New words");
    harness.send(Intent::SelectProject {
        key: "OPS".to_owned(),
    });

    held.release();
    harness.settle_until(|snapshot| snapshot.message.is_some());

    assert!(
        message_text(&harness)
            .unwrap()
            .starts_with("CASE-2 Description not saved: ")
    );
    harness.send(Intent::SelectProject {
        key: "CASE".to_owned(),
    });
    harness.settle();
    select(&harness, KEY);
    assert_eq!(block(&harness, DESCRIPTION).view, shows("Old words"));
    assert_eq!(block(&harness, DESCRIPTION).control, ContentControl::Edit);
}
