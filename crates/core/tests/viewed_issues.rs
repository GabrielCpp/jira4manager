#![allow(clippy::unwrap_used)]

mod support;

use std::path::PathBuf;

use j4m_core::Intent;
use j4m_core::snapshot::{
    BoardTab, ListKind, PaletteContext, PaletteIntent, PaletteMode, PaneBody, PickerView,
    SectionKey, ViewKind,
};
use j4m_core::test_support::{
    CoreHarness, backlog_loaded, board_loaded, board_ready, drawn_columns, epics_listed,
    epics_open, jira_with_open_issues, show_backlog, show_board, show_tab,
};
use jira_api::JiraError;
use jira_api::local_jira::{Call, FAKE_EPOCH, FakeJira};
use jira_api::scenario::{
    EpicShape, attach_records, in_sprint, key_of, large_candidates, large_epic, sprint_mix_world,
    with_subtask,
};

use support::backlog::{move_to, single_active_after_the_board};
use support::create::{dialog, dialog_open, submit, type_id, type_summary};
use support::epics::{child_rows, choose_epic, epic_parts, show};
use support::settings::{copy_world, open_settings, settings_pane};
use support::{
    after_pause, describe, filter_by_text, load_more_of, main_view, message_text, requests_of,
    retitle, row_keys,
};

const NOTES: &str = "/home/ana/notes/jira";
const INDEX: &str = "epics/index.md";

fn on(harness: &CoreHarness) {
    open_settings(harness);
    harness.send(Intent::PressKeepCopy);
    harness.send(Intent::FolderPicked {
        folder: Some(PathBuf::from(NOTES)),
    });
    harness.settle();
}

fn back(harness: &CoreHarness) {
    harness.send(Intent::CloseSettings);
    harness.settle();
}

fn forget(harness: &CoreHarness) {
    harness.folder.clear_written();
}

fn paths(harness: &CoreHarness) -> Vec<String> {
    harness.folder.written_paths()
}

fn text(harness: &CoreHarness, path: &str) -> String {
    harness
        .folder
        .text_of(path)
        .unwrap_or_else(|| panic!("no file {path}: {:?}", paths(harness)))
}

fn files_of(harness: &CoreHarness, key: &str) -> Vec<String> {
    paths(harness)
        .into_iter()
        .filter(|path| path.contains(&format!("/{key}/")))
        .collect()
}

fn records(harness: &CoreHarness) -> Vec<String> {
    paths(harness)
        .into_iter()
        .filter(|path| path.ends_with("/record.md"))
        .collect()
}

fn stories(harness: &CoreHarness) -> Vec<String> {
    paths(harness)
        .into_iter()
        .filter(|path| path.ends_with("/story.md"))
        .collect()
}

fn once(paths: &[String]) {
    let mut sorted = paths.to_vec();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), paths.len(), "{paths:?}");
}

fn said_a_failure(harness: &CoreHarness) -> bool {
    message_text(harness).is_some_and(|text| text.contains("written") || text.contains("order"))
}

fn select(harness: &CoreHarness, key: &str) {
    harness.send(Intent::SelectIssue {
        key: key.to_owned(),
    });
    harness.settle();
}

fn jira_changes(fake: &FakeJira, key: &str, summary: &str) {
    fake.with_world(|world| {
        let later = world
            .issues
            .iter()
            .map(|issue| issue.updated)
            .max()
            .unwrap()
            + 3_600;
        let issue = world.issue_mut(key).unwrap();
        summary.clone_into(&mut issue.summary);
        issue.updated = later;
    });
}

fn jira_describes(fake: &FakeJira, key: &str, line: &str) {
    fake.with_world(|world| {
        world.issue_mut(key).unwrap().description = Some(serde_json::json!({
            "type": "doc",
            "version": 1,
            "content": [{"type": "paragraph", "content": [{"type": "text", "text": line}]}]
        }));
    });
}

fn epics_on(fake: &FakeJira) -> CoreHarness {
    let harness = epics_open(fake, "CASE");
    harness.settle_until(|snapshot| epics_listed(snapshot) > 0);
    harness.settle();
    on(&harness);
    back(&harness);
    forget(&harness);
    harness
}

