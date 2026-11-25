use async_trait::async_trait;

use crate::error::JiraError;
use crate::model::{
    Board, CreateField, Created, IssueContent, IssueDetail, IssueEdit, IssueStatus, IssueSummary,
    IssueType, Myself, NewIssue, Person, ProjectPage, SearchPage, SprintPage, Transition,
    TypeStatuses,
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

pub const EPIC_FIELDS: [&str; 2] = ["summary", "status"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignableIn<'a> {
    Project(&'a str),
    Issue(&'a str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    Open,
    DoneRecent,
    Epics,
    OpenEpics,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueQuery {
    pub project_key: String,
    pub type_ids: Vec<String>,
    pub scope: Scope,
}

impl IssueQuery {
    #[must_use]
    pub fn new(project_key: &str, type_ids: &[String], scope: Scope) -> Self {
        Self {
            project_key: project_key.to_owned(),
            type_ids: type_ids.to_vec(),
            scope,
        }
    }

    #[must_use]
    pub fn jql(&self) -> String {
        let head = if self.type_ids.is_empty() {
            format!("project = {}", self.project_key)
        } else {
            format!(
                "project = {} AND issuetype in ({})",
                self.project_key,
                self.type_ids.join(", ")
            )
        };
        match self.scope {
            Scope::Open => {
                format!("{head} AND statusCategory != Done ORDER BY priority DESC, updated DESC")
            }
            Scope::DoneRecent => format!(
                "{head} AND statusCategory = Done AND updated >= -30d ORDER BY priority DESC, updated DESC"
            ),
            Scope::Epics => format!("{head} ORDER BY updated DESC"),
            Scope::OpenEpics => format!("{head} AND statusCategory != Done ORDER BY key ASC"),
        }
    }

    #[must_use]
    pub fn fields(&self) -> &'static [&'static str] {
        match self.scope {
            Scope::Open | Scope::DoneRecent => &ROW_FIELDS,
            Scope::Epics | Scope::OpenEpics => &EPIC_FIELDS,
        }
    }
}

#[async_trait]
pub trait JiraApi: Send + Sync {
    async fn myself(&self) -> Result<Myself, JiraError>;
    async fn projects_page(&self, start_at: u32) -> Result<ProjectPage, JiraError>;
    async fn creatable_types(&self, project_key: &str) -> Result<Vec<IssueType>, JiraError>;
    async fn project_statuses(&self, project_key: &str) -> Result<Vec<TypeStatuses>, JiraError>;
    async fn create_fields(
        &self,
        project_key: &str,
        type_id: &str,
    ) -> Result<Vec<CreateField>, JiraError>;
    async fn project_boards(&self, project_key: &str) -> Result<Vec<Board>, JiraError>;
    async fn assignable_people(
        &self,
        scope: AssignableIn<'_>,
        query: Option<&str>,
    ) -> Result<Vec<Person>, JiraError>;
    async fn find_people(&self, query: &str) -> Result<Vec<Person>, JiraError>;
    async fn labels(&self, prefix: Option<&str>) -> Result<Vec<String>, JiraError>;
    async fn board_sprints(&self, board_id: u64, start_at: u32) -> Result<SprintPage, JiraError>;
    async fn move_to_sprint(&self, sprint_id: u64, keys: &[String]) -> Result<(), JiraError>;
    async fn move_to_backlog(&self, keys: &[String]) -> Result<(), JiraError>;
    async fn create_issue(&self, issue: &NewIssue) -> Result<Created, JiraError>;
    async fn search_page(
        &self,
        query: &IssueQuery,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError>;
    async fn read_issue(&self, key: &str) -> Result<IssueDetail, JiraError>;
    async fn read_status(&self, key: &str) -> Result<IssueStatus, JiraError>;
    async fn transitions(&self, key: &str) -> Result<Vec<Transition>, JiraError>;
    async fn run_transition(&self, key: &str, transition_id: &str) -> Result<(), JiraError>;
    async fn edit_issue(&self, key: &str, edit: &IssueEdit) -> Result<(), JiraError>;
    async fn read_summary(&self, key: &str) -> Result<IssueSummary, JiraError>;
    async fn read_content(&self, key: &str, field_id: &str) -> Result<IssueContent, JiraError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(scope: Scope) -> IssueQuery {
        IssueQuery::new("CASE", &["10100".to_owned(), "10101".to_owned()], scope)
    }

    #[test]
    fn the_open_search_asks_for_open_standard_issues_by_priority_then_change() {
        assert_eq!(
            query(Scope::Open).jql(),
            "project = CASE AND issuetype in (10100, 10101) AND statusCategory != Done ORDER BY priority DESC, updated DESC"
        );
    }

    #[test]
    fn the_done_search_is_the_open_one_over_the_last_thirty_days_of_done() {
        assert_eq!(
            query(Scope::DoneRecent).jql(),
            "project = CASE AND issuetype in (10100, 10101) AND statusCategory = Done AND updated >= -30d ORDER BY priority DESC, updated DESC"
        );
    }

    #[test]
    fn the_open_epics_search_leaves_out_done_and_orders_by_key() {
        assert_eq!(
            query(Scope::OpenEpics).jql(),
            "project = CASE AND issuetype in (10100, 10101) AND statusCategory != Done ORDER BY key ASC"
        );
        assert_eq!(query(Scope::OpenEpics).fields(), &EPIC_FIELDS);
    }

    #[test]
    fn a_search_with_no_type_id_leaves_out_the_type_clause() {
        let none = IssueQuery::new("CASE", &[], Scope::Open);

        assert_eq!(
            none.jql(),
            "project = CASE AND statusCategory != Done ORDER BY priority DESC, updated DESC"
        );
        assert!(!none.jql().contains("standardIssueTypes"));
    }

    #[test]
    fn the_epic_search_has_no_category_clause_and_asks_for_the_chip_fields() {
        let epics = query(Scope::Epics);
        assert_eq!(
            epics.jql(),
            "project = CASE AND issuetype in (10100, 10101) ORDER BY updated DESC"
        );
        assert_eq!(epics.fields(), ["summary", "status"]);
        assert_eq!(query(Scope::Open).fields(), ROW_FIELDS);
        assert_eq!(query(Scope::DoneRecent).fields(), ROW_FIELDS);
    }
}
