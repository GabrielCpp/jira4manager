#![allow(clippy::unwrap_used)]

use std::time::Duration;

use j4m_core::snapshot::{
    Category, ChildrenView, ContentControl, ContentView, EpicGroup, Lead, PaneBody, PaneView,
    PickerView, Pill, PropertyControl, Reading, Screen, TitleControl, ViewKind,
};
use j4m_core::test_support::{CoreHarness, TEST_SITE, TEST_TOKEN, epics_open, project_open};
use j4m_core::{CoreEvent, Intent, copy};
use jira_api::JiraError;
use jira_api::fake::scenarios::{self, EpicEditProject};
use jira_api::fake::world::{MANAGER_ID, MANAGER_NAME};
use jira_api::fake::{Call, FakeJira, ScreenKind, status_400};
use serde_json::{Value, json};
use support::epics::{
    child_rows, children, choose_epic, count_text, epic_keys, epic_parts, epic_row, epics_view,
    groups, show, toggle_done,
};
use support::property::{
    assert_no_token, choose, list_labels, named, open_field, pick, search, stored, value,
};
use support::{
    assert_toast_clears_at_four_seconds, count, describe, message_text, pane_view, properties,
    rate_limited, requests_of, retitle, row_view, select_project, toolbar_view,
};

mod support;

const DUE: &str = "duedate";

fn project(fake: &FakeJira, key: &str) -> EpicEditProject {
    let records = scenarios::epic_edit_records(fake);
    if key == "CASE" {
        records.case
    } else {
        records.case1
    }
}

fn world() -> (FakeJira, EpicEditProject) {
    let fake = FakeJira::mockup_world();
    let records = project(&fake, "CASE");
    (fake, records)
}

fn open_on(fake: &FakeJira, project: &str, key: &str) -> CoreHarness {
    let harness = epics_open(fake, project);
    harness.advance(Duration::from_secs(600));
    choose_epic(&harness, key);
    harness.settle();
    fake.clear_requests();
    harness
}

fn type_into(harness: &CoreHarness, name: &str, text: &str) {
    open_field(harness, name);
    let key = pane_view(harness).key;
    harness.send(Intent::SubmitProperty {
        key,
        field: named(harness, name).id,
        text: text.to_owned(),
    });
}

fn offered(harness: &CoreHarness) -> Vec<(String, String)> {
    match pane_view(harness).body {
        PaneBody::Shown {
            picker: PickerView::Ready { options, .. },
            ..
        } => options
            .into_iter()
            .map(|option| (option.name, option.status_id))
            .collect(),
        other => panic!("expected a ready picker, got {other:?}"),
    }
}

fn move_to(harness: &CoreHarness, status: &str) {
    let key = pane_view(harness).key;
    let (_, status_id) = offered(harness)
        .into_iter()
        .find(|(name, _)| name == status)
        .unwrap_or_else(|| panic!("{status} is not offered"));
    harness.send(Intent::PickStatus { key, status_id });
}

fn description(harness: &CoreHarness) -> ContentView {
    match pane_view(harness).body {
        PaneBody::Shown { description, .. } => *description,
        other => panic!("expected the loaded pane, got {other:?}"),
    }
}

fn paragraphs(harness: &CoreHarness) -> Vec<ContentView> {
    match pane_view(harness).body {
        PaneBody::Shown { paragraphs, .. } => paragraphs,
        other => panic!("expected the loaded pane, got {other:?}"),
    }
}

fn row_names(harness: &CoreHarness) -> Vec<String> {
    properties(harness)
        .rows
        .into_iter()
        .map(|row| row.name)
        .collect()
}

fn empty_line(harness: &CoreHarness) -> Option<String> {
    properties(harness).line.map(|line| line.text)
}

fn hint_keys(harness: &CoreHarness) -> Vec<&'static str> {
    epic_parts(harness)
        .hints
        .into_iter()
        .map(|hint| hint.key)
        .collect()
}

fn group_of(harness: &CoreHarness, name: &str) -> Vec<String> {
    groups(harness)
        .into_iter()
        .filter(|group| group.head.name == name)
        .flat_map(|group| group.rows)
        .map(|row| row.key)
        .collect()
}

fn summary(fake: &FakeJira, key: &str) -> String {
    fake.with_world(|world| world.issue(key).unwrap().summary.clone())
}

fn updated(fake: &FakeJira, key: &str) -> i64 {
    fake.with_world(|world| world.issue(key).unwrap().updated)
}

fn sent_fields(harness: &CoreHarness) -> Vec<(String, Vec<String>)> {
    requests_of(harness, Call::EditIssue)
        .into_iter()
        .map(|request| {
            let body: Value = serde_json::from_str(&request.detail).unwrap();
            let fields = ["fields", "update"]
                .iter()
                .filter_map(|part| body[part].as_object())
                .flat_map(|part| part.keys().cloned())
                .collect();
            (request.target, fields)
        })
        .collect()
}

