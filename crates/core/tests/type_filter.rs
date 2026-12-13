#![allow(clippy::unwrap_used)]

mod support;

use j4m_core::copy;
use j4m_core::snapshot::ListKind;
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;
use support::large::{answered, view_count};
use support::{
    after_pause, group_views, issues_view, row_keys, shown_group, signed_in_to, tick_type,
    toolbar_view,
};

const MIXED: &str = "CASE";

fn option_names(harness: &j4m_core::test_support::CoreHarness) -> Vec<String> {
    toolbar_view(harness)
        .types
        .options
        .into_iter()
        .map(|option| option.name)
        .collect()
}

fn types_of(harness: &j4m_core::test_support::CoreHarness) -> Vec<String> {
    group_views(harness)
        .into_iter()
        .flat_map(|group| group.rows)
        .filter_map(|row| row.issue_type)
        .collect()
}

#[test]
fn two_ticks_inside_the_pause_send_one_search_naming_both_types() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to(&fake);
    harness.settle();
    let names = option_names(&harness);
    assert!(names.len() >= 2, "{names:?}");
    let before = requests_open(&fake);

    tick_type(&harness, &names[0]);
    tick_type(&harness, &names[1]);
    harness.settle();
    assert_eq!(requests_open(&fake), before);

    after_pause(&harness);
    harness.settle();

    let sent = open_searches_of(&fake, MIXED);
    assert_eq!(sent.len(), before + 1);
    let jql = &sent[before].detail;
    assert_eq!(jql.matches("issuetype in (").count(), 1, "{jql}");
    let ids: Vec<String> = toolbar_view(&harness)
        .types
        .options
        .into_iter()
        .filter(|option| option.ticked)
        .map(|option| option.id)
        .collect();
    assert_eq!(ids.len(), 2);
    for id in ids {
        assert!(jql.contains(&id), "{jql}");
    }
}

#[test]
fn the_answer_narrows_the_rows_to_the_ticked_types_and_clearing_brings_every_issue_back() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to(&fake);
    harness.settle();
    let everything = row_keys(&harness);
    let first = types_of(&harness).into_iter().next().unwrap();

    tick_type(&harness, &first);
    after_pause(&harness);
    answered(&harness);

    assert!(toolbar_view(&harness).types.ticked);
    assert!(types_of(&harness).iter().all(|kind| *kind == first));
    assert!(row_keys(&harness).len() <= everything.len());

    harness.send(j4m_core::Intent::ClearFilters);
    after_pause(&harness);
    answered(&harness);

    assert!(!toolbar_view(&harness).types.ticked);
    assert_eq!(row_keys(&harness), everything);
}

#[test]
fn the_count_reads_filtering_and_the_view_dims_until_the_answer_lands() {
    let fake = FakeJira::mockup_world();
    let harness = signed_in_to(&fake);
    harness.settle();
    let names = option_names(&harness);
    let held = fake.hold(Call::SearchOpen);

    tick_type(&harness, &names[0]);
    after_pause(&harness);

    assert_eq!(view_count(&harness).as_deref(), Some(copy::FILTERING));
    assert!(issues_view(&harness).dimmed);
    held.release();
    answered(&harness);
    assert!(!issues_view(&harness).dimmed);
    assert_ne!(view_count(&harness).as_deref(), Some(copy::FILTERING));
}

#[test]
fn a_filter_answer_lands_the_open_and_done_lists_together() {
    let fake = FakeJira::mockup_world();
    scenario::with_done_issue(&fake, MIXED);
    let harness = signed_in_to(&fake);
    harness.send(j4m_core::Intent::ToggleShowDone);
    harness.settle();
    let before = row_keys(&harness);
    let kinds = types_of(&harness);
    let first = kinds[0].clone();
    let done_before = shown_group(&harness, ListKind::Done).unwrap().rows.len();
    assert!(done_before > 0);
    let open_held = fake.hold(Call::SearchOpen);
    let done_held = fake.hold(Call::Search);

    tick_type(&harness, &first);
    after_pause(&harness);
    open_held.release();
    harness.settle();

    assert_eq!(row_keys(&harness), before);
    assert!(issues_view(&harness).dimmed);

    done_held.release();
    answered(&harness);

    assert!(!issues_view(&harness).dimmed);
    assert!(types_of(&harness).iter().all(|kind| *kind == first));
}

fn requests_open(fake: &FakeJira) -> usize {
    open_searches_of(fake, MIXED).len()
}

fn open_searches_of(fake: &FakeJira, project: &str) -> Vec<jira_api::local_jira::Recorded> {
    support::requests_to(fake, Call::SearchOpen)
        .into_iter()
        .filter(|request| request.target == project)
        .collect()
}