fn world_with_children() -> (FakeJira, String) {
    let fake = copy_world();
    large_epic(
        &fake,
        "CASE",
        "Parent",
        EpicShape {
            children: 3,
            done_first: 0,
            done_all: 0,
        },
    );
    let epic = key_of(&fake, "Parent");
    (fake, epic)
}

#[test]
fn an_issues_answer_writes_a_story_for_an_issue_of_an_epic_and_a_record_for_one_without() {
    let (fake, epic) = world_with_children();
    let harness = epics_on(&fake);

    show(&harness, ViewKind::Issues);
    harness.settle();

    let held = stories(&harness);
    assert_eq!(held.len(), 3, "{:?}", paths(&harness));
    assert!(
        held.iter()
            .all(|path| path.starts_with(&format!("epics/{epic}/stories/CASE-")))
    );
    assert_ne!(records(&harness), Vec::<String>::new());
    assert!(text(&harness, &held[0]).starts_with("---\ntype: story\nid: CASE-"));
    assert!(text(&harness, &records(&harness)[0]).starts_with("---\ntype: record\nid: CASE-"));
    assert!(!said_a_failure(&harness));
    once(&paths(&harness));
}

#[test]
fn a_file_carries_jiras_updated_time() {
    let (fake, _) = world_with_children();
    let harness = epics_on(&fake);

    show(&harness, ViewKind::Issues);
    harness.settle();

    let file = text(&harness, &records(&harness)[0]);
    assert!(file.contains("\nupdated: 20"), "{file}");
}

#[test]
fn the_board_writes_each_card_it_lists() {
    let (fake, _) = sprint_mix_world();
    let harness = board_ready(&fake, "CASE");
    show(&harness, ViewKind::Epics);
    harness.settle();
    on(&harness);
    back(&harness);
    forget(&harness);

    show_board(&harness);
    board_loaded(&harness);

    assert!(!stories(&harness).is_empty(), "{:?}", paths(&harness));
    assert_ne!(records(&harness), Vec::<String>::new());
    once(&paths(&harness));
}

#[test]
fn the_backlog_writes_each_issue_it_lists() {
    let (fake, _) = sprint_mix_world();
    let harness = board_ready(&fake, "CASE");
    show(&harness, ViewKind::Epics);
    harness.settle();
    on(&harness);
    back(&harness);
    forget(&harness);

    show_board(&harness);
    board_loaded(&harness);
    forget(&harness);
    show_backlog(&harness);
    backlog_loaded(&harness);

    assert_ne!(paths(&harness), Vec::<String>::new());
    assert!(
        paths(&harness)
            .iter()
            .all(|path| path.ends_with("story.md") || path.ends_with("record.md")),
        "{:?}",
        paths(&harness)
    );
    once(&paths(&harness));
}

#[test]
fn the_board_turned_on_writes_the_cards_and_an_index_with_no_epic() {
    let (fake, _) = sprint_mix_world();
    let harness = board_ready(&fake, "CASE");
    show_board(&harness);
    board_loaded(&harness);
    let asked = fake.requests().len();

    on(&harness);

    let written = paths(&harness);
    assert_eq!(written.last().map(String::as_str), Some(INDEX));
    assert!(written.len() > 2, "{written:?}");
    assert_eq!(fake.requests().len(), asked);
}

#[test]
fn the_backlog_turned_on_writes_what_it_lists() {
    let (fake, _) = sprint_mix_world();
    let harness = board_ready(&fake, "CASE");
    show_board(&harness);
    board_loaded(&harness);
    show_backlog(&harness);
    backlog_loaded(&harness);

    on(&harness);

    let written = paths(&harness);
    assert_eq!(written.last().map(String::as_str), Some(INDEX));
    assert!(written.len() > 2, "{written:?}");
}

#[test]
fn a_return_to_a_view_writes_nothing_it_already_wrote() {
    let (fake, _) = world_with_children();
    let harness = epics_on(&fake);
    show(&harness, ViewKind::Issues);
    harness.settle();
    forget(&harness);

    show(&harness, ViewKind::Epics);
    harness.settle();
    show(&harness, ViewKind::Issues);
    harness.settle();

    assert_eq!(paths(&harness), Vec::<String>::new());
}

