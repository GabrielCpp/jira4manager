use async_trait::async_trait;

use crate::error::JiraError;
use crate::model::{
    IssueDetail, IssueStatus, IssueType, Myself, ProjectPage, SearchPage, Transition,
};

pub const PAGE_SIZE: u32 = 100;

pub const ROW_FIELDS: [&str; 8] = [
    "summary",
    "status",
    "issuetype",
    "priority",
    "assignee",
    "parent",
    "labels",
    "updated",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenIssuesQuery {
    pub project_key: String,
    pub type_ids: Vec<String>,
}

impl OpenIssuesQuery {
    #[must_use]
    pub fn jql(&self) -> String {
        format!(
            "project = {} AND issuetype in ({}) AND statusCategory != Done ORDER BY priority DESC, updated DESC",
            self.project_key,
            self.type_ids.join(", ")
        )
    }
}

#[async_trait]
pub trait JiraApi: Send + Sync {
    async fn myself(&self) -> Result<Myself, JiraError>;
    async fn projects_page(&self, start_at: u32) -> Result<ProjectPage, JiraError>;
    async fn creatable_types(&self, project_key: &str) -> Result<Vec<IssueType>, JiraError>;
    async fn search_page(
        &self,
        query: &OpenIssuesQuery,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError>;
    async fn read_issue(&self, key: &str) -> Result<IssueDetail, JiraError>;
    async fn read_status(&self, key: &str) -> Result<IssueStatus, JiraError>;
    async fn transitions(&self, key: &str) -> Result<Vec<Transition>, JiraError>;
    async fn run_transition(&self, key: &str, transition_id: &str) -> Result<(), JiraError>;
}
