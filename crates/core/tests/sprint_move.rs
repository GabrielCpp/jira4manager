#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::Intent;
use j4m_core::copy;
use j4m_core::snapshot::{PropertyControl, Screen};
use j4m_core::test_support::CoreHarness;
use jira_api::fake::{Call, FakeJira, SprintDef, status_400};
use jira_api::{JiraError, days_from_civil};
use serde_json::{Value, json};
use support::property::{
    assert_no_token, choose, details, id_of, list, list_labels, named, open_field, pairs, pick,
    reopen, saving, search, stored, text, value,
};
use support::{
    assert_toast_clears_at_four_seconds, assert_waits, count, message_text, pane_view,
    rate_limited, ready_with, row_view, select,
};

const KEY: &str = "CASE-2";
const OTHER: &str = "CASE-4";
const SPRINT: &str = "Sprint";
const MOVED_TO_15: &str = "CASE-2 moved to Sprint 15";

fn open(jira: FakeJira) -> CoreHarness {
    let harness = ready_with(jira);
    harness
        .clock
        .set_now_unix(days_from_civil(2026, 11, 20) * 86_400);
    harness.advance(Duration::from_secs(3));
    select(&harness, KEY);
    harness.jira.clear_requests();
    harness
}

fn ready() -> CoreHarness {
    open(FakeJira::mockup_world())
}

fn in_sprint(sprint: &str) -> CoreHarness {
    let jira = FakeJira::mockup_world();
    jira.with_world(|world| {
        world
            .move_to_sprint(sprint, &json!({"issues": [KEY]}))
            .unwrap();
    });
    open(jira)
}

fn marked(harness: &CoreHarness) -> bool {
    named(harness, SPRINT).mark.is_some()
}

fn stored_sprints(harness: &CoreHarness) -> Vec<String> {
    let field = id_of(harness, SPRINT);
    stored(harness, KEY, &field)
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|sprint| sprint["name"].as_str().map(str::to_owned))
        .collect()
}

fn moves(harness: &CoreHarness) -> usize {
    count(harness, Call::MoveToSprint) + count(harness, Call::MoveToBacklog)
}

fn ended(harness: &CoreHarness) {
    harness.settle_until(|_| !saving(harness, SPRINT));
    assert!(!saving(harness, SPRINT), "the move did not end");
}

fn signed_out_quietly(harness: &CoreHarness) {
    harness.settle_until(|_| matches!(harness.snapshot().screen, Screen::SignIn(_)));
    let Screen::SignIn(sign_in) = harness.snapshot().screen else {
        panic!("the session did not end");
    };
    assert_eq!(sign_in.error.as_deref(), Some(copy::TOKEN_STOPPED));
    assert_eq!(message_text(harness), None);
    assert_no_token(harness);
}

fn picker_text(harness: &CoreHarness) -> (bool, Option<String>, Option<String>) {
    let list = list(harness);
    (list.loading, list.error, list.nothing)
}

fn details_of_list(harness: &CoreHarness) -> Vec<Option<String>> {
    list(harness)
        .rows
        .into_iter()
        .map(|row| row.detail)
        .collect()
}

