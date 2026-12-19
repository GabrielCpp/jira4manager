#![allow(clippy::unwrap_used)]

mod support;

use std::path::PathBuf;

use j4m_core::snapshot::{
    BoardIntent, BoardTab, ListKind, PaletteContext, PaletteIntent, PaletteMode, PaneBody,
    PaneView, PickerView, SectionKey, ViewKind,
};
use j4m_core::test_support::{
    CoreHarness, backlog_loaded, backlog_open, board_loaded, board_ready, drawn_columns,
    epics_listed, epics_open, jira_with_open_issues, show_backlog, show_board, show_tab,
};
use j4m_core::{Intent, copy};
use jira_api::local_jira::{Call, Ending, FAKE_EPOCH, FakeJira, Held};
use jira_api::scenario::{
    EpicShape, attach_records, card_move_rank, in_sprint, kanban_rank, key_of, large_candidates,
    large_epic, set_status, sprint_mix_world, with_subtask,
};
use jira_api::world::format_time;
use jira_api::{FieldError, JiraError};

use support::backlog::{move_to, single_active_after_the_board};
use support::create::{dialog, dialog_open, submit, type_id, type_summary};
use support::epics::{child_rows, choose_epic, epic_parts, show};
use support::property::{choose, details, done, open_field, pairs, token_of, value};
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

fn updated_line(text: &str) -> String {
    text.lines()
        .find(|line| line.starts_with("updated: "))
        .unwrap()
        .to_owned()
}

fn jira_updated(fake: &FakeJira, key: &str) -> String {
    let updated = fake.with_world(|world| world.issue_mut(key).unwrap().updated);
    format!("updated: {}", format_time(updated))
}

fn two_epics() -> (FakeJira, String, String, String) {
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
    let child = fake.with_world(|world| {
        world
            .issues
            .iter()
            .find(|issue| issue.parent.as_deref() == Some(epic.as_str()))
            .unwrap()
            .key
            .clone()
    });
    jira_describes(&fake, &child, "Why it matters");
    (fake, epic, other, child)
}

fn described_in_the_pane(fake: &FakeJira, child: &str) -> CoreHarness {
    let harness = epics_on(fake);
    show(&harness, ViewKind::Issues);
    harness.settle();
    select(&harness, child);
    forget(&harness);
    harness
}

fn put_under(harness: &CoreHarness, label: &str) {
    open_field(harness, "Epic");
    harness.settle();
    choose(harness, label);
    done(harness, "Epic");
    harness.settle();
}

fn story_in(epic: &str, key: &str) -> String {
    format!("epics/{epic}/stories/{key}/story.md")
}

#[test]
fn picking_the_epic_the_issue_has_sends_nothing_and_writes_nothing() {
    let (fake, epic, _, child) = two_epics();
    let harness = described_in_the_pane(&fake, &child);

    put_under(&harness, &format!("{epic} Parent"));

    assert_eq!(details(&harness, Call::EditIssue), pairs(&[]));
    assert_eq!(paths(&harness), Vec::<String>::new());
}

#[test]
fn an_epic_never_read_back_is_sent_again_when_picked_again() {
    for to_another_epic in [true, false] {
        let (fake, _, other, child) = two_epics();
        let harness = described_in_the_pane(&fake, &child);
        let label = if to_another_epic {
            format!("{other} Other")
        } else {
            "No epic".to_owned()
        };
        fake.refuse_next_on(Call::ReadContent, &child, 500);
        put_under(&harness, &label);
        assert_eq!(files_of(&harness, &child), Vec::<String>::new());

        put_under(&harness, &label);

        assert_eq!(details(&harness, Call::EditIssue).len(), 2, "{label}");
        let moved = if to_another_epic {
            story_in(&other, &child)
        } else {
            format!("backlogs/CASE/bug/{child}/record.md")
        };
        assert_eq!(
            files_of(&harness, &child),
            std::slice::from_ref(&moved),
            "{label}"
        );
        assert!(text(&harness, &moved).contains("Why it matters"));
    }
}

#[test]
fn the_ticked_epic_of_a_pane_is_not_sent_over_a_teammates_move() {
    for (ticked_epic, unread_write) in [(true, false), (false, false), (true, true), (false, true)]
    {
        let (fake, epic, other, child) = two_epics();
        if !ticked_epic && !unread_write {
            fake.with_world(|world| world.issue_mut(&child).unwrap().parent = None);
        }
        let harness = described_in_the_pane(&fake, &child);
        let ticked = if ticked_epic {
            format!("{epic} Parent")
        } else {
            "No epic".to_owned()
        };
        if unread_write {
            if ticked_epic {
                put_under(&harness, "No epic");
            }
            fake.refuse_next_on(Call::ReadContent, &child, 500);
            put_under(&harness, &ticked);
        }
        let sent = details(&harness, Call::EditIssue).len();
        fake.with_world(|world| {
            let now = world.tick();
            let issue = world.issue_mut(&child).unwrap();
            issue.parent = Some(other.clone());
            issue.updated = now;
        });
        harness.send(Intent::Refresh);
        harness.settle();

        put_under(&harness, &ticked);

        let case = format!("epic ticked: {ticked_epic}, after an unread write: {unread_write}");
        assert_eq!(details(&harness, Call::EditIssue).len(), sent, "{case}");
        assert_eq!(
            fake.with_world(|world| world.issue_mut(&child).unwrap().parent.clone()),
            Some(other),
            "{case}"
        );
    }
}

#[test]
fn a_change_of_epic_in_the_pane_writes_the_new_place_with_the_description() {
    let (fake, epic, other, child) = two_epics();
    let harness = epics_on(&fake);
    show(&harness, ViewKind::Issues);
    harness.settle();
    select(&harness, &child);
    let before = updated_line(&text(&harness, &story_in(&epic, &child)));
    forget(&harness);

    put_under(&harness, &format!("{other} Other"));

    let story = text(&harness, &story_in(&other, &child));
    assert!(story.starts_with(&format!("---\ntype: story\nid: {child}\n")));
    assert!(story.contains("Why it matters"), "{story}");
    assert_ne!(updated_line(&story), before);
    assert_eq!(updated_line(&story), jira_updated(&fake, &child));
    assert_eq!(paths(&harness), [story_in(&other, &child)]);
    forget(&harness);

    put_under(&harness, "No epic");

    let written = paths(&harness);
    assert_eq!(written, files_of(&harness, &child));
    assert_eq!(written.len(), 1, "{written:?}");
    assert!(written[0].ends_with("/record.md"), "{written:?}");
    let record = text(&harness, &written[0]);
    assert!(record.contains("Why it matters"), "{record}");
    assert_eq!(updated_line(&record), jira_updated(&fake, &child));
}

