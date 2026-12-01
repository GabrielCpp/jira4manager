#![allow(clippy::unwrap_used)]

use std::time::Duration;

use j4m_core::copy;
use j4m_core::snapshot::{ChildrenView, Intent, Pill, ProgressView, ViewKind};
use j4m_core::test_support::{CoreHarness, TEST_TOKEN};
use jira_api::JiraError;
use jira_api::fake::scenarios::{self, RemovalProject, RemovalRecords, parent_of};
use jira_api::fake::{Call, FakeJira, Held, status_400};
use serde_json::Value;
use support::epics::{
    child_keys, child_rows, children, chip_of, choose_epic, counted, epic_parts, epic_rows,
    issues_loaded, open_epic, open_from_issues, progress, refresh, saving_children, show,
    switch_project,
};
use support::property::assert_no_token;
use support::{
    MILLI, assert_toast_clears_at_four_seconds, assert_waits, count, group_views, just_under,
    main_view, message_text, requests_to, toolbar_view,
};

mod support;

const PROJECTS: [&str; 2] = ["CASE", "CASE1"];

fn removal_world() -> (FakeJira, RemovalRecords) {
    let fake = FakeJira::mockup_world();
    let records = scenarios::removal_records(&fake);
    (fake, records)
}

fn records_of(records: RemovalRecords, project: &str) -> RemovalProject {
    if project == "CASE" {
        records.case
    } else {
        records.case1
    }
}

fn full_epic(project: &str) -> (FakeJira, RemovalProject, CoreHarness) {
    let (fake, records) = removal_world();
    let records = records_of(records, project);
    let harness = open_epic(&fake, project, &records.full);
    harness.advance(Duration::from_secs(4));
    (fake, records, harness)
}

fn pair_epic() -> (FakeJira, RemovalProject, CoreHarness) {
    let (fake, records) = removal_world();
    let records = records.case;
    let harness = issues_loaded(&fake, "CASE", &records.pair);
    open_from_issues(&harness, &records.pair);
    (fake, records, harness)
}

fn remove(harness: &CoreHarness, key: &str) {
    harness.send(Intent::RemoveChild {
        key: key.to_owned(),
        keyboard: false,
    });
    harness.settle();
}

fn saving_epics(harness: &CoreHarness) -> Vec<String> {
    epic_rows(harness)
        .into_iter()
        .filter(|row| row.saving)
        .map(|row| row.key)
        .collect()
}

fn saving_issues(harness: &CoreHarness) -> Vec<String> {
    group_views(harness)
        .into_iter()
        .flat_map(|group| group.rows)
        .filter(|row| row.saving)
        .map(|row| row.key)
        .collect()
}

fn await_removals(harness: &CoreHarness) {
    show(harness, ViewKind::Epics);
    harness.settle_until(|_| saving_epics(harness).is_empty());
    harness.settle();
}

fn section_bar(harness: &CoreHarness) -> Option<ProgressView> {
    match children(harness) {
        ChildrenView::Listed { progress, .. } => progress,
        _ => None,
    }
}

fn membership(
    harness: &CoreHarness,
    epic: &str,
) -> (Vec<String>, Option<ProgressView>, ProgressView) {
    (
        child_keys(harness),
        section_bar(harness),
        progress(harness, epic),
    )
}

fn listed_issues(harness: &CoreHarness) -> Vec<String> {
    let mut keys: Vec<String> = group_views(harness)
        .into_iter()
        .flat_map(|group| group.rows)
        .map(|row| row.key)
        .collect();
    keys.sort();
    keys
}

fn tick_epic(harness: &CoreHarness, epic: &str) {
    harness.send(Intent::TogglePill { pill: Pill::Epic });
    harness.settle();
    let token = toolbar_view(harness)
        .filters
        .pills
        .into_iter()
        .filter_map(|pill| pill.list)
        .flat_map(|list| list.values)
        .find(|value| value.label.contains(epic))
        .map(|value| value.token)
        .unwrap();
    harness.send(Intent::ToggleValue {
        pill: Pill::Epic,
        token,
    });
    harness.send(Intent::ClosePill);
    harness.settle();
}

fn refused_toast(key: &str, epic: &str, reason: &str) -> String {
    format!("Couldn't remove {key} from {epic}: {reason} Your change was undone.")
}