fn writes(harness: &CoreHarness) -> usize {
    count(harness, Call::EditIssue) + count(harness, Call::RunTransition)
}

fn list_reads(harness: &CoreHarness) -> usize {
    [
        Call::SearchChildren,
        Call::SearchProgress,
        Call::SearchEpicRows,
        Call::SearchDoneEpics,
        Call::Search,
    ]
    .into_iter()
    .map(|call| count(harness, call))
    .sum()
}

#[test]
fn a_pending_title_shows_at_once_and_the_confirmed_row_heads_its_group() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.full);
    let before = epic_keys(&harness);
    assert_ne!(before.first(), Some(&epics.full));
    let held = fake.hold(Call::EditIssue);

    retitle(&harness, &epics.full, "  Intake revamp  ");

    assert_eq!(pane_view(&harness).title.as_deref(), Some("Intake revamp"));
    assert_eq!(pane_view(&harness).title_control, TitleControl::Saving);
    let row = epic_row(&harness, &epics.full);
    assert_eq!((row.summary.as_str(), row.saving), ("Intake revamp", true));
    assert!(pane_view(&harness).saving);
    assert_eq!(epic_keys(&harness), before);

    held.release();
    harness.settle();

    let row = epic_row(&harness, &epics.full);
    assert_eq!(
        (row.summary.as_str(), row.saving, row.age.as_str()),
        ("Intake revamp", false, "just now")
    );
    assert_eq!(group_of(&harness, "To Do").first(), Some(&epics.full));
    assert_eq!(
        epic_parts(&harness).updated.as_deref(),
        Some(copy::UPDATED_JUST_NOW)
    );
    assert_eq!(summary(&fake, &epics.full), "Intake revamp");
    assert_eq!(
        sent_fields(&harness),
        [(epics.full.clone(), vec!["summary".to_owned()])]
    );
    assert_eq!(list_reads(&harness), 0);
}

#[test]
fn a_pending_epic_title_and_status_reach_the_childs_chip_and_filter_and_the_confirm_keeps_them() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.full);
    let title = fake.hold(Call::EditIssue);
    let status = fake.hold(Call::RunTransition);
    retitle(&harness, &epics.full, "Intake revamp");
    move_to(&harness, "Done");

    show(&harness, ViewKind::Issues);

    let shown = |harness: &CoreHarness| {
        (
            row_view(harness, &epics.child).epic.unwrap().summary,
            epic_filter_value(harness, &epics.full),
        )
    };
    let pending = (
        "Intake revamp".to_owned(),
        (
            format!("{} Intake revamp", epics.full),
            Some(EpicGroup::Done),
        ),
    );
    assert_eq!(shown(&harness), pending);

    title.release();
    status.release();
    harness.settle();

    assert_eq!(shown(&harness), pending);
}

#[test]
fn a_childs_pane_opened_during_an_epic_retitle_shows_the_new_epic_title_and_keeps_it() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.full);
    let held = fake.hold(Call::EditIssue);
    retitle(&harness, &epics.full, "Intake revamp");

    harness.send(Intent::OpenChild {
        key: epics.child.clone(),
    });
    harness.settle_until(|_| count(&harness, Call::ReadIssue) == 1);
    harness.settle_until(|_| matches!(pane_view(&harness).body, PaneBody::Shown { .. }));

    let chip = |harness: &CoreHarness| pane_view(harness).epic.unwrap().summary;
    assert_eq!(chip(&harness), "Intake revamp");

    held.release();
    harness.settle();

    assert_eq!(chip(&harness), "Intake revamp");
}

#[test]
fn an_empty_title_stays_open_and_an_unchanged_one_sends_nothing() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.plain);

    for text in ["", "   "] {
        retitle(&harness, &epics.plain, text);
        let TitleControl::Open { required, .. } = pane_view(&harness).title_control else {
            panic!("the field closed on {text:?}");
        };
        assert_eq!(required.as_deref(), Some(copy::TITLE_REQUIRED));
    }
    retitle(&harness, &epics.plain, "  Intake form v2 ");

    assert_eq!(pane_view(&harness).title_control, TitleControl::Editable);
    assert!(!epic_row(&harness, &epics.plain).saving);
    assert_eq!(writes(&harness), 0);
}

#[test]
fn the_pane_and_the_row_show_the_title_jira_kept() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.plain);
    let read = fake.hold(Call::ReadSummary);
    retitle(&harness, &epics.plain, "Intake revamp");
    fake.with_world(|world| {
        world.issue_mut(&epics.plain).unwrap().summary = "Intake revamp!".to_owned();
    });

    read.release();
    harness.settle();

    assert_eq!(pane_view(&harness).title.as_deref(), Some("Intake revamp!"));
    assert_eq!(epic_row(&harness, &epics.plain).summary, "Intake revamp!");
}