#[test]
fn a_change_of_epic_in_the_pane_at_an_unchanged_updated_time_moves_the_file() {
    let (fake, _, other, child) = two_epics();
    let harness = described_in_the_pane(&fake, &child);
    open_field(&harness, "Epic");
    harness.settle();
    let choice = Intent::ChoosePropertyRow {
        token: token_of(&harness, &format!("{other} Other")),
    };

    confirmed_at_an_unchanged_updated_time(&fake, &harness, &child, choice, Call::ReadContent);

    let moved = story_in(&other, &child);
    assert_eq!(paths(&harness), std::slice::from_ref(&moved));
    let story = text(&harness, &moved);
    assert!(story.contains("Why it matters"), "{story}");
    assert_eq!(updated_line(&story), jira_updated(&fake, &child));
}

fn jira_converts(fake: &FakeJira, key: &str, kind: &str, parent: Option<&str>) {
    jira_changes(fake, key, "Converted");
    fake.with_world(|world| {
        for issue in &mut world.issues {
            if issue.parent.as_deref() == Some(key) {
                issue.parent = None;
            }
        }
        let issue = world.issue_mut(key).unwrap();
        kind.clone_into(&mut issue.issue_type);
        issue.parent = parent.map(str::to_owned);
    });
}

fn palette_found(harness: &CoreHarness, words: &str) {
    harness.send(Intent::Palette(PaletteIntent::Open {
        context: PaletteContext::default(),
        mode: PaletteMode::Issues,
    }));
    let revision = main_view(harness).palette.unwrap().revision;
    harness.send(Intent::Palette(PaletteIntent::Search {
        text: words.to_owned(),
        revision,
    }));
    after_pause(harness);
    harness.settle();
}

fn searched(harness: &CoreHarness, words: &str) {
    palette_found(harness, words);
    harness.send(Intent::Palette(PaletteIntent::Close));
    harness.settle();
}

#[test]
fn an_epic_jira_made_another_kind_is_filed_as_that_kind() {
    for (seen, under_an_epic) in [
        ("listed", true),
        ("listed", false),
        ("opened", true),
        ("read in its pane", true),
        ("read in its pane", false),
        ("searched then edited", false),
    ] {
        let case = format!("{seen}, under an epic: {under_an_epic}");
        let (fake, epic, other, _) = two_epics();
        let harness = epics_on(&fake);
        if seen == "opened" || seen == "searched then edited" {
            choose_epic(&harness, &epic);
            harness.settle();
        }
        let (kind, parent, filed) = if under_an_epic {
            ("Story", Some(other.as_str()), story_in(&other, &epic))
        } else {
            ("Task", None, format!("backlogs/CASE/task/{epic}/record.md"))
        };
        jira_converts(&fake, &epic, kind, parent);
        forget(&harness);

        match seen {
            "read in its pane" => choose_epic(&harness, &epic),
            "searched then edited" => {
                searched(&harness, "Converted");
                open_field(&harness, "Priority");
                harness.settle();
                choose(&harness, "High");
                done(&harness, "Priority");
            }
            _ => show(&harness, ViewKind::Issues),
        }
        harness.settle();

        assert_eq!(
            files_of(&harness, &epic),
            std::slice::from_ref(&filed),
            "{case}"
        );

        show(&harness, ViewKind::Epics);
        harness.settle();
        harness.send(Intent::Refresh);
        harness.settle();

        assert_eq!(
            files_of(&harness, &epic),
            std::slice::from_ref(&filed),
            "{case}"
        );
        let index = text(&harness, INDEX);
        assert!(
            !index.contains(&format!("{epic}/epic.md")),
            "{case}: {index}"
        );
    }
}

fn go_to(harness: &CoreHarness, key: &str) {
    palette_found(harness, key);
    harness.send(Intent::Palette(PaletteIntent::ChooseHighlighted));
    harness.settle();
}

#[test]
fn an_issue_jira_made_an_epic_is_filed_and_opened_as_one() {
    for seen in ["listed", "read in its pane", "searched"] {
        for under_an_epic in [true, false] {
            for read_again in ["listed by the Epics view", "opened by its key"] {
                let case = format!("{seen}, under an epic: {under_an_epic}, then {read_again}");
                let (fake, _, _, child) = two_epics();
                if !under_an_epic {
                    fake.with_world(|world| world.issue_mut(&child).unwrap().parent = None);
                }
                let harness = epics_on(&fake);
                if seen == "searched" {
                    searched(&harness, &child);
                } else {
                    show(&harness, ViewKind::Issues);
                    harness.settle();
                    if seen == "read in its pane" {
                        select(&harness, &child);
                    }
                }
                jira_converts(&fake, &child, "Epic", None);
                forget(&harness);

                if read_again == "opened by its key" {
                    go_to(&harness, &child);
                } else {
                    show(&harness, ViewKind::Epics);
                    harness.settle();
                    harness.send(Intent::Refresh);
                    harness.settle();
                }

                let filed = format!("epics/{child}/epic.md");
                assert_eq!(
                    files_of(&harness, &child),
                    std::slice::from_ref(&filed),
                    "{case}"
                );
                if read_again == "listed by the Epics view" {
                    let index = text(&harness, INDEX);
                    assert!(
                        index.contains(&format!("{child}/epic.md")),
                        "{case}: {index}"
                    );
                    assert_eq!(
                        ranked_epic_types(&fake),
                        [type_id(&fake, "CASE", |kind| kind.hierarchy_level == Some(1))],
                        "{case}"
                    );
                }

                go_to(&harness, &child);

                let pane = main_view(&harness).pane.unwrap();
                assert_eq!(pane.key, child, "{case}");
                assert!(pane.epic_parts.is_some(), "{case}: an issue pane");
            }
        }
    }
}

fn ranked_epic_types(fake: &FakeJira) -> Vec<String> {
    let requests = fake.requests();
    let detail = requests
        .iter()
        .rev()
        .map(|request| request.detail.as_str())
        .find(|detail| detail.contains("ORDER BY Rank ASC") && detail.contains("issuetype in ("))
        .unwrap();
    let (_, listed) = detail.split_once("issuetype in (").unwrap();
    let (ids, _) = listed.split_once(')').unwrap();
    ids.split(", ").map(str::to_owned).collect()
}

#[test]
fn a_status_saved_in_the_open_pane_of_an_epic_jira_made_a_task_stays_when_its_read_back_fails() {
    let (fake, epic, _, _) = two_epics();
    let harness = epics_on(&fake);
    choose_epic(&harness, &epic);
    harness.settle();
    jira_converts(&fake, &epic, "Task", None);
    searched(&harness, "Converted");
    fake.fail_next(Call::ReadStatus, JiraError::status(500, Vec::new()));

    move_to_status(&harness, &epic, "In Progress");
    harness.settle();

    let pane = main_view(&harness).pane.unwrap();
    assert!(pane.epic_parts.is_some(), "an issue pane");
    assert_eq!(pane.status, "In Progress");
}

