use std::time::Duration;

use jira_api::JiraError;

pub const TOKEN_URL: &str = "https://id.atlassian.com/manage-profile/security/api-tokens";
pub const CONFIRMATION_TIME: Duration = Duration::from_millis(2600);
pub const FAILURE_TIME: Duration = Duration::from_millis(4200);
pub const NO_ANSWER_TIME: Duration = Duration::from_secs(30);

pub const REJECTED: &str = "Jira rejected the email and token.";
pub const NO_SITE_AT_THAT_ADDRESS: &str =
    "No Jira Cloud site answers at that address. Check the site name.";
pub const CANNOT_REACH_SITE: &str = "Can't reach the site. Check your connection and try again.";
pub const CANNOT_STORE: &str = "The app cannot store the token.";
pub const SETTINGS_UNREADABLE: &str =
    "The saved settings could not be read. Sign in to save them again.";
pub const CANNOT_SAVE_SETTINGS: &str = "The app cannot save its settings, so you are not signed in. Check that its settings folder can be written, then sign in again.";
pub const CANNOT_READ: &str = "The app cannot read the stored token.";
pub const TOKEN_STOPPED: &str =
    "Your API token stopped working. Sign in again with a new token. Your site and email are kept.";
pub const SIGNED_OUT: &str = "Signed out. The API token was removed from the keychain.";
pub const SIGN_OUT_REFUSED: &str =
    "The app could not remove the API token from the keychain. You are still signed in.";
pub const NO_PROJECT: &str = "There is no project to browse.";
pub const ISSUES_FAILED: &str = "Issues could not be loaded";
pub const ISSUES_NOT_REACHED: &str = "Could not reach Jira.";
pub const DONE_NOT_LISTED: &str = "Issues in a done status are not listed.";
pub const LOADING_MORE_ISSUES: &str = "Loading more issues…";
pub const FIRST_1000: &str = "Showing the first 1,000 open issues.";
pub const NO_DESCRIPTION: &str = "No description";
pub const UNSUPPORTED: &str = "Unsupported content";
pub const NO_OTHER_STATUS: &str = "No other status is available.";
pub const COULD_NOT_REACH: &str = "could not reach Jira";

#[must_use]
pub fn and_list(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [only] => (*only).to_string(),
        [head @ .., last] => format!("{} and {last}", head.join(", ")),
    }
}

#[must_use]
pub fn empty_fields(names: &[&str]) -> String {
    format!("Fill in the {}.", and_list(names))
}

#[must_use]
pub fn screen_fields(key: &str, status: &str, names: &[&str]) -> String {
    format!(
        "Jira asks for {} to move {key} to {status}.",
        and_list(names)
    )
}

#[must_use]
pub fn no_site_at(name: &str) -> String {
    format!("No Jira Cloud site answers at {name}. Check the site name.")
}

#[must_use]
pub fn unverified(code: u16) -> String {
    format!("Jira could not verify the account. It answered HTTP {code}. Try again.")
}

#[must_use]
pub fn signed_in(host: &str, display_name: &str) -> String {
    format!("Signed in to {host} as {display_name}")
}

#[must_use]
pub fn failure_detail(error: &JiraError) -> String {
    match error {
        JiraError::Status { code, .. } => format!("HTTP {code}"),
        JiraError::RateLimited { .. } => "HTTP 429".to_string(),
        JiraError::Unreachable | JiraError::NoSuchHost => COULD_NOT_REACH.to_string(),
        JiraError::Decode(_) => "HTTP 200, Jira's answer could not be read".to_string(),
    }
}

#[must_use]
pub fn loading_issues_in(name: &str) -> String {
    format!("Loading issues in {name}…")
}

#[must_use]
pub fn no_open_issues_in(name: &str) -> String {
    format!("No open issues in {name}")
}

#[must_use]
pub fn issues_failure_line(error: &JiraError) -> String {
    match error {
        JiraError::Status { code, .. } => format!("Jira answered with HTTP {code}."),
        JiraError::RateLimited { .. } => "Jira answered with HTTP 429.".to_string(),
        JiraError::Unreachable | JiraError::NoSuchHost | JiraError::Decode(_) => {
            ISSUES_NOT_REACHED.to_string()
        }
    }
}

#[must_use]
pub fn load_failed(what: &str, error: &JiraError) -> String {
    format!(
        "The {what} could not be loaded ({}).",
        failure_detail(error)
    )
}

#[must_use]
pub fn change_refused(key: &str, error: &JiraError) -> String {
    match error {
        JiraError::Unreachable | JiraError::NoSuchHost => could_not_reach_to_change(key),
        other => format!("Could not change {key} ({}).", failure_detail(other)),
    }
}

#[must_use]
pub fn could_not_reach_to_change(key: &str) -> String {
    format!("Could not reach Jira to change {key}.")
}

#[must_use]
pub fn unconfirmed(key: &str, error: &JiraError) -> String {
    format!(
        "The change to {key} could not be confirmed ({}).",
        failure_detail(error)
    )
}

#[cfg(test)]
mod tests {
    use jira_api::JiraError;

    use super::{ISSUES_NOT_REACHED, and_list, issues_failure_line};

    #[test]
    fn and_list_joins_names_the_way_the_messages_read() {
        assert_eq!(and_list(&[]), "");
        assert_eq!(and_list(&["a"]), "a");
        assert_eq!(and_list(&["a", "b"]), "a and b");
        assert_eq!(and_list(&["a", "b", "c"]), "a, b and c");
    }

    #[test]
    fn every_error_without_a_status_gives_the_no_answer_line() {
        for error in [
            JiraError::Unreachable,
            JiraError::NoSuchHost,
            JiraError::Decode("not json".to_string()),
        ] {
            assert_eq!(issues_failure_line(&error), ISSUES_NOT_REACHED);
        }
    }

    #[test]
    fn a_status_error_names_its_code_and_a_429_names_429() {
        let status = JiraError::status(500, Vec::new());
        assert_eq!(issues_failure_line(&status), "Jira answered with HTTP 500.");
        let limited = JiraError::RateLimited { retry_after: None };
        assert_eq!(
            issues_failure_line(&limited),
            "Jira answered with HTTP 429."
        );
    }

    #[test]
    fn the_failure_line_never_holds_the_messages_or_a_token() {
        let secret = "secret-api-token";
        let errors = [
            JiraError::status(400, vec![secret.to_string()]),
            JiraError::Decode(secret.to_string()),
        ];
        for error in errors {
            assert!(!issues_failure_line(&error).contains(secret));
        }
    }
}