#[test]
fn the_description_saves_clears_and_adds_with_one_field_each() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.bare);
    assert_eq!(description(&harness).control, ContentControl::Add);

    describe(&harness, &epics.bare, "description", "New words");

    assert_eq!(description(&harness).control, ContentControl::Edit);
    assert_ne!(stored(&harness, &epics.bare, "description"), Value::Null);
    describe(&harness, &epics.bare, "description", "New words");
    assert_eq!(count(&harness, Call::EditIssue), 1);
    describe(&harness, &epics.bare, "description", "");
    assert_eq!(description(&harness).control, ContentControl::Add);
    assert_eq!(stored(&harness, &epics.bare, "description"), Value::Null);
    assert_eq!(count(&harness, Call::EditIssue), 2);
}

#[test]
fn a_locked_description_is_never_sent_by_any_other_edit() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.locked);
    let shown = description(&harness);
    assert_eq!(shown.control, ContentControl::None);
    assert!(shown.lock_note.is_some());
    let before = stored(&harness, &epics.locked, "description");

    describe(&harness, &epics.locked, "description", "Overwrite");
    retitle(&harness, &epics.locked, "Panel epic revamp");
    pick(&harness, "Priority", "Highest");
    move_to(&harness, "In Progress");

    for request in requests_of(&harness, Call::EditIssue) {
        assert!(!request.detail.contains("description"), "{request:?}");
    }
    assert_eq!(count(&harness, Call::EditIssue), 2);
    assert_eq!(stored(&harness, &epics.locked, "description"), before);
}

#[test]
fn each_paragraph_field_of_the_screen_has_its_section_empty_or_not() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.full);
    let sections = |harness: &CoreHarness| -> Vec<(String, ContentControl)> {
        paragraphs(harness)
            .into_iter()
            .map(|section| (section.name, section.control))
            .collect()
    };
    assert_eq!(
        sections(&harness),
        [
            ("Acceptance criteria".to_owned(), ContentControl::Edit),
            ("Environment".to_owned(), ContentControl::Add),
        ]
    );
    assert_eq!(paragraphs(&harness)[1].empty_text, "Empty");

    describe(&harness, &epics.full, "environment", "Staging only");

    assert_eq!(sections(&harness)[1].1, ContentControl::Edit);
    assert_eq!(
        sent_fields(&harness),
        [(epics.full.clone(), vec!["environment".to_owned()])]
    );
    choose_epic(&harness, &epics.valued);
    assert_eq!(paragraphs(&harness), []);
}

#[test]
fn a_status_pick_heads_the_new_group_and_a_done_pick_leaves_the_open_list() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.chain);
    let all = count_text(&harness).unwrap();
    assert_eq!(
        offered(&harness)
            .into_iter()
            .map(|(name, _)| name)
            .collect::<Vec<_>>(),
        ["In Progress"]
    );
    let held = fake.hold(Call::RunTransition);

    move_to(&harness, "In Progress");

    assert_eq!(pane_view(&harness).status, "In Progress");
    assert!(pane_view(&harness).saving);
    assert_eq!(
        group_of(&harness, "In Progress").first(),
        Some(&epics.chain)
    );
    assert!(epic_row(&harness, &epics.chain).saving);
    held.release();
    harness.settle();
    assert_eq!(
        group_of(&harness, "In Progress").first(),
        Some(&epics.chain)
    );
    assert!(!epic_row(&harness, &epics.chain).saving);

    let held = fake.hold(Call::RunTransition);
    move_to(&harness, "Done");

    assert!(!epic_keys(&harness).contains(&epics.chain));
    assert_ne!(count_text(&harness).unwrap(), all);
    assert_eq!(pane_view(&harness).status, "Done");
    held.release();
    harness.settle();
    assert!(!epic_keys(&harness).contains(&epics.chain));
    assert_eq!(pane_view(&harness).key, epics.chain);

    toggle_done(&harness);
    let row = epic_row(&harness, &epics.chain);
    assert_eq!(row.category, Category::Done);
    toggle_done(&harness);
    assert!(!epic_keys(&harness).contains(&epics.chain));

    fake.clear_requests();
    move_to(&harness, "In Progress");

    assert_eq!(
        group_of(&harness, "In Progress").first(),
        Some(&epics.chain)
    );
    assert_eq!(count_text(&harness), Some(all));
    assert_eq!(list_reads(&harness), 0);
}

#[test]
fn a_done_pick_before_the_done_list_was_read_survives_the_first_done_read() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.plain);

    move_to(&harness, "Done");
    toggle_done(&harness);

    let rows: Vec<String> = epic_keys(&harness)
        .into_iter()
        .filter(|key| *key == epics.plain)
        .collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(epic_row(&harness, &epics.plain).category, Category::Done);
}

