#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::Intent;
use j4m_core::snapshot::{PaneBody, Reading};
use j4m_core::test_support::CoreHarness;
use support::{pane_view, properties, select, select_project, signed_in};

fn open_case1_pane() -> CoreHarness {
    let harness = signed_in();
    harness.advance(Duration::from_secs(3));
    select_project(&harness, "CASE1");
    harness.settle();
    select(&harness, "CASE1-1");
    harness
}

fn row_names(harness: &CoreHarness) -> Vec<String> {
    properties(harness)
        .rows
        .into_iter()
        .map(|row| row.name)
        .collect()
}

fn paragraph_names(harness: &CoreHarness) -> Vec<String> {
    let PaneBody::Shown { paragraphs, .. } = pane_view(harness).body else {
        panic!("expected the loaded pane");
    };
    paragraphs.into_iter().map(|content| content.name).collect()
}

#[test]
fn the_case1_pane_lists_reporter_with_its_value_and_counts_the_empty_fields_behind_the_line() {
    let harness = open_case1_pane();

    let closed = properties(&harness);
    let reporter = closed
        .rows
        .iter()
        .find(|row| row.name == "Reporter")
        .unwrap();
    assert_eq!(reporter.value, Reading::Text("Ana Ruiz".to_owned()));
    assert_eq!(
        row_names(&harness),
        ["Status", "Assignee", "Epic", "Labels", "Reporter"]
    );
    assert_eq!(closed.line.unwrap().text, "6 empty fields");
    assert_eq!(paragraph_names(&harness), Vec::<String>::new());

    harness.send(Intent::ToggleEmptyFields);

    let empty = [
        "Designer",
        "Story point estimate",
        "Due date",
        "Team",
        "Flagged",
    ];
    let names = row_names(&harness);
    assert_eq!(
        names[..5],
        ["Status", "Assignee", "Epic", "Labels", "Reporter"]
    );
    assert_eq!(names[5..], empty);
    let environment = paragraph_names(&harness);
    assert_eq!(environment, ["Environment"]);
    assert_eq!(empty.len() + environment.len(), 6);
    for left_out in [
        "Attachment",
        "Linked Issues",
        "Comment",
        "Restrict to",
        "Rank",
        "Priority",
    ] {
        assert!(!names.iter().any(|name| name == left_out), "{left_out}");
    }
}
