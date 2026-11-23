use jira_api::{Site, Token};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mark {
    #[default]
    None,
    Site,
    Token,
}

#[derive(Debug, Clone, Default)]
pub struct Form {
    pub site: String,
    pub email: String,
    pub error: Option<String>,
    pub mark: Mark,
    pub checking: bool,
    pub revision: u64,
    pub token_reset: u64,
}

#[derive(Debug, Clone)]
pub struct Session {
    pub site: Site,
    pub email: String,
    pub persist: bool,
    pub token: Token,
}