#[test]
fn a_blocking_screen_sends_nothing_and_offers_to_finish_in_the_browser() {
    let (fake, epics) = world();
    fake.screen("Done", ScreenKind::RequiredPair);
    let harness = open_on(&fake, "CASE", &epics.plain);
    let text = format!(
        "Jira asks for Resolution, Fix versions to move {} to Done.",
        epics.plain
    );

    move_to(&harness, "Done");

    let message = harness.snapshot().message.unwrap();
    assert_eq!(message.text, text);
    assert_eq!(message.browse_label, copy::FINISH_IN_BROWSER);
    assert_eq!(message.browse.as_ref(), Some(&epics.plain));
    assert_eq!(writes(&harness), 0);
    assert_eq!(pane_view(&harness).status, "To Do");
    assert!(!pane_view(&harness).saving);
    assert!(!epic_row(&harness, &epics.plain).saving);
    assert_toast_clears_at_four_seconds(&harness);

    move_to(&harness, "Done");
    let _ = harness.events();
    harness.send(Intent::OpenInBrowser {
        key: epics.plain.clone(),
    });
    assert_eq!(message_text(&harness), None);
    assert!(harness.events().contains(&CoreEvent::OpenUrl(format!(
        "{TEST_SITE}/browse/{}",
        epics.plain
    ))));

    move_to(&harness, "Done");
    fake.screen("Done", ScreenKind::Defaulted);
    choose_epic(&harness, &epics.bare);
    assert_eq!(message_text(&harness), None);

    move_to(&harness, "Done");
    assert_eq!(count(&harness, Call::RunTransition), 1);
    assert_eq!(pane_view(&harness).status, "Done");
}

#[test]
fn a_confirmed_status_whose_read_back_fails_stays_with_the_row_and_the_pane() {
    for target in ["In Progress", "Done"] {
        let (fake, epics) = world();
        let harness = open_on(&fake, "CASE", &epics.chain);
        if target == "Done" {
            move_to(&harness, "In Progress");
        }
        fake.fail_next(Call::ReadStatus, JiraError::status(500, Vec::new()));

        move_to(&harness, target);

        assert_eq!(pane_view(&harness).status, target);
        assert!(!pane_view(&harness).saving);
        assert_eq!(
            epic_parts(&harness).updated.as_deref(),
            Some(copy::UPDATED_JUST_NOW)
        );
        assert_eq!(
            message_text(&harness),
            Some(copy::unconfirmed(
                &epics.chain,
                &JiraError::status(500, Vec::new())
            ))
        );
        if target == "Done" {
            assert!(!epic_keys(&harness).contains(&epics.chain));
            toggle_done(&harness);
            assert_eq!(epic_row(&harness, &epics.chain).category, Category::Done);
        } else {
            assert_eq!(group_of(&harness, target).first(), Some(&epics.chain));
            let row = epic_row(&harness, &epics.chain);
            assert_eq!((row.saving, row.age.as_str()), (false, "just now"));
            assert_eq!(
                offered(&harness)
                    .into_iter()
                    .filter(|(name, _)| name == target)
                    .count(),
                0
            );
        }
    }
}

#[test]
fn a_status_whose_read_back_fails_stays_on_the_childrens_epic_filter() {
    let (fake, epics) = world();
    let harness = open_from_chip(&fake, &epics);
    fake.fail_next(Call::ReadStatus, JiraError::status(500, Vec::new()));

    move_to(&harness, "Done");

    assert_eq!(pane_view(&harness).status, "Done");
    assert_eq!(
        epic_filter_value(&harness, &epics.full).1,
        Some(EpicGroup::Done)
    );
}

#[test]
fn a_later_confirm_never_brings_back_a_status_a_refresh_replaced() {
    for (moved, outside) in [("In Progress", "To Do"), ("Done", "In Progress")] {
        let (fake, epics) = world();
        let harness = open_on(&fake, "CASE", &epics.chain);
        move_to(&harness, "In Progress");
        if moved == "Done" {
            move_to(&harness, "Done");
        }
        fake.with_world(|world| {
            world.issue_mut(&epics.chain).unwrap().status = outside.to_owned();
        });
        harness.send(Intent::Refresh);
        harness.settle();
        assert_eq!(group_of(&harness, outside).first(), Some(&epics.chain));

        retitle(&harness, &epics.chain, "Intake revamp");

        assert_eq!(group_of(&harness, outside).first(), Some(&epics.chain));
        assert_eq!(epic_row(&harness, &epics.chain).summary, "Intake revamp");
    }
}

