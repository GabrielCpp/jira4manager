use jira_api::{BacklogSearch, BoardIssueQuery, IssueRow, SectionList, SectionQuery};

use crate::state::backlog::{is_done, is_work};
use crate::state::board::BoardKind;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoardQuery {
    Cards {
        query: BoardIssueQuery,
        kind: BoardKind,
    },
    Section {
        query: SectionQuery,
    },
    Kanban {
        query: SectionQuery,
        status_ids: Vec<String>,
        kind: BoardKind,
    },
    Search {
        search: BacklogSearch,
        status_ids: Vec<String>,
        kind: BoardKind,
    },
}

impl BoardQuery {
    #[must_use]
    pub fn keeps(&self, row: &IssueRow) -> bool {
        match self {
            Self::Cards { query, kind } => {
                kind.draws(row) && query.status_ids.contains(&row.fields.status.id)
            }
            Self::Section { query } => {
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
                    status_ids, kind, ..
                }
                | Self::Search {
                    status_ids, kind, ..
                },
                Self::Kanban {
                    status_ids: wanted,
                    kind: wanted_kind,
                    ..
                },
            ) => status_ids == wanted && kind == wanted_kind,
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
    pub fn growing(&self) -> bool {
        matches!(self, Self::Kanban { .. } | Self::Search { .. })
    }
}