fn issues_chip(harness: &CoreHarness, key: &str, epic: &str) -> Option<String> {
    show(harness, ViewKind::Issues);
    harness.settle();
    let chip = chip_of(harness, key);
    open_from_issues(harness, epic);
    chip
}

fn stored_without_membership(fake: &FakeJira, key: &str) -> Value {
    let mut fields = fake
        .with_world(|world| world.read_issue(key, None, None))
        .ok()
        .unwrap()
        .body["fields"]
        .take();
    let held = fields.as_object_mut().unwrap();
    for changed in ["parent", "updated"] {
        held.remove(changed);
    }
    fields
}

#[test]
fn a_removal_sends_one_null_parent_edit_and_one_read_and_confirms() {
    for project in PROJECTS {
        let (fake, records, harness) = full_epic(project);
        let [to_do, doing, ..] = records.full_children.clone();
        assert_eq!(
            progress(&harness, &records.full),
            counted(1, 1, 5),
            "{project}"
        );
        let sent = fake.hold(Call::EditIssue);
        fake.clear_requests();

        remove(&harness, &doing);

        assert!(!child_keys(&harness).contains(&doing), "{project}");
        assert_eq!(section_bar(&harness), Some(counted(1, 0, 4)));
        assert_eq!(progress(&harness, &records.full), counted(1, 0, 4));
        assert_eq!(saving_epics(&harness), std::slice::from_ref(&records.full));
        assert_eq!(saving_children(&harness), Vec::<String>::new());
        assert_eq!(message_text(&harness), None);
        assert_eq!(parent_of(&fake, &doing), Some(records.full.clone()));
        assert!(child_keys(&harness).contains(&to_do));
        sent.release();
        await_removals(&harness);

        assert_eq!(
            message_text(&harness),
            Some(format!("{doing} removed from {}", records.full))
        );
        assert_eq!(parent_of(&fake, &doing), None);
        assert!(!child_keys(&harness).contains(&doing));
        assert_eq!(progress(&harness, &records.full), counted(1, 0, 4));
        let edits = requests_to(&fake, Call::EditIssue);
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].target, doing);
        assert_eq!(edits[0].detail, r#"{"fields":{"parent":null}}"#);
        let reads = requests_to(&fake, Call::ReadContent);
        assert_eq!(reads.len(), 1);
        assert_eq!(reads[0].target, doing);
        assert_eq!(reads[0].detail, "parent");
        for call in [
            Call::SearchChildren,
            Call::SearchProgress,
            Call::ReadIssue,
            Call::ReadRow,
            Call::CreateFields,
        ] {
            assert_eq!(count(&harness, call), 0, "{project} {call:?}");
        }
        assert_toast_clears_at_four_seconds(&harness);
    }
}

#[test]
fn the_issues_row_loses_its_chip_at_the_click_and_stays_so_after_a_relaunch() {
    let (fake, records, harness) = pair_epic();
    let [gone, stays] = records.pair_children.clone();
    assert_eq!(
        issues_chip(&harness, &gone, &records.pair),
        Some(records.pair.clone())
    );
    let sent = fake.hold(Call::EditIssue);

    remove(&harness, &gone);
    let reload = fake.hold(Call::Search);
    show(&harness, ViewKind::Issues);
    harness.settle();

    assert_eq!(chip_of(&harness, &gone), None);
    assert_eq!(chip_of(&harness, &stays), Some(records.pair.clone()));
    assert_eq!(saving_issues(&harness), std::slice::from_ref(&gone));
    sent.release();
    harness.settle_until(|_| saving_issues(&harness).is_empty());
    assert_eq!(chip_of(&harness, &gone), None);
    reload.release();
    harness.settle();
    assert_eq!(chip_of(&harness, &gone), None);
    tick_epic(&harness, &records.pair);
    assert_eq!(listed_issues(&harness), std::slice::from_ref(&stays));

    let relaunched = harness.relaunch();
    relaunched.settle();
    open_from_issues(&relaunched, &records.pair);
    assert_eq!(child_keys(&relaunched), std::slice::from_ref(&stays));
    assert_eq!(progress(&relaunched, &records.pair), counted(0, 0, 1));
    assert_eq!(parent_of(&fake, &gone), None);
}

