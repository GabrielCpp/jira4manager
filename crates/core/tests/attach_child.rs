#![allow(clippy::unwrap_used)]

use std::time::Duration;

use j4m_core::copy;
use j4m_core::snapshot::{ChildrenView, Intent, ListView, ProgressView, ViewKind};
use j4m_core::test_support::{CoreHarness, TEST_TOKEN, epics_open, project_open};
use jira_api::fake::scenarios::{self, AttachProject, AttachRecords, parent_of};
use jira_api::fake::{Call, FakeJira};
use jira_api::{IssueType, JiraError};
use support::epics::{
    child_rows, children, choose_epic, counted, epic_parts, open_epic, progress, refresh, show,
};
use support::property::assert_no_token;
use support::{
    assert_waits, count, group_views, just_under, message_text, requests_to, shown_rows,
};

mod support;

fn attach_world() -> (FakeJira, AttachRecords) {
    let fake = FakeJira::mockup_world();
    let records = scenarios::attach_records(&fake);
    (fake, records)
}

fn first_of_case() -> (FakeJira, AttachProject, CoreHarness) {
    let (fake, records) = attach_world();
    let harness = open_epic(&fake, "CASE", &records.case.first);
    (fake, records.case, harness)
}

fn picker(harness: &CoreHarness) -> Option<ListView> {
    epic_parts(harness).picker.map(|view| *view)
}

fn offered(harness: &CoreHarness) -> Vec<String> {
    picker(harness)
        .map(|view| view.rows.into_iter().map(|row| row.token).collect())
        .unwrap_or_default()
}

fn add_existing(harness: &CoreHarness) {
    harness.send(Intent::OpenAttachPicker);
    harness.settle_until(|_| picker(harness).is_some_and(|view| !view.loading));
}

fn choose(harness: &CoreHarness, key: &str) {
    harness.send(Intent::ChooseAttachRow {
        token: key.to_owned(),
    });
}

fn attach(harness: &CoreHarness, key: &str) {
    add_existing(harness);
    choose(harness, key);
    harness.settle();
}

fn switch_project(harness: &CoreHarness, project: &str, epic: &str) {
    harness.send(Intent::SelectProject {
        key: project.to_owned(),
    });
    harness.settle();
    choose_epic(harness, epic);
    harness.settle();
}

fn child_keys(harness: &CoreHarness) -> Vec<String> {
    match children(harness) {
        ChildrenView::Listed { rows, .. } => rows.into_iter().map(|row| row.key).collect(),
        _ => Vec::new(),
    }
}

fn saving(harness: &CoreHarness) -> Vec<String> {
    child_rows(harness)
        .into_iter()
        .filter(|row| row.saving)
        .map(|row| row.key)
        .collect()
}

fn chip_of(harness: &CoreHarness, key: &str) -> Option<String> {
    group_views(harness)
        .into_iter()
        .flat_map(|group| group.rows)
        .find(|row| row.key == key)
        .unwrap()
        .epic
        .map(|chip| chip.key)
}

fn number(key: &str) -> u32 {
    key.rsplit_once('-').unwrap().1.parse().unwrap()
}

fn expected_candidates(records: &AttachProject) -> (Vec<String>, Vec<String>) {
    let mut loose: Vec<String> = records.loose.to_vec();
    loose.push(records.unknown_category.clone());
    loose.push(records.missing_category.clone());
    loose.sort_by_key(|key| number(key));
    let mut elsewhere = records.second_children.to_vec();
    elsewhere.sort_by_key(|key| number(key));
    (loose, elsewhere)
}

