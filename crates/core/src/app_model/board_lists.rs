use std::collections::HashSet;

use jira_api::{BacklogSearch, BoardIssueQuery, CardList, JiraError, SectionList, SectionQuery};

use super::board::{Replayed, replay_kept};
use super::board_search::in_tab;
use super::list_end::page_cmds;
use super::{AppModel, Cmd, PageQuery, Place};
use crate::copy;
use crate::snapshot::{ListId, SectionKey, ViewKind};
use crate::state::backlog::{
    BacklogAnswer, BacklogLists, BacklogResult, HeadLists, KanbanList, Section, SprintHead,
};
use crate::state::board::{
    BoardCards, BoardHead, BoardLine, BoardMemory, BoardResult, BoardState, Placed,
};
use crate::state::board_query::BoardQuery;
use crate::state::issue_filter::IssueFilter;
use crate::state::issue_list::IssueList;
use crate::state::issue_lists::FilterState;
use crate::state::kept_list::{KeptList, Paged};
use crate::state::paged_list::{Ask, PageAnswer, Phase, Reach};

pub(super) const BOARD_RUN: Reach = Reach::Rows(1_000);

fn cards_query(head: &BoardHead, query: Option<BoardQuery>) -> BoardQuery {
    query.unwrap_or_else(|| BoardQuery::Cards {
        kind: head.line.kind,
        query: BoardIssueQuery {
            clauses: Vec::new(),
            list: CardList::Board {
                board_id: head.line.id,
                sub_query: None,
            },
            status_ids: Vec::new(),
        },
        filter: IssueFilter::default(),
    })
}

fn section_query(project: &str, board: u64, key: SectionKey, filter: &IssueFilter) -> BoardQuery {
    let list = match key {
        SectionKey::Sprint(id) => SectionList::Sprint(id),
        SectionKey::Backlog => SectionList::Backlog(board),
    };
    BoardQuery::Section {
        query: SectionQuery {
            clauses: Vec::new(),
            list,
            project_key: project.to_owned(),
        },
        filter: filter.clone(),
    }
}

pub(super) fn current_query(kept: &KeptList<BoardQuery>) -> &BoardQuery {
    &kept.restart.as_ref().unwrap_or(&kept.shown).query
}

fn started(query: BoardQuery, generation: u64) -> (KeptList<BoardQuery>, Vec<Ask>) {
    if query.asks_nothing() {
        return (KeptList::settled(query, generation), Vec::new());
    }
    KeptList::started_with(query, generation, BOARD_RUN)
}

impl AppModel {
    pub(super) fn shown_board_ids(&self) -> Option<(String, u64)> {
        let load = self.board.as_ref()?;
        Some((load.project.clone(), load.shown.as_ref()?.id))
    }

    fn board_cmds(&self, project: &str, board: u64, list: ListId, asks: Vec<Ask>) -> Vec<Cmd> {
        let Some(kept) = self
            .board_memories
            .get(project)
            .and_then(|memory| memory.list(board, list))
        else {
            return Vec::new();
        };
        page_cmds(
            (self.epoch, project),
            list,
            self.generation,
            asks,
            |generation| {
                kept.query_of(generation)
                    .cloned()
                    .map(|query| PageQuery::Board(Box::new(query)))
            },
        )
    }

