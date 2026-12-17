use std::path::PathBuf;

use jira_api::Token;

const SITE: &str = "JIRA4MANAGER_SITE";
const EMAIL: &str = "JIRA4MANAGER_EMAIL";
const TOKEN: &str = "JIRA4MANAGER_TOKEN";
const CONFIG_DIR: &str = "JIRA4MANAGER_CONFIG_DIR";
const FOLDER_PICKER: &str = "JIRA4MANAGER_FOLDER_PICKER";

#[derive(Clone, PartialEq, Eq)]
pub struct DebugSession {
    pub site: String,
    pub email: String,
    pub token: Token,
}

impl std::fmt::Debug for DebugSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DebugSession")
            .field("site", &self.site)
            .field("email", &self.email)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DebugOverrides {
    pub session: Option<DebugSession>,
    pub config_dir: Option<PathBuf>,
    pub folder_picker: Option<PathBuf>,
}

impl DebugOverrides {
    #[must_use]
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        if !cfg!(debug_assertions) {
            return Self::default();
        }
        let non_empty = |name: &str| lookup(name).filter(|value| !value.trim().is_empty());
        let session = match (non_empty(SITE), non_empty(EMAIL), non_empty(TOKEN)) {
            (Some(site), Some(email), Some(token)) => Some(DebugSession {
                site,
                email,
                token: Token::new(token),
            }),
            _ => None,
        };
        Self {
            session,
            config_dir: non_empty(CONFIG_DIR).map(PathBuf::from),
            folder_picker: non_empty(FOLDER_PICKER).map(PathBuf::from),
        }
    }
}
