use std::collections::{BTreeSet, HashMap, HashSet};

use jira_api::{IssueRow, Sprint};

use crate::copy;
use crate::snapshot::SectionKey;
use crate::state::board::{BoardKind, BoardLine, BoardState, ProjectReads, ShownSprint};
use crate::state::filters::is_standard;
use crate::state::groups::Category;
use crate::state::issues::{Appended, ISSUE_CAP, IssueList, PageSink, RowPatch, RowValue};
use crate::state::when::{Zone, instant_day_text};

const ACTIVE: &str = "active";
const FUTURE: &str = "future";

fn is_work(row: &IssueRow) -> bool {
    row.fields.issuetype.as_ref().is_none_or(is_standard)
}

fn is_done(row: &IssueRow) -> bool {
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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CappedRows {
    pub list: IssueList,
    pub capped: bool,
}

impl CappedRows {
    pub fn offer(&mut self, row: IssueRow) -> bool {
        if self.list.len() < ISSUE_CAP {
            self.list.keep(row);
        } else if !self.list.rows().iter().any(|held| held.key == row.key) {
            self.capped = true;
        }
        self.capped
    }
}

#[derive(Debug)]
pub struct SectionRows<'a> {
    backlog: bool,
    taken: &'a HashSet<String>,
    rows: CappedRows,
}

impl<'a> SectionRows<'a> {
    #[must_use]
    pub fn new(backlog: bool, taken: &'a HashSet<String>) -> Self {
        Self {
            backlog,
            taken,
            rows: CappedRows::default(),
        }
    }

    pub fn append(&mut self, rows: Vec<IssueRow>, next: Option<String>) -> Appended<String> {
        for row in rows {
            if !is_work(&row) || self.backlog && is_done(&row) || self.taken.contains(&row.key) {
                continue;
            }
            if self.rows.offer(row) {
                return Appended::Capped;
            }
        }
        next.map_or(Appended::Complete, Appended::Next)
    }

    #[must_use]
    pub fn into_section(self, key: SectionKey, sprint: Option<SprintHead>) -> Section {
        Section::new(key, sprint, self.rows.list, self.rows.capped)
    }
}

impl PageSink for SectionRows<'_> {
    fn take(&mut self, rows: Vec<IssueRow>, next: Option<String>) -> Appended<String> {
        self.append(rows, next)
    }
}

#[derive(Debug)]
pub struct KanbanRows {
    status_ids: Vec<String>,
    kind: BoardKind,
    rows: CappedRows,
}

impl KanbanRows {
    #[must_use]
    pub fn new(status_ids: Vec<String>, kind: BoardKind) -> Self {
        Self {
            status_ids,
            kind,
            rows: CappedRows::default(),
        }
    }
}

