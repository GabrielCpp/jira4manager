use jira_api::{BoardColumn, IssueRow};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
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
}
