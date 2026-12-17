use jira_api::IssueRow;

use super::backlog_move::moves_of;
use super::board::stays_on_backlog;
use super::board_filters::LoadedTab;
use super::list_end::{added_among, board_end};
use super::{AppModel, Cmd, Msg};
use crate::copy::{self, ListPlace};
use crate::snapshot::{
    BacklogContent, BacklogTabView, BacklogView, BoardTab, Category, CategoryCount, FoldedRow,
    KanbanBacklogView, ListId, MoveControl, RowView, SectionKey, SectionView, TabsView,
};
use crate::state::backlog::{
    BacklogAnswer, BacklogLists, BacklogResult, KanbanList, Moving, Section, SprintHead,
    SprintsRead, category_counts, is_done, row_destinations, sprint_span,
};
use crate::state::board::{
    BoardAnswer, BoardKind, BoardLine, BoardLoad, BoardRead, BoardState, ShownSprint, landing,
};
use crate::state::groups::StatusBook;
use crate::state::kept_list::Extent;
use crate::state::navigation::Start;

pub(super) fn kanban_line_names<'a>(
    status_ids: &[String],
    book: Option<&'a StatusBook>,
    rows: &[&'a IssueRow],
) -> Vec<&'a str> {
    let mut names = Vec::new();
    for id in status_ids {
        let name = book.and_then(|book| book.name_of(id)).or_else(|| {
            rows.iter()
                .find(|row| row.fields.status.id == *id)
                .map(|row| row.fields.status.name.as_str())
        });
        if let Some(name) = name
            && !names.contains(&name)
        {
            names.push(name);
        }
    }
    names
}

struct Offer<'a> {
    heads: &'a [SprintHead],
    picked: Vec<SectionKey>,
}