#[test]
fn a_refresh_writes_only_the_issue_jira_changed_without_its_description() {
    let (fake, _) = world_with_children();
    let harness = epics_on(&fake);
    show(&harness, ViewKind::Issues);
    harness.settle();
    let first = records(&harness);
    let target = first[0].clone();
    let key = target.split('/').nth(3).unwrap().to_owned();
    forget(&harness);

    jira_changes(&fake, &key, "Changed by Jira");
    harness.send(Intent::Refresh);
    harness.settle();

    assert_eq!(paths(&harness), std::slice::from_ref(&target));
    assert!(text(&harness, &target).contains("Changed by Jira"));
}

#[test]
fn opening_an_issue_adds_its_description_once() {
    let (fake, _) = world_with_children();
    let harness = epics_on(&fake);
    show(&harness, ViewKind::Issues);
    harness.settle();
    let target = records(&harness)[0].clone();
    let key = target.split('/').nth(3).unwrap().to_owned();
    jira_describes(&fake, &key, "First line");
    forget(&harness);

    select(&harness, &key);
    harness.settle();

    assert_eq!(paths(&harness), std::slice::from_ref(&target));
    let body = text(&harness, &target);
    assert!(body.contains("First line"), "{body}");

    forget(&harness);
    select(&harness, &key);
    harness.settle();

    assert_eq!(paths(&harness), Vec::<String>::new());
}

fn unranked_requests(fake: &FakeJira) -> usize {
    fake.requests()
        .iter()
        .filter(|request| !request.detail.contains("ORDER BY Rank ASC"))
        .count()
}

fn failure_line(harness: &CoreHarness) -> Option<String> {
    open_settings(harness);
    let line = settings_pane(harness).and_then(|pane| pane.write_failed);
    back(harness);
    line
}

#[test]
fn a_refused_file_is_said_in_settings_and_tried_again_at_the_next_answer() {
    let (fake, _) = world_with_children();
    let harness = epics_on(&fake);
    let first = {
        show(&harness, ViewKind::Issues);
        harness.settle();
        records(&harness)[0].clone()
    };
    let key = first.split('/').nth(3).unwrap().to_owned();
    jira_changes(&fake, &key, "Changed by Jira");
    harness.folder.refuse_writes(&first);
    harness.send(Intent::Refresh);
    harness.settle();

    assert_eq!(
        failure_line(&harness).as_deref(),
        Some("The copy can't be written to ~/notes/jira.")
    );
    assert!(settings_pane_on(&harness));
    assert!(!said_a_failure(&harness));
    forget(&harness);

    harness.folder.allow_writes(&first);
    harness.send(Intent::Refresh);
    harness.settle();

    assert_eq!(paths(&harness), [first]);
    assert_eq!(failure_line(&harness), None);
}

fn settings_pane_on(harness: &CoreHarness) -> bool {
    open_settings(harness);
    let on = settings_pane(harness).is_some_and(|pane| pane.on);
    back(harness);
    on
}

#[test]
fn an_answer_that_writes_nothing_keeps_the_failure_line() {
    let (fake, _) = world_with_children();
    let harness = epics_on(&fake);
    show(&harness, ViewKind::Issues);
    harness.settle();
    let first = records(&harness)[0].clone();
    let key = first.split('/').nth(3).unwrap().to_owned();
    jira_changes(&fake, &key, "Changed by Jira");
    harness.folder.refuse_writes(&first);
    harness.send(Intent::Refresh);
    harness.settle();
    assert!(failure_line(&harness).is_some());

    harness.send(Intent::Refresh);
    harness.settle();

    assert!(failure_line(&harness).is_some());
}

#[test]
fn the_children_of_an_epic_opened_after_turn_on_are_written_under_it() {
    let (fake, epic) = world_with_children();
    let harness = epics_on(&fake);

    choose_epic(&harness, &epic);
    harness.settle();

    let held = stories(&harness);
    assert_eq!(held.len(), 3, "{:?}", paths(&harness));
    assert!(
        held.iter()
            .all(|path| path.starts_with(&format!("epics/{epic}/stories/")))
    );
}

