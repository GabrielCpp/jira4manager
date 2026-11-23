use jira_api::IssueRow;

#[derive(Debug, Clone)]
pub enum IssuesState {
    Loading,
    Rows { rows: Vec<IssueRow>, more: bool },
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct IssuesLoad {
    pub project: String,
    pub generation: u64,
    pub state: IssuesState,
}
