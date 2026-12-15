use std::time::Duration;

use jira_api::local_jira::{Call, FakeJira};
use jira_api::world::IssueRec;

use super::{CoreHarness, project_open, requests_of};
use crate::Intent;
use crate::snapshot::{
    BacklogContent, BacklogView, BoardContent, BoardIntent, BoardPickerView, BoardTab, BoardView,
    CardView, Indicator, KanbanBacklogView, ListEndView, MainView, Screen, SectionKey, SectionView,
    Snapshot, TabsView, ViewKind,
};

pub const NO_ANSWER: Duration = Duration::from_secs(30);

fn board_main(snapshot: &Snapshot) -> Option<&MainView> {
    match &snapshot.screen {
        Screen::Main(main) => Some(main),
        Screen::Checking | Screen::SignIn(_) => None,
    }
}

#[must_use]
pub fn board_of(snapshot: &Snapshot) -> Option<&BoardView> {
    board_main(snapshot)?.board.as_ref()
}

#[must_use]
pub fn board_line_of(snapshot: &Snapshot) -> Option<String> {
    let line = board_main(snapshot)?.header.as_ref()?.board_line.as_ref()?;
    Some(line.text())
}

#[must_use]
pub fn picker_of(snapshot: &Snapshot) -> Option<BoardPickerView> {
    let line = board_main(snapshot)?.header.as_ref()?.board_line.as_ref()?;
    line.picker.clone()
}

#[must_use]
pub fn board_named(snapshot: &Snapshot) -> Option<String> {
    picker_of(snapshot)?
        .rows
        .into_iter()
        .find(|row| row.current)
        .map(|row| row.label)
}

pub fn choose_board(harness: &CoreHarness, name: &str) {
    harness.send_without_settling(choice_of(&harness.snapshot(), name));
    harness.settle();
}

#[must_use]
pub fn choice_of(snapshot: &Snapshot, name: &str) -> Intent {
    let prefix = format!("{name} \u{b7} ");
    let board = picker_of(snapshot)
        .into_iter()
        .flat_map(|picker| picker.rows)
        .find(|row| row.label.starts_with(&prefix))
        .unwrap_or_else(|| panic!("no board {name} in the picker"))
        .id;
    Intent::Board(BoardIntent::Choose { board })
}

#[must_use]
pub fn board_columns(content: &BoardContent) -> Vec<(String, Vec<String>)> {
    let BoardContent::Columns { columns, .. } = content else {
        return Vec::new();
    };
    columns
        .iter()
        .map(|column| {
            let keys = column.cards.iter().map(|card| card.key.clone()).collect();
            (column.name.clone(), keys)
        })
        .collect()
}

#[must_use]
pub fn named_columns(columns: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
    columns
        .iter()
        .map(|(name, keys)| {
            let keys = keys.iter().map(|key| (*key).to_owned()).collect();
            ((*name).to_owned(), keys)
        })
        .collect()
}

#[must_use]
pub fn board_view(harness: &CoreHarness) -> BoardView {
    board_of(&harness.snapshot())
        .cloned()
        .unwrap_or_else(|| panic!("no board view"))
}

#[must_use]
pub fn board_content(harness: &CoreHarness) -> BoardContent {
    board_view(harness).content
}

#[must_use]
pub fn drawn_columns(harness: &CoreHarness) -> Vec<(String, Vec<String>)> {
    board_columns(&board_content(harness))
}

#[must_use]
pub fn column_keys(harness: &CoreHarness, name: &str) -> Vec<String> {
    drawn_columns(harness)
        .into_iter()
        .find(|(held, _)| held == name)
        .unwrap_or_else(|| panic!("no column {name}"))
        .1
}

#[must_use]
pub fn card_keys(harness: &CoreHarness) -> Vec<String> {
    drawn_columns(harness)
        .into_iter()
        .flat_map(|(_, keys)| keys)
        .collect()
}

#[must_use]
pub fn column_counts(harness: &CoreHarness) -> Vec<String> {
    match board_content(harness) {
        BoardContent::Columns { columns, .. } => {
            columns.into_iter().map(|column| column.count).collect()
        }
        other => panic!("expected columns, got {other:?}"),
    }
}

#[must_use]
pub fn no_match_line(harness: &CoreHarness) -> Option<String> {
    match board_content(harness) {
        BoardContent::Columns { no_match, .. } => no_match,
        other => panic!("expected columns, got {other:?}"),
    }
}