    pub(super) fn board_list_page(
        &mut self,
        list: ListId,
        epoch: u64,
        project: &str,
        (generation, asked): (u64, u64),
        token: Option<&str>,
        result: PageAnswer,
    ) -> Vec<Cmd> {
        if !self.in_board(epoch, project) {
            return Vec::new();
        }
        let Some((_, board)) = self.shown_board_ids() else {
            return Vec::new();
        };
        let next = self.generation + 1;
        let saving = self.kanban_saving(board);
        let tab = self.open_tab();
        let grouped = in_tab(tab, list);
        let run_state = self.board_filters.run.state();
        let filtering = grouped && run_state == FilterState::Filtering;
        let busy = grouped && run_state != FilterState::Idle;
        let error = result.as_ref().err().cloned();
        let Some(memory) = self.board_memories.get_mut(project) else {
            return Vec::new();
        };
        if list == ListId::KanbanBacklog && token.is_none() {
            let falls = matches!(&result, Err(error) if error.status_code() == Some(400))
                && memory.list(board, list).is_some_and(|kept| {
                    let asked = kept.query_of(generation);
                    asked.is_some_and(|query| matches!(query, BoardQuery::Kanban { .. }))
                        && (kept.is_fresh() || asked.is_some_and(|query| query.filter().is_empty()))
                });
            if falls {
                return self.fall_back(project, board, generation);
            }
        }
        let result = without_earlier_rows(memory, board, list, result);
        let Some(kept) = memory.list_mut(board, list) else {
            return Vec::new();
        };
        let Some(paged) = kept.page(generation, token, result) else {
            return Vec::new();
        };
        let mut former: Option<IssueList> = None;
        let mut refused = false;
        let (asks, landed, failed) = match paged {
            Paged::Shown(asks) => {
                refused = filtering && matches!(kept.shown.phase, Phase::FailedEmpty { .. });
                (asks, false, false)
            }
            Paged::Restart(asks) => {
                let landed = !busy && kept.restart_landed();
                if landed {
                    former = Some(kept.shown.rows.clone());
                    kept.land();
                }
                (asks, landed, false)
            }
            Paged::RestartFailed { .. } => {
                if filtering {
                    refused = true;
                    (Vec::new(), false, false)
                } else if kept.holding() {
                    (kept.drop_restart(next), false, true)
                } else {
                    kept.fail_restart(next);
                    (Vec::new(), false, true)
                }
            }
        };
        if let ListId::Section(key) = list
            && let Some(held) = memory.backlogs.get_mut(&board)
        {
            held.settle_ownership(key);
        }
        if failed {
            self.generation = next;
        }
        if landed {
            self.land_head(project, board, list, former, &saving);
        }
        self.replay_on_list(project, board, list, asked);
        let mut cmds = self.board_cmds(project, board, list, asks);
        if landed {
            self.settle_selection();
        }
        if refused && let Some(error) = &error {
            cmds.extend(self.refuse_tab(error));
        }
        cmds.extend(self.start_owed_rereads(project, board));
        cmds
    }

    pub(super) fn kanban_saving(&self, board: u64) -> HashSet<String> {
        self.card_moves
            .iter()
            .filter(|(_, moving)| moving.run.is_some() && moving.board == board)
            .map(|(key, _)| key.clone())
            .collect()
    }

    pub(super) fn land_head(
        &mut self,
        project: &str,
        board: u64,
        list: ListId,
        former: Option<IssueList>,
        saving: &HashSet<String>,
    ) {
        let Some(memory) = self.board_memories.get_mut(project) else {
            return;
        };
        match list {
            ListId::Board => {
                if let Some(BoardResult::Cards(cards)) = memory.kept.get_mut(&board)
                    && let Some(head) = cards.next.take()
                {
                    cards.head = head;
                }
            }
            ListId::KanbanBacklog => {
                if let Some(result) = memory.backlogs.get_mut(&board)
                    && let BacklogLists::Kanban(held) = &mut result.lists
                    && let Some(former) = former
                {
                    held.carry(&former, |key| saving.contains(key));
                }
            }
            _ => {}
        }
    }

    fn replay_on_list(&mut self, project: &str, board: u64, list: ListId, asked: u64) {
        let Some(memory) = self.board_memories.get_mut(project) else {
            return;
        };
        let placed: Vec<Placed> = memory.placed_since(board, asked).cloned().collect();
        match list {
            ListId::Board => {
                if let Some(result) = memory.kept.get_mut(&board) {
                    for held in &placed {
                        Replayed::place(result, held);
                    }
                    replay_kept(&self.kept, result, asked);
                }
            }
            ListId::Section(_) | ListId::KanbanBacklog => {
                if let Some(result) = memory.backlogs.get_mut(&board) {
                    for held in &placed {
                        Replayed::place(result, held);
                    }
                    replay_kept(&self.kept, result, asked);
                }
            }
            ListId::Issues(_) | ListId::Epics(_) | ListId::Children | ListId::AddExisting => {}
        }
    }

    fn fall_back(&mut self, project: &str, board: u64, generation: u64) -> Vec<Cmd> {
        let filter = self
            .board_memories
            .get(project)
            .and_then(|memory| memory.backlogs.get(&board))
            .and_then(|result| match &result.lists {
                BacklogLists::Kanban(held) => held.filter_id.clone(),
                BacklogLists::Sections(_) => None,
            });
        if let Some(filter_id) = filter {
            return vec![Cmd::ReadBoardFilter {
                epoch: self.epoch,
                project: project.to_owned(),
                board,
                generation,
                filter_id,
            }];
        }
        let error = JiraError::Decode("the board configuration names no filter".to_owned());
        self.filter_failed(project, board, generation, &error)
    }