#[test]
fn turning_on_with_an_epics_pane_back_writes_its_children_with_no_further_answer() {
    let (fake, epic) = world_with_children();
    let harness = epics_open(&fake, "CASE");
    harness.settle_until(|snapshot| epics_listed(snapshot) > 0);
    harness.settle();
    let held = harness.folder.hold_judge();
    open_settings(&harness);
    harness.send(Intent::PressKeepCopy);
    harness.send(Intent::FolderPicked {
        folder: Some(PathBuf::from(NOTES)),
    });
    harness.send(Intent::CloseSettings);
    choose_epic(&harness, &epic);
    harness.settle();
    assert_eq!(paths(&harness), Vec::<String>::new());
    let asked = unranked_requests(&fake);

    held.release();
    harness.settle();

    assert_eq!(stories(&harness).len(), 3, "{:?}", paths(&harness));
    assert_eq!(unranked_requests(&fake), asked);
    assert!(paths(&harness).contains(&format!("epics/{epic}/epic.md")));
    assert_eq!(paths(&harness).last().map(String::as_str), Some(INDEX));
}

#[test]
fn the_candidates_of_add_existing_are_written_as_the_picker_lists_them() {
    let fake = FakeJira::mockup_world();
    large_candidates(&fake, "CASE", "Parent", 30);
    let epic = key_of(&fake, "Parent");
    let harness = epics_on(&fake);
    choose_epic(&harness, &epic);
    harness.settle();
    forget(&harness);

    harness.send(Intent::OpenAttachPicker);
    harness.settle_until(|_| {
        epic_parts(&harness)
            .picker
            .is_some_and(|picker| !picker.rows.is_empty())
    });
    harness.settle();

    assert!(!records(&harness).is_empty(), "{:?}", paths(&harness));
    once(&paths(&harness));
}

#[test]
fn a_long_list_is_written_page_by_page_and_load_more_writes_the_rest_once() {
    let fake = jira_with_open_issues("CASE", 1050);
    let harness = epics_on(&fake);

    show(&harness, ViewKind::Issues);
    harness.settle();

    let first = records(&harness);
    assert_eq!(first.len(), 1000);
    once(&paths(&harness));
    forget(&harness);

    load_more_of(&harness, ListKind::Open);
    harness.settle();

    assert_eq!(records(&harness).len(), 50);
    assert!(records(&harness).iter().all(|path| !first.contains(path)));
}

#[test]
fn a_filter_answer_writes_the_issue_not_seen_before_and_none_of_the_written() {
    let (fake, _) = world_with_children();
    let harness = epics_on(&fake);
    show(&harness, ViewKind::Issues);
    harness.settle();
    let seen = paths(&harness).len();
    forget(&harness);

    filter_by_text(&harness, "CASE");

    assert!(paths(&harness).len() < seen);
    once(&paths(&harness));
}

fn board_with_a_sub_task(parent: Option<&str>) -> (FakeJira, CoreHarness, String) {
    let (fake, _) = sprint_mix_world();
    with_subtask(&fake, "CASE");
    let sub = key_of(&fake, "Write the checklist");
    if let Some(parent) = parent {
        let parent = key_of(&fake, parent);
        fake.with_world(|world| world.issue_mut(&sub).unwrap().parent = Some(parent));
    }
    in_sprint(&fake, &sub, 14);
    let harness = board_ready(&fake, "CASE");
    show(&harness, ViewKind::Epics);
    harness.settle();
    on(&harness);
    back(&harness);
    forget(&harness);
    fake.clear_requests();
    (fake, harness, sub)
}

fn story_reads(fake: &FakeJira) -> Vec<String> {
    fake.requests()
        .into_iter()
        .filter(|request| request.detail.contains("key in ("))
        .map(|request| request.detail)
        .collect()
}

#[test]
fn a_sub_task_of_a_story_no_view_listed_reads_the_story_once_and_follows_its_epic() {
    let (fake, harness, sub) = board_with_a_sub_task(None);

    show_board(&harness);
    board_loaded(&harness);

    assert_eq!(story_reads(&fake).len(), 1, "{:?}", story_reads(&fake));
    assert!(paths(&harness).contains(&format!("backlogs/CASE/sub-task/{sub}/record.md")));
}