#[test]
fn a_status_saved_in_the_issue_pane_of_an_issue_jira_made_an_epic_counts_the_epics_again() {
    let (fake, epic, _, child) = two_epics();
    let harness = epics_on(&fake);
    choose_epic(&harness, &epic);
    harness.settle();
    harness.send(Intent::OpenChild { key: child.clone() });
    harness.settle();
    jira_converts(&fake, &child, "Epic", None);
    searched(&harness, "Converted");
    let counted = requests_of(&harness, Call::SearchProgress).len();

    move_to_status(&harness, &child, "In Progress");
    harness.settle();

    assert!(main_view(&harness).pane.unwrap().epic_parts.is_none());
    assert!(requests_of(&harness, Call::SearchProgress).len() > counted);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MadeIn {
    EpicPane,
    IssuePane,
    Card,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TargetKind {
    Epic,
    Task,
}

impl TargetKind {
    fn opposite(self) -> Self {
        match self {
            Self::Epic => Self::Task,
            Self::Task => Self::Epic,
        }
    }

    fn jira_name(self) -> &'static str {
        match self {
            Self::Epic => "Epic",
            Self::Task => "Task",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Refused,
    RefusedForFields,
    Accepted,
    ReadBackFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Meanwhile {
    Stays,
    Closes,
    OpensAnother,
    Reopens,
    SavesAnotherFieldAsTheOtherKind,
}

enum Refusal {
    Rejected(JiraError),
    ScreenFields,
}

fn refused_error() -> JiraError {
    JiraError::status(500, vec!["Jira refused the transition.".to_owned()])
}

fn read_back_error() -> JiraError {
    JiraError::status(500, Vec::new())
}

struct Saving {
    made: MadeIn,
    fake: FakeJira,
    harness: CoreHarness,
    key: String,
    other: String,
}

fn fail_edit_while_leaving(fake: &FakeJira, harness: &CoreHarness, key: &str, title: &str) {
    let edits_before = requests_of(harness, Call::EditIssue).len();
    let before_toast = message_text(harness);
    fake.fail_next_on(Call::EditIssue, key, refused_error());
    let held = fake.hold_on(Call::EditIssue, key);
    retitle(harness, key, title);
    harness.settle();
    let edits = requests_of(harness, Call::EditIssue);
    assert_eq!(
        edits.len(),
        edits_before + 1,
        "retitle should send an EditIssue request for {key}"
    );
    assert_eq!(edits[edits_before].target, key);
    assert_eq!(edits[edits_before].ending, Ending::Open);
    assert_eq!(message_text(harness), before_toast);
    harness.send(Intent::ClosePane);
    harness.settle();
    let edits = requests_of(harness, Call::EditIssue);
    assert_eq!(edits[edits_before].ending, Ending::Open);
    assert_eq!(message_text(harness), before_toast);
    held.release();
    harness.settle();
    let edits = requests_of(harness, Call::EditIssue);
    assert_eq!(edits[edits_before].ending, Ending::Answered);
    let after_toast = message_text(harness);
    assert_ne!(after_toast, before_toast);
    assert!(
        after_toast
            .as_deref()
            .is_some_and(|toast| toast.contains(key)),
        "expected failure toast containing {key}, got {after_toast:?}"
    );
}

impl Saving {
    fn open(made: MadeIn) -> Self {
        match made {
            MadeIn::EpicPane | MadeIn::IssuePane => Self::in_a_pane(made),
            MadeIn::Card => Self::on_a_card(),
        }
    }

    fn ready(made: MadeIn, converted: bool) -> Self {
        let saving = Self::open(made);
        if converted {
            let target = match made {
                MadeIn::EpicPane => TargetKind::Task,
                MadeIn::IssuePane | MadeIn::Card => TargetKind::Epic,
            };
            saving.converts(target);
        }
        saving
    }

    fn in_a_pane(made: MadeIn) -> Self {
        let (fake, epic, other, child) = two_epics();
        let harness = epics_on(&fake);
        show(&harness, ViewKind::Issues);
        harness.settle();
        show(&harness, ViewKind::Epics);
        harness.settle();
        choose_epic(&harness, &epic);
        harness.settle();
        let key = match made {
            MadeIn::IssuePane => {
                harness.send(Intent::OpenChild { key: child.clone() });
                harness.settle();
                child
            }
            MadeIn::EpicPane => epic,
            MadeIn::Card => unreachable!("card moves use Saving::on_a_card"),
        };
        Self {
            made,
            fake,
            harness,
            key,
            other,
        }
    }

    fn on_a_card() -> Self {
        let fake = FakeJira::mockup_world();
        let [key, ..] = card_move_rank(&fake);
        large_epic(
            &fake,
            "CASE1",
            "Another epic",
            EpicShape {
                children: 1,
                done_first: 0,
                done_all: 0,
            },
        );
        let other = key_of(&fake, "Another epic");
        let harness = board_ready(&fake, "CASE1");
        on(&harness);
        back(&harness);
        for view in [ViewKind::Epics, ViewKind::Issues] {
            show(&harness, view);
            harness.settle();
        }
        show_board(&harness);
        board_loaded(&harness);
        harness.settle();
        Self {
            made: MadeIn::Card,
            fake,
            harness,
            key,
            other,
        }
    }

    fn converts(&self, target: TargetKind) {
        jira_converts(&self.fake, &self.key, target.jira_name(), None);
        searched(&self.harness, "Converted");
    }

    fn holds(&self, answer: Answer) -> Held {
        let Self { fake, key, .. } = self;
        match answer {
            Answer::Refused => {
                fake.fail_next_on(Call::RunTransition, key, refused_error());
                fake.hold_on(Call::RunTransition, key)
            }
            Answer::RefusedForFields => {
                let fields = vec![FieldError {
                    id: "resolution".to_owned(),
                    text: "Resolution is required.".to_owned(),
                }];
                fake.fail_next_on(
                    Call::RunTransition,
                    key,
                    JiraError::Status {
                        code: 400,
                        messages: Vec::new(),
                        fields,
                    },
                );
                fake.hold_on(Call::RunTransition, key)
            }
            Answer::Accepted => fake.hold_on(Call::ReadStatus, key),
            Answer::ReadBackFailed => {
                fake.fail_next_on(Call::ReadStatus, key, read_back_error());
                fake.hold_on(Call::ReadStatus, key)
            }
        }
    }

    fn fails_an_earlier_save(&self) {
        let Self {
            made,
            fake,
            harness,
            key,
            ..
        } = self;
        match made {
            MadeIn::EpicPane | MadeIn::IssuePane => {}
            MadeIn::Card => go_to(harness, key),
        }
        fail_edit_while_leaving(fake, harness, key, "Refused title");
        match made {
            MadeIn::EpicPane => {
                choose_epic(harness, key);
                harness.settle();
            }
            MadeIn::IssuePane => go_to(harness, key),
            MadeIn::Card => {}
        }
    }

    fn saves_the_status(&self) {
        match self.made {
            MadeIn::EpicPane | MadeIn::IssuePane => {
                move_to_status(&self.harness, &self.key, "In Progress");
            }
            MadeIn::Card => self.harness.send(Intent::Board(BoardIntent::MoveCard {
                key: self.key.clone(),
                column: 1,
            })),
        }
        self.harness.settle();
    }

    fn happens(&self, meanwhile: Meanwhile, started_as: TargetKind) -> Option<Held> {
        let Self {
            fake,
            harness,
            key,
            other,
            ..
        } = self;
        let mut held = None;
        match meanwhile {
            Meanwhile::Stays => {}
            Meanwhile::Closes => harness.send(Intent::ClosePane),
            Meanwhile::OpensAnother => go_to(harness, other),
            Meanwhile::Reopens => {
                harness.send(Intent::ClosePane);
                harness.settle();
                go_to(harness, key);
            }
            Meanwhile::SavesAnotherFieldAsTheOtherKind => {
                self.converts(started_as.opposite());
                harness.send(Intent::ClosePane);
                harness.settle();
                go_to(harness, key);
                held = Some(fake.hold_on(Call::EditIssue, key));
                describe(harness, key, "description", "Saved while the status waits");
            }
        }
        harness.settle();
        held
    }

    fn pane_of_the_item(&self) -> Option<PaneView> {
        main_view(&self.harness)
            .pane
            .filter(|pane| pane.key == self.key)
    }

    fn check_read_back_failed(
        &self,
        meanwhile: Meanwhile,
        said: &str,
        expect: &mut impl FnMut(&str, bool),
    ) {
        let Self {
            made, harness, key, ..
        } = self;
        let error = read_back_error();
        let unconfirmed = match made {
            MadeIn::Card => copy::move_unconfirmed(key, &error),
            MadeIn::EpicPane | MadeIn::IssuePane => copy::unconfirmed(key, &error),
        };
        expect("unconfirmed", said == unconfirmed);
        let in_the_pane = self
            .pane_of_the_item()
            .map(|pane| pane.status == "In Progress");
        let expected_in_pane = match (made, meanwhile) {
            (
                MadeIn::EpicPane,
                Meanwhile::Stays | Meanwhile::Reopens | Meanwhile::SavesAnotherFieldAsTheOtherKind,
            ) => Some(true),
            (
                MadeIn::IssuePane,
                Meanwhile::Stays | Meanwhile::Reopens | Meanwhile::SavesAnotherFieldAsTheOtherKind,
            )
            | (MadeIn::Card, Meanwhile::Reopens | Meanwhile::SavesAnotherFieldAsTheOtherKind) => {
                Some(false)
            }
            (MadeIn::EpicPane | MadeIn::IssuePane, Meanwhile::Closes | Meanwhile::OpensAnother)
            | (MadeIn::Card, Meanwhile::Stays | Meanwhile::Closes | Meanwhile::OpensAnother) => {
                None
            }
        };
        expect(
            "the pane status matches the expected read-back failure state",
            in_the_pane == expected_in_pane,
        );
        let files = files_of(harness, key);
        assert!(!files.is_empty(), "kept copy should hold {key}");
        let in_the_copy = files
            .iter()
            .any(|path| text(harness, path).contains("status: \"In Progress\""));
        expect(
            "unconfirmed status never reaches the kept copy",
            !in_the_copy,
        );
        let on_the_epic_list = support::epics::epic_rows(harness)
            .iter()
            .any(|row| row.key == *key && row.status == "In Progress");
        match made {
            MadeIn::EpicPane => {
                expect("the epic list keeps In Progress", on_the_epic_list);
            }
            MadeIn::IssuePane => {
                let on_the_issue_list = in_progress_on_issue_list(harness, key);
                expect(
                    "no list keeps In Progress",
                    !on_the_epic_list && !on_the_issue_list,
                );
            }
            MadeIn::Card => {
                show_board(harness);
                harness.settle();
                let columns = drawn_columns(harness);
                assert!(!columns.is_empty(), "board columns should stay drawn");
                let on_the_board = columns.iter().any(|(name, keys)| {
                    name == "In Progress" && keys.iter().any(|held| held == key)
                });
                let on_the_issue_list = in_progress_on_issue_list(harness, key);
                expect(
                    "no surface keeps In Progress",
                    !on_the_epic_list && !on_the_board && !on_the_issue_list,
                );
            }
        }
    }
}

fn in_progress_on_issue_list(harness: &CoreHarness, key: &str) -> bool {
    show(harness, ViewKind::Issues);
    harness.settle();
    support::group_views(harness)
        .into_iter()
        .flat_map(|group| group.rows)
        .any(|row| row.key == key && row.status == "In Progress")
}

fn refusal_words(
    made: MadeIn,
    started_as: TargetKind,
    refusal: &Refusal,
    key: &str,
) -> Option<String> {
    let names = ["resolution"];
    match (refusal, made, started_as) {
        (Refusal::Rejected(error), MadeIn::Card, _) => Some(copy::card_move_failed(key, error)),
        (Refusal::Rejected(error), MadeIn::EpicPane | MadeIn::IssuePane, TargetKind::Epic) => {
            copy::not_saved(key, "status", copy::STATUS_LABEL, error)
        }
        (Refusal::Rejected(error), MadeIn::EpicPane | MadeIn::IssuePane, TargetKind::Task) => {
            Some(copy::change_refused(key, error))
        }
        (Refusal::ScreenFields, MadeIn::Card, _) => {
            Some(copy::card_screen_fields(key, "In Progress", &names))
        }
        (Refusal::ScreenFields, MadeIn::EpicPane | MadeIn::IssuePane, TargetKind::Epic) => Some(
            copy::epic_change_refused_fields(key, "In Progress", &names, 400),
        ),
        (Refusal::ScreenFields, MadeIn::EpicPane | MadeIn::IssuePane, TargetKind::Task) => {
            Some(copy::screen_fields(key, "In Progress", &names))
        }
    }
}

struct AnswerChecks<'a> {
    saving: &'a Saving,
    started_as: TargetKind,
    answer: Answer,
    meanwhile: Meanwhile,
    earlier: Option<String>,
    had_pane_failure: bool,
}

fn check_answer(checks: AnswerChecks<'_>, expect: &mut impl FnMut(&str, bool)) {
    let AnswerChecks {
        saving,
        started_as,
        answer,
        meanwhile,
        earlier,
        had_pane_failure,
    } = checks;
    let Saving {
        made, harness, key, ..
    } = saving;
    let said = message_text(harness).unwrap_or_default();
    match answer {
        Answer::Refused => {
            let refusal = Refusal::Rejected(refused_error());
            expect(
                "the refusal's wording",
                Some(&said) == refusal_words(*made, started_as, &refusal, key).as_ref(),
            );
        }
        Answer::RefusedForFields => {
            expect(
                "the refusal's wording",
                Some(&said)
                    == refusal_words(*made, started_as, &Refusal::ScreenFields, key).as_ref(),
            );
        }
        Answer::Accepted => {
            expect("an earlier failure", earlier.is_some());
            match started_as {
                TargetKind::Epic => {
                    expect(
                        "the earlier message clears with no replacement toast for an epic",
                        message_text(harness).is_none(),
                    );
                }
                TargetKind::Task => {
                    expect(
                        "the earlier message stays for a non-epic",
                        message_text(harness) == earlier,
                    );
                }
            }
            match made {
                MadeIn::Card => {
                    if saving.pane_of_the_item().is_none() {
                        go_to(harness, key);
                    }
                    let line = saving
                        .pane_of_the_item()
                        .is_some_and(|pane| !pane.failures.is_empty());
                    expect(
                        "the earlier line goes for an epic alone",
                        line == (started_as == TargetKind::Task),
                    );
                }
                MadeIn::EpicPane | MadeIn::IssuePane => {
                    expect(
                        "the pane held the earlier failure line before saving",
                        had_pane_failure,
                    );
                    if meanwhile == Meanwhile::Stays {
                        let line = saving
                            .pane_of_the_item()
                            .is_some_and(|pane| !pane.failures.is_empty());
                        expect(
                            "the pane failure line goes for an epic alone",
                            line == (started_as == TargetKind::Task),
                        );
                    }
                }
            }
        }
        Answer::ReadBackFailed => {
            saving.check_read_back_failed(meanwhile, &said, expect);
        }
    }
}

fn fail_follow_up_reads(fake: &FakeJira) {
    let error = read_back_error();
    for call in [
        Call::Search,
        Call::SearchChildren,
        Call::SearchEpicRows,
        Call::SearchEpics,
        Call::SearchProgress,
        Call::ReadIssue,
    ] {
        for _ in 0..4 {
            fake.fail_next(call, error.clone());
        }
    }
}

fn save_answered(
    made: MadeIn,
    converted: bool,
    answer: Answer,
    meanwhile: Meanwhile,
) -> Vec<String> {
    let saving = Saving::open(made);
    if answer == Answer::Accepted {
        saving.fails_an_earlier_save();
    }
    if converted {
        let target = match made {
            MadeIn::EpicPane => TargetKind::Task,
            MadeIn::IssuePane | MadeIn::Card => TargetKind::Epic,
        };
        saving.converts(target);
    }
    let (started_as, kind_at_save) = match (made, converted) {
        (MadeIn::EpicPane, false) | (MadeIn::Card, true) => (TargetKind::Epic, TargetKind::Epic),
        (MadeIn::EpicPane, true) => (TargetKind::Epic, TargetKind::Task),
        (MadeIn::IssuePane | MadeIn::Card, false) => (TargetKind::Task, TargetKind::Task),
        (MadeIn::IssuePane, true) => (TargetKind::Task, TargetKind::Epic),
    };
    let held = saving.holds(answer);
    let Saving {
        fake, harness, key, ..
    } = &saving;
    let earlier = message_text(harness);
    let had_pane_failure = saving
        .pane_of_the_item()
        .is_some_and(|pane| !pane.failures.is_empty());
    saving.saves_the_status();
    if answer == Answer::ReadBackFailed {
        set_status(fake, key, "To Do");
    }
    match made {
        MadeIn::Card => {
            show(harness, ViewKind::Epics);
            harness.settle();
        }
        MadeIn::EpicPane | MadeIn::IssuePane => {}
    }
    let edits = requests_of(harness, Call::EditIssue).len();
    let second = saving.happens(meanwhile, started_as);
    let saves_again = meanwhile == Meanwhile::SavesAnotherFieldAsTheOtherKind;
    let kind_now = match meanwhile {
        Meanwhile::SavesAnotherFieldAsTheOtherKind => started_as.opposite(),
        Meanwhile::Stays | Meanwhile::Closes | Meanwhile::OpensAnother | Meanwhile::Reopens => {
            kind_at_save
        }
    };
    if answer == Answer::ReadBackFailed {
        fail_follow_up_reads(fake);
    }
    let counted = requests_of(harness, Call::SearchProgress).len();
    held.release();
    harness.settle();

    let said = message_text(harness).unwrap_or_default();
    let mut wrong = Vec::new();
    let mut expect = |what: &str, held: bool| {
        if !held {
            wrong.push(format!("{what}, said {said:?}"));
        }
    };
    if saves_again {
        expect(
            "another field is saving",
            requests_of(harness, Call::EditIssue).len() > edits,
        );
        expect(
            "the second save opened the opposite pane kind",
            saving
                .pane_of_the_item()
                .is_some_and(|pane| pane.epic_parts.is_some() != (started_as == TargetKind::Epic)),
        );
    }
    if matches!(answer, Answer::Accepted | Answer::ReadBackFailed) {
        let recounted = requests_of(harness, Call::SearchProgress).len() > counted;
        expect(
            "the epics are counted again",
            recounted != (started_as == TargetKind::Epic && kind_now == TargetKind::Epic),
        );
    }
    check_answer(
        AnswerChecks {
            saving: &saving,
            started_as,
            answer,
            meanwhile,
            earlier,
            had_pane_failure,
        },
        &mut expect,
    );
    drop(second);
    wrong
}

#[test]
fn a_save_is_answered_as_the_pane_it_was_made_in_whatever_is_open_by_then() {
    let mut cases = Vec::new();
    for made in [MadeIn::EpicPane, MadeIn::IssuePane, MadeIn::Card] {
        for converted in [false, true] {
            for answer in [
                Answer::Refused,
                Answer::RefusedForFields,
                Answer::Accepted,
                Answer::ReadBackFailed,
            ] {
                for meanwhile in [
                    Meanwhile::Stays,
                    Meanwhile::Closes,
                    Meanwhile::OpensAnother,
                    Meanwhile::Reopens,
                    Meanwhile::SavesAnotherFieldAsTheOtherKind,
                ] {
                    if made == MadeIn::Card && meanwhile == Meanwhile::Closes {
                        continue;
                    }
                    cases.push((made, converted, answer, meanwhile));
                }
            }
        }
    }
    let workers = std::thread::available_parallelism()
        .map_or(4, usize::from)
        .min(cases.len().max(1));
    let queue = std::sync::Mutex::new(std::collections::VecDeque::from(cases));
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut found = Vec::new();
                    loop {
                        let next = queue.lock().unwrap().pop_front();
                        let Some((made, converted, answer, meanwhile)) = next else {
                            break;
                        };
                        let case =
                            format!("{made:?} converted {converted}, {answer:?}, {meanwhile:?}");
                        let outcome =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                save_answered(made, converted, answer, meanwhile)
                            }));
                        match outcome {
                            Ok(issues) => found
                                .extend(issues.into_iter().map(|what| format!("{case}: {what}"))),
                            Err(payload) => {
                                let reason = payload
                                    .downcast_ref::<&str>()
                                    .copied()
                                    .or_else(|| {
                                        payload.downcast_ref::<String>().map(String::as_str)
                                    })
                                    .unwrap_or("non-string panic");
                                found.push(format!("{case}: panicked: {reason}"));
                            }
                        }
                    }
                    found
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().unwrap())
            .collect()
    });
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_confirmed_card_move_forgets_left_failures_by_its_starting_kind() {
    for (started_as, converted_during_save) in [
        (TargetKind::Epic, TargetKind::Task),
        (TargetKind::Task, TargetKind::Epic),
    ] {
        let saving = Saving::open(MadeIn::Card);
        saving.fails_an_earlier_save();
        if started_as == TargetKind::Epic {
            saving.converts(TargetKind::Epic);
        }
        let held = saving.holds(Answer::Accepted);
        saving.saves_the_status();
        saving.converts(converted_during_save);
        held.release();
        saving.harness.settle();

        go_to(&saving.harness, &saving.key);
        let kept = saving
            .pane_of_the_item()
            .is_some_and(|pane| !pane.failures.is_empty());
        assert_eq!(
            kept,
            started_as == TargetKind::Task,
            "started as {started_as:?}, converted to {converted_during_save:?}"
        );
    }
}

