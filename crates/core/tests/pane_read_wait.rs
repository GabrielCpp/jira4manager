#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::copy;
use j4m_core::snapshot::PaneBody;
use j4m_core::test_support::CoreHarness;
use jira_api::fake::Call;
use support::{pane_view, rate_limited, requests_of, select, signed_in};

fn ready() -> CoreHarness {
    let harness = signed_in();
    harness.advance(Duration::from_secs(3));
    harness
}

fn await_wait(harness: &CoreHarness, seconds: u64, count: usize) {
    harness.settle_until(|_| harness.clock.registered(Duration::from_secs(seconds)) >= count);
}

fn reads(harness: &CoreHarness) -> usize {
    requests_of(harness, Call::ReadIssue).len()
}

#[test]
fn a_429_wait_keeps_the_pane_loading_and_reads_again_after_it() {
    let harness = ready();
    harness
        .jira
        .fail_next(Call::ReadIssue, rate_limited(Some(2)));
    select(&harness, "CASE-3");
    await_wait(&harness, 2, 1);
    assert_eq!(pane_view(&harness).body, PaneBody::Loading);
    assert_eq!(reads(&harness), 1);
    harness.advance(Duration::from_secs(1));
    assert_eq!(pane_view(&harness).body, PaneBody::Loading);
    assert_eq!(reads(&harness), 1);
    harness.advance(Duration::from_secs(1));
    harness.settle_until(|_| matches!(pane_view(&harness).body, PaneBody::Shown { .. }));
    assert_eq!(reads(&harness), 2);
}

#[test]
fn four_attempts_of_a_429_then_the_pane_names_429() {
    let harness = ready();
    for _ in 0..5 {
        harness
            .jira
            .fail_next(Call::ReadIssue, rate_limited(Some(1)));
    }
    select(&harness, "CASE-3");
    for waits in 1..=3 {
        await_wait(&harness, 1, waits);
        harness.advance(Duration::from_secs(1));
    }
    harness.settle_until(|_| matches!(pane_view(&harness).body, PaneBody::Failed(_)));
    assert_eq!(
        pane_view(&harness).body,
        PaneBody::Failed(format!("429 {}", copy::ISSUE_NOT_LOADED))
    );
    assert_eq!(reads(&harness), 4);
    harness.advance(Duration::from_secs(60));
    assert_eq!(reads(&harness), 4);
}

#[test]
fn a_429_with_no_wait_fails_at_once_and_try_again_reads() {
    let harness = ready();
    harness.jira.fail_next(Call::ReadIssue, rate_limited(None));
    select(&harness, "CASE-3");
    harness.settle_until(|_| matches!(pane_view(&harness).body, PaneBody::Failed(_)));
    assert_eq!(reads(&harness), 1);
    assert_eq!(harness.clock.registered(Duration::from_secs(1)), 0);
    harness.send(j4m_core::Intent::RetryIssue);
    harness.settle_until(|_| matches!(pane_view(&harness).body, PaneBody::Shown { .. }));
    assert_eq!(reads(&harness), 2);
}

#[test]
fn moving_on_during_a_wait_drops_the_waiting_read_for_the_new_issue() {
    let harness = ready();
    harness
        .jira
        .fail_next(Call::ReadIssue, rate_limited(Some(5)));
    select(&harness, "CASE-3");
    await_wait(&harness, 5, 1);
    select(&harness, "CASE-4");
    harness.settle_until(|_| matches!(pane_view(&harness).body, PaneBody::Shown { .. }));
    assert_eq!(pane_view(&harness).key, "CASE-4");
    harness.advance(Duration::from_secs(5));
    assert_eq!(pane_view(&harness).key, "CASE-4");
    assert!(matches!(pane_view(&harness).body, PaneBody::Shown { .. }));
}

fn read_keys(harness: &CoreHarness) -> Vec<String> {
    requests_of(harness, Call::ReadIssue)
        .into_iter()
        .map(|request| request.target)
        .collect()
}

fn waiting_on_case_3(harness: &CoreHarness) {
    harness
        .jira
        .fail_next(Call::ReadIssue, rate_limited(Some(5)));
    select(harness, "CASE-3");
    await_wait(harness, 5, 1);
}

#[test]
fn moving_on_during_a_wait_sends_no_further_read_for_the_old_issue() {
    let harness = ready();
    waiting_on_case_3(&harness);
    select(&harness, "CASE-4");
    harness.settle_until(|_| matches!(pane_view(&harness).body, PaneBody::Shown { .. }));
    let sent = read_keys(&harness);
    assert_eq!(sent.len(), 2);
    harness.advance(Duration::from_secs(60));
    assert_eq!(read_keys(&harness), sent);
}

#[test]
fn closing_the_pane_during_a_wait_sends_no_further_read() {
    let harness = ready();
    waiting_on_case_3(&harness);
    harness.send(j4m_core::Intent::ClosePane);
    harness.advance(Duration::from_secs(60));
    assert_eq!(reads(&harness), 1);
}

#[test]
fn switching_project_during_a_wait_sends_no_further_read() {
    let harness = ready();
    waiting_on_case_3(&harness);
    support::select_project(&harness, "CASE1");
    harness.advance(Duration::from_secs(60));
    assert_eq!(reads(&harness), 1);
}
