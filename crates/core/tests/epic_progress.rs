#![allow(clippy::unwrap_used)]

use std::collections::HashSet;

use j4m_core::snapshot::{Indicator, ProgressView, ViewKind};
use j4m_core::test_support::epics_open;
use j4m_core::{Intent, copy};
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;
use jira_api::{IssueQuery, JiraError, PortScope};
use support::epics::{
    await_listed, await_progress, await_progress_queries, choose_epic, counted, epic_keys,
    epic_row, epic_rows, progress, progress_failure, refresh, show, sync, toggle_done,
};
use support::{issues_view, main_view, requests_to};

mod support;

fn progress_queries(fake: &FakeJira) -> Vec<String> {
    requests_to(fake, Call::SearchProgress)
        .into_iter()
        .map(|request| request.detail)
        .collect()
}

fn progress_jql(keys: &[String]) -> String {
    IssueQuery::under("CASE", keys, PortScope::Progress).jql()
}

fn keys_named(jql: &str) -> usize {
    let list = jql
        .split_once("parent in (")
        .and_then(|(_, rest)| rest.split_once(')'))
        .map_or("", |(list, _)| list);
    if list.is_empty() {
        usize::from(jql.contains("parent = "))
    } else {
        list.split(", ").count()
    }
}

#[test]
fn an_epic_with_no_children_shows_no_issues() {
    let fake = FakeJira::mockup_world();
    let epics = scenario::epics_in_case(&fake);

    let harness = epics_open(&fake, "CASE");

    assert_eq!(progress(&harness, &epics.childless), ProgressView::NoIssues);
    assert_eq!(progress(&harness, &epics.with_children), counted(1, 1, 3));
}

#[test]
fn a_changed_child_shows_after_a_revisit_and_after_a_refresh() {
    let fake = FakeJira::mockup_world();
    let epics = scenario::epics_in_case(&fake);
    let harness = epics_open(&fake, "CASE");

    scenario::set_status(&fake, &epics.children[0], "Done");
    show(&harness, ViewKind::Issues);
    show(&harness, ViewKind::Epics);
    assert_eq!(progress(&harness, &epics.with_children), counted(2, 1, 3));

    scenario::set_status(&fake, &epics.children[1], "Done");
    refresh(&harness);
    assert_eq!(progress(&harness, &epics.with_children), counted(3, 0, 3));
}

#[test]
fn a_refresh_keeps_the_old_count_until_the_new_one_arrives() {
    let fake = FakeJira::mockup_world();
    let epics = scenario::epics_in_case(&fake);
    let harness = epics_open(&fake, "CASE");
    scenario::set_status(&fake, &epics.children[0], "Done");
    let held = fake.hold(Call::SearchProgress);

    refresh(&harness);

    assert_eq!(progress(&harness, &epics.with_children), counted(1, 1, 3));
    assert_eq!(sync(&harness), Some(Indicator::Refreshing));
    held.release();
    harness.settle();
    assert_eq!(progress(&harness, &epics.with_children), counted(2, 1, 3));
    assert_eq!(sync(&harness), Some(Indicator::Updated));
}

#[test]
fn progress_loads_behind_the_list_and_the_list_still_takes_keys() {
    let fake = FakeJira::mockup_world();
    let epics = scenario::epics_in_case(&fake);
    let held = fake.hold(Call::SearchProgress);

    let harness = epics_open(&fake, "CASE");

    assert!(
        epic_rows(&harness)
            .iter()
            .all(|row| row.progress == ProgressView::Loading)
    );
    harness.send(Intent::HighlightNext);
    assert!(epic_rows(&harness).iter().any(|row| row.selected));
    held.release();
    harness.settle();
    assert_eq!(progress(&harness, &epics.with_children), counted(1, 1, 3));
}

#[test]
fn progress_goes_in_queries_of_a_hundred_epics() {
    let fake = FakeJira::mockup_world();
    let keys = scenario::open_epics(&fake, "CASE", 230);

    let harness = epics_open(&fake, "CASE");
    await_progress_queries(&harness, 3);

    let mut sizes: Vec<usize> = progress_queries(&fake)
        .iter()
        .map(|jql| keys_named(jql))
        .collect();
    sizes.sort_unstable();
    assert_eq!(sizes, [30, 100, 100]);
    for (at, key) in keys.iter().enumerate() {
        let done = usize::from((at + 1) % 2 == 0);
        assert_eq!(progress(&harness, key), counted(done, 0, 1), "{key}");
    }
}

#[test]
fn a_failed_query_fails_only_its_rows_and_try_again_resends_only_it() {
    let fake = FakeJira::mockup_world();
    let _ = scenario::open_epics(&fake, "CASE", 230);
    let probe = epics_open(&fake, "CASE");
    await_listed(&probe, 230);
    let listed = epic_keys(&probe);
    drop(probe);
    fake.clear_requests();
    let second = listed[100..200].to_vec();
    fake.fail_where(
        Call::SearchProgress,
        &progress_jql(&second),
        JiraError::status(500, Vec::new()),
    );

    let harness = epics_open(&fake, "CASE");
    await_progress_queries(&harness, 3);

    for (at, key) in listed.iter().enumerate() {
        let row = epic_row(&harness, key);
        assert_eq!(
            row.progress == ProgressView::Failed,
            (100..200).contains(&at),
            "{key}"
        );
        assert_ne!(row.summary, "");
    }
    assert_eq!(
        progress_failure(&harness).as_deref(),
        Some("Jira answered with 500 Internal Server Error")
    );
    assert_eq!(sync(&harness), Some(Indicator::RefreshFailed));
    fake.clear_requests();
    let held = fake.hold(Call::SearchProgress);

    harness.send(Intent::RetryEpicProgress);

    assert_eq!(progress_queries(&fake), [progress_jql(&second)]);
    assert_eq!(progress(&harness, &second[0]), ProgressView::Loading);
    assert_eq!(progress_failure(&harness), None);
    held.release();
    harness.settle();
    assert!(matches!(
        progress(&harness, &second[0]),
        ProgressView::Counted { .. }
    ));
    assert_eq!(progress_failure(&harness), None);
}

