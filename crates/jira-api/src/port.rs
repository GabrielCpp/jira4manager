use async_trait::async_trait;

use crate::error::JiraError;
use crate::model::{
    BoardConfiguration, BoardsPage, CommentPage, CreateField, Created, IssueContent, IssueDetail,
    IssueEdit, IssueRow, IssueStatus, IssueSummary, IssueType, LabelPage, Myself, NewIssue, Person,
    PriorityPage, ProjectPage, SearchPage, SprintPage, Transition, TypeStatuses,
};

pub const PAGE_SIZE: u32 = 100;
pub const GO_TO_ISSUE_LIMIT: u32 = 20;
pub const LABEL_PAGE_SIZE: u32 = 1000;
pub const PRIORITY_PAGE_SIZE: u32 = 50;
pub const MOVE_LIMIT: usize = 50;

fn sprint_issue_path(sprint_id: u64) -> String {
    format!("/rest/software/1.0/sprint/{sprint_id}/issue")
}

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

pub const LOOKUP_FIELDS: [&str; 9] = [
    "summary",
    "status",
    "issuetype",
    "priority",
    "assignee",
    "parent",
    "labels",
    "updated",
    "project",
];

pub const EPIC_FIELDS: [&str; 2] = ["summary", "status"];

pub const EPIC_ROW_FIELDS: [&str; 4] = ["summary", "status", "assignee", "updated"];

pub const PROGRESS_FIELDS: [&str; 2] = ["status", "parent"];

pub const CHILD_FIELDS: [&str; 4] = ["summary", "status", "issuetype", "assignee"];

pub const CANDIDATE_FIELDS: [&str; 6] = [
    "summary",
    "status",
    "issuetype",
    "assignee",
    "parent",
    "labels",
];

pub const MEMBERSHIP_FIELDS: [&str; 3] = ["parent", "status", "updated"];