#[must_use]
pub fn empty_line(harness: &CoreHarness) -> Option<String> {
    match board_content(harness) {
        BoardContent::Columns { empty, .. } => empty,
        other => panic!("expected columns, got {other:?}"),
    }
}

#[must_use]
pub fn board_end(harness: &CoreHarness) -> Option<ListEndView> {
    match board_content(harness) {
        BoardContent::Columns { end, .. } => end,
        other => panic!("expected columns, got {other:?}"),
    }
}

#[must_use]
pub fn drawn_card(harness: &CoreHarness, key: &str) -> Option<CardView> {
    let BoardContent::Columns { columns, .. } = board_content(harness) else {
        return None;
    };
    columns
        .into_iter()
        .flat_map(|column| column.cards)
        .find(|card| card.key == key)
}

#[must_use]
pub fn board_card(harness: &CoreHarness, key: &str) -> CardView {
    drawn_card(harness, key).unwrap_or_else(|| panic!("no card {key}"))
}

#[must_use]
pub fn board_line(harness: &CoreHarness) -> Option<String> {
    board_line_of(&harness.snapshot())
}

#[must_use]
pub fn board_sync(harness: &CoreHarness) -> Option<Indicator> {
    board_main(&harness.snapshot())?.header.as_ref()?.sync
}

#[must_use]
pub fn board_failure(harness: &CoreHarness) -> String {
    match board_content(harness) {
        BoardContent::Failed(line) => line,
        other => panic!("expected the board failure, got {other:?}"),
    }
}

#[must_use]
pub fn board_ready(fake: &FakeJira, project: &str) -> CoreHarness {
    let harness = project_open(fake, project);
    harness.settle();
    fake.clear_requests();
    harness
}

pub fn show_board(harness: &CoreHarness) {
    harness.send(Intent::ShowView {
        view: ViewKind::Board,
    });
}

pub fn board_loaded(harness: &CoreHarness) {
    harness.settle_until(|snapshot| {
        board_of(snapshot).is_some_and(|board| board.content != BoardContent::Loading)
    });
    harness.settle();
}

#[must_use]
pub fn board_open(fake: &FakeJira, project: &str) -> CoreHarness {
    let harness = board_ready(fake, project);
    show_board(&harness);
    board_loaded(&harness);
    harness
}

pub fn retry_board(harness: &CoreHarness) {
    harness.send(Intent::Board(BoardIntent::Retry));
}

pub fn open_board_card(harness: &CoreHarness, key: &str) {
    harness.send(Intent::Board(BoardIntent::OpenCard {
        key: key.to_owned(),
    }));
}

pub fn await_sent(harness: &CoreHarness, call: Call, sent: usize) {
    harness.settle_until(|_| requests_of(&harness.jira, call).len() >= sent);
    harness.settle();
    assert_eq!(requests_of(&harness.jira, call).len(), sent, "{call:?}");
}

#[must_use]
pub fn sent_calls(fake: &FakeJira) -> Vec<Call> {
    fake.requests()
        .into_iter()
        .map(|request| request.call)
        .collect()
}

#[must_use]
pub fn sent_details(fake: &FakeJira, call: Call) -> Vec<String> {
    requests_of(fake, call)
        .into_iter()
        .map(|request| request.detail)
        .collect()
}

#[must_use]
pub fn column_status_id(fake: &FakeJira, board: &str, column: &str) -> String {
    let body = fake
        .with_world(|world| world.board_configuration(board))
        .map_or_else(
            |refusal| panic!("no board {board}: {}", refusal.status),
            |answer| answer.body,
        );
    body["columnConfig"]["columns"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|held| held["name"] == column)
        .and_then(|held| held["statuses"][0]["id"].as_str())
        .unwrap_or_else(|| panic!("no status in column {column}"))
        .to_owned()
}

#[must_use]
pub fn status_clause(fake: &FakeJira, board: &str, columns: &[&str]) -> String {
    let ids: Vec<String> = columns
        .iter()
        .map(|column| column_status_id(fake, board, column))
        .collect();
    format!("status in ({})", ids.join(", "))
}

pub fn edit_issue_record(fake: &FakeJira, key: &str, change: impl FnOnce(&mut IssueRec)) {
    fake.with_world(|world| match world.issue_mut(key) {
        Some(issue) => change(issue),
        None => panic!("no issue {key}"),
    });
}