fn run_while_transitions_held<R>(
    fake: &FakeJira,
    harness: &CoreHarness,
    key: &str,
    action: &str,
    trigger: impl FnOnce(),
    while_held: impl FnOnce() -> R,
) -> R {
    let transitions_before = requests_of(harness, Call::Transitions).len();
    let runs_before = requests_of(harness, Call::RunTransition).len();
    let offer = fake.hold_on(Call::Transitions, key);
    trigger();
    harness.settle();
    let transitions = requests_of(harness, Call::Transitions);
    assert_eq!(
        transitions.len(),
        transitions_before + 1,
        "{action} should request transitions while held"
    );
    assert_eq!(transitions[transitions_before].target, key);
    assert_eq!(transitions[transitions_before].ending, Ending::Open);
    assert_eq!(
        requests_of(harness, Call::RunTransition).len(),
        runs_before,
        "{action} should not run transition while Transitions is held"
    );
    let result = while_held();
    offer.release();
    harness.settle();
    let runs = requests_of(harness, Call::RunTransition);
    assert_eq!(
        runs.len(),
        runs_before + 1,
        "{action} should execute its transition after Transitions completes"
    );
    assert_eq!(runs[runs_before].target, key);
    assert_eq!(runs[runs_before].ending, Ending::Answered);
    result
}

