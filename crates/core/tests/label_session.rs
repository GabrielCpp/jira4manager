#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::Intent;
use j4m_core::test_support::CoreHarness;
use jira_api::local_jira::{Call, FakeJira};
use support::create::dialog;
use support::property::{details, list_labels, open_field, pairs};
use support::{ready_with, select, signed_in_to};

fn open_dialog_labels(harness: &CoreHarness) {
    harness.send(Intent::OpenCreate);
    harness.settle_until(|_| dialog(harness).can_create());
    harness.send(Intent::OpenCreateList {
        id: "labels".to_owned(),
    });
    harness.settle();
}

fn dialog_rows(harness: &CoreHarness) -> Vec<String> {
    dialog(harness)
        .list
        .unwrap()
        .rows
        .into_iter()
        .map(|row| row.label)
        .collect()
}

#[test]
fn one_label_read_serves_the_dialog_and_the_pane_and_a_new_session_reads_again() {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| {
        world.issue_mut("CASE-1").unwrap().labels = vec!["audit".to_owned(), "intake".to_owned()];
    });
    let harness = ready_with(fake);
    harness.jira.clear_requests();

    open_dialog_labels(&harness);
    let all = dialog_rows(&harness);
    assert_eq!(all, ["audit", "intake"]);
    for typed in ["a", "au", "aud"] {
        harness.send(Intent::SetCreateListSearch {
            text: typed.to_owned(),
        });
    }
    harness.send(Intent::CloseCreate);
    select(&harness, "CASE-1");
    open_field(&harness, "Labels");

    assert_eq!(list_labels(&harness), all);
    assert_eq!(details(&harness, Call::Labels), pairs(&[("", "startAt=0")]));

    harness.send(Intent::SignOut);
    harness.sign_in();
    harness.advance(Duration::from_secs(3));
    select(&harness, "CASE-1");
    open_field(&harness, "Labels");

    assert_eq!(
        details(&harness, Call::Labels),
        pairs(&[("", "startAt=0"), ("", "startAt=0")])
    );
}

#[test]
fn a_thousand_and_one_labels_are_read_in_two_pages_before_the_picker_lists_them() {
    let fake = FakeJira::mockup_world();
    let labels: Vec<String> = (0..1001).map(|n| format!("label-{n:04}")).collect();
    fake.with_world(|world| {
        for issue in &mut world.issues {
            issue.labels.clear();
        }
        world
            .issue_mut("CASE-1")
            .unwrap()
            .labels
            .clone_from(&labels);
    });
    let harness = signed_in_to(&fake);
    harness.advance(Duration::from_secs(3));
    harness.jira.clear_requests();

    select(&harness, "CASE-1");
    open_field(&harness, "Labels");

    assert_eq!(
        details(&harness, Call::Labels),
        pairs(&[("", "startAt=0"), ("", "startAt=1000")])
    );
    let listed = list_labels(&harness);
    assert_eq!(listed.len(), 1001);
    assert_eq!(listed.last(), labels.last());
}