#[test]
fn a_filter_on_the_epic_drops_the_issue_at_the_click_and_takes_it_back_on_a_refusal() {
    let (fake, records, harness) = pair_epic();
    let [gone, stays] = records.pair_children.clone();
    show(&harness, ViewKind::Issues);
    harness.settle();
    tick_epic(&harness, &records.pair);
    open_from_issues(&harness, &records.pair);
    let sent = fake.hold(Call::EditIssue);
    fake.refuse_next_on(Call::EditIssue, &gone, 500);

    remove(&harness, &gone);
    show(&harness, ViewKind::Issues);
    harness.settle();

    assert_eq!(listed_issues(&harness), std::slice::from_ref(&stays));
    sent.release();
    harness.settle_until(|_| listed_issues(&harness).len() == 2);
}

#[test]
fn a_refused_clear_restores_the_row_counts_and_chip_and_allows_the_next_one() {
    for project in PROJECTS {
        for status in [403, 404, 500] {
            let (fake, records) = removal_world();
            let records = records_of(records, project);
            let harness = issues_loaded(&fake, project, &records.full);
            open_from_issues(&harness, &records.full);
            let [_, doing, shipped, ..] = records.full_children.clone();
            let before = membership(&harness, &records.full);
            fake.refuse_next_on(Call::EditIssue, &doing, status);
            fake.clear_requests();

            remove(&harness, &doing);
            await_removals(&harness);

            assert_eq!(
                message_text(&harness),
                Some(refused_toast(
                    &doing,
                    &records.full,
                    &format!("The fake refused this call with {status}.")
                )),
                "{project} {status}"
            );
            assert_eq!(membership(&harness, &records.full), before);
            assert_eq!(parent_of(&fake, &doing), Some(records.full.clone()));
            assert_eq!(count(&harness, Call::EditIssue), 1);
            for call in [
                Call::ReadContent,
                Call::SearchChildren,
                Call::SearchProgress,
            ] {
                assert_eq!(count(&harness, call), 0, "{project} {status} {call:?}");
            }
            assert_eq!(
                issues_chip(&harness, &doing, &records.full),
                Some(records.full.clone())
            );

            remove(&harness, &shipped);
            remove(&harness, &doing);
            await_removals(&harness);
            assert_eq!(parent_of(&fake, &doing), None);
            assert_eq!(parent_of(&fake, &shipped), None);
        }
    }
}

#[test]
fn jiras_own_words_make_the_refusal_toast() {
    let echo = format!("Rejected {TEST_TOKEN}");
    for (error, reason) in [
        (
            status_400(&[], &[("parent", "The parent cannot be cleared.")]),
            "parent: The parent cannot be cleared.".to_owned(),
        ),
        (
            status_400(&["Workflow forbids this."], &[("parent", "Second.")]),
            "Workflow forbids this.".to_owned(),
        ),
        (
            JiraError::status(500, Vec::new()),
            "Jira answered 500.".to_owned(),
        ),
        (JiraError::Unreachable, "no response from Jira.".to_owned()),
        (
            status_400(&[echo.as_str()], &[]),
            format!("Rejected {}.", copy::TOKEN_HIDDEN),
        ),
    ] {
        let (fake, records, harness) = full_epic("CASE");
        let key = records.full_children[0].clone();
        let before = membership(&harness, &records.full);
        fake.fail_next(Call::EditIssue, error);

        remove(&harness, &key);
        await_removals(&harness);

        assert_eq!(
            message_text(&harness),
            Some(refused_toast(&key, &records.full, &reason))
        );
        assert_eq!(membership(&harness, &records.full), before);
        assert_no_token(&harness);
    }
}

#[test]
fn a_deleted_issue_reads_jiras_404_message() {
    let (fake, records, harness) = full_epic("CASE");
    let key = records.full_children[0].clone();
    scenarios::forget_issue(&fake, &key);

    remove(&harness, &key);
    await_removals(&harness);

    assert_eq!(
        message_text(&harness),
        Some(refused_toast(
            &key,
            &records.full,
            "Issue does not exist or you do not have permission to see it."
        ))
    );
    assert!(child_keys(&harness).contains(&key));
}

