use jira_api::IssueRow;

use crate::snapshot::SectionKey;
use crate::state::backlog::Destination;

#[derive(Debug, Clone)]
pub struct BacklogMove {
    pub project: String,
    pub board: Option<u64>,
    pub from: SectionKey,
    pub to: Destination,
    pub former: String,
    pub row: Option<IssueRow>,
    pub field: Option<String>,
    pub started: u64,
}