#[test]
fn a_sub_task_of_a_story_in_the_same_answer_reads_nothing_and_goes_under_the_epic() {
    let (fake, harness, sub) = board_with_a_sub_task(Some("Reassign a case from the review queue"));

    show_board(&harness);
    board_loaded(&harness);

    assert_eq!(story_reads(&fake), Vec::<String>::new());
    let epic = paths(&harness)
        .iter()
        .find(|path| path.ends_with("/story.md"))
        .cloned()
        .unwrap();
    let epic = epic.split('/').nth(1).unwrap().to_owned();
    assert!(paths(&harness).contains(&format!("epics/{epic}/stories/{sub}/story.md")));
}

#[test]
fn a_story_read_that_fails_costs_only_the_sub_task_and_it_is_written_at_the_next_answer() {
    let (fake, harness, sub) = board_with_a_sub_task(None);
    fake.fail_where(
        Call::SearchEpics,
        "key in (CASE-1) ORDER BY key ASC",
        JiraError::Unreachable,
    );

    show_board(&harness);
    board_loaded(&harness);

    assert!(!said_a_failure(&harness));
    assert!(!paths(&harness).iter().any(|path| path.contains(&sub)));
    assert_ne!(paths(&harness), Vec::<String>::new());

    harness.send(Intent::Refresh);
    harness.settle();

    assert!(paths(&harness).contains(&format!("backlogs/CASE/sub-task/{sub}/record.md")));
}

#[test]
fn go_to_issue_writes_nothing_until_a_match_is_opened() {
    let (fake, _) = world_with_children();
    let harness = epics_on(&fake);
    harness.send(Intent::Palette(PaletteIntent::Open {
        context: PaletteContext::default(),
        mode: PaletteMode::Issues,
    }));
    let revision = main_view(&harness).palette.unwrap().revision;
    harness.send(Intent::Palette(PaletteIntent::Search {
        text: "CASE".to_owned(),
        revision,
    }));
    after_pause(&harness);
    harness.settle();

    assert_eq!(paths(&harness), Vec::<String>::new());

    harness.send(Intent::Palette(PaletteIntent::ChooseHighlighted));
    harness.settle();

    assert_eq!(paths(&harness).len(), 1, "{:?}", paths(&harness));
}

fn turn_on_held(harness: &CoreHarness, then: impl FnOnce(&CoreHarness)) {
    let held = harness.folder.hold_judge();
    open_settings(harness);
    harness.send(Intent::PressKeepCopy);
    harness.send(Intent::FolderPicked {
        folder: Some(PathBuf::from(NOTES)),
    });
    harness.send(Intent::CloseSettings);
    then(harness);
    harness.settle();
    assert_eq!(paths(harness), Vec::<String>::new());
    held.release();
    harness.settle();
}

fn create_child(fake: &FakeJira, harness: &CoreHarness, summary: &str) {
    harness.send(Intent::OpenChildCreate {
        opener: Some("epic-new-child".to_owned()),
    });
    harness.settle_until(|_| dialog(harness).can_create());
    harness.send(Intent::ChooseCreateType {
        id: type_id(fake, "CASE", |kind| kind.name == "Task"),
    });
    harness.settle_until(|_| dialog(harness).can_create());
    type_summary(harness, summary);
    submit(harness);
    harness.settle_until(|_| !dialog_open(harness));
    harness.settle();
}

fn attach(harness: &CoreHarness, key: &str) {
    harness.send(Intent::OpenAttachPicker);
    harness.settle();
    harness.send(Intent::ChooseAttachRow {
        token: key.to_owned(),
    });
    harness.settle();
}

fn holds_a_story_titled(harness: &CoreHarness, epic: &str, summary: &str) -> bool {
    stories(harness).iter().any(|path| {
        path.starts_with(&format!("epics/{epic}/stories/")) && text(harness, path).contains(summary)
    })
}

#[test]
fn a_child_created_in_an_open_epic_is_written_under_it() {
    let (fake, epic) = world_with_children();
    let harness = epics_on(&fake);
    choose_epic(&harness, &epic);
    harness.settle();
    forget(&harness);

    create_child(&fake, &harness, "Brand new child");

    assert!(
        holds_a_story_titled(&harness, &epic, "Brand new child"),
        "{:?}",
        paths(&harness)
    );
}

