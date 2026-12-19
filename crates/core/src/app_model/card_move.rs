use jira_api::{IssueStatus, JiraError, Status, Transition, parse_jira_time};

use super::{AppModel, Cmd, STATUS_ID};
use crate::copy;
use crate::state::board::{BoardKind, BoardResult};
use crate::state::card_move::{CardMove, MoveEnd, Phase};
use crate::state::message::Toast;
use crate::state::picker::{first_reachable, options};

impl AppModel {
    pub(super) fn moves_on(&self, board: u64) -> Vec<(&str, &CardMove)> {
        self.card_moves
            .iter()
            .filter(|(_, moving)| moving.board == board && moving.run.is_none())
            .map(|(key, moving)| (key.as_str(), moving))
            .collect()
    }

    pub(super) fn move_card(&mut self, key: &str, column: usize) -> Vec<Cmd> {
        let Some(moving) = self.card_move_to(key, column) else {
            return Vec::new();
        };
        if self.changes.contains(key) || !self.card_moves.begin(key, moving) {
            return Vec::new();
        }
        self.restart_card_save(key);
        vec![Cmd::ReadMoveOffer {
            epoch: self.epoch,
            key: key.to_owned(),
            retry: false,
        }]
    }

    fn card_move_to(&self, key: &str, column: usize) -> Option<CardMove> {
        let load = self.board.as_ref()?;
        let held = self.drawn_cards()?;
        if held.head.line.kind == BoardKind::Scrum || held.head.sprint.is_some() {
            return None;
        }
        let columns = held.columns_moving(&self.moves_on(held.head.line.id));
        let from = columns
            .iter()
            .position(|(_, rows)| rows.iter().any(|row| row.key == key))?;
        let (to, _) = columns.get(column).filter(|_| from != column)?;
        Some(CardMove {
            project: load.project.clone(),
            board: held.head.line.id,
            to: (*to).clone(),
            phase: Phase::Reading,
            row: held.row(key)?.clone(),
            run: None,
        })
    }

    pub(super) fn move_offer_read(
        &mut self,
        epoch: u64,
        key: &str,
        result: Result<Vec<Transition>, JiraError>,
    ) -> Vec<Cmd> {
        if !self.in_main(epoch) || self.move_phase(key) != Some(Phase::Reading) {
            return Vec::new();
        }
        let transitions = match result {
            Ok(transitions) => transitions,
            Err(error) => return self.end_card_move(key, MoveEnd::Failed(error)),
        };
        let Some(moving) = self.card_moves.get(key) else {
            return Vec::new();
        };
        let held = self.held_status(key, moving);
        let offered = options(&transitions, &held.id);
        let Some(target) = first_reachable(&offered, &moving.to.status_ids) else {
            let end = MoveEnd::Unreachable {
                from: held.name,
                to: moving.to.name.clone(),
            };
            return self.end_card_move(key, end);
        };
        let blocking = target.blocking_names();
        if !blocking.is_empty() {
            let end = MoveEnd::Screen {
                status: target.status.name.clone(),
                fields: blocking.into_iter().map(str::to_owned).collect(),
            };
            return self.end_card_move(key, end);
        }
        let target = target.clone();
        if let Some(moving) = self.card_moves.get_mut(key) {
            moving.phase = Phase::Writing;
        }
        self.send_transition(key, target)
    }

    pub(super) fn move_written(&mut self, key: &str, result: Result<(), JiraError>) -> Vec<Cmd> {
        if self.move_phase(key) != Some(Phase::Writing) {
            return Vec::new();
        }
        let Err(error) = result else {
            if let Some(moving) = self.card_moves.get_mut(key) {
                moving.phase = Phase::Confirming;
            }
            return vec![Cmd::ReadStatus {
                epoch: self.epoch,
                key: key.to_owned(),
            }];
        };
        let change = self.changes.end(key);
        let refused = change.as_ref().and_then(|change| {
            let names = change.refused_names(&error)?;
            Some(MoveEnd::Screen {
                status: change.chosen.name.clone(),
                fields: names.into_iter().map(str::to_owned).collect(),
            })
        });
        let mut cmds = self.end_card_move(key, refused.unwrap_or(MoveEnd::Failed(error)));
        self.settle_left(key);
        cmds.extend(self.reload_offer(key));
        cmds
    }

