use jira_api::IssueRow;

use super::{AppModel, Cmd, Msg};
use crate::copy;
use crate::snapshot::{
    BacklogContent, BacklogView, BoardTab, Category, CategoryCount, RowView, SectionKey,
    SectionView, TabsView,
};
use crate::state::backlog::{BacklogResult, KeptBacklog, Section, SprintsRead, sprint_span};
use crate::state::board::{
    BoardKind, BoardLine, BoardLoad, BoardRead, BoardResult, BoardState, ShownSprint, landing,
};
use crate::state::navigation::Start;

impl AppModel {
    pub(super) fn on_backlog(&self) -> bool {
        self.board
            .as_ref()
            .is_some_and(|load| load.tab == BoardTab::Backlog)
    }

    pub(super) fn show_tab(&mut self, tab: BoardTab) -> Vec<Cmd> {
        let offered = self
            .board
            .as_ref()
            .is_some_and(|load| self.tabs_offered(load));
        let Some(load) = self.board.as_mut() else {
            return Vec::new();
        };
        if load.tab == tab || !offered {
            return Vec::new();
        }
        load.tab = tab;
        load.picker = None;
        match tab {
            BoardTab::Backlog => {
                load.full = None;
                load.pending_list = None;
                self.backlog_full_load()
            }
            BoardTab::Board => self.full_load(),
        }
    }

    fn backlog_full_load(&mut self) -> Vec<Cmd> {
        let Some(load) = self.board.as_ref() else {
            return Vec::new();
        };
        let choice = self.board_choices.get(&load.project).copied();
        self.start_backlog_load(BoardRead::Full { choice })
    }

    pub(super) fn backlog_pick(&mut self, line: BoardLine) -> Vec<Cmd> {
        if let Some(load) = self.board.as_mut() {
            load.shown = Some(line.clone());
            load.full = None;
            load.pending_list = None;
            load.sprint = None;
        }
        self.start_backlog_load(BoardRead::Board(line))
    }

    fn start_backlog_load(&mut self, read: BoardRead) -> Vec<Cmd> {
        let generation = self.next_generation();
        let Some(load) = self.board.as_mut() else {
            return Vec::new();
        };
        let shown = load.shown.as_ref().map(|line| line.id);
        let kept = self
            .board_memories
            .get(&load.project)
            .zip(shown)
            .is_some_and(|(memory, board)| memory.backlogs.contains_key(&board));
        load.backlog.state = if kept {
            BoardState::Shown {
                refreshing: true,
                failure: None,
            }
        } else {
            BoardState::FirstLoad
        };
        load.backlog.full = matches!(read, BoardRead::Full { .. }).then_some(generation);
        if let Some(board) = shown {
            load.backlog.loads.insert(board, generation);
        }
        load.backlog.pending_list = None;
        load.backlog.sprints = None;
        let cmd = Cmd::LoadBacklog {
            epoch: self.epoch,
            project: load.project.clone(),
            generation,
            read,
        };
        self.recount_shown_backlog();
        vec![cmd]
    }

    pub(super) fn retry_backlog(&mut self) -> Vec<Cmd> {
        match self.board.as_ref().map(|load| &load.backlog.state) {
            Some(
                BoardState::Failed(_)
                | BoardState::Shown {
                    failure: Some(_), ..
                },
            ) => self.backlog_full_load(),
            _ => Vec::new(),
        }
    }

    pub(super) fn refresh_backlog(&mut self) -> Vec<Cmd> {
        match self.board.as_ref().map(|load| &load.backlog.state) {
            Some(BoardState::FirstLoad) | None => Vec::new(),
            Some(_) => self.backlog_full_load(),
        }
    }

