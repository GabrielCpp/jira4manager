use jira_api::{Board, BoardColumn, IssueRow};

use crate::state::filters::EPIC_LEVEL;
use crate::state::issues::{IssueList, RowPatch};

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
pub fn visible_columns(configured: &[BoardColumn]) -> Vec<BoardColumn> {
    let backlog = configured.iter().position(|column| column.name == BACKLOG);
    configured
        .iter()
        .enumerate()
        .filter(|(at, _)| Some(*at) != backlog)
        .map(|(_, column)| column.clone())
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardCards {
    pub line: BoardLine,
    pub columns: Vec<BoardColumn>,
    pub list: IssueList,
    pub capped: bool,
}

impl BoardCards {
    #[must_use]
    pub fn columns(&self) -> Vec<(&BoardColumn, Vec<&IssueRow>)> {
        let mut columns: Vec<(&BoardColumn, Vec<&IssueRow>)> = self
            .columns
            .iter()
            .map(|column| (column, Vec::new()))
            .collect();
        for row in self.list.rows() {
            if !self.line.kind.draws(row) {
                continue;
            }
            let held = columns
                .iter_mut()
                .find(|(column, _)| column.status_ids.contains(&row.fields.status.id));
            if let Some((_, cards)) = held {
                cards.push(row);
            }
        }
        columns
    }

    #[must_use]
    pub fn card(&self, key: &str) -> Option<&IssueRow> {
        self.columns()
            .into_iter()
            .flat_map(|(_, cards)| cards)
            .find(|row| row.key == key)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoardResult {
    NoBoard,
    Scrum(BoardLine),
    Cards(BoardCards),
}

impl BoardResult {
    #[must_use]
    pub fn line(&self) -> Option<&BoardLine> {
        match self {
            Self::NoBoard => None,
            Self::Scrum(line) => Some(line),
            Self::Cards(cards) => Some(&cards.line),
        }
    }

    pub fn set_saved(&mut self, key: &str, patch: &RowPatch) {
        if let Self::Cards(cards) = self {
            cards.list.set_saved(key, patch);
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

#[derive(Debug, Clone)]
pub struct BoardLoad {
    pub project: String,
    pub generation: u64,
    pub listed: Option<BoardLine>,
    pub state: BoardState,
}

#[cfg(test)]
mod tests {
    use jira_api::IssueType;

    use super::*;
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
        let mut list = IssueList::default();
        let _ = list.append_rows(rows, None::<()>, 0);
        BoardCards {
            line: BoardLine {
                id: 1,
                name: "Board".to_owned(),
                kind: BoardKind::parse(kind).unwrap(),
            },
            columns: visible_columns(columns),
            list,
            capped: false,
        }
    }

    fn held(result: &BoardResult) -> &BoardCards {
        match result {
            BoardResult::Cards(cards) => cards,
            other => panic!("the result holds no cards: {other:?}"),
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
        assert!(held.card("A-5").is_some());
        assert!(held.card("A-2").is_none());
        assert!(held.card("A-3").is_none());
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
        let mut result = BoardResult::Cards(cards(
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
        ));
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
}
