use std::collections::HashMap;

use jira_api::{IssueRow, JiraError};

use super::board_filters::LoadedTab;
use super::issue_list::assignee_of;
use super::list_end::{added_among, board_end};
use super::{AppModel, Cmd, Msg, Place};
use crate::copy::{self, ListPlace};
use crate::snapshot::{
    BoardContent, BoardIntent, BoardLineView, BoardOptionView, BoardPickerView, BoardTab,
    BoardView, CardView, ColumnView, Indicator, ListId, ViewKind,
};
use crate::state::backlog::BacklogResult;
use crate::state::board::{
    BoardAnswer, BoardCards, BoardKind, BoardLine, BoardLoad, BoardMemory, BoardRead, BoardResult,
    BoardState, Configured, Placed, ShownSprint, chosen, landing,
};
use crate::state::filter::EPIC_LEVEL;
use crate::state::highlight;
use crate::state::issue_list::RowPatch;
use crate::state::kept_list::Extent;
use crate::state::navigation::Start;
use crate::state::paged_list::Phase;
use crate::state::title_save::Kept;

pub(super) fn stays_on_backlog(
    open_scrum: bool,
    target: &BoardLine,
    configured: Option<&Configured>,
) -> bool {
    if target.kind == BoardKind::Scrum {
        open_scrum
    } else {
        configured.is_none_or(|held| held.backlog.is_some())
    }
}

impl AppModel {
    pub(super) fn board_intent(&mut self, intent: BoardIntent) -> Vec<Cmd> {
        if self.place != Place::Main || self.view != ViewKind::Board {
            return Vec::new();
        }
        match intent {
            BoardIntent::Retry if self.on_backlog() => self.retry_backlog(),
            BoardIntent::Retry => self.retry_board(),
            BoardIntent::OpenCard { key } => self.open_card(&key),
            BoardIntent::OpenEpic { card, epic } => self.open_card_epic(&card, &epic),
            BoardIntent::OpenPicker => {
                self.open_board_list();
                Vec::new()
            }
            BoardIntent::ClosePicker => {
                if let Some(load) = self.board.as_mut() {
                    load.picker = None;
                }
                Vec::new()
            }
            BoardIntent::MovePicker { down } => {
                self.move_board_focus(down);
                Vec::new()
            }
            BoardIntent::ChooseFocused => match self.board.as_ref().and_then(|load| load.picker) {
                Some(board) => self.choose_board(board),
                None => Vec::new(),
            },
            BoardIntent::Choose { board } => self.choose_board(board),
            BoardIntent::ShowTab { tab } => self.show_tab(tab),
            BoardIntent::ToggleSection { section } => {
                self.toggle_section(section);
                Vec::new()
            }
            BoardIntent::OpenRow { key } => self.open_backlog_row(&key),
            BoardIntent::OpenRowEpic { row, epic } => self.open_backlog_row_epic(&row, &epic),
            BoardIntent::MoveCard { key, column } => self.move_card(&key, column),
            BoardIntent::OpenMoveMenu { key, by_key } => {
                self.open_move_menu(&key, by_key);
                Vec::new()
            }
            BoardIntent::StepMoveMenu { down } => {
                self.step_move_menu(down);
                Vec::new()
            }
            BoardIntent::ChooseMoveHighlight => self.choose_move_highlight(),
            BoardIntent::CloseMoveMenu => {
                self.close_move_menu();
                Vec::new()
            }
            BoardIntent::MoveRow { key, to } => self.move_row(&key, to),
            BoardIntent::ToggleSelect { key } => {
                self.toggle_select(&key);
                Vec::new()
            }
            BoardIntent::RangeSelect { key } => {
                self.range_select(&key);
                Vec::new()
            }
            BoardIntent::ClearSelection => {
                self.clear_selection();
                Vec::new()
            }
            BoardIntent::OpenSelectionMenu { by_key } => {
                self.open_selection_menu(by_key);
                Vec::new()
            }
            BoardIntent::MoveSelection { to } => self.move_selection(to),
            BoardIntent::MoveToBoard { key } => self.move_to_board(Some(&key)),
            BoardIntent::MoveSelectionToBoard => self.move_to_board(None),
        }
    }

    pub(super) fn open_board_view(&mut self, project: &str) -> Vec<Cmd> {
        self.board = Some(BoardLoad::new(project));
        self.full_load()
    }