    pub(super) fn backlog_answered(&mut self, answer: Msg) -> Vec<Cmd> {
        match answer {
            Msg::BacklogListed {
                epoch,
                project,
                generation,
                boards,
                chosen,
            } if self.in_board(epoch, &project) => {
                return self.backlog_listed(project, generation, boards, chosen);
            }
            Msg::BacklogSprintsRead {
                epoch,
                project,
                generation,
                board,
                sprint,
            } if self.in_board(epoch, &project) => {
                self.backlog_sprints_read(generation, board, sprint);
            }
            Msg::BacklogLoaded {
                epoch,
                project,
                generation,
                board,
                result,
            } if self.in_board(epoch, &project) => {
                let Some(viewed) = self.backlog_landed(board, generation) else {
                    return Vec::new();
                };
                match result {
                    Ok(mut result) => {
                        self.replay_kept(&mut result, generation);
                        return self.store_backlog(&project, result, viewed);
                    }
                    Err(error) if viewed => {
                        let line = copy::issues_failure_line(&error);
                        self.fail_backlog(self.without_token(line));
                    }
                    Err(_) => {}
                }
            }
            _ => {}
        }
        Vec::new()
    }

    fn backlog_listed(
        &mut self,
        project: String,
        asked: u64,
        boards: Vec<BoardLine>,
        chosen: Option<BoardLine>,
    ) -> Vec<Cmd> {
        let Some(load) = self.board.as_mut() else {
            return Vec::new();
        };
        if load.backlog.full != Some(asked) || load.tab != BoardTab::Backlog {
            return Vec::new();
        }
        let Some(line) = chosen else {
            load.tab = BoardTab::Board;
            load.full = None;
            return self.viewed_board_loaded(project, asked, None, Ok(BoardResult::NoBoard));
        };
        let memory = self.board_memories.entry(project).or_default();
        if line.kind == BoardKind::Scrum {
            load.backlog.loads.insert(line.id, asked);
            let kept = matches!(load.backlog.state, BoardState::Shown { .. })
                && load
                    .shown
                    .as_ref()
                    .is_some_and(|shown| memory.backlogs.contains_key(&shown.id));
            if kept {
                load.backlog.pending_list = Some(boards);
            } else {
                load.shown = Some(line);
                load.settle_picker(&boards);
                memory.list = Some(boards);
            }
            Vec::new()
        } else {
            load.tab = BoardTab::Board;
            load.backlog.full = None;
            load.shown = Some(line.clone());
            load.settle_picker(&boards);
            memory.list = Some(boards);
            self.load_shown_board(line)
        }
    }

    fn backlog_sprints_read(&mut self, asked: u64, board: u64, sprint: Option<ShownSprint>) {
        let Some(load) = self.board.as_mut() else {
            return;
        };
        let wanted = load.backlog.loads.get(&board) == Some(&asked)
            && load.shown.as_ref().is_some_and(|line| line.id == board)
            && load.backlog.state == BoardState::FirstLoad;
        if wanted {
            load.backlog.sprints = Some(SprintsRead { active: sprint });
        }
    }

    fn backlog_landed(&mut self, board: Option<u64>, asked: u64) -> Option<bool> {
        let load = self.board.as_mut()?;
        let shown = load.shown.as_ref();
        let backlog = &mut load.backlog;
        let landed = landing(backlog.full, &mut backlog.loads, shown, board, asked)?;
        if landed.follows {
            backlog.full = None;
        }
        Some(landed.current && load.tab == BoardTab::Backlog)
    }

    fn store_backlog(&mut self, project: &str, result: BacklogResult, viewed: bool) -> Vec<Cmd> {
        let Some(load) = self.board.as_mut() else {
            return Vec::new();
        };
        let memory = self.board_memories.entry(project.to_owned()).or_default();
        let line = result.line.clone();
        let count = memory.backlogs.get(&line.id).and_then(|kept| kept.count);
        memory
            .backlogs
            .insert(line.id, KeptBacklog { result, count });
        if !viewed {
            return Vec::new();
        }
        load.backlog.state = BoardState::Shown {
            refreshing: false,
            failure: None,
        };
        load.shown = Some(line);
        if let Some(listed) = load.backlog.pending_list.take() {
            load.settle_picker(&listed);
            memory.list = Some(listed);
        }
        self.recount_shown_backlog();
        self.persist_choice(project)
    }