#[test]
fn an_epic_created_with_the_copy_on_is_written_before_any_list_answers() {
    let (fake, _) = world_with_children();
    let harness = epics_on(&fake);
    harness.send(Intent::OpenEpicCreate {
        opener: Some("epics-new-epic".to_owned()),
    });
    harness.settle_until(|_| dialog(&harness).can_create());
    type_summary(&harness, "Brand new epic");
    let held = [
        Call::ReadIssue,
        Call::SearchEpics,
        Call::SearchDoneEpics,
        Call::SearchEpicRows,
        Call::SearchChildren,
        Call::SearchProgress,
    ]
    .map(|call| fake.hold(call));

    submit(&harness);
    harness.settle_until(|_| !dialog_open(&harness));
    harness.settle();

    let written: Vec<String> = paths(&harness)
        .into_iter()
        .filter(|path| path.ends_with("/epic.md"))
        .filter(|path| text(&harness, path).contains("Brand new epic"))
        .collect();
    assert_eq!(written.len(), 1, "{:?}", paths(&harness));
    for held in held {
        held.release();
    }
}

#[test]
fn turning_on_writes_a_child_created_and_still_on_screen() {
    let (fake, epic) = world_with_children();
    let harness = epics_open(&fake, "CASE");
    harness.settle_until(|snapshot| epics_listed(snapshot) > 0);
    harness.settle();

    turn_on_held(&harness, |harness| {
        choose_epic(harness, &epic);
        harness.settle();
        create_child(&fake, harness, "Brand new child");
    });

    assert!(
        holds_a_story_titled(&harness, &epic, "Brand new child"),
        "{:?}",
        paths(&harness)
    );
}

fn attach_world() -> (FakeJira, String, String) {
    let fake = FakeJira::mockup_world();
    let records = attach_records(&fake).case;
    (fake, records.first, records.loose[0].clone())
}

fn summary_of(fake: &FakeJira, key: &str) -> String {
    fake.with_world(|world| world.issue_mut(key).unwrap().summary.clone())
}

fn assert_attached_under_its_title(harness: &CoreHarness, epic: &str, key: &str, summary: &str) {
    let story = format!("epics/{epic}/stories/{key}/story.md");
    assert!(paths(harness).contains(&story), "{:?}", paths(harness));
    let written = text(harness, &story);
    assert!(written.contains(summary), "{written}");
}

#[test]
fn a_child_attached_with_the_copy_on_is_written_under_the_epic() {
    let (fake, epic, loose) = attach_world();
    let harness = epics_on(&fake);
    choose_epic(&harness, &epic);
    harness.settle();

    attach(&harness, &loose);

    let summary = summary_of(&fake, &loose);
    assert_attached_under_its_title(&harness, &epic, &loose, &summary);
    let drawn = child_rows(&harness)
        .into_iter()
        .find(|row| row.key == loose)
        .unwrap();
    assert_eq!(drawn.summary, summary);
}

#[test]
fn turning_on_writes_a_child_attached_and_still_on_screen() {
    let (fake, epic, loose) = attach_world();
    let harness = epics_open(&fake, "CASE");
    harness.settle_until(|snapshot| epics_listed(snapshot) > 0);
    harness.settle();

    turn_on_held(&harness, |harness| {
        choose_epic(harness, &epic);
        harness.settle();
        attach(harness, &loose);
    });

    assert_attached_under_its_title(&harness, &epic, &loose, &summary_of(&fake, &loose));
}

#[test]
fn an_attached_child_jira_reports_with_no_parent_is_recorded_under_its_title() {
    let (fake, epic, loose) = attach_world();
    let harness = epics_on(&fake);
    choose_epic(&harness, &epic);
    harness.settle();
    let read = fake.hold_on(Call::ReadRow, &loose);
    attach(&harness, &loose);
    forget(&harness);

    fake.with_world(|world| world.issue_mut(&loose).unwrap().parent = None);
    read.release();
    harness.settle();

    let record = format!("backlogs/CASE/bug/{loose}/record.md");
    assert_eq!(files_of(&harness, &loose), vec![record.clone()]);
    assert!(text(&harness, &record).contains(&summary_of(&fake, &loose)));
}

