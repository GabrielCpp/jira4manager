mod credentials;
mod dns;
mod error;
mod http;
mod model;
mod ordered;
mod port;
mod queue;
mod text;
mod time;

#[cfg(feature = "fake")]
pub mod local_jira;
#[cfg(feature = "fake")]
pub mod scenario;
#[cfg(feature = "fake")]
pub mod world;

pub use credentials::{Credentials, LoopbackHttp, Site, SiteError, Token, shows_atlassian_suffix};
pub use dns::SystemLookup;
pub use error::{FieldError, JiraError, NoSuchHost};
pub use http::{HttpJira, client_resolving_with, default_client};
pub use model::{
    AllowedValue, Board, BoardColumn, BoardConfiguration, BoardsPage, Comment, CommentAuthor,
    CommentPage, CreateField, Created, DetailFields, EditField, EditMeta, FieldSchema,
    IssueContent, IssueDetail, IssueEdit, IssueRow, IssueStatus, IssueSummary, IssueType,
    LabelPage, Myself, NewIssue, ParentFields, ParentRef, ParentType, Person, Priority,
    PriorityPage, Project, ProjectPage, RowFields, ScreenField, SearchPage, Sprint, SprintPage,
    Status, StatusCategory, StatusFields, SummaryFields, Transition, Transitions, TypeStatuses,
};
pub use port::{
    AssignableIn, BacklogSearch, BoardIssueQuery, CANDIDATE_FIELDS, CARD_FIELDS, CHILD_FIELDS,
    CardList, EPIC_FIELDS, EPIC_ROW_FIELDS, GO_TO_ISSUE_LIMIT, IssueQuery, JiraApi,
    LABEL_PAGE_SIZE, LOOKUP_FIELDS, ListScope, MEMBERSHIP_FIELDS, MOVE_LIMIT, PAGE_SIZE,
    PRIORITY_PAGE_SIZE, PROGRESS_FIELDS, PortScope, ROW_FIELDS, Scope, SectionList, SectionQuery,
    SprintStates,
};
pub use queue::Queued;
pub use text::words;
pub use time::{
    civil_from_days, days_from_civil, format_jira_time, parse_jira_day, parse_jira_millis,
    parse_jira_time,
};
