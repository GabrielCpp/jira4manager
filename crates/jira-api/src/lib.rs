mod credentials;
mod dns;
mod error;
mod http;
mod model;
mod port;

#[cfg(feature = "fake")]
pub mod fake;

pub use credentials::{Credentials, LoopbackHttp, Site, SiteError, Token, shows_atlassian_suffix};
pub use dns::SystemLookup;
pub use error::{JiraError, NoSuchHost};
pub use http::{HttpJira, client_resolving_with, default_client};
pub use model::{
    CreatableTypes, DetailFields, IssueDetail, IssueRow, IssueStatus, IssueType, Myself, ParentRef,
    Priority, Project, ProjectPage, RowFields, SearchPage, Status, StatusCategory, StatusFields,
    Transition, Transitions,
};
pub use port::{JiraApi, OpenIssuesQuery, PAGE_SIZE, ROW_FIELDS};