#[test]
fn turning_on_writes_a_card_moved_onto_the_board() {
    let (fake, mix, harness) = single_active_after_the_board();
    let key = mix.keys[6].clone();
    move_to(&harness, &key, SectionKey::Sprint(14));
    harness.settle();
    fake.fail_next(Call::BoardIssues, JiraError::Unreachable);
    harness.send(show_tab(BoardTab::Board));
    board_loaded(&harness);
    assert!(
        drawn_columns(&harness)
            .iter()
            .any(|(_, cards)| cards.contains(&key))
    );

    on(&harness);

    assert_eq!(
        files_of(&harness, &key),
        vec![format!("backlogs/CASE/task/{key}/record.md")]
    );
}

#[test]
fn a_title_read_later_by_the_pane_does_not_date_the_older_title_a_list_holds() {
    let (fake, _) = world_with_children();
    let harness = epics_open(&fake, "CASE");
    harness.settle_until(|snapshot| epics_listed(snapshot) > 0);
    harness.settle();
    show(&harness, ViewKind::Issues);
    harness.settle();
    let key = row_keys(&harness)[0].clone();
    jira_changes(&fake, &key, "Renamed in Jira");
    select(&harness, &key);

    on(&harness);
    back(&harness);
    harness.send(Intent::Refresh);
    harness.settle();

    assert!(
        paths(&harness)
            .iter()
            .any(|path| path.contains(&format!("/{key}/"))
                && text(&harness, path).contains("Renamed in Jira")),
        "{:?}",
        paths(&harness)
    );
}

fn issues_open_with_the_copy_off() -> (FakeJira, CoreHarness, Vec<String>) {
    let (fake, _) = world_with_children();
    let harness = epics_open(&fake, "CASE");
    harness.settle_until(|snapshot| epics_listed(snapshot) > 0);
    harness.settle();
    show(&harness, ViewKind::Issues);
    harness.settle();
    let keys = row_keys(&harness);
    (fake, harness, keys)
}

fn story_of<'a>(paths: &'a [String], key: &str) -> &'a str {
    paths
        .iter()
        .find(|path| path.contains(&format!("/{key}/")))
        .unwrap_or_else(|| panic!("{key} is not in {paths:?}"))
}

#[test]
fn an_edit_made_on_a_computer_ahead_of_jira_does_not_block_the_description() {
    let (fake, harness, keys) = issues_open_with_the_copy_off();
    harness.clock.set_now_unix(FAKE_EPOCH + 365 * 86_400);
    jira_describes(&fake, &keys[0], "Described in Jira");
    select(&harness, &keys[0]);
    retitle(&harness, &keys[0], "Retitled here");
    harness.settle();
    on(&harness);
    back(&harness);

    select(&harness, &keys[1]);
    select(&harness, &keys[0]);

    let held = paths(&harness);
    let written = text(&harness, story_of(&held, &keys[0]));
    assert!(written.contains("Described in Jira"), "{written}");
}

#[test]
fn turning_on_writes_the_newest_words_of_an_issue_an_older_list_row_still_holds() {
    let (fake, harness, keys) = issues_open_with_the_copy_off();
    jira_changes(&fake, &keys[0], "Renamed in Jira");
    select(&harness, &keys[0]);

    on(&harness);
    back(&harness);

    let held = paths(&harness);
    let written = text(&harness, story_of(&held, &keys[0]));
    assert!(written.contains("Renamed in Jira"), "{written}");
}

#[test]
fn a_child_jira_moved_is_written_under_the_epic_that_lists_it() {
    let (fake, epic) = world_with_children();
    large_epic(
        &fake,
        "CASE",
        "Other",
        EpicShape {
            children: 1,
            done_first: 0,
            done_all: 0,
        },
    );
    let other = key_of(&fake, "Other");
    let harness = epics_on(&fake);
    show(&harness, ViewKind::Issues);
    harness.settle();
    let child = fake.with_world(|world| {
        world
            .issues
            .iter()
            .find(|issue| issue.parent.as_deref() == Some(epic.as_str()))
            .unwrap()
            .key
            .clone()
    });
    jira_changes(&fake, &child, "Moved in Jira");
    fake.with_world(|world| world.issue_mut(&child).unwrap().parent = Some(other.clone()));
    show(&harness, ViewKind::Epics);
    harness.settle();

    choose_epic(&harness, &other);
    harness.settle();

    let moved = format!("epics/{other}/stories/{child}/story.md");
    assert!(paths(&harness).contains(&moved), "{:?}", paths(&harness));
}