#[test]
fn a_204_that_keeps_the_parent_puts_the_child_back_and_says_so() {
    for project in PROJECTS {
        let (fake, records) = removal_world();
        let records = records_of(records, project);
        let harness = issues_loaded(&fake, project, &records.full);
        open_from_issues(&harness, &records.full);
        let key = records.full_children[1].clone();
        let before = membership(&harness, &records.full);
        fake.ignore_next_on(Call::EditIssue, &key);
        fake.clear_requests();

        remove(&harness, &key);
        await_removals(&harness);

        assert_eq!(
            message_text(&harness),
            Some(refused_toast(
                &key,
                &records.full,
                "Jira accepted the removal but still holds the issue in the epic."
            )),
            "{project}"
        );
        assert_eq!(membership(&harness, &records.full), before);
        assert_eq!(count(&harness, Call::EditIssue), 1);
        assert_eq!(count(&harness, Call::ReadContent), 1);
        assert_eq!(
            issues_chip(&harness, &key, &records.full),
            Some(records.full.clone())
        );
    }
}

#[test]
fn a_failed_read_keeps_the_child_out_until_refresh_shows_what_jira_holds() {
    for (kept, error, reason) in [
        (
            false,
            JiraError::status(500, Vec::new()),
            "Jira answered 500.",
        ),
        (true, JiraError::Unreachable, "no response from Jira."),
    ] {
        let (fake, records) = removal_world();
        let records = records.case;
        let harness = issues_loaded(&fake, "CASE", &records.full);
        open_from_issues(&harness, &records.full);
        let key = records.full_children[0].clone();
        if kept {
            fake.ignore_next_on(Call::EditIssue, &key);
        }
        fake.fail_next(Call::ReadContent, error);

        remove(&harness, &key);
        await_removals(&harness);

        assert_eq!(
            message_text(&harness),
            Some(format!(
                "{key} removed from {}, but Jira did not confirm it: {reason} Refresh to check.",
                records.full
            ))
        );
        assert!(!child_keys(&harness).contains(&key));
        assert_eq!(progress(&harness, &records.full), counted(1, 1, 4));
        let reload = fake.hold(Call::Search);
        show(&harness, ViewKind::Issues);
        harness.settle();
        assert_eq!(chip_of(&harness, &key), None);
        reload.release();
        harness.settle();
        assert_eq!(chip_of(&harness, &key).is_some(), kept);
        open_from_issues(&harness, &records.full);

        refresh(&harness);
        harness.settle();
        assert_eq!(child_keys(&harness).contains(&key), kept);
        let total = 4 + usize::from(kept);
        assert_eq!(progress(&harness, &records.full), counted(1, 1, total));
    }
}

#[test]
fn no_answer_in_thirty_seconds_refuses_the_clear_and_leaves_a_read_unconfirmed() {
    for held in [Call::EditIssue, Call::ReadContent] {
        let (fake, records, harness) = full_epic("CASE");
        let key = records.full_children[0].clone();
        let _held = fake.hold(held);
        remove(&harness, &key);

        harness.advance(just_under(Duration::from_secs(30)));
        assert_eq!(saving_epics(&harness), std::slice::from_ref(&records.full));
        harness.advance(Duration::from_secs(1));
        await_removals(&harness);

        let clear_unanswered = held == Call::EditIssue;
        let expected = if clear_unanswered {
            refused_toast(&key, &records.full, "no response from Jira.")
        } else {
            format!(
                "{key} removed from {}, but Jira did not confirm it: no response from Jira. \
                 Refresh to check.",
                records.full
            )
        };
        assert_eq!(message_text(&harness), Some(expected));
        assert_eq!(child_keys(&harness).contains(&key), clear_unanswered);
    }
}

#[test]
fn a_429_clear_repeats_keeping_the_mark_and_then_confirms_or_refuses() {
    let (fake, records, harness) = full_epic("CASE");
    let key = records.full_children[0].clone();
    fake.fail_next(Call::EditIssue, JiraError::rate_limited(Some(1)));
    fake.clear_requests();

    remove(&harness, &key);
    assert_waits(&harness, Call::EditIssue, 1, 1, |harness| {
        assert_eq!(saving_epics(harness).len(), 1);
        assert_eq!(message_text(harness), None);
    });
    await_removals(&harness);

    assert_eq!(count(&harness, Call::EditIssue), 2);
    assert_eq!(parent_of(&fake, &key), None);
    assert_eq!(
        message_text(&harness),
        Some(format!("{key} removed from {}", records.full))
    );

    let (fake, records, harness) = full_epic("CASE");
    let key = records.full_children[0].clone();
    let before = membership(&harness, &records.full);
    for _ in 0..4 {
        fake.fail_next(Call::EditIssue, JiraError::rate_limited(Some(1)));
    }
    fake.clear_requests();
    remove(&harness, &key);
    for (sent, seconds) in [(1, 1), (2, 2), (3, 4)] {
        assert_waits(&harness, Call::EditIssue, seconds, sent, |harness| {
            assert_eq!(saving_epics(harness).len(), 1);
        });
    }
    await_removals(&harness);

    assert_eq!(count(&harness, Call::EditIssue), 4);
    assert_eq!(
        message_text(&harness),
        Some(refused_toast(&key, &records.full, "Jira answered 429."))
    );
    assert_eq!(membership(&harness, &records.full), before);
    assert_eq!(count(&harness, Call::ReadContent), 0);
}