    pub(super) fn leave_board(&mut self) -> Vec<Cmd> {
        self.leave_board_filter();
        let cmds = self.stop_shown_board_lists();
        self.board = None;
        cmds
    }

    pub(super) fn full_load(&mut self) -> Vec<Cmd> {
        let generation = self.next_generation();
        let Some(project) = self.board.as_ref().map(|load| load.project.clone()) else {
            return Vec::new();
        };
        let choice = self.board_choices.get(&project).copied();
        let shown = self.listed_board(&project).cloned();
        let Some(load) = self.board.as_mut() else {
            return Vec::new();
        };
        let memory = self.board_memories.get(&project);
        let kept = memory.is_some_and(|memory| holds_view(memory, shown.as_ref()));
        load.state = if kept {
            BoardState::Shown {
                refreshing: true,
                failure: None,
            }
        } else {
            BoardState::FirstLoad
        };
        if let Some(line) = &shown {
            load.loads.insert(line.id, generation);
        }
        load.shown.clone_from(&shown);
        load.full = Some(generation);
        load.pending_list = None;
        load.sprint = None;
        load.unlisted = false;
        let mut cmds =
            vec![self.load_board_cmd(project.clone(), generation, BoardRead::Full { choice })];
        if let Some(line) = shown {
            cmds.extend(self.read_open_tab(&project, line.id, BoardTab::Board));
        }
        cmds
    }

    pub(super) fn listed_board(&self, project: &str) -> Option<&BoardLine> {
        let list = self.board_memories.get(project)?.list.as_deref()?;
        chosen(list, self.board_choices.get(project).copied())
    }

    fn load_board_cmd(&self, project: String, generation: u64, read: BoardRead) -> Cmd {
        let (types_held, statuses_held) = self.reads_held(&project);
        Cmd::LoadBoard {
            epoch: self.epoch,
            project_id: self.project_id(&project),
            project,
            generation,
            read,
            types_held,
            statuses_held,
        }
    }

    fn retry_board(&mut self) -> Vec<Cmd> {
        match &self.board {
            Some(BoardLoad {
                state:
                    BoardState::Failed(_)
                    | BoardState::Shown {
                        failure: Some(_), ..
                    },
                ..
            }) => self.refresh_board(),
            _ => Vec::new(),
        }
    }

