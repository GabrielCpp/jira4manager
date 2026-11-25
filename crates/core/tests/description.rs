#![allow(clippy::unwrap_used)]

mod support;

use adf::DescriptionView;
use j4m_core::snapshot::PaneBody;
use j4m_core::test_support::CoreHarness;
use jira_api::fake::{Call, FakeJira, descriptions, scenarios};
use support::{pane_view, ready_with, requests_of, select};

const SEEDED: [(&str, &str); 4] = [
    ("CASE-1", "supported_only"),
    ("CASE-3", "panel_table_image"),
    ("CASE-4", "unsupported_marks"),
    ("CASE-5", "mixed"),
];

fn seeded() -> CoreHarness {
    let jira = FakeJira::mockup_world();
    for (key, case) in SEEDED {
        scenarios::with_rich_description(&jira, key, descriptions::document(case).unwrap());
    }
    ready_with(jira)
}

fn lock_note(harness: &CoreHarness) -> Option<String> {
    match pane_view(harness).body {
        PaneBody::Shown { description, .. } => description.lock_note,
        other => panic!("expected the loaded pane, got {other:?}"),
    }
}

#[test]
fn the_pane_carries_the_lock_note_of_the_read_it_shows() {
    let harness = seeded();
    let expected = [
        ("CASE-1", None),
        (
            "CASE-3",
            Some("Holds a panel, a table and an image. Edit in the browser."),
        ),
        ("CASE-4", Some("Holds formatting. Edit in the browser.")),
        (
            "CASE-5",
            Some("Holds a panel, formatting and an image. Edit in the browser."),
        ),
    ];
    for (key, note) in expected {
        select(&harness, key);
        assert_eq!(lock_note(&harness).as_deref(), note, "{key}");
        assert!(matches!(
            pane_view(&harness).body,
            PaneBody::Shown { description, .. }
                if matches!(description.view, DescriptionView::Shown(_))
        ));
    }
}

#[test]
fn opening_a_locked_description_reads_the_issue_once_and_writes_nothing() {
    let harness = seeded();
    harness.jira.clear_requests();
    select(&harness, "CASE-3");
    assert_eq!(requests_of(&harness, Call::ReadIssue).len(), 1);
    assert!(
        harness
            .jira
            .requests()
            .iter()
            .all(|request| matches!(request.call, Call::ReadIssue | Call::Transitions)),
        "{:?}",
        harness.jira.requests()
    );
}