#[test]
fn a_backlog_story_moves_into_a_sprint_and_back_and_keeps_both_on_reopen() {
    let harness = ready();
    assert_eq!(value(&harness, SPRINT), text("Backlog"));

    pick(&harness, SPRINT, "Sprint 15");
    ended(&harness);

    let field = id_of(&harness, SPRINT);
    assert_eq!(
        details(&harness, Call::MoveToSprint),
        pairs(&[(KEY, r#"15 {"issues":["CASE-2"]}"#)])
    );
    let reads = details(&harness, Call::ReadContent);
    assert_eq!(reads.len(), 1);
    assert!(reads[0].1.contains(&field), "{reads:?}");
    assert_eq!(count(&harness, Call::EditIssue), 0);
    assert_eq!(count(&harness, Call::Search), 0);
    assert_eq!(message_text(&harness).as_deref(), Some(MOVED_TO_15));
    assert_toast_clears_at_four_seconds(&harness);
    assert_eq!(stored_sprints(&harness), ["Sprint 15"]);
    reopen(&harness, KEY);
    assert_eq!(value(&harness, SPRINT), text("Sprint 15"));
    assert!(!marked(&harness));

    pick(&harness, SPRINT, "Backlog");
    ended(&harness);

    assert_eq!(
        details(&harness, Call::MoveToBacklog),
        pairs(&[(KEY, r#"{"issues":["CASE-2"]}"#)])
    );
    assert_eq!(
        message_text(&harness).as_deref(),
        Some("CASE-2 moved to the backlog")
    );
    reopen(&harness, KEY);
    assert_eq!(value(&harness, SPRINT), text("Backlog"));
    assert_eq!(stored_sprints(&harness), Vec::<String>::new());
    assert_no_token(&harness);
}

#[test]
fn an_active_sprint_story_moves_straight_into_a_future_sprint() {
    let harness = in_sprint("14");
    assert_eq!(value(&harness, SPRINT), text("Sprint 14"));
    assert!(marked(&harness));

    pick(&harness, SPRINT, "Sprint 16");
    ended(&harness);

    assert_eq!(moves(&harness), 1);
    assert_eq!(stored_sprints(&harness), ["Sprint 16"]);
    assert_eq!(value(&harness, SPRINT), text("Sprint 16"));
    assert!(!marked(&harness));
}

#[test]
fn the_picker_reads_every_page_of_the_board_on_each_open() {
    let jira = FakeJira::mockup_world();
    jira.with_world(|world| {
        world.add_sprint(
            SprintDef::new(17, "Sprint 17", "future")
                .dated("2026-12-14T09:00:00.000Z", "2027-01-08T09:00:00.000Z"),
        );
        world.add_sprint(SprintDef::new(13, "Sprint 13", "closed"));
        world.page_sprints(2);
    });
    let harness = open(jira);

    open_field(&harness, SPRINT);
    harness.settle();

    assert_eq!(
        list_labels(&harness),
        [
            "Backlog",
            "Sprint 14",
            "Sprint 15",
            "Sprint 16",
            "Sprint 17"
        ]
    );
    assert_eq!(
        details_of_list(&harness),
        [
            None,
            Some("active · Nov 16 to Nov 30".to_owned()),
            Some(copy::NO_DATES_YET.to_owned()),
            Some(copy::NO_DATES_YET.to_owned()),
            Some("Dec 14 to Jan 8, 2027".to_owned()),
        ]
    );
    assert_eq!(count(&harness, Call::Boards), 1);
    assert_eq!(
        details(&harness, Call::Sprints),
        pairs(&[
            ("1", "state=active,future&startAt=0"),
            ("1", "state=active,future&startAt=2")
        ])
    );
    search(&harness, "15");
    harness.settle();
    assert_eq!(count(&harness, Call::Sprints), 2);

    harness.send(Intent::ClosePropertyControl);
    open_field(&harness, SPRINT);
    harness.settle();
    assert_eq!(count(&harness, Call::Boards), 2);
    assert_eq!(count(&harness, Call::Sprints), 4);
    assert_eq!(moves(&harness), 0);
}

#[test]
fn a_loading_picker_keeps_the_search_and_backlog_usable() {
    let harness = in_sprint("15");
    let held = harness.jira.hold(Call::Sprints);
    open_field(&harness, SPRINT);

    assert!(list(&harness).loading);
    assert_eq!(list_labels(&harness), ["Backlog"]);
    search(&harness, "x");
    assert_eq!(list_labels(&harness), Vec::<String>::new());
    search(&harness, "");
    choose(&harness, "Backlog");
    held.release();
    ended(&harness);

    assert_eq!(details(&harness, Call::MoveToBacklog).len(), 1);
    assert_eq!(value(&harness, SPRINT), text("Backlog"));
}

#[test]
fn a_board_without_sprints_says_so_and_moves_nothing() {
    let harness = ready();
    harness
        .jira
        .fail_next(Call::Sprints, status_400(&["No sprints here."], &[]));

    open_field(&harness, SPRINT);
    harness.settle();

    assert_eq!(
        picker_text(&harness),
        (false, None, Some(copy::NO_SCRUM_BOARD.to_owned()))
    );
    assert_eq!(list_labels(&harness), ["Backlog"]);
    harness.send(Intent::ChoosePropertyHighlight);
    harness.settle();
    assert_eq!(moves(&harness), 0);
}

#[test]
fn a_failed_sprint_read_offers_try_again_which_reads_both_again() {
    let harness = ready();
    harness.jira.refuse_next(Call::Sprints, 500);
    open_field(&harness, SPRINT);
    harness.settle();
    let (loading, error, nothing) = picker_text(&harness);
    assert!(!loading && nothing.is_none());
    assert!(error.is_some_and(|text| text.contains("500")));

    harness.send(Intent::RetryPropertyList);
    harness.settle();

    assert_eq!(picker_text(&harness), (false, None, None));
    assert_eq!(list_labels(&harness).len(), 4);
    assert_eq!(count(&harness, Call::Boards), 2);
    assert_eq!(count(&harness, Call::Sprints), 2);
}

#[test]
fn a_failed_sprint_read_keeps_the_row_and_a_reopen_reads_afresh() {
    for failure in [
        Some(JiraError::status(500, Vec::new())),
        Some(JiraError::Unreachable),
        None,
    ] {
        let harness = in_sprint("14");
        let timed_out = failure.is_none();
        let held = timed_out.then(|| harness.jira.hold(Call::Sprints));
        if let Some(error) = failure {
            harness.jira.fail_next(Call::Sprints, error);
        }

        open_field(&harness, SPRINT);
        harness.settle();
        if timed_out {
            harness.advance(copy::NO_ANSWER_TIME);
            harness.settle_until(|_| !list(&harness).loading);
        }

        let (loading, error, nothing) = picker_text(&harness);
        assert!(!loading && nothing.is_none() && error.is_some());
        assert_eq!(list_labels(&harness), ["Backlog"]);
        assert_eq!(value(&harness, SPRINT), text("Sprint 14"));
        if let Some(held) = held {
            held.release();
        }
        harness.send(Intent::ClosePropertyControl);
        open_field(&harness, SPRINT);
        harness.settle();
        assert_eq!(picker_text(&harness), (false, None, None));
        assert_eq!(list_labels(&harness).len(), 4);
        assert_eq!(count(&harness, Call::Boards), 2);
        assert_eq!(moves(&harness), 0);
    }
}

#[test]
fn backlog_stays_pickable_after_a_failed_sprint_read() {
    let harness = in_sprint("14");
    harness.jira.refuse_next(Call::Sprints, 500);
    open_field(&harness, SPRINT);
    harness.settle();

    choose(&harness, "Backlog");
    ended(&harness);

    assert_eq!(details(&harness, Call::MoveToBacklog).len(), 1);
    assert_eq!(value(&harness, SPRINT), text("Backlog"));
    assert_eq!(stored_sprints(&harness), Vec::<String>::new());
}

#[test]
fn other_properties_and_other_issues_stay_editable_while_a_move_saves() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::MoveToSprint, KEY);
    pick(&harness, SPRINT, "Sprint 15");

    pick(&harness, "Priority", "High");
    harness.settle_until(|_| !saving(&harness, "Priority"));
    assert_eq!(count(&harness, Call::EditIssue), 1);
    assert_eq!(value(&harness, "Priority"), text("High"));
    assert_eq!(value(&harness, SPRINT), text("Sprint 15"));
    assert!(saving(&harness, SPRINT));

    select(&harness, OTHER);
    harness.settle();
    pick(&harness, SPRINT, "Sprint 16");
    ended(&harness);
    assert_eq!(moves(&harness), 2);
    assert_eq!(value(&harness, SPRINT), text("Sprint 16"));

    held.release();
    harness.settle_until(|_| !row_view(&harness, KEY).saving);
    assert!(!row_view(&harness, KEY).saving);
}

#[test]
fn a_401_on_the_board_or_the_sprint_read_ends_the_session() {
    for call in [Call::Boards, Call::Sprints] {
        let harness = ready();
        harness
            .jira
            .fail_next(call, JiraError::status(401, Vec::new()));

        open_field(&harness, SPRINT);

        signed_out_quietly(&harness);
    }
}

#[test]
fn a_rate_limited_sprint_read_is_tried_four_times_at_most() {
    let harness = ready();
    for _ in 0..4 {
        harness
            .jira
            .fail_next(Call::Sprints, rate_limited(Some(10)));
    }
    open_field(&harness, SPRINT);
    harness.settle();

    for sent in 1..4 {
        assert_waits(&harness, Call::Sprints, 10, sent, |harness| {
            assert!(list(harness).loading);
        });
    }

    assert_eq!(count(&harness, Call::Sprints), 4);
    assert!(list(&harness).error.is_some());
    harness.advance(Duration::from_secs(60));
    harness.settle();
    assert_eq!(count(&harness, Call::Sprints), 4);
}

#[test]
fn a_move_in_flight_marks_the_issue_alone_and_ignores_a_second_open() {
    let harness = ready();
    let held = harness.jira.hold_on(Call::MoveToSprint, KEY);

    pick(&harness, SPRINT, "Sprint 15");

    assert_eq!(value(&harness, SPRINT), text("Sprint 15"));
    assert!(saving(&harness, SPRINT));
    assert!(pane_view(&harness).saving);
    assert!(row_view(&harness, KEY).saving);
    assert!(!row_view(&harness, OTHER).saving);
    open_field(&harness, SPRINT);
    assert_eq!(support::properties(&harness).list, None);
    reopen(&harness, KEY);
    assert_eq!(value(&harness, SPRINT), text("Sprint 15"));
    assert!(saving(&harness, SPRINT));
    select(&harness, OTHER);
    harness.settle();
    assert_eq!(value(&harness, SPRINT), text("Backlog"));

    held.release();
    harness.settle_until(|_| message_text(&harness).is_some());

    assert_eq!(value(&harness, SPRINT), text("Backlog"));
    assert_eq!(message_text(&harness).as_deref(), Some(MOVED_TO_15));
    assert!(!row_view(&harness, KEY).saving);
}

fn refused_move(error: JiraError) -> CoreHarness {
    let harness = in_sprint("14");
    harness.jira.fail_next(Call::MoveToSprint, error);
    pick(&harness, SPRINT, "Sprint 15");
    ended(&harness);
    harness
}

#[test]
fn a_refused_move_restores_the_row_quotes_jira_and_is_never_sent_again() {
    let cases = [
        (
            status_400(&["Sprint is closed."], &[("sprint", "Pick another.")]),
            "Sprint is closed.; Pick another. (HTTP 400)",
        ),
        (JiraError::status(500, Vec::new()), "Jira answered 500."),
        (rate_limited(Some(1)), "Jira answered 429."),
        (JiraError::Unreachable, "no response from Jira."),
    ];
    for (error, reason) in cases {
        let harness = refused_move(error);

        assert_eq!(
            message_text(&harness),
            Some(format!("CASE-2 Sprint not saved: {reason}"))
        );
        assert_eq!(value(&harness, SPRINT), text("Sprint 14"));
        assert!(marked(&harness));
        assert_eq!(named(&harness, SPRINT).control, PropertyControl::Pick);
        assert_toast_clears_at_four_seconds(&harness);
        harness.advance(Duration::from_secs(60));
        harness.settle();
        assert_eq!(moves(&harness), 1, "{reason}");
        assert_eq!(count(&harness, Call::ReadContent), 0);
        assert_eq!(stored_sprints(&harness), ["Sprint 14"]);

        pick(&harness, SPRINT, "Sprint 15");
        ended(&harness);

        assert_eq!(moves(&harness), 2, "{reason}");
        assert_eq!(value(&harness, SPRINT), text("Sprint 15"));
        assert_eq!(stored_sprints(&harness), ["Sprint 15"]);
        assert_eq!(message_text(&harness).as_deref(), Some(MOVED_TO_15));
    }
}

#[test]
fn a_missing_sprint_is_quoted_from_jira() {
    let harness = ready();
    open_field(&harness, SPRINT);
    harness.settle();
    harness
        .jira
        .with_world(|world| world.sprints.retain(|sprint| sprint.id != 15));

    choose(&harness, "Sprint 15");
    ended(&harness);

    assert_eq!(
        message_text(&harness).as_deref(),
        Some("CASE-2 Sprint not saved: Sprint with id 15 does not exist. (HTTP 404)")
    );
    assert_eq!(value(&harness, SPRINT), text("Backlog"));
}

#[test]
fn a_move_without_an_answer_fails_after_thirty_seconds_and_is_sent_once() {
    let harness = ready();
    let _held = harness.jira.hold_on(Call::MoveToSprint, KEY);
    pick(&harness, SPRINT, "Sprint 15");
    harness.settle();

    harness.advance(copy::NO_ANSWER_TIME);
    ended(&harness);

    assert_eq!(
        message_text(&harness).as_deref(),
        Some("CASE-2 Sprint not saved: no response from Jira.")
    );
    assert_eq!(moves(&harness), 1);
    assert_eq!(value(&harness, SPRINT), text("Backlog"));
}

#[test]
fn a_rate_limited_read_back_waits_and_then_confirms() {
    let harness = ready();
    for _ in 0..2 {
        harness
            .jira
            .fail_next(Call::ReadContent, rate_limited(Some(10)));
    }
    pick(&harness, SPRINT, "Sprint 15");
    harness.settle();
    let still_saving = |harness: &CoreHarness| {
        assert!(saving(harness, SPRINT));
        assert_eq!(message_text(harness), None);
    };

    assert_waits(&harness, Call::ReadContent, 10, 1, still_saving);
    assert_waits(&harness, Call::ReadContent, 10, 2, still_saving);
    ended(&harness);

    assert_eq!(count(&harness, Call::ReadContent), 3);
    assert_eq!(moves(&harness), 1);
    assert_eq!(message_text(&harness).as_deref(), Some(MOVED_TO_15));
    assert_eq!(named(&harness, SPRINT).note, None);
}

#[test]
fn a_failed_read_back_keeps_the_destination_with_the_reread_line() {
    let harness = ready();
    harness.jira.refuse_next(Call::ReadContent, 500);

    pick(&harness, SPRINT, "Sprint 15");
    ended(&harness);

    assert_eq!(value(&harness, SPRINT), text("Sprint 15"));
    assert_eq!(named(&harness, SPRINT).note.as_deref(), Some(copy::REREAD));
    assert_eq!(message_text(&harness).as_deref(), Some(MOVED_TO_15));
    reopen(&harness, KEY);
    assert_eq!(named(&harness, SPRINT).note, None);
    assert_eq!(value(&harness, SPRINT), text("Sprint 15"));
}

#[test]
fn a_401_on_the_move_or_the_read_back_ends_the_session() {
    for call in [Call::MoveToSprint, Call::ReadContent] {
        let harness = ready();
        harness
            .jira
            .fail_next(call, JiraError::status(401, Vec::new()));

        pick(&harness, SPRINT, "Sprint 15");

        signed_out_quietly(&harness);
        assert_eq!(moves(&harness), 1);
    }
}

#[test]
fn the_move_leaves_every_other_field_and_the_other_issues_alone() {
    let harness = ready();
    let before = snapshot_of_issues(&harness);

    pick(&harness, SPRINT, "Sprint 15");
    ended(&harness);

    let field = id_of(&harness, SPRINT);
    let mut after = snapshot_of_issues(&harness);
    for (issue, was) in after.iter_mut().zip(&before) {
        if issue["key"] == KEY {
            issue["fields"][field.as_str()] = was["fields"][field.as_str()].clone();
            issue["fields"]["updated"] = was["fields"]["updated"].clone();
        }
    }
    assert_eq!(after, before);
}

fn snapshot_of_issues(harness: &CoreHarness) -> Vec<Value> {
    harness.jira.with_world(|world| {
        world
            .issues
            .iter()
            .map(|issue| issue.key.clone())
            .collect::<Vec<_>>()
            .into_iter()
            .map(|key| world.read_issue(&key, Some("*all"), None).unwrap().body)
            .collect()
    })
}