#[must_use]
pub fn backlog_of(snapshot: &Snapshot) -> Option<&BacklogView> {
    board_main(snapshot)?.backlog.as_ref()
}

#[must_use]
pub fn tabs_of(snapshot: &Snapshot) -> Option<&TabsView> {
    board_main(snapshot)?.header.as_ref()?.tabs.as_ref()
}

#[must_use]
pub fn tab_label(harness: &CoreHarness) -> Option<String> {
    tabs_of(&harness.snapshot())
        .and_then(|tabs| tabs.backlog.as_ref())
        .map(|backlog| backlog.label.clone())
}

#[must_use]
pub fn backlog_view(harness: &CoreHarness) -> BacklogView {
    backlog_of(&harness.snapshot())
        .cloned()
        .unwrap_or_else(|| panic!("no backlog view"))
}

#[must_use]
pub fn sections_of(content: &BacklogContent) -> &[SectionView] {
    match content {
        BacklogContent::Sections(sections) => sections,
        BacklogContent::Loading | BacklogContent::Failed(_) | BacklogContent::Kanban(_) => &[],
    }
}

#[must_use]
pub fn backlog_sections(harness: &CoreHarness) -> Vec<SectionView> {
    sections_of(&backlog_view(harness).content).to_vec()
}

#[must_use]
pub fn section_keys(sections: &[SectionView]) -> Vec<(String, Vec<String>)> {
    sections
        .iter()
        .map(|section| {
            let keys = section.rows.iter().map(|row| row.key.clone()).collect();
            (section.name.clone(), keys)
        })
        .collect()
}

#[must_use]
pub fn drawn_section(harness: &CoreHarness, name: &str) -> SectionView {
    backlog_sections(harness)
        .into_iter()
        .find(|section| section.name == name)
        .unwrap_or_else(|| panic!("no section {name}"))
}

#[must_use]
pub fn kanban_of(content: &BacklogContent) -> &KanbanBacklogView {
    match content {
        BacklogContent::Kanban(held) => held,
        other => panic!("expected the kanban backlog, got {other:?}"),
    }
}

#[must_use]
pub fn kanban_backlog(harness: &CoreHarness) -> KanbanBacklogView {
    kanban_of(&backlog_view(harness).content).clone()
}

#[must_use]
pub fn kanban_keys_of(content: &BacklogContent) -> Vec<String> {
    match content {
        BacklogContent::Kanban(held) => held.rows.iter().map(|row| row.key.clone()).collect(),
        BacklogContent::Loading | BacklogContent::Failed(_) | BacklogContent::Sections(_) => {
            Vec::new()
        }
    }
}

#[must_use]
pub fn kanban_keys(harness: &CoreHarness) -> Vec<String> {
    kanban_keys_of(&backlog_view(harness).content)
}

#[must_use]
pub fn tab_strip(harness: &CoreHarness) -> Option<(BoardTab, Option<Option<String>>)> {
    tabs_of(&harness.snapshot()).map(|tabs| {
        let backlog = tabs.backlog.as_ref().map(|backlog| backlog.count.clone());
        (tabs.selected, backlog)
    })
}

#[must_use]
pub fn backlog_failure(harness: &CoreHarness) -> String {
    match backlog_view(harness).content {
        BacklogContent::Failed(line) => line,
        other => panic!("expected the backlog failure, got {other:?}"),
    }
}

#[must_use]
pub fn show_tab(tab: BoardTab) -> Intent {
    Intent::Board(BoardIntent::ShowTab { tab })
}

#[must_use]
pub fn toggle_of(section: SectionKey) -> Intent {
    Intent::Board(BoardIntent::ToggleSection { section })
}

pub fn show_backlog(harness: &CoreHarness) {
    harness.send(show_tab(BoardTab::Backlog));
}

pub fn backlog_loaded(harness: &CoreHarness) {
    harness.settle_until(|snapshot| {
        backlog_of(snapshot).is_some_and(|view| view.content != BacklogContent::Loading)
            && board_main(snapshot)
                .and_then(|main| main.header.as_ref()?.sync)
                .is_some_and(|sync| sync != Indicator::Refreshing)
    });
    harness.settle();
}

#[must_use]
pub fn backlog_open(fake: &FakeJira, project: &str) -> CoreHarness {
    let harness = board_open(fake, project);
    fake.clear_requests();
    show_backlog(&harness);
    backlog_loaded(&harness);
    harness
}
