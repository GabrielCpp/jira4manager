use jira_api::{IssueRow, JiraError};

use super::issues::assignee_of;
use super::{AppModel, Cmd, Msg, Place};
use crate::copy;
use crate::snapshot::{
    BoardContent, BoardIntent, BoardView, CardView, ColumnView, Indicator, ViewKind,
};
use crate::state::board::{BoardCards, BoardKind, BoardLine, BoardLoad, BoardResult, BoardState};
use crate::state::filters::EPIC_LEVEL;
use crate::state::navigation::Start;
use crate::state::title_save::Kept;

impl AppModel {
    pub(super) fn board_intent(&mut self, intent: BoardIntent) -> Vec<Cmd> {
        if self.place != Place::Main || self.view != ViewKind::Board {
            return Vec::new();
        }
        match intent {
            BoardIntent::Retry => self.retry_board(),
            BoardIntent::OpenCard { key } => self.open_card(&key),
            BoardIntent::OpenEpic { card, epic } => self.open_card_epic(&card, &epic),
        }
    }

    pub(super) fn open_board_view(&mut self, project: &str) -> Vec<Cmd> {
        let state = if self.board_memories.contains_key(project) {
            BoardState::Shown {
                refreshing: true,
                failure: None,
            }
        } else {
            BoardState::FirstLoad
        };
        self.load_board(project.to_owned(), state)
    }

    pub(super) fn leave_board(&mut self) {
        self.board = None;
    }

    fn load_board(&mut self, project: String, state: BoardState) -> Vec<Cmd> {
        let generation = self.next_generation();
        self.board = Some(BoardLoad {
            project: project.clone(),
            generation,
            listed: None,
            state,
        });
        vec![Cmd::LoadBoard {
            epoch: self.epoch,
            project,
            generation,
        }]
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
        let Some(load) = &self.board else {
            return Vec::new();
        };
        if load.state == BoardState::FirstLoad {
            return Vec::new();
        }
        let project = load.project.clone();
        self.open_board_view(&project)
    }

    pub(super) fn board_answered(&mut self, answer: Msg) -> Vec<Cmd> {
        match answer {
            Msg::BoardListed {
                epoch,
                project,
                generation,
                line,
            } if self.answers_board(epoch, &project, generation) => {
                if let Some(load) = self.board.as_mut() {
                    load.listed = Some(line);
                }
            }
            Msg::BoardLoaded {
                epoch,
                project,
                generation,
                result,
            } if self.answers_board(epoch, &project, generation) => {
                return self.board_loaded(project, generation, result);
            }
            _ => {}
        }
        Vec::new()
    }

    fn answers_board(&self, epoch: u64, project: &str, generation: u64) -> bool {
        self.in_main(epoch)
            && self
                .board
                .as_ref()
                .is_some_and(|load| load.project == project && load.generation == generation)
    }

    fn board_loaded(
        &mut self,
        project: String,
        asked: u64,
        result: Result<BoardResult, JiraError>,
    ) -> Vec<Cmd> {
        let result = result.map_err(|error| self.without_token(copy::issues_failure_line(&error)));
        let Some(load) = self.board.as_mut() else {
            return Vec::new();
        };
        match result {
            Ok(mut result) => {
                load.state = BoardState::Shown {
                    refreshing: false,
                    failure: None,
                };
                for (key, ends) in &self.kept {
                    if let Some(patch) = Kept::merged_since(ends, asked) {
                        result.set_saved(key, &patch);
                    }
                }
                let cmds = self.persist_choice(&project);
                self.board_memories.insert(project, result);
                cmds
            }
            Err(line) => {
                load.state = if self.board_memories.contains_key(&project) {
                    BoardState::Shown {
                        refreshing: false,
                        failure: Some(line),
                    }
                } else {
                    BoardState::Failed(line)
                };
                Vec::new()
            }
        }
    }

    fn kept_board(&self, load: &BoardLoad) -> Option<&BoardResult> {
        match load.state {
            BoardState::Shown { .. } => self.board_memories.get(&load.project),
            BoardState::FirstLoad | BoardState::Failed(_) => None,
        }
    }

    fn drawn_cards(&self) -> Option<&BoardCards> {
        match self.kept_board(self.board.as_ref()?)? {
            BoardResult::Cards(cards) => Some(cards),
            BoardResult::NoBoard | BoardResult::NoSprint(_) => None,
        }
    }

    fn drawn_card(&self, key: &str) -> Option<&IssueRow> {
        self.drawn_cards()?.card(key)
    }