#[test]
fn two_removals_end_each_on_its_own_in_either_order() {
    for refused_first in [true, false] {
        let (fake, records, harness) = pair_epic();
        let [refused, confirmed] = records.pair_children.clone();
        let hold_refused = fake.hold_on(Call::EditIssue, &refused);
        let hold_confirmed = fake.hold_on(Call::EditIssue, &confirmed);
        fake.refuse_next_on(Call::EditIssue, &refused, 500);

        remove(&harness, &refused);
        remove(&harness, &confirmed);

        assert_eq!(
            children(&harness),
            ChildrenView::Empty(copy::NO_CHILDREN.to_owned())
        );
        assert_eq!(progress(&harness, &records.pair), ProgressView::NoIssues);
        let (first, second) = if refused_first {
            (hold_refused, hold_confirmed)
        } else {
            (hold_confirmed, hold_refused)
        };
        first.release();
        harness.settle_until(|_| message_text(&harness).is_some());
        harness.settle();
        assert_eq!(saving_epics(&harness), std::slice::from_ref(&records.pair));
        harness.advance(Duration::from_secs(2));
        second.release();
        await_removals(&harness);

        assert_eq!(child_keys(&harness), std::slice::from_ref(&refused));
        assert_eq!(section_bar(&harness), Some(counted(0, 0, 1)));
        assert_eq!(progress(&harness, &records.pair), counted(0, 0, 1));
        assert_eq!(
            issues_chip(&harness, &refused, &records.pair),
            Some(records.pair.clone())
        );
        assert_eq!(issues_chip(&harness, &confirmed, &records.pair), None);
        assert_eq!(
            message_text(&harness),
            Some(refused_toast(
                &refused,
                &records.pair,
                "The fake refused this call with 500."
            )),
            "{refused_first}"
        );
        let left = if refused_first { 2 } else { 4 };
        harness.advance(just_under(Duration::from_secs(left)));
        assert!(message_text(&harness).is_some(), "{refused_first}");
        harness.advance(MILLI);
        assert_eq!(message_text(&harness), None, "{refused_first}");
    }
}

#[test]
fn the_only_child_empties_its_epic_and_a_refusal_brings_it_back() {
    let (fake, records) = removal_world();
    let records = records.case;
    let harness = open_epic(&fake, "CASE", &records.single);
    let only = records.single_child.clone();
    let before = membership(&harness, &records.single);
    let sent = fake.hold(Call::EditIssue);
    fake.refuse_next_on(Call::EditIssue, &only, 500);

    remove(&harness, &only);

    assert_eq!(
        children(&harness),
        ChildrenView::Empty(copy::NO_CHILDREN.to_owned())
    );
    assert_eq!(progress(&harness, &records.single), ProgressView::NoIssues);
    assert!(epic_parts(&harness).child_actions);
    sent.release();
    await_removals(&harness);
    assert_eq!(membership(&harness, &records.single), before);

    remove(&harness, &only);
    await_removals(&harness);
    assert_eq!(
        children(&harness),
        ChildrenView::Empty(copy::NO_CHILDREN.to_owned())
    );
    assert_eq!(progress(&harness, &records.single), ProgressView::NoIssues);
}