    pub(super) fn move_read_back(
        &mut self,
        key: &str,
        result: Result<IssueStatus, JiraError>,
    ) -> Vec<Cmd> {
        if self.move_phase(key) != Some(Phase::Confirming) {
            return Vec::new();
        }
        self.changes.end(key);
        let moving = self.card_moves.end(key);
        self.settle_left(key);
        let mut cmds = self.reread_epics_after(key, STATUS_ID);
        let run = moving.as_ref().and_then(|moving| moving.run);
        match result {
            Ok(read) => {
                let updated = parse_jira_time(&read.fields.updated).unwrap_or(self.now);
                let column = self.column_kept(moving.as_ref(), &read.fields.status);
                cmds.extend(self.status_confirmed(key, read.fields.status, updated));
                if let Some(run) = run {
                    cmds.extend(self.settle_run(run, key, MoveEnd::Confirmed { column }));
                }
            }
            Err(error) => {
                if let Some(run) = run {
                    cmds.extend(self.settle_run(run, key, MoveEnd::Unread(error)));
                } else {
                    let text = copy::move_unconfirmed(key, &error);
                    cmds.extend(self.post(Toast::board(text)));
                }
            }
        }
        cmds.extend(self.reload_offer(key));
        cmds
    }

    fn move_phase(&self, key: &str) -> Option<Phase> {
        self.card_moves.get(key).map(|moving| moving.phase)
    }

    fn held_status(&self, key: &str, moving: &CardMove) -> Status {
        let memory = self.board_memories.get(&moving.project);
        let listed = if moving.run.is_some() {
            memory
                .and_then(|memory| memory.backlogs.get(&moving.board))
                .and_then(|kept| kept.listed_any(key))
        } else {
            memory
                .and_then(|memory| memory.kept.get(&moving.board))
                .and_then(|result| match result {
                    BoardResult::Cards(cards) => cards.row(key),
                    BoardResult::NoSprint(_) => None,
                })
        };
        listed.unwrap_or(&moving.row).fields.status.clone()
    }

    fn column_kept(&self, moving: Option<&CardMove>, status: &Status) -> String {
        moving
            .and_then(|moving| {
                let memory = self.board_memories.get(&moving.project)?;
                let configured = memory.configured.get(&moving.board)?;
                let column = configured.backlog.as_ref()?.column_of(&status.id)?;
                Some(column.to_owned())
            })
            .or_else(|| moving.map(|moving| moving.to.name.clone()))
            .unwrap_or_default()
    }

    pub(super) fn end_card_move(&mut self, key: &str, end: MoveEnd) -> Vec<Cmd> {
        let Some(moving) = self.card_moves.end(key) else {
            return Vec::new();
        };
        if let Some(run) = moving.run {
            return self.settle_run(run, key, end);
        }
        let text = match &end {
            MoveEnd::Unreachable { from, to } => Some(copy::card_cannot_move(key, from, to)),
            MoveEnd::Screen { status, fields } => {
                let names: Vec<&str> = fields.iter().map(String::as_str).collect();
                Some(copy::card_screen_fields(key, status, &names))
            }
            MoveEnd::Failed(error) => {
                return self.post(Toast::board(copy::card_move_failed(key, error)));
            }
            MoveEnd::Unread(_) | MoveEnd::Confirmed { .. } => None,
        };
        let Some(text) = text else {
            return Vec::new();
        };
        let text = self.without_token(text);
        let toast = if end.is_screen() {
            Toast::board_browse(text, key)
        } else {
            Toast::board(text)
        };
        self.post(toast)
    }
}