#[test]
fn the_picker_lists_the_open_standard_issues_of_the_project_outside_the_epic() {
    for project in ["CASE", "CASE1"] {
        let (fake, records) = attach_world();
        let records = if project == "CASE" {
            records.case
        } else {
            records.case1
        };
        let harness = open_epic(&fake, project, &records.first);

        add_existing(&harness);

        let listed = offered(&harness);
        let (loose, elsewhere) = expected_candidates(&records);
        for key in loose.iter().chain(&elsewhere) {
            assert!(listed.contains(key), "{project} {key}");
        }
        for key in records.first_children.iter().chain([
            &records.first,
            &records.empty,
            &records.second,
            &records.done_loose,
            &records.subtask,
        ]) {
            assert!(!listed.contains(key), "{project} {key}");
        }
        assert!(
            listed
                .iter()
                .all(|key| key.starts_with(&format!("{project}-")))
        );
        let rows = picker(&harness).unwrap().rows;
        let groups: Vec<bool> = rows
            .iter()
            .map(|row| row.group.as_ref().unwrap().id == "elsewhere")
            .collect();
        assert!(groups.is_sorted(), "{project}");
        for elsewhere_group in [false, true] {
            let numbers: Vec<u32> = rows
                .iter()
                .zip(&groups)
                .filter(|(_, group)| **group == elsewhere_group)
                .map(|(row, _)| number(&row.token))
                .collect();
            assert!(numbers.is_sorted(), "{project} {elsewhere_group}");
        }
        let searches = requests_to(&fake, Call::SearchCandidates);
        assert_eq!(searches.len(), 1);
        let jql = &searches[0].detail;
        assert!(jql.starts_with(&format!("project = {project} AND issuetype in (")));
        assert!(jql.ends_with(") AND statusCategory != Done ORDER BY key ASC"));
    }
}

#[test]
fn an_issue_no_loaded_issues_row_holds_is_still_offered() {
    let (fake, records) = attach_world();
    scenarios::with_loose_tasks(&fake, "CASE", 1200);
    let harness = project_open(&fake, "CASE");
    harness.settle();
    let loaded: Vec<String> = group_views(&harness)
        .into_iter()
        .flat_map(|group| group.rows)
        .map(|row| row.key)
        .collect();
    assert_ne!(loaded.len(), 0);
    show(&harness, ViewKind::Epics);
    harness.settle();
    choose_epic(&harness, &records.case.first);
    harness.settle();

    add_existing(&harness);

    let unloaded: Vec<String> = offered(&harness)
        .into_iter()
        .filter(|key| !loaded.contains(key))
        .collect();
    assert_ne!(unloaded.len(), 0);
}