    pub(super) fn board_filter_read(
        &mut self,
        epoch: u64,
        project: &str,
        board: u64,
        generation: u64,
        result: Result<String, JiraError>,
    ) -> Vec<Cmd> {
        if !self.in_board(epoch, project) || self.shown_board_ids().map(|(_, id)| id) != Some(board)
        {
            return Vec::new();
        }
        let asked = self
            .board_memories
            .get(project)
            .and_then(|memory| memory.list(board, ListId::KanbanBacklog))
            .and_then(|kept| kept.query_of(generation))
            .cloned();
        let Some(BoardQuery::Kanban {
            status_ids,
            kind,
            filter,
            ..
        }) = asked
        else {
            return Vec::new();
        };
        let jql = match result {
            Ok(jql) => jql,
            Err(error) => return self.filter_failed(project, board, generation, &error),
        };
        let next = self.next_generation();
        let Some(kept) = self
            .board_memories
            .get_mut(project)
            .and_then(|memory| memory.list_mut(board, ListId::KanbanBacklog))
        else {
            return Vec::new();
        };
        let Some(chain) = kept
            .lists_mut()
            .find(|chain| chain.generation == generation)
        else {
            return Vec::new();
        };
        let search = BacklogSearch::new(&jql, &status_ids);
        let asks = chain.retarget(
            BoardQuery::Search {
                search,
                status_ids,
                kind,
                filter,
            },
            next,
        );
        self.board_cmds(project, board, ListId::KanbanBacklog, asks)
    }

    fn filter_failed(
        &mut self,
        project: &str,
        board: u64,
        generation: u64,
        error: &JiraError,
    ) -> Vec<Cmd> {
        let line = self.without_token(copy::issues_failure_line(error));
        let next = self.generation + 1;
        let Some(memory) = self.board_memories.get_mut(project) else {
            return Vec::new();
        };
        let Some(kept) = memory.list_mut(board, ListId::KanbanBacklog) else {
            return Vec::new();
        };
        let restarting = kept
            .restart
            .as_ref()
            .is_some_and(|restart| restart.generation == generation);
        if restarting && self.board_filters.run.filtering() {
            return self.refuse_tab(error);
        }
        if restarting {
            let asks = kept.drop_restart(next);
            self.generation = next;
            self.fail_backlog(line);
            return self.board_cmds(project, board, ListId::KanbanBacklog, asks);
        }
        memory.backlogs.remove(&board);
        self.board_filters.run.stop();
        if let Some(load) = self.board.as_mut() {
            load.backlog.state = BoardState::Failed(line);
        }
        vec![Cmd::StopList {
            list: ListId::KanbanBacklog,
        }]
    }

    pub(super) fn press_board_end(&mut self, list: ListId) -> Vec<Cmd> {
        if self.place != Place::Main || self.view != ViewKind::Board {
            return Vec::new();
        }
        let Some((project, board)) = self.shown_board_ids() else {
            return Vec::new();
        };
        let Some(kept) = self
            .board_memories
            .get_mut(&project)
            .and_then(|memory| memory.list_mut(board, list))
        else {
            return Vec::new();
        };
        if kept.restart.is_some() || kept.shown.loading() {
            return Vec::new();
        }
        if kept.refresh_failed {
            return self.restart_lists(&project, board, &[list]);
        }
        let asks = if matches!(kept.shown.phase, Phase::FailedEmpty { .. }) {
            kept.shown.retry_first()
        } else {
            kept.press()
        };
        self.board_cmds(&project, board, list, asks)
    }

    pub(super) fn with_board_memory(
        &mut self,
        (project, board): (&str, u64),
        work: impl FnOnce(&mut BoardMemory, &mut dyn FnMut() -> u64) -> Vec<(ListId, Vec<Ask>)>,
    ) -> Vec<Cmd> {
        let mut counter = self.generation;
        let mut next = || {
            counter += 1;
            counter
        };
        let asked = self
            .board_memories
            .get_mut(project)
            .map(|memory| work(memory, &mut next))
            .unwrap_or_default();
        self.generation = counter;
        asked
            .into_iter()
            .flat_map(|(list, asks)| self.board_cmds(project, board, list, asks))
            .collect()
    }

