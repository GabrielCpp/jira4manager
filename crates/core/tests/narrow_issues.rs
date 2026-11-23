#![allow(clippy::unwrap_used)]

mod session_support;
mod support;

use std::time::{Duration, Instant};

use j4m_core::Intent;
use j4m_core::snapshot::IssuesState;
use j4m_core::test_support::{CoreHarness, jira_with_open_issues};
use jira_api::fake::{Call, FakeJira, Recorded, scenarios};
use session_support::assert_revoked_screen;
use support::{issues_view, row_keys, shown_rows, signed_in, signed_in_to, toolbar_view};

const CALLS: [Call; 10] = [
    Call::Myself,
    Call::Projects,
    Call::CreatableTypes,
    Call::ProjectStatuses,
    Call::Search,
    Call::SearchEpics,
    Call::ReadIssue,
    Call::ReadStatus,
    Call::Transitions,
    Call::RunTransition,
];

fn counts(fake: &FakeJira) -> Vec<usize> {
    let all: Vec<Recorded> = fake.requests();
    CALLS
        .iter()
        .map(|call| all.iter().filter(|request| request.call == *call).count())
        .collect()
}

fn chip_id(harness: &CoreHarness, name: &str) -> Option<String> {
    toolbar_view(harness)
        .filters
        .types
        .into_iter()
        .find(|chip| chip.name == name)
        .unwrap_or_else(|| panic!("expected a chip named {name}"))
        .id
}

fn choose(harness: &CoreHarness, name: &str) {
    let id = chip_id(harness, name);
    harness.send(Intent::ChooseType { id });
}

fn type_text(harness: &CoreHarness, text: &str) {
    harness.send(Intent::SetFilterText {
        text: text.to_string(),
    });
}

fn chip_names(harness: &CoreHarness) -> Vec<String> {
    toolbar_view(harness)
        .filters
        .types
        .into_iter()
        .map(|chip| chip.name)
        .collect()
}

fn keys_of_type(fake: &FakeJira, kind: &str) -> Vec<String> {
    fake.with_world(|world| {
        world
            .issues
            .iter()
            .filter(|issue| issue.issue_type == kind)
            .map(|issue| issue.key.clone())
            .collect()
    })
}

#[test]
fn the_bar_offers_the_standard_types_of_the_project_in_jira_order() {
    let harness = signed_in();

    assert_eq!(chip_names(&harness), ["All types", "Bug", "Story", "Task"]);
}

#[test]
fn narrowing_by_type_then_text_then_clearing_sends_no_request() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to(&fake);
    let all = row_keys(&harness).len();
    let before = counts(&fake);
    let bugs = keys_of_type(&fake, "Bug");

    choose(&harness, "Bug");
    assert_eq!(counts(&fake), before);
    let mut shown = row_keys(&harness);
    shown.sort();
    let mut expected: Vec<String> = bugs
        .iter()
        .filter(|key| row_keys(&harness).contains(key))
        .cloned()
        .collect();
    expected.sort();
    assert_eq!(shown, expected);
    assert_ne!(shown.len(), 0);

    type_text(&harness, "attachments fail");
    assert_eq!(counts(&fake), before);
    assert_eq!(row_keys(&harness).len(), 1);

    harness.send(Intent::ClearFilters);
    assert_eq!(counts(&fake), before);
    assert_eq!(row_keys(&harness).len(), all);
    assert!(toolbar_view(&harness).filters.clear.is_none());
}

#[test]
fn every_type_choice_and_every_text_change_leaves_the_request_log_alone() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to(&fake);
    let before = counts(&fake);

    for name in ["Bug", "Story", "Task", "All types"] {
        choose(&harness, name);
        assert_eq!(counts(&fake), before, "after choosing {name}");
    }
    for text in ["c", "ca", "case", ""] {
        type_text(&harness, text);
        assert_eq!(counts(&fake), before, "after typing {text:?}");
    }
}

#[test]
fn a_failed_types_read_offers_all_types_only_and_lists_the_standard_issues() {
    let fake = FakeJira::mockup_world();
    scenarios::with_epic(&fake, "CASE");
    scenarios::with_subtask(&fake, "CASE");
    fake.refuse_next(Call::CreatableTypes, 500);
    let harness = signed_in_to(&fake);

    assert_eq!(chip_names(&harness), ["All types"]);
    assert!(matches!(
        issues_view(&harness).state,
        IssuesState::Groups { .. }
    ));
    let shown = row_keys(&harness);
    assert_ne!(shown.len(), 0);
    for kind in ["Epic", "Sub-task"] {
        for key in keys_of_type(&fake, kind) {
            assert!(!shown.contains(&key), "{key} of type {kind} showed");
        }
    }
    let searches: Vec<Recorded> = fake
        .requests()
        .into_iter()
        .filter(|request| request.call == Call::Search)
        .collect();
    assert_ne!(searches.len(), 0);
    for search in searches {
        assert!(!search.detail.contains("issuetype"), "{}", search.detail);
        assert!(!search.detail.contains("standardIssueTypes"));
    }
}

#[test]
fn a_401_on_the_types_read_still_revokes_the_session() {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::CreatableTypes, 401);
    let harness = CoreHarness::builder().jira(fake.clone()).start();
    harness.sign_in();

    assert_revoked_screen(&harness);
}

#[test]
fn a_keystroke_on_a_thousand_issues_narrows_to_the_exact_matches_within_a_tenth_of_a_second() {
    let fake = jira_with_open_issues("CASE", 1000);
    let harness = signed_in_to(&fake);
    let deadline = Instant::now() + Duration::from_secs(10);
    while shown_rows(&harness) < 1000 && Instant::now() < deadline {
        harness.settle();
    }
    assert_eq!(row_keys(&harness).len(), 1000);
    let mut slowest = Duration::ZERO;
    let mut typed = String::new();

    for character in "case-12".chars() {
        typed.push(character);
        let started = Instant::now();
        harness.send_without_settling(Intent::SetFilterText {
            text: typed.clone(),
        });
        while toolbar_view(&harness).filters.text != typed {
            std::thread::yield_now();
        }
        slowest = slowest.max(started.elapsed());
        harness.settle();
    }

    let mut expected: Vec<String> = std::iter::once(12)
        .chain(120..=129)
        .map(|n| format!("CASE-{n}"))
        .collect();
    expected.sort();
    let mut shown = row_keys(&harness);
    shown.sort();
    assert_eq!(shown, expected);
    let budget = if cfg!(debug_assertions) {
        Duration::from_millis(400)
    } else {
        Duration::from_millis(100)
    };
    assert!(slowest < budget, "{slowest:?}");
}