#[test]
fn an_over_cap_epic_loses_and_regains_a_row_without_ever_showing_a_count() {
    let fake = FakeJira::mockup_world();
    let epic = scenarios::epic_with_children(&fake, "CASE", 1200);
    let harness = open_epic(&fake, "CASE", &epic);
    harness.settle_until(|_| matches!(children(&harness), ChildrenView::Listed { .. }));
    harness.settle();
    let before = membership(&harness, &epic);
    let key = child_keys(&harness)[0].clone();
    let sent = fake.hold(Call::EditIssue);
    fake.refuse_next_on(Call::EditIssue, &key, 500);

    remove(&harness, &key);

    assert_eq!(child_rows(&harness).len(), 999);
    assert_eq!(section_bar(&harness), None);
    assert_eq!(progress(&harness, &epic), ProgressView::CountUnavailable);
    assert!(matches!(
        children(&harness),
        ChildrenView::Listed { notice: Some(notice), .. } if notice == copy::CHILDREN_CAP_NOTICE
    ));
    sent.release();
    await_removals(&harness);
    assert_eq!(membership(&harness, &epic), before);
}

fn removing_from_the_issues_pane(
    records: &RemovalProject,
    fake: &FakeJira,
    key: &str,
) -> CoreHarness {
    let harness = issues_loaded(fake, "CASE", &records.full);
    harness.send(Intent::OpenRowEpic {
        row: key.to_owned(),
        epic: records.full.clone(),
    });
    harness.settle();
    remove(&harness, key);
    harness
}

#[test]
fn a_loading_epic_row_waits_for_its_progress_answer_which_leaves_out_the_removed_child() {
    for refused in [false, true] {
        let (fake, records) = removal_world();
        let records = records.case;
        let key = records.full_children[1].clone();
        let sent = fake.hold(Call::EditIssue);
        let counting = fake.hold(Call::SearchProgress);
        if refused {
            fake.refuse_next_on(Call::EditIssue, &key, 500);
        }
        let harness = removing_from_the_issues_pane(&records, &fake, &key);
        show(&harness, ViewKind::Epics);
        harness.settle();
        assert_eq!(progress(&harness, &records.full), ProgressView::Loading);
        if refused {
            sent.release();
            await_removals(&harness);
            assert_eq!(progress(&harness, &records.full), ProgressView::Loading);
            counting.release();
        } else {
            counting.release();
            harness.settle_until(|_| progress(&harness, &records.full) != ProgressView::Loading);
            assert_eq!(progress(&harness, &records.full), counted(1, 0, 4));
            sent.release();
        }
        await_removals(&harness);
        harness.settle_until(|_| progress(&harness, &records.full) != ProgressView::Loading);

        let expected = if refused {
            counted(1, 1, 5)
        } else {
            counted(1, 0, 4)
        };
        assert_eq!(progress(&harness, &records.full), expected, "{refused}");
    }
}

#[test]
fn an_unavailable_epic_row_stays_so_after_a_removal_ends_and_its_retry_counts_right() {
    for refused in [false, true] {
        let (fake, records) = removal_world();
        let records = records.case;
        let key = records.full_children[1].clone();
        let sent = fake.hold(Call::EditIssue);
        if refused {
            fake.refuse_next_on(Call::EditIssue, &key, 500);
        }
        let harness = removing_from_the_issues_pane(&records, &fake, &key);
        fake.refuse_next(Call::SearchProgress, 500);
        show(&harness, ViewKind::Epics);
        harness.settle();
        assert_eq!(progress(&harness, &records.full), ProgressView::Failed);

        sent.release();
        await_removals(&harness);
        assert_eq!(progress(&harness, &records.full), ProgressView::Failed);
        harness.send(Intent::RetryEpicProgress);
        harness.settle();

        let expected = if refused {
            counted(1, 1, 5)
        } else {
            counted(1, 0, 4)
        };
        assert_eq!(progress(&harness, &records.full), expected, "{refused}");
    }
}

fn removing_under_an_unavailable_row(
    records: &RemovalProject,
    fake: &FakeJira,
    key: &str,
) -> CoreHarness {
    let harness = removing_from_the_issues_pane(records, fake, key);
    fake.refuse_next(Call::SearchProgress, 500);
    show(&harness, ViewKind::Epics);
    harness.settle();
    assert_eq!(progress(&harness, &records.full), ProgressView::Failed);
    harness
}

