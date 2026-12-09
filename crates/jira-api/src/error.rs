pub const LONGEST_WAIT: u64 = 30;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum JiraError {
    #[error("Jira answered {code}")]
    Status {
        code: u16,
        messages: Vec<String>,
        fields: Vec<FieldError>,
    },
    #[error("Jira answered {code}: {line}")]
    Plain { code: u16, line: String },
    #[error("Jira answered 429")]
    RateLimited {
        retry_after: Option<u64>,
        messages: Vec<String>,
        fields: Vec<FieldError>,
    },
    #[error("Jira could not be reached")]
    Unreachable,
    #[error("no site answers at this host")]
    NoSuchHost,
    #[error("Jira answered with something this app cannot read: {0}")]
    Decode(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    pub id: String,
    pub text: String,
}

impl JiraError {
    #[must_use]
    pub fn status(code: u16, messages: Vec<String>) -> Self {
        Self::Status {
            code,
            messages,
            fields: Vec::new(),
        }
    }

    #[must_use]
    pub fn rate_limited(retry_after: Option<u64>) -> Self {
        Self::RateLimited {
            retry_after: retry_after.filter(|seconds| *seconds <= LONGEST_WAIT),
            messages: Vec::new(),
            fields: Vec::new(),
        }
    }

    #[must_use]
    pub fn reason(&self) -> Option<&'static str> {
        let code = self.status_code()?;
        reqwest::StatusCode::from_u16(code).ok()?.canonical_reason()
    }

    #[must_use]
    pub fn status_code(&self) -> Option<u16> {
        match self {
            Self::Status { code, .. } | Self::Plain { code, .. } => Some(*code),
            Self::RateLimited { .. } => Some(429),
            Self::Unreachable | Self::NoSuchHost | Self::Decode(_) => None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("no such host")]
pub struct NoSuchHost;

#[cfg(test)]
mod tests {
    use super::{JiraError, LONGEST_WAIT};

    fn waited(seconds: u64) -> Option<u64> {
        match JiraError::rate_limited(Some(seconds)) {
            JiraError::RateLimited { retry_after, .. } => retry_after,
            _ => None,
        }
    }

    #[test]
    fn a_wait_from_zero_to_the_longest_is_kept() {
        assert_eq!(waited(0), Some(0));
        assert_eq!(waited(LONGEST_WAIT), Some(LONGEST_WAIT));
    }

    #[test]
    fn a_wait_past_the_longest_is_not_waited_out() {
        assert_eq!(waited(LONGEST_WAIT + 1), None);
        assert_eq!(waited(45), None);
    }
}