    pub(super) fn restart_lists(
        &mut self,
        project: &str,
        board: u64,
        lists: &[ListId],
    ) -> Vec<Cmd> {
        self.with_board_memory((project, board), |memory, next| {
            let mut asked = Vec::new();
            for &list in lists {
                let Some(kept) = memory.list_mut(board, list) else {
                    continue;
                };
                let in_first_run = kept.restart.is_none() && kept.shown.first_run();
                let query = current_query(kept).clone();
                if in_first_run || query.asks_nothing() {
                    continue;
                }
                let generation = next();
                let asks = kept.restart_with(query, generation, next, BOARD_RUN);
                asked.push((list, asks));
            }
            asked
        })
    }

    pub(super) fn stop_board_lists(&mut self, project: &str, board: u64) -> Vec<Cmd> {
        let Some(memory) = self.board_memories.get_mut(project) else {
            return Vec::new();
        };
        memory
            .leave(board)
            .into_iter()
            .map(|list| Cmd::StopList { list })
            .collect()
    }

    pub(super) fn stop_shown_board_lists(&mut self) -> Vec<Cmd> {
        match self.shown_board_ids() {
            Some((project, board)) => self.stop_board_lists(&project, board),
            None => Vec::new(),
        }
    }

    pub(super) fn start_owed_rereads(&mut self, project: &str, board: u64) -> Vec<Cmd> {
        self.with_board_memory((project, board), |memory, next| {
            let mut asked = Vec::new();
            if let Some(result) = memory.backlogs.get_mut(&board)
                && let BacklogLists::Sections(sections) = &mut result.lists
            {
                for section in sections {
                    if !section.reread || section.kept.in_flight() {
                        continue;
                    }
                    section.reread = false;
                    if matches!(section.kept.shown.phase, Phase::FailedEmpty { .. }) {
                        continue;
                    }
                    let rows = section.kept.shown.rows.len();
                    let query = section.kept.shown.query.clone();
                    let generation = next();
                    let asks = section.kept.restart_holding(query, generation, next, rows);
                    asked.push((ListId::Section(section.key), asks));
                }
            }
            asked
        })
    }

    pub(super) fn start_board_cards(
        &mut self,
        project: &str,
        head: BoardHead,
        query: Option<BoardQuery>,
    ) -> Vec<Cmd> {
        let board = head.line.id;
        let filter = self.board_asked();
        let mut counter = self.generation;
        let mut next = || {
            counter += 1;
            counter
        };
        let mut cmds = Vec::new();
        let memory = self.board_memories.entry(project.to_owned()).or_default();
        let wanted = cards_query(&head, query).with_filter(filter);
        let mut asked = Vec::new();
        if let Some(BoardResult::Cards(cards)) = memory.kept.get_mut(&board) {
            if wanted.asks_nothing() {
                if cards.kept.in_flight() {
                    cmds.push(Cmd::StopList {
                        list: ListId::Board,
                    });
                }
                cards.head = head;
                cards.next = None;
                cards.kept = KeptList::settled(wanted, next());
            } else if current_query(&cards.kept).asks_the_same(&wanted) {
                cards.head = head;
                cards.next = None;
            } else {
                if cards.kept.is_fresh() {
                    cards.head = head;
                    cards.next = None;
                } else {
                    cards.next = Some(head);
                }
                let generation = next();
                asked = cards
                    .kept
                    .restart_with(wanted, generation, &mut next, BOARD_RUN);
            }
        } else {
            let generation = next();
            let (kept, asks) = started(wanted, generation);
            asked = asks;
            memory.kept.insert(
                board,
                BoardResult::Cards(Box::new(BoardCards {
                    head,
                    next: None,
                    kept,
                })),
            );
        }
        self.generation = counter;
        cmds.extend(self.board_cmds(project, board, ListId::Board, asked));
        cmds
    }

