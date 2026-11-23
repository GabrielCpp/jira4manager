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
pub const CANNOT_READ: &str = "The app cannot read the stored token.";
pub const TOKEN_STOPPED: &str = "The token stopped working. Enter a new one to sign in.";
pub const SIGNED_OUT: &str = "Signed out. The API token was removed from the keychain.";
pub const SIGN_OUT_REFUSED: &str =
    "The app could not remove the API token from the keychain. You are still signed in.";
pub const NO_PROJECT: &str = "There is no project to browse.";
pub const NO_OPEN_ISSUES: &str = "This project has no open standard issues.";
pub const FIRST_1000: &str = "Showing the first 1,000 open issues.";
pub const NO_DESCRIPTION: &str = "No description";
pub const UNSUPPORTED: &str = "Unsupported content";
pub const NO_OTHER_STATUS: &str = "No other status is available.";
pub const COULD_NOT_REACH: &str = "could not reach Jira";

#[must_use]
pub fn empty_fields(names: &[&str]) -> String {
    let list = match names {
        [] => String::new(),
        [only] => (*only).to_string(),
        [head @ .., last] => format!("{} and {last}", head.join(", ")),
    };
    format!("Fill in the {list}.")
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