#[test]
fn a_saga_attaches_moves_and_refuses_as_a_case_epic_does() {
    let (fake, records) = attach_world();
    let records = records.case1;
    let harness = open_epic(&fake, "CASE1", &records.first);
    let loose = records.loose[2].clone();
    let moved = records.second_children[0].clone();
    let refused = records.loose[0].clone();

    attach(&harness, &loose);
    attach(&harness, &moved);
    fake.refuse_next_on(Call::EditIssue, &refused, 500);
    attach(&harness, &refused);

    for key in [&loose, &moved] {
        assert_eq!(parent_of(&fake, key), Some(records.first.clone()));
        assert!(child_keys(&harness).contains(key));
    }
    assert_eq!(parent_of(&fake, &refused), None);
    assert!(!child_keys(&harness).contains(&refused));
    assert_eq!(progress(&harness, &records.first), counted(1, 1, 5));
    assert_eq!(progress(&harness, &records.second), counted(0, 0, 2));
    assert!(message_text(&harness).unwrap().contains(&refused));
    let edits = requests_to(&fake, Call::EditIssue);
    assert_eq!(edits.len(), 3);
    for edit in edits {
        assert_eq!(
            edit.detail,
            format!(r#"{{"fields":{{"parent":{{"key":"{}"}}}}}}"#, records.first)
        );
    }
}

#[test]
fn answers_for_a_left_project_never_show_under_the_next_one() {
    let (fake, records) = attach_world();
    let harness = open_epic(&fake, "CASE", &records.case.first);
    let search = fake.hold(Call::SearchCandidates);
    harness.send(Intent::OpenAttachPicker);
    harness.settle();
    switch_project(&harness, "CASE1", &records.case1.first);

    search.release();
    harness.settle();

    assert!(picker(&harness).is_none());
    add_existing(&harness);
    let listed = offered(&harness);
    assert_ne!(listed.len(), 0);
    assert!(listed.iter().all(|key| key.starts_with("CASE1-")));

    let moved = records.case1.loose[2].clone();
    let edit = fake.hold(Call::EditIssue);
    choose(&harness, &moved);
    harness.settle();
    switch_project(&harness, "CASE", &records.case.first);
    let shown = child_keys(&harness);
    edit.release();
    harness.settle();

    assert_eq!(child_keys(&harness), shown);
    assert_eq!(progress(&harness, &records.case.first), counted(1, 1, 3));
    assert_eq!(
        message_text(&harness),
        Some(format!("{moved} added to {}", records.case1.first))
    );
    switch_project(&harness, "CASE1", &records.case1.first);
    assert!(child_keys(&harness).contains(&moved));
    assert_eq!(progress(&harness, &records.case1.first), counted(1, 1, 4));
}

#[test]
fn a_project_with_nothing_outside_its_epic_says_so() {
    let (fake, records) = attach_world();
    let harness = open_epic(&fake, "ATN", &records.nothing_epic);

    add_existing(&harness);

    let view = picker(&harness).unwrap();
    assert_eq!(view.rows.len(), 0);
    assert_eq!(view.nothing.as_deref(), Some(copy::NO_OPEN_ISSUE_TO_ADD));
}

#[test]
fn an_attach_sends_one_parent_edit_and_one_read_and_confirms() {
    let (fake, records, harness) = first_of_case();
    let key = records.loose[2].clone();
    let sent = fake.hold(Call::EditIssue);
    add_existing(&harness);
    fake.clear_requests();

    choose(&harness, &key);
    harness.settle();

    assert!(picker(&harness).is_none());
    assert_eq!(saving(&harness), std::slice::from_ref(&key));
    assert_eq!(progress(&harness, &records.first), counted(1, 1, 4));
    assert!(!message_text(&harness).unwrap_or_default().contains(&key));
    sent.release();
    harness.settle_until(|_| saving(&harness).is_empty());
    harness.settle();

    assert_eq!(
        message_text(&harness),
        Some(format!("{key} added to {}", records.first))
    );
    assert_eq!(parent_of(&fake, &key), Some(records.first.clone()));
    assert!(child_keys(&harness).contains(&key));
    assert_eq!(progress(&harness, &records.first), counted(1, 1, 4));
    assert_eq!(count(&harness, Call::EditIssue), 1);
    let reads = requests_to(&fake, Call::ReadRow);
    assert_eq!(reads.len(), 1);
    assert_eq!(reads[0].target, key);
    assert_eq!(count(&harness, Call::ReadIssue), 0);
    harness.advance(Duration::from_millis(3900));
    assert!(message_text(&harness).is_some());
    harness.advance(Duration::from_millis(100));
    assert_eq!(message_text(&harness), None);
}

#[test]
fn a_move_updates_both_epics_and_the_issues_view_without_a_reload() {
    let (fake, records) = attach_world();
    let records = records.case;
    let harness = epics_open(&fake, "CASE");
    harness.settle();
    show(&harness, ViewKind::Issues);
    harness.settle_until(|snapshot| format!("{snapshot:?}").contains(&records.second));
    harness.settle();
    show(&harness, ViewKind::Epics);
    harness.settle();
    choose_epic(&harness, &records.first);
    harness.settle();
    let moved = records.second_children[1].clone();
    let before = progress(&harness, &records.second);

    attach(&harness, &moved);

    assert_ne!(progress(&harness, &records.second), before);
    assert_eq!(parent_of(&fake, &moved), Some(records.first.clone()));
    let reload = fake.hold(Call::Search);
    show(&harness, ViewKind::Issues);
    harness.settle();
    assert_ne!(shown_rows(&harness), 0);
    assert_eq!(chip_of(&harness, &moved), Some(records.first.clone()));
    reload.release();
    harness.settle();
    assert_eq!(chip_of(&harness, &moved), Some(records.first.clone()));

    let relaunched = harness.relaunch();
    relaunched.settle();
    show(&relaunched, ViewKind::Epics);
    relaunched.settle();
    choose_epic(&relaunched, &records.first);
    relaunched.settle();
    assert!(child_keys(&relaunched).contains(&moved));
}

#[test]
fn a_refused_attach_restores_both_epics_and_the_next_one_goes_through() {
    for status in [403, 404, 500] {
        let (fake, records, harness) = first_of_case();
        let moved = records.second_children[0].clone();
        let before = (
            child_keys(&harness),
            progress(&harness, &records.first),
            progress(&harness, &records.second),
        );
        fake.refuse_next_on(Call::EditIssue, &moved, status);
        fake.clear_requests();

        attach(&harness, &moved);

        assert_eq!(
            message_text(&harness),
            Some(format!(
                "Couldn't add {moved} to {}: Jira answered {status}. Your change was undone.",
                records.first
            ))
        );
        assert_eq!(
            (
                child_keys(&harness),
                progress(&harness, &records.first),
                progress(&harness, &records.second),
            ),
            before
        );
        assert_eq!(parent_of(&fake, &moved), Some(records.second.clone()));
        assert_eq!(count(&harness, Call::ReadRow), 0);
        assert_eq!(count(&harness, Call::SearchChildren), 0);
        assert_eq!(count(&harness, Call::SearchProgress), 0);
        harness.advance(Duration::from_millis(3900));
        assert!(message_text(&harness).is_some());
        harness.advance(Duration::from_millis(100));
        assert_eq!(message_text(&harness), None);

        attach(&harness, &moved);
        assert_eq!(parent_of(&fake, &moved), Some(records.first.clone()));
    }
}

#[test]
fn a_refused_attach_leaves_the_issues_chip_on_the_former_epic_or_none() {
    let (fake, records) = attach_world();
    let records = records.case;
    let moved = records.second_children[1].clone();
    let loose = records.loose[2].clone();
    let former = [(&moved, Some(records.second.clone())), (&loose, None)];
    let harness = project_open(&fake, "CASE");
    harness.settle_until(|snapshot| format!("{snapshot:?}").contains(&records.second));
    harness.settle();
    for (key, epic) in &former {
        assert_eq!(&chip_of(&harness, key), epic, "{key}");
    }
    show(&harness, ViewKind::Epics);
    harness.settle();
    choose_epic(&harness, &records.first);
    harness.settle();
    for (key, _) in &former {
        fake.refuse_next_on(Call::EditIssue, key, 500);
        attach(&harness, key);
        assert!(!child_keys(&harness).contains(key), "{key}");
    }

    let reload = fake.hold(Call::Search);
    show(&harness, ViewKind::Issues);
    harness.settle();

    for (key, epic) in &former {
        assert_eq!(&chip_of(&harness, key), epic, "{key} before the reload");
    }
    reload.release();
    harness.settle();
    for (key, epic) in &former {
        assert_eq!(&chip_of(&harness, key), epic, "{key} after the reload");
    }
}

#[test]
fn jiras_words_for_a_deleted_epic_reach_the_toast() {
    let (fake, records, harness) = first_of_case();
    let key = records.loose[0].clone();
    add_existing(&harness);
    scenarios::forget_epic(&fake, &records.first);

    choose(&harness, &key);
    harness.settle();

    assert_eq!(
        message_text(&harness),
        Some(format!(
            "Couldn't add {key} to {}: Issue does not exist. Your change was undone.",
            records.first
        ))
    );
}

#[test]
fn a_429_edit_repeats_up_to_four_times_and_then_refuses() {
    let (fake, records, harness) = first_of_case();
    let key = records.loose[0].clone();
    fake.fail_next(Call::EditIssue, JiraError::rate_limited(Some(0)));

    attach(&harness, &key);
    harness.advance(Duration::from_secs(2));
    harness.settle_until(|_| saving(&harness).is_empty());
    harness.settle();

    assert_eq!(count(&harness, Call::EditIssue), 2);
    assert_eq!(parent_of(&fake, &key), Some(records.first.clone()));

    let (fake, records, harness) = first_of_case();
    let key = records.loose[0].clone();
    for _ in 0..4 {
        fake.fail_next(Call::EditIssue, JiraError::rate_limited(Some(1)));
    }
    add_existing(&harness);
    choose(&harness, &key);
    harness.settle();
    for (sent, seconds) in [(1, 1), (2, 2), (3, 4)] {
        assert_waits(&harness, Call::EditIssue, seconds, sent, |harness| {
            assert_eq!(saving(harness), std::slice::from_ref(&key));
        });
    }
    harness.settle_until(|_| saving(&harness).is_empty());

    assert_eq!(count(&harness, Call::EditIssue), 4);
    assert!(
        message_text(&harness)
            .unwrap()
            .contains("Jira answered 429")
    );
    assert_eq!(parent_of(&fake, &key), None);
}

#[test]
fn no_answer_in_thirty_seconds_refuses_the_edit_and_leaves_a_read_unconfirmed() {
    for held in [Call::EditIssue, Call::ReadRow] {
        let (fake, records, harness) = first_of_case();
        let key = records.second_children[0].clone();
        let _held = fake.hold(held);
        add_existing(&harness);
        choose(&harness, &key);
        harness.settle();

        harness.advance(just_under(Duration::from_secs(30)));
        assert_eq!(saving(&harness).len(), usize::from(true));
        harness.advance(Duration::from_secs(1));
        harness.settle_until(|_| saving(&harness).is_empty());

        let text = message_text(&harness).unwrap();
        if held == Call::EditIssue {
            assert_eq!(
                text,
                format!(
                    "Couldn't add {key} to {}: no response from Jira. Your change was undone.",
                    records.first
                )
            );
            assert!(!child_keys(&harness).contains(&key));
        } else {
            assert_eq!(
                text,
                format!(
                    "{key} added to {}, but Jira did not confirm it: no response from Jira. \
                     Refresh to check.",
                    records.first
                )
            );
            assert!(child_keys(&harness).contains(&key));
        }
    }
}

#[test]
fn a_failed_read_back_keeps_the_move_and_refresh_shows_what_jira_holds() {
    let (fake, records, harness) = first_of_case();
    let key = records.second_children[0].clone();
    fake.refuse_next_on(Call::ReadRow, &key, 500);

    attach(&harness, &key);

    assert_eq!(
        message_text(&harness),
        Some(format!(
            "{key} added to {}, but Jira did not confirm it: 500. Refresh to check.",
            records.first
        ))
    );
    assert!(child_keys(&harness).contains(&key));
    refresh(&harness);
    harness.settle();
    assert!(child_keys(&harness).contains(&key));
}

#[test]
fn two_attaches_confirm_and_refuse_each_on_its_own() {
    let (fake, records, harness) = first_of_case();
    let (held_key, refused) = (records.loose[0].clone(), records.loose[2].clone());
    let held = fake.hold_on(Call::EditIssue, &held_key);
    attach(&harness, &held_key);

    add_existing(&harness);
    assert!(!offered(&harness).contains(&held_key));
    fake.refuse_next_on(Call::EditIssue, &refused, 500);
    choose(&harness, &refused);
    harness.settle();

    assert_eq!(saving(&harness), std::slice::from_ref(&held_key));
    assert!(!child_keys(&harness).contains(&refused));
    assert!(message_text(&harness).unwrap().contains(&refused));
    held.release();
    harness.settle_until(|_| saving(&harness).is_empty());
    assert!(message_text(&harness).unwrap().contains(&refused));
    harness.send(Intent::DismissMessage);
    assert_eq!(
        message_text(&harness),
        Some(format!("{held_key} added to {}", records.first))
    );
    assert_eq!(count(&harness, Call::EditIssue), 2);
}

#[test]
fn the_only_child_leaves_its_epic_empty_there_too() {
    let (fake, records) = attach_world();
    let records = records.case;
    let harness = open_epic(&fake, "CASE", &records.empty);
    let only = records.loose[0].clone();
    attach(&harness, &only);
    choose_epic(&harness, &records.first);
    harness.settle();

    attach(&harness, &only);
    choose_epic(&harness, &records.empty);
    harness.settle();

    assert_eq!(
        children(&harness),
        ChildrenView::Empty(copy::NO_CHILDREN.to_owned())
    );
    assert_eq!(progress(&harness, &records.empty), ProgressView::NoIssues);
    assert!(epic_parts(&harness).child_actions);
}

#[test]
fn a_later_page_that_fails_leaves_no_partial_list_and_try_again_reads_it() {
    let (fake, records) = attach_world();
    scenarios::with_loose_tasks(&fake, "CASE", 150);
    let harness = open_epic(&fake, "CASE", &records.case.first);
    let held = fake.hold(Call::SearchCandidates);
    harness.send(Intent::OpenAttachPicker);
    harness.settle_until(|_| count(&harness, Call::SearchCandidates) == 1);
    fake.refuse_next(Call::SearchCandidates, 500);
    held.release();
    harness.settle_until(|_| picker(&harness).is_some_and(|view| !view.loading));

    let view = picker(&harness).unwrap();
    assert_eq!(view.rows.len(), 0);
    assert!(view.error.unwrap().starts_with("HTTP 500: "));
    harness.send(Intent::RetryAttachPicker);
    harness.settle_until(|_| picker(&harness).is_some_and(|view| !view.loading));
    assert!(offered(&harness).len() > 150);
}

#[test]
fn a_429_candidate_page_repeats_as_the_search_rule_says() {
    for (failures, wait, sends, listed) in [
        (1, Some(0), 2, true),
        (4, Some(0), 4, false),
        (1, None, 1, false),
    ] {
        let (fake, _, harness) = first_of_case();
        for _ in 0..failures {
            fake.fail_next(Call::SearchCandidates, JiraError::rate_limited(wait));
        }
        harness.send(Intent::OpenAttachPicker);
        for _ in 0..sends {
            harness.advance(Duration::from_secs(1));
        }
        harness.settle_until(|_| picker(&harness).is_some_and(|view| !view.loading));

        assert_eq!(count(&harness, Call::SearchCandidates), sends);
        let view = picker(&harness).unwrap();
        assert_eq!(!view.rows.is_empty(), listed);
        assert_eq!(
            view.error.is_some_and(|line| line.starts_with("HTTP 429")),
            !listed
        );
    }
}

#[test]
fn the_first_thousand_by_key_are_offered_with_the_note() {
    let (fake, records) = attach_world();
    scenarios::with_loose_tasks(&fake, "CASE", 1200);
    let harness = open_epic(&fake, "CASE", &records.case.first);

    add_existing(&harness);

    let view = picker(&harness).unwrap();
    assert_eq!(view.rows.len(), 1000);
    assert_eq!(view.footer.unwrap().text, copy::CANDIDATE_CAP_NOTE);
    let last = view
        .rows
        .iter()
        .map(|row| number(&row.token))
        .max()
        .unwrap();
    let sent = count(&harness, Call::SearchCandidates);
    harness.send(Intent::SetAttachSearch {
        text: format!("CASE-{}", last + 150),
    });
    harness.settle();
    let view = picker(&harness).unwrap();
    assert_eq!(view.nothing.as_deref(), Some(copy::NO_MATCHING_ISSUES));
    assert!(view.footer.is_some());
    assert_eq!(count(&harness, Call::SearchCandidates), sent);
}

#[test]
fn an_epic_opened_from_a_chip_reads_the_types_before_it_searches() {
    let (fake, records) = attach_world();
    let records = records.case;
    let harness = j4m_core::test_support::project_open(&fake, "CASE");
    harness.settle();
    harness.send(Intent::OpenRowEpic {
        row: records.first_children[0].clone(),
        epic: records.first.clone(),
    });
    harness.settle();
    fake.clear_requests();

    add_existing(&harness);

    assert_eq!(count(&harness, Call::CreatableTypes), 1);
    assert_eq!(count(&harness, Call::SearchCandidates), 1);
    assert!(offered(&harness).contains(&records.loose[0]));
    add_existing(&harness);
    assert_eq!(count(&harness, Call::CreatableTypes), 1);
}

fn served_types(fake: &FakeJira) -> Vec<IssueType> {
    let answer = fake
        .with_world(|world| world.creatable_types("CASE", None, None))
        .ok()
        .unwrap();
    serde_json::from_value(answer.body["issueTypes"].clone()).unwrap()
}

fn retyped(served: &[IssueType], id_of: &str, name: &str, level: Option<i32>) -> IssueType {
    let mut kind = served
        .iter()
        .find(|kind| kind.name == id_of)
        .unwrap()
        .clone();
    name.clone_into(&mut kind.name);
    kind.hierarchy_level = level;
    kind
}

fn picker_over_types(from_chip: bool, types: Vec<IssueType>) -> (FakeJira, CoreHarness) {
    let (fake, records) = attach_world();
    let records = records.case;
    let harness = if from_chip {
        let harness = project_open(&fake, "CASE");
        harness.settle();
        harness.send(Intent::OpenRowEpic {
            row: records.first_children[0].clone(),
            epic: records.first.clone(),
        });
        harness.settle();
        fake.offer_types("CASE", types);
        harness
    } else {
        fake.offer_types("CASE", types);
        open_epic(&fake, "CASE", &records.first)
    };
    fake.clear_requests();
    add_existing(&harness);
    (fake, harness)
}

#[test]
fn the_search_names_the_level_zero_ids_whatever_the_types_are_called() {
    for from_chip in [false, true] {
        let served = served_types(&attach_world().0);
        let zero = retyped(&served, "Bug", "Epic", Some(0));
        let unlevelled_zero = retyped(&served, "Story", "Initiative", None);
        let mut unknown = retyped(&served, "Task", "Bug", None);
        "999".clone_into(&mut unknown.id);
        let types = vec![
            zero.clone(),
            retyped(&served, "Task", "Task", Some(1)),
            unlevelled_zero.clone(),
            retyped(&served, "Epic", "Story", None),
            unknown,
        ];

        let (fake, harness) = picker_over_types(from_chip, types);

        let searches = requests_to(&fake, Call::SearchCandidates);
        assert_eq!(searches.len(), 1, "{from_chip}");
        assert_eq!(
            searches[0].detail,
            format!(
                "project = CASE AND issuetype in ({}, {}) AND statusCategory != Done \
                 ORDER BY key ASC",
                zero.id, unlevelled_zero.id
            ),
            "{from_chip}"
        );
        assert_ne!(offered(&harness).len(), 0, "{from_chip}");
        let reads = usize::from(from_chip);
        assert_eq!(count(&harness, Call::CreatableTypes), reads);
        assert_eq!(count(&harness, Call::ListProjectIssueTypes), reads);
    }
}

#[test]
fn a_project_with_no_level_zero_type_searches_nothing_and_says_so() {
    for from_chip in [false, true] {
        let served = served_types(&attach_world().0);
        let types = vec![
            retyped(&served, "Task", "Task", Some(1)),
            retyped(&served, "Epic", "Story", None),
        ];

        let (fake, harness) = picker_over_types(from_chip, types);

        assert_eq!(
            requests_to(&fake, Call::SearchCandidates),
            [],
            "{from_chip}"
        );
        let view = picker(&harness).unwrap();
        assert_eq!(view.nothing.as_deref(), Some(copy::NO_OPEN_ISSUE_TO_ADD));
        assert_eq!(
            (view.loading, view.rows.len(), view.error),
            (false, 0, None)
        );
        assert_eq!(count(&harness, Call::ListProjectIssueTypes), 1);
    }
}

#[test]
fn no_failure_text_shows_the_token() {
    let (fake, records, harness) = first_of_case();
    let echo = || JiraError::status(400, vec![format!("Rejected {TEST_TOKEN}")]);
    fake.fail_next(Call::SearchCandidates, echo());
    add_existing(&harness);
    assert!(picker(&harness).unwrap().error.is_some());
    harness.send(Intent::RetryAttachPicker);
    harness.settle_until(|_| !offered(&harness).is_empty());
    fake.fail_next(Call::EditIssue, echo());

    choose(&harness, &records.loose[0]);
    harness.settle();

    assert!(message_text(&harness).unwrap().contains(copy::TOKEN_HIDDEN));
    assert_no_token(&harness);
    assert_ne!(child_rows(&harness).len(), 0);
}
