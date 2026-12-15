use std::collections::{BTreeSet, HashMap};

use jira_api::{Board, BoardColumn, BoardsPage, IssueRow, IssueType, Sprint};

use crate::snapshot::{BoardTab, ListId, SectionKey};
use crate::state::backlog::{BacklogLists, BacklogLoad, BacklogResult, Section, SprintHead};
use crate::state::board_query::BoardQuery;
use crate::state::card_move::CardMove;
use crate::state::filter::EPIC_LEVEL;
use crate::state::groups::StatusBook;
use crate::state::issue_list::RowPatch;
use crate::state::kept_list::KeptList;
use crate::state::when::{Zone, instant_day_text};

const BACKLOG: &str = "Backlog";
const SUBTASK_LEVEL: i32 = -1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardKind {
    Kanban,
    Simple,
    Scrum,
}

impl BoardKind {
    #[must_use]
    pub fn parse(reported: &str) -> Option<Self> {
        match reported {
            "scrum" => Some(Self::Scrum),
            "simple" => Some(Self::Simple),
            "kanban" => Some(Self::Kanban),
            _ => None,
        }
    }

    #[must_use]
    pub fn draws(self, row: &IssueRow) -> bool {
        let level = row
            .fields
            .issuetype
            .as_ref()
            .and_then(|kind| kind.hierarchy_level);
        self != Self::Simple || !matches!(level, Some(EPIC_LEVEL | SUBTASK_LEVEL))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardLine {
    pub id: u64,
    pub name: String,
    pub kind: BoardKind,
}

impl BoardLine {
    #[must_use]
    pub fn of(board: &Board) -> Self {
        Self {
            id: board.id,
            name: board.name.clone(),
            kind: BoardKind::parse(&board.kind).unwrap_or(BoardKind::Kanban),
        }
    }
}

#[must_use]
pub fn backlog_at(configured: &[BoardColumn]) -> Option<usize> {
    configured.iter().position(|column| column.name == BACKLOG)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BacklogColumn {
    pub status_ids: Vec<String>,
    pub board: Vec<BoardColumn>,
}

impl BacklogColumn {
    #[must_use]
    pub fn destination(&self) -> Option<&BoardColumn> {
        self.board.first()
    }

    #[must_use]
    pub fn column_of(&self, status_id: &str) -> Option<&str> {
        let held = |column: &BoardColumn| column.status_ids.iter().any(|id| id == status_id);
        if self.status_ids.iter().any(|id| id == status_id) {
            return Some(BACKLOG);
        }
        self.board
            .iter()
            .find(|column| held(column))
            .map(|column| column.name.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Configured {
    pub generation: u64,
    pub backlog: Option<BacklogColumn>,
}

#[must_use]
pub fn backlog_column(configured: &[BoardColumn]) -> Option<BacklogColumn> {
    let column = configured.get(backlog_at(configured)?)?;
    Some(BacklogColumn {
        status_ids: column.status_ids.clone(),
        board: visible_columns(configured),
    })
}

#[must_use]
pub fn visible_columns(configured: &[BoardColumn]) -> Vec<BoardColumn> {
    let backlog = backlog_at(configured);
    configured
        .iter()
        .enumerate()
        .filter(|(at, _)| Some(*at) != backlog)
        .map(|(_, column)| column.clone())
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownSprint {
    pub id: u64,
    pub name: String,
    pub end: Option<String>,
}

impl ShownSprint {
    #[must_use]
    pub fn of(sprint: &Sprint) -> Self {
        Self {
            id: sprint.id,
            name: sprint.name.clone(),
            end: sprint.end_date.clone(),
        }
    }

    #[must_use]
    pub fn of_head(head: &SprintHead) -> Self {
        Self {
            id: head.id,
            name: head.name.clone(),
            end: head.end.clone(),
        }
    }

    #[must_use]
    pub fn ends(&self, now: i64) -> Option<String> {
        instant_day_text(self.end.as_deref()?, now, &Zone::default())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectReads {
    pub types: Option<Vec<IssueType>>,
    pub statuses: Option<StatusBook>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardHead {
    pub line: BoardLine,
    pub columns: Vec<BoardColumn>,
    pub sprint: Option<ShownSprint>,
}

#[derive(Debug, Clone)]
pub struct BoardCards {
    pub head: BoardHead,
    pub next: Option<BoardHead>,
    pub kept: KeptList<BoardQuery>,
}

impl BoardCards {
    #[must_use]
    pub fn columns(&self) -> Vec<(&BoardColumn, Vec<&IssueRow>)> {
        self.columns_moving(&[])
    }

    #[must_use]
    pub fn columns_moving<'a>(
        &'a self,
        moving: &[(&str, &'a CardMove)],
    ) -> Vec<(&'a BoardColumn, Vec<&'a IssueRow>)> {
        let mut columns: Vec<(&BoardColumn, Vec<&IssueRow>)> = self
            .head
            .columns
            .iter()
            .map(|column| (column, Vec::new()))
            .collect();
        for row in self.kept.shown.rows.rows() {
            if !self.head.line.kind.draws(row) {
                continue;
            }
            let to = moving
                .iter()
                .find(|(key, _)| *key == row.key)
                .map(|(_, moving)| &moving.to.name);
            let held = columns.iter_mut().find(|(column, _)| match to {
                Some(name) => column.name == *name,
                None => column.status_ids.contains(&row.fields.status.id),
            });
            if let Some((_, cards)) = held {
                cards.push(row);
            }
        }
        for &(key, moving) in moving {
            if self.row(key).is_some() {
                continue;
            }
            let held = columns
                .iter_mut()
                .find(|(column, _)| column.name == moving.to.name);
            if let Some((_, cards)) = held {
                cards.push(&moving.row);
            }
        }
        columns
    }

    #[must_use]
    pub fn row(&self, key: &str) -> Option<&IssueRow> {
        self.kept
            .shown
            .rows
            .rows()
            .iter()
            .find(|row| row.key == key)
    }

    #[must_use]
    pub fn card<'a>(&'a self, key: &str, moving: &[(&str, &'a CardMove)]) -> Option<&'a IssueRow> {
        self.columns_moving(moving)
            .into_iter()
            .flat_map(|(_, cards)| cards)
            .find(|row| row.key == key)
    }

    fn set_saved(&mut self, key: &str, patch: &RowPatch) {
        for list in self.kept.lists_mut() {
            list.rows.set_saved(key, patch);
        }
    }

    pub fn place(&mut self, key: &str, to: SectionKey, row: Option<&IssueRow>) {
        let Some(shown) = self.head.sprint.as_ref().map(|sprint| sprint.id) else {
            return;
        };
        if to != SectionKey::Sprint(shown) {
            self.kept.remove_row(key);
        } else if let Some(row) = row {
            self.kept.place_row(row, None);
        }
    }
}

#[derive(Debug, Clone)]
pub struct Placed {
    pub board: u64,
    pub key: String,
    pub to: SectionKey,
    pub row: Option<IssueRow>,
    pub after: u64,
}

#[derive(Debug, Clone)]
pub enum BoardResult {
    NoSprint(BoardLine),
    Cards(Box<BoardCards>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoardAnswer {
    NoBoard,
    NoSprint(BoardLine),
    Cards(BoardHead, Option<Box<BoardQuery>>),
}

impl BoardResult {
    #[must_use]
    pub fn line(&self) -> &BoardLine {
        match self {
            Self::NoSprint(line) => line,
            Self::Cards(cards) => &cards.head.line,
        }
    }

    #[must_use]
    pub fn sprint(&self) -> Option<&ShownSprint> {
        match self {
            Self::NoSprint(_) => None,
            Self::Cards(cards) => cards.head.sprint.as_ref(),
        }
    }

    pub fn set_saved(&mut self, key: &str, patch: &RowPatch) {
        if let Self::Cards(cards) = self {
            cards.set_saved(key, patch);
        }
    }

    pub fn place(&mut self, key: &str, to: SectionKey, row: Option<&IssueRow>) {
        if let Self::Cards(cards) = self {
            cards.place(key, to, row);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoardState {
    FirstLoad,
    Failed(String),
    Shown {
        refreshing: bool,
        failure: Option<String>,
    },
}

#[derive(Debug, Clone, Default)]
pub struct BoardMemory {
    pub list: Option<Vec<BoardLine>>,
    pub kept: HashMap<u64, BoardResult>,
    pub backlogs: HashMap<u64, BacklogResult>,
    pub collapsed: HashMap<u64, BTreeSet<SectionKey>>,
    pub configured: HashMap<u64, Configured>,
    pub statuses: Option<StatusBook>,
    pub types: Option<Vec<IssueType>>,
    pub placed: Vec<Placed>,
}

impl BoardMemory {
    pub fn hold(&mut self, reads: ProjectReads) {
        if let Some(types) = reads.types {
            self.types = Some(types);
        }
        if let Some(statuses) = reads.statuses {
            self.statuses = Some(statuses);
        }
    }

    pub fn configure(&mut self, board: u64, answer: Configured) -> bool {
        let newer = self
            .configured
            .get(&board)
            .is_none_or(|held| held.generation <= answer.generation);
        if newer {
            self.configured.insert(board, answer);
        }
        newer
    }

    #[must_use]
    pub fn no_board(&self) -> bool {
        self.list.as_ref().is_some_and(Vec::is_empty)
    }

    #[must_use]
    pub fn issue_row(&self, board: u64, key: &str) -> Option<&IssueRow> {
        self.backlogs
            .get(&board)
            .and_then(|held| held.listed(key))
            .or_else(|| match self.kept.get(&board)? {
                BoardResult::Cards(cards) => cards.row(key),
                BoardResult::NoSprint(_) => None,
            })
            .or_else(|| {
                self.placed
                    .iter()
                    .find(|placed| placed.board == board && placed.key == key)?
                    .row
                    .as_ref()
            })
    }

    #[must_use]
    pub fn backlog(&self, board: u64) -> Option<&BacklogResult> {
        self.backlogs.get(&board)
    }

    pub fn place(&mut self, placed: Placed) {
        let (board, key, to) = (placed.board, placed.key.as_str(), placed.to);
        if let Some(held) = self.backlogs.get_mut(&board) {
            held.place(key, to, placed.row.as_ref());
        }
        if let Some(result) = self.kept.get_mut(&board) {
            result.place(key, to, placed.row.as_ref());
        }
        self.placed
            .retain(|held| held.board != placed.board || held.key != placed.key);
        self.placed.push(placed);
    }

    pub fn past_cap<'a>(
        &'a self,
        board: u64,
        result: &'a BacklogResult,
        section: &'a Section,
    ) -> impl Iterator<Item = &'a str> {
        self.placed
            .iter()
            .filter(move |placed| {
                placed.board == board
                    && placed.to == section.key
                    && !section.kept.shown.is_whole()
                    && result.listed(&placed.key).is_none()
            })
            .map(|placed| placed.key.as_str())
    }

    pub fn placed_since(&self, board: u64, asked: u64) -> impl Iterator<Item = &Placed> {
        self.placed
            .iter()
            .filter(move |placed| placed.board == board && placed.after > asked)
    }

    pub fn set_saved(&mut self, key: &str, patch: &RowPatch) {
        for result in self.kept.values_mut() {
            result.set_saved(key, patch);
        }
        for held in self.backlogs.values_mut() {
            held.set_saved(key, patch);
        }
    }

    #[must_use]
    pub fn list(&self, board: u64, list: ListId) -> Option<&KeptList<BoardQuery>> {
        match list {
            ListId::Board => match self.kept.get(&board)? {
                BoardResult::Cards(cards) => Some(&cards.kept),
                BoardResult::NoSprint(_) => None,
            },
            ListId::Section(key) => self
                .backlogs
                .get(&board)?
                .sections()
                .iter()
                .find(|section| section.key == key)
                .map(|section| &section.kept),
            ListId::KanbanBacklog => match &self.backlogs.get(&board)?.lists {
                BacklogLists::Kanban(held) => Some(&held.kept),
                BacklogLists::Sections(_) => None,
            },
            ListId::Issues(_) | ListId::Epics(_) | ListId::Children | ListId::AddExisting => None,
        }
    }

    pub fn list_mut(&mut self, board: u64, list: ListId) -> Option<&mut KeptList<BoardQuery>> {
        match list {
            ListId::Board => match self.kept.get_mut(&board)? {
                BoardResult::Cards(cards) => Some(&mut cards.kept),
                BoardResult::NoSprint(_) => None,
            },
            ListId::Section(key) => match &mut self.backlogs.get_mut(&board)?.lists {
                BacklogLists::Sections(sections) => sections
                    .iter_mut()
                    .find(|section| section.key == key)
                    .map(|section| &mut section.kept),
                BacklogLists::Kanban(_) => None,
            },
            ListId::KanbanBacklog => match &mut self.backlogs.get_mut(&board)?.lists {
                BacklogLists::Kanban(held) => Some(&mut held.kept),
                BacklogLists::Sections(_) => None,
            },
            ListId::Issues(_) | ListId::Epics(_) | ListId::Children | ListId::AddExisting => None,
        }
    }

    #[must_use]
    pub fn lists_of(&self, board: u64) -> Vec<ListId> {
        let mut lists = Vec::new();
        if matches!(self.kept.get(&board), Some(BoardResult::Cards(_))) {
            lists.push(ListId::Board);
        }
        match self.backlogs.get(&board).map(|held| &held.lists) {
            Some(BacklogLists::Sections(sections)) => {
                lists.extend(sections.iter().map(|section| ListId::Section(section.key)));
            }
            Some(BacklogLists::Kanban(_)) => lists.push(ListId::KanbanBacklog),
            None => {}
        }
        lists
    }

    pub fn leave(&mut self, board: u64) -> Vec<ListId> {
        let mut stopped = Vec::new();
        if let Some(BoardResult::Cards(cards)) = self.kept.get_mut(&board) {
            if cards.kept.shown.loading() || cards.kept.restart.is_some() {
                stopped.push(ListId::Board);
            }
            if !cards.kept.leave() {
                self.kept.remove(&board);
            }
        }
        if let Some(held) = self.backlogs.get_mut(&board)
            && !held.leave(&mut stopped)
        {
            self.backlogs.remove(&board);
        }
        stopped
    }
}

#[derive(Debug, Default)]
pub struct BoardListing {
    pub lines: Vec<BoardLine>,
    read: u32,
}

impl BoardListing {
    #[must_use]
    pub fn next_start(&self) -> u32 {
        self.read
    }

    pub fn append(&mut self, page: &BoardsPage) -> bool {
        let count = u32::try_from(page.values.len()).unwrap_or(u32::MAX);
        self.read = self.read.saturating_add(count);
        let before = self.lines.len();
        for board in &page.values {
            if !self.lines.iter().any(|line| line.id == board.id) {
                self.lines.push(BoardLine::of(board));
            }
        }
        page.is_last != Some(true) && self.lines.len() > before
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Landing {
    pub follows: bool,
    pub current: bool,
}

pub fn landing(
    full: Option<u64>,
    loads: &mut HashMap<u64, u64>,
    shown: Option<&BoardLine>,
    board: Option<u64>,
    asked: u64,
) -> Option<Landing> {
    let follows = full == Some(asked);
    let current = match board {
        None if follows => true,
        Some(board) if loads.get(&board) == Some(&asked) => {
            loads.remove(&board);
            follows || shown.is_some_and(|line| line.id == board)
        }
        _ => return None,
    };
    Some(Landing { follows, current })
}

#[must_use]
pub fn chosen(list: &[BoardLine], choice: Option<u64>) -> Option<&BoardLine> {
    choice
        .and_then(|id| list.iter().find(|line| line.id == id))
        .or_else(|| list.first())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoardRead {
    Full { choice: Option<u64> },
    Board(BoardLine),
}

#[derive(Debug, Clone)]
pub struct BoardLoad {
    pub project: String,
    pub shown: Option<BoardLine>,
    pub state: BoardState,
    pub full: Option<u64>,
    pub pending_list: Option<Vec<BoardLine>>,
    pub loads: HashMap<u64, u64>,
    pub sprint: Option<ShownSprint>,
    pub picker: Option<u64>,
    pub unlisted: bool,
    pub tab: BoardTab,
    pub backlog: BacklogLoad,
}

impl BoardLoad {
    #[must_use]
    pub fn new(project: &str) -> Self {
        Self {
            project: project.to_owned(),
            shown: None,
            state: BoardState::FirstLoad,
            full: None,
            pending_list: None,
            loads: HashMap::new(),
            sprint: None,
            picker: None,
            unlisted: false,
            tab: BoardTab::default(),
            backlog: BacklogLoad::default(),
        }
    }

    #[must_use]
    pub fn shows_scrum(&self) -> bool {
        self.shown
            .as_ref()
            .is_some_and(|line| line.kind == BoardKind::Scrum)
    }

    #[must_use]
    pub fn hides_line(&self) -> bool {
        self.unlisted && self.tab == BoardTab::Board
    }

    pub fn settle_picker(&mut self, list: &[BoardLine]) {
        let Some(focused) = self.picker else {
            return;
        };
        if list.len() < 2 {
            self.picker = None;
        } else if !list.iter().any(|line| line.id == focused) {
            self.picker = self.shown.as_ref().map(|line| line.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use jira_api::{BoardIssueQuery, CardList, IssueType, SectionList, SectionQuery};

    use super::*;
    use crate::state::backlog::BacklogLists;
    use crate::state::card_move::Phase;
    use crate::state::paged_list::Reach;
    use crate::test_rows::{row_with, status};

    fn names(columns: &[BoardColumn]) -> Vec<&str> {
        columns.iter().map(|column| column.name.as_str()).collect()
    }

    fn row(key: &str, status_id: &str, level: Option<i32>) -> IssueRow {
        let mut row = row_with(key, key, "To Do");
        row.fields.status.id = status_id.to_owned();
        row.fields.issuetype = Some(IssueType {
            id: "10".to_owned(),
            name: "Type".to_owned(),
            hierarchy_level: level,
            subtask: level == Some(-1),
        });
        row
    }

    fn cards(kind: &str, columns: &[BoardColumn], rows: Vec<IssueRow>) -> BoardCards {
        let line = BoardLine::of(&Board {
            id: 1,
            name: "Board".to_owned(),
            kind: kind.to_owned(),
        });
        let columns = visible_columns(columns);
        let query = BoardQuery::Cards {
            query: BoardIssueQuery {
                clauses: Vec::new(),
                list: CardList::Board {
                    board_id: line.id,
                    sub_query: None,
                },
                status_ids: columns
                    .iter()
                    .flat_map(|column| column.status_ids.clone())
                    .collect(),
            },
            kind: line.kind,
            filter: crate::state::issue_filter::IssueFilter::default(),
        };
        let (mut kept, _) = KeptList::started_with(query, 1, Reach::Rows(1000));
        let _ = kept.page(1, None, Ok((rows, None)));
        BoardCards {
            head: BoardHead {
                line,
                columns,
                sprint: None,
            },
            next: None,
            kept,
        }
    }

    fn held(result: &BoardResult) -> &BoardCards {
        match result {
            BoardResult::Cards(cards) => cards,
            other @ BoardResult::NoSprint(_) => panic!("the result holds no cards: {other:?}"),
        }
    }

    fn drawn(cards: &BoardCards) -> Vec<(&str, Vec<&str>)> {
        cards
            .columns()
            .into_iter()
            .map(|(column, rows)| {
                let keys = rows.iter().map(|row| row.key.as_str()).collect();
                (column.name.as_str(), keys)
            })
            .collect()
    }

    #[test]
    fn the_backlog_column_is_the_first_column_named_exactly_backlog_with_its_statuses() {
        for (configured, held) in [
            (
                vec![
                    BoardColumn::new("To Do", &["1"]),
                    BoardColumn::new("Backlog", &["2", "3"]),
                    BoardColumn::new("Backlog", &["4"]),
                ],
                Some(vec!["2", "3"]),
            ),
            (vec![BoardColumn::new("Backlog", &[])], Some(vec![])),
            (
                vec![
                    BoardColumn::new("backlog", &["1"]),
                    BoardColumn::new("Backlog ", &["2"]),
                ],
                None,
            ),
            (vec![], None),
        ] {
            let found = backlog_column(&configured).map(|column| column.status_ids);

            let held = held.map(|ids: Vec<&str>| ids.into_iter().map(str::to_owned).collect());
            assert_eq!(found, held, "{configured:?}");
        }
    }

    #[test]
    fn the_destination_is_the_first_column_after_backlog_and_a_status_is_named_by_its_column() {
        let configured = vec![
            BoardColumn::new("Backlog", &["1"]),
            BoardColumn::new("To Do", &["2", "3"]),
            BoardColumn::new("Done", &["4"]),
        ];

        let held = backlog_column(&configured).unwrap();

        assert_eq!(
            held.destination().map(|column| column.name.as_str()),
            Some("To Do")
        );
        let named: Vec<_> = ["1", "3", "4", "9"]
            .into_iter()
            .map(|id| held.column_of(id))
            .collect();
        assert_eq!(named, [Some("Backlog"), Some("To Do"), Some("Done"), None]);
        let alone = backlog_column(&[BoardColumn::new("Backlog", &["1"])]).unwrap();
        assert_eq!(alone.destination(), None);
        let moved = backlog_column(&[
            BoardColumn::new("Selected", &["5"]),
            BoardColumn::new("Backlog", &["1"]),
        ])
        .unwrap();
        assert_eq!(
            moved.destination().map(|column| column.name.as_str()),
            Some("Selected")
        );
    }

    #[test]
    fn the_newest_configuration_of_a_board_is_the_one_kept() {
        let answer = |generation, held: bool| Configured {
            generation,
            backlog: held.then(|| BacklogColumn {
                status_ids: vec!["1".to_owned()],
                board: Vec::new(),
            }),
        };
        let mut memory = BoardMemory::default();

        assert!(memory.configure(2, answer(5, true)));
        assert!(!memory.configure(2, answer(3, false)));
        assert!(memory.configure(3, answer(1, false)));

        assert_eq!(memory.configured.get(&2), Some(&answer(5, true)));
        assert_eq!(memory.configured.get(&3), Some(&answer(1, false)));
        assert!(memory.configure(2, answer(5, false)));
        assert_eq!(memory.configured.get(&2), Some(&answer(5, false)));
    }

    #[test]
    fn only_the_first_column_named_exactly_backlog_is_hidden() {
        for (configured, visible) in [
            (
                vec![
                    BoardColumn::new("Backlog", &["1"]),
                    BoardColumn::new("To Do", &["2"]),
                ],
                vec!["To Do"],
            ),
            (
                vec![
                    BoardColumn::new("To Do", &["2"]),
                    BoardColumn::new("Backlog", &["1"]),
                ],
                vec!["To Do"],
            ),
            (
                vec![
                    BoardColumn::new("Backlog", &[]),
                    BoardColumn::new("Backlog", &["1"]),
                ],
                vec!["Backlog"],
            ),
            (
                vec![
                    BoardColumn::new("backlog", &["1"]),
                    BoardColumn::new("BACKLOG", &["2"]),
                ],
                vec!["backlog", "BACKLOG"],
            ),
            (
                vec![
                    BoardColumn::new("To Do", &[]),
                    BoardColumn::new("Done", &["3"]),
                ],
                vec!["To Do", "Done"],
            ),
            (vec![], vec![]),
        ] {
            assert_eq!(
                names(&visible_columns(&configured)),
                visible,
                "{configured:?}"
            );
        }
    }

    #[test]
    fn each_column_keeps_the_list_order_of_the_rows_whose_status_it_holds() {
        let held = cards(
            "kanban",
            &[
                BoardColumn::new("Backlog", &["0"]),
                BoardColumn::new("Active", &["1", "2"]),
                BoardColumn::new("Empty", &[]),
                BoardColumn::new("Done", &["3"]),
            ],
            vec![
                row("A-9", "2", Some(0)),
                row("A-1", "3", Some(0)),
                row("A-5", "1", Some(0)),
                row("A-2", "0", Some(0)),
                row("A-3", "9", Some(0)),
                row("A-4", "2", Some(0)),
            ],
        );

        assert_eq!(
            drawn(&held),
            [
                ("Active", vec!["A-9", "A-5", "A-4"]),
                ("Empty", vec![]),
                ("Done", vec!["A-1"]),
            ]
        );
        assert!(held.card("A-5", &[]).is_some());
        assert!(held.card("A-2", &[]).is_none());
        assert!(held.card("A-3", &[]).is_none());
    }

    #[test]
    fn a_status_two_columns_hold_draws_its_card_in_the_first_one_alone() {
        let held = cards(
            "kanban",
            &[
                BoardColumn::new("First", &["1"]),
                BoardColumn::new("Second", &["1"]),
            ],
            vec![row("A-1", "1", Some(0))],
        );

        assert_eq!(drawn(&held), [("First", vec!["A-1"]), ("Second", vec![])]);
    }

    #[test]
    fn only_a_simple_board_leaves_out_epics_and_subtasks() {
        for (kind, keys) in [
            ("simple", vec!["A-3", "A-4"]),
            ("kanban", vec!["A-1", "A-2", "A-3", "A-4"]),
            ("anything", vec!["A-1", "A-2", "A-3", "A-4"]),
        ] {
            let held = cards(
                kind,
                &[BoardColumn::new("To Do", &["1"])],
                vec![
                    row("A-1", "1", Some(1)),
                    row("A-2", "1", Some(-1)),
                    row("A-3", "1", Some(0)),
                    row("A-4", "1", None),
                ],
            );

            assert_eq!(drawn(&held), [("To Do", keys)], "{kind}");
        }
    }

    #[test]
    fn a_saved_status_moves_the_card_to_its_new_column_at_its_rank() {
        let mut result = BoardResult::Cards(Box::new(cards(
            "kanban",
            &[
                BoardColumn::new("To Do", &["1"]),
                BoardColumn::new("Done", &["3"]),
            ],
            vec![
                row("A-1", "3", Some(0)),
                row("A-2", "1", Some(0)),
                row("A-3", "3", Some(0)),
            ],
        )));
        let moved = |id: &str| RowPatch {
            status: Some(jira_api::Status {
                id: id.to_owned(),
                ..status("Moved")
            }),
            ..RowPatch::default()
        };

        result.set_saved("A-2", &moved("3"));
        assert_eq!(
            drawn(held(&result)),
            [("To Do", vec![]), ("Done", vec!["A-1", "A-2", "A-3"])]
        );

        result.set_saved("A-2", &moved("0"));
        assert_eq!(
            drawn(held(&result)),
            [("To Do", vec![]), ("Done", vec!["A-1", "A-3"])]
        );
    }

    fn page(ids: &[u64], is_last: Option<bool>) -> BoardsPage {
        BoardsPage {
            values: ids
                .iter()
                .map(|id| Board {
                    id: *id,
                    name: format!("Team {id}"),
                    kind: "kanban".to_owned(),
                })
                .collect(),
            is_last,
        }
    }

    #[test]
    fn the_board_list_reads_on_until_the_last_an_empty_or_a_repeated_page() {
        type Pages = &'static [(&'static [u64], Option<bool>)];
        let cases: [(Pages, &[u64], u32); 5] = [
            (&[(&[4], Some(true))], &[4], 1),
            (&[(&[4, 5], Some(false)), (&[6], Some(true))], &[4, 5, 6], 3),
            (&[(&[4, 5], None), (&[], None)], &[4, 5], 2),
            (
                &[(&[4, 5], Some(false)), (&[5, 4], Some(false))],
                &[4, 5],
                4,
            ),
            (
                &[(&[4, 5], None), (&[5, 6], None), (&[6], None)],
                &[4, 5, 6],
                5,
            ),
        ];
        for (pages, ids, read) in cases {
            let mut listing = BoardListing::default();

            let reads_on: Vec<bool> = pages
                .iter()
                .map(|(ids, is_last)| listing.append(&page(ids, *is_last)))
                .collect();

            let mut wanted = vec![true; pages.len() - 1];
            wanted.push(false);
            assert_eq!(reads_on, wanted, "{pages:?}");
            let held: Vec<u64> = listing.lines.iter().map(|line| line.id).collect();
            assert_eq!(held, ids, "{pages:?}");
            assert_eq!(listing.next_start(), read, "{pages:?}");
        }
    }

    fn listing(ids: &[u64]) -> Vec<BoardLine> {
        ids.iter()
            .map(|id| BoardLine {
                id: *id,
                name: format!("Team {id}"),
                kind: BoardKind::Kanban,
            })
            .collect()
    }

    #[test]
    fn a_full_load_draws_the_listed_choice_and_otherwise_the_first_board() {
        for (listed, choice, drawn) in [
            (&[4, 5, 6][..], None, Some(4)),
            (&[4, 5, 6], Some(4), Some(4)),
            (&[4, 5, 6], Some(6), Some(6)),
            (&[4, 5, 6], Some(999), Some(4)),
            (&[4, 5, 6], Some(1), Some(4)),
            (&[4], None, Some(4)),
            (&[4], Some(6), Some(4)),
            (&[], None, None),
            (&[], Some(4), None),
        ] {
            let list = listing(listed);

            let line = chosen(&list, choice).map(|line| line.id);

            assert_eq!(line, drawn, "{listed:?} {choice:?}");
        }
    }

    #[test]
    fn a_board_reports_scrum_only_as_scrum() {
        for (reported, kind) in [
            ("scrum", BoardKind::Scrum),
            ("simple", BoardKind::Simple),
            ("kanban", BoardKind::Kanban),
            ("", BoardKind::Kanban),
        ] {
            let board = Board {
                id: 1,
                name: "Board".to_owned(),
                kind: reported.to_owned(),
            };
            assert_eq!(BoardLine::of(&board).kind, kind, "{reported}");
        }
    }

    fn ending(end: Option<&str>) -> ShownSprint {
        ShownSprint {
            id: 14,
            name: "Sprint 14".to_owned(),
            end: end.map(str::to_owned),
        }
    }

    #[test]
    fn the_end_date_is_the_utc_day_with_the_year_only_outside_the_current_one() {
        let now = 1_795_867_200;
        for (end, ends) in [
            (Some("2026-11-28T12:00:00.000Z"), Some("Nov 28")),
            (Some("2026-12-01T12:00:00.000Z"), Some("Dec 1")),
            (Some("2027-12-11T12:00:00.000Z"), Some("Dec 11, 2027")),
            (Some("2025-12-11T12:00:00.000Z"), Some("Dec 11, 2025")),
            (Some("2026-11-28T23:30:00.000Z"), Some("Nov 28")),
            (Some("2026-11-28T22:00:00.000-0500"), Some("Nov 29")),
            (Some("2026-12-31T22:00:00.000-0500"), Some("Jan 1, 2027")),
            (Some("2026-01-02T12:00:00.000Z"), Some("Jan 2")),
            (Some(""), None),
            (Some("soon"), None),
            (None, None),
        ] {
            assert_eq!(ending(end).ends(now).as_deref(), ends, "{end:?}");
        }
    }

    fn sprint_board(rows: Vec<IssueRow>) -> BoardResult {
        let mut held = cards(
            "scrum",
            &[
                BoardColumn::new("To Do", &["1"]),
                BoardColumn::new("Done", &["3"]),
            ],
            rows,
        );
        held.head.sprint = Some(ending(None));
        BoardResult::Cards(Box::new(held))
    }

    fn placed(key: &str, to: SectionKey, after: u64) -> Placed {
        Placed {
            board: 1,
            key: key.to_owned(),
            to,
            row: Some(row(key, "1", Some(0))),
            after,
        }
    }

    #[test]
    fn a_card_placed_out_of_the_shown_sprint_leaves_and_one_placed_in_ends_its_column() {
        let mut result = sprint_board(vec![row("A-1", "1", Some(0)), row("A-2", "1", Some(0))]);

        for to in [SectionKey::Sprint(15), SectionKey::Backlog] {
            let moved = placed("A-1", to, 1);
            result.place(&moved.key, moved.to, moved.row.as_ref());
            assert_eq!(
                drawn(held(&result)),
                [("To Do", vec!["A-2"]), ("Done", vec![])],
                "{to:?}"
            );
        }
        let back = placed("A-1", SectionKey::Sprint(14), 2);
        for _ in 0..2 {
            result.place(&back.key, back.to, back.row.as_ref());
        }

        assert_eq!(
            drawn(held(&result)),
            [("To Do", vec!["A-2", "A-1"]), ("Done", vec![])]
        );
    }

    #[test]
    fn a_board_without_a_sprint_ignores_a_placement() {
        let mut result = BoardResult::Cards(Box::new(cards(
            "kanban",
            &[BoardColumn::new("To Do", &["1"])],
            vec![row("A-1", "1", Some(0))],
        )));

        result.place("A-1", SectionKey::Backlog, None);

        assert!(held(&result).card("A-1", &[]).is_some());
    }

    #[test]
    fn the_latest_placement_of_a_card_is_replayed_onto_a_load_asked_before_it() {
        let mut memory = BoardMemory::default();
        memory.place(placed("A-1", SectionKey::Backlog, 3));
        memory.place(placed("A-1", SectionKey::Sprint(15), 5));
        memory.place(Placed {
            board: 2,
            ..placed("A-1", SectionKey::Backlog, 6)
        });

        let since = |asked: u64| -> Vec<SectionKey> {
            memory.placed_since(1, asked).map(|held| held.to).collect()
        };

        assert_eq!(since(4), [SectionKey::Sprint(15)]);
        assert_eq!(since(5), []);
    }

    fn backlog_section(whole: bool) -> Section {
        let query = BoardQuery::Section {
            query: SectionQuery {
                clauses: Vec::new(),
                list: SectionList::Backlog(1),
                project_key: "A".to_owned(),
            },
            filter: crate::state::issue_filter::IssueFilter::default(),
        };
        let reach = Reach::Rows(1);
        let (mut kept, _) = KeptList::started_with(query, 1, reach);
        let next = (!whole).then(|| "more".to_owned());
        let _ = kept.page(1, None, Ok((vec![row("A-9", "1", Some(0))], next)));
        Section::new(SectionKey::Backlog, None, kept)
    }

    fn backlog_of_one(section: &Section) -> BacklogResult {
        BacklogResult {
            line: BoardLine {
                id: 1,
                name: String::new(),
                kind: BoardKind::Scrum,
            },
            active: None,
            lists: BacklogLists::Sections(vec![section.clone()]),
        }
    }

    #[test]
    fn an_open_section_names_only_the_rows_its_own_board_placed_there() {
        let mut memory = BoardMemory::default();
        memory.place(placed("A-1", SectionKey::Backlog, 3));
        memory.place(Placed {
            board: 2,
            ..placed("A-2", SectionKey::Backlog, 4)
        });
        let section = backlog_section(false);
        let result = backlog_of_one(&section);

        assert_eq!(
            memory.past_cap(1, &result, &section).collect::<Vec<_>>(),
            ["A-1"]
        );
    }

    #[test]
    fn a_whole_section_names_no_placed_row_because_the_read_already_holds_every_one() {
        let mut memory = BoardMemory::default();
        memory.place(placed("A-1", SectionKey::Backlog, 3));
        let section = backlog_section(true);
        let result = backlog_of_one(&section);

        assert_eq!(
            memory.past_cap(1, &result, &section).collect::<Vec<_>>(),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn a_moving_card_is_drawn_in_its_destination_in_list_order_and_last_when_the_list_lacks_it() {
        let columns = [
            BoardColumn::new("To Do", &["1"]),
            BoardColumn::new("Done", &["2"]),
        ];
        let held = cards(
            "kanban",
            &columns,
            vec![
                row("A-1", "2", None),
                row("A-2", "1", None),
                row("A-3", "2", None),
            ],
        );
        let moving = |to: usize, key: &str| CardMove {
            project: "A".to_owned(),
            board: 1,
            to: columns[to].clone(),
            phase: Phase::Reading,
            row: row(key, "1", None),
            run: None,
        };
        let (there, gone) = (moving(1, "A-2"), moving(1, "A-9"));

        let moved = held.columns_moving(&[("A-9", &gone), ("A-2", &there)]);

        let keys: Vec<Vec<&str>> = moved
            .iter()
            .map(|(_, rows)| rows.iter().map(|row| row.key.as_str()).collect())
            .collect();
        assert_eq!(keys, [vec![], vec!["A-1", "A-2", "A-3", "A-9"]]);
        assert_eq!(
            held.row("A-2").map(|row| row.fields.status.id.as_str()),
            Some("1")
        );
        assert_eq!(held.row("A-9"), None);
        assert_eq!(
            drawn(&held),
            [("To Do", vec!["A-2"]), ("Done", vec!["A-1", "A-3"])]
        );
    }
}
