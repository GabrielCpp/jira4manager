#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum JiraError {
    #[error("Jira answered {code}")]
    Status { code: u16, messages: Vec<String> },
    #[error("Jira could not be reached")]
    Unreachable,
    #[error("Jira answered with something this app cannot read: {0}")]
    Decode(String),
}

impl JiraError {
    #[must_use]
    pub fn status_code(&self) -> Option<u16> {
        match self {
            Self::Status { code, .. } => Some(*code),
            Self::Unreachable | Self::Decode(_) => None,
        }
    }
}
