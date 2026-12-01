use jira_api::JiraError;

use super::backlog::section_name;
use super::board::replay_kept;
use super::board_filters::matching;
use super::{AppModel, Cmd, Msg, Place, timer};
use crate::copy;
use crate::snapshot::{BoardTab, MoveItemView, MoveMenuView, SectionKey, ViewKind};
use crate::state::backlog::{Destination, MoveMenu, Section, row_destinations};
use crate::state::backlog_move::BacklogMove;
use crate::state::board::Placed;
use crate::state::content::SaveKey;
use crate::state::field_kind::FieldKind;
use crate::state::in_flight::InFlight;
use crate::state::messages::Toast;

pub(super) fn moves_of<'a>(
    moves: &'a InFlight<BacklogMove>,
    project: &str,
    board: u64,
) -> Vec<(&'a str, &'a BacklogMove)> {
    let mut held: Vec<(&str, &BacklogMove)> = moves
        .iter()
        .filter(|(_, moving)| moving.project == project && moving.board == Some(board))
        .map(|(key, moving)| (key.as_str(), moving))
        .collect();
    held.sort_by_key(|(_, moving)| moving.started);
    held
}

fn item_id(key: &str, to: SectionKey) -> String {
    match to {
        SectionKey::Sprint(id) => format!("move-menu-{key}-sprint-{id}"),
        SectionKey::Backlog => format!("move-menu-{key}-backlog"),
    }
}

struct DrawnMove {
    from: SectionKey,
    former: String,
    destinations: Vec<Destination>,
}

pub(super) struct MoveStart {
    pub to: Destination,
    pub from: SectionKey,
    pub former: String,
    pub field: Option<String>,
}

impl AppModel {
    pub(super) fn start_move(&mut self, key: &str, start: MoveStart) -> Vec<Cmd> {
        let Some(project) = self.current.clone() else {
            return Vec::new();
        };
        if self.backlog_moves.contains(key) {
            return Vec::new();
        }
        let board = self.move_board(&project);
        let row = board
            .and_then(|board| self.board_memories.get(&project)?.issue_row(board, key))
            .cloned();
        let mut cmds = timer(self.messages.clear_move_failures());
        if let Some(load) = self.board.as_mut() {
            load.backlog.menu = None;
        }
        if start.field.is_none() {
            self.end_sprint_save(key);
        }
        let to = start.to.sprint();
        let moving = BacklogMove {
            project: project.clone(),
            board,
            from: start.from,
            to: start.to,
            former: start.former,
            row,
            field: start.field,
            started: self.next_generation(),
        };
        self.backlog_moves.begin(key, moving);
        if let Some(board) = board {
            self.recount_backlog(&project, board);
        }
        cmds.push(Cmd::MoveIssue {
            epoch: self.epoch,
            key: key.to_owned(),
            to,
        });
        cmds
    }

    pub(super) fn move_board(&self, project: &str) -> Option<u64> {
        self.board
            .as_ref()
            .filter(|load| load.project == project)
            .and_then(|load| load.shown.as_ref())
            .or_else(|| self.listed_board(project))
            .map(|line| line.id)
            .or_else(|| self.board_choices.get(project).copied())
    }

    fn end_sprint_save(&mut self, key: &str) {
        let held = self
            .property_saves
            .iter()
            .find(|(at, save)| at.issue == key && save.kind == FieldKind::Sprint)
            .map(|(at, _)| at.clone());
        let Some(at) = held else {
            return;
        };
        if let Some(save) = self.property_saves.end(&at) {
            self.settle_pane_value(key, &at.field, save.pending, true);
            self.settle_left(key);
        }
    }

    pub(super) fn recount_backlog(&mut self, project: &str, board: u64) {
        let moves = moves_of(&self.backlog_moves, project, board);
        let held = self
            .board_memories
            .get_mut(project)
            .and_then(|memory| memory.backlogs.get_mut(&board))
            .filter(|kept| kept.count.is_some());
        if let Some(kept) = held {
            let count = kept.result.tab_count_with(&kept.result.overlay(&moves));
            kept.count = Some(count);
        }
    }

