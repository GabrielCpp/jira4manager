pub use j4m_core::copy::{DESCRIPTION, ISSUES, OPEN_IN_BROWSER};

pub const CHECKING_SESSION: &str = "Checking your saved session";
pub const SIGN_IN_TITLE: &str = "Sign in to Jira";
pub const SITE: &str = "Site";
pub const SITE_PLACEHOLDER: &str = "your-site";
pub const SITE_HINT: &str = "A full URL works too.";
pub const SITE_SUFFIX: &str = ".atlassian.net";
pub const EMAIL: &str = "Email";
pub const API_TOKEN: &str = "API token";
pub const SIGN_IN: &str = "Sign in";
pub const SIGN_IN_CHECKING: &str = "Checking";
pub const TOKEN_LINK: &str = "Create an API token";
pub const TOKEN_EXPIRY_NOTE: &str = "API tokens expire. Create a new one when Jira rejects it.";
pub const INVALID: &str = "Invalid";
pub const SIGN_OUT: &str = "Sign out";
pub const SIGNING_OUT: &str = "Signing out…";
pub const PROJECTS: &str = "Projects";
pub const LOADING_PROJECTS: &str = "Loading projects";
pub const TRY_AGAIN: &str = "Try again";
pub const RETRY: &str = "Retry";
pub const SAVING: &str = "Saving";
pub const LOADING_ISSUE: &str = "Loading the issue";
pub const CLOSE: &str = "Close";
pub const CLOSE_TIP: &str = "Close (Esc)";
pub const BULLET_LIST: &str = "Bulleted list";
pub const NUMBERED_LIST: &str = "Numbered list";
pub const TASK_LIST: &str = "Task list";
pub const QUOTE: &str = "Quote";
pub const RULE: &str = "Rule";
pub const CHANGE_STATUS: &str = "Change status";
pub const LOADING_STATUSES: &str = "Loading statuses";
pub const PROJECT_LIST: &str = "Project list";
pub const ISSUE_LIST: &str = "Issues";
pub const ISSUE_PANE: &str = "Issue details";
pub const PANE_MAIN: &str = "Issue content";
pub const PROPERTIES: &str = "Properties";
pub const DISMISS: &str = "Dismiss";
pub const MESSAGE_SLOT: &str = "Message";
pub const EPIC_LIST: &str = "Epics";
pub const LOADING_EPICS: &str = "Loading epics";
pub const LOADING_DONE_EPICS: &str = "Loading done epics";
pub const EPIC_PANE: &str = "Epic details";
pub const PANE_EPIC_MAIN: &str = "Epic content";
pub const LOADING_EPIC: &str = "Loading the epic";
pub const LOADING_CHILDREN: &str = "Loading child issues";
pub const EXPANDED: &str = "expanded";
pub const COLLAPSED: &str = "collapsed";
pub const FILTERS: &str = "Filters";
pub const FILTER_KEY_HINT: &str = "/";
pub const LABEL_MODE: &str = "Label match";
pub const FILTER_BY_LABEL: &str = "Filter by label";
pub const CREATE: &str = "Create";
pub const CREATING: &str = "Creating…";
pub const CREATE_IN_BROWSER: &str = "Create in the browser";
pub const CTRL_ENTER: &str = "Ctrl Enter";
pub const CANCEL: &str = "Cancel";
pub const OPEN: &str = "Open";
pub const SUMMARY: &str = "Summary";
pub const TITLE_FIELD: &str = "Title";
pub const ISSUE_TYPE: &str = "issue type";
pub const LOADING_CREATE: &str = "Loading the create screen";
pub const CHOOSE: &str = "Choose";
pub const DATE_HINT: &str = "YYYY-MM-DD";

#[must_use]
pub fn markdown_hint(name: &str) -> String {
    format!("{name}, in Markdown")
}