    fn fail_backlog(&mut self, line: String) {
        let kept = self
            .board
            .as_ref()
            .and_then(|load| self.kept_backlog(load))
            .is_some();
        let Some(load) = self.board.as_mut() else {
            return;
        };
        load.backlog.pending_list = None;
        load.backlog.state = if kept {
            BoardState::Shown {
                refreshing: false,
                failure: Some(line),
            }
        } else {
            BoardState::Failed(line)
        };
    }

    pub(super) fn kept_backlog(&self, load: &BoardLoad) -> Option<&KeptBacklog> {
        match load.backlog.state {
            BoardState::Shown { .. } => {
                let memory = self.board_memories.get(&load.project)?;
                memory.backlogs.get(&load.shown.as_ref()?.id)
            }
            BoardState::FirstLoad | BoardState::Failed(_) => None,
        }
    }

    pub(super) fn recount_shown_backlog(&mut self) {
        let Some(load) = self.board.as_ref() else {
            return;
        };
        if load.tab != BoardTab::Backlog || !matches!(load.backlog.state, BoardState::Shown { .. })
        {
            return;
        }
        let Some(board) = load.shown.as_ref().map(|line| line.id) else {
            return;
        };
        if let Some(kept) = self
            .board_memories
            .get_mut(&load.project)
            .and_then(|memory| memory.backlogs.get_mut(&board))
        {
            kept.count = Some(kept.result.backlog_count());
        }
    }

    pub(super) fn toggle_section(&mut self, section: SectionKey) {
        let Some(board) = self.board.as_ref().and_then(|load| {
            let kept = self.kept_backlog(load)?;
            (load.tab == BoardTab::Backlog).then_some(kept.result.line.id)
        }) else {
            return;
        };
        let Some(memory) = self
            .board
            .as_ref()
            .and_then(|load| self.board_memories.get_mut(&load.project))
        else {
            return;
        };
        let collapsed = memory.collapsed.entry(board).or_default();
        if !collapsed.remove(&section) {
            collapsed.insert(section);
        }
    }

    fn drawn_backlog_row(&self, key: &str) -> Option<IssueRow> {
        let load = self.board.as_ref()?;
        if load.tab != BoardTab::Backlog {
            return None;
        }
        let kept = self.kept_backlog(load)?;
        let (section, row) = kept.result.row(key)?;
        let collapsed = self
            .board_memories
            .get(&load.project)?
            .collapsed
            .get(&kept.result.line.id)
            .is_some_and(|held| held.contains(&section));
        (!collapsed).then(|| row.clone())
    }

    pub(super) fn open_backlog_row(&mut self, key: &str) -> Vec<Cmd> {
        if self.drawn_backlog_row(key).is_none() {
            return Vec::new();
        }
        self.open_drawn(key, Start::BacklogRow(key.to_owned()))
    }

    pub(super) fn open_backlog_row_epic(&mut self, row: &str, epic: &str) -> Vec<Cmd> {
        let Some(held) = self.drawn_backlog_row(row) else {
            return Vec::new();
        };
        self.open_drawn_epic(&held, epic, Start::BacklogChip(row.to_owned()))
    }

    fn tabs_offered(&self, load: &BoardLoad) -> bool {
        load.shown
            .as_ref()
            .is_some_and(|line| line.kind == BoardKind::Scrum)
            && self
                .board_memories
                .get(&load.project)
                .is_some_and(|memory| memory.list.is_some())
    }

    pub(super) fn tabs_view(&self, load: &BoardLoad) -> Option<TabsView> {
        if !self.tabs_offered(load) {
            return None;
        }
        let memory = self.board_memories.get(&load.project)?;
        let count = memory
            .backlogs
            .get(&load.shown.as_ref()?.id)
            .and_then(|kept| kept.count)
            .map(|count| copy::backlog_tab_count(count.rows, count.capped));
        Some(TabsView {
            selected: load.tab,
            backlog_label: copy::backlog_tab_label(count.as_deref()),
            backlog_count: count,
        })
    }