#[test]
fn a_card_move_captures_save_start_when_the_move_begins() {
    let open_pane = Saving::ready(MadeIn::Card, false);
    go_to(&open_pane.harness, &open_pane.key);
    fail_edit_while_leaving(
        &open_pane.fake,
        &open_pane.harness,
        &open_pane.key,
        "Earlier title",
    );
    go_to(&open_pane.harness, &open_pane.key);
    assert!(message_text(&open_pane.harness).is_some());
    assert!(
        open_pane
            .pane_of_the_item()
            .is_some_and(|pane| !pane.failures.is_empty()),
        "pane failure should be present before card move"
    );
    open_pane.converts(TargetKind::Epic);
    run_while_transitions_held(
        &open_pane.fake,
        &open_pane.harness,
        &open_pane.key,
        "MoveCard",
        || open_pane.saves_the_status(),
        || {},
    );
    assert_eq!(
        message_text(&open_pane.harness),
        None,
        "an epic card moved while its stale issue pane is open should clear the earlier failure"
    );
    assert!(
        open_pane
            .pane_of_the_item()
            .is_some_and(|pane| pane.failures.is_empty()),
        "stale issue pane failures should clear when the epic card move confirms"
    );

    let during_offer = Saving::ready(MadeIn::Card, true);
    let later_toast = run_while_transitions_held(
        &during_offer.fake,
        &during_offer.harness,
        &during_offer.key,
        "MoveCard",
        || during_offer.saves_the_status(),
        || {
            go_to(&during_offer.harness, &during_offer.key);
            fail_edit_while_leaving(
                &during_offer.fake,
                &during_offer.harness,
                &during_offer.key,
                "Later title",
            );
            go_to(&during_offer.harness, &during_offer.key);
            let later_toast = message_text(&during_offer.harness);
            assert!(later_toast.is_some());
            assert!(
                during_offer
                    .pane_of_the_item()
                    .is_some_and(|pane| !pane.failures.is_empty()),
                "later pane failure should be present before card move confirms"
            );
            later_toast
        },
    );
    assert_eq!(
        message_text(&during_offer.harness),
        later_toast,
        "a failure after move_card started must not be wiped when the card move confirms"
    );
    assert!(
        during_offer
            .pane_of_the_item()
            .is_some_and(|pane| !pane.failures.is_empty()),
        "a pane failure after move_card started must stay"
    );
}

