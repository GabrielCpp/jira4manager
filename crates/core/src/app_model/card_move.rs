use jira_api::{IssueStatus, JiraError, Status, Transition, parse_jira_time};

use super::{AppModel, Cmd, STATUS_ID};
use crate::copy;
use crate::state::board::{BoardKind, BoardResult};
use crate::state::card_move::{CardMove, Phase};
use crate::state::messages::Toast;
use crate::state::picker::{first_reachable, options};
use crate::state::status_change::Change;

impl AppModel {
    pub(super) fn moves_on(&self, board: u64) -> Vec<(&str, &CardMove)> {
        self.card_moves
            .iter()
            .filter(|(_, moving)| moving.board == board)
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
        vec![Cmd::ReadMoveOffer {
            epoch: self.epoch,
            key: key.to_owned(),
        }]
    }

    fn card_move_to(&self, key: &str, column: usize) -> Option<CardMove> {
        let load = self.board.as_ref()?;
        let held = self.drawn_cards()?;
        if held.line.kind == BoardKind::Scrum {
            return None;
        }
        let columns = held.columns_moving(&self.moves_on(held.line.id));
        let from = columns
            .iter()
            .position(|(_, rows)| rows.iter().any(|row| row.key == key))?;
        let (to, _) = columns.get(column).filter(|_| from != column)?;
        Some(CardMove {
            project: load.project.clone(),
            board: held.line.id,
            to: (*to).clone(),
            phase: Phase::Reading,
            row: held.row(key)?.clone(),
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
            Err(error) => {
                return self.return_card(key, Toast::board(copy::card_move_failed(key, &error)));
            }
        };
        let Some(moving) = self.card_moves.get(key) else {
            return Vec::new();
        };
        let held = self.held_status(key, moving);
        let offered = options(&transitions, &held.id);
        let Some(target) = first_reachable(&offered, &moving.to.status_ids) else {
            let text = copy::card_cannot_move(key, &held.name, &moving.to.name);
            let toast = Toast::board(self.without_token(text));
            return self.return_card(key, toast);
        };
        let blocking: Vec<&str> = target
            .fields
            .iter()
            .filter(|field| field.blocks())
            .map(|field| field.name.as_str())
            .collect();
        if !blocking.is_empty() {
            let text = copy::card_screen_fields(key, &target.status.name, &blocking);
            let toast = Toast::board_browse(self.without_token(text), key);
            return self.return_card(key, toast);
        }
        let change = Change {
            chosen: target.status.clone(),
            fields: target.fields.clone(),
        };
        let transition_id = target.transition_id.clone();
        if let Some(moving) = self.card_moves.get_mut(key) {
            moving.phase = Phase::Writing;
        }
        self.changes.begin(key, change);
        self.restart_save(key, STATUS_ID);
        vec![Cmd::RunTransition {
            epoch,
            key: key.to_owned(),
            transition_id,
        }]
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
            Some(copy::card_screen_fields(key, &change.chosen.name, &names))
        });
        let toast = match refused {
            Some(text) => Toast::board_browse(self.without_token(text), key),
            None => Toast::board(copy::card_move_failed(key, &error)),
        };
        let mut cmds = self.return_card(key, toast);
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
        self.card_moves.end(key);
        self.settle_left(key);
        let mut cmds = self.reread_epics_after(key, STATUS_ID);
        match result {
            Ok(read) => {
                let updated = parse_jira_time(&read.fields.updated).unwrap_or(self.now);
                cmds.extend(self.status_confirmed(key, read.fields.status, updated));
            }
            Err(error) => {
                let text = copy::move_unconfirmed(key, &error);
                cmds.extend(self.post(Toast::board(text)));
            }
        }
        cmds.extend(self.reload_offer(key));
        cmds
    }

    fn move_phase(&self, key: &str) -> Option<Phase> {
        self.card_moves.get(key).map(|moving| moving.phase)
    }

    fn held_status(&self, key: &str, moving: &CardMove) -> Status {
        self.board_memories
            .get(&moving.project)
            .and_then(|memory| memory.kept.get(&moving.board))
            .and_then(|result| match result {
                BoardResult::Cards(cards) => cards.row(key),
                BoardResult::NoBoard | BoardResult::NoSprint(_) => None,
            })
            .unwrap_or(&moving.row)
            .fields
            .status
            .clone()
    }

    fn return_card(&mut self, key: &str, toast: Toast) -> Vec<Cmd> {
        self.card_moves.end(key);
        self.post(toast)
    }
}
