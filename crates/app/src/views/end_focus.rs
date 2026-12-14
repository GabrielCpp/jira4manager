use j4m_core::snapshot::{
    Added, BacklogContent, BacklogView, BoardContent, BoardView, ChildrenView, EpicGroupView,
    EpicsContent, EpicsView, GroupHead, GroupView, IssuesState, IssuesView, ListEndView, ListId,
    MainView,
};

use crate::views::child_row::HEADING_ID;
use crate::views::{backlog, board, list_end};

const ISSUE_LIST_ID: &str = "issue-list";
const EPIC_LIST_ID: &str = "epic-list";

struct Grouped {
    list: ListId,
    head: String,
    expanded: bool,
    rows: Vec<String>,
}

pub struct Lists {
    ends: Vec<ListEndView>,
    added: Vec<Added>,
    groups: Vec<Grouped>,
    rows: Vec<(ListId, Vec<String>)>,
    home: &'static str,
    row_id: fn(&str) -> String,
}

fn grouped(list: ListId, head: &GroupHead, rows: Vec<String>) -> Grouped {
    Grouped {
        list,
        head: head.id.clone(),
        expanded: head.expanded,
        rows,
    }
}

trait Parts {
    fn parts(&self) -> Grouped;
}

macro_rules! parts {
    ($($view:ty),*) => {$(
        impl Parts for $view {
            fn parts(&self) -> Grouped {
                let keys = self.rows.iter().map(|row| row.key.clone()).collect();
                grouped(self.list, &self.head, keys)
            }
        }
    )*};
}

parts!(GroupView, EpicGroupView);

fn issue_id(key: &str) -> String {
    format!("issue-{key}")
}

fn epic_id(key: &str) -> String {
    format!("epic-{key}")
}

fn child_id(key: &str) -> String {
    format!("epic-child-{key}")
}

#[must_use]
pub fn of_issues(view: &IssuesView) -> Option<Lists> {
    let IssuesState::Groups {
        groups,
        ends,
        added,
        ..
    } = &view.state
    else {
        return None;
    };
    let groups = groups.iter().map(Parts::parts).collect();
    Some(Lists::of(
        ends,
        added.clone(),
        groups,
        (ISSUE_LIST_ID, issue_id),
    ))
}

#[must_use]
pub fn of_epics(view: &EpicsView) -> Option<Lists> {
    let (groups, ends, added) = match &view.content {
        EpicsContent::Groups {
            groups,
            ends,
            added,
            ..
        } => (groups.as_slice(), ends, added.clone()),
        EpicsContent::Empty { ends, .. } => (&[][..], ends, Vec::new()),
        _ => return None,
    };
    let groups = groups.iter().map(Parts::parts).collect();
    Some(Lists::of(ends, added, groups, (EPIC_LIST_ID, epic_id)))
}

#[must_use]
pub fn of_children(main: &MainView) -> Option<Lists> {
    let view = main.pane.as_ref()?.epic_parts.as_ref()?.children.as_ref()?;
    let ChildrenView::Listed {
        rows, end, added, ..
    } = view
    else {
        return None;
    };
    Some(Lists {
        ends: end.iter().map(|end| (**end).clone()).collect(),
        added: added.iter().cloned().collect(),
        groups: Vec::new(),
        rows: vec![(
            ListId::Children,
            rows.iter().map(|row| row.key.clone()).collect(),
        )],
        home: HEADING_ID,
        row_id: child_id,
    })
}

#[must_use]
pub fn of_board(view: &BoardView) -> Option<Lists> {
    let BoardContent::Columns {
        columns,
        end,
        added,
        ..
    } = &view.content
    else {
        return None;
    };
    let keys = columns
        .iter()
        .flat_map(|column| column.cards.iter().map(|card| card.key.clone()))
        .collect();
    Some(Lists {
        ends: end.iter().cloned().collect(),
        added: added.iter().cloned().collect(),
        groups: Vec::new(),
        rows: vec![(ListId::Board, keys)],
        home: board::REGION_ID,
        row_id: board::card_id_of,
    })
}

