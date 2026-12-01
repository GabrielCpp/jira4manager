use std::collections::HashSet;

use jira_api::IssueRow;

use super::AppModel;
use super::backlog_move::moves_of;
use super::board_filters::matching;
use crate::copy;
use crate::snapshot::{SectionKey, SelectionView};
use crate::state::backlog::{BacklogLists, Destination, DrawnKey, is_done, shared_destinations};

pub(super) struct DrawnSelection {
    pub members: Vec<(String, SectionKey)>,
    pub destinations: Vec<Destination>,
}

impl AppModel {
    pub(super) fn shown_by_filters(&self, row: &IssueRow) -> bool {
        !matching(&self.board_filters.filters, std::iter::once(row)).is_empty()
    }

    fn backlog_order(&self, project: &str, board: u64) -> Option<Vec<DrawnKey<'_>>> {
        let memory = self.board_memories.get(project)?;
        let result = memory.backlog(board)?;
        let moves = moves_of(&self.backlog_moves, project, board);
        let visible: HashSet<&str> = matching(
            &self.board_filters.filters,
            result.loaded_rows().into_iter(),
        )
        .into_iter()
        .map(|row| row.key.as_str())
        .collect();
        Some(result.drawn_order(
            &result.overlay(&moves),
            memory.collapsed.get(&board),
            |row| visible.contains(row.key.as_str()),
            |key| self.saving_in_backlog(key),
        ))
    }

    pub(super) fn saving_in_backlog(&self, key: &str) -> bool {
        self.backlog_moves.contains(key)
            || self
                .card_moves
                .get(key)
                .is_some_and(|moving| moving.run.is_some())
    }

    pub(super) fn shown_order(&self) -> Option<Vec<DrawnKey<'_>>> {
        let load = self.scrum_backlog()?;
        let board = self.kept_backlog(load)?.result.line.id;
        self.backlog_order(&load.project, board)
    }

    fn pick(&mut self, key: &str, range: bool) {
        let mut picked = std::mem::take(&mut self.selection);
        if let Some(order) = self.shown_order()
            && order
                .iter()
                .any(|held| held.key == key && held.drawn && held.selectable)
        {
            if range {
                picked.range_to(&order, key);
            } else {
                picked.toggle(key);
            }
        }
        self.selection = picked;
    }

    pub(super) fn toggle_select(&mut self, key: &str) {
        self.pick(key, false);
    }

    pub(super) fn range_select(&mut self, key: &str) {
        self.pick(key, true);
    }

    pub(super) fn clear_selection(&mut self) {
        if self.scrum_backlog().is_some() {
            self.selection.clear();
        }
    }

    pub(super) fn settle_selection(&mut self) {
        let Some(project) = self.current.clone() else {
            return;
        };
        let board = self.move_board(&project);
        self.selection.rescope(&project, board);
        let Some(board) = board.filter(|_| !self.selection.is_idle()) else {
            return;
        };
        let mut picked = std::mem::take(&mut self.selection);
        if let Some(order) = self.backlog_order(&project, board) {
            let eligible: HashSet<&str> = order
                .iter()
                .filter(|held| held.selectable)
                .map(|held| held.key)
                .collect();
            picked.retain(|key| eligible.contains(key));
        }
        self.selection = picked;
    }

    pub(super) fn drawn_selection(&self) -> Option<DrawnSelection> {
        let load = self.scrum_backlog()?;
        if self.selection.is_empty() {
            return None;
        }
        let result = &self.kept_backlog(load)?.result;
        if let BacklogLists::Kanban(_) = &result.lists {
            let members = self
                .shown_order()?
                .into_iter()
                .filter(|held| self.selection.contains(held.key))
                .map(|held| (held.key.to_owned(), held.section))
                .collect();
            return Some(DrawnSelection {
                members,
                destinations: Vec::new(),
            });
        }
        let members: Vec<(String, SectionKey)> = self
            .shown_order()?
            .into_iter()
            .filter(|held| self.selection.contains(held.key))
            .filter(|held| {
                result
                    .listed(held.key)
                    .is_some_and(|row| !is_done(&self.shown_row(row)))
            })
            .map(|held| (held.key.to_owned(), held.section))
            .collect();
        let sections: Vec<SectionKey> = members.iter().map(|(_, section)| *section).collect();
        let destinations = shared_destinations(&result.heads(), &sections, self.now);
        Some(DrawnSelection {
            members,
            destinations,
        })
    }

    pub(super) fn kanban_shown(&self) -> bool {
        self.scrum_backlog()
            .and_then(|load| self.kept_backlog(load))
            .is_some_and(|kept| matches!(kept.result.lists, BacklogLists::Kanban(_)))
    }

    pub(super) fn selection_view(&self) -> Option<SelectionView> {
        let drawn = self.drawn_selection()?;
        let count = self.selection.count();
        Some(SelectionView {
            count,
            text: copy::selected_count(count),
            keys: self
                .shown_order()?
                .into_iter()
                .filter(|held| self.selection.contains(held.key))
                .map(|held| held.key.to_owned())
                .collect(),
            can_move: !drawn.destinations.is_empty() || self.can_move_to_board(),
            to_board: self.kanban_shown(),
        })
    }
}
