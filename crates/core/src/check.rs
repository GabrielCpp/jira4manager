use jira_api::JiraError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckFailure {
    Rejected,
    UnknownSite,
    Unreachable,
    Unverified(u16),
}

impl CheckFailure {
    pub(crate) fn of(error: &JiraError) -> Self {
        match error {
            JiraError::Unreachable => Self::Unreachable,
            JiraError::NoSuchHost | JiraError::Decode(_) => Self::UnknownSite,
            JiraError::Status { .. } | JiraError::Plain { .. } | JiraError::RateLimited { .. } => {
                match error.status_code() {
                    Some(401) => Self::Rejected,
                    Some(404) => Self::UnknownSite,
                    Some(code) => Self::Unverified(code),
                    None => Self::Unreachable,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(code: u16) -> JiraError {
        JiraError::status(code, Vec::new())
    }

    #[test]
    fn each_error_lands_in_one_class() {
        let cases = [
            (status(401), CheckFailure::Rejected),
            (status(404), CheckFailure::UnknownSite),
            (JiraError::NoSuchHost, CheckFailure::UnknownSite),
            (
                JiraError::Decode("not an account".into()),
                CheckFailure::UnknownSite,
            ),
            (JiraError::Unreachable, CheckFailure::Unreachable),
            (status(403), CheckFailure::Unverified(403)),
            (status(302), CheckFailure::Unverified(302)),
            (status(429), CheckFailure::Unverified(429)),
            (
                JiraError::RateLimited { retry_after: None },
                CheckFailure::Unverified(429),
            ),
            (
                JiraError::RateLimited {
                    retry_after: Some(5),
                },
                CheckFailure::Unverified(429),
            ),
            (status(503), CheckFailure::Unverified(503)),
            (status(204), CheckFailure::Unverified(204)),
        ];
        for (error, expected) in cases {
            assert_eq!(CheckFailure::of(&error), expected, "{error:?}");
        }
    }
}