#[must_use]
pub fn of_backlog(view: &BacklogView) -> Option<Lists> {
    let keys = |rows: &[j4m_core::snapshot::RowView]| {
        rows.iter().map(|row| row.key.clone()).collect::<Vec<_>>()
    };
    match &view.content {
        BacklogContent::Sections(sections) => Some(Lists {
            ends: sections
                .iter()
                .filter_map(|section| section.end.clone())
                .collect(),
            added: sections
                .iter()
                .filter_map(|section| section.added.clone())
                .collect(),
            groups: sections
                .iter()
                .map(|section| Grouped {
                    list: ListId::Section(section.key),
                    head: section.id.clone(),
                    expanded: section.expanded,
                    rows: keys(&section.rows),
                })
                .collect(),
            rows: Vec::new(),
            home: backlog::REGION_ID,
            row_id: backlog::row_id,
        }),
        BacklogContent::Kanban(held) => Some(Lists {
            ends: held.end.iter().cloned().collect(),
            added: held.added.iter().cloned().collect(),
            groups: Vec::new(),
            rows: vec![(ListId::KanbanBacklog, keys(&held.rows))],
            home: backlog::REGION_ID,
            row_id: backlog::row_id,
        }),
        BacklogContent::Loading | BacklogContent::Failed(_) => None,
    }
}

impl Lists {
    fn of(
        ends: &[ListEndView],
        added: Vec<Added>,
        groups: Vec<Grouped>,
        (home, row_id): (&'static str, fn(&str) -> String),
    ) -> Self {
        Self {
            ends: ends.to_vec(),
            added,
            groups,
            rows: Vec::new(),
            home,
            row_id,
        }
    }

    fn rows_of(&self, list: ListId) -> Vec<&str> {
        let grouped = self
            .groups
            .iter()
            .filter(|group| group.list == list)
            .flat_map(|group| group.rows.iter());
        let plain = self
            .rows
            .iter()
            .filter(|(of, _)| *of == list)
            .flat_map(|(_, rows)| rows.iter());
        grouped.chain(plain).map(String::as_str).collect()
    }
}

#[must_use]
pub fn after_press(held: &str, was: &MainView, is: &MainView) -> Option<String> {
    let epic_open = is
        .pane
        .as_ref()
        .is_some_and(|pane| pane.epic_parts.is_some());
    let pairs = [
        (
            was.issues.as_ref().and_then(of_issues),
            is.issues.as_ref().map(of_issues),
        ),
        (
            was.epics.as_ref().and_then(of_epics),
            is.epics.as_ref().map(of_epics),
        ),
        (of_children(was), epic_open.then(|| of_children(is))),
        (
            was.board.as_ref().and_then(of_board),
            is.board.as_ref().map(of_board),
        ),
        (
            was.backlog.as_ref().and_then(of_backlog),
            is.backlog.as_ref().map(of_backlog),
        ),
    ];
    pairs
        .iter()
        .find_map(|(was, is)| moved(held, was.as_ref()?, is.as_ref()?.as_ref()))
}

fn moved(held: &str, before: &Lists, now: Option<&Lists>) -> Option<String> {
    let gone = before
        .ends
        .iter()
        .find(|end| list_end::more_id(end.list) == held)?;
    let Some(now) = now else {
        return Some(before.home.to_owned());
    };
    if now.ends.iter().any(|end| end.list == gone.list) {
        return None;
    }
    let rows = now.rows_of(gone.list);
    let added = now
        .added
        .iter()
        .find(|added| added.list == gone.list && rows.contains(&added.key.as_str()));
    if let Some(added) = added {
        return Some((now.row_id)(&added.key));
    }
    if let Some(group) = now
        .groups
        .iter()
        .find(|group| group.list == gone.list && !group.expanded)
    {
        return Some(group.head.clone());
    }
    Some(
        rows.last()
            .map_or_else(|| now.home.to_owned(), |key| (now.row_id)(key)),
    )
}