#[test]
fn a_capped_query_reads_each_of_its_epics_alone() {
    let fake = FakeJira::mockup_world();
    let epics = scenario::epics_in_case(&fake);
    let big = scenario::epic_with_children(&fake, "CASE", 1200);

    let harness = epics_open(&fake, "CASE");
    await_progress_queries(&harness, 7);
    await_progress(&harness, &big, |view| {
        matches!(view, ProgressView::Counted { total: 1000, .. })
    });

    let ProgressView::Counted {
        done, total, text, ..
    } = progress(&harness, &big)
    else {
        panic!("expected a count");
    };
    assert_eq!(total, 1000);
    assert_eq!(text, copy::progress_text(done, 1000, true));
    assert!(text.ends_with('+'));
    assert_eq!(
        progress(&harness, &big),
        support::epics::cut_counted(done, 0, 1000)
    );
    assert_eq!(progress(&harness, &epics.with_children), counted(1, 1, 3));
    let single: HashSet<String> = progress_queries(&fake)
        .into_iter()
        .filter(|jql| jql.contains("parent = "))
        .collect();
    assert_eq!(single.len(), 6);
    assert_eq!(progress_failure(&harness), None);
}

#[test]
fn a_thousand_children_with_no_more_to_come_are_counted() {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| world.remove_project_issues("CASE"));
    let only = scenario::epic_with_children(&fake, "CASE", 1000);

    let harness = epics_open(&fake, "CASE");
    await_progress(&harness, &only, |view| *view != ProgressView::Loading);

    assert_eq!(progress(&harness, &only), counted(250, 0, 1000));
}

#[test]
fn a_failed_query_on_a_refresh_keeps_the_old_counts() {
    let fake = FakeJira::mockup_world();
    let epics = scenario::epics_in_case(&fake);
    let harness = epics_open(&fake, "CASE");
    fake.refuse_next(Call::SearchProgress, 500);

    refresh(&harness);

    assert_eq!(progress(&harness, &epics.with_children), counted(1, 1, 3));
    assert_eq!(progress_failure(&harness), None);
    assert_eq!(sync(&harness), Some(Indicator::RefreshFailed));
}

#[test]
fn a_children_read_replaces_the_failed_progress_of_its_epic() {
    let fake = FakeJira::mockup_world();
    let epics = scenario::epics_in_case(&fake);
    fake.refuse_next(Call::SearchProgress, 500);
    let harness = epics_open(&fake, "CASE");
    assert!(progress_failure(&harness).is_some());

    choose_epic(&harness, &epics.with_children);

    assert_eq!(progress(&harness, &epics.with_children), counted(1, 1, 3));
}

#[test]
fn the_open_epics_count_at_once_while_the_done_list_is_still_out() {
    let fake = FakeJira::mockup_world();
    let epics = scenario::epics_in_case(&fake);
    let harness = epics_open(&fake, "CASE");
    toggle_done(&harness);
    scenario::set_status(&fake, &epics.children[0], "Done");
    let held = fake.hold(Call::SearchDoneEpics);
    refresh(&harness);
    assert_eq!(progress(&harness, &epics.with_children), counted(2, 1, 3));

    toggle_done(&harness);
    held.release();
    harness.settle();

    assert_eq!(progress(&harness, &epics.with_children), counted(2, 1, 3));
    assert_eq!(sync(&harness), Some(Indicator::Updated));
}

#[test]
fn a_late_progress_answer_after_a_view_switch_changes_nothing() {
    let fake = FakeJira::mockup_world();
    let _ = scenario::epics_in_case(&fake);
    let held = fake.hold(Call::SearchProgress);
    let harness = epics_open(&fake, "CASE");
    show(&harness, ViewKind::Issues);
    let sent = fake.requests().len();
    let before = issues_view(&harness);

    held.release();
    harness.settle();

    assert_eq!(issues_view(&harness), before);
    assert_eq!(fake.requests().len(), sent);
    assert!(main_view(&harness).epics.is_none());
}

#[test]
fn no_forbidden_call_is_made_and_progress_names_at_most_a_hundred_keys() {
    let fake = FakeJira::mockup_world();
    let _ = scenario::open_epics(&fake, "CASE", 130);
    let harness = epics_open(&fake, "CASE");
    await_progress_queries(&harness, 2);
    toggle_done(&harness);
    let first = epic_keys(&harness)[0].clone();
    choose_epic(&harness, &first);
    refresh(&harness);
    harness.settle_until(|_| sync(&harness) == Some(Indicator::Updated));

    for request in fake.requests() {
        let detail = request.detail.to_lowercase();
        for forbidden in ["epic link", "parent link", "/agile/", "epic/"] {
            assert!(!detail.contains(forbidden), "{}", request.detail);
        }
    }
    for jql in progress_queries(&fake) {
        assert!(keys_named(&jql) <= 100, "{jql}");
    }
}