pub const CARD_FIELDS: [&str; 7] = [
    "summary",
    "status",
    "issuetype",
    "priority",
    "assignee",
    "parent",
    "labels",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardList {
    Board {
        board_id: u64,
        sub_query: Option<String>,
    },
    Sprint {
        sprint_id: u64,
        project_key: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardIssueQuery {
    pub list: CardList,
    pub status_ids: Vec<String>,
    pub clauses: Vec<String>,
}

fn and_all(head: String, clauses: &[String]) -> String {
    clauses
        .iter()
        .fold(head, |text, clause| format!("{text} AND {clause}"))
}

impl BoardIssueQuery {
    #[must_use]
    pub fn with_clauses(mut self, clauses: Vec<String>) -> Self {
        self.clauses = clauses;
        self
    }

    #[must_use]
    pub fn path(&self) -> String {
        match &self.list {
            CardList::Board { board_id, .. } => {
                format!("/rest/software/1.0/board/{board_id}/issue")
            }
            CardList::Sprint { sprint_id, .. } => sprint_issue_path(*sprint_id),
        }
    }

    #[must_use]
    pub fn jql(&self) -> String {
        let statuses = format!("status in ({})", self.status_ids.join(", "));
        let head = match &self.list {
            CardList::Board { sub_query, .. } => {
                match sub_query
                    .as_deref()
                    .map(str::trim)
                    .filter(|sub| !sub.is_empty())
                {
                    Some(sub) => format!("{statuses} AND ({sub})"),
                    None => statuses,
                }
            }
            CardList::Sprint { project_key, .. } => {
                format!("project = {project_key} AND {statuses}")
            }
        };
        and_all(head, &self.clauses)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionList {
    Sprint(u64),
    Backlog(u64),
    Kanban(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionQuery {
    pub list: SectionList,
    pub project_key: String,
    pub clauses: Vec<String>,
}

impl SectionQuery {
    #[must_use]
    pub fn with_clauses(mut self, clauses: Vec<String>) -> Self {
        self.clauses = clauses;
        self
    }

    #[must_use]
    pub fn path(&self) -> String {
        match self.list {
            SectionList::Sprint(sprint_id) => sprint_issue_path(sprint_id),
            SectionList::Backlog(board_id) | SectionList::Kanban(board_id) => {
                format!("/rest/software/1.0/board/{board_id}/backlog")
            }
        }
    }

    #[must_use]
    pub fn jql(&self) -> Option<String> {
        match self.list {
            SectionList::Sprint(_) | SectionList::Backlog(_) => Some(and_all(
                format!("project = {}", self.project_key),
                &self.clauses,
            )),
            SectionList::Kanban(_) if self.clauses.is_empty() => None,
            SectionList::Kanban(_) => Some(self.clauses.join(" AND ")),
        }
    }

    #[must_use]
    pub fn fields(&self) -> &'static [&'static str] {
        &ROW_FIELDS
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BacklogSearch {
    pub jql: String,
    saved: String,
    status_ids: Vec<String>,
}

impl BacklogSearch {
    #[must_use]
    pub fn new(filter_jql: &str, status_ids: &[String]) -> Self {
        let saved = without_order(filter_jql).to_owned();
        let mut search = Self {
            jql: String::new(),
            saved,
            status_ids: status_ids.to_vec(),
        };
        search.jql = search.render(&[]);
        search
    }

    #[must_use]
    pub fn with_clauses(mut self, clauses: &[String]) -> Self {
        self.jql = self.render(clauses);
        self
    }

    fn render(&self, clauses: &[String]) -> String {
        let statuses = format!("status in ({})", self.status_ids.join(", "));
        let head = if self.saved.is_empty() {
            statuses
        } else {
            format!("({}) AND {statuses}", self.saved)
        };
        format!("{} ORDER BY Rank ASC", and_all(head, clauses))
    }

    #[must_use]
    pub fn fields(&self) -> &'static [&'static str] {
        &ROW_FIELDS
    }
}

fn without_order(jql: &str) -> &str {
    let mut quote = None;
    let mut escaped = false;
    for (at, found) in jql.char_indices() {
        match quote {
            Some(_) if escaped => escaped = false,
            Some(_) if found == '\\' => escaped = true,
            Some(open) if found == open => quote = None,
            None if found == '"' || found == '\'' => quote = Some(found),
            None if starts_order_by(jql, at) => return jql[..at].trim(),
            Some(_) | None => {}
        }
    }
    jql.trim()
}

fn starts_order_by(jql: &str, at: usize) -> bool {
    let joined = jql[..at]
        .chars()
        .next_back()
        .is_some_and(|before| before.is_alphanumeric() || before == '_');
    let mut words = jql[at..].split_whitespace();
    !joined
        && words
            .next()
            .is_some_and(|word| word.eq_ignore_ascii_case("order"))
        && words
            .next()
            .is_some_and(|word| word.eq_ignore_ascii_case("by"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SprintStates {
    Active,
    ActiveAndFuture,
}

impl SprintStates {
    #[must_use]
    pub fn query(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::ActiveAndFuture => "active,future",
        }
    }
}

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
    DoneEpics,
    OpenEpicRows,
    DoneEpicRows,
    Progress,
    Children,
    Candidates,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PortScope {
    Epics,
    OpenEpics,
    DoneEpics,
    OpenEpicRows,
    DoneEpicRows,
    Progress,
    Children,
    Candidates,
}

impl From<PortScope> for Scope {
    fn from(scope: PortScope) -> Self {
        match scope {
            PortScope::Epics => Self::Epics,
            PortScope::OpenEpics => Self::OpenEpics,
            PortScope::DoneEpics => Self::DoneEpics,
            PortScope::OpenEpicRows => Self::OpenEpicRows,
            PortScope::DoneEpicRows => Self::DoneEpicRows,
            PortScope::Progress => Self::Progress,
            PortScope::Children => Self::Children,
            PortScope::Candidates => Self::Candidates,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ListScope {
    Open,
    DoneRecent,
}

impl From<ListScope> for Scope {
    fn from(scope: ListScope) -> Self {
        match scope {
            ListScope::Open => Self::Open,
            ListScope::DoneRecent => Self::DoneRecent,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Text {
    Port(PortScope),
    Rendered(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueQuery {
    pub project_key: String,
    pub type_ids: Vec<String>,
    pub parents: Vec<String>,
    pub scope: Scope,
    pub clauses: Vec<String>,
    text: Text,
}

impl IssueQuery {
    #[must_use]
    pub fn new(project_key: &str, type_ids: &[String], scope: PortScope) -> Self {
        Self {
            project_key: project_key.to_owned(),
            type_ids: type_ids.to_vec(),
            parents: Vec::new(),
            scope: scope.into(),
            clauses: Vec::new(),
            text: Text::Port(scope),
        }
    }

    #[must_use]
    pub fn rendered(project_key: &str, type_ids: &[String], scope: ListScope, jql: String) -> Self {
        Self {
            project_key: project_key.to_owned(),
            type_ids: type_ids.to_vec(),
            parents: Vec::new(),
            scope: scope.into(),
            clauses: Vec::new(),
            text: Text::Rendered(jql),
        }
    }

    #[must_use]
    pub fn with_clauses(mut self, clauses: Vec<String>) -> Self {
        self.clauses = clauses;
        self
    }

    #[must_use]
    pub fn under(project_key: &str, parents: &[String], scope: PortScope) -> Self {
        Self {
            parents: parents.to_vec(),
            ..Self::new(project_key, &[], scope)
        }
    }

    fn parent_clause(&self) -> String {
        match self.parents.as_slice() {
            [only] => format!("parent = {only}"),
            many => format!("parent in ({})", many.join(", ")),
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
        let scope = match &self.text {
            Text::Rendered(jql) => return jql.clone(),
            Text::Port(scope) => scope,
        };
        let head = and_all(head, &self.clauses);
        match scope {
            PortScope::Epics => format!("{head} ORDER BY updated DESC"),
            PortScope::OpenEpics | PortScope::Candidates => {
                format!("{head} AND statusCategory != Done ORDER BY key ASC")
            }
            PortScope::DoneEpics => {
                format!("{head} AND statusCategory = Done ORDER BY key ASC")
            }
            PortScope::OpenEpicRows => {
                format!("{head} AND statusCategory != Done ORDER BY updated DESC")
            }
            PortScope::DoneEpicRows => {
                format!("{head} AND statusCategory = Done ORDER BY updated DESC")
            }
            PortScope::Progress => {
                format!("{head} AND {} ORDER BY updated DESC", self.parent_clause())
            }
            PortScope::Children => {
                format!("{head} AND {} ORDER BY status ASC", self.parent_clause())
            }
        }
    }

    #[must_use]
    pub fn fields(&self) -> &'static [&'static str] {
        match self.scope {
            Scope::Open | Scope::DoneRecent => &ROW_FIELDS,
            Scope::Epics | Scope::OpenEpics | Scope::DoneEpics => &EPIC_FIELDS,
            Scope::OpenEpicRows | Scope::DoneEpicRows => &EPIC_ROW_FIELDS,
            Scope::Progress => &PROGRESS_FIELDS,
            Scope::Children => &CHILD_FIELDS,
            Scope::Candidates => &CANDIDATE_FIELDS,
        }
    }
}

#[async_trait]
pub trait JiraApi: Send + Sync {
    async fn myself(&self) -> Result<Myself, JiraError>;
    async fn projects_page(&self, start_at: u32) -> Result<ProjectPage, JiraError>;
    async fn creatable_types(&self, project_key: &str) -> Result<Vec<IssueType>, JiraError>;
    async fn project_statuses(&self, project_key: &str) -> Result<Vec<TypeStatuses>, JiraError>;
    async fn project_issue_types(&self, project_id: &str) -> Result<Vec<IssueType>, JiraError>;
    async fn create_fields(
        &self,
        project_key: &str,
        type_id: &str,
    ) -> Result<Vec<CreateField>, JiraError>;
    async fn project_boards(
        &self,
        project_key: &str,
        start_at: u32,
    ) -> Result<BoardsPage, JiraError>;
    async fn assignable_people(
        &self,
        scope: AssignableIn<'_>,
        query: Option<&str>,
        start_at: u32,
    ) -> Result<Vec<Person>, JiraError>;
    async fn find_people(&self, query: &str) -> Result<Vec<Person>, JiraError>;
    async fn labels_page(&self, start_at: u32) -> Result<LabelPage, JiraError>;
    async fn priorities_page(&self, start_at: u32) -> Result<PriorityPage, JiraError>;
    async fn board_sprints(
        &self,
        board_id: u64,
        states: SprintStates,
        start_at: u32,
    ) -> Result<SprintPage, JiraError>;
    async fn board_configuration(&self, board_id: u64) -> Result<BoardConfiguration, JiraError>;
    async fn board_issues_page(
        &self,
        query: &BoardIssueQuery,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError>;
    async fn section_page(
        &self,
        query: &SectionQuery,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError>;
    async fn filter_jql(&self, filter_id: &str) -> Result<String, JiraError>;
    async fn backlog_search_page(
        &self,
        query: &BacklogSearch,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError>;
    async fn move_to_sprint(&self, sprint_id: u64, keys: &[String]) -> Result<(), JiraError>;
    async fn move_to_backlog(&self, keys: &[String]) -> Result<(), JiraError>;
    async fn create_issue(&self, issue: &NewIssue) -> Result<Created, JiraError>;
    async fn search_page(
        &self,
        query: &IssueQuery,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        self.search_jql(&query.jql(), query.fields(), PAGE_SIZE, next_page_token)
            .await
    }
    async fn search_jql(
        &self,
        jql: &str,
        fields: &[&str],
        max_results: u32,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError>;
    async fn read_issue(&self, key: &str) -> Result<IssueDetail, JiraError>;
    async fn comments_page(&self, key: &str, start_at: u32) -> Result<CommentPage, JiraError>;
    async fn read_status(&self, key: &str) -> Result<IssueStatus, JiraError>;
    async fn read_row(&self, key: &str, fields: &[&str]) -> Result<IssueRow, JiraError>;
    async fn transitions(&self, key: &str) -> Result<Vec<Transition>, JiraError>;
    async fn move_offer(&self, key: &str) -> Result<Vec<Transition>, JiraError> {
        self.transitions(key).await
    }
    async fn run_transition(&self, key: &str, transition_id: &str) -> Result<(), JiraError>;
    async fn edit_issue(&self, key: &str, edit: &IssueEdit) -> Result<(), JiraError>;
    async fn read_summary(&self, key: &str) -> Result<IssueSummary, JiraError>;
    async fn read_content(&self, key: &str, field_id: &str) -> Result<IssueContent, JiraError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(scope: PortScope) -> IssueQuery {
        IssueQuery::new("CASE", &["10100".to_owned(), "10101".to_owned()], scope)
    }

    fn listed(scope: ListScope) -> IssueQuery {
        IssueQuery::rendered("CASE", &[], scope, "rendered by core".to_owned())
    }

    #[test]
    fn the_issues_searches_send_the_text_core_rendered_and_build_none_of_their_own() {
        for scope in [ListScope::Open, ListScope::DoneRecent] {
            assert_eq!(listed(scope).jql(), "rendered by core");
            assert_eq!(listed(scope).scope, Scope::from(scope));
        }
    }

    fn status_ids(statuses: &[&str]) -> Vec<String> {
        statuses.iter().map(|id| (*id).to_owned()).collect()
    }

    fn board(statuses: &[&str], sub_query: Option<&str>) -> BoardIssueQuery {
        BoardIssueQuery {
            clauses: Vec::new(),
            list: CardList::Board {
                board_id: 2,
                sub_query: sub_query.map(str::to_owned),
            },
            status_ids: status_ids(statuses),
        }
    }

    fn sprint(statuses: &[&str]) -> BoardIssueQuery {
        BoardIssueQuery {
            clauses: Vec::new(),
            list: CardList::Sprint {
                sprint_id: 14,
                project_key: "CASE".to_owned(),
            },
            status_ids: status_ids(statuses),
        }
    }

    #[test]
    fn a_sprint_list_asks_the_project_and_the_statuses_with_no_type_or_order_clause() {
        assert_eq!(
            sprint(&["1", "2", "3"]).jql(),
            "project = CASE AND status in (1, 2, 3)"
        );
    }

    #[test]
    fn the_key_lookup_asks_for_the_row_fields_and_the_project_and_no_more() {
        assert_eq!(LOOKUP_FIELDS[..ROW_FIELDS.len()], ROW_FIELDS);
        assert_eq!(LOOKUP_FIELDS[ROW_FIELDS.len()..], ["project"]);
    }

    #[test]
    fn each_list_has_its_own_software_path() {
        assert_eq!(
            board(&["1"], None).path(),
            "/rest/software/1.0/board/2/issue"
        );
        assert_eq!(sprint(&["1"]).path(), "/rest/software/1.0/sprint/14/issue");
    }

    #[test]
    fn a_section_list_asks_the_project_alone_with_the_row_fields() {
        let section = |list| SectionQuery {
            clauses: Vec::new(),
            list,
            project_key: "CASE".to_owned(),
        };
        let sprint = section(SectionList::Sprint(14));
        let backlog = section(SectionList::Backlog(1));

        assert_eq!(sprint.path(), "/rest/software/1.0/sprint/14/issue");
        assert_eq!(backlog.path(), "/rest/software/1.0/board/1/backlog");
        for query in [sprint, backlog] {
            assert_eq!(query.jql().as_deref(), Some("project = CASE"));
            assert_eq!(query.fields(), ROW_FIELDS);
        }
    }

    #[test]
    fn the_kanban_backlog_list_takes_the_backlog_path_and_asks_no_jql() {
        let kanban = SectionQuery {
            clauses: Vec::new(),
            list: SectionList::Kanban(2),
            project_key: "CASE1".to_owned(),
        };

        assert_eq!(kanban.path(), "/rest/software/1.0/board/2/backlog");
        assert_eq!(kanban.jql(), None);
        assert_eq!(kanban.fields(), ROW_FIELDS);
    }

    #[test]
    fn a_backlog_search_brackets_the_filter_clause_and_ranks_the_column_statuses() {
        for (filter, expected) in [
            (
                "project = CASE1 ORDER BY Rank ASC",
                "(project = CASE1) AND status in (1, 2) ORDER BY Rank ASC",
            ),
            (
                "project = A OR project = B",
                "(project = A OR project = B) AND status in (1, 2) ORDER BY Rank ASC",
            ),
            (
                "project = CASE1 order  by priority DESC",
                "(project = CASE1) AND status in (1, 2) ORDER BY Rank ASC",
            ),
            (
                "summary ~ \"order by\" ORDER BY key",
                "(summary ~ \"order by\") AND status in (1, 2) ORDER BY Rank ASC",
            ),
            (
                "summary ~ 'say \\' order by' order by key",
                "(summary ~ 'say \\' order by') AND status in (1, 2) ORDER BY Rank ASC",
            ),
            (
                "(project = CASE1)ORDER BY Rank",
                "((project = CASE1)) AND status in (1, 2) ORDER BY Rank ASC",
            ),
            (
                "reorder by = 1",
                "(reorder by = 1) AND status in (1, 2) ORDER BY Rank ASC",
            ),
            ("ORDER BY Rank", "status in (1, 2) ORDER BY Rank ASC"),
            ("  ", "status in (1, 2) ORDER BY Rank ASC"),
            ("", "status in (1, 2) ORDER BY Rank ASC"),
        ] {
            let search = BacklogSearch::new(filter, &status_ids(&["1", "2"]));

            assert_eq!(search.jql, expected, "{filter:?}");
            assert_eq!(search.fields(), ROW_FIELDS);
        }
    }

    #[test]
    fn a_sprint_read_names_the_states_it_asks() {
        assert_eq!(SprintStates::Active.query(), "active");
        assert_eq!(SprintStates::ActiveAndFuture.query(), "active,future");
    }

    #[test]
    fn a_board_list_asks_the_visible_statuses_in_column_order_and_nothing_else() {
        assert_eq!(
            board(&["10003", "3", "10004"], None).jql(),
            "status in (10003, 3, 10004)"
        );
    }

    #[test]
    fn a_sub_query_is_added_in_brackets_so_its_own_or_stays_inside() {
        assert_eq!(
            board(
                &["10006"],
                Some("fixVersion in unreleasedVersions() OR fixVersion is EMPTY")
            )
            .jql(),
            "status in (10006) AND (fixVersion in unreleasedVersions() OR fixVersion is EMPTY)"
        );
    }

    #[test]
    fn an_empty_sub_query_adds_nothing() {
        assert_eq!(board(&["1"], Some("")).jql(), "status in (1)");
        assert_eq!(board(&["1"], Some("   ")).jql(), "status in (1)");
    }

    #[test]
    fn a_card_asks_for_the_row_fields_without_the_change_time() {
        let without_updated: Vec<&str> = ROW_FIELDS
            .into_iter()
            .filter(|field| *field != "updated")
            .collect();
        assert_eq!(CARD_FIELDS.to_vec(), without_updated);
    }

    #[test]
    fn the_open_epics_search_leaves_out_done_and_orders_by_key() {
        assert_eq!(
            query(PortScope::OpenEpics).jql(),
            "project = CASE AND issuetype in (10100, 10101) AND statusCategory != Done ORDER BY key ASC"
        );
        assert_eq!(query(PortScope::OpenEpics).fields(), &EPIC_FIELDS);
    }

    #[test]
    fn the_done_epics_search_takes_the_done_ones_by_key_and_asks_the_chip_fields() {
        let done = query(PortScope::DoneEpics);

        assert_eq!(
            done.jql(),
            "project = CASE AND issuetype in (10100, 10101) AND statusCategory = Done ORDER BY key ASC"
        );
        assert_eq!(done.fields(), &EPIC_FIELDS);
        assert_eq!(done.fields(), ["summary", "status"]);
        assert_eq!(done.scope, Scope::DoneEpics);
        assert_ne!(done.jql(), query(PortScope::DoneEpicRows).jql());
    }

    #[test]
    fn the_candidate_search_asks_the_open_issues_of_the_types_by_key_with_their_parent() {
        let candidates = query(PortScope::Candidates);

        assert_eq!(
            candidates.jql(),
            "project = CASE AND issuetype in (10100, 10101) AND statusCategory != Done ORDER BY key ASC"
        );
        assert_eq!(
            candidates.fields(),
            [
                "summary",
                "status",
                "issuetype",
                "assignee",
                "parent",
                "labels"
            ]
        );
    }

    #[test]
    fn the_epic_search_has_no_category_clause_and_asks_for_the_chip_fields() {
        let epics = query(PortScope::Epics);
        assert_eq!(
            epics.jql(),
            "project = CASE AND issuetype in (10100, 10101) ORDER BY updated DESC"
        );
        assert_eq!(epics.fields(), ["summary", "status"]);
        assert_eq!(listed(ListScope::Open).fields(), ROW_FIELDS);
        assert_eq!(listed(ListScope::DoneRecent).fields(), ROW_FIELDS);
    }

    #[test]
    fn the_epics_view_searches_ask_open_and_done_apart_by_change() {
        assert_eq!(
            query(PortScope::OpenEpicRows).jql(),
            "project = CASE AND issuetype in (10100, 10101) AND statusCategory != Done ORDER BY updated DESC"
        );
        assert_eq!(
            query(PortScope::DoneEpicRows).jql(),
            "project = CASE AND issuetype in (10100, 10101) AND statusCategory = Done ORDER BY updated DESC"
        );
        assert_eq!(query(PortScope::OpenEpicRows).fields(), &EPIC_ROW_FIELDS);
        assert_eq!(query(PortScope::DoneEpicRows).fields(), &EPIC_ROW_FIELDS);
    }

    #[test]
    fn a_progress_search_names_one_parent_with_equals_and_several_with_in() {
        let one = IssueQuery::under("CASE", &["CASE-1".to_owned()], PortScope::Progress);
        let two = IssueQuery::under(
            "CASE",
            &["CASE-1".to_owned(), "CASE-2".to_owned()],
            PortScope::Progress,
        );

        assert_eq!(
            one.jql(),
            "project = CASE AND parent = CASE-1 ORDER BY updated DESC"
        );
        assert_eq!(
            two.jql(),
            "project = CASE AND parent in (CASE-1, CASE-2) ORDER BY updated DESC"
        );
        assert_eq!(two.fields(), ["status", "parent"]);
    }

    #[test]
    fn a_children_search_orders_by_status_and_asks_for_the_row_fields() {
        let children = IssueQuery::under("CASE", &["CASE-1".to_owned()], PortScope::Children);

        assert_eq!(
            children.jql(),
            "project = CASE AND parent = CASE-1 ORDER BY status ASC"
        );
        assert_eq!(
            children.fields(),
            ["summary", "status", "issuetype", "assignee"]
        );
    }

    fn clauses() -> Vec<String> {
        vec![
            "issuetype in (10100)".to_owned(),
            "text ~ \"audit*\"".to_owned(),
        ]
    }

    #[test]
    fn a_sprint_card_search_writes_the_clauses_after_the_statuses() {
        let card = |clauses| {
            BoardIssueQuery {
                list: CardList::Sprint {
                    sprint_id: 14,
                    project_key: "CASE".to_owned(),
                },
                status_ids: vec!["1".to_owned(), "2".to_owned()],
                clauses: Vec::new(),
            }
            .with_clauses(clauses)
        };

        assert_eq!(
            card(Vec::new()).jql(),
            "project = CASE AND status in (1, 2)"
        );
        assert_eq!(
            card(clauses()).jql(),
            "project = CASE AND status in (1, 2) AND issuetype in (10100) AND text ~ \"audit*\""
        );
    }

    #[test]
    fn a_kanban_card_search_writes_the_clauses_after_the_sub_query() {
        let query = BoardIssueQuery {
            list: CardList::Board {
                board_id: 2,
                sub_query: Some("labels = a".to_owned()),
            },
            status_ids: vec!["1".to_owned()],
            clauses: Vec::new(),
        }
        .with_clauses(clauses());

        assert_eq!(
            query.jql(),
            "status in (1) AND (labels = a) AND issuetype in (10100) AND text ~ \"audit*\""
        );
    }

    #[test]
    fn a_section_search_writes_the_clauses_after_the_project_and_a_kanban_one_alone() {
        let section = |list, clauses| {
            SectionQuery {
                list,
                project_key: "CASE".to_owned(),
                clauses: Vec::new(),
            }
            .with_clauses(clauses)
        };

        assert_eq!(
            section(SectionList::Sprint(14), Vec::new())
                .jql()
                .as_deref(),
            Some("project = CASE")
        );
        assert_eq!(
            section(SectionList::Backlog(1), clauses()).jql().as_deref(),
            Some("project = CASE AND issuetype in (10100) AND text ~ \"audit*\"")
        );
        assert_eq!(section(SectionList::Kanban(2), Vec::new()).jql(), None);
        assert_eq!(
            section(SectionList::Kanban(2), clauses()).jql().as_deref(),
            Some("issuetype in (10100) AND text ~ \"audit*\"")
        );
    }

    #[test]
    fn a_backlog_search_keeps_the_saved_filter_in_brackets_and_ends_by_one_rank_order() {
        let ids = vec!["1".to_owned(), "2".to_owned()];
        let plain = BacklogSearch::new("project = A OR project = B ORDER BY updated", &ids);
        let narrowed = plain.clone().with_clauses(&clauses());

        assert_eq!(
            plain.jql,
            "(project = A OR project = B) AND status in (1, 2) ORDER BY Rank ASC"
        );
        assert_eq!(
            narrowed.jql,
            "(project = A OR project = B) AND status in (1, 2) AND issuetype in (10100) AND text ~ \"audit*\" ORDER BY Rank ASC"
        );
    }

    #[test]
    fn a_candidates_search_writes_the_clauses_before_the_open_category() {
        let ids = vec!["10100".to_owned()];
        let query = IssueQuery::new("CASE", &ids, PortScope::Candidates)
            .with_clauses(vec!["text ~ \"audit*\"".to_owned()]);

        assert_eq!(
            query.jql(),
            "project = CASE AND issuetype in (10100) AND text ~ \"audit*\" AND statusCategory != Done ORDER BY key ASC"
        );
    }
}
