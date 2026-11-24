#![allow(clippy::unwrap_used)]

mod session_support;
mod support;

use std::time::{Duration, Instant};

use j4m_core::Intent;
use j4m_core::snapshot::{IssuesState, LabelMode, Pill};
use j4m_core::test_support::{CoreHarness, jira_with_open_issues};
use jira_api::fake::{Call, FakeJira, Recorded, scenarios};
use session_support::assert_revoked_screen;
use support::{
    issues_view, row_keys, select_project, shown_rows, signed_in, signed_in_to, toolbar_view,
};

fn counts(fake: &FakeJira) -> Vec<usize> {
    let all: Vec<Recorded> = fake.requests();
    Call::ALL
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
fn a_keystroke_on_a_thousand_issues_narrows_to_the_exact_matches_within_the_core_budget() {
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

fn pill_count(harness: &CoreHarness) -> usize {
    toolbar_view(harness).filters.pills.len()
}

fn pick(harness: &CoreHarness, pill: Pill, text: &str) {
    harness.send(Intent::TogglePill { pill });
    let token = toolbar_view(harness)
        .filters
        .pills
        .into_iter()
        .find(|view| view.pill == pill)
        .and_then(|view| view.list)
        .and_then(|list| list.values.into_iter().find(|value| value.text == text))
        .unwrap_or_else(|| panic!("no value {text:?} in the {pill:?} list"))
        .token;
    harness.send(Intent::ToggleValue { pill, token });
}

fn mixed() -> (FakeJira, CoreHarness) {
    let fake = FakeJira::mockup_world();
    scenarios::apply(&fake, "value-mix=CASE").unwrap();
    let harness = signed_in_to(&fake);
    (fake, harness)
}

#[test]
fn every_pill_action_leaves_the_request_log_alone() {
    let (fake, harness) = mixed();
    let all = row_keys(&harness).len();
    let before = counts(&fake);
    assert_eq!(pill_count(&harness), 5);

    pick(&harness, Pill::Priority, "High");
    pick(&harness, Pill::Label, "backend");
    pick(&harness, Pill::Assignee, "Unassigned");
    pick(&harness, Pill::Epic, "No epic");
    pick(&harness, Pill::Status, "To Do");
    harness.send(Intent::SetLabelMode {
        mode: LabelMode::All,
    });
    harness.send(Intent::TickLabel {
        label: "urgent".to_string(),
    });
    harness.send(Intent::ClearPill { pill: Pill::Label });
    harness.send(Intent::RemovePill {
        pill: Pill::Priority,
    });
    assert_eq!(counts(&fake), before);
    harness.send(Intent::ClearFilters);

    assert_eq!(counts(&fake), before);
    assert_eq!(row_keys(&harness).len(), all);
}

#[test]
fn the_value_mix_narrows_by_each_pill_and_the_tooltip_follows() {
    let (_fake, harness) = mixed();
    let all = row_keys(&harness).len();

    pick(&harness, Pill::Label, "backend");
    pick(&harness, Pill::Priority, "High");

    let narrowed = row_keys(&harness);
    assert!(!narrowed.is_empty() && narrowed.len() < all);
    let jql = toolbar_view(&harness).filters.jql.unwrap();
    assert!(jql.contains(r#"labels in ("backend")"#), "{jql}");
    assert!(jql.contains(r#"priority in ("High")"#), "{jql}");
}

#[test]
fn a_pill_tick_on_a_thousand_issues_lands_within_the_core_budget() {
    let fake = jira_with_open_issues("CASE", 1000);
    let harness = signed_in_to(&fake);
    let deadline = Instant::now() + Duration::from_secs(10);
    while shown_rows(&harness) < 1000 && Instant::now() < deadline {
        harness.settle();
    }
    assert_eq!(row_keys(&harness).len(), 1000);
    let mut slowest = Duration::ZERO;

    for pill in [Pill::Status, Pill::Priority, Pill::Assignee, Pill::Epic] {
        harness.send_without_settling(Intent::TogglePill { pill });
        while !toolbar_view(&harness)
            .filters
            .pills
            .iter()
            .any(|view| view.pill == pill && view.list.is_some())
        {
            std::thread::yield_now();
        }
        harness.settle();
        let token = list_of(&harness, pill).values[0].token.clone();
        let started = Instant::now();
        harness.send_without_settling(Intent::ToggleValue { pill, token });
        while !toolbar_view(&harness)
            .filters
            .pills
            .iter()
            .any(|view| view.pill == pill && view.applied)
        {
            std::thread::yield_now();
        }
        slowest = slowest.max(started.elapsed());
        harness.settle();
        harness.send(Intent::ClearFilters);
    }

    let budget = if cfg!(debug_assertions) {
        Duration::from_millis(400)
    } else {
        Duration::from_millis(100)
    };
    assert!(slowest < budget, "{slowest:?}");
}

fn list_of(harness: &CoreHarness, pill: Pill) -> j4m_core::snapshot::PillList {
    toolbar_view(harness)
        .filters
        .pills
        .into_iter()
        .find(|view| view.pill == pill)
        .and_then(|view| view.list)
        .unwrap_or_else(|| panic!("the {pill:?} list is not open"))
}

#[test]
fn every_search_step_tick_and_close_leaves_the_request_log_alone() {
    let (fake, harness) = mixed();
    let before = counts(&fake);

    harness.send(Intent::TogglePill { pill: Pill::Epic });
    harness.send(Intent::SetPillSearch {
        text: "no".to_string(),
    });
    harness.send(Intent::MoveValueHighlight { down: true });
    harness.send(Intent::MoveValueHighlight { down: false });
    harness.send(Intent::ToggleHighlightedValue);
    let token = list_of(&harness, Pill::Epic).values[0].token.clone();
    harness.send(Intent::HighlightValue { token });
    harness.send(Intent::SetPillSearch {
        text: String::new(),
    });
    harness.send(Intent::ClearPill { pill: Pill::Epic });
    harness.send(Intent::ClosePill);

    assert_eq!(counts(&fake), before);
}

fn assert_each_count_is_the_rows_it_shows(harness: &CoreHarness) {
    for pill in [
        Pill::Epic,
        Pill::Label,
        Pill::Assignee,
        Pill::Priority,
        Pill::Status,
    ] {
        harness.send(Intent::TogglePill { pill });
        let values = list_of(harness, pill).values;
        assert!(!values.is_empty(), "{pill:?} lists no value");
        for value in values {
            harness.send(Intent::ToggleValue {
                pill,
                token: value.token.clone(),
            });
            assert_eq!(
                row_keys(harness).len(),
                value.count,
                "{pill:?} {}",
                value.text
            );
            harness.send(Intent::ToggleValue {
                pill,
                token: value.token,
            });
        }
        harness.send(Intent::ClosePill);
    }
}

#[test]
fn each_count_equals_the_rows_ticking_that_value_alone_shows_on_both_projects() {
    let (_fake, harness) = mixed();
    assert_each_count_is_the_rows_it_shows(&harness);

    let fake = FakeJira::mockup_world();
    scenarios::apply(&fake, "value-mix=CASE").unwrap();
    fake.with_world(|world| {
        world.add_issue("CASE1", "Task", "Triage the portal inbox", "To Do", "Low");
    });
    let harness = signed_in_to(&fake);
    select_project(&harness, "CASE1");
    harness.settle();
    assert_each_count_is_the_rows_it_shows(&harness);
}

#[test]
fn a_search_keystroke_on_a_thousand_issues_lands_within_the_core_budget() {
    let fake = jira_with_open_issues("CASE", 1000);
    let harness = signed_in_to(&fake);
    let deadline = Instant::now() + Duration::from_secs(10);
    while shown_rows(&harness) < 1000 && Instant::now() < deadline {
        harness.settle();
    }
    assert_eq!(row_keys(&harness).len(), 1000);
    harness.send_without_settling(Intent::TogglePill { pill: Pill::Epic });
    while !toolbar_view(&harness)
        .filters
        .pills
        .iter()
        .any(|view| view.pill == Pill::Epic && view.list.is_some())
    {
        std::thread::yield_now();
    }
    harness.settle();
    let mut slowest = Duration::ZERO;
    let mut typed = String::new();

    for character in "no ep".chars() {
        typed.push(character);
        let started = Instant::now();
        harness.send_without_settling(Intent::SetPillSearch {
            text: typed.clone(),
        });
        while list_of(&harness, Pill::Epic).search.text != typed {
            std::thread::yield_now();
        }
        slowest = slowest.max(started.elapsed());
        harness.settle();
    }

    assert_eq!(
        list_of(&harness, Pill::Epic)
            .values
            .iter()
            .map(|value| value.text.as_str())
            .collect::<Vec<_>>(),
        ["No epic"]
    );
    assert_eq!(row_keys(&harness).len(), 1000);
    let budget = if cfg!(debug_assertions) {
        Duration::from_millis(400)
    } else {
        Duration::from_millis(100)
    };
    assert!(slowest < budget, "{slowest:?}");
}
