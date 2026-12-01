use jira_api::BoardColumn;

use super::{AppModel, Cmd};
use crate::copy;
use crate::snapshot::BoardTab;
use crate::state::backlog::BacklogLists;
use crate::state::card_move::{BoardMoveRun, CardMove, MoveEnd, Phase};
use crate::state::messages::Toast;

struct Start {
    project: String,
    board: u64,
    to: BoardColumn,
    keys: Vec<String>,
    whole: bool,
}

impl AppModel {
    pub(super) fn kanban_destination(&self) -> Option<(String, u64, BoardColumn)> {
        let load = self.scrum_backlog()?;
        let kept = self.kept_backlog(load)?;
        let BacklogLists::Kanban(_) = &kept.result.lists else {
            return None;
        };
        let board = kept.result.line.id;
        let configured = self
            .board_memories
            .get(&load.project)?
            .configured
            .get(&board)?;
        let to = configured.backlog.as_ref()?.destination()?.clone();
        Some((load.project.clone(), board, to))
    }

    pub(super) fn can_move_to_board(&self) -> bool {
        self.kanban_destination().is_some()
    }

    fn board_start(&self, key: Option<&str>) -> Option<Start> {
        let (project, board, to) = self.kanban_destination()?;
        let order = self.shown_order()?;
        let selected: Vec<String> = order
            .iter()
            .filter(|held| held.drawn && held.selectable && self.selection.contains(held.key))
            .map(|held| held.key.to_owned())
            .collect();
        let (keys, whole) = match key {
            None if selected.is_empty() => return None,
            None => (selected, true),
            Some(key) => {
                let drawn = order
                    .iter()
                    .any(|held| held.key == key && held.drawn && held.selectable);
                if !drawn {
                    return None;
                }
                if self.selection.contains(key) {
                    (selected, true)
                } else {
                    (vec![key.to_owned()], false)
                }
            }
        };
        Some(Start {
            project,
            board,
            to,
            keys,
            whole,
        })
    }

    pub(super) fn move_to_board(&mut self, key: Option<&str>) -> Vec<Cmd> {
        let Some(start) = self.board_start(key) else {
            return Vec::new();
        };
        let rows: Vec<_> = {
            let Some(result) = self
                .board_memories
                .get(&start.project)
                .and_then(|memory| memory.backlogs.get(&start.board))
                .map(|kept| &kept.result)
            else {
                return Vec::new();
            };
            start
                .keys
                .iter()
                .filter(|key| !self.changes.contains(key.as_str()))
                .filter_map(|key| result.listed_any(key).cloned())
                .collect()
        };
        self.selection.drop_anchor();
        if start.whole {
            self.selection.clear();
        }
        if rows.is_empty() {
            return Vec::new();
        }
        let id = self.next_generation();
        let mut started = Vec::new();
        for row in rows {
            let key = row.key.clone();
            let moving = CardMove {
                project: start.project.clone(),
                board: start.board,
                to: start.to.clone(),
                phase: Phase::Queued,
                row,
                run: Some(id),
            };
            if self.card_moves.begin(key.as_str(), moving) {
                started.push(key);
            }
        }
        if started.is_empty() {
            return Vec::new();
        }
        let run = BoardMoveRun::new(&start.project, start.board, start.to, started);
        let window = run.first_window();
        self.board_runs.insert(id, run);
        window
            .iter()
            .flat_map(|key| self.start_offer(key))
            .collect()
    }

    fn start_offer(&mut self, key: &str) -> Vec<Cmd> {
        let Some(moving) = self.card_moves.get_mut(key) else {
            return Vec::new();
        };
        moving.phase = Phase::Reading;
        vec![Cmd::ReadMoveOffer {
            epoch: self.epoch,
            key: key.to_owned(),
            retry: true,
        }]
    }

    pub(super) fn settle_run(&mut self, id: u64, key: &str, end: MoveEnd) -> Vec<Cmd> {
        let Some(run) = self.board_runs.get_mut(&id) else {
            return Vec::new();
        };
        let confirmed = end.is_confirmed();
        run.record(key, end);
        let (project, board) = (run.project.clone(), run.board);
        let next = run.next_waiting();
        if confirmed {
            self.recount_backlog(&project, board);
        }
        let mut cmds = next.map_or_else(Vec::new, |next| self.start_offer(&next));
        let resolved = self.board_runs.get(&id).is_some_and(BoardMoveRun::resolved);
        if !resolved {
            return cmds;
        }
        let Some(run) = self.board_runs.remove(&id) else {
            return cmds;
        };
        let toast = self.run_toast(&run);
        cmds.extend(self.post(toast));
        if run.confirmed() > 0 && self.board_tab_shows(&run.project, run.board) {
            cmds.extend(self.refresh_board());
        }
        cmds
    }

    fn board_tab_shows(&self, project: &str, board: u64) -> bool {
        self.board.as_ref().is_some_and(|load| {
            load.project == project
                && load.tab == BoardTab::Board
                && load.shown.as_ref().is_some_and(|line| line.id == board)
        })
    }

    fn run_toast(&self, run: &BoardMoveRun) -> Toast {
        let failures = run.failures();
        let text = match failures.as_slice() {
            [] => {
                let column = run.confirmed_column().unwrap_or(&run.to.name);
                let text = match run.confirmed_keys().as_slice() {
                    [only] => copy::board_moved_one(only, column),
                    _ => copy::board_moved_many(run.total(), &run.to.name),
                };
                return Toast::board_confirmed(text);
            }
            [(key, end)] => Self::failure_text(key, end, &run.to.name),
            _ => {
                let keys: Vec<&str> = failures.iter().map(|(key, _)| *key).collect();
                copy::board_moves_failed(keys.len(), run.total(), &keys)
            }
        };
        let text = self.without_token(text);
        let screen = failures.iter().find(|(_, end)| end.is_screen());
        match screen {
            Some((key, _)) => Toast::board_browse(text, key),
            None => Toast::board(text),
        }
    }

    fn failure_text(key: &str, end: &MoveEnd, column: &str) -> String {
        match end {
            MoveEnd::Unreachable { from, to } => copy::card_cannot_move(key, from, to),
            MoveEnd::Screen { status, fields } => {
                let names: Vec<&str> = fields.iter().map(String::as_str).collect();
                copy::card_screen_fields(key, status, &names)
            }
            MoveEnd::Failed(error) => copy::card_move_failed(key, error),
            MoveEnd::Unread(error) => copy::board_move_unread(key, error),
            MoveEnd::Confirmed { .. } => copy::board_moved_one(key, column),
        }
    }
}
