use jira_api::Site;

#[derive(Debug, Clone, Default)]
pub struct Form {
    pub site: String,
    pub email: String,
    pub error: Option<String>,
    pub token_marked: bool,
    pub checking: bool,
    pub revision: u64,
    pub token_reset: u64,
}

#[derive(Debug, Clone)]
pub struct Session {
    pub site: Site,
    pub email: String,
    pub persist: bool,
}