impl PageSink for KanbanRows {
    fn take(&mut self, rows: Vec<IssueRow>, next: Option<String>) -> Appended<String> {
        for row in rows {
            if !self.status_ids.contains(&row.fields.status.id) || !self.kind.draws(&row) {
                continue;
            }
            if self.rows.offer(row) {
                return Appended::Capped;
            }
        }
        next.map_or(Appended::Complete, Appended::Next)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KanbanList {
    pub status_ids: Vec<String>,
    pub list: IssueList,
    pub capped: bool,
}

impl KanbanList {
    pub fn rows(&self) -> impl Iterator<Item = &IssueRow> {
        self.list
            .rows()
            .iter()
            .filter(|row| self.status_ids.contains(&row.fields.status.id))
    }

    #[must_use]
    pub fn loaded(&self) -> usize {
        if self.capped {
            ISSUE_CAP
        } else {
            self.rows().count()
        }
    }

    fn set_saved(&mut self, key: &str, patch: &RowPatch) {
        self.list.set_saved(key, patch);
    }
}

impl From<KanbanRows> for KanbanList {
    fn from(gathered: KanbanRows) -> Self {
        Self {
            status_ids: gathered.status_ids,
            list: gathered.rows.list,
            capped: gathered.rows.capped,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub key: SectionKey,
    pub sprint: Option<SprintHead>,
    pub list: IssueList,
    pub capped: bool,
    pub left: BTreeSet<String>,
}

impl Section {
    #[must_use]
    pub fn new(key: SectionKey, sprint: Option<SprintHead>, list: IssueList, capped: bool) -> Self {
        Self {
            key,
            sprint,
            list,
            capped,
            left: BTreeSet::new(),
        }
    }

    pub fn rows(&self) -> impl Iterator<Item = &IssueRow> {
        let backlog = self.key == SectionKey::Backlog;
        self.list
            .rows()
            .iter()
            .filter(move |row| !(self.left.contains(&row.key) || backlog && is_done(row)))
    }

    #[must_use]
    pub fn loaded(&self) -> usize {
        if self.capped {
            ISSUE_CAP
        } else {
            self.rows().count()
        }
    }

    fn set_saved(&mut self, key: &str, patch: &RowPatch) {
        self.list.set_saved(key, patch);
        for value in &patch.values {
            if let RowValue::Sprints(ids) = value {
                let stays = match self.key {
                    SectionKey::Sprint(id) => ids.contains(&id),
                    SectionKey::Backlog => ids.is_empty(),
                };
                if stays {
                    self.left.remove(key);
                } else {
                    self.left.insert(key.to_owned());
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BacklogLists {
    Sections(Vec<Section>),
    Kanban(KanbanList),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BacklogResult {
    pub line: BoardLine,
    pub active: Option<ShownSprint>,
    pub lists: BacklogLists,
    pub reads: ProjectReads,
}

impl BacklogResult {
    #[must_use]
    pub fn tab_count(&self) -> String {
        match &self.lists {
            BacklogLists::Sections(sections) => {
                let backlog = sections
                    .iter()
                    .find(|section| section.key == SectionKey::Backlog);
                copy::backlog_tab_count(
                    backlog.map_or(0, |section| section.rows().count()),
                    backlog.is_some_and(|section| section.capped),
                )
            }
            BacklogLists::Kanban(held) => copy::kanban_tab_count(held.rows().count()),
        }
    }

    #[must_use]
    pub fn row(&self, key: &str) -> Option<(Option<SectionKey>, &IssueRow)> {
        match &self.lists {
            BacklogLists::Sections(sections) => sections.iter().find_map(|section| {
                let row = section.rows().find(|row| row.key == key)?;
                Some((Some(section.key), row))
            }),
            BacklogLists::Kanban(held) => {
                let row = held.rows().find(|row| row.key == key)?;
                Some((None, row))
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptBacklog {
    pub result: BacklogResult,
    pub count: Option<String>,
}

#[derive(Debug, Clone)]
pub struct BacklogLoad {
    pub state: BoardState,
    pub full: Option<u64>,
    pub loads: HashMap<u64, u64>,
    pub pending_list: Option<Vec<BoardLine>>,
    pub sprints: Option<SprintsRead>,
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
        }
    }
}

#[cfg(test)]
mod tests {
    use jira_api::{Board, IssueType, StatusCategory};

    use super::*;
    use crate::test_rows::{dated_sprint, row_with, sprint, status};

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

    fn section(key: SectionKey, rows: Vec<IssueRow>) -> Section {
        let mut list = IssueList::default();
        for row in rows {
            list.keep(row);
        }
        Section::new(key, None, list, false)
    }

    fn taken_by(backlog: bool, taken: &[&str], rows: Vec<IssueRow>) -> Vec<String> {
        let taken = taken.iter().map(|key| (*key).to_owned()).collect();
        let mut sink = SectionRows::new(backlog, &taken);
        assert_eq!(sink.append(rows, None), Appended::Complete);
        let held = sink.into_section(SectionKey::Backlog, None);
        held.list.rows().iter().map(|row| row.key.clone()).collect()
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
    fn a_section_keeps_standard_issues_and_the_backlog_only_the_unfinished_ones() {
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
                open("TAKEN-1"),
                open("STD-1"),
            ]
        };

        assert_eq!(
            taken_by(false, &["TAKEN-1"], page()),
            ["STD-1", "BARE-1", "DONE-1"]
        );
        assert_eq!(taken_by(true, &["TAKEN-1"], page()), ["STD-1", "BARE-1"]);
    }

    #[test]
    fn a_section_is_capped_only_when_a_row_past_the_thousandth_arrives() {
        let full: Vec<IssueRow> = (0..ISSUE_CAP).map(|at| open(&format!("A-{at}"))).collect();
        let dropped = vec![
            row("EPIC-1", Some(1), false, Some("new")),
            row("DONE-1", Some(0), false, Some("done")),
        ];
        let taken = HashSet::new();
        let after = |text: &str| Some(text.to_owned());

        let mut sink = SectionRows::new(true, &taken);
        assert_eq!(
            sink.append(full.clone(), after("b")),
            Appended::Next("b".to_owned())
        );
        assert_eq!(
            sink.append(dropped.clone(), after("c")),
            Appended::Next("c".to_owned())
        );
        assert_eq!(
            sink.append(vec![open("A-over")], after("d")),
            Appended::Capped
        );
        let held = sink.into_section(SectionKey::Backlog, None);
        assert!(held.capped);
        assert_eq!(held.rows().count(), ISSUE_CAP);

        let mut sink = SectionRows::new(true, &taken);
        let _ = sink.append(full, after("b"));
        assert_eq!(sink.append(dropped, None), Appended::Complete);
        assert!(!sink.into_section(SectionKey::Backlog, None).capped);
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

    fn in_sprints(ids: &[u64]) -> RowPatch {
        RowPatch {
            values: vec![RowValue::Sprints(ids.to_vec())],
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
            reads: ProjectReads::default(),
        }
    }

    fn sections(result: &BacklogResult) -> &[Section] {
        match &result.lists {
            BacklogLists::Sections(sections) => sections,
            BacklogLists::Kanban(_) => panic!("the result holds no sections"),
        }
    }

    fn drawn(result: &BacklogResult) -> Vec<Vec<&str>> {
        sections(result).iter().map(keys).collect()
    }

    #[test]
    fn a_saved_done_status_leaves_the_backlog_and_stays_in_a_sprint() {
        let mut held = result(vec![
            section(SectionKey::Sprint(14), vec![open("A-1")]),
            section(SectionKey::Backlog, vec![open("A-2"), open("A-3")]),
        ]);

        held.set_saved("A-1", &finished());
        held.set_saved("A-2", &finished());

        assert_eq!(drawn(&held), [vec!["A-1"], vec!["A-3"]]);
        assert_eq!(category_counts(sections(&held)[0].rows()), [0, 0, 1]);
        assert_eq!(held.tab_count(), "1");
    }

    #[test]
    fn a_saved_sprint_move_takes_the_row_out_of_the_section_it_left() {
        let mut held = result(vec![
            section(SectionKey::Sprint(14), vec![open("A-1"), open("A-2")]),
            section(SectionKey::Backlog, vec![open("A-3"), open("A-4")]),
        ]);

        held.set_saved("A-1", &in_sprints(&[15]));
        held.set_saved("A-3", &in_sprints(&[14]));
        assert_eq!(drawn(&held), [vec!["A-2"], vec!["A-4"]]);

        held.set_saved("A-1", &in_sprints(&[14]));
        held.set_saved("A-3", &in_sprints(&[]));
        assert_eq!(drawn(&held), [vec!["A-1", "A-2"], vec!["A-3", "A-4"]]);
    }

    #[test]
    fn a_capped_section_that_loses_a_row_stays_capped() {
        let mut backlog = section(SectionKey::Backlog, vec![open("A-1"), open("A-2")]);
        backlog.capped = true;
        let mut held = result(vec![backlog]);

        held.set_saved("A-1", &finished());

        assert_eq!(held.tab_count(), "1,000+");
    }

    fn in_status(key: &str, status_id: &str, level: Option<i32>) -> IssueRow {
        let mut row = row(key, level, level == Some(-1), Some("new"));
        row.fields.status.id = status_id.to_owned();
        row
    }

    fn column(kind: BoardKind) -> KanbanRows {
        KanbanRows::new(vec!["1".to_owned(), "2".to_owned()], kind)
    }

    fn listed(held: &KanbanList) -> Vec<&str> {
        held.rows().map(|row| row.key.as_str()).collect()
    }

    #[test]
    fn a_kanban_backlog_keeps_the_column_statuses_and_the_levels_the_board_draws_once() {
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
            let mut sink = column(kind);

            assert_eq!(sink.take(page(), None), Appended::Complete);

            assert_eq!(listed(&KanbanList::from(sink)), kept, "{kind:?}");
        }
    }

    #[test]
    fn a_kanban_backlog_is_capped_only_when_a_kept_row_past_the_thousandth_arrives() {
        let full: Vec<IssueRow> = (0..ISSUE_CAP)
            .map(|at| in_status(&format!("A-{at}"), "1", Some(0)))
            .collect();
        let dropped = vec![
            in_status("A-0", "1", Some(0)),
            in_status("B-1", "9", Some(0)),
        ];
        let after = |text: &str| Some(text.to_owned());

        let mut sink = column(BoardKind::Kanban);
        assert_eq!(
            sink.take(full.clone(), after("b")),
            Appended::Next("b".to_owned())
        );
        assert_eq!(
            sink.take(dropped.clone(), after("c")),
            Appended::Next("c".to_owned())
        );
        assert_eq!(sink.take(Vec::new(), None), Appended::Complete);
        assert!(!KanbanList::from(sink).capped);

        let mut sink = column(BoardKind::Kanban);
        let _ = sink.take(full, after("b"));
        assert_eq!(
            sink.take(vec![in_status("A-over", "2", Some(0))], after("c")),
            Appended::Capped
        );
        let held = KanbanList::from(sink);
        assert!(held.capped);
        assert_eq!(held.rows().count(), ISSUE_CAP);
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
        let mut sink = column(BoardKind::Kanban);
        let rows = ["A-1", "A-2", "A-3"].map(|key| in_status(key, "1", Some(0)));
        let _ = sink.take(rows.to_vec(), None);
        let mut held = BacklogResult {
            lists: BacklogLists::Kanban(sink.into()),
            ..result(Vec::new())
        };

        held.set_saved("A-2", &moved_to("9"));
        assert_eq!(held.tab_count(), "2");
        assert!(held.row("A-2").is_none());

        held.set_saved("A-2", &moved_to("2"));
        assert_eq!(held.tab_count(), "3");
        let BacklogLists::Kanban(list) = &held.lists else {
            panic!("the result holds no kanban list");
        };
        assert_eq!(listed(list), ["A-1", "A-2", "A-3"]);
        assert_eq!(held.row("A-2").map(|(section, _)| section), Some(None));
    }
}
