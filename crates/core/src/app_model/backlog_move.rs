use std::collections::HashMap;

use jira_api::JiraError;

use super::backlog::section_name;
use super::board::replay_kept;
use super::{AppModel, Cmd, Msg, Place, timer};
use crate::copy;
use crate::snapshot::{BoardTab, MenuSubject, MoveItemView, MoveMenuView, SectionKey, ViewKind};
use crate::state::backlog::{Destination, MoveMenu, MoveSubject, Section, row_destinations};
use crate::state::backlog_move::{BacklogMove, MoveRun};
use crate::state::board::Placed;
use crate::state::content_edit::SaveKey;
use crate::state::field_kind::FieldKind;
use crate::state::in_flight::InFlight;
use crate::state::message::Toast;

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

fn item_id(subject: &str, to: SectionKey) -> String {
    match to {
        SectionKey::Sprint(id) => format!("move-menu-{subject}-sprint-{id}"),
        SectionKey::Backlog => format!("move-menu-{subject}-backlog"),
    }
}

struct DrawnMove {
    from: SectionKey,
    destinations: Vec<Destination>,
}

pub(super) struct MoveStart {
    pub keys: Vec<(String, SectionKey)>,
    pub to: Destination,
    pub field: Option<String>,
    pub former: Option<String>,
    pub picked: bool,
}

impl AppModel {
    pub(super) fn start_run(&mut self, start: MoveStart) -> Vec<Cmd> {
        let Some(project) = self.current.clone() else {
            return Vec::new();
        };
        let Some((_, first)) = start.keys.first() else {
            return Vec::new();
        };
        let first = *first;
        if start
            .keys
            .iter()
            .any(|(key, _)| self.backlog_moves.contains(key))
        {
            return Vec::new();
        }
        let board = self.move_board(&project);
        let mut cmds = timer(self.messages.clear_move_failures());
        if let Some(load) = self.board.as_mut() {
            load.backlog.menu = None;
        }
        if start.picked {
            self.selection.clear();
        } else {
            self.selection.drop_anchor();
        }
        let run = self.next_generation();
        let (former, listed_name) = self.former_places(&project, board, &start.keys, first);
        let to = start.to.sprint();
        let mut moving = MoveRun {
            project: project.clone(),
            board,
            to: start.to,
            keys: start.keys.iter().map(|(key, _)| key.clone()).collect(),
            sent: 0,
            field: start.field,
            sources: former.keys().copied().collect(),
            former,
            former_name: start.former.unwrap_or(listed_name),
            picked: start.picked,
            era: self.selection.era(),
        };
        for (key, from) in &start.keys {
            if moving.field.is_none() {
                self.end_sprint_save(key);
            }
            let row = board
                .and_then(|board| self.board_memories.get(&project)?.issue_row(board, key))
                .cloned();
            let held = BacklogMove {
                project: project.clone(),
                board,
                from: *from,
                to: moving.to.clone(),
                row,
                started: self.next_generation(),
            };
            self.backlog_moves.begin(key, held);
        }
        if let Some(board) = board {
            self.recount_backlog(&project, board);
        }
        if let Some(keys) = moving.next_batch() {
            cmds.push(Cmd::MoveIssues {
                epoch: self.epoch,
                run,
                keys,
                to,
            });
        }
        self.move_runs.insert(run, moving);
        cmds
    }

