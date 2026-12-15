use jira_api::{IssueRow, IssueType};

use super::backlog::kanban_line_names;
use super::issue_lists::{refused_view, type_names};
use super::{AppModel, Place};
use crate::copy;
use crate::jql::{self, status_in};
use crate::snapshot::{BoardBarView, FilterBarView, ViewKind};
use crate::state::backlog::{BacklogLists, BacklogResult, Section};
use crate::state::board::{BoardCards, BoardKind};
use crate::state::filter::Filters;
use crate::state::filter_run::FilterRun;
use crate::state::groups::StatusBook;
use crate::state::kept_list::Extent;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FilterScope {
    Board,
    Issues,
}

#[derive(Clone, Copy)]
pub(super) enum LoadedTab<'a> {
    Board(&'a BoardCards),
    Backlog(&'a BacklogResult),
}

impl<'a> LoadedTab<'a> {
    fn rows(self) -> Vec<&'a IssueRow> {
        match self {
            LoadedTab::Board(cards) => cards
                .columns()
                .into_iter()
                .flat_map(|(_, rows)| rows)
                .collect(),
            LoadedTab::Backlog(result) => match &result.lists {
                BacklogLists::Sections(sections) => {
                    sections.iter().flat_map(Section::rows).collect()
                }
                BacklogLists::Kanban(held) => held.rows().collect(),
            },
        }
    }

    fn loaded(self) -> usize {
        match self {
            LoadedTab::Board(_) => self.rows().len(),
            LoadedTab::Backlog(result) => match &result.lists {
                BacklogLists::Sections(sections) => sections
                    .iter()
                    .map(|section| section.loaded_with(&[]))
                    .sum(),
                BacklogLists::Kanban(held) => held.loaded(),
            },
        }
    }

    fn extent(self) -> Extent {
        match self {
            LoadedTab::Board(cards) => cards.kept.extent(self.rows().len()),
            LoadedTab::Backlog(result) => match &result.lists {
                BacklogLists::Sections(sections) => {
                    let extents: Vec<Extent> =
                        sections.iter().map(|section| section.extent(&[])).collect();
                    if extents.iter().all(|held| *held == Extent::Unread) {
                        Extent::Unread
                    } else if extents.iter().all(|held| *held == Extent::Whole) {
                        Extent::Whole
                    } else {
                        Extent::Open
                    }
                }
                BacklogLists::Kanban(held) => held.kept.extent(held.loaded()),
            },
        }
    }

    fn quiet(self) -> bool {
        match self {
            LoadedTab::Board(cards) => cards.kept.in_flight(),
            LoadedTab::Backlog(result) => match &result.lists {
                BacklogLists::Sections(sections) => {
                    sections.iter().any(|section| section.kept.in_flight())
                }
                BacklogLists::Kanban(held) => held.kept.in_flight(),
            },
        }
    }
}

impl AppModel {
    fn issues_in_sight(&self) -> Option<String> {
        if self.place != Place::Main || self.shown_memory().is_none() {
            return None;
        }
        self.issues_project()
    }

    pub(super) fn filter_scope(&self) -> Option<FilterScope> {
        if self.place != Place::Main {
            return None;
        }
        match self.view {
            ViewKind::Board => self.loaded_tab().map(|_| FilterScope::Board),
            ViewKind::Issues => self.issues_in_sight().map(|_| FilterScope::Issues),
            ViewKind::Epics => None,
        }
    }

    pub(super) fn filters_of(&self, scope: FilterScope) -> &Filters {
        match scope {
            FilterScope::Board => &self.board_filters.filters,
            FilterScope::Issues => &self.filters,
        }
    }

    pub(super) fn filters_mut(&mut self, scope: FilterScope) -> &mut Filters {
        match scope {
            FilterScope::Board => &mut self.board_filters.filters,
            FilterScope::Issues => &mut self.filters,
        }
    }