#[test]
fn a_refused_transition_returns_the_row_to_its_place_and_is_not_retried() {
    for target in ["In Progress", "Done"] {
        let (fake, epics) = world();
        let harness = open_on(&fake, "CASE", &epics.locked);
        let before = (epic_keys(&harness), count_text(&harness));
        let stored_at = updated(&fake, &epics.locked);
        fake.refuse_next(Call::RunTransition, 500);

        move_to(&harness, target);

        assert_eq!((epic_keys(&harness), count_text(&harness)), before);
        assert_eq!(pane_view(&harness).status, "To Do");
        assert!(!pane_view(&harness).saving);
        assert!(!epic_row(&harness, &epics.locked).saving);
        let text = message_text(&harness).unwrap();
        assert!(
            text.starts_with(&format!("{} Status not saved: ", epics.locked))
                && text.contains("500"),
            "{text}"
        );
        assert_toast_clears_at_four_seconds(&harness);
        harness.advance(Duration::from_secs(60));
        assert_eq!(count(&harness, Call::RunTransition), 1);
        assert_eq!(updated(&fake, &epics.locked), stored_at);
    }
}

#[test]
fn a_transition_refused_with_fields_names_them_and_offers_the_browser() {
    let (fake, epics) = world();
    fake.screen("Done", ScreenKind::Optional);
    let harness = open_on(&fake, "CASE", &epics.plain);
    fake.fail_next(
        Call::RunTransition,
        status_400(&[], &[("resolution", "Resolution is required.")]),
    );

    move_to(&harness, "Done");

    let message = harness.snapshot().message.unwrap();
    let key = &epics.plain;
    assert_eq!(
        message.text,
        format!(
            "{key} Status not saved: Jira asks for Resolution to move {key} to Done. (HTTP 400)"
        )
    );
    assert_eq!(message.browse_label, copy::FINISH_IN_BROWSER);
    assert_eq!(pane_view(&harness).status, "To Do");
}

#[test]
fn a_refusal_with_field_errors_stays_when_another_epic_opens_unlike_a_screen_stop() {
    for (screen, stays) in [(ScreenKind::Optional, true), (ScreenKind::Required, false)] {
        let (fake, epics) = world();
        fake.screen("Done", screen);
        let harness = open_on(&fake, "CASE", &epics.plain);
        fake.fail_next(
            Call::RunTransition,
            status_400(&[], &[("resolution", "Resolution is required.")]),
        );
        move_to(&harness, "Done");
        let shown = message_text(&harness).unwrap();

        choose_epic(&harness, &epics.full);

        assert_eq!(message_text(&harness), stays.then_some(shown));
        harness.advance(Duration::from_secs(4));
        assert_eq!(message_text(&harness), None);
    }
}

#[test]
fn a_refused_edit_names_the_epic_and_a_later_success_clears_it() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.valued);
    let key = epics.valued.clone();
    let due = value(&harness, "Due date");
    fake.fail_next(
        Call::EditIssue,
        status_400(&[], &[(DUE, "Enter a valid date.")]),
    );

    type_into(&harness, "Due date", "2027-02-01");

    assert_eq!(value(&harness, "Due date"), due);
    assert_eq!(
        message_text(&harness),
        Some(format!(
            "{key} Due date not saved: Enter a valid date. (HTTP 400)"
        ))
    );
    assert_toast_clears_at_four_seconds(&harness);

    let priority = value(&harness, "Priority");
    fake.fail_next(Call::EditIssue, JiraError::status(500, Vec::new()));
    pick(&harness, "Priority", "Highest");

    assert_eq!(value(&harness, "Priority"), priority);
    assert_eq!(
        message_text(&harness),
        Some(format!("{key} Priority not saved: Jira answered 500."))
    );
    assert!(!epic_row(&harness, &key).saving);

    pick(&harness, "Priority", "Highest");

    assert_eq!(message_text(&harness), None);
    assert_eq!(
        value(&harness, "Priority"),
        Reading::Text("Highest".to_owned())
    );
    assert_eq!(pane_view(&harness).failures, Vec::<String>::new());
}

fn open_from_chip(fake: &FakeJira, epics: &EpicEditProject) -> CoreHarness {
    let harness = project_open(fake, "CASE");
    harness.advance(Duration::from_secs(600));
    harness.send(Intent::OpenRowEpic {
        row: epics.child.clone(),
        epic: epics.full.clone(),
    });
    harness.settle();
    fake.clear_requests();
    harness
}

fn epic_filter_value(harness: &CoreHarness, epic: &str) -> (String, Option<EpicGroup>) {
    harness.send(Intent::TogglePill { pill: Pill::Epic });
    let value = toolbar_view(harness)
        .filters
        .pills
        .into_iter()
        .find(|view| view.pill == Pill::Epic)
        .and_then(|view| view.list)
        .unwrap()
        .values
        .into_iter()
        .find(|value| value.text.starts_with(epic))
        .unwrap();
    harness.send(Intent::ClosePill);
    (value.text, value.group)
}

#[test]
fn a_status_confirmed_after_its_epic_is_left_stays_on_the_childrens_epic_filter() {
    let (fake, epics) = world();
    let harness = open_from_chip(&fake, &epics);
    let held = fake.hold(Call::RunTransition);
    move_to(&harness, "Done");
    harness.send(Intent::ClosePane);

    held.release();
    harness.settle();

    assert_eq!(
        epic_filter_value(&harness, &epics.full).1,
        Some(EpicGroup::Done)
    );
}

