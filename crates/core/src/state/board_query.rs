use jira_api::{BacklogSearch, BoardIssueQuery, IssueRow, SectionList, SectionQuery};

use crate::state::backlog::{is_done, is_work};
use crate::state::board::BoardKind;
use crate::state::issue_filter::IssueFilter;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoardQuery {
    Cards {
        query: BoardIssueQuery,
        kind: BoardKind,
        filter: IssueFilter,
    },
    Section {
        query: SectionQuery,
        filter: IssueFilter,
    },
    Kanban {
        query: SectionQuery,
        status_ids: Vec<String>,
        kind: BoardKind,
        filter: IssueFilter,
    },
    Search {
        search: BacklogSearch,
        status_ids: Vec<String>,
        kind: BoardKind,
        filter: IssueFilter,
    },
}

impl BoardQuery {
    #[must_use]
    pub fn keeps(&self, row: &IssueRow) -> bool {
        match self {
            Self::Cards { query, kind, .. } => {
                kind.draws(row) && query.status_ids.contains(&row.fields.status.id)
            }
            Self::Section { query, .. } => {
                is_work(row) && !(matches!(query.list, SectionList::Backlog(_)) && is_done(row))
            }
            Self::Kanban {
                status_ids, kind, ..
            }
            | Self::Search {
                status_ids, kind, ..
            } => status_ids.contains(&row.fields.status.id) && kind.draws(row),
        }
    }

    #[must_use]
    pub fn asks_the_same(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Kanban {
                    status_ids,
                    kind,
                    filter,
                    ..
                }
                | Self::Search {
                    status_ids,
                    kind,
                    filter,
                    ..
                },
                Self::Kanban {
                    status_ids: wanted,
                    kind: wanted_kind,
                    filter: wanted_filter,
                    ..
                },
            ) => status_ids == wanted && kind == wanted_kind && filter == wanted_filter,
            _ => self == other,
        }
    }

    #[must_use]
    pub fn asks_nothing(&self) -> bool {
        match self {
            Self::Cards { query, .. } => query.status_ids.is_empty(),
            Self::Kanban { status_ids, .. } | Self::Search { status_ids, .. } => {
                status_ids.is_empty()
            }
            Self::Section { .. } => false,
        }
    }

    #[must_use]
    pub fn filter(&self) -> &IssueFilter {
        match self {
            Self::Cards { filter, .. }
            | Self::Section { filter, .. }
            | Self::Kanban { filter, .. }
            | Self::Search { filter, .. } => filter,
        }
    }

    #[must_use]
    pub fn with_filter(&self, wanted: IssueFilter) -> Self {
        let mut query = self.clone();
        match &mut query {
            Self::Cards { filter, .. }
            | Self::Section { filter, .. }
            | Self::Kanban { filter, .. }
            | Self::Search { filter, .. } => *filter = wanted,
        }
        query
    }

    #[must_use]
    pub fn without_key(&self) -> Option<Self> {
        self.filter()
            .without_key()
            .map(|filter| self.with_filter(filter))
    }

    #[must_use]
    pub fn growing(&self) -> bool {
        matches!(self, Self::Kanban { .. } | Self::Search { .. })
    }
}
