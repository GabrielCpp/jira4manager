mod credentials;
mod dns;
mod error;
mod http;
mod model;
mod ordered;
mod port;
mod time;

#[cfg(feature = "fake")]
pub mod fake;

pub use credentials::{Credentials, LoopbackHttp, Site, SiteError, Token, shows_atlassian_suffix};
pub use dns::SystemLookup;
pub use error::{FieldError, JiraError, NoSuchHost};
pub use http::{HttpJira, client_resolving_with, default_client};
pub use model::{
    Board, BoardsPage, CreateField, Created, DetailFields, FieldSchema, IssueDetail, IssueRow,
    IssueStatus, IssueType, Myself, NewIssue, ParentFields, ParentRef, Priority, Project,
    ProjectPage, RowFields, ScreenField, SearchPage, Status, StatusCategory, StatusFields,
    Transition, Transitions, TypeStatuses,
};
pub use port::{EPIC_FIELDS, IssueQuery, JiraApi, PAGE_SIZE, ROW_FIELDS, Scope};
pub use time::{format_jira_time, parse_jira_time};