#[test]
fn a_refusal_after_its_epic_is_left_posts_the_epics_toast_for_four_seconds() {
    let (fake, epics) = world();
    let harness = open_from_chip(&fake, &epics);
    fake.refuse_next(Call::RunTransition, 500);
    let held = fake.hold(Call::RunTransition);
    move_to(&harness, "Done");
    harness.send(Intent::ClosePane);

    held.release();
    harness.settle();

    let text = message_text(&harness).unwrap();
    assert!(
        text.starts_with(&format!("{} Status not saved: ", epics.full)),
        "{text}"
    );
    assert_toast_clears_at_four_seconds(&harness);
}

#[test]
fn a_confirm_after_its_epic_is_left_clears_the_earlier_refusal() {
    let (fake, epics) = world();
    let harness = open_from_chip(&fake, &epics);
    fake.fail_next(Call::EditIssue, JiraError::status(500, Vec::new()));
    retitle(&harness, &epics.full, "Never kept");
    assert!(message_text(&harness).is_some());
    let held = fake.hold(Call::EditIssue);
    retitle(&harness, &epics.full, "Intake revamp");
    harness.send(Intent::ClosePane);

    held.release();
    harness.settle();

    assert_eq!(message_text(&harness), None);
}

#[test]
fn an_older_confirm_leaves_the_toast_of_a_newer_refusal() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.full);
    let older = fake.hold(Call::ReadSummary);
    retitle(&harness, &epics.full, "Intake revamp");
    fake.refuse_next(Call::RunTransition, 500);
    move_to(&harness, "Done");
    let refusal = message_text(&harness).unwrap();
    assert!(refusal.contains("Status not saved"), "{refusal}");

    older.release();
    harness.settle();

    assert_eq!(message_text(&harness), Some(refusal));
    assert_toast_clears_at_four_seconds(&harness);
}

#[test]
fn an_older_confirm_leaves_the_line_of_a_newer_refusal_unseen() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.full);
    let older = fake.hold(Call::ReadSummary);
    retitle(&harness, &epics.full, "Intake revamp");
    fake.refuse_next(Call::RunTransition, 500);
    let refused = fake.hold(Call::RunTransition);
    move_to(&harness, "Done");
    choose_epic(&harness, &epics.plain);
    refused.release();
    harness.settle_until(|_| message_text(&harness).is_some());

    older.release();
    harness.settle();
    choose_epic(&harness, &epics.full);

    let failures = pane_view(&harness).failures;
    assert!(
        matches!(failures.as_slice(), [line] if line.starts_with("Status not saved: HTTP 500")),
        "{failures:?}"
    );
}

#[test]
fn a_success_started_after_an_unseen_refusal_leaves_no_line_to_read() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.full);
    let (_, status_id) = offered(&harness)
        .into_iter()
        .find(|(name, _)| name == "In Progress")
        .unwrap();
    fake.fail_next(Call::EditIssue, JiraError::status(500, Vec::new()));
    let refused = fake.hold(Call::EditIssue);
    retitle(&harness, &epics.full, "Never kept");
    choose_epic(&harness, &epics.plain);
    refused.release();
    harness.settle();
    let read = fake.hold(Call::ReadIssue);
    choose_epic(&harness, &epics.full);
    harness.settle_until(|_| count(&harness, Call::Transitions) == 2);

    harness.send(Intent::PickStatus {
        key: epics.full.clone(),
        status_id,
    });
    harness.settle_until(|_| {
        count(&harness, Call::ReadStatus) == 1 && !epic_row(&harness, &epics.full).saving
    });
    read.release();
    harness.settle();

    assert_eq!(pane_view(&harness).status, "In Progress");
    assert_eq!(pane_view(&harness).failures, Vec::<String>::new());
}

#[test]
fn a_429_resends_an_edit_within_the_bound_and_never_a_transition() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.plain);
    for _ in 0..3 {
        fake.fail_next(Call::EditIssue, rate_limited(Some(1)));
    }

    retitle(&harness, &epics.plain, "Intake revamp");
    for sent in 1..4 {
        harness.advance(Duration::from_secs(10));
        harness.settle_until(|_| count(&harness, Call::EditIssue) > sent);
    }
    harness.settle_until(|_| !epic_row(&harness, &epics.plain).saving);

    assert_eq!(count(&harness, Call::EditIssue), 4);
    assert_eq!(summary(&fake, &epics.plain), "Intake revamp");

    fake.fail_next(Call::RunTransition, rate_limited(Some(1)));
    move_to(&harness, "In Progress");
    harness.advance(Duration::from_secs(60));

    assert_eq!(count(&harness, Call::RunTransition), 1);
    assert_eq!(pane_view(&harness).status, "To Do");
    assert_eq!(message_text(&harness), None);
}