#[test]
fn a_kanban_move_to_board_captures_save_start_when_the_move_begins() {
    let fake = FakeJira::mockup_world();
    let key = kanban_rank(&fake).low;
    let harness = backlog_open(&fake, "CASE1");
    harness.advance(std::time::Duration::from_secs(5));
    go_to(&harness, &key);
    fail_edit_while_leaving(&fake, &harness, &key, "Earlier title");
    assert!(
        message_text(&harness).is_some(),
        "earlier refused edit while leaving should surface a failure before MoveToBoard"
    );
    jira_converts(&fake, &key, "Epic", None);
    searched(&harness, "Converted");
    let transitions_before = requests_of(&harness, Call::Transitions).len();
    let runs_before = requests_of(&harness, Call::RunTransition).len();
    harness.send(Intent::Board(BoardIntent::MoveToBoard { key: key.clone() }));
    harness.settle();
    let transitions = requests_of(&harness, Call::Transitions);
    assert_eq!(
        transitions.len(),
        transitions_before + 1,
        "MoveToBoard should read transitions"
    );
    assert_eq!(transitions[transitions_before].target, key);
    assert_eq!(transitions[transitions_before].ending, Ending::Answered);
    let runs = requests_of(&harness, Call::RunTransition);
    assert_eq!(
        runs.len(),
        runs_before + 1,
        "MoveToBoard should run its transition"
    );
    assert_eq!(runs[runs_before].target, key);
    assert_eq!(runs[runs_before].ending, Ending::Answered);
    go_to(&harness, &key);
    assert!(
        main_view(&harness)
            .pane
            .is_some_and(|pane| pane.key == key && pane.failures.is_empty()),
        "MoveToBoard for an epic should clear an earlier left failure"
    );

    let fake = FakeJira::mockup_world();
    let key = kanban_rank(&fake).low;
    let harness = backlog_open(&fake, "CASE1");
    harness.advance(std::time::Duration::from_secs(5));
    jira_converts(&fake, &key, "Epic", None);
    searched(&harness, "Converted");
    run_while_transitions_held(
        &fake,
        &harness,
        &key,
        "MoveToBoard",
        || harness.send(Intent::Board(BoardIntent::MoveToBoard { key: key.clone() })),
        || {
            go_to(&harness, &key);
            fail_edit_while_leaving(&fake, &harness, &key, "Later title");
            assert!(
                message_text(&harness).is_some(),
                "later refused edit while leaving should surface a failure before MoveToBoard completes"
            );
        },
    );
    go_to(&harness, &key);
    assert!(
        main_view(&harness)
            .pane
            .is_some_and(|pane| pane.key == key && !pane.failures.is_empty()),
        "a left failure arriving while MoveToBoard waits on Transitions must stay"
    );
}