    pub(super) fn backlog_view(&self, load: &BoardLoad) -> BacklogView {
        let banner = match &load.backlog.state {
            BoardState::Shown { failure, .. } => failure.clone(),
            BoardState::FirstLoad | BoardState::Failed(_) => None,
        };
        let content = match (&load.backlog.state, self.kept_backlog(load)) {
            (BoardState::Failed(line), _) => BacklogContent::Failed(line.clone()),
            (_, None) => BacklogContent::Loading,
            (_, Some(kept)) => {
                let collapsed = self
                    .board_memories
                    .get(&load.project)
                    .and_then(|memory| memory.collapsed.get(&kept.result.line.id));
                BacklogContent::Sections(
                    kept.result
                        .sections
                        .iter()
                        .map(|section| {
                            let expanded =
                                !collapsed.is_some_and(|held| held.contains(&section.key));
                            self.section_view(section, expanded)
                        })
                        .collect(),
                )
            }
        };
        BacklogView {
            project_key: load.project.clone(),
            board: load.shown.as_ref().map(|line| line.id),
            banner,
            content,
        }
    }

    fn section_view(&self, section: &Section, expanded: bool) -> SectionView {
        let sprint = section.sprint.as_ref();
        let (id, name) = match section.key {
            SectionKey::Sprint(id) => (
                format!("backlog-sprint-{id}"),
                sprint.map_or_else(String::new, |head| head.name.clone()),
            ),
            SectionKey::Backlog => ("backlog-section".to_owned(), copy::BACKLOG.to_owned()),
        };
        let state = sprint.map(|head| {
            let state = if head.active {
                copy::SPRINT_ACTIVE
            } else {
                copy::SPRINT_FUTURE
            };
            state.to_owned()
        });
        let dates = sprint
            .and_then(|head| sprint_span(head.start.as_deref(), head.end.as_deref(), self.now));
        let goal = sprint.and_then(|head| head.goal.clone());
        let subtitle =
            (section.key == SectionKey::Backlog).then(|| copy::BACKLOG_SUBTITLE.to_owned());
        let held = section.rows().count();
        let tallied = section.counts();
        let counts = [
            (Category::ToDo, tallied[0]),
            (Category::InProgress, tallied[1]),
            (Category::Done, tallied[2]),
        ]
        .map(|(category, count)| CategoryCount {
            category,
            count: copy::grouped(count),
        });
        let count_text = copy::section_issue_count(held, section.capped);
        let spoken: Vec<String> = counts
            .iter()
            .map(|held| format!("{} {}", copy::category_label(held.category), held.count))
            .collect();
        let label = [
            Some(name.clone()),
            state.clone(),
            subtitle.clone(),
            dates.clone(),
            goal.clone(),
            Some(spoken.join(", ")),
            Some(count_text.clone()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ");
        let rows = if expanded {
            section
                .rows()
                .map(|row| self.backlog_row_view(row))
                .collect()
        } else {
            Vec::new()
        };
        let empty = (expanded && held == 0).then(|| match section.key {
            SectionKey::Sprint(_) => copy::sprint_section_empty(&name),
            SectionKey::Backlog => copy::BACKLOG_EMPTY.to_owned(),
        });
        SectionView {
            key: section.key,
            id,
            name,
            state,
            dates,
            goal,
            subtitle,
            counts,
            count_text,
            expanded,
            rows,
            empty,
            capped: expanded && section.capped,
            label,
        }
    }

    fn backlog_row_view(&self, row: &IssueRow) -> RowView {
        let epic = self.card_epic(row).map(|parent| self.chip_for(&parent));
        let shown = self.shown_row(row);
        let more = shown.fields.labels.len().saturating_sub(2);
        let more = (more > 0).then(|| copy::more_labels(more));
        RowView {
            saving: false,
            ..self.row_view_with(&shown, false, epic, more)
        }
    }
}
