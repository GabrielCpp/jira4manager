use jira_api::{IssueRow, Status, TypeStatuses};

use super::board::{held_cards, line, listed_of, load_of, loaded, refresh, show_board};
use super::{model, send};
use crate::app_model::backlog::kanban_line_names;
use crate::app_model::board::stays_on_backlog;
use crate::app_model::{AppModel, Cmd, Msg};
use crate::snapshot::{BoardTab, TabsView};
use crate::state::board::{BacklogColumn, BoardKind, BoardLine, BoardRead, Configured};
use crate::state::groups::StatusBook;
use crate::test_rows::{row_with, status};
use crate::test_support::{backlog_of, board_of, show_tab, tabs_of};

fn kanban(id: u64) -> BoardLine {
    line(id, BoardKind::Kanban)
}

fn column() -> BacklogColumn {
    BacklogColumn {
        status_ids: vec!["1".to_owned()],
        board: Vec::new(),
    }
}

fn configured(
    model: &mut AppModel,
    generation: u64,
    board: u64,
    backlog: Option<BacklogColumn>,
) -> Vec<Cmd> {
    model.update(Msg::BoardConfigured {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation,
        board,
        backlog,
    })
}

fn on_kanban() -> (AppModel, u64) {
    let mut model = model();
    let generation = show_board(&mut model);
    listed_of(&mut model, "A", generation, &[kanban(1), kanban(2)]);
    assert!(configured(&mut model, generation, 1, Some(column())).is_empty());
    let cards = held_cards(kanban(1), &["A-1"], None);
    loaded(&mut model, "A", generation, Ok(cards));
    (model, generation)
}

fn open_backlog(model: &mut AppModel) -> u64 {
    match send(model, show_tab(BoardTab::Backlog)).as_slice() {
        [Cmd::LoadBacklog { generation, .. }] => *generation,
        other => panic!("expected one backlog load, got {} commands", other.len()),
    }
}

fn offered(model: &AppModel) -> Option<(BoardTab, bool)> {
    tabs_of(&model.snapshot()).map(|TabsView { selected, backlog }| (*selected, backlog.is_some()))
}

fn board_reads(cmds: &[Cmd]) -> Vec<BoardLine> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::LoadBoard {
                read: BoardRead::Board(line),
                ..
            } => Some(line.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn an_older_configuration_answer_never_takes_the_column_back() {
    let (mut model, generation) = on_kanban();

    configured(&mut model, generation - 1, 1, None);

    assert_eq!(offered(&model), Some((BoardTab::Board, true)));
    let later = load_of(&refresh(&mut model)).1;
    configured(&mut model, later, 1, None);
    assert_eq!(offered(&model), Some((BoardTab::Board, false)));
}

#[test]
fn a_hidden_answer_with_no_column_changes_nothing_on_screen() {
    let (mut model, generation) = on_kanban();
    open_backlog(&mut model);

    assert!(configured(&mut model, generation, 2, None).is_empty());

    assert_eq!(offered(&model), Some((BoardTab::Backlog, true)));
}

#[test]
fn an_answer_with_no_column_for_the_board_loading_on_backlog_lands_on_board_and_reads_it() {
    let (mut model, _) = on_kanban();
    let generation = open_backlog(&mut model);

    let cmds = configured(&mut model, generation, 1, None);

    assert_eq!(board_reads(&cmds), [kanban(1)]);
    assert!(backlog_of(&model.snapshot()).is_none());
    assert_eq!(offered(&model), Some((BoardTab::Board, false)));
}

#[test]
fn a_full_load_that_resolves_to_a_board_with_no_column_lands_on_that_board() {
    let (mut model, _) = on_kanban();
    let generation = open_backlog(&mut model);
    let cmds = model.update(Msg::BacklogListed {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation,
        boards: vec![kanban(3)],
        chosen: Some(kanban(3)),
    });
    assert!(cmds.is_empty());

    let cmds = configured(&mut model, generation, 3, None);

    assert_eq!(board_reads(&cmds), [kanban(3)]);
    assert_eq!(board_of(&model.snapshot()).unwrap().board, Some(3));
    assert_eq!(offered(&model), Some((BoardTab::Board, false)));
}

#[test]
fn a_pick_stays_on_backlog_from_scrum_to_scrum_and_to_a_kanban_board_not_known_to_lack_it() {
    let known = Configured {
        generation: 1,
        backlog: Some(BacklogColumn {
            status_ids: Vec::new(),
            board: Vec::new(),
        }),
    };
    let none = Configured {
        generation: 1,
        backlog: None,
    };
    for open_scrum in [true, false] {
        for (kind, configured, stays) in [
            (BoardKind::Scrum, None, open_scrum),
            (BoardKind::Scrum, Some(&none), open_scrum),
            (BoardKind::Kanban, Some(&known), true),
            (BoardKind::Kanban, Some(&none), false),
            (BoardKind::Kanban, None, true),
            (BoardKind::Simple, None, true),
            (BoardKind::Simple, Some(&none), false),
        ] {
            assert_eq!(
                stays_on_backlog(open_scrum, &line(7, kind), configured),
                stays,
                "{open_scrum} {kind:?} {configured:?}"
            );
        }
    }
}

fn listed(id: &str, name: &str) -> Status {
    Status {
        id: id.to_owned(),
        ..status(name)
    }
}

fn row_in(key: &str, id: &str, name: &str) -> IssueRow {
    let mut row = row_with(key, key, name);
    row.fields.status.id = id.to_owned();
    row
}

#[test]
fn the_backlog_line_names_each_status_once_from_the_project_then_a_row() {
    let book = StatusBook::new(&[TypeStatuses {
        id: "10".to_owned(),
        name: "Task".to_owned(),
        subtask: false,
        statuses: vec![
            listed("1", "Backlog"),
            listed("2", "Icebox"),
            listed("5", "Backlog"),
        ],
    }]);
    let ids: Vec<String> = ["2", "3", "4", "1", "5"]
        .iter()
        .map(|id| (*id).to_owned())
        .collect();
    let waiting = row_in("A-1", "3", "Waiting");
    let renamed = row_in("A-2", "2", "Stale name");
    let rows = [&waiting, &renamed];

    assert_eq!(
        kanban_line_names(&ids, Some(&book), &rows),
        ["Icebox", "Waiting", "Backlog"]
    );
    assert_eq!(
        kanban_line_names(&ids, None, &rows),
        ["Stale name", "Waiting"]
    );
}