#[test]
fn a_failed_card_move_write_settles_left_state_for_a_closed_pane() {
    let saving = Saving::ready(MadeIn::Card, false);
    go_to(&saving.harness, &saving.key);
    let runs_before = requests_of(&saving.harness, Call::RunTransition).len();
    saving
        .fake
        .fail_next_on(Call::RunTransition, &saving.key, refused_error());
    let write = saving.fake.hold_on(Call::RunTransition, &saving.key);
    saving.saves_the_status();
    let runs = requests_of(&saving.harness, Call::RunTransition);
    assert_eq!(
        runs.len(),
        runs_before + 1,
        "MoveCard should start its transition"
    );
    assert_eq!(runs[runs_before].target, saving.key);
    assert_eq!(runs[runs_before].ending, Ending::Open);
    saving.harness.send(Intent::ClosePane);
    saving.harness.settle();
    let runs = requests_of(&saving.harness, Call::RunTransition);
    assert_eq!(runs[runs_before].ending, Ending::Open);
    write.release();
    saving.harness.settle();
    let runs = requests_of(&saving.harness, Call::RunTransition);
    assert_eq!(runs[runs_before].ending, Ending::Answered);
    let move_toast = copy::card_move_failed(&saving.key, &refused_error());
    assert_eq!(
        message_text(&saving.harness).as_deref(),
        Some(move_toast.as_str())
    );

    go_to(&saving.harness, &saving.key);
    let edits_before = requests_of(&saving.harness, Call::EditIssue).len();
    saving
        .fake
        .fail_next_on(Call::EditIssue, &saving.key, refused_error());
    retitle(&saving.harness, &saving.key, "Refused while open");
    saving.harness.settle();
    let edits = requests_of(&saving.harness, Call::EditIssue);
    assert_eq!(
        edits.len(),
        edits_before + 1,
        "retitle should send an EditIssue request"
    );
    assert_eq!(edits[edits_before].target, saving.key);
    assert_eq!(edits[edits_before].ending, Ending::Answered);
    let edit_toast = copy::not_saved(&saving.key, "summary", copy::SUMMARY, &refused_error());
    assert_ne!(edit_toast.as_deref(), Some(move_toast.as_str()));
    assert_eq!(message_text(&saving.harness), edit_toast);

    assert!(
        saving
            .pane_of_the_item()
            .is_some_and(|pane| pane.failures.is_empty()),
        "closing a pane while a card-move transition runs must settle left state when the write fails"
    );
}

#[test]
fn a_save_on_an_epic_jira_made_a_story_counts_the_epics_again() {
    let (fake, epic, other, _) = two_epics();
    let harness = epics_on(&fake);
    jira_converts(&fake, &epic, "Story", Some(&other));
    choose_epic(&harness, &other);
    harness.settle();
    harness.send(Intent::OpenChild { key: epic.clone() });
    harness.settle();
    let counted = requests_of(&harness, Call::SearchProgress).len();

    put_under(&harness, "No epic");

    assert!(requests_of(&harness, Call::SearchProgress).len() > counted);
}

#[test]
fn a_move_is_silent_and_the_pane_shows_the_new_epic() {
    let (fake, _, other, child) = two_epics();
    let harness = described_in_the_pane(&fake, &child);
    let said = message_text(&harness);

    put_under(&harness, &format!("{other} Other"));

    assert_eq!(message_text(&harness), said);
    assert!(format!("{:?}", value(&harness, "Epic")).contains("Other"));
    assert_eq!(failure_line(&harness), None);
}

#[test]
fn an_attach_and_a_removal_write_the_heading_alone() {
    let (fake, epic, loose) = attach_world();
    jira_describes(&fake, &loose, "Why it matters");
    let harness = epics_on(&fake);
    show(&harness, ViewKind::Issues);
    harness.settle();
    select(&harness, &loose);
    let record = format!("backlogs/CASE/bug/{loose}/record.md");
    let described = text(&harness, &record);
    assert!(described.contains("Why it matters"), "{described}");
    show(&harness, ViewKind::Epics);
    choose_epic(&harness, &epic);
    harness.settle();
    forget(&harness);

    attach(&harness, &loose);

    assert_eq!(paths(&harness), [story_in(&epic, &loose)]);
    let attached = text(&harness, &story_in(&epic, &loose));
    assert!(!attached.contains("Why it matters"), "{attached}");
    assert_ne!(updated_line(&attached), updated_line(&described));
    assert_eq!(updated_line(&attached), jira_updated(&fake, &loose));
    forget(&harness);

    harness.send(Intent::RemoveChild {
        key: loose.clone(),
        keyboard: false,
    });
    harness.settle();

    assert_eq!(paths(&harness), std::slice::from_ref(&record));
    let removed = text(&harness, &record);
    assert!(removed.starts_with("---\ntype: record\n"), "{removed}");
    assert!(!removed.contains("Why it matters"), "{removed}");
    assert_ne!(updated_line(&removed), updated_line(&attached));
    assert_eq!(updated_line(&removed), jira_updated(&fake, &loose));
}

fn confirmed_at_an_unchanged_updated_time(
    fake: &FakeJira,
    harness: &CoreHarness,
    key: &str,
    change: Intent,
    read_back: Call,
) {
    let updated = fake.with_world(|world| world.issue_mut(key).unwrap().updated);
    let reads = fake.hold(read_back);
    harness.send(change);
    harness.settle();
    fake.with_world(|world| world.issue_mut(key).unwrap().updated = updated);
    reads.release();
    harness.settle();
}