    fn loaded_tab(&self) -> Option<LoadedTab<'_>> {
        if self.on_backlog() {
            let kept = self.kept_backlog(self.board.as_ref()?)?;
            Some(LoadedTab::Backlog(kept))
        } else {
            self.drawn_cards().map(LoadedTab::Board)
        }
    }

    pub(super) fn scope_project(&self, scope: FilterScope) -> Option<String> {
        match scope {
            FilterScope::Board => self.board.as_ref().map(|load| load.project.clone()),
            FilterScope::Issues => self.issues_project(),
        }
    }

    pub(super) fn run_of(&self, scope: FilterScope) -> Option<&FilterRun> {
        match scope {
            FilterScope::Board => Some(&self.board_filters.run),
            FilterScope::Issues => self
                .memories
                .get(&self.issues_project()?)
                .map(|memory| &memory.lists.run),
        }
    }

    pub(super) fn run_mut(&mut self, scope: FilterScope) -> Option<&mut FilterRun> {
        match scope {
            FilterScope::Board => Some(&mut self.board_filters.run),
            FilterScope::Issues => {
                let project = self.issues_project()?;
                self.memories
                    .get_mut(&project)
                    .map(|memory| &mut memory.lists.run)
            }
        }
    }

    pub(super) fn settle_board_filters(&mut self) {
        if let Some(load) = self.board.as_ref() {
            let shown = load.shown.as_ref().map(|line| line.id);
            self.board_filters.settle(&load.project, shown);
        }
        if self.view != ViewKind::Board || self.loaded_tab().is_none() {
            self.board_filters.filters.values.close_list();
        }
    }

    pub(super) fn offered_types(&self, project: &str) -> &[IssueType] {
        self.memories
            .get(project)
            .and_then(|memory| memory.types.as_deref())
            .or_else(|| self.board_memories.get(project)?.types.as_deref())
            .unwrap_or_default()
    }

    pub(super) fn status_book(&self, project: &str) -> Option<&StatusBook> {
        self.memories
            .get(project)
            .map(|memory| &memory.statuses)
            .or_else(|| self.board_memories.get(project)?.statuses.as_ref())
    }

    fn scope_clause(&self, project: &str, tab: LoadedTab<'_>) -> Option<String> {
        let (status_ids, rows): (Vec<String>, _) = match tab {
            LoadedTab::Board(cards) => {
                if cards.head.sprint.is_some() || cards.head.line.kind == BoardKind::Scrum {
                    return cards
                        .head
                        .sprint
                        .as_ref()
                        .map(|sprint| format!("sprint = {}", sprint.id));
                }
                let ids = cards
                    .head
                    .columns
                    .iter()
                    .flat_map(|column| column.status_ids.iter().cloned());
                (ids.collect(), tab.rows())
            }
            LoadedTab::Backlog(result) => match &result.lists {
                BacklogLists::Sections(_) => return Some(copy::SCRUM_BACKLOG_SCOPE.to_owned()),
                BacklogLists::Kanban(held) => (held.status_ids.clone(), tab.rows()),
            },
        };
        status_in(&kanban_line_names(
            &status_ids,
            self.status_book(project),
            &rows,
        ))
    }

    pub(super) fn filter_bar(
        &self,
        scope: FilterScope,
        project: &str,
        enabled: bool,
    ) -> FilterBarView {
        FilterBarView {
            text: self.text_box(scope, enabled),
            types: self.type_picker(scope, project, enabled),
            assignee: self.assignee_picker(scope, enabled),
            pills: self.value_pills(scope, enabled),
        }
    }

    fn board_bar(
        &self,
        project: &str,
        enabled: bool,
        (count, count_quiet): (Option<String>, bool),
        jql: Option<String>,
    ) -> BoardBarView {
        let run = &self.board_filters.run;
        BoardBarView {
            filters: self.filter_bar(FilterScope::Board, project, enabled),
            count,
            count_quiet,
            jql,
            refused: refused_view(run, self.people_loading()),
            dimmed: run.dimmed(),
        }
    }

    pub(super) fn disabled_bar(&self, project: &str) -> BoardBarView {
        self.board_bar(project, false, (None, false), None)
    }

    pub(super) fn operable_bar(&self, project: &str, tab: LoadedTab<'_>) -> BoardBarView {
        let run = &self.board_filters.run;
        let offered = self.offered_types(project);
        let scope = self.scope_clause(project, tab);
        let names = type_names(offered, &run.answered().types);
        let jql = jql::board_echo(project, scope.as_deref(), &names, run.answered());
        let count = if run.dimmed() {
            (copy::FILTERING.to_owned(), false)
        } else {
            (copy::issue_tally(tab.loaded(), tab.extent()), tab.quiet())
        };
        self.board_bar(project, true, (Some(count.0), count.1), Some(jql))
    }
}