#[test]
fn a_retry_while_a_removal_saves_counts_the_epic_without_the_child() {
    for refused in [false, true] {
        let (fake, records) = removal_world();
        let records = records.case;
        let key = records.full_children[1].clone();
        let sent = fake.hold(Call::EditIssue);
        if refused {
            fake.refuse_next_on(Call::EditIssue, &key, 500);
        }
        let harness = removing_under_an_unavailable_row(&records, &fake, &key);

        harness.send(Intent::RetryEpicProgress);
        harness.settle();

        assert_eq!(progress(&harness, &records.full), counted(1, 0, 4));
        sent.release();
        await_removals(&harness);
        let expected = if refused {
            counted(1, 1, 5)
        } else {
            counted(1, 0, 4)
        };
        assert_eq!(progress(&harness, &records.full), expected, "{refused}");
    }
}

#[test]
fn an_epic_opened_from_an_unavailable_row_counts_its_own_children() {
    let (fake, records) = removal_world();
    let records = records.case;
    let key = records.full_children[1].clone();
    let _sent = fake.hold(Call::EditIssue);
    let harness = removing_under_an_unavailable_row(&records, &fake, &key);

    choose_epic(&harness, &records.full);
    harness.settle();

    assert!(!child_keys(&harness).contains(&key));
    assert_eq!(section_bar(&harness), Some(counted(1, 0, 4)));
}

#[derive(Debug, Clone, Copy)]
enum Ending {
    Confirmed,
    Refused,
    RateLimitedOnce,
    RateLimitedOut,
    ClearUnanswered,
    ReadUnanswered,
    ReadFailed,
    ParentKept,
}

const ENDINGS: [Ending; 8] = [
    Ending::Confirmed,
    Ending::Refused,
    Ending::RateLimitedOnce,
    Ending::RateLimitedOut,
    Ending::ClearUnanswered,
    Ending::ReadUnanswered,
    Ending::ReadFailed,
    Ending::ParentKept,
];

impl Ending {
    fn arrange(self, fake: &FakeJira, key: &str) -> Option<Held> {
        match self {
            Self::Refused => fake.refuse_next_on(Call::EditIssue, key, 500),
            Self::RateLimitedOnce => rate_limit(fake, 1),
            Self::RateLimitedOut => rate_limit(fake, 4),
            Self::ReadFailed => fake.refuse_next(Call::ReadContent, 500),
            Self::ParentKept => fake.ignore_next_on(Call::EditIssue, key),
            Self::Confirmed | Self::ClearUnanswered | Self::ReadUnanswered => {}
        }
        match self {
            Self::RateLimitedOnce | Self::RateLimitedOut => None,
            Self::ReadUnanswered => Some(fake.hold(Call::ReadContent)),
            _ => Some(fake.hold(Call::EditIssue)),
        }
    }

    fn run(self, harness: &CoreHarness, held: Option<Held>, still_saving: impl Fn(&CoreHarness)) {
        let waits: &[u64] = match self {
            Self::RateLimitedOnce => &[1],
            Self::RateLimitedOut => &[1, 2, 4],
            _ => &[],
        };
        for (sent, seconds) in (1..).zip(waits) {
            assert_waits(harness, Call::EditIssue, *seconds, sent, &still_saving);
        }
        match self {
            Self::ClearUnanswered | Self::ReadUnanswered => {
                harness.advance(just_under(Duration::from_secs(30)));
                still_saving(harness);
                harness.advance(Duration::from_secs(1));
            }
            _ => drop(held.map(Held::release)),
        }
    }

    fn restores(self) -> bool {
        matches!(
            self,
            Self::Refused | Self::RateLimitedOut | Self::ClearUnanswered | Self::ParentKept
        )
    }
}

fn rate_limit(fake: &FakeJira, times: usize) {
    for _ in 0..times {
        fake.fail_next(Call::EditIssue, JiraError::rate_limited(Some(1)));
    }
}

#[test]
fn the_issues_row_keeps_its_mark_through_every_wait_and_clears_it_on_every_ending() {
    for ending in ENDINGS {
        let (fake, records) = removal_world();
        let records = records.case;
        let harness = issues_loaded(&fake, "CASE", &records.full);
        open_from_issues(&harness, &records.full);
        let key = records.full_children[0].clone();
        let held = ending.arrange(&fake, &key);
        fake.clear_requests();
        remove(&harness, &key);
        let reload = fake.hold(Call::Search);
        show(&harness, ViewKind::Issues);
        harness.settle();
        let still_saving = |harness: &CoreHarness| {
            assert_eq!(
                saving_issues(harness),
                std::slice::from_ref(&key),
                "{ending:?}"
            );
            assert_eq!(chip_of(harness, &key), None, "{ending:?}");
        };
        still_saving(&harness);

        ending.run(&harness, held, still_saving);
        harness.settle_until(|_| saving_issues(&harness).is_empty());
        harness.settle();

        let chip = ending.restores().then(|| records.full.clone());
        assert_eq!(chip_of(&harness, &key), chip, "{ending:?}");
        drop(reload);
        show(&harness, ViewKind::Epics);
        harness.settle();
        assert_eq!(saving_epics(&harness), Vec::<String>::new(), "{ending:?}");
    }
}