#[test]
fn an_attach_and_a_removal_at_an_unchanged_updated_time_write_the_heading_alone() {
    let (fake, epic, loose) = attach_world();
    jira_describes(&fake, &loose, "Why it matters");
    let harness = epics_on(&fake);
    show(&harness, ViewKind::Issues);
    harness.settle();
    select(&harness, &loose);
    let record = format!("backlogs/CASE/bug/{loose}/record.md");
    let described = text(&harness, &record);
    assert!(described.contains("Why it matters"), "{described}");
    show(&harness, ViewKind::Epics);
    choose_epic(&harness, &epic);
    harness.settle();
    harness.send(Intent::OpenAttachPicker);
    harness.settle();

    let choice = Intent::ChooseAttachRow {
        token: loose.clone(),
    };
    confirmed_at_an_unchanged_updated_time(&fake, &harness, &loose, choice, Call::ReadRow);

    let attached = text(&harness, &story_in(&epic, &loose));
    assert!(!attached.contains("Why it matters"), "{attached}");
    assert_eq!(updated_line(&attached), updated_line(&described));

    let removal = Intent::RemoveChild {
        key: loose.clone(),
        keyboard: false,
    };
    confirmed_at_an_unchanged_updated_time(&fake, &harness, &loose, removal, Call::ReadContent);

    let removed = text(&harness, &record);
    assert!(!removed.contains("Why it matters"), "{removed}");
    assert_eq!(updated_line(&removed), updated_line(&described));
}

#[test]
fn a_change_in_jira_is_written_once_an_answer_shows_it() {
    let (fake, _, other, child) = two_epics();
    let harness = epics_on(&fake);
    show(&harness, ViewKind::Issues);
    harness.settle();
    forget(&harness);
    select(&harness, &child);
    let read = paths(&harness)
        .into_iter()
        .find(|path| path.ends_with(&format!("/{child}/story.md")))
        .unwrap();
    assert!(text(&harness, &read).contains("Why it matters"));
    harness.send(Intent::ClosePane);
    harness.settle();
    forget(&harness);

    jira_changes(&fake, &child, "Moved in Jira");
    fake.with_world(|world| world.issue_mut(&child).unwrap().parent = Some(other.clone()));
    harness.settle();
    assert_eq!(paths(&harness), Vec::<String>::new());

    harness.send(Intent::Refresh);
    harness.settle();

    let story = text(&harness, &story_in(&other, &child));
    assert!(story.contains("Moved in Jira"), "{story}");
    assert!(!story.contains("Why it matters"), "{story}");
    assert_eq!(updated_line(&story), jira_updated(&fake, &child));
    assert_eq!(paths(&harness), [story_in(&other, &child)]);
}

#[test]
fn a_sub_task_follows_the_epic_its_story_moved_to() {
    let (fake, harness, sub) = board_with_a_sub_task(None);
    show_board(&harness);
    board_loaded(&harness);
    let (parent, epic) = fake.with_world(|world| {
        let parent = world.issue_mut(&sub).unwrap().parent.clone().unwrap();
        let epic = world.add_issue("CASE", "Epic", "Audit", "To Do", "Medium");
        world.issue_mut(&parent).unwrap().parent = Some(epic.clone());
        (parent, epic)
    });
    forget(&harness);
    fake.clear_requests();

    harness.send(Intent::Refresh);
    harness.settle();

    assert_eq!(story_reads(&fake).len(), 1, "{parent}");
    assert_eq!(files_of(&harness, &sub), [story_in(&epic, &sub)]);
}

#[test]
fn a_sub_task_follows_a_story_whose_title_was_read_after_its_move() {
    let (fake, harness, sub) = board_with_a_sub_task(None);
    let (story, epic) = fake.with_world(|world| {
        let story = world.issue_mut(&sub).unwrap().parent.clone().unwrap();
        let before = world.add_issue("CASE", "Epic", "Intake", "To Do", "Medium");
        let epic = world.add_issue("CASE", "Epic", "Audit", "To Do", "Medium");
        world.issue_mut(&story).unwrap().parent = Some(before);
        (story, epic)
    });
    show(&harness, ViewKind::Issues);
    harness.settle();
    select(&harness, &story);
    fake.with_world(|world| {
        let now = world.tick();
        let issue = world.issue_mut(&story).unwrap();
        issue.parent = Some(epic.clone());
        issue.updated = now;
    });
    retitle(&harness, &story, "Retitled after the move");
    harness.settle();
    show(&harness, ViewKind::Epics);
    harness.settle();
    forget(&harness);

    show_board(&harness);
    board_loaded(&harness);

    assert_eq!(files_of(&harness, &sub), [story_in(&epic, &sub)]);
}

#[test]
fn a_change_jira_refuses_writes_nothing() {
    let (fake, _, other, child) = two_epics();
    let harness = described_in_the_pane(&fake, &child);

    fake.refuse_next_on(Call::EditIssue, &child, 404);
    put_under(&harness, &format!("{other} Other"));

    assert_eq!(files_of(&harness, &child), Vec::<String>::new());

    let (fake, epic, loose) = attach_world();
    let harness = epics_on(&fake);
    choose_epic(&harness, &epic);
    harness.settle();
    fake.refuse_next_on(Call::EditIssue, &loose, 404);
    forget(&harness);

    attach(&harness, &loose);

    assert!(
        !files_of(&harness, &loose)
            .iter()
            .any(|path| path.ends_with("/story.md"))
    );

    attach(&harness, &loose);
    let story = story_in(&epic, &loose);
    assert!(paths(&harness).contains(&story));
    fake.refuse_next_on(Call::EditIssue, &loose, 404);
    forget(&harness);

    harness.send(Intent::RemoveChild {
        key: loose.clone(),
        keyboard: false,
    });
    harness.settle();

    assert!(
        !files_of(&harness, &loose)
            .iter()
            .any(|path| path.ends_with("/record.md"))
    );
}

#[test]
fn a_change_whose_read_back_failed_is_written_at_the_next_answer() {
    let (fake, _, other, child) = two_epics();
    let harness = described_in_the_pane(&fake, &child);
    fake.fail_next(
        Call::ReadContent,
        JiraError::Status {
            code: 500,
            messages: Vec::new(),
            fields: Vec::new(),
        },
    );

    put_under(&harness, &format!("{other} Other"));

    assert_eq!(files_of(&harness, &child), Vec::<String>::new());

    harness.send(Intent::Refresh);
    harness.settle();

    assert_eq!(files_of(&harness, &child), [story_in(&other, &child)]);
}

#[test]
fn a_refused_write_at_the_new_place_is_said_until_a_later_answer_writes_it() {
    let (fake, _, other, child) = two_epics();
    let harness = described_in_the_pane(&fake, &child);
    let story = story_in(&other, &child);
    harness.folder.refuse_writes(&story);

    put_under(&harness, &format!("{other} Other"));

    assert_eq!(
        failure_line(&harness).as_deref(),
        Some("The copy can't be written to ~/notes/jira.")
    );

    harness.folder.allow_writes(&story);
    harness.send(Intent::Refresh);
    harness.settle();

    assert!(paths(&harness).contains(&story));
    assert_eq!(failure_line(&harness), None);
}