    pub(super) fn refresh_board(&mut self) -> Vec<Cmd> {
        if self.on_backlog() {
            return self.refresh_backlog();
        }
        match &self.board {
            Some(load) if load.state != BoardState::FirstLoad => {
                let mut cmds = self.full_load();
                cmds.extend(self.restart_other_tab(BoardTab::Backlog));
                cmds
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn restart_other_tab(&mut self, tab: BoardTab) -> Vec<Cmd> {
        match self.shown_board_ids() {
            Some((project, board)) => {
                let lists = self.tab_lists(&project, board, tab);
                self.restart_lists(&project, board, &lists)
            }
            None => Vec::new(),
        }
    }

    fn picker_list(&self) -> Option<(&BoardLoad, &[BoardLine])> {
        let load = self.board.as_ref().filter(|load| !load.hides_line())?;
        load.shown.as_ref()?;
        let list = self.board_memories.get(&load.project)?.list.as_deref()?;
        (list.len() > 1).then_some((load, list))
    }

    fn open_board_list(&mut self) {
        let Some(shown) = self
            .picker_list()
            .and_then(|(load, _)| load.shown.as_ref())
            .map(|line| line.id)
        else {
            return;
        };
        if let Some(load) = self.board.as_mut() {
            load.picker = Some(shown);
        }
    }

    fn move_board_focus(&mut self, down: bool) {
        let Some(next) = self.picker_list().and_then(|(load, list)| {
            let focused = load.picker?;
            let at = list.iter().position(|line| line.id == focused);
            highlight::step(list.len(), at, down)
                .and_then(|row| list.get(row))
                .map(|line| line.id)
        }) else {
            return;
        };
        if let Some(load) = self.board.as_mut() {
            load.picker = Some(next);
        }
    }

    fn choose_board(&mut self, board: u64) -> Vec<Cmd> {
        let Some(line) = self
            .picker_list()
            .and_then(|(_, list)| list.iter().find(|line| line.id == board))
            .cloned()
        else {
            return Vec::new();
        };
        let Some(load) = self.board.as_mut() else {
            return Vec::new();
        };
        load.picker = None;
        if load.shown.as_ref().is_some_and(|shown| shown.id == board) {
            return Vec::new();
        }
        let open_scrum = load.shows_scrum();
        let project = load.project.clone();
        let mut cmds = self.stop_shown_board_lists();
        self.board_choices.insert(project.clone(), board);
        cmds.extend(self.persist_choice(&project));
        cmds.extend(self.clear_detail());
        if self.on_backlog() {
            let configured = self
                .board_memories
                .get(&project)
                .and_then(|memory| memory.configured.get(&board));
            if stays_on_backlog(open_scrum, &line, configured) {
                cmds.extend(self.backlog_pick(line));
                return cmds;
            }
            if let Some(load) = self.board.as_mut() {
                load.tab = BoardTab::Board;
            }
        }
        cmds.extend(self.load_shown_board(line));
        cmds
    }

    pub(super) fn load_shown_board(&mut self, line: BoardLine) -> Vec<Cmd> {
        let generation = self.next_generation();
        let Some(load) = self.board.as_mut() else {
            return Vec::new();
        };
        let kept = self
            .board_memories
            .get(&load.project)
            .is_some_and(|memory| memory.kept.contains_key(&line.id));
        load.state = if kept {
            BoardState::Shown {
                refreshing: true,
                failure: None,
            }
        } else {
            BoardState::FirstLoad
        };
        load.shown = Some(line.clone());
        load.full = None;
        load.pending_list = None;
        load.sprint = None;
        load.unlisted = false;
        load.loads.insert(line.id, generation);
        let project = load.project.clone();
        let board = line.id;
        let mut cmds =
            vec![self.load_board_cmd(project.clone(), generation, BoardRead::Board(line))];
        cmds.extend(self.read_open_tab(&project, board, BoardTab::Board));
        cmds
    }

    pub(super) fn board_answered(&mut self, answer: Msg) -> Vec<Cmd> {
        match answer {
            Msg::BoardListed {
                epoch,
                project,
                generation,
                boards,
                chosen,
            } if self.in_board(epoch, &project) => {
                self.board_listed(generation, boards, chosen);
            }
            Msg::BoardSprintRead {
                epoch,
                project,
                generation,
                board,
                sprint,
            } if self.in_board(epoch, &project) => {
                self.sprint_read(generation, board, sprint);
            }
            Msg::BoardLoaded {
                epoch,
                project,
                generation,
                board,
                result,
            } if self.in_board(epoch, &project) => {
                return self.board_loaded(project, generation, board, result);
            }
            Msg::BoardProjectRead {
                epoch,
                project,
                reads,
            } if self.in_board(epoch, &project) => {
                self.board_memories.entry(project).or_default().hold(reads);
            }
            Msg::BoardFilterRead {
                epoch,
                project,
                board,
                generation,
                result,
            } => {
                return self.board_filter_read(epoch, &project, board, generation, result);
            }
            Msg::BoardConfigured {
                epoch,
                project,
                generation,
                board,
                backlog,
            } if self.in_board(epoch, &project) => {
                let answer = Configured {
                    generation,
                    backlog,
                };
                return self.board_configured(project, board, answer);
            }
            _ => {}
        }
        Vec::new()
    }

    pub(super) fn in_board(&self, epoch: u64, project: &str) -> bool {
        self.in_main(epoch)
            && self
                .board
                .as_ref()
                .is_some_and(|load| load.project == project)
    }

    fn board_listed(&mut self, asked: u64, boards: Vec<BoardLine>, chosen: Option<BoardLine>) {
        let Some(load) = self.board.as_mut() else {
            return;
        };
        if load.full != Some(asked) {
            return;
        }
        if let Some(line) = &chosen {
            load.loads.insert(line.id, asked);
        }
        let memory = self.board_memories.entry(load.project.clone()).or_default();
        if view_kept(load, memory) {
            load.pending_list = Some(boards);
        } else {
            load.shown = chosen;
            load.settle_picker(&boards);
            memory.list = Some(boards);
        }
    }

    fn board_configured(&mut self, project: String, board: u64, answer: Configured) -> Vec<Cmd> {
        let asked = answer.generation;
        let lacks_column = answer.backlog.is_none();
        let memory = self.board_memories.entry(project).or_default();
        if !memory.configure(board, answer) || !lacks_column {
            return Vec::new();
        }
        let Some(load) = self.board.as_mut() else {
            return Vec::new();
        };
        let shown = load.shown.as_ref().is_some_and(|line| line.id == board);
        let listed =
            load.backlog.full == Some(asked) && load.backlog.loads.get(&board) == Some(&asked);
        if load.tab != BoardTab::Backlog || !(shown || listed) {
            return Vec::new();
        }
        let named = |list: &Option<Vec<BoardLine>>| {
            list.iter().flatten().find(|line| line.id == board).cloned()
        };
        let Some(line) = named(&load.backlog.pending_list)
            .or_else(|| named(&memory.list))
            .or_else(|| load.shown.clone().filter(|line| line.id == board))
        else {
            return Vec::new();
        };
        load.tab = BoardTab::Board;
        load.backlog.full = None;
        load.backlog.sprints = None;
        load.backlog.loads.remove(&board);
        load.shown = Some(line.clone());
        if let Some(listed) = load.backlog.pending_list.take() {
            load.settle_picker(&listed);
            memory.list = Some(listed);
        }
        self.load_shown_board(line)
    }

    fn sprint_read(&mut self, asked: u64, board: u64, sprint: Option<ShownSprint>) {
        let Some(load) = self.board.as_mut() else {
            return;
        };
        let wanted = load.loads.get(&board) == Some(&asked)
            && load.shown.as_ref().is_some_and(|line| line.id == board)
            && load.state == BoardState::FirstLoad;
        if wanted {
            load.sprint = sprint;
        }
    }

    fn board_loaded(
        &mut self,
        project: String,
        asked: u64,
        board: Option<u64>,
        result: Result<BoardAnswer, JiraError>,
    ) -> Vec<Cmd> {
        let result = result.map_err(|error| self.without_token(copy::issues_failure_line(&error)));
        let Some(load) = self.board.as_mut() else {
            return Vec::new();
        };
        let shown = load.shown.as_ref();
        let Some(landed) = landing(load.full, &mut load.loads, shown, board, asked) else {
            return Vec::new();
        };
        if !landed.current {
            return Vec::new();
        }
        if landed.follows {
            load.full = None;
        }
        self.viewed_board_loaded(project, board, result)
    }

    pub(super) fn viewed_board_loaded(
        &mut self,
        project: String,
        board: Option<u64>,
        result: Result<BoardAnswer, String>,
    ) -> Vec<Cmd> {
        match result {
            Ok(answer) => {
                let Some(load) = self.board.as_mut() else {
                    return Vec::new();
                };
                let memory = self.board_memories.entry(project.clone()).or_default();
                load.state = BoardState::Shown {
                    refreshing: false,
                    failure: None,
                };
                load.sprint = None;
                let listed = load.pending_list.take();
                load.shown = match &answer {
                    BoardAnswer::NoBoard => None,
                    BoardAnswer::NoSprint(line) => Some(line.clone()),
                    BoardAnswer::Cards(head, _) => Some(head.line.clone()),
                };
                if board.is_some() {
                    if let Some(listed) = listed {
                        load.settle_picker(&listed);
                        memory.list = Some(listed);
                    }
                } else {
                    load.picker = None;
                    memory.list = Some(Vec::new());
                }
                let mut cmds = Vec::new();
                match answer {
                    BoardAnswer::NoBoard => {}
                    BoardAnswer::NoSprint(line) => {
                        let id = line.id;
                        let running = matches!(
                            memory.kept.get(&id),
                            Some(BoardResult::Cards(cards)) if cards.kept.in_flight()
                        );
                        memory.kept.insert(id, BoardResult::NoSprint(line));
                        if running {
                            cmds.push(Cmd::StopList {
                                list: ListId::Board,
                            });
                        }
                    }
                    BoardAnswer::Cards(head, query) => {
                        cmds.extend(self.start_board_cards(
                            &project,
                            head,
                            query.map(|query| *query),
                        ));
                    }
                }
                cmds.extend(self.persist_choice(&project));
                cmds
            }
            Err(line) => {
                let Some(load) = self.board.as_mut() else {
                    return Vec::new();
                };
                let memory = self.board_memories.entry(project).or_default();
                load.pending_list = None;
                if view_kept(load, memory) {
                    load.state = BoardState::Shown {
                        refreshing: false,
                        failure: Some(line),
                    };
                } else {
                    load.state = BoardState::Failed(line);
                    if board.is_none() {
                        fail_listing(load, memory);
                    }
                }
                Vec::new()
            }
        }
    }

    fn kept_board(&self, load: &BoardLoad) -> Option<&BoardResult> {
        match load.state {
            BoardState::Shown { .. } => {
                let memory = self.board_memories.get(&load.project)?;
                memory.kept.get(&load.shown.as_ref()?.id)
            }
            BoardState::FirstLoad | BoardState::Failed(_) => None,
        }
    }

    pub(super) fn drawn_cards(&self) -> Option<&BoardCards> {
        if self.on_backlog() {
            return None;
        }
        match self.kept_board(self.board.as_ref()?)? {
            BoardResult::Cards(cards) => Some(cards),
            BoardResult::NoSprint(_) => None,
        }
    }

    pub(super) fn drawn_card(&self, key: &str) -> Option<&IssueRow> {
        let held = self.drawn_cards()?;
        held.card(key, &self.moves_on(held.head.line.id))
    }

    fn open_card(&mut self, key: &str) -> Vec<Cmd> {
        if self.drawn_card(key).is_none() {
            return Vec::new();
        }
        self.open_drawn(key, Start::BoardCard(key.to_owned()))
    }

    pub(super) fn open_drawn(&mut self, key: &str, start: Start) -> Vec<Cmd> {
        if self.pane.as_ref().is_some_and(|pane| pane.key == key) {
            self.restart_from(start);
            let mut cmds = self.retry_issue();
            cmds.extend(self.retry_epic_children());
            return cmds;
        }
        self.open_issue_pane(key, None, start, false)
    }

    fn open_card_epic(&mut self, card: &str, epic: &str) -> Vec<Cmd> {
        let Some(row) = self.drawn_card(card).cloned() else {
            return Vec::new();
        };
        self.open_drawn_epic(&row, epic, Start::CardChip(card.to_owned()))
    }

    pub(super) fn open_drawn_epic(&mut self, row: &IssueRow, epic: &str, start: Start) -> Vec<Cmd> {
        let offered = self
            .card_epic(row)
            .is_some_and(|parent| parent.key == epic && self.in_selected_project(epic));
        if !offered {
            return Vec::new();
        }
        self.navigate_to_epic(epic, start)
    }

    pub(super) fn card_epic(&self, row: &IssueRow) -> Option<jira_api::ParentRef> {
        self.shown_row(row)
            .into_owned()
            .fields
            .parent
            .filter(is_epic_parent)
    }

    pub(super) fn board_indicator(&self) -> Option<Indicator> {
        let load = self.board.as_ref()?;
        let read = indicator_of(match load.tab {
            BoardTab::Board => &load.state,
            BoardTab::Backlog => &load.backlog.state,
        });
        if read != Indicator::Updated {
            return Some(read);
        }
        let Some((memory, board)) = self
            .board_memories
            .get(&load.project)
            .zip(load.shown.as_ref().map(|line| line.id))
        else {
            return Some(read);
        };
        let tab_lists = memory.lists_of(board).into_iter().filter(|list| {
            matches!(
                (load.tab, list),
                (BoardTab::Board, ListId::Board)
                    | (
                        BoardTab::Backlog,
                        ListId::Section(_) | ListId::KanbanBacklog
                    )
            )
        });
        let mut busy = false;
        let mut failed = false;
        for kept in tab_lists.filter_map(|list| memory.list(board, list)) {
            busy |= kept.in_flight();
            failed |= kept.refresh_failed || matches!(kept.shown.phase, Phase::FailedEmpty { .. });
        }
        Some(if busy {
            Indicator::Refreshing
        } else if failed {
            Indicator::RefreshFailed
        } else {
            Indicator::Updated
        })
    }

    pub(super) fn header_board_line(&self, load: &BoardLoad) -> Option<BoardLineView> {
        if load.hides_line() {
            return None;
        }
        let list = self.board_memories.get(&load.project)?.list.as_deref()?;
        let shown = load.shown.as_ref()?;
        let several = list.len() > 1;
        let (line, sprint) = match self.backlog_line(load, shown) {
            Some(held) => held,
            None => self.board_line(load, shown, several)?,
        };
        Some(BoardLineView {
            board: copy::board_name(&line.name),
            kind: copy::board_kind(line.kind == BoardKind::Scrum),
            sprint: sprint.map(|sprint| copy::sprint_suffix(&sprint.name)),
            ends: sprint
                .and_then(|sprint| sprint.ends(self.now))
                .map(|date| copy::sprint_end_suffix(&date)),
            picker: several.then(|| BoardPickerView {
                open: load.picker.is_some(),
                focused: load.picker,
                rows: list
                    .iter()
                    .map(|board| BoardOptionView {
                        id: board.id,
                        label: copy::board_option(&board.name, board.kind == BoardKind::Scrum),
                        current: board.id == shown.id,
                    })
                    .collect(),
            }),
        })
    }

    fn backlog_line<'a>(
        &'a self,
        load: &'a BoardLoad,
        shown: &'a BoardLine,
    ) -> Option<(&'a BoardLine, Option<&'a ShownSprint>)> {
        if load.tab != BoardTab::Backlog {
            return None;
        }
        if let Some(kept) = self.kept_backlog(load) {
            return Some((&kept.line, kept.active.as_ref()));
        }
        let sprints = load.backlog.sprints.as_ref()?;
        Some((shown, sprints.active.as_ref()))
    }

    fn board_line<'a>(
        &'a self,
        load: &'a BoardLoad,
        shown: &'a BoardLine,
        several: bool,
    ) -> Option<(&'a BoardLine, Option<&'a ShownSprint>)> {
        let kept = self.kept_board(load);
        let line = match kept.map(BoardResult::line) {
            Some(line) => line,
            None if several || shown.kind != BoardKind::Scrum => shown,
            None => return None,
        };
        let sprint = match kept {
            Some(kept) => kept.sprint(),
            None => load.sprint.as_ref().filter(|_| several),
        };
        Some((line, sprint))
    }

    pub(super) fn board_view(&self, load: &BoardLoad) -> BoardView {
        let banner = match &load.state {
            BoardState::Shown { failure, .. } => failure.clone(),
            BoardState::FirstLoad | BoardState::Failed(_) => None,
        };
        let no_board = load.shown.is_none()
            && self
                .board_memories
                .get(&load.project)
                .is_some_and(BoardMemory::no_board);
        let content = match (&load.state, self.kept_board(load)) {
            (BoardState::Failed(line), _) => BoardContent::Failed(line.clone()),
            (BoardState::Shown { .. }, _) if no_board => BoardContent::NoBoard,
            (_, None) => BoardContent::Loading,
            (_, Some(BoardResult::NoSprint(_))) => BoardContent::NoSprint,
            (_, Some(BoardResult::Cards(cards))) => self.columns_view(cards),
        };
        let bar = match &content {
            BoardContent::NoBoard | BoardContent::NoSprint => None,
            BoardContent::Loading | BoardContent::Failed(_) => {
                Some(self.disabled_bar(&load.project))
            }
            BoardContent::Columns { .. } => match self.kept_board(load) {
                Some(BoardResult::Cards(cards)) => {
                    Some(self.operable_bar(&load.project, LoadedTab::Board(cards)))
                }
                Some(BoardResult::NoSprint(_)) | None => None,
            },
        };
        BoardView {
            project_key: load.project.clone(),
            board: load.shown.as_ref().map(|line| line.id),
            banner,
            bar,
            content,
            menu: None,
            selection: None,
        }
    }

    fn columns_view(&self, held: &BoardCards) -> BoardContent {
        let filtered = !held.kept.shown.query.filter().is_empty();
        let moves = self.moves_on(held.head.line.id);
        let drawn_columns = held.columns_moving(&moves);
        let loaded: usize = drawn_columns.iter().map(|(_, rows)| rows.len()).sum();
        let joined = drawn_columns
            .iter()
            .flat_map(|(_, rows)| rows)
            .filter(|row| held.kept.shown.joined(&row.key))
            .count();
        let extent = held.kept.extent(loaded);
        let quiet = held.kept.in_flight();
        let movable = held.head.line.kind != BoardKind::Scrum && held.head.sprint.is_none();
        let columns: Vec<ColumnView> = drawn_columns
            .into_iter()
            .map(|(column, rows)| ColumnView {
                name: column.name.clone(),
                count: copy::column_tally(rows.len(), extent),
                count_quiet: quiet,
                drop_line: (movable && rows.is_empty() && loaded > 0 && !filtered)
                    .then(|| copy::DROP_ISSUES_HERE.to_owned()),
                cards: rows.into_iter().map(|row| self.card_view(row)).collect(),
            })
            .collect();
        let whole = extent == Extent::Whole;
        let empty = (loaded == 0 && whole && !filtered).then(|| {
            held.head.sprint.as_ref().map_or_else(
                || copy::BOARD_EMPTY.to_owned(),
                |sprint| copy::sprint_empty(&sprint.name),
            )
        });
        let no_match = (loaded == 0 && whole && filtered).then(|| copy::NO_MATCH.to_owned());
        let drawn: Vec<&str> = columns
            .iter()
            .flat_map(|column| column.cards.iter().map(|card| card.key.as_str()))
            .collect();
        let added = added_among(ListId::Board, &held.kept, &drawn);
        BoardContent::Columns {
            empty,
            no_match,
            columns,
            movable,
            end: board_end(
                ListId::Board,
                ListPlace::Board,
                (loaded, joined),
                &held.kept,
                self.board_dimmed(),
            ),
            added,
        }
    }

    fn card_view(&self, row: &IssueRow) -> CardView {
        let saving = self.card_moves.contains(&row.key);
        let epic = self.card_epic(row).map(|parent| self.chip_for(&parent));
        let shown = self.shown_row(row);
        let fields = &shown.fields;
        let issue_type = fields.issuetype.as_ref().map(|kind| kind.name.clone());
        let priority = fields
            .priority
            .as_ref()
            .map(|priority| priority.name.clone());
        let assignee = assignee_of(&shown);
        let label = fields.labels.first().cloned();
        let mut label_text = copy::card_label(&[
            Some(&shown.key),
            issue_type.as_deref(),
            Some(&fields.summary),
            priority.as_deref(),
            Some(assignee.as_deref().unwrap_or(copy::UNASSIGNED)),
            label.as_deref(),
        ]);
        if saving {
            label_text = copy::saving_label(&label_text);
        }
        CardView {
            key: shown.key.clone(),
            summary: fields.summary.clone(),
            issue_type,
            priority,
            assignee,
            label,
            epic,
            label_text,
            saving,
        }
    }
}

pub(super) fn replay_kept(
    kept: &HashMap<String, Vec<Kept>>,
    result: &mut impl Replayed,
    asked: u64,
) {
    for (key, ends) in kept {
        if let Some(patch) = Kept::merged_since(ends, asked) {
            result.set_saved(key, &patch);
        }
    }
}

pub(super) trait Replayed {
    fn set_saved(&mut self, key: &str, patch: &RowPatch);
    fn place(&mut self, placed: &Placed);
}

impl Replayed for BoardResult {
    fn set_saved(&mut self, key: &str, patch: &RowPatch) {
        BoardResult::set_saved(self, key, patch);
    }