pub(super) fn section_name(section: &Section) -> String {
    match section.key {
        SectionKey::Sprint(_) => section
            .sprint
            .as_ref()
            .map_or_else(String::new, |head| head.name.clone()),
        SectionKey::Backlog => copy::BACKLOG.to_owned(),
    }
}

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
            .is_some_and(|load| self.backlog_offered(load));
        let Some(load) = self.board.as_mut() else {
            return Vec::new();
        };
        if load.tab == tab || !offered {
            return Vec::new();
        }
        load.tab = tab;
        load.picker = None;
        load.backlog.menu = None;
        self.board_filters.filters.values.close_list();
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
            load.backlog.menu = None;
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
        let project = load.project.clone();
        let scrum = load.shows_scrum();
        let (types_held, statuses_held) = self.reads_held(&project);
        let cmd = Cmd::LoadBacklog {
            epoch: self.epoch,
            project_id: self.project_id(&project),
            project: project.clone(),
            generation,
            read,
            scrum,
            types_held,
            statuses_held,
        };
        let mut cmds = vec![cmd];
        if let Some(board) = shown {
            cmds.extend(self.read_open_tab(&project, board, BoardTab::Backlog));
        }
        cmds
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
            Some(_) => {
                let mut cmds = self.backlog_full_load();
                cmds.extend(self.restart_other_tab(BoardTab::Board));
                cmds
            }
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
                    Ok(answer) => return self.store_backlog(&project, answer, viewed),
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
        let open_scrum = load.shows_scrum();
        let Some(line) = chosen else {
            load.tab = BoardTab::Board;
            load.full = None;
            return self.viewed_board_loaded(project, None, Ok(BoardAnswer::NoBoard));
        };
        let memory = self.board_memories.entry(project).or_default();
        if stays_on_backlog(open_scrum, &line, memory.configured.get(&line.id)) {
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

    fn store_backlog(&mut self, project: &str, answer: BacklogAnswer, viewed: bool) -> Vec<Cmd> {
        let line = answer.line.clone();
        let (mut cmds, rereads_kanban) = self.start_section_lists(project, answer);
        if !viewed {
            return cmds;
        }
        let Some(load) = self.board.as_mut() else {
            return cmds;
        };
        let memory = self.board_memories.entry(project.to_owned()).or_default();
        let failure = match &mut load.backlog.state {
            BoardState::Shown { failure, .. } => failure.take().filter(|_| !rereads_kanban),
            BoardState::FirstLoad | BoardState::Failed(_) => None,
        };
        load.backlog.state = BoardState::Shown {
            refreshing: false,
            failure,
        };
        load.shown = Some(line);
        if let Some(listed) = load.backlog.pending_list.take() {
            load.settle_picker(&listed);
            memory.list = Some(listed);
        }
        cmds.extend(self.persist_choice(project));
        cmds
    }

    pub(super) fn fail_backlog(&mut self, line: String) {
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

    pub(super) fn kept_backlog(&self, load: &BoardLoad) -> Option<&BacklogResult> {
        match load.backlog.state {
            BoardState::Shown { .. } => {
                let memory = self.board_memories.get(&load.project)?;
                memory.backlogs.get(&load.shown.as_ref()?.id)
            }
            BoardState::FirstLoad | BoardState::Failed(_) => None,
        }
    }

    pub(super) fn toggle_section(&mut self, section: SectionKey) {
        let Some(board) = self.board.as_ref().and_then(|load| {
            let kept = self.kept_backlog(load)?;
            (load.tab == BoardTab::Backlog).then_some(kept.line.id)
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

    pub(super) fn uncollapsed_row<'a>(
        &'a self,
        load: &'a BoardLoad,
        key: &str,
    ) -> Option<(&'a BacklogResult, Option<SectionKey>, &'a IssueRow)> {
        let kept = self.kept_backlog(load)?;
        let moves = moves_of(&self.backlog_moves, &load.project, kept.line.id);
        let moving = kept.overlay(&moves);
        let (section, row) = kept.row_with(key, &moving)?;
        let collapsed = self
            .board_memories
            .get(&load.project)?
            .collapsed
            .get(&kept.line.id)
            .zip(section)
            .is_some_and(|(held, section)| held.contains(&section));
        (!collapsed).then_some((kept, section, row))
    }

    pub(super) fn drawn_backlog_row(&self, key: &str) -> Option<IssueRow> {
        let load = self.board.as_ref()?;
        if load.tab != BoardTab::Backlog {
            return None;
        }
        let (_, _, row) = self.uncollapsed_row(load, key)?;
        Some(row.clone())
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

    fn backlog_offered(&self, load: &BoardLoad) -> bool {
        self.board_draws_backlog(
            &load.project,
            load.shown.as_ref(),
            load.tab == BoardTab::Backlog,
        )
    }

    pub(super) fn board_draws_backlog(
        &self,
        project: &str,
        shown: Option<&BoardLine>,
        on_backlog: bool,
    ) -> bool {
        let Some(memory) = self.board_memories.get(project) else {
            return false;
        };
        memory.list.is_some()
            && shown.is_some_and(|line| {
                line.kind == BoardKind::Scrum
                    || on_backlog
                    || memory
                        .configured
                        .get(&line.id)
                        .is_some_and(|held| held.backlog.is_some())
            })
    }

    pub(super) fn tabs_view(&self, load: &BoardLoad) -> Option<TabsView> {
        let memory = self.board_memories.get(&load.project)?;
        memory.list.as_ref()?;
        let shown = load.shown.as_ref()?;
        let backlog = self.backlog_offered(load).then(|| {
            let held = memory.backlogs.get(&shown.id);
            let count = held.map(|kept| {
                let moves = moves_of(&self.backlog_moves, &load.project, shown.id);
                kept.tab_count_with(&kept.overlay(&moves))
            });
            let count_quiet = held.is_some_and(|kept| match &kept.lists {
                BacklogLists::Sections(sections) => sections
                    .iter()
                    .filter(|section| section.key == SectionKey::Backlog)
                    .any(|section| section.kept.in_flight()),
                BacklogLists::Kanban(list) => list.kept.in_flight(),
            });
            BacklogTabView {
                label: copy::backlog_tab_label(count.as_deref()),
                count,
                count_quiet,
            }
        });
        Some(TabsView {
            selected: load.tab,
            backlog,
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
            (_, Some(kept)) => match &kept.lists {
                BacklogLists::Sections(sections) => {
                    let board = kept.line.id;
                    let memory = self.board_memories.get(&load.project);
                    let collapsed = memory.and_then(|memory| memory.collapsed.get(&board));
                    let moves = moves_of(&self.backlog_moves, &load.project, board);
                    let moving = kept.overlay(&moves);
                    let heads = kept.heads();
                    let picked = self
                        .drawn_selection()
                        .map_or_else(Vec::new, |drawn| drawn.destinations)
                        .into_iter()
                        .map(|destination| destination.to)
                        .collect();
                    let offer = Offer {
                        heads: &heads,
                        picked,
                    };
                    BacklogContent::Sections(
                        sections
                            .iter()
                            .map(|section| {
                                let expanded =
                                    !collapsed.is_some_and(|held| held.contains(&section.key));
                                let past_cap = memory
                                    .into_iter()
                                    .flat_map(|memory| memory.past_cap(board, kept, section))
                                    .filter(|key| !self.backlog_moves.contains(*key))
                                    .map(str::to_owned)
                                    .collect();
                                self.section_view(section, expanded, &moving, &offer, past_cap)
                            })
                            .collect(),
                    )
                }
                BacklogLists::Kanban(held) => self.kanban_view(&load.project, held),
            },
        };
        let bar = Some(match self.kept_backlog(load) {
            Some(kept) => self.operable_bar(&load.project, LoadedTab::Backlog(kept)),
            None => self.disabled_bar(&load.project),
        });
        BacklogView {
            project_key: load.project.clone(),
            board: load.shown.as_ref().map(|line| line.id),
            banner,
            bar,
            content,
            menu: self.move_menu_view(),
            selection: self.selection_view(),
        }
    }

    fn kanban_view(&self, project: &str, held: &KanbanList) -> BacklogContent {
        let filtered = !held.kept.shown.query.filter().is_empty();
        let loaded: Vec<&IssueRow> = held.rows().collect();
        let extent = held.kept.extent(loaded.len());
        let line = (!loaded.is_empty()).then(|| {
            let names = kanban_line_names(&held.status_ids, self.status_book(project), &loaded);
            copy::kanban_backlog_line(loaded.len(), &names, extent)
        });
        let whole = extent == Extent::Whole;
        let bare = loaded.is_empty() && whole;
        let empty = (bare && !filtered).then(|| copy::KANBAN_BACKLOG_EMPTY.to_owned());
        let no_match = (bare && filtered).then(|| copy::NO_MATCH.to_owned());
        let joined = loaded
            .iter()
            .filter(|row| held.kept.shown.joined(&row.key))
            .count();
        let drawn_keys: Vec<&str> = loaded.iter().map(|row| row.key.as_str()).collect();
        let added = added_among(ListId::KanbanBacklog, &held.kept, &drawn_keys);
        BacklogContent::Kanban(KanbanBacklogView {
            line,
            rows: loaded.iter().map(|row| self.kanban_row_view(row)).collect(),
            empty,
            no_match,
            end: board_end(
                ListId::KanbanBacklog,
                ListPlace::Backlog,
                (loaded.len(), joined),
                &held.kept,
                self.board_dimmed(),
            ),
            added,
        })
    }

    fn kanban_row_view(&self, row: &IssueRow) -> RowView {
        let epic = self.card_epic(row).map(|parent| self.chip_for(&parent));
        let shown = self.shown_row(row);
        let saving = self.saving_in_backlog(&row.key);
        let checkbox = (!saving).then(|| self.selection.contains(&row.key));
        let move_to = if saving {
            MoveControl::Hidden
        } else if self.can_move_to_board() {
            MoveControl::Ready
        } else {
            MoveControl::Hidden
        };
        let mut view = RowView {
            saving,
            move_to,
            checkbox,
            age: self.age_of(&shown, copy::backlog_age),
            ..self.row_view_with(&shown, checkbox == Some(true), epic, None)
        };
        view.labels.truncate(1);
        view
    }

    fn head_texts(&self, section: &Section) -> HeadTexts {
        let sprint = section.sprint.as_ref();
        let id = match section.key {
            SectionKey::Sprint(id) => format!("backlog-sprint-{id}"),
            SectionKey::Backlog => "backlog-section".to_owned(),
        };
        let state = sprint.map(|head| {
            let state = if head.active {
                copy::SPRINT_ACTIVE
            } else {
                copy::SPRINT_FUTURE
            };
            state.to_owned()
        });
        HeadTexts {
            id,
            name: section_name(section),
            state,
            dates: sprint
                .and_then(|head| sprint_span(head.start.as_deref(), head.end.as_deref(), self.now)),
            goal: sprint.and_then(|head| head.goal.clone()),
            subtitle: (section.key == SectionKey::Backlog)
                .then(|| copy::BACKLOG_SUBTITLE.to_owned()),
        }
    }

    fn section_view(
        &self,
        section: &Section,
        expanded: bool,
        moving: &[Moving<'_>],
        offer: &Offer<'_>,
        past_cap: Vec<String>,
    ) -> SectionView {
        let HeadTexts {
            id,
            name,
            state,
            dates,
            goal,
            subtitle,
        } = self.head_texts(section);
        let filtered = !section.kept.shown.query.filter().is_empty();
        let listed = section.rows_with(moving);
        let extent = section.extent(moving);
        let counts = category_tallies(&listed, extent);
        let loaded = section.loaded_with(moving);
        let count_text = copy::issue_tally(loaded, extent);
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
        let held = !listed.is_empty();
        let bare = expanded && !held && extent == Extent::Whole;
        let no_match = (bare && filtered).then(|| copy::SECTION_NO_MATCH.to_owned());
        let folded = if expanded {
            Vec::new()
        } else {
            listed.iter().map(|row| self.folded_row(row)).collect()
        };
        let rows = if expanded {
            listed
                .iter()
                .map(|row| self.backlog_row_view(row, section.key, offer))
                .collect()
        } else {
            Vec::new()
        };
        let empty = (bare && !filtered).then(|| match section.key {
            SectionKey::Sprint(_) => copy::SPRINT_SECTION_EMPTY.to_owned(),
            SectionKey::Backlog => copy::BACKLOG_EMPTY.to_owned(),
        });
        let list = ListId::Section(section.key);
        let place = match section.key {
            SectionKey::Sprint(_) => ListPlace::Sprint(&name),
            SectionKey::Backlog => ListPlace::Backlog,
        };
        let joined = listed
            .iter()
            .filter(|row| section.kept.shown.joined(&row.key))
            .count();
        let end = if expanded {
            board_end(
                list,
                place,
                (loaded, joined),
                &section.kept,
                self.board_dimmed(),
            )
        } else {
            None
        };
        let added = if expanded {
            let drawn: Vec<&str> = rows.iter().map(|row| row.key.as_str()).collect();
            added_among(list, &section.kept, &drawn)
        } else {
            None
        };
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
            folded,
            past_cap,
            empty,
            no_match,
            count_quiet: section.kept.in_flight(),
            end,
            added,
            marked_label: copy::drop_target_label(&label),
            label,
        }
    }

    fn folded_row(&self, row: &IssueRow) -> FoldedRow {
        FoldedRow {
            key: row.key.clone(),
            saving: self.backlog_moves.contains(&row.key),
            picked: self.selection.contains(&row.key),
        }
    }

    fn backlog_row_view(&self, row: &IssueRow, section: SectionKey, offer: &Offer<'_>) -> RowView {
        let epic = self.card_epic(row).map(|parent| self.chip_for(&parent));
        let shown = self.shown_row(row);
        let more = shown.fields.labels.len().saturating_sub(2);
        let more = (more > 0).then(|| copy::more_labels(more));
        let saving = self.backlog_moves.contains(&row.key);
        let checkbox = (!saving && !is_done(row)).then(|| self.selection.contains(&row.key));
        let targets: Vec<SectionKey> = if saving {
            Vec::new()
        } else if checkbox == Some(true) && !is_done(&shown) {
            offer.picked.clone()
        } else {
            row_destinations(offer.heads, section, &shown, self.now)
                .into_iter()
                .map(|destination| destination.to)
                .collect()
        };
        let move_to = if saving {
            MoveControl::Saving
        } else if targets.is_empty() {
            MoveControl::Hidden
        } else {
            MoveControl::Ready
        };
        RowView {
            saving,
            move_to,
            targets,
            checkbox,
            ..self.row_view_with(&shown, checkbox == Some(true), epic, more)
        }
    }
}
struct HeadTexts {
    id: String,
    name: String,
    state: Option<String>,
    dates: Option<String>,
    goal: Option<String>,
    subtitle: Option<String>,
}

fn category_tallies(drawn: &[&IssueRow], extent: Extent) -> [CategoryCount; 3] {
    let tallied = category_counts(drawn.iter().copied());
    [
        (Category::ToDo, tallied[0]),
        (Category::InProgress, tallied[1]),
        (Category::Done, tallied[2]),
    ]
    .map(|(category, count)| CategoryCount {
        category,
        count: copy::category_tally(count, extent),
    })
}
