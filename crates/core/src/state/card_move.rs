use std::collections::VecDeque;

use jira_api::{BoardColumn, IssueRow, JiraError};

pub const MOVE_WINDOW: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Queued,
    Reading,
    Writing,
    Confirming,
}

#[derive(Debug, Clone)]
pub struct CardMove {
    pub project: String,
    pub board: u64,
    pub to: BoardColumn,
    pub phase: Phase,
    pub row: IssueRow,
    pub run: Option<u64>,
}

#[derive(Debug, Clone)]
pub enum MoveEnd {
    Confirmed { column: String },
    Unreachable { from: String, to: String },
    Screen { status: String, fields: Vec<String> },
    Failed(JiraError),
    Unread(JiraError),
}

impl MoveEnd {
    #[must_use]
    pub fn is_screen(&self) -> bool {
        matches!(self, Self::Screen { .. })
    }

    #[must_use]
    pub fn is_confirmed(&self) -> bool {
        matches!(self, Self::Confirmed { .. })
    }
}

#[derive(Debug)]
pub struct BoardMoveRun {
    pub project: String,
    pub board: u64,
    pub to: BoardColumn,
    keys: Vec<String>,
    waiting: VecDeque<String>,
    ends: Vec<(String, MoveEnd)>,
}

impl BoardMoveRun {
    #[must_use]
    pub fn new(project: &str, board: u64, to: BoardColumn, keys: Vec<String>) -> Self {
        let waiting = keys.iter().skip(MOVE_WINDOW).cloned().collect();
        Self {
            project: project.to_owned(),
            board,
            to,
            keys,
            waiting,
            ends: Vec::new(),
        }
    }

    #[must_use]
    pub fn first_window(&self) -> Vec<String> {
        self.keys.iter().take(MOVE_WINDOW).cloned().collect()
    }

    pub fn record(&mut self, key: &str, end: MoveEnd) {
        if self.keys.iter().any(|held| held == key)
            && !self.ends.iter().any(|(held, _)| held == key)
        {
            self.ends.push((key.to_owned(), end));
        }
    }

    pub fn next_waiting(&mut self) -> Option<String> {
        self.waiting.pop_front()
    }

    #[must_use]
    pub fn resolved(&self) -> bool {
        self.ends.len() == self.keys.len()
    }

    #[must_use]
    pub fn confirmed(&self) -> usize {
        self.ends
            .iter()
            .filter(|(_, end)| end.is_confirmed())
            .count()
    }

    #[must_use]
    pub fn total(&self) -> usize {
        self.keys.len()
    }

    #[must_use]
    pub fn failures(&self) -> Vec<(&str, &MoveEnd)> {
        self.keys
            .iter()
            .filter_map(|key| {
                let (_, end) = self.ends.iter().find(|(held, _)| held == key)?;
                (!end.is_confirmed()).then_some((key.as_str(), end))
            })
            .collect()
    }

    #[must_use]
    pub fn confirmed_column(&self) -> Option<&str> {
        self.ends.iter().find_map(|(_, end)| match end {
            MoveEnd::Confirmed { column } => Some(column.as_str()),
            _ => None,
        })
    }

    #[must_use]
    pub fn confirmed_keys(&self) -> Vec<&str> {
        self.keys
            .iter()
            .filter(|key| {
                self.ends
                    .iter()
                    .any(|(held, end)| held == *key && end.is_confirmed())
            })
            .map(String::as_str)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use jira_api::BoardColumn;

    use super::*;

    fn run(count: usize) -> BoardMoveRun {
        let keys = (1..=count).map(|at| format!("A-{at}")).collect();
        BoardMoveRun::new("A", 1, BoardColumn::new("To Do", &["2"]), keys)
    }

    fn confirmed(column: &str) -> MoveEnd {
        MoveEnd::Confirmed {
            column: column.to_owned(),
        }
    }

    #[test]
    fn a_run_starts_four_issues_and_holds_the_rest_in_drawn_order() {
        let mut held = run(6);

        assert_eq!(held.first_window(), ["A-1", "A-2", "A-3", "A-4"]);
        assert_eq!(held.next_waiting().as_deref(), Some("A-5"));
        assert_eq!(held.next_waiting().as_deref(), Some("A-6"));
        assert_eq!(held.next_waiting(), None);
        assert_eq!(run(2).first_window(), ["A-1", "A-2"]);
    }

    #[test]
    fn a_run_is_resolved_only_when_every_key_has_one_end_and_keeps_the_first_end() {
        let mut held = run(2);

        held.record("A-2", confirmed("To Do"));
        held.record("A-2", MoveEnd::Failed(JiraError::Unreachable));
        held.record("B-9", confirmed("To Do"));
        assert!(!held.resolved());
        held.record("A-1", MoveEnd::Unread(JiraError::Unreachable));

        assert!(held.resolved());
        assert_eq!(held.confirmed(), 1);
        assert_eq!(held.confirmed_keys(), ["A-2"]);
        assert_eq!(held.confirmed_column(), Some("To Do"));
    }

    #[test]
    fn the_failures_come_in_drawn_order_whatever_order_they_ended_in() {
        let mut held = run(3);

        held.record("A-3", MoveEnd::Failed(JiraError::Unreachable));
        held.record("A-2", confirmed("To Do"));
        held.record(
            "A-1",
            MoveEnd::Screen {
                status: "Done".to_owned(),
                fields: vec!["Resolution".to_owned()],
            },
        );

        let keys: Vec<&str> = held.failures().into_iter().map(|(key, _)| key).collect();
        assert_eq!(keys, ["A-1", "A-3"]);
        assert_eq!(held.total(), 3);
    }
}
