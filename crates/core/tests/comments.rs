#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::snapshot::{CommentsView, PaneBody, Screen};
use jira_api::JiraError;
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;
use support::{
    assert_only_pane_reads, count, pane_view, rate_limited, ready_with, requests_of, select,
    signed_in, token_echoes,
};

fn comments_of(harness: &j4m_core::test_support::CoreHarness) -> CommentsView {
    match pane_view(harness).body {
        PaneBody::Shown { comments, .. } => comments,
        other => panic!("expected the loaded pane, got {other:?}"),
    }
}

fn texts(view: &CommentsView) -> Vec<String> {
    match view {
        CommentsView::Listed { rows, .. } => rows.iter().map(|row| row.label.clone()).collect(),
        other => panic!("expected listed comments, got {other:?}"),
    }
}

fn details(harness: &j4m_core::test_support::CoreHarness) -> Vec<String> {
    requests_of(harness, Call::IssueComments)
        .into_iter()
        .map(|request| request.detail)
        .collect()
}

fn with(count: usize) -> j4m_core::test_support::CoreHarness {
    let fake = FakeJira::mockup_world();
    scenario::with_comments(&fake, "CASE-2", count);
    ready_with(fake)
}

#[test]
fn a_hundred_and_one_comments_take_two_requests_and_list_in_order_under_the_total() {
    let harness = with(101);

    select(&harness, "CASE-2");

    assert_eq!(details(&harness), ["startAt=0", "startAt=100"]);
    let view = comments_of(&harness);
    let CommentsView::Listed { header, rows } = &view else {
        panic!("expected listed comments, got {view:?}");
    };
    assert_eq!(header, "Comments \u{b7} 101");
    assert_eq!(rows.len(), 101);
    assert_eq!(rows[0].author, "Riley Quinn");
    assert_eq!(rows[100].initial, "R");
}

#[test]
fn exactly_a_hundred_comments_take_one_request() {
    let harness = with(100);

    select(&harness, "CASE-2");

    assert_eq!(details(&harness), ["startAt=0"]);
    assert_eq!(texts(&comments_of(&harness)).len(), 100);
}

#[test]
fn a_thousand_comments_page_on_with_no_cap() {
    let harness = with(1000);

    select(&harness, "CASE-2");

    assert_eq!(count(&harness, Call::IssueComments), 10);
    assert_eq!(texts(&comments_of(&harness)).len(), 1000);
}

#[test]
fn an_issue_with_no_comment_is_the_empty_state_after_one_request() {
    let harness = with(0);

    select(&harness, "CASE-2");

    assert_eq!(comments_of(&harness), CommentsView::Empty);
    assert_eq!(count(&harness, Call::IssueComments), 1);
}

#[test]
fn a_later_page_that_fails_fails_the_whole_read_and_keeps_no_row() {
    let harness = with(101);
    harness.jira.fail_where(
        Call::IssueComments,
        "startAt=100",
        JiraError::status(500, Vec::new()),
    );

    select(&harness, "CASE-2");

    assert_eq!(
        comments_of(&harness),
        CommentsView::Failed {
            status: "HTTP 500".to_owned()
        }
    );
}

#[test]
fn a_rate_limited_page_is_asked_again_and_four_refusals_fail_with_the_status() {
    let harness = with(3);
    harness
        .jira
        .fail_next(Call::IssueComments, rate_limited(Some(1)));
    harness.send_without_settling(j4m_core::snapshot::Intent::SelectIssue {
        key: "CASE-2".to_owned(),
    });
    harness.settle_until(|_| count(&harness, Call::IssueComments) >= 1);
    harness.advance(Duration::from_secs(2));
    harness.settle();
    assert_eq!(count(&harness, Call::IssueComments), 2);
    assert_eq!(texts(&comments_of(&harness)).len(), 3);

    let harness = with(3);
    for _ in 0..4 {
        harness
            .jira
            .fail_next(Call::IssueComments, rate_limited(Some(1)));
    }
    harness.send_without_settling(j4m_core::snapshot::Intent::SelectIssue {
        key: "CASE-2".to_owned(),
    });
    for sent in 1..=4 {
        harness.settle_until(|_| count(&harness, Call::IssueComments) >= sent);
        harness.advance(Duration::from_secs(3));
    }
    harness.settle();
    assert_eq!(count(&harness, Call::IssueComments), 4);
    assert_eq!(
        comments_of(&harness),
        CommentsView::Failed {
            status: "HTTP 429".to_owned()
        }
    );
}

#[test]
fn a_refused_token_ends_the_session_and_draws_no_section_error() {
    let harness = signed_in();
    harness.advance(Duration::from_secs(3));
    harness
        .jira
        .refuse_next_on(Call::IssueComments, "CASE-1", 401);

    select(&harness, "CASE-1");
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));

    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
}

#[test]
fn a_failure_text_never_holds_a_token_an_error_echoed() {
    for error in token_echoes() {
        let harness = with(3);
        harness.jira.fail_next(Call::IssueComments, error);

        select(&harness, "CASE-2");

        let CommentsView::Failed { status } = comments_of(&harness) else {
            panic!("expected a failed section");
        };
        assert!(!status.contains("Rejected"), "{status}");
    }
}

#[test]
fn opening_a_pane_sends_only_reads_the_issue_the_transitions_and_the_comments() {
    let harness = with(3);
    harness.jira.clear_requests();

    select(&harness, "CASE-2");

    assert_only_pane_reads(&harness);
}

#[test]
fn switching_issues_with_the_first_read_held_shows_only_the_last_issues_comments() {
    let fake = FakeJira::mockup_world();
    scenario::with_comments(&fake, "CASE-2", 2);
    let harness = ready_with(fake);
    let held = harness.jira.hold_on(Call::IssueComments, "CASE-2");
    select(&harness, "CASE-2");
    harness.settle();

    select(&harness, "CASE-3");
    harness.settle();
    held.release();
    harness.settle();

    assert_eq!(pane_view(&harness).key, "CASE-3");
    assert_eq!(comments_of(&harness), CommentsView::Empty);
}