    pub(super) fn start_section_lists(
        &mut self,
        project: &str,
        answer: BacklogAnswer,
    ) -> (Vec<Cmd>, bool) {
        let BacklogAnswer {
            line,
            active,
            lists,
        } = answer;
        let board = line.id;
        let mut counter = self.generation;
        let mut next = || {
            counter += 1;
            counter
        };
        let mut reads = Reads {
            filter: self.board_filters.run.asked().clone(),
            ..Reads::default()
        };
        let memory = self.board_memories.entry(project.to_owned()).or_default();
        let former = memory.backlogs.remove(&board).map(|result| result.lists);
        let lists = match lists {
            HeadLists::Sections(heads) => BacklogLists::Sections(section_lists(
                (project, line.id),
                heads,
                former,
                (&mut next, &mut reads),
            )),
            HeadLists::Kanban {
                status_ids,
                filter_id,
            } => BacklogLists::Kanban(kanban_list(
                (project, &line),
                (status_ids, filter_id),
                former,
                (&mut next, &mut reads),
            )),
        };
        memory.backlogs.insert(
            board,
            BacklogResult {
                line,
                active,
                lists,
            },
        );
        self.generation = counter;
        let Reads { asked, stopped, .. } = reads;
        let rereads_kanban = asked.iter().any(|(list, _)| *list == ListId::KanbanBacklog);
        let mut cmds: Vec<Cmd> = stopped
            .into_iter()
            .map(|list| Cmd::StopList { list })
            .collect();
        cmds.extend(
            asked
                .into_iter()
                .flat_map(|(list, asks)| self.board_cmds(project, board, list, asks)),
        );
        (cmds, rereads_kanban)
    }
}

#[derive(Default)]
struct Reads {
    asked: Vec<(ListId, Vec<Ask>)>,
    stopped: Vec<ListId>,
    filter: IssueFilter,
}

fn section_lists(
    (project, board): (&str, u64),
    heads: Vec<SprintHead>,
    former: Option<BacklogLists>,
    (next, reads): (&mut dyn FnMut() -> u64, &mut Reads),
) -> Vec<Section> {
    let mut held = match former {
        Some(BacklogLists::Sections(sections)) => sections,
        Some(BacklogLists::Kanban(_)) => {
            reads.stopped.push(ListId::KanbanBacklog);
            Vec::new()
        }
        None => Vec::new(),
    };
    let keys: Vec<(SectionKey, Option<SprintHead>)> = heads
        .into_iter()
        .map(|head| (SectionKey::Sprint(head.id), Some(head)))
        .chain([(SectionKey::Backlog, None)])
        .collect();
    let mut sections = Vec::new();
    for (key, head) in keys {
        let at = held.iter().position(|section| section.key == key);
        let mut section = if let Some(at) = at {
            held.remove(at)
        } else {
            let (kept, asks) = started(section_query(project, board, key, &reads.filter), next());
            reads.asked.push((ListId::Section(key), asks));
            Section::new(key, None, kept)
        };
        section.sprint = head;
        sections.push(section);
    }
    reads
        .stopped
        .extend(held.iter().map(|gone| ListId::Section(gone.key)));
    sections
}

fn kanban_list(
    (project, line): (&str, &BoardLine),
    (status_ids, filter_id): (Vec<String>, Option<String>),
    former: Option<BacklogLists>,
    (next, reads): (&mut dyn FnMut() -> u64, &mut Reads),
) -> Box<KanbanList> {
    let wanted = BoardQuery::Kanban {
        query: SectionQuery {
            clauses: Vec::new(),
            list: SectionList::Kanban(line.id),
            project_key: project.to_owned(),
        },
        status_ids: status_ids.clone(),
        kind: line.kind,
        filter: reads.filter.clone(),
    };
    let held = match former {
        Some(BacklogLists::Kanban(held)) => Some(held),
        Some(BacklogLists::Sections(sections)) => {
            reads
                .stopped
                .extend(sections.iter().map(|gone| ListId::Section(gone.key)));
            None
        }
        None => None,
    };
    let mut list = if let Some(mut list) = held {
        if !current_query(&list.kept).asks_the_same(&wanted) {
            let generation = next();
            let asks = list.kept.restart_with(wanted, generation, next, BOARD_RUN);
            reads.asked.push((ListId::KanbanBacklog, asks));
        }
        list
    } else {
        let (kept, asks) = started(wanted, next());
        reads.asked.push((ListId::KanbanBacklog, asks));
        Box::new(KanbanList {
            status_ids: status_ids.clone(),
            filter_id: None,
            kept,
        })
    };
    list.status_ids = status_ids;
    list.filter_id = filter_id;
    list
}

fn without_earlier_rows(
    memory: &BoardMemory,
    board: u64,
    list: ListId,
    result: PageAnswer,
) -> PageAnswer {
    match (list, result) {
        (ListId::Section(key), Ok((rows, next_token))) => {
            let earlier: HashSet<String> = memory
                .backlogs
                .get(&board)
                .map(|held| {
                    held.held_before(key)
                        .into_iter()
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let rows = rows
                .into_iter()
                .filter(|row| !earlier.contains(&row.key))
                .collect();
            Ok((rows, next_token))
        }
        (_, result) => result,
    }
}