#[test]
fn a_late_answer_lands_on_its_own_epic_after_the_manager_left() {
    for refused in [false, true] {
        let (fake, records) = removal_world();
        let (case, case1) = (records.case, records.case1);
        let harness = open_epic(&fake, "CASE", &case.full);
        let key = case.full_children[0].clone();
        let sent = fake.hold(Call::EditIssue);
        if refused {
            fake.refuse_next_on(Call::EditIssue, &key, 500);
        }
        remove(&harness, &key);
        switch_project(&harness, "CASE1", &case1.pair);
        let shown = membership(&harness, &case1.pair);

        sent.release();
        harness.settle_until(|_| message_text(&harness).is_some());
        harness.settle();

        assert_eq!(membership(&harness, &case1.pair), shown, "{refused}");
        let text = message_text(&harness).unwrap();
        assert!(text.contains(&key) && text.contains(&case.full), "{text}");
        switch_project(&harness, "CASE", &case.full);
        assert_eq!(child_keys(&harness).contains(&key), refused);
        let total = 4 + usize::from(refused);
        assert_eq!(progress(&harness, &case.full), counted(1, 1, total));
        assert_eq!(saving_epics(&harness), Vec::<String>::new());
    }
}

type Leave = fn(&CoreHarness, &RemovalRecords);

#[test]
fn a_late_answer_shows_its_toast_wherever_the_manager_went() {
    let places: [(&str, Leave); 4] = [
        ("another epic", |harness, records| {
            choose_epic(harness, &records.case.pair);
        }),
        ("the Issues view", |harness, _| {
            show(harness, ViewKind::Issues);
        }),
        ("a closed pane", |harness, _| {
            harness.send(Intent::ClosePane);
        }),
        ("another project", |harness, records| {
            switch_project(harness, "CASE1", &records.case1.pair);
        }),
    ];
    for (place, leave) in places {
        for refused in [false, true] {
            let (fake, records) = removal_world();
            let full = records.case.full.clone();
            let harness = open_epic(&fake, "CASE", &full);
            harness.advance(Duration::from_secs(4));
            let key = records.case.full_children[0].clone();
            let sent = fake.hold(Call::EditIssue);
            if refused {
                fake.refuse_next_on(Call::EditIssue, &key, 500);
            }
            remove(&harness, &key);
            leave(&harness, &records);
            harness.settle();
            let looked_at = shown_place(&harness);

            sent.release();
            harness.settle_until(|_| message_text(&harness).is_some());
            harness.settle();

            let expected = if refused {
                refused_toast(&key, &full, "The fake refused this call with 500.")
            } else {
                format!("{key} removed from {full}")
            };
            assert_eq!(message_text(&harness), Some(expected), "{place} {refused}");
            assert_eq!(shown_place(&harness), looked_at, "{place} {refused}");
        }
    }
}

fn shown_place(harness: &CoreHarness) -> (bool, bool, Option<String>) {
    let main = main_view(harness);
    (
        main.issues.is_some(),
        main.epics.is_some(),
        main.pane.map(|pane| pane.key),
    )
}

#[test]
fn a_removal_changes_nothing_but_the_parent_of_the_child() {
    for project in PROJECTS {
        let (fake, records, harness) = full_epic(project);
        let key = records.full_children[1].clone();
        let before = (
            stored_without_membership(&fake, &key),
            stored_without_membership(&fake, &records.full),
        );

        remove(&harness, &key);
        await_removals(&harness);

        assert_eq!(parent_of(&fake, &key), None);
        assert_eq!(
            (
                stored_without_membership(&fake, &key),
                stored_without_membership(&fake, &records.full),
            ),
            before,
            "{project}"
        );
    }
}