#[test]
fn a_refusal_for_an_epic_no_longer_open_undoes_that_epic_alone() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.full);
    let stored_at = updated(&fake, &epics.full);
    fake.fail_next(Call::EditIssue, JiraError::status(500, Vec::new()));
    let held = fake.hold(Call::EditIssue);
    retitle(&harness, &epics.full, "Never kept");
    choose_epic(&harness, &epics.plain);
    let other: PaneView = pane_view(&harness);

    held.release();
    harness.settle();

    assert_eq!(pane_view(&harness), other);
    assert_eq!(epic_row(&harness, &epics.full).summary, "Full screen epic");
    assert_eq!(updated(&fake, &epics.full), stored_at);
    assert!(message_text(&harness).unwrap().contains(&epics.full));
    show(&harness, ViewKind::Issues);
    assert_eq!(
        row_view(&harness, &epics.child).epic.unwrap().summary,
        "Full screen epic"
    );
    show(&harness, ViewKind::Epics);
    choose_epic(&harness, &epics.full);
    let again = pane_view(&harness);
    assert_eq!(again.title.as_deref(), Some("Full screen epic"));
    assert_eq!(again.failures, ["Title not saved: HTTP 500".to_owned()]);
}

#[test]
fn every_edit_sends_one_screen_field_and_leaves_the_child_alone() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.full);
    let key = epics.full.clone();
    let child_at = updated(&fake, &epics.child);
    let section = children(&harness);
    assert!(matches!(section, ChildrenView::Listed { .. }));

    retitle(&harness, &key, "Intake revamp");
    describe(&harness, &key, "description", "Words");
    describe(&harness, &key, "environment", "Staging");
    pick(&harness, "Priority", "Highest");
    pick(&harness, "Assignee", MANAGER_NAME);
    open_field(&harness, "Labels");
    search(&harness, "intake");
    let label = list_labels(&harness).remove(0);
    choose(&harness, &label);
    harness.send(Intent::ClosePropertyControl);
    harness.send(Intent::ToggleEmptyFields);
    type_into(&harness, "Due date", "2027-02-01");
    move_to(&harness, "In Progress");

    let editable = [
        "summary",
        "description",
        "environment",
        "priority",
        "assignee",
        "labels",
        DUE,
    ];
    let sent = sent_fields(&harness);
    assert_eq!(sent.len(), editable.len(), "{sent:?}");
    for ((target, fields), expected) in sent.iter().zip(editable) {
        assert_eq!(
            (target, fields.as_slice()),
            (&key, &[expected.to_owned()][..])
        );
    }
    assert_eq!(count(&harness, Call::RunTransition), 1);
    assert_eq!(list_reads(&harness), 0);
    assert_eq!(children(&harness), section);
    assert_eq!(child_rows(&harness).len(), 1);
    assert_eq!(updated(&fake, &epics.child), child_at);
    assert_eq!(
        stored(&harness, &key, "assignee")["accountId"],
        json!(MANAGER_ID)
    );
    assert_eq!(
        epic_row(&harness, &key).assignee.as_deref(),
        Some(MANAGER_NAME)
    );
}

#[test]
fn a_field_off_the_screen_has_no_row_no_hint_and_a_dead_key() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.lean);
    assert_eq!(row_names(&harness), ["Status", "Reporter", "Due date"]);
    assert_eq!(hint_keys(&harness), ["S"]);

    for lead in [Lead::Priority, Lead::Assignee, Lead::Labels, Lead::Epic] {
        harness.send(Intent::OpenLead { lead });
    }

    assert!(properties(&harness).list.is_none());
    assert_eq!(fake.requests(), []);
    choose_epic(&harness, &epics.full);
    assert_eq!(hint_keys(&harness), ["S", "A", "P", "L"]);
}

#[test]
fn the_column_lists_the_leads_then_the_filled_fields_and_locks_what_it_cannot_edit() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.valued);
    assert_eq!(
        row_names(&harness),
        [
            "Status",
            "Priority",
            "Assignee",
            "Labels",
            "Reporter",
            "Due date",
            "Story Points"
        ]
    );
    assert_eq!(empty_line(&harness), None);

    choose_epic(&harness, &epics.cascade);
    assert!(named(&harness, "Root cause").locked);

    choose_epic(&harness, &epics.sprinted);
    assert_eq!(
        row_names(&harness),
        [
            "Status", "Priority", "Assignee", "Labels", "Reporter", "Sprint"
        ]
    );
    fake.clear_requests();
    let sprint = named(&harness, "Sprint");
    assert!(sprint.locked);
    assert_eq!(sprint.control, PropertyControl::None);
    open_field(&harness, "Sprint");
    assert!(properties(&harness).list.is_none());
    assert_eq!(fake.requests(), []);
    assert!(!row_names(&harness).iter().any(|name| name == "Epic"));
}

