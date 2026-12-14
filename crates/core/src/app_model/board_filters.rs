use std::borrow::Cow;
use std::collections::HashMap;

use jira_api::{IssueRow, IssueType, ParentRef};

use super::backlog::kanban_line_names;
use super::pills::{idle_pills, pills_over};
use super::{AppModel, Place};
use crate::copy;
use crate::jql::{self, status_in};
use crate::snapshot::{BoardBarView, ClearView, FilterBarView, ViewKind};
use crate::state::backlog::{BacklogLists, BacklogResult, Section};
use crate::state::board::{BoardCards, BoardKind};
use crate::state::filter::{EPIC_LEVEL, Filters};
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

    fn narrowed_rows(self) -> Vec<Cow<'a, IssueRow>> {
        self.rows().into_iter().map(narrowed_by).collect()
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

pub(super) fn is_epic_parent(parent: &ParentRef) -> bool {
    let level = parent
        .fields
        .as_ref()
        .and_then(|fields| fields.issuetype.as_ref())
        .and_then(|kind| kind.hierarchy_level);
    level == Some(EPIC_LEVEL)
}

pub(super) fn narrowed_by(row: &IssueRow) -> Cow<'_, IssueRow> {
    if row.fields.parent.as_ref().is_none_or(is_epic_parent) {
        return Cow::Borrowed(row);
    }
    let mut loose = row.clone();
    loose.fields.parent = None;
    Cow::Owned(loose)
}

pub(super) fn matching<'a>(
    filters: &Filters,
    rows: impl Iterator<Item = &'a IssueRow>,
) -> Vec<&'a IssueRow> {
    let needle = filters.needle();
    rows.filter(|row| filters.matches_with(&narrowed_by(row), needle.as_deref()))
        .collect()
}

impl AppModel {
    pub(super) fn filter_scope(&self) -> Option<FilterScope> {
        if self.place != Place::Main {
            return None;
        }
        match self.view {
            ViewKind::Board => self.loaded_tab().map(|_| FilterScope::Board),
            ViewKind::Issues => self.in_issues().map(|_| FilterScope::Issues),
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

    pub(super) fn loaded_rows(&self) -> Option<Vec<Cow<'_, IssueRow>>> {
        self.loaded_tab().map(LoadedTab::narrowed_rows)
    }

    pub(super) fn board_epics(&self) -> Cow<'_, HashMap<String, String>> {
        self.board
            .as_ref()
            .and_then(|load| self.memories.get(&load.project))
            .map_or_else(
                || Cow::Owned(HashMap::new()),
                |memory| Cow::Borrowed(&memory.epics),
            )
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

    pub(super) fn choose_board_type(&mut self, id: Option<&str>) {
        let Some(project) = self.board.as_ref().map(|load| load.project.clone()) else {
            return;
        };
        let offered = self.offered_types(&project).to_vec();
        self.board_filters.choose(id, &offered);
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

    pub(super) fn disabled_bar(&self, project: &str) -> BoardBarView {
        let filters = &self.board_filters.filters;
        BoardBarView {
            filters: FilterBarView {
                types: self.board_filters.chips(self.offered_types(project)),
                text: filters.text.clone(),
                text_revision: filters.revision,
                clear: filters.active().then_some(ClearView { enabled: false }),
                enabled: false,
                jql: None,
                jql_note: None,
                pills: idle_pills(filters),
            },
            count: None,
            count_quiet: false,
        }
    }

    pub(super) fn operable_bar(&self, project: &str, tab: LoadedTab<'_>) -> BoardBarView {
        let filters = &self.board_filters.filters;
        let rows = tab.narrowed_rows();
        let rows: Vec<&IssueRow> = rows.iter().map(Cow::as_ref).collect();
        let active = filters.active();
        let matched = active.then(|| matching(filters, rows.iter().copied()).len());
        let offered = self.offered_types(project);
        let scope = self.scope_clause(project, tab);
        let jql = jql::board_echo(
            project,
            scope.as_deref(),
            self.board_filters.type_name(offered),
            &filters.values,
            &filters.text,
        );
        BoardBarView {
            filters: FilterBarView {
                types: self.board_filters.chips(offered),
                text: filters.text.clone(),
                text_revision: filters.revision,
                clear: active.then_some(ClearView { enabled: true }),
                enabled: true,
                jql_note: None,
                jql: Some(jql),
                pills: pills_over(&rows, &self.board_epics(), filters, true),
            },
            count: Some(copy::issue_tally(matched, tab.loaded(), tab.extent())),
            count_quiet: tab.quiet(),
        }
    }
}
