use std::collections::{BTreeSet, HashMap, HashSet};

use jira_api::{IssueRow, Sprint};
use serde_json::{Value, json};

use crate::copy;
use crate::snapshot::{ListId, SectionKey};
use crate::state::backlog_move::BacklogMove;
use crate::state::board::{BoardLine, BoardState, ShownSprint};
use crate::state::board_query::BoardQuery;
use crate::state::filter::is_standard;
use crate::state::groups::Category;
use crate::state::issue_list::{IssueList, RowPatch};
use crate::state::kept_list::{Extent, KeptList};
use crate::state::when::{Zone, instant_day_text};

const ACTIVE: &str = "active";
const FUTURE: &str = "future";

pub(crate) fn is_work(row: &IssueRow) -> bool {
    row.fields.issuetype.as_ref().is_none_or(is_standard)
}

#[must_use]
pub fn is_done(row: &IssueRow) -> bool {
    Category::of(&row.fields.status) == Category::Done
}

fn one_line(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    (!words.is_empty()).then(|| words.join(" "))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SprintHead {
    pub id: u64,
    pub name: String,
    pub active: bool,
    pub start: Option<String>,
    pub end: Option<String>,
    pub goal: Option<String>,
}

impl SprintHead {
    #[must_use]
    pub fn of(sprint: &Sprint) -> Self {
        Self {
            id: sprint.id,
            name: sprint.name.clone(),
            active: sprint.state == ACTIVE,
            start: sprint.start_date.clone(),
            end: sprint.end_date.clone(),
            goal: sprint.goal.as_deref().and_then(one_line),
        }
    }
}

#[must_use]
pub fn section_heads(sprints: &[Sprint]) -> Vec<SprintHead> {
    let mut listed = HashSet::new();
    [ACTIVE, FUTURE]
        .iter()
        .flat_map(|state| sprints.iter().filter(move |sprint| sprint.state == *state))
        .filter(|sprint| listed.insert(sprint.id))
        .map(SprintHead::of)
        .collect()
}

#[must_use]
pub fn sprint_span(start: Option<&str>, end: Option<&str>, now: i64) -> Option<String> {
    let day = |text: Option<&str>| instant_day_text(text?, now, &Zone::default());
    match (day(start), day(end)) {
        (Some(start), Some(end)) => Some(copy::date_range(&start, &end)),
        (Some(start), None) => Some(copy::sprint_starts(&start)),
        (None, Some(end)) => Some(copy::sprint_ends(&end)),
        (None, None) => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination {
    pub to: SectionKey,
    pub name: String,
    pub active: bool,
    pub detail: String,
}

impl Destination {
    #[must_use]
    pub fn sprint(&self) -> Option<u64> {
        match self.to {
            SectionKey::Sprint(id) => Some(id),
            SectionKey::Backlog => None,
        }
    }

    #[must_use]
    pub fn sprint_value(&self) -> Value {
        match self.to {
            SectionKey::Sprint(id) => {
                let state = if self.active { ACTIVE } else { FUTURE };
                json!([{"id": id, "name": self.name, "state": state}])
            }
            SectionKey::Backlog => Value::Null,
        }
    }
}

#[must_use]
pub fn destinations(heads: &[SprintHead], current: SectionKey, now: i64) -> Vec<Destination> {
    shared_destinations(heads, &[current], now)
}

#[must_use]
pub fn shared_destinations(
    heads: &[SprintHead],
    members: &[SectionKey],
    now: i64,
) -> Vec<Destination> {
    all_destinations(heads, now)
        .into_iter()
        .filter(|destination| members.iter().any(|held| *held != destination.to))
        .collect()
}

fn all_destinations(heads: &[SprintHead], now: i64) -> Vec<Destination> {
    let shown = heads.iter().find(|head| head.active).map(|head| head.id);
    let detail = |head: &SprintHead| {
        if !head.active {
            sprint_span(head.start.as_deref(), head.end.as_deref(), now)
                .unwrap_or_else(|| copy::NO_DATES_YET.to_owned())
        } else if shown == Some(head.id) {
            copy::ACTIVE_ON_THE_BOARD.to_owned()
        } else {
            copy::FURTHER_ACTIVE.to_owned()
        }
    };
    let sprints = heads.iter().map(|head| Destination {
        to: SectionKey::Sprint(head.id),
        name: head.name.clone(),
        active: head.active,
        detail: detail(head),
    });
    let backlog = Destination {
        to: SectionKey::Backlog,
        name: copy::BACKLOG.to_owned(),
        active: false,
        detail: copy::NO_SPRINT_DETAIL.to_owned(),
    };
    sprints.chain(std::iter::once(backlog)).collect()
}

#[must_use]
pub fn row_destinations(
    heads: &[SprintHead],
    current: SectionKey,
    row: &IssueRow,
    now: i64,
) -> Vec<Destination> {
    if is_done(row) {
        Vec::new()
    } else {
        destinations(heads, current, now)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Moving<'a> {
    pub key: &'a str,
    pub to: SectionKey,
    pub row: &'a IssueRow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrawnKey<'a> {
    pub key: &'a str,
    pub section: SectionKey,
    pub drawn: bool,
    pub selectable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoveSubject {
    Row {
        key: String,
        from: SectionKey,
    },
    Selection {
        row: Option<String>,
        members: Vec<(String, SectionKey)>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveMenu {
    pub subject: MoveSubject,
    pub highlight: usize,
    pub by_key: bool,
}

#[derive(Debug, Clone)]
pub struct KanbanList {
    pub status_ids: Vec<String>,
    pub filter_id: Option<String>,
    pub kept: KeptList<BoardQuery>,
}

impl KanbanList {
    pub fn rows(&self) -> impl Iterator<Item = &IssueRow> {
        self.kept
            .shown
            .rows
            .rows()
            .iter()
            .filter(|row| self.status_ids.contains(&row.fields.status.id))
    }

    #[must_use]
    pub fn loaded(&self) -> usize {
        self.rows().count()
    }

    fn set_saved(&mut self, key: &str, patch: &RowPatch) {
        for list in self.kept.lists_mut() {
            list.rows.set_saved(key, patch);
        }
    }

    pub fn carry(&mut self, former: &IssueList, saving: impl Fn(&str) -> bool) {
        let order: Vec<String> = former.rows().iter().map(|row| row.key.clone()).collect();
        let list = &mut self.kept.shown.rows;
        for row in former.rows() {
            let held = list.rows().iter().any(|listed| listed.key == row.key);
            if held || !saving(&row.key) {
                continue;
            }
            let at = former_place(list.rows(), &row.key, &order);
            list.put_at(at, row.clone());
        }
    }
}

#[must_use]
pub fn category_counts<'a>(rows: impl Iterator<Item = &'a IssueRow>) -> [usize; 3] {
    let mut counts = [0; 3];
    for row in rows {
        let at = match Category::of(&row.fields.status) {
            Category::ToDo | Category::Unknown => 0,
            Category::InProgress => 1,
            Category::Done => 2,
        };
        counts[at] += 1;
    }
    counts
}

#[derive(Debug, Clone)]
pub struct Section {
    pub key: SectionKey,
    pub sprint: Option<SprintHead>,
    pub kept: KeptList<BoardQuery>,
    pub reread: bool,
}

impl Section {
    #[must_use]
    pub fn new(key: SectionKey, sprint: Option<SprintHead>, kept: KeptList<BoardQuery>) -> Self {
        Self {
            key,
            sprint,
            kept,
            reread: false,
        }
    }

    pub fn rows(&self) -> impl Iterator<Item = &IssueRow> {
        let backlog = self.key == SectionKey::Backlog;
        self.kept
            .shown
            .rows
            .rows()
            .iter()
            .filter(move |row| !(backlog && is_done(row)))
    }

    #[must_use]
    pub fn rows_with<'a>(&'a self, moving: &[Moving<'a>]) -> Vec<&'a IssueRow> {
        self.rows()
            .filter(|row| !moving.iter().any(|held| held.key == row.key))
            .chain(
                moving
                    .iter()
                    .filter(|held| held.to == self.key)
                    .map(|held| held.row),
            )
            .collect()
    }

    #[must_use]
    pub fn loaded_with(&self, moving: &[Moving<'_>]) -> usize {
        self.rows_with(moving).len()
    }

    #[must_use]
    pub fn extent(&self, moving: &[Moving<'_>]) -> Extent {
        self.kept.extent(self.loaded_with(moving))
    }

    fn set_saved(&mut self, key: &str, patch: &RowPatch) {
        for list in self.kept.lists_mut() {
            list.rows.set_saved(key, patch);
        }
    }

    fn held(&self, key: &str) -> Option<&IssueRow> {
        self.kept
            .shown
            .rows
            .rows()
            .iter()
            .find(|row| row.key == key)
    }
}

#[derive(Debug, Clone)]
pub enum BacklogLists {
    Sections(Vec<Section>),
    Kanban(Box<KanbanList>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadLists {
    Sections(Vec<SprintHead>),
    Kanban {
        status_ids: Vec<String>,
        filter_id: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BacklogAnswer {
    pub line: BoardLine,
    pub active: Option<ShownSprint>,
    pub lists: HeadLists,
}

#[derive(Debug, Clone)]
pub struct BacklogResult {
    pub line: BoardLine,
    pub active: Option<ShownSprint>,
    pub lists: BacklogLists,
}

impl BacklogResult {
    #[must_use]
    pub fn tab_count_with(&self, moving: &[Moving<'_>]) -> String {
        match &self.lists {
            BacklogLists::Sections(sections) => {
                let backlog = sections
                    .iter()
                    .find(|section| section.key == SectionKey::Backlog);
                let loaded = backlog.map_or(0, |section| section.loaded_with(moving));
                let extent = backlog.map_or(Extent::Whole, |section| section.extent(moving));
                copy::tab_tally(loaded, extent)
            }
            BacklogLists::Kanban(held) => {
                let loaded = held.loaded();
                copy::tab_tally(loaded, held.kept.extent(loaded))
            }
        }
    }

    #[must_use]
    pub fn row_with<'a>(
        &'a self,
        key: &str,
        moving: &[Moving<'a>],
    ) -> Option<(Option<SectionKey>, &'a IssueRow)> {
        match &self.lists {
            BacklogLists::Sections(sections) => sections.iter().find_map(|section| {
                let row = section
                    .rows_with(moving)
                    .into_iter()
                    .find(|row| row.key == key)?;
                Some((Some(section.key), row))
            }),
            BacklogLists::Kanban(held) => {
                let row = held.rows().find(|row| row.key == key)?;
                Some((None, row))
            }
        }
    }

    #[must_use]
    pub fn sections(&self) -> &[Section] {
        match &self.lists {
            BacklogLists::Sections(sections) => sections,
            BacklogLists::Kanban(_) => &[],
        }
    }

    #[must_use]
    pub fn heads(&self) -> Vec<SprintHead> {
        self.sections()
            .iter()
            .filter_map(|section| section.sprint.clone())
            .collect()
    }

    #[must_use]
    pub fn listed(&self, key: &str) -> Option<&IssueRow> {
        self.sections().iter().find_map(|section| section.held(key))
    }

    #[must_use]
    pub fn listed_any(&self, key: &str) -> Option<&IssueRow> {
        match &self.lists {
            BacklogLists::Sections(_) => self.listed(key),
            BacklogLists::Kanban(held) => held
                .kept
                .shown
                .rows
                .rows()
                .iter()
                .find(|row| row.key == key),
        }
    }

    #[must_use]
    pub fn loaded_rows(&self) -> Vec<&IssueRow> {
        match &self.lists {
            BacklogLists::Sections(sections) => sections.iter().flat_map(Section::rows).collect(),
            BacklogLists::Kanban(held) => held.rows().collect(),
        }
    }

    #[must_use]
    pub fn held_before(&self, key: SectionKey) -> HashSet<&str> {
        self.sections()
            .iter()
            .take_while(|section| section.key != key)
            .flat_map(|section| {
                let newest = section.kept.restart.as_ref().unwrap_or(&section.kept.shown);
                newest.rows.rows()
            })
            .map(|row| row.key.as_str())
            .collect()
    }

    pub fn settle_ownership(&mut self, key: SectionKey) {
        let BacklogLists::Sections(sections) = &mut self.lists else {
            return;
        };
        let Some(at) = sections.iter().position(|section| section.key == key) else {
            return;
        };
        let (earlier, later) = sections.split_at_mut(at + 1);
        let kept = &earlier[at].kept;
        let settled = kept.restart.is_none();
        let owned: Vec<String> = kept
            .restart
            .as_ref()
            .unwrap_or(&kept.shown)
            .rows
            .rows()
            .iter()
            .map(|row| row.key.clone())
            .collect();
        for section in later {
            let shown = settled.then_some(&mut section.kept.shown);
            for list in shown.into_iter().chain(section.kept.restart.as_mut()) {
                for key in &owned {
                    list.yield_row(key);
                }
            }
        }
    }

    #[must_use]
    pub fn drawn_order<'a>(
        &'a self,
        moving: &[Moving<'a>],
        collapsed: Option<&BTreeSet<SectionKey>>,
        saving: impl Fn(&str) -> bool,
    ) -> Vec<DrawnKey<'a>> {
        if let BacklogLists::Kanban(held) = &self.lists {
            return held
                .rows()
                .map(|row| DrawnKey {
                    key: &row.key,
                    section: SectionKey::Backlog,
                    drawn: true,
                    selectable: !saving(&row.key),
                })
                .collect();
        }
        let mut order = Vec::new();
        for section in self.sections() {
            let drawn = !collapsed.is_some_and(|held| held.contains(&section.key));
            let rows = section.rows_with(moving);
            order.extend(rows.into_iter().map(|row| DrawnKey {
                key: &row.key,
                section: section.key,
                drawn,
                selectable: !is_done(row) && !saving(&row.key),
            }));
        }
        order
    }

    pub fn restore(&mut self, key: &str, from: SectionKey, to: SectionKey, former: &[String]) {
        let BacklogLists::Sections(sections) = &mut self.lists else {
            return;
        };
        if !sections.iter().any(|section| section.key == from) {
            return;
        }
        let Some(row) = sections
            .iter_mut()
            .find(|section| section.key == to)
            .and_then(|section| section.kept.remove_row(key))
        else {
            return;
        };
        for section in sections {
            if section.key == from {
                for list in section.kept.lists_mut() {
                    let at = former_place(list.rows.rows(), key, former);
                    list.rows.put_at(at, row.clone());
                }
            } else {
                section.kept.remove_row(key);
            }
        }
    }

    #[must_use]
    pub fn overlay<'a>(&'a self, moves: &[(&'a str, &'a BacklogMove)]) -> Vec<Moving<'a>> {
        moves
            .iter()
            .filter(|(_, moving)| {
                self.sections()
                    .iter()
                    .any(|section| section.key == moving.to.to)
            })
            .filter_map(|&(key, moving)| {
                Some(Moving {
                    key,
                    to: moving.to.to,
                    row: self.listed(key).or(moving.row.as_ref())?,
                })
            })
            .collect()
    }

    pub fn place(&mut self, key: &str, to: SectionKey, row: Option<&IssueRow>) {
        let Some(row) = self.listed(key).or(row).cloned() else {
            return;
        };
        let BacklogLists::Sections(sections) = &mut self.lists else {
            return;
        };
        if !sections.iter().any(|section| section.key == to) {
            return;
        }
        for section in sections {
            if section.key == to {
                section.kept.place_row(&row, None);
            } else {
                section.kept.remove_row(key);
            }
        }
    }

    pub fn set_saved(&mut self, key: &str, patch: &RowPatch) {
        match &mut self.lists {
            BacklogLists::Sections(sections) => {
                for section in sections {
                    section.set_saved(key, patch);
                }
            }
            BacklogLists::Kanban(held) => held.set_saved(key, patch),
        }
    }

    pub fn leave(&mut self, stopped: &mut Vec<ListId>) -> bool {
        let mut whole = true;
        match &mut self.lists {
            BacklogLists::Sections(sections) => {
                for section in sections {
                    let id = ListId::Section(section.key);
                    whole &= leave_list(&mut section.kept, id, stopped);
                }
            }
            BacklogLists::Kanban(held) => {
                whole &= leave_list(&mut held.kept, ListId::KanbanBacklog, stopped);
            }
        }
        whole
    }
}

fn leave_list(kept: &mut KeptList<BoardQuery>, id: ListId, stopped: &mut Vec<ListId>) -> bool {
    if kept.shown.loading() || kept.restart.is_some() {
        stopped.push(id);
    }
    kept.leave()
}

fn former_place(held: &[IssueRow], key: &str, former: &[String]) -> usize {
    let Some(at) = former.iter().position(|listed| listed == key) else {
        return held.len();
    };
    let found = |listed: &String| held.iter().position(|row| &row.key == listed);
    let after = former[..at].iter().rev().find_map(found).map(|at| at + 1);
    after
        .or_else(|| former[at + 1..].iter().find_map(found))
        .unwrap_or(held.len())
}

#[derive(Debug, Clone)]
pub struct BacklogLoad {
    pub state: BoardState,
    pub full: Option<u64>,
    pub loads: HashMap<u64, u64>,
    pub pending_list: Option<Vec<BoardLine>>,
    pub sprints: Option<SprintsRead>,
    pub menu: Option<MoveMenu>,
}

#[derive(Debug, Clone)]
pub struct SprintsRead {
    pub active: Option<ShownSprint>,
}

impl Default for BacklogLoad {
    fn default() -> Self {
        Self {
            state: BoardState::FirstLoad,
            full: None,
            loads: HashMap::new(),
            pending_list: None,
            sprints: None,
            menu: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use jira_api::{Board, IssueType, SectionList, SectionQuery, Sprint, StatusCategory};

    use super::*;
    use crate::state::board::BoardKind;
    use crate::state::paged_list::Reach;
    use crate::test_rows::{dated_sprint, row_with, sprint, status};

    fn flags<'a>(order: &[DrawnKey<'a>]) -> Vec<(&'a str, bool, bool)> {
        order
            .iter()
            .map(|held| (held.key, held.drawn, held.selectable))
            .collect()
    }

    fn row(key: &str, level: Option<i32>, subtask: bool, category: Option<&str>) -> IssueRow {
        let mut row = row_with(key, key, "Status");
        row.fields.issuetype = Some(IssueType {
            id: "10".to_owned(),
            name: "Type".to_owned(),
            hierarchy_level: level,
            subtask,
        });
        row.fields.status.status_category = category.map(|key| StatusCategory {
            key: key.to_owned(),
        });
        row
    }

    fn open(key: &str) -> IssueRow {
        row(key, Some(0), false, Some("new"))
    }

    fn unlevelled_epic(key: &str) -> IssueRow {
        let mut row = row(key, None, false, Some("new"));
        if let Some(kind) = row.fields.issuetype.as_mut() {
            "Epic".clone_into(&mut kind.name);
        }
        row
    }

    fn keys(section: &Section) -> Vec<&str> {
        section.rows().map(|row| row.key.as_str()).collect()
    }

    fn section_query(key: SectionKey) -> BoardQuery {
        let list = match key {
            SectionKey::Sprint(id) => SectionList::Sprint(id),
            SectionKey::Backlog => SectionList::Backlog(1),
        };
        BoardQuery::Section {
            query: SectionQuery {
                clauses: Vec::new(),
                list,
                project_key: "A".to_owned(),
            },
            filter: crate::state::issue_filter::IssueFilter::default(),
        }
    }

    fn landed(query: BoardQuery, rows: Vec<IssueRow>, more: bool) -> KeptList<BoardQuery> {
        let (mut kept, _) = KeptList::started_with(query, 1, Reach::Rows(rows.len()));
        let next = more.then(|| "more".to_owned());
        let _ = kept.page(1, None, Ok((rows, next)));
        kept
    }

    fn section(key: SectionKey, rows: Vec<IssueRow>) -> Section {
        Section::new(key, None, landed(section_query(key), rows, false))
    }

    fn open_section(key: SectionKey, rows: Vec<IssueRow>) -> Section {
        Section::new(key, None, landed(section_query(key), rows, true))
    }

    #[test]
    fn the_heads_are_the_active_sprints_then_the_future_ones_each_once() {
        let listed = [
            sprint(15, "Sprint 15", "future"),
            sprint(14, "Sprint 14", "active"),
            sprint(13, "Sprint 13", "closed"),
            sprint(16, "Sprint 16", "active"),
            sprint(15, "Sprint 15", "future"),
        ];

        let heads: Vec<(u64, bool)> = section_heads(&listed)
            .iter()
            .map(|head| (head.id, head.active))
            .collect();

        assert_eq!(heads, [(14, true), (16, true), (15, false)]);
    }

    #[test]
    fn a_head_carries_the_dates_and_drops_a_goal_that_says_nothing() {
        let dated = dated_sprint(14, "Sprint 14", "active", "from", "to");
        for (goal, shown) in [
            (None, None),
            (Some(""), None),
            (Some("  \n"), None),
            (Some("Intake v2"), Some("Intake v2")),
            (
                Some(" Intake v2\non staging\r\n\n\tnow "),
                Some("Intake v2 on staging now"),
            ),
        ] {
            let listed = Sprint {
                goal: goal.map(str::to_owned),
                ..dated.clone()
            };

            let head = SprintHead::of(&listed);

            assert_eq!(head.goal.as_deref(), shown, "{goal:?}");
            assert!(head.active);
            assert_eq!(head.start.as_deref(), Some("from"));
            assert_eq!(head.end.as_deref(), Some("to"));
        }
    }

    #[test]
    fn the_span_names_the_utc_days_it_has_with_the_year_only_outside_this_one() {
        let now = 1_795_867_200;
        for (start, end, span) in [
            (
                Some("2026-11-14T12:00:00.000Z"),
                Some("2026-11-28T12:00:00.000Z"),
                Some("Nov 14 to Nov 28"),
            ),
            (
                Some("2026-11-14T12:00:00.000Z"),
                None,
                Some("starts Nov 14"),
            ),
            (None, Some("2026-12-12T12:00:00.000Z"), Some("ends Dec 12")),
            (None, None, None),
            (
                Some("2026-11-13T22:00:00.000-0500"),
                Some("2026-11-28T22:00:00.000-0500"),
                Some("Nov 14 to Nov 29"),
            ),
            (
                Some("2026-12-28T12:00:00.000Z"),
                Some("2027-01-08T12:00:00.000Z"),
                Some("Dec 28 to Jan 8, 2027"),
            ),
            (
                Some("2027-01-11T12:00:00.000Z"),
                Some("2027-01-22T12:00:00.000Z"),
                Some("Jan 11, 2027 to Jan 22, 2027"),
            ),
            (
                Some("2025-12-28T12:00:00.000Z"),
                Some("2026-01-08T12:00:00.000Z"),
                Some("Dec 28, 2025 to Jan 8"),
            ),
            (
                None,
                Some("2027-01-08T12:00:00.000Z"),
                Some("ends Jan 8, 2027"),
            ),
            (
                Some("2026-11-14T08:00:00.000Z"),
                Some("2026-11-14T20:00:00.000Z"),
                Some("Nov 14 to Nov 14"),
            ),
            (Some("2026-12-01T12:00:00.000Z"), None, Some("starts Dec 1")),
            (
                Some("soon"),
                Some("2026-11-28T12:00:00.000Z"),
                Some("ends Nov 28"),
            ),
            (Some(""), Some("later"), None),
        ] {
            assert_eq!(
                sprint_span(start, end, now).as_deref(),
                span,
                "{start:?} {end:?}"
            );
        }
    }

    #[test]
    fn a_section_query_keeps_standard_issues_and_the_backlog_only_the_unfinished_ones() {
        let page = || {
            vec![
                row("EPIC-1", Some(1), false, Some("new")),
                row("SUB-1", Some(-1), true, Some("new")),
                row("STD-1", Some(0), false, Some("new")),
                row("BARE-1", None, false, Some("indeterminate")),
                row("BARE-2", None, true, Some("new")),
                row("DONE-1", Some(0), false, Some("done")),
                row("ODD-1", Some(0), true, Some("new")),
                unlevelled_epic("BARE-3"),
            ]
        };
        let kept_by = |key: SectionKey| -> Vec<String> {
            let query = section_query(key);
            page()
                .into_iter()
                .filter(|row| query.keeps(row))
                .map(|row| row.key)
                .collect()
        };

        assert_eq!(
            kept_by(SectionKey::Sprint(14)),
            ["STD-1", "BARE-1", "DONE-1"]
        );
        assert_eq!(kept_by(SectionKey::Backlog), ["STD-1", "BARE-1"]);
    }

    #[test]
    fn a_section_reads_open_until_its_chain_ends_whole_after_and_unread_before_its_first_page() {
        let rows = || vec![open("A-1"), open("A-2")];
        let unread = Section::new(
            SectionKey::Backlog,
            None,
            KeptList::started_with(section_query(SectionKey::Backlog), 1, Reach::Rows(2)).0,
        );

        assert_eq!(unread.extent(&[]), Extent::Unread);
        assert_eq!(
            open_section(SectionKey::Backlog, rows()).extent(&[]),
            Extent::Open
        );
        assert_eq!(
            section(SectionKey::Backlog, rows()).extent(&[]),
            Extent::Whole
        );
        assert_eq!(
            section(SectionKey::Backlog, Vec::new()).extent(&[]),
            Extent::Whole
        );
    }

    #[test]
    fn the_counts_sum_to_the_rows_and_an_unknown_category_is_to_do() {
        let held = section(
            SectionKey::Sprint(14),
            vec![
                row("A-1", Some(0), false, Some("new")),
                row("A-2", Some(0), false, Some("indeterminate")),
                row("A-3", Some(0), false, Some("done")),
                row("A-4", Some(0), false, Some("undefined")),
                row("A-5", Some(0), false, None),
            ],
        );

        assert_eq!(category_counts(held.rows()), [3, 1, 1]);
    }

    fn finished() -> RowPatch {
        RowPatch {
            status: Some(jira_api::Status {
                status_category: Some(StatusCategory {
                    key: "done".to_owned(),
                }),
                ..status("Done")
            }),
            ..RowPatch::default()
        }
    }

    fn result(sections: Vec<Section>) -> BacklogResult {
        BacklogResult {
            line: BoardLine::of(&Board {
                id: 1,
                name: "Board".to_owned(),
                kind: "scrum".to_owned(),
            }),
            active: None,
            lists: BacklogLists::Sections(sections),
        }
    }

    fn sections(result: &BacklogResult) -> &[Section] {
        match &result.lists {
            BacklogLists::Sections(sections) => sections,
            BacklogLists::Kanban(_) => panic!("the result holds no sections"),
        }
    }

    fn one_and_two() -> BacklogResult {
        result(vec![
            section(SectionKey::Sprint(14), vec![open("A-1")]),
            section(SectionKey::Backlog, vec![open("A-2"), open("A-3")]),
        ])
    }

    fn drawn(result: &BacklogResult) -> Vec<Vec<&str>> {
        sections(result).iter().map(keys).collect()
    }

    #[test]
    fn a_saved_done_status_leaves_the_backlog_and_stays_in_a_sprint() {
        let mut held = one_and_two();

        held.set_saved("A-1", &finished());
        held.set_saved("A-2", &finished());

        assert_eq!(drawn(&held), [vec!["A-1"], vec!["A-3"]]);
        assert_eq!(category_counts(sections(&held)[0].rows()), [0, 0, 1]);
        assert_eq!(held.tab_count_with(&[]), "1");
    }

    #[test]
    fn an_open_backlog_that_loses_a_row_counts_the_rows_it_holds_and_keeps_the_plus() {
        let backlog = open_section(SectionKey::Backlog, vec![open("A-1"), open("A-2")]);
        let mut held = result(vec![backlog]);
        assert_eq!(held.tab_count_with(&[]), "2+");

        held.set_saved("A-1", &finished());

        assert_eq!(held.tab_count_with(&[]), "1+");
    }

    fn in_status(key: &str, status_id: &str, level: Option<i32>) -> IssueRow {
        let mut row = row(key, level, level == Some(-1), Some("new"));
        row.fields.status.id = status_id.to_owned();
        row
    }

    fn kanban_query(kind: BoardKind) -> BoardQuery {
        BoardQuery::Kanban {
            query: SectionQuery {
                clauses: Vec::new(),
                list: SectionList::Kanban(1),
                project_key: "A".to_owned(),
            },
            status_ids: vec!["1".to_owned(), "2".to_owned()],
            kind,
            filter: crate::state::issue_filter::IssueFilter::default(),
        }
    }

    fn column(kind: BoardKind, rows: Vec<IssueRow>, more: bool) -> KanbanList {
        KanbanList {
            status_ids: vec!["1".to_owned(), "2".to_owned()],
            filter_id: None,
            kept: landed(kanban_query(kind), rows, more),
        }
    }

    fn listed(held: &KanbanList) -> Vec<&str> {
        held.rows().map(|row| row.key.as_str()).collect()
    }

    #[test]
    fn a_kanban_query_keeps_the_column_statuses_and_the_levels_the_board_draws_once() {
        let page = || {
            vec![
                in_status("A-1", "2", Some(0)),
                in_status("A-2", "3", Some(0)),
                in_status("A-3", "", Some(0)),
                in_status("A-4", "1", Some(0)),
                in_status("A-1", "2", Some(0)),
                in_status("EPIC-1", "1", Some(1)),
                in_status("SUB-1", "1", Some(-1)),
                in_status("BARE-1", "1", None),
            ]
        };
        for (kind, kept) in [
            (BoardKind::Simple, vec!["A-1", "A-4", "BARE-1"]),
            (
                BoardKind::Kanban,
                vec!["A-1", "A-4", "EPIC-1", "SUB-1", "BARE-1"],
            ),
        ] {
            let query = kanban_query(kind);
            let wanted: Vec<IssueRow> = page().into_iter().filter(|row| query.keeps(row)).collect();

            let held = column(kind, wanted, false);

            assert_eq!(listed(&held), kept, "{kind:?}");
        }
    }

    #[test]
    fn a_kanban_backlog_counts_the_rows_it_holds_with_a_plus_only_while_its_chain_is_open() {
        let rows = || {
            vec![
                in_status("A-1", "1", Some(0)),
                in_status("A-2", "2", Some(0)),
            ]
        };
        let tab_of = |held: KanbanList| BacklogResult {
            lists: BacklogLists::Kanban(Box::new(held)),
            ..result(Vec::new())
        };

        let open = tab_of(column(BoardKind::Kanban, rows(), true));
        let whole = tab_of(column(BoardKind::Kanban, rows(), false));

        assert_eq!(open.tab_count_with(&[]), "2+");
        assert_eq!(whole.tab_count_with(&[]), "2");
    }

    fn moved_to(status_id: &str) -> RowPatch {
        RowPatch {
            status: Some(jira_api::Status {
                id: status_id.to_owned(),
                ..status("Moved")
            }),
            ..RowPatch::default()
        }
    }

    #[test]
    fn a_saved_status_outside_the_column_takes_the_row_out_and_back_to_its_place() {
        let mut held = BacklogResult {
            lists: BacklogLists::Kanban(Box::new(waiting(&["A-1", "A-2", "A-3"]))),
            ..result(Vec::new())
        };

        held.set_saved("A-2", &moved_to("9"));
        assert_eq!(held.tab_count_with(&[]), "2");
        assert!(held.row_with("A-2", &[]).is_none());

        held.set_saved("A-2", &moved_to("2"));
        assert_eq!(held.tab_count_with(&[]), "3");
        let BacklogLists::Kanban(list) = &held.lists else {
            panic!("the result holds no kanban list");
        };
        assert_eq!(listed(list), ["A-1", "A-2", "A-3"]);
        assert_eq!(
            held.row_with("A-2", &[]).map(|(section, _)| section),
            Some(None)
        );
    }

    const NOW: i64 = 1_795_600_000;

    fn heads(sprints: &[Sprint]) -> Vec<SprintHead> {
        section_heads(sprints)
    }

    fn story_heads() -> Vec<SprintHead> {
        heads(&[
            sprint(14, "Sprint 14", "active"),
            dated_sprint(
                15,
                "Sprint 15",
                "future",
                "2026-11-30T09:00:00.000Z",
                "2026-12-12T09:00:00.000Z",
            ),
            sprint(16, "Sprint 16", "future"),
        ])
    }

    fn offered(heads: &[SprintHead], current: SectionKey) -> Vec<(SectionKey, String)> {
        destinations(heads, current, NOW)
            .into_iter()
            .map(|held| (held.to, held.detail))
            .collect()
    }

    fn at(to: SectionKey, detail: &str) -> (SectionKey, String) {
        (to, detail.to_owned())
    }

    #[test]
    fn the_destinations_list_the_other_sprints_in_section_order_then_backlog_for_a_sprint_row() {
        let heads = story_heads();
        let active = at(SectionKey::Sprint(14), "active, on the board");
        let dated = at(SectionKey::Sprint(15), "Nov 30 to Dec 12");
        let undated = at(SectionKey::Sprint(16), "No dates yet");
        let backlog = at(SectionKey::Backlog, "no sprint");

        assert_eq!(
            offered(&heads, SectionKey::Backlog),
            [active.clone(), dated.clone(), undated.clone()]
        );
        assert_eq!(
            offered(&heads, SectionKey::Sprint(15)),
            [active, undated.clone(), backlog.clone()]
        );
        assert_eq!(
            offered(&heads, SectionKey::Sprint(14)),
            [dated, undated, backlog]
        );
        assert_eq!(offered(&[], SectionKey::Backlog), []);
    }

    #[test]
    fn a_further_active_sprint_reads_active_and_one_date_reads_alone_with_its_year_if_another() {
        let mut starts = sprint(16, "Sprint 16", "future");
        starts.start_date = Some("2026-01-11T09:00:00.000Z".to_owned());
        let mut ends = sprint(17, "Sprint 17", "future");
        ends.end_date = Some("2027-01-22T09:00:00.000Z".to_owned());
        let heads = heads(&[
            sprint(14, "Sprint 14", "active"),
            sprint(15, "Sprint 15", "active"),
            starts,
            ends,
        ]);

        let details: Vec<String> = offered(&heads, SectionKey::Backlog)
            .into_iter()
            .map(|(_, detail)| detail)
            .collect();

        assert_eq!(
            details,
            [
                "active, on the board",
                "active",
                "starts Jan 11",
                "ends Jan 22, 2027"
            ]
        );
    }

    #[test]
    fn a_done_row_has_no_destination() {
        let heads = story_heads();
        let done = row("A-1", Some(0), false, Some("done"));

        let offered =
            |row: &IssueRow| row_destinations(&heads, SectionKey::Sprint(14), row, NOW).len();

        assert_eq!(offered(&done), 0);
        assert_eq!(offered(&open("A-2")), 3);
    }

    fn drawn_with<'a>(held: &'a BacklogResult, moving: &[Moving<'a>]) -> Vec<Vec<&'a str>> {
        held.sections()
            .iter()
            .map(|section| {
                section
                    .rows_with(moving)
                    .into_iter()
                    .map(|row| row.key.as_str())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn a_moving_row_stands_last_in_its_destination_and_counts_there_alone() {
        let held = result(vec![
            section(SectionKey::Sprint(14), vec![open("A-1"), open("A-2")]),
            section(SectionKey::Backlog, vec![open("A-3"), open("A-4")]),
        ]);
        let (first, second) = (open("A-3"), open("A-1"));
        let moving = [
            Moving {
                key: "A-3",
                to: SectionKey::Sprint(14),
                row: &first,
            },
            Moving {
                key: "A-1",
                to: SectionKey::Sprint(14),
                row: &second,
            },
        ];

        assert_eq!(
            drawn_with(&held, &moving),
            [vec!["A-2", "A-3", "A-1"], vec!["A-4"]]
        );
        assert_eq!(held.sections()[0].loaded_with(&moving), 3);
        assert_eq!(held.tab_count_with(&moving), "1");
        assert_eq!(
            held.row_with("A-3", &moving).map(|(section, _)| section),
            Some(Some(SectionKey::Sprint(14)))
        );
        assert_eq!(drawn(&held), [vec!["A-1", "A-2"], vec!["A-3", "A-4"]]);
    }

    #[test]
    fn an_open_section_a_move_touches_counts_its_loaded_rows_and_keeps_the_plus() {
        let mut held = result(vec![
            section(SectionKey::Sprint(14), Vec::new()),
            open_section(SectionKey::Backlog, vec![open("A-1"), open("A-2")]),
        ]);
        let row = open("A-1");
        let moving = [Moving {
            key: "A-1",
            to: SectionKey::Sprint(14),
            row: &row,
        }];

        assert_eq!(held.tab_count_with(&[]), "2+");
        assert_eq!(held.tab_count_with(&moving), "1+");

        held.place("A-1", SectionKey::Sprint(14), None);

        assert_eq!(held.tab_count_with(&[]), "1+");
    }

    #[test]
    fn a_placed_row_leaves_its_section_and_ends_its_destination_once() {
        let mut held = one_and_two();
        let moved = [vec!["A-1", "A-2"], vec!["A-3"]];

        held.place("A-2", SectionKey::Sprint(14), None);
        assert_eq!(drawn(&held), moved);
        held.place("A-2", SectionKey::Sprint(14), None);
        assert_eq!(drawn(&held), moved);
        held.place("A-9", SectionKey::Sprint(15), Some(&open("A-9")));
        assert_eq!(drawn(&held), moved);
        held.place("A-9", SectionKey::Backlog, Some(&open("A-9")));
        assert_eq!(drawn(&held), [vec!["A-1", "A-2"], vec!["A-3", "A-9"]]);
    }

    #[test]
    fn the_shared_destinations_of_one_member_are_its_own_and_of_two_every_one() {
        let heads = story_heads();
        let shared = |members: &[SectionKey]| -> Vec<SectionKey> {
            shared_destinations(&heads, members, NOW)
                .into_iter()
                .map(|held| held.to)
                .collect()
        };
        for member in [SectionKey::Sprint(15), SectionKey::Backlog] {
            let own: Vec<SectionKey> = destinations(&heads, member, NOW)
                .into_iter()
                .map(|held| held.to)
                .collect();
            assert_eq!(shared(&[member, member]), own, "{member:?}");
        }
        assert_eq!(
            shared(&[SectionKey::Sprint(15), SectionKey::Backlog]),
            [
                SectionKey::Sprint(14),
                SectionKey::Sprint(15),
                SectionKey::Sprint(16),
                SectionKey::Backlog
            ]
        );
        assert_eq!(shared(&[]), []);
    }

    #[test]
    fn the_drawn_order_runs_down_the_sections_and_marks_folded_done_and_saving_rows() {
        let held = result(vec![
            section(
                SectionKey::Sprint(14),
                vec![open("A-1"), row("A-2", Some(0), false, Some("done"))],
            ),
            section(SectionKey::Backlog, vec![open("A-3"), open("A-4")]),
        ]);
        let folded = BTreeSet::from([SectionKey::Backlog]);

        let order = held.drawn_order(&[], Some(&folded), |key| key == "A-1");

        let seen = flags(&order);
        assert_eq!(
            seen,
            [
                ("A-1", true, false),
                ("A-2", true, false),
                ("A-3", false, true),
                ("A-4", false, true)
            ]
        );
    }

    #[test]
    fn a_restored_row_goes_between_the_former_neighbours_that_remain() {
        let former: Vec<String> = ["A-1", "A-2", "A-3", "A-4"].map(str::to_owned).into();
        for (left, expected) in [
            (vec!["A-1", "A-4"], vec!["A-1", "A-2", "A-4"]),
            (vec!["A-4", "A-1"], vec!["A-4", "A-1", "A-2"]),
            (vec!["A-9", "A-3"], vec!["A-9", "A-2", "A-3"]),
            (vec!["A-9", "A-8"], vec!["A-9", "A-8", "A-2"]),
        ] {
            let mut held = result(vec![
                section(SectionKey::Sprint(14), vec![open("A-2"), open("B-1")]),
                open_section(
                    SectionKey::Backlog,
                    left.iter().map(|key| open(key)).collect(),
                ),
            ]);

            held.restore("A-2", SectionKey::Backlog, SectionKey::Sprint(14), &former);

            assert_eq!(drawn(&held), [vec!["B-1"], expected], "{left:?}");
            assert_eq!(
                held.tab_count_with(&[]),
                format!("{}+", left.len() + 1),
                "{left:?}"
            );
        }
    }

    #[test]
    fn a_row_the_lists_hold_elsewhere_stays_there() {
        let mut held = result(vec![
            section(SectionKey::Sprint(14), vec![]),
            section(SectionKey::Sprint(15), vec![open("A-2")]),
            section(SectionKey::Backlog, vec![open("A-1")]),
        ]);

        held.restore(
            "A-2",
            SectionKey::Backlog,
            SectionKey::Sprint(14),
            &["A-1".to_owned(), "A-2".to_owned()],
        );

        assert_eq!(drawn(&held), [vec![], vec!["A-2"], vec!["A-1"]]);
    }

    fn waiting(keys: &[&str]) -> KanbanList {
        let rows = keys
            .iter()
            .map(|key| in_status(key, "1", Some(0)))
            .collect();
        column(BoardKind::Kanban, rows, false)
    }

    #[test]
    fn a_kanban_backlog_draws_its_rows_in_list_order_and_leaves_a_saving_row_unselectable() {
        let held = BacklogResult {
            line: BoardLine {
                id: 1,
                name: "board".to_owned(),
                kind: BoardKind::Kanban,
            },
            active: None,
            lists: BacklogLists::Kanban(Box::new(waiting(&["A-1", "A-2", "A-3"]))),
        };

        let order = held.drawn_order(&[], None, |key| key == "A-2");

        let seen = flags(&order);
        assert_eq!(
            seen,
            [
                ("A-1", true, true),
                ("A-2", true, false),
                ("A-3", true, true)
            ]
        );
        assert_eq!(held.loaded_rows().len(), 3);
        assert_eq!(
            held.listed_any("A-3").map(|row| row.key.as_str()),
            Some("A-3")
        );
    }

    #[test]
    fn a_landed_kanban_list_gets_each_saving_row_it_lacks_back_after_its_former_neighbour() {
        let former = waiting(&["A-1", "A-2", "A-3", "A-4"]);
        let mut landed = waiting(&["A-1", "A-4"]);

        landed.carry(&former.kept.shown.rows, |key| {
            key == "A-2" || key == "A-3" || key == "B-9"
        });

        assert_eq!(listed(&landed), ["A-1", "A-2", "A-3", "A-4"]);
        let mut again = waiting(&["A-1", "A-2", "A-4"]);
        again.carry(&former.kept.shown.rows, |key| key == "A-2");
        assert_eq!(listed(&again), ["A-1", "A-2", "A-4"]);
    }
}