    pub(super) fn backlog_move_answered(&mut self, answer: Msg) -> Vec<Cmd> {
        match answer {
            Msg::IssueMoved { epoch, key, result } => {
                self.issue_moved(epoch, &key, self.token_hidden(result))
            }
            Msg::SectionsReread {
                epoch,
                project,
                board,
                generation,
                result,
            } if self.in_main(epoch) => {
                if let (Ok(sections), Some(memory)) =
                    (result, self.board_memories.get_mut(&project))
                {
                    memory.reread(board, generation, sections);
                    if let Some(held) = memory.backlogs.get_mut(&board) {
                        replay_kept(&self.kept, &mut held.result, generation);
                    }
                    self.recount_backlog(&project, board);
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn issue_moved(&mut self, epoch: u64, key: &str, result: Result<(), JiraError>) -> Vec<Cmd> {
        if !self.in_main(epoch) {
            return Vec::new();
        }
        let Some(moving) = self.backlog_moves.end(key) else {
            return Vec::new();
        };
        let confirmed = result.is_ok();
        let mut cmds = moving.field.as_ref().map_or_else(Vec::new, |field| {
            self.move_answered(&SaveKey::new(key, field), result)
        });
        if confirmed {
            cmds.extend(self.move_confirmed(key, &moving));
        } else {
            let text = self.without_token(copy::move_failed(key, &moving.former));
            cmds.extend(self.post(Toast::move_failed(text)));
        }
        if let Some(board) = moving.board {
            self.recount_backlog(&moving.project, board);
        }
        cmds
    }

    fn move_confirmed(&mut self, key: &str, moving: &BacklogMove) -> Vec<Cmd> {
        let to = moving.to.to;
        if let Some(board) = moving.board {
            let after = self.next_generation();
            let memory = self
                .board_memories
                .entry(moving.project.clone())
                .or_default();
            let row = memory
                .issue_row(board, key)
                .or(moving.row.as_ref())
                .cloned();
            memory.place(Placed {
                board,
                key: key.to_owned(),
                to,
                row,
                after,
            });
        }
        if moving.field.is_none() {
            self.settle_pane_sprint(key, moving.to.sprint_value());
        }
        let text = match to {
            SectionKey::Sprint(_) => copy::moved_to(key, &moving.to.name),
            SectionKey::Backlog => copy::moved_to_backlog(key),
        };
        let mut cmds = self.post(Toast::moved(text));
        cmds.extend(self.reread_sections(moving));
        cmds
    }

    fn reread_sections(&mut self, moving: &BacklogMove) -> Option<Cmd> {
        let board = moving.board?;
        let sections = self
            .board_memories
            .get(&moving.project)?
            .backlogs
            .get(&board)?
            .result
            .sections();
        let lists: Vec<SectionKey> = sections
            .iter()
            .map(|section: &Section| section.key)
            .filter(|key| *key == moving.from || *key == moving.to.to)
            .collect();
        if lists.is_empty() {
            return None;
        }
        Some(Cmd::RereadSections {
            epoch: self.epoch,
            project: moving.project.clone(),
            board,
            generation: self.next_generation(),
            lists,
        })
    }

    fn settle_pane_sprint(&mut self, key: &str, value: serde_json::Value) {
        if let Some(pane) = self.pane_on(key) {
            pane.hold_sprint(value);
        }
    }

    fn drawn_move(&self, key: &str) -> Option<DrawnMove> {
        let load = self
            .board
            .as_ref()
            .filter(|_| self.place == Place::Main && self.view == ViewKind::Board)?;
        if load.tab != BoardTab::Backlog || self.backlog_moves.contains(key) {
            return None;
        }
        let kept = self.kept_backlog(load)?;
        let board = kept.result.line.id;
        let moves = moves_of(&self.backlog_moves, &load.project, board);
        let moving = kept.result.overlay(&moves);
        let (from, row) = kept.result.row_with(key, &moving)?;
        let from = from?;
        let collapsed = self
            .board_memories
            .get(&load.project)?
            .collapsed
            .get(&board)
            .is_some_and(|held| held.contains(&from));
        if collapsed || matching(&self.board_filters.filters, std::iter::once(row)).is_empty() {
            return None;
        }
        let former = kept
            .result
            .sections()
            .iter()
            .find(|section| section.key == from)
            .map(section_name)?;
        let heads = kept.result.heads();
        let destinations = row_destinations(&heads, from, &self.shown_row(row), self.now);
        Some(DrawnMove {
            from,
            former,
            destinations,
        })
    }

    fn open_menu(&self) -> Option<(&MoveMenu, DrawnMove)> {
        let menu = self.board.as_ref()?.backlog.menu.as_ref()?;
        let drawn = self
            .drawn_move(&menu.key)
            .filter(|drawn| drawn.from == menu.from && !drawn.destinations.is_empty())?;
        Some((menu, drawn))
    }

    pub(super) fn open_move_menu(&mut self, key: &str, by_key: bool) {
        let Some(drawn) = self
            .drawn_move(key)
            .filter(|drawn| !drawn.destinations.is_empty())
        else {
            return;
        };
        if let Some(load) = self.board.as_mut() {
            load.picker = None;
            load.backlog.menu = Some(MoveMenu {
                key: key.to_owned(),
                from: drawn.from,
                highlight: 0,
                by_key,
            });
        }
    }

    pub(super) fn step_move_menu(&mut self, down: bool) {
        let Some((menu, drawn)) = self.open_menu() else {
            return;
        };
        let highlight = if down {
            (menu.highlight + 1).min(drawn.destinations.len() - 1)
        } else {
            menu.highlight.saturating_sub(1)
        };
        if let Some(menu) = self
            .board
            .as_mut()
            .and_then(|load| load.backlog.menu.as_mut())
        {
            menu.highlight = highlight;
        }
    }

    pub(super) fn choose_move_highlight(&mut self) -> Vec<Cmd> {
        let chosen = self.open_menu().and_then(|(menu, drawn)| {
            let to = drawn.destinations.get(menu.highlight)?.to;
            Some((menu.key.clone(), to))
        });
        chosen.map_or_else(Vec::new, |(key, to)| self.move_row(&key, to))
    }

    pub(super) fn close_move_menu(&mut self) {
        if let Some(load) = self.board.as_mut() {
            load.backlog.menu = None;
        }
    }

    pub(super) fn settle_move_menu(&mut self) {
        let offered = self.open_menu().map(|(_, drawn)| drawn.destinations.len());
        let Some(load) = self.board.as_mut() else {
            return;
        };
        match offered {
            None => load.backlog.menu = None,
            Some(count) => {
                if let Some(menu) = load.backlog.menu.as_mut() {
                    menu.highlight = menu.highlight.min(count - 1);
                }
            }
        }
    }

    pub(super) fn move_row(&mut self, key: &str, to: SectionKey) -> Vec<Cmd> {
        let Some(drawn) = self.drawn_move(key) else {
            return Vec::new();
        };
        let Some(destination) = drawn
            .destinations
            .into_iter()
            .find(|destination| destination.to == to)
        else {
            return Vec::new();
        };
        self.start_move(
            key,
            MoveStart {
                to: destination,
                from: drawn.from,
                former: drawn.former,
                field: None,
            },
        )
    }

    pub(super) fn move_menu_view(&self) -> Option<MoveMenuView> {
        let (menu, drawn) = self.open_menu()?;
        let items = drawn
            .destinations
            .into_iter()
            .enumerate()
            .map(|(at, destination)| MoveItemView {
                id: item_id(&menu.key, destination.to),
                to: destination.to,
                name: destination.name,
                detail: destination.detail,
                highlighted: at == menu.highlight,
            })
            .collect();
        Some(MoveMenuView {
            key: menu.key.clone(),
            title: copy::move_menu_title(&menu.key),
            by_key: menu.by_key,
            items,
        })
    }
}