    fn open_card(&mut self, key: &str) -> Vec<Cmd> {
        if self.drawn_card(key).is_none() {
            return Vec::new();
        }
        let start = Start::BoardCard(key.to_owned());
        if self.pane.as_ref().is_some_and(|pane| pane.key == key) {
            self.restart_from(start);
            let mut cmds = self.retry_issue();
            cmds.extend(self.retry_epic_children());
            return cmds;
        }
        self.open_issue_pane(key, None, start, false)
    }

    fn open_card_epic(&mut self, card: &str, epic: &str) -> Vec<Cmd> {
        let offered = self
            .drawn_card(card)
            .and_then(|row| self.card_epic(row))
            .is_some_and(|parent| parent.key == epic && self.in_selected_project(epic));
        if !offered {
            return Vec::new();
        }
        self.navigate_to_epic(epic, Start::CardChip(card.to_owned()))
    }

    fn card_epic(&self, row: &IssueRow) -> Option<jira_api::ParentRef> {
        self.shown_row(row)
            .into_owned()
            .fields
            .parent
            .filter(|parent| {
                let level = parent
                    .fields
                    .as_ref()
                    .and_then(|fields| fields.issuetype.as_ref())
                    .and_then(|kind| kind.hierarchy_level);
                level == Some(EPIC_LEVEL)
            })
    }

    pub(super) fn board_indicator(&self) -> Option<Indicator> {
        Some(match &self.board.as_ref()?.state {
            BoardState::FirstLoad
            | BoardState::Shown {
                refreshing: true, ..
            } => Indicator::Refreshing,
            BoardState::Failed(_)
            | BoardState::Shown {
                failure: Some(_), ..
            } => Indicator::RefreshFailed,
            BoardState::Shown { .. } => Indicator::Updated,
        })
    }

    pub(super) fn header_board_line(&self, load: &BoardLoad) -> Option<String> {
        let kept = self.kept_board(load);
        let line: Option<&BoardLine> = match kept {
            Some(kept) => kept.line(),
            None => load.listed.as_ref(),
        };
        let sprint = kept.and_then(BoardResult::sprint);
        line.map(|line| {
            let board = copy::board_line(&line.name, line.kind == BoardKind::Scrum);
            match sprint {
                Some(sprint) => {
                    copy::sprint_line(&board, &sprint.name, sprint.ends(self.now).as_deref())
                }
                None => board,
            }
        })
    }

    pub(super) fn board_view(&self, load: &BoardLoad) -> BoardView {
        let banner = match &load.state {
            BoardState::Shown { failure, .. } => failure.clone(),
            BoardState::FirstLoad | BoardState::Failed(_) => None,
        };
        let content = match (&load.state, self.kept_board(load)) {
            (BoardState::Failed(line), _) => BoardContent::Failed(line.clone()),
            (_, None) => BoardContent::Loading,
            (_, Some(BoardResult::NoBoard)) => BoardContent::NoBoard,
            (_, Some(BoardResult::NoSprint(_))) => BoardContent::NoSprint,
            (_, Some(BoardResult::Cards(cards))) => self.columns_view(cards),
        };
        BoardView {
            project_key: load.project.clone(),
            banner,
            content,
        }
    }

    fn columns_view(&self, held: &BoardCards) -> BoardContent {
        let columns: Vec<ColumnView> = held
            .columns()
            .into_iter()
            .map(|(column, rows)| ColumnView {
                name: column.name.clone(),
                count: copy::grouped(rows.len()),
                cards: rows.into_iter().map(|row| self.card_view(row)).collect(),
            })
            .collect();
        let empty = columns
            .iter()
            .all(|column| column.cards.is_empty())
            .then(|| {
                held.sprint.as_ref().map_or_else(
                    || copy::BOARD_EMPTY.to_owned(),
                    |sprint| copy::sprint_empty(&sprint.name),
                )
            });
        BoardContent::Columns {
            empty,
            capped: held.capped,
            columns,
        }
    }

    fn card_view(&self, row: &IssueRow) -> CardView {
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
        let label_text = copy::card_label(&[
            Some(&shown.key),
            issue_type.as_deref(),
            Some(&fields.summary),
            priority.as_deref(),
            Some(assignee.as_deref().unwrap_or(copy::UNASSIGNED)),
            label.as_deref(),
        ]);
        CardView {
            key: shown.key.clone(),
            summary: fields.summary.clone(),
            issue_type,
            priority,
            assignee,
            label,
            epic,
            label_text,
        }
    }
}