#[test]
fn an_empty_sprint_is_counted_with_the_empty_fields_and_stays_locked() {
    let (fake, epics) = world();
    fake.with_world(|world| {
        world.issue_mut(&epics.sprinted).unwrap().extra.clear();
    });
    let harness = open_on(&fake, "CASE", &epics.sprinted);

    assert_eq!(
        row_names(&harness),
        ["Status", "Priority", "Assignee", "Labels", "Reporter"]
    );
    assert_eq!(empty_line(&harness), Some("1 empty field".to_owned()));

    harness.send(Intent::ToggleEmptyFields);

    assert_eq!(row_names(&harness).last().unwrap(), "Sprint");
    assert!(named(&harness, "Sprint").locked);
}

#[test]
fn the_empty_fields_line_counts_the_other_empty_fields() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.one_empty);
    assert_eq!(empty_line(&harness), Some("1 empty field".to_owned()));

    choose_epic(&harness, &epics.full);
    assert_eq!(empty_line(&harness), Some("2 empty fields".to_owned()));
    assert!(!row_names(&harness).iter().any(|name| name == "Due date"));

    harness.send(Intent::ToggleEmptyFields);

    let names = row_names(&harness);
    assert_eq!(names[names.len() - 2..], ["Due date", "Reviewer"]);
    assert_eq!(
        empty_line(&harness),
        Some(copy::HIDE_EMPTY_FIELDS.to_owned())
    );
    open_field(&harness, "Reviewer");
    search(&harness, "Ana");
    choose(&harness, MANAGER_NAME);
    assert_eq!(
        value(&harness, "Reviewer"),
        Reading::Text(MANAGER_NAME.to_owned())
    );
}

#[test]
fn a_manager_walks_one_epic_to_done_in_each_project_style() {
    for key in ["CASE", "CASE1"] {
        let fake = FakeJira::mockup_world();
        let epics = project(&fake, key);
        let epic = epics.full.clone();
        let harness = open_on(&fake, key, &epic);

        retitle(&harness, &epic, "Intake revamp");
        describe(&harness, &epic, "description", "One sitting");
        pick(&harness, "Priority", "Highest");
        pick(&harness, "Assignee", MANAGER_NAME);
        move_to(&harness, "In Progress");

        let kept = |harness: &CoreHarness| {
            let pane = pane_view(harness);
            assert_eq!(pane.title.as_deref(), Some("Intake revamp"), "{key}");
            assert_eq!(pane.status, "In Progress", "{key}");
            assert_eq!(
                value(harness, "Priority"),
                Reading::Text("Highest".to_owned())
            );
            assert_eq!(
                value(harness, "Assignee"),
                Reading::Text(MANAGER_NAME.to_owned())
            );
            let row = epic_row(harness, &epic);
            assert_eq!(
                (
                    row.summary.as_str(),
                    row.status.as_str(),
                    row.assignee.as_deref()
                ),
                ("Intake revamp", "In Progress", Some(MANAGER_NAME))
            );
        };
        kept(&harness);
        harness.send(Intent::ClosePane);
        choose_epic(&harness, &epic);
        kept(&harness);

        let harness = harness.relaunch();
        harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::Main(_)));
        harness.advance(Duration::from_secs(600));
        show(&harness, ViewKind::Epics);
        assert_eq!(epics_view(&harness).project_key, key);
        choose_epic(&harness, &epic);
        kept(&harness);

        move_to(&harness, "Done");

        assert!(!epic_keys(&harness).contains(&epic), "{key}");
    }
}

#[test]
fn a_refresh_after_an_edit_shows_jiras_values() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.plain);
    retitle(&harness, &epics.plain, "Intake revamp");

    harness.send(Intent::Refresh);

    assert_eq!(epic_row(&harness, &epics.plain).summary, "Intake revamp");
    assert_eq!(pane_view(&harness).title.as_deref(), Some("Intake revamp"));
}

#[test]
fn no_refusal_line_holds_the_token() {
    let (fake, epics) = world();
    let harness = open_on(&fake, "CASE", &epics.plain);
    let echo = || JiraError::status(400, vec![format!("bad token {TEST_TOKEN}")]);
    fake.fail_next(Call::EditIssue, echo());
    retitle(&harness, &epics.plain, "Intake revamp");
    assert!(message_text(&harness).is_some());
    fake.fail_next(Call::RunTransition, echo());
    move_to(&harness, "In Progress");
    assert!(message_text(&harness).is_some());
    let held = fake.hold(Call::EditIssue);
    fake.fail_next(Call::EditIssue, echo());
    retitle(&harness, &epics.plain, "Intake revamp");
    select_project(&harness, "CASE1");
    held.release();
    harness.settle();
    select_project(&harness, "CASE");
    harness.settle();
    show(&harness, ViewKind::Epics);
    choose_epic(&harness, &epics.plain);

    assert_ne!(pane_view(&harness).failures, Vec::<String>::new());
    assert_no_token(&harness);
}