    fn former_places(
        &self,
        project: &str,
        board: Option<u64>,
        keys: &[(String, SectionKey)],
        first: SectionKey,
    ) -> (HashMap<SectionKey, Vec<String>>, String) {
        let kept = board.and_then(|board| self.board_memories.get(project)?.backlog(board));
        let sections: &[Section] = kept.map_or(&[], |kept| kept.sections());
        let former = keys
            .iter()
            .map(|(_, from)| {
                let listed = sections
                    .iter()
                    .find(|section| section.key == *from)
                    .map(|section| {
                        let rows = section.list.rows().iter();
                        rows.map(|row| row.key.clone()).collect()
                    });
                (*from, listed.unwrap_or_default())
            })
            .collect();
        let name = sections
            .iter()
            .find(|section| section.key == first)
            .map_or_else(String::new, section_name);
        (former, name)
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
            Msg::IssuesMoved { epoch, run, result } => {
                self.run_answered(epoch, run, self.token_hidden(result))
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

    fn run_answered(&mut self, epoch: u64, run: u64, result: Result<(), JiraError>) -> Vec<Cmd> {
        if !self.in_main(epoch) {
            return Vec::new();
        }
        let Some(moving) = self.move_runs.get_mut(&run) else {
            return Vec::new();
        };
        if result.is_ok()
            && let Some(keys) = moving.next_batch()
        {
            let to = moving.to.sprint();
            return vec![Cmd::MoveIssues {
                epoch,
                run,
                keys,
                to,
            }];
        }
        let Some(moving) = self.move_runs.remove(&run) else {
            return Vec::new();
        };
        let ended: Vec<(&str, BacklogMove)> = moving
            .keys
            .iter()
            .filter_map(|key| Some((key.as_str(), self.backlog_moves.end(key)?)))
            .collect();
        let confirmed = result.is_ok();
        let mut cmds = match (&moving.field, moving.keys.first()) {
            (Some(field), Some(key)) => self.move_answered(&SaveKey::new(key, field), result),
            _ => Vec::new(),
        };
        if confirmed {
            cmds.extend(self.run_confirmed(&moving, &ended));
        } else {
            cmds.extend(self.run_returned(&moving, &ended));
        }
        if let Some(board) = moving.board {
            self.recount_backlog(&moving.project, board);
        }
        cmds
    }

    fn run_confirmed(&mut self, moving: &MoveRun, ended: &[(&str, BacklogMove)]) -> Vec<Cmd> {
        let to = moving.to.to;
        for (key, held) in ended {
            if let Some(board) = moving.board {
                let after = self.next_generation();
                let memory = self
                    .board_memories
                    .entry(moving.project.clone())
                    .or_default();
                let row = memory.issue_row(board, key).or(held.row.as_ref()).cloned();
                memory.place(Placed {
                    board,
                    key: (*key).to_owned(),
                    to,
                    row,
                    after,
                });
            }
            if moving.field.is_none() {
                self.settle_pane_sprint(key, moving.to.sprint_value());
            }
        }
        let name = &moving.to.name;
        let text = match (moving.keys.as_slice(), to) {
            ([key], SectionKey::Sprint(_)) => copy::moved_to(key, name),
            ([key], SectionKey::Backlog) => copy::moved_to_backlog(key),
            (keys, SectionKey::Sprint(_)) => copy::moved_many_to(keys.len(), name),
            (keys, SectionKey::Backlog) => copy::moved_many_to_backlog(keys.len()),
        };
        let mut cmds = self.post(Toast::moved(text));
        cmds.extend(self.reread_sections(moving));
        cmds
    }

    fn run_returned(&mut self, moving: &MoveRun, ended: &[(&str, BacklogMove)]) -> Vec<Cmd> {
        if let Some(held) = moving.board.and_then(|board| {
            self.board_memories
                .get_mut(&moving.project)?
                .backlogs
                .get_mut(&board)
        }) {
            for (key, entry) in ended {
                let former = moving
                    .former
                    .get(&entry.from)
                    .map_or(&[][..], Vec::as_slice);
                held.result.restore(key, entry.from, moving.to.to, former);
            }
        }
        if moving.picked && moving.era == self.selection.era() {
            self.selection.add(&moving.keys);
        }
        let text = match moving.keys.as_slice() {
            [key] => copy::move_failed(key, &moving.former_name),
            keys => copy::many_did_not_move(keys.len()),
        };
        let text = self.without_token(text);
        self.post(Toast::move_failed(text))
    }

    fn reread_sections(&mut self, moving: &MoveRun) -> Option<Cmd> {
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
            .filter(|key| moving.sources.contains(key) || *key == moving.to.to)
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
        let load = self.scrum_backlog()?;
        if self.backlog_moves.contains(key) {
            return None;
        }
        let (kept, from, row) = self.uncollapsed_row(load, key)?;
        let from = from?;
        if !self.shown_by_filters(row) {
            return None;
        }
        let heads = kept.result.heads();
        let destinations = row_destinations(&heads, from, &self.shown_row(row), self.now);
        Some(DrawnMove { from, destinations })
    }

    pub(super) fn scrum_backlog(&self) -> Option<&crate::state::board::BoardLoad> {
        self.board
            .as_ref()
            .filter(|_| self.place == Place::Main && self.view == ViewKind::Board)
            .filter(|load| load.tab == BoardTab::Backlog)
    }

    fn offered(&self, subject: &MoveSubject) -> Option<Vec<Destination>> {
        let destinations = match subject {
            MoveSubject::Row { key, from } => {
                self.drawn_move(key)
                    .filter(|drawn| drawn.from == *from)?
                    .destinations
            }
            MoveSubject::Selection { members, .. } => {
                let drawn = self.drawn_selection()?;
                if drawn.members != *members {
                    return None;
                }
                drawn.destinations
            }
        };
        (!destinations.is_empty()).then_some(destinations)
    }

    fn open_menu(&self) -> Option<(&MoveMenu, Vec<Destination>)> {
        let menu = self.board.as_ref()?.backlog.menu.as_ref()?;
        let destinations = self.offered(&menu.subject)?;
        Some((menu, destinations))
    }

    fn show_menu(&mut self, subject: MoveSubject, by_key: bool) {
        if self.offered(&subject).is_none() {
            return;
        }
        if let Some(load) = self.board.as_mut() {
            load.picker = None;
            load.backlog.menu = Some(MoveMenu {
                subject,
                highlight: 0,
                by_key,
            });
        }
    }

    pub(super) fn open_move_menu(&mut self, key: &str, by_key: bool) {
        if self.selection.contains(key) {
            if self.drawn_move(key).is_some() {
                self.open_picked_menu(Some(key.to_owned()), by_key);
            }
            return;
        }
        let Some(drawn) = self.drawn_move(key) else {
            return;
        };
        let subject = MoveSubject::Row {
            key: key.to_owned(),
            from: drawn.from,
        };
        self.show_menu(subject, by_key);
    }

    pub(super) fn open_selection_menu(&mut self, by_key: bool) {
        self.open_picked_menu(None, by_key);
    }

    fn open_picked_menu(&mut self, row: Option<String>, by_key: bool) {
        let Some(drawn) = self.drawn_selection() else {
            return;
        };
        let subject = MoveSubject::Selection {
            row,
            members: drawn.members,
        };
        self.show_menu(subject, by_key);
    }

    pub(super) fn step_move_menu(&mut self, down: bool) {
        let Some((menu, destinations)) = self.open_menu() else {
            return;
        };
        let highlight = if down {
            (menu.highlight + 1).min(destinations.len() - 1)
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
        let chosen = self.open_menu().and_then(|(menu, destinations)| {
            let to = destinations.get(menu.highlight)?.to;
            Some((menu.subject.clone(), to))
        });
        match chosen {
            Some((MoveSubject::Row { key, .. }, to)) => self.move_row(&key, to),
            Some((MoveSubject::Selection { .. }, to)) => self.move_selection(to),
            None => Vec::new(),
        }
    }

    pub(super) fn close_move_menu(&mut self) {
        if let Some(load) = self.board.as_mut() {
            load.backlog.menu = None;
        }
    }

    pub(super) fn settle_move_menu(&mut self) {
        let offered = self.open_menu().map(|(_, destinations)| destinations.len());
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
        if self.selection.contains(key) {
            return self.move_selection(to);
        }
        let Some(destination) = drawn
            .destinations
            .into_iter()
            .find(|destination| destination.to == to)
        else {
            return Vec::new();
        };
        self.start_run(MoveStart {
            keys: vec![(key.to_owned(), drawn.from)],
            to: destination,
            field: None,
            former: None,
            picked: false,
        })
    }

    pub(super) fn move_selection(&mut self, to: SectionKey) -> Vec<Cmd> {
        let Some(drawn) = self.drawn_selection() else {
            return Vec::new();
        };
        let Some(destination) = drawn
            .destinations
            .into_iter()
            .find(|destination| destination.to == to)
        else {
            return Vec::new();
        };
        let keys = drawn
            .members
            .into_iter()
            .filter(|(_, from)| *from != to)
            .collect();
        self.start_run(MoveStart {
            keys,
            to: destination,
            field: None,
            former: None,
            picked: true,
        })
    }

    pub(super) fn move_menu_view(&self) -> Option<MoveMenuView> {
        let (menu, destinations) = self.open_menu()?;
        let (subject, title, named) = match &menu.subject {
            MoveSubject::Row { key, .. } => (
                MenuSubject::Row(key.clone()),
                copy::move_menu_title(key),
                key.as_str(),
            ),
            MoveSubject::Selection { row, members } => {
                let title = match members.as_slice() {
                    [(key, _)] => copy::move_menu_title(key),
                    _ => copy::move_many_title(self.selection.count()),
                };
                let subject = MenuSubject::Selection { row: row.clone() };
                (subject, title, "selection")
            }
        };
        let items = destinations
            .into_iter()
            .enumerate()
            .map(|(at, destination)| MoveItemView {
                id: item_id(named, destination.to),
                to: destination.to,
                name: destination.name,
                detail: destination.detail,
                highlighted: at == menu.highlight,
            })
            .collect();
        Some(MoveMenuView {
            subject,
            title,
            by_key: menu.by_key,
            items,
        })
    }
}
