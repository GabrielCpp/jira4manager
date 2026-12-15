use jira_api::JiraError;

use super::board_lists::{BOARD_RUN, current_query};
use super::{AppModel, Cmd, timer};
use crate::copy;
use crate::snapshot::{BoardTab, ListId};
use crate::state::board::{BoardResult, BoardState};
use crate::state::issue_filter::IssueFilter;
use crate::state::kept_list::KeptList;
use crate::state::refused_filter::LineSource;

pub(super) fn in_tab(tab: BoardTab, list: ListId) -> bool {
    matches!(
        (tab, list),
        (BoardTab::Board, ListId::Board)
            | (
                BoardTab::Backlog,
                ListId::Section(_) | ListId::KanbanBacklog
            )
    )
}

impl AppModel {
    pub(super) fn open_tab(&self) -> BoardTab {
        if self.on_backlog() {
            BoardTab::Backlog
        } else {
            BoardTab::Board
        }
    }

    pub(super) fn tab_lists(&self, project: &str, board: u64, tab: BoardTab) -> Vec<ListId> {
        self.board_memories
            .get(project)
            .map(|memory| memory.lists_of(board))
            .unwrap_or_default()
            .into_iter()
            .filter(|&list| in_tab(tab, list))
            .collect()
    }

    pub(super) fn board_asked(&self) -> IssueFilter {
        self.board_filters.run.asked().clone()
    }

    pub(super) fn board_dimmed(&self) -> bool {
        self.board_filters.run.dimmed()
    }

    fn tab_loading(&self) -> bool {
        let Some(load) = self.board.as_ref() else {
            return false;
        };
        let state = match load.tab {
            BoardTab::Board => &load.state,
            BoardTab::Backlog => &load.backlog.state,
        };
        matches!(
            state,
            BoardState::FirstLoad
                | BoardState::Shown {
                    refreshing: true,
                    ..
                }
        )
    }

    pub(super) fn read_open_tab(&mut self, project: &str, board: u64, tab: BoardTab) -> Vec<Cmd> {
        self.pause.stop();
        self.board_filters.settle(project, Some(board));
        let sent = self.board_filters.filters.sent();
        let lists = self.tab_lists(project, board, tab);
        let differs = lists.iter().any(|&list| {
            self.board_memories
                .get(project)
                .and_then(|memory| memory.list(board, list))
                .is_some_and(|kept| *current_query(kept).filter() != sent)
        });
        let owed =
            self.board_filters.run.in_flight() || differs || (lists.is_empty() && !sent.is_empty());
        if owed {
            self.send_tab_filter(project, board, tab, &sent)
        } else {
            self.restart_lists(project, board, &lists)
        }
    }

    pub(super) fn send_board_filter(&mut self) -> Vec<Cmd> {
        let Some((project, board)) = self.shown_board_ids() else {
            self.pause.stop();
            return Vec::new();
        };
        let sent = self.board_filters.filters.sent();
        let tab = self.open_tab();
        self.send_tab_filter(&project, board, tab, &sent)
    }

    fn send_tab_filter(
        &mut self,
        project: &str,
        board: u64,
        tab: BoardTab,
        sent: &IssueFilter,
    ) -> Vec<Cmd> {
        self.pause.stop();
        self.board_filters.run.send(sent);
        let lists = self.tab_lists(project, board, tab);
        self.with_board_memory((project, board), |memory, next| {
            let mut asked = Vec::new();
            for list in lists {
                let Some(kept) = memory.list_mut(board, list) else {
                    continue;
                };
                let query = current_query(kept).with_filter(sent.clone());
                if query.asks_nothing() {
                    *kept = KeptList::settled(query, next());
                    continue;
                }
                let generation = next();
                let asks = kept.restart_with(query, generation, next, BOARD_RUN);
                asked.push((list, asks));
            }
            asked
        })
    }

    pub(super) fn settle_tab_run(&mut self) {
        if !self.board_filters.run.filtering() {
            return;
        }
        let Some((project, board)) = self.shown_board_ids() else {
            self.board_filters.run.stop();
            return;
        };
        let tab = self.open_tab();
        let lists = self.tab_lists(&project, board, tab);
        if lists.is_empty() {
            if !self.tab_loading() {
                self.board_filters.run.stop();
            }
            return;
        }
        let settled = self.board_memories.get(&project).is_some_and(|memory| {
            lists.iter().all(|&list| {
                memory
                    .list(board, list)
                    .is_none_or(KeptList::first_page_settled)
            })
        });
        if !settled {
            return;
        }
        let saving = self.kanban_saving(board);
        for &list in &lists {
            let Some(kept) = self
                .board_memories
                .get_mut(&project)
                .and_then(|memory| memory.list_mut(board, list))
            else {
                continue;
            };
            if kept.restart.is_none() {
                continue;
            }
            let former = kept.shown.rows.clone();
            kept.land();
            self.land_head(&project, board, list, Some(former), &saving);
        }
        if let Some(held) = self
            .board_memories
            .get_mut(&project)
            .and_then(|memory| memory.backlogs.get_mut(&board))
        {
            for &list in &lists {
                if let ListId::Section(key) = list {
                    held.settle_ownership(key);
                }
            }
        }
        self.board_filters.run.landed();
        self.settle_selection();
    }

    fn drop_tab_restarts(&mut self, project: &str, board: u64) -> Vec<Cmd> {
        let tab = self.open_tab();
        let lists = self.tab_lists(project, board, tab);
        let mut stopped = Vec::new();
        let asked = self.with_board_memory((project, board), |memory, next| {
            if let Some(BoardResult::Cards(cards)) = memory.kept.get_mut(&board) {
                cards.next = None;
            }
            let mut asked = Vec::new();
            for list in lists {
                let Some(kept) = memory.list_mut(board, list) else {
                    continue;
                };
                if kept.restart.is_none() {
                    continue;
                }
                stopped.push(list);
                let asks = kept.drop_restart(next());
                asked.push((list, asks));
            }
            asked
        });
        let mut cmds: Vec<Cmd> = stopped
            .into_iter()
            .map(|list| Cmd::StopList { list })
            .collect();
        cmds.extend(asked);
        cmds
    }

    pub(super) fn refuse_tab(&mut self, error: &JiraError) -> Vec<Cmd> {
        let Some((project, board)) = self.shown_board_ids() else {
            return Vec::new();
        };
        let cmds = self.drop_tab_restarts(&project, board);
        self.board_filters
            .run
            .refuse(copy::filter_refusal_line(error));
        cmds
    }

    pub(super) fn start_board_pause(&mut self) -> Vec<Cmd> {
        let mut cmds = Vec::new();
        if let Some((project, board)) = self.shown_board_ids() {
            self.board_filters.run.tick();
            cmds = self.drop_tab_restarts(&project, board);
        }
        let stamp = self.next_generation();
        cmds.extend(timer(Some(self.pause.restart(stamp))));
        cmds
    }

    pub(super) fn try_board_filter_again(&mut self) -> Vec<Cmd> {
        if self.board_filters.run.refused.source() == Some(LineSource::People) {
            return self.try_people_again();
        }
        self.send_board_filter()
    }

    pub(super) fn leave_board_filter(&mut self) {
        self.pause.stop();
        self.board_filters.run.stop();
    }
}