#[test]
fn turning_on_writes_a_candidate_a_refused_attach_put_back_in_the_picker() {
    let (fake, epic, loose) = attach_world();
    let harness = epics_open(&fake, "CASE");
    harness.settle_until(|snapshot| epics_listed(snapshot) > 0);
    harness.settle();

    turn_on_held(&harness, |harness| {
        choose_epic(harness, &epic);
        harness.settle();
        fake.refuse_next_on(Call::EditIssue, &loose, 403);
        let held = fake.hold_on(Call::EditIssue, &loose);
        attach(harness, &loose);
        harness.send(Intent::OpenAttachPicker);
        harness.settle();
        held.release();
    });

    assert_eq!(
        files_of(&harness, &loose),
        vec![format!("backlogs/CASE/bug/{loose}/record.md")]
    );
}

#[test]
fn a_saved_title_whose_read_back_failed_reaches_the_file_with_the_next_answer() {
    let (fake, harness, keys) = issues_open_with_the_copy_off();
    on(&harness);
    back(&harness);
    select(&harness, &keys[0]);
    let filed = |harness: &CoreHarness| text(harness, story_of(&paths(harness), &keys[0]));
    let before = filed(&harness);
    let refused = JiraError::Status {
        code: 500,
        messages: Vec::new(),
        fields: Vec::new(),
    };
    fake.fail_next(Call::ReadSummary, refused);

    retitle(&harness, &keys[0], "Retitled here");
    harness.settle();

    assert_eq!(requests_of(&harness, Call::ReadSummary).len(), 1);
    assert_eq!(filed(&harness), before);
    harness.send(Intent::Refresh);
    harness.settle();
    let written = filed(&harness);
    assert!(written.contains("Retitled here"), "{written}");
}

fn move_to_status(harness: &CoreHarness, key: &str, status: &str) {
    let PaneBody::Shown {
        picker: PickerView::Ready { options, .. },
        ..
    } = main_view(harness).pane.unwrap().body
    else {
        panic!("{key} offers no status");
    };
    let option = options.into_iter().find(|option| option.name == status);
    harness.send(Intent::PickStatus {
        key: key.to_owned(),
        status_id: option.unwrap().status_id,
    });
}

#[test]
fn every_save_jira_reads_back_is_filed_with_no_further_answer() {
    let (fake, epic) = world_with_children();
    let harness = epics_on(&fake);
    choose_epic(&harness, &epic);
    harness.settle();
    let child = child_rows(&harness)[0].key.clone();
    let story = format!("epics/{epic}/stories/{child}/story.md");
    let filed = |harness: &CoreHarness| text(harness, &story);
    harness.send(Intent::OpenChild { key: child.clone() });
    harness.settle();

    retitle(&harness, &child, "Retitled here");
    harness.settle();
    assert!(filed(&harness).contains("Retitled here"), "title");

    describe(&harness, &child, "description", "Described here");
    harness.settle();
    assert!(filed(&harness).contains("Described here"), "description");

    move_to_status(&harness, &child, "Done");
    harness.settle();
    assert!(
        filed(&harness).contains("status: \"Done\""),
        "{}",
        filed(&harness)
    );

    harness.send(Intent::ClosePane);
    choose_epic(&harness, &epic);
    harness.settle();
    forget(&harness);
    retitle(&harness, &epic, "Retitled epic");
    harness.settle();
    let epic_file = text(&harness, &format!("epics/{epic}/epic.md"));
    assert!(epic_file.contains("Retitled epic"), "{epic_file}");
    let index = text(&harness, INDEX);
    assert!(index.contains("Retitled epic"), "{index}");

    harness.send(Intent::RemoveChild {
        key: child.clone(),
        keyboard: false,
    });
    harness.settle();
    let record = files_of(&harness, &child)
        .into_iter()
        .find(|path| path.starts_with("backlogs/"));
    let record = text(&harness, &record.expect("the removed child has no record"));
    assert!(record.contains("Retitled here"), "{record}");
}