    fn place(&mut self, placed: &Placed) {
        BoardResult::place(self, &placed.key, placed.to, placed.row.as_ref());
    }
}

impl Replayed for BacklogResult {
    fn set_saved(&mut self, key: &str, patch: &RowPatch) {
        BacklogResult::set_saved(self, key, patch);
    }

    fn place(&mut self, placed: &Placed) {
        BacklogResult::place(self, &placed.key, placed.to, placed.row.as_ref());
    }
}

fn is_epic_parent(parent: &jira_api::ParentRef) -> bool {
    let level = parent
        .fields
        .as_ref()
        .and_then(|fields| fields.issuetype.as_ref())
        .and_then(|kind| kind.hierarchy_level);
    level == Some(EPIC_LEVEL)
}

fn indicator_of(state: &BoardState) -> Indicator {
    match state {
        BoardState::FirstLoad
        | BoardState::Shown {
            refreshing: true, ..
        } => Indicator::Refreshing,
        BoardState::Failed(_)
        | BoardState::Shown {
            failure: Some(_), ..
        } => Indicator::RefreshFailed,
        BoardState::Shown { .. } => Indicator::Updated,
    }
}

fn holds_view(memory: &BoardMemory, shown: Option<&BoardLine>) -> bool {
    shown.map_or_else(
        || memory.no_board(),
        |line| memory.kept.contains_key(&line.id),
    )
}

fn fail_listing(load: &mut BoardLoad, memory: &mut BoardMemory) {
    load.picker = None;
    if load.shows_scrum() && memory.list.is_some() {
        load.unlisted = true;
    } else {
        memory.list = None;
        load.shown = None;
    }
}

fn view_kept(load: &BoardLoad, memory: &BoardMemory) -> bool {
    matches!(load.state, BoardState::Shown { .. }) && holds_view(memory, load.shown.as_ref())
}
