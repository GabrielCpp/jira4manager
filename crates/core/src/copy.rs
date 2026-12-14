use std::time::Duration;

use jira_api::{FieldError, JiraError};

use crate::snapshot::KeyHint;
use crate::state::detail_pane::PARENT_ID;
use crate::state::groups::Category;
use crate::state::kept_list::Extent;
use crate::state::value_filters::{LabelMode, Pill};

pub const TOKEN_URL: &str = "https://id.atlassian.com/manage-profile/security/api-tokens";
pub const CONFIRMATION_TIME: Duration = Duration::from_millis(2600);
pub const FAILURE_TIME: Duration = Duration::from_millis(4200);
pub const NO_ANSWER_TIME: Duration = Duration::from_secs(30);
pub const CREATE_TOAST_TIME: Duration = Duration::from_secs(4);
pub const BROWSER_FAILURE_TIME: Duration = Duration::from_millis(4000);
pub const SAVE_FAILURE_TIME: Duration = Duration::from_secs(4);
pub const REMOVED_TOAST_TIME: Duration = Duration::from_secs(4);
pub const MOVE_FAILURE_TIME: Duration = Duration::from_secs(4);
pub const ATTACH_TOAST_TIME: Duration = Duration::from_secs(4);
pub const SUMMARY: &str = "Summary";
pub const TITLE_REQUIRED: &str = "A title is required.";
pub const TITLE_LABEL: &str = "Title";
pub const REREAD: &str = "Saved, but could not be re-read from Jira";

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
pub const ISSUES_NOT_REACHED: &str = "Jira could not be reached";
pub const TOKEN_HIDDEN: &str = "[token hidden]";
pub const LOADING_MORE_ISSUES: &str = "Loading more issues…";
pub const SHOW_DONE: &str = "Show done issues";
pub const SHOWING_DONE: &str = "Showing done issues";
pub const SHOW_DONE_EPICS: &str = "Show done epics";
pub const REFRESHING: &str = "Refreshing";
pub const REFRESH_FAILED: &str = "Refresh failed";
pub const UPDATED_JUST_NOW: &str = "Updated just now";
pub const JUST_NOW: &str = "just now";
pub const ALL_TYPES: &str = "All types";
pub const FILTER_PLACEHOLDER: &str = "Key or text";
pub const CLEAR_FILTERS: &str = "Clear filters";
pub const NO_MATCH: &str = "No issue matches these filters.";
pub const NO_MATCH_HINT: &str = "Clear the filters to see every issue.";
pub const NEW_ISSUE: &str = "New issue";
pub const NEW_EPIC: &str = "New epic";
pub const NEW_CHILD_ISSUE: &str = "New child issue";
pub const ADD_EXISTING: &str = "Add existing";
pub const FIND_AN_ISSUE: &str = "Find an issue by key or text";
pub const LOADING_ISSUES: &str = "Loading issues…";
pub const NO_OPEN_ISSUE_TO_ADD: &str = "No open issue to add";
pub const NO_MATCHING_ISSUES: &str = "No matching issues";
pub const CANDIDATE_CAP_NOTE: &str =
    "Showing the first 1,000 open issues. Open Jira to see the rest.";
pub const IN_NO_EPIC: &str = "In no epic";
pub const IN_ANOTHER_EPIC: &str = "In another epic";
pub const NO_RESPONSE: &str = "no response from Jira.";
pub const EPIC_FIELD: &str = "Epic";
pub const NOTHING_CREATED: &str = "Nothing was created.";
pub const OUTCOME_UNKNOWN: &str =
    "The outcome is unknown. Check the Epics list or Jira before creating again.";
pub const UNASSIGNED: &str = "Unassigned";
pub const NO_EPIC: &str = "No epic";
pub const NO_LABEL: &str = "No label";
pub const PICK_ONE_OR_MORE: &str = "Pick one or more";
pub const CLEAR_PILL: &str = "Clear";
pub const OPEN_EPICS: &str = "Open epics";
pub const DONE_EPICS: &str = "Done epics";
pub const PILL_KEY_HINT: &str = "↑ ↓ Enter toggles";
pub const ISSUES: &str = "Issues";
pub const EPICS: &str = "Epics";
pub const BOARD: &str = "Board";
pub const BOARD_FAILED: &str = "The board could not be loaded";
pub const BOARD_EMPTY: &str = "No issue is in a board column yet";
pub const BOARD_NO_MATCH: &str = "No card on this board matches the filters.";
pub const SECTION_NO_MATCH: &str = "No issue here matches the filters.";
pub const KANBAN_NO_MATCH: &str = "No backlog issue matches the filters.";
pub const SCRUM_BACKLOG_SCOPE: &str =
    "(sprint in openSprints() OR (sprint is EMPTY AND statusCategory != Done))";
pub const NO_SPRINT: &str = "No sprint is active on this board.";
pub const NO_BOARD: &str = "This project has no board.";
pub const BOARD_LOADING: &str = "Loading the board";
pub const BOARD_LIST: &str = "Boards";
pub const BACKLOG_FAILED: &str = "The backlog could not be loaded";
pub const BACKLOG_LOADING: &str = "Loading the backlog";
pub const BACKLOG_SUBTITLE: &str = "Open issues in no sprint";
pub const BACKLOG_EMPTY: &str = "Every open issue is in a sprint";
pub const SPRINT_ACTIVE: &str = "Active";
pub const SPRINT_FUTURE: &str = "Future";
pub const JIRA_SPRINTS_NOTE: &str = "Sprints are created, started and completed in Jira.";
pub const NO_EPIC_TYPE: &str = "No epic type available";
pub const NO_EPIC_TYPE_LINE: &str = "This project has no epic type the signed-in account can use.";
pub const EPICS_EXPLAIN: &str =
    "An epic groups the Bugs, Stories and Tasks that deliver one larger piece of work.";
pub const CHILD_ISSUES: &str = "Child issues";
pub const NO_CHILDREN: &str = "No issues in this epic yet.";
pub const NO_ISSUES: &str = "No issues";
pub const PROGRESS_UNAVAILABLE: &str = "Progress unavailable";
pub const PROGRESS_LOADING: &str = "Loading progress";
pub const NO_COUNT: &str = "—";
pub const SYNC_REFRESHING: &str = "Refreshing…";
pub const BACK_TO_EPICS: &str = "Back to epics";
pub const BACK_TO_ISSUES: &str = "Back to issues";
pub const BACK_TO_BOARD: &str = "Back to board";
pub const BOARD_COLUMNS: &str = "Board columns";
pub const BACK_TO_BACKLOG: &str = "Back to backlog";
pub const REFRESH: &str = "Refresh";
pub const HAS_ANY_OF: &str = "Has any of";
pub const HAS_ALL_OF: &str = "Has all of";
pub const STATUS_LABEL: &str = "Status";
pub const NO_DESCRIPTION: &str = "No description.";
pub const DESCRIPTION: &str = "Description";
pub const OPEN_IN_BROWSER: &str = "Open in browser";
pub const COMMENTS: &str = "Comments";
pub const COMMENTS_LOADING: &str = "Loading comments";
pub const NO_COMMENTS: &str = "No comments on this issue.";
pub const COMMENTS_FAILED: &str = "Comments could not be loaded";
pub const UNKNOWN_USER: &str = "Unknown user";
pub const EDITED: &str = "edited";
pub const ADD_COMMENT_IN_BROWSER: &str = "Add a comment in the browser";
pub const FINISH_IN_BROWSER: &str = "Finish in the browser";
pub const KEYS_LABEL: &str = "Keys";
pub const STATUS_HINT: KeyHint = KeyHint {
    key: "S",
    action: "status",
};
pub const ASSIGNEE_HINT: KeyHint = KeyHint {
    key: "A",
    action: "assignee",
};
pub const PRIORITY_HINT: KeyHint = KeyHint {
    key: "P",
    action: "priority",
};
pub const LABELS_HINT: KeyHint = KeyHint {
    key: "L",
    action: "labels",
};
pub const EDIT: &str = "Edit";
pub const ADD: &str = "Add";
pub const WRITE: &str = "Write";
pub const PREVIEW: &str = "Preview";
pub const MARKDOWN_HINT: &str = "Markdown";
pub const SAVED_AS_RICH_TEXT: &str = "Saved to Jira as rich text.";
pub const SAVE: &str = "Save";
pub const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
pub const SEE_IN_JIRA: &str = "See in Jira";
pub const HIDE_EMPTY_FIELDS: &str = "Hide empty fields";
pub const EMPTY_PARAGRAPH: &str = "Empty";
pub const NO_OTHER_STATUS: &str = "No other status is available.";
pub const COULD_NOT_REACH: &str = "could not reach Jira";
pub const DROP_ISSUES_HERE: &str = "Drop issues here";

#[must_use]
pub fn edit_label(name: &str) -> String {
    format!("{EDIT} {name}")
}

#[must_use]
pub fn add_label(name: &str) -> String {
    format!("{ADD} {name}")
}

pub const ENTER_A_NUMBER: &str = "Enter a number";
pub const ENTER_A_DATE: &str = "Enter a date as YYYY-MM-DD";
pub const ENTER_A_WEB_ADDRESS: &str = "Enter a full web address";

#[must_use]
pub fn field_required(name: &str) -> String {
    format!("{name} is required")
}

#[must_use]
pub fn content_required(name: &str) -> String {
    format!("{name} is required.")
}

#[must_use]
pub fn open_field_in_browser(name: &str) -> String {
    format!("Open {name} in browser")
}

#[must_use]
pub fn editor_tabs_label(name: &str) -> String {
    format!("{name} editor tabs")
}

#[must_use]
pub fn not_shown(name: &str) -> String {
    format!("{name} is not shown here.")
}

#[must_use]
pub fn not_shown_label(name: &str) -> String {
    format!("{name}, not shown here")
}

#[must_use]
pub fn lock_note(held: &[adf::Held]) -> Option<String> {
    if held.is_empty() {
        return None;
    }
    let parts: Vec<String> = held.iter().map(held_part).collect();
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    Some(format!("Holds {}. Edit in the browser.", and_list(&parts)))
}

fn held_part(held: &adf::Held) -> String {
    match held {
        adf::Held::Formatting => "formatting".to_string(),
        adf::Held::Kind(name) => {
            let name = name.to_lowercase();
            format!("{} {name}", a_or_an(&name))
        }
    }
}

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
pub fn epic_screen_fields(key: &str, status: &str, names: &[&str]) -> String {
    format!(
        "Jira asks for {} to move {key} to {status}.",
        names.join(", ")
    )
}

#[must_use]
pub fn epic_change_refused_fields(key: &str, status: &str, names: &[&str], code: u16) -> String {
    let asked = epic_screen_fields(key, status, names);
    content_not_saved(key, STATUS_LABEL, &format!("{asked} (HTTP {code})"))
}

#[must_use]
pub fn keys_label(hints: &[KeyHint]) -> String {
    let parts: Vec<String> = hints
        .iter()
        .map(|hint| format!("{} {}", hint.key, hint.action))
        .collect();
    format!("{KEYS_LABEL}: {}", parts.join(", "))
}

#[must_use]
pub fn updated_line(updated: i64, now: i64) -> String {
    if now.saturating_sub(updated) < 60 {
        UPDATED_JUST_NOW.to_string()
    } else {
        format!("Updated {} ago", age(updated, now))
    }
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
        JiraError::Status { code, .. } | JiraError::Plain { code, .. } => format!("HTTP {code}"),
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
    match (error.status_code(), error.reason()) {
        (Some(code), Some(reason)) => format!("Jira answered with {code} {reason}"),
        (Some(code), None) => format!("Jira answered with {code}"),
        (None, _) => ISSUES_NOT_REACHED.to_string(),
    }
}

#[must_use]
pub fn filter_refusal_line(error: &JiraError) -> String {
    refusal_line(error, SEARCH_NOT_ANSWERED)
}

#[must_use]
pub fn people_refusal_line(error: &JiraError) -> String {
    refusal_line(error, PEOPLE_NOT_LISTED)
}

fn refusal_line(error: &JiraError, plain: &str) -> String {
    match error {
        JiraError::Status { messages, .. } => messages
            .first()
            .filter(|message| !message.trim().is_empty())
            .map_or_else(|| plain.to_owned(), Clone::clone),
        JiraError::RateLimited { .. } => FILTER_THROTTLED.to_owned(),
        JiraError::Plain { .. }
        | JiraError::Unreachable
        | JiraError::NoSuchHost
        | JiraError::Decode(_) => plain.to_owned(),
    }
}

#[must_use]
pub fn board_option(name: &str, scrum: bool) -> String {
    format!("{name}{}", board_kind(scrum))
}

#[must_use]
pub fn board_kind(scrum: bool) -> String {
    let kind = if scrum { "Scrum" } else { "Kanban" };
    format!(" \u{b7} {kind}")
}

#[must_use]
pub fn board_name(name: &str) -> String {
    format!("Jira board {name}")
}

#[must_use]
pub fn board_picker_label(line: &str) -> String {
    format!("{line}. Choose a board")
}

#[must_use]
pub fn sprint_suffix(sprint: &str) -> String {
    format!(" \u{b7} {sprint}")
}

#[must_use]
pub fn sprint_end_suffix(date: &str) -> String {
    format!(", ends {date}")
}

#[must_use]
pub fn sprint_empty(sprint: &str) -> String {
    format!("No issue in {sprint} is in a board column yet")
}

#[must_use]
pub fn sprint_starts(day: &str) -> String {
    format!("starts {day}")
}

#[must_use]
pub fn sprint_ends(day: &str) -> String {
    format!("ends {day}")
}

pub const SPRINT_SECTION_EMPTY: &str = "No issues in the sprint yet";

fn is_open(extent: Extent) -> Option<bool> {
    match extent {
        Extent::Unread => None,
        Extent::Open => Some(true),
        Extent::Whole => Some(false),
    }
}

#[must_use]
pub fn issue_tally(matched: Option<usize>, loaded: usize, extent: Extent) -> String {
    let Some(open) = is_open(extent) else {
        return NO_COUNT.to_owned();
    };
    if loaded == 0 {
        return if open { "0+ issues" } else { "0 issues" }.to_owned();
    }
    let total = counted(loaded, open);
    let noun = if total == "1" { "issue" } else { "issues" };
    match matched {
        Some(matched) => format!("{} of {total} {noun}", grouped(matched)),
        None => format!("{total} {noun}"),
    }
}

#[must_use]
pub fn column_cards(name: &str) -> String {
    format!("{name} cards")
}

#[must_use]
pub fn column_tally(matched: Option<usize>, loaded: usize, extent: Extent) -> String {
    let Some(open) = is_open(extent) else {
        return NO_COUNT.to_owned();
    };
    match matched {
        Some(matched) if loaded > 0 => {
            format!("{} of {}", grouped(matched), counted(loaded, open))
        }
        _ => counted(loaded, open),
    }
}

#[must_use]
pub fn tab_tally(loaded: usize, extent: Extent) -> String {
    match extent {
        Extent::Unread => NO_COUNT.to_owned(),
        Extent::Open => counted(loaded, true),
        Extent::Whole => grouped(loaded),
    }
}

#[must_use]
pub fn category_tally(count: usize, extent: Extent) -> String {
    match extent {
        Extent::Unread => NO_COUNT.to_owned(),
        Extent::Open => counted(count, true),
        Extent::Whole => grouped(count),
    }
}

pub const KANBAN_BACKLOG_EMPTY: &str = "The backlog is empty. Every open issue is on the board.";

#[must_use]
pub fn kanban_backlog_line(rows: usize, names: &[&str], extent: Extent) -> String {
    let statuses = if names.len() == 1 {
        "status"
    } else {
        "statuses"
    };
    format!(
        "{} in the {} {statuses}, in the order Jira ranks them.",
        issues_counted(rows, extent != Extent::Whole),
        and_list(names)
    )
}

#[must_use]
pub fn backlog_tab_label(count: Option<&str>) -> String {
    count.map_or_else(|| BACKLOG.to_owned(), |count| format!("{BACKLOG}, {count}"))
}

#[must_use]
pub fn more_labels(more: usize) -> String {
    format!("+{more}")
}

#[must_use]
pub fn card_label(card: &[Option<&str>]) -> String {
    card.iter()
        .flatten()
        .copied()
        .collect::<Vec<_>>()
        .join(", ")
}

#[must_use]
pub fn epics_failure_line(error: &JiraError) -> String {
    let status = issues_failure_line(error);
    match jiras_message(error) {
        Some(text) => format!("{status}: {text}"),
        None => status,
    }
}

fn jiras_message(error: &JiraError) -> Option<&str> {
    jiras_messages(error).next()
}

fn jiras_messages(error: &JiraError) -> impl Iterator<Item = &str> {
    let (messages, fields): (&[String], &[FieldError]) = match error {
        JiraError::Status {
            messages, fields, ..
        }
        | JiraError::RateLimited {
            messages, fields, ..
        } => (messages, fields),
        JiraError::Plain { .. }
        | JiraError::Unreachable
        | JiraError::NoSuchHost
        | JiraError::Decode(_) => (&[], &[]),
    };
    messages
        .iter()
        .chain(fields.iter().map(|field| &field.text))
        .map(|text| text.trim())
        .filter(|text| !text.is_empty())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Messages {
    First,
    All,
}

fn answered_code(error: &JiraError) -> Option<u16> {
    match error {
        JiraError::Unreachable | JiraError::NoSuchHost => None,
        JiraError::Decode(_) => Some(200),
        JiraError::Status { code, .. } | JiraError::Plain { code, .. } => Some(*code),
        JiraError::RateLimited { .. } => Some(429),
    }
}

#[must_use]
pub fn answer_status(error: &JiraError) -> String {
    answered_code(error).map_or_else(
        || ISSUES_NOT_REACHED.to_string(),
        |code| format!("HTTP {code}"),
    )
}

#[must_use]
pub fn comments_header(total: u32) -> String {
    format!("{COMMENTS} \u{b7} {total}")
}

#[must_use]
pub fn comment_label(author: &str, age: Option<&str>, edited: bool) -> String {
    let mut label = age.map_or_else(|| author.to_string(), |age| format!("{author}, {age}"));
    if edited {
        label.push_str(", edited");
    }
    label
}

#[must_use]
pub fn http_line(error: &JiraError, messages: Messages) -> String {
    let Some(code) = answered_code(error) else {
        return ISSUES_NOT_REACHED.to_string();
    };
    let text = match messages {
        Messages::First => jiras_message(error).map(str::to_string),
        Messages::All => Some(jiras_messages(error).collect::<Vec<_>>().join("; "))
            .filter(|joined| !joined.is_empty()),
    };
    match text {
        Some(text) => format!("HTTP {code}: {text}"),
        None => format!("HTTP {code}"),
    }
}

#[must_use]
pub fn left_failure_line(field: &str, error: &JiraError, messages: Messages) -> String {
    format!("{field} not saved: {}", http_line(error, messages))
}

#[must_use]
pub fn open_epic_label(key: &str) -> String {
    format!("Open epic {key}")
}

#[must_use]
pub fn open_child_label(key: &str) -> String {
    format!("Open {key}")
}

#[must_use]
pub fn epic_chip_text(key: &str, summary: &str) -> String {
    format!("{key} {summary}").trim_end().to_string()
}

#[must_use]
pub fn browser_failed(url: &str) -> String {
    format!("No browser could be opened. The address is {url}")
}

#[must_use]
pub fn refresh_banner(line: &str) -> String {
    format!("The list could not be refreshed. {line}.")
}

#[must_use]
pub fn no_open_epics(project: &str) -> String {
    format!("No open epics in {project}")
}

#[must_use]
pub fn no_epics(project: &str) -> String {
    format!("No epics in {project}")
}

#[must_use]
pub fn grouped(count: usize) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[must_use]
pub fn epic_count(count: usize, capped: bool) -> String {
    let number = grouped(count);
    if capped {
        format!("{number}+ epics")
    } else if count == 1 {
        format!("{number} epic")
    } else {
        format!("{number} epics")
    }
}

#[must_use]
pub fn progress_text(done: usize, total: usize, cut: bool) -> String {
    format!("{} of {}", grouped(done), counted(total, cut))
}

#[must_use]
pub fn children_done(done: usize, total: usize, cut: bool) -> String {
    format!("{} children done", progress_text(done, total, cut))
}

#[must_use]
pub fn children_label(done: usize, total: usize, cut: bool) -> String {
    format!("{} done", progress_text(done, total, cut))
}

#[must_use]
pub fn progress_label(done: usize, in_progress: usize, total: usize) -> String {
    let waiting = total.saturating_sub(done).saturating_sub(in_progress);
    format!("{done} done, {in_progress} in progress, {waiting} to do")
}

pub const FILTERING: &str = "Filtering…";
pub const SEARCH_NOT_ANSWERED: &str = "Jira could not answer this search.";
pub const FILTER_THROTTLED: &str = "Jira answered 429.";
pub const LOAD_MORE: &str = "Load more";
pub const TRY_AGAIN: &str = "Try again";
pub const TYPE_BUTTON: &str = "Type";
pub const ASSIGNEE_BUTTON: &str = "Assignee";
pub const LOADING_PEOPLE: &str = "Loading people…";
pub const NO_PERSON_MATCHES: &str = "No person matches.";
pub const PEOPLE_NOT_LISTED: &str = "Jira could not list the people.";
pub const PEOPLE_PAST_THE_LIMIT: &str = "This project has more people than the app can list.";
pub const SEARCH_ISSUES: &str = "Search issues";
pub const SEARCH_PLACEHOLDER: &str = "Search";

#[must_use]
pub fn exact_issues(count: usize) -> String {
    if count == 1 {
        "1 issue".to_owned()
    } else {
        format!("{} issues", grouped(count))
    }
}

#[must_use]
pub fn counted(count: usize, cut: bool) -> String {
    if cut {
        format!("{}+", grouped(count))
    } else {
        grouped(count)
    }
}

#[must_use]
pub fn issues_counted(count: usize, cut: bool) -> String {
    if cut {
        format!("{}+ issues", grouped(count))
    } else {
        exact_issues(count)
    }
}

#[must_use]
pub fn cut_off_line(rows: usize) -> String {
    format!("{} shown. Jira has more.", grouped(rows))
}

#[must_use]
pub fn page_failed_line(rows: usize) -> String {
    format!("{} shown. A page did not load.", grouped(rows))
}

#[must_use]
pub fn load_more_name(rows: usize) -> String {
    format!("{LOAD_MORE}: {} shown, Jira has more", grouped(rows))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListPlace<'a> {
    Sprint(&'a str),
    Backlog,
    Board,
}

impl ListPlace<'_> {
    fn words(self) -> String {
        match self {
            Self::Sprint(name) => format!("in {name}"),
            Self::Backlog => "in the Backlog".to_owned(),
            Self::Board => "on the board".to_owned(),
        }
    }
}

#[must_use]
pub fn load_more_in(place: ListPlace<'_>, rows: usize) -> String {
    format!(
        "{LOAD_MORE} {}: {} shown, Jira has more",
        place.words(),
        grouped(rows)
    )
}

#[must_use]
pub fn try_again_in(place: ListPlace<'_>, rows: usize) -> String {
    format!(
        "{TRY_AGAIN} {}: {} shown, a page did not load",
        place.words(),
        grouped(rows)
    )
}

#[must_use]
pub fn type_button(names: &[&str]) -> String {
    picker_button(TYPE_BUTTON, names)
}

#[must_use]
pub fn assignee_button(names: &[&str]) -> String {
    picker_button(ASSIGNEE_BUTTON, names)
}

fn picker_button(label: &str, names: &[&str]) -> String {
    if names.is_empty() {
        label.to_owned()
    } else {
        format!("{label}: {}", names.join(", "))
    }
}

#[must_use]
pub fn issue_count(count: usize) -> String {
    if count == 1 {
        "1 issue".to_string()
    } else {
        format!("{count} issues")
    }
}

#[must_use]
pub fn category_label(category: Category) -> &'static str {
    match category {
        Category::InProgress => "In progress",
        Category::ToDo => "To do",
        Category::Unknown => "Unknown category",
        Category::Done => "Done",
    }
}

#[must_use]
pub fn age(updated: i64, now: i64) -> String {
    let seconds = now.saturating_sub(updated);
    if seconds < 60 {
        return "now".to_string();
    }
    let days = seconds / 86_400;
    if days <= 7 {
        return up_to_days(seconds);
    }
    if days < 365 {
        return format!("{}w", days / 7);
    }
    format!("{}y", days / 365)
}

#[must_use]
pub fn backlog_age(updated: i64, now: i64) -> String {
    let seconds = now.saturating_sub(updated);
    if seconds < 60 {
        JUST_NOW.to_string()
    } else {
        up_to_days(seconds)
    }
}

fn up_to_days(seconds: i64) -> String {
    let minutes = seconds / 60;
    if minutes < 60 {
        return format!("{minutes}m");
    }
    let hours = seconds / 3_600;
    if hours < 24 {
        return format!("{hours}h");
    }
    format!("{}d", seconds / 86_400)
}

#[must_use]
pub fn epic_age(updated: i64, now: i64) -> String {
    if now.saturating_sub(updated) < 60 {
        JUST_NOW.to_string()
    } else {
        age(updated, now)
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

#[must_use]
pub fn card_cannot_move(key: &str, from: &str, to: &str) -> String {
    format!("{key} cannot move from {from} to {to}")
}

#[must_use]
pub fn card_screen_fields(key: &str, status: &str, names: &[&str]) -> String {
    format!("{key} needs {} to move to {status}", names.join(", "))
}

#[must_use]
pub fn card_move_failed(key: &str, error: &JiraError) -> String {
    match error {
        JiraError::Unreachable | JiraError::NoSuchHost => {
            format!("Could not move {key}: {ISSUES_NOT_REACHED}.")
        }
        other => format!("Could not move {key} ({}).", failure_detail(other)),
    }
}

fn read_detail(error: &JiraError) -> String {
    match error {
        JiraError::Unreachable | JiraError::NoSuchHost => ISSUES_NOT_REACHED.to_owned(),
        other => failure_detail(other),
    }
}

#[must_use]
pub fn move_unconfirmed(key: &str, error: &JiraError) -> String {
    let detail = read_detail(error);
    format!("The move of {key} could not be confirmed ({detail}).")
}

#[must_use]
pub fn board_moved_one(key: &str, column: &str) -> String {
    format!("{key} moved to {column}")
}

#[must_use]
pub fn board_moved_many(count: usize, column: &str) -> String {
    format!("{} issues moved to {column}", grouped(count))
}

#[must_use]
pub fn board_move_unread(key: &str, error: &JiraError) -> String {
    let detail = read_detail(error);
    format!("{key} moved in Jira, but the app could not read it back ({detail}).")
}

#[must_use]
pub fn board_moves_failed(failed: usize, total: usize, keys: &[&str]) -> String {
    format!(
        "{} of {} issues did not move: {}",
        grouped(failed),
        grouped(total),
        keys.join(", ")
    )
}

pub const MOVE_TO_BOARD: &str = "Move to board";

#[must_use]
pub fn move_row_to_board(key: &str) -> String {
    format!("Move {key} to board")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtherFields {
    Quoted,
    Ignored,
    Joined,
}

#[must_use]
pub fn not_saved(key: &str, field_id: &str, field_name: &str, error: &JiraError) -> Option<String> {
    failure_reason(field_id, error, OtherFields::Quoted)
        .map(|reason| content_not_saved(key, field_name, &reason))
}

#[must_use]
pub fn content_not_saved(key: &str, field_name: &str, reason: &str) -> String {
    format!("{key} {field_name} not saved: {reason}")
}

#[must_use]
pub fn failure_reason(field_id: &str, error: &JiraError, others: OtherFields) -> Option<String> {
    if error.status_code() == Some(401) {
        return None;
    }
    Some(match error {
        JiraError::Status {
            code,
            messages,
            fields,
        } => keyed_message(field_id, messages, fields, others).map_or_else(
            || format!("Jira answered {code}."),
            |message| format!("{message} (HTTP {code})"),
        ),
        JiraError::Plain { code, .. } => format!("Jira answered {code}."),
        JiraError::RateLimited { .. } => "Jira answered 429.".to_string(),
        JiraError::Unreachable | JiraError::NoSuchHost | JiraError::Decode(_) => {
            NO_RESPONSE.to_string()
        }
    })
}

fn keyed_message(
    field_id: &str,
    messages: &[String],
    fields: &[FieldError],
    others: OtherFields,
) -> Option<String> {
    let filled = |text: &str| Some(text.trim().to_string()).filter(|text| !text.is_empty());
    match others {
        OtherFields::Joined => return joined_message(field_id, messages, fields),
        OtherFields::Quoted | OtherFields::Ignored => {}
    }
    fields
        .iter()
        .filter(|field| field.id == field_id)
        .find_map(|field| filled(&field.text))
        .or_else(|| messages.iter().find_map(|message| filled(message)))
        .or_else(|| {
            fields
                .iter()
                .filter(|field| others == OtherFields::Quoted && field.id != field_id)
                .find_map(|field| filled(&field.text).map(|text| format!("{}: {text}", field.id)))
        })
}

fn joined_message(field_id: &str, messages: &[String], fields: &[FieldError]) -> Option<String> {
    let own = fields
        .iter()
        .filter(|field| field.id == field_id)
        .map(|field| field.text.trim().to_owned());
    let general = messages.iter().map(|message| message.trim().to_owned());
    let rest = fields
        .iter()
        .filter(|field| field.id != field_id && !field.text.trim().is_empty())
        .map(|field| format!("{}: {}", field.id, field.text.trim()));
    let parts: Vec<String> = own
        .chain(general)
        .chain(rest)
        .filter(|part| !part.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join("; "))
}

#[must_use]
pub fn pill_name(pill: Pill) -> &'static str {
    match pill {
        Pill::Epic => "Epic",
        Pill::Label => "Label",
        Pill::Assignee => "Assignee",
        Pill::Priority => "Priority",
        Pill::Status => "Status",
    }
}

#[must_use]
pub fn selected_count(count: usize) -> String {
    format!("{} selected", grouped(count))
}

#[must_use]
pub fn pill_empty(pill: Pill) -> &'static str {
    match pill {
        Pill::Epic => "No epics in the loaded issues",
        Pill::Label => "No labels in the loaded issues",
        Pill::Assignee => "No people in the loaded issues",
        Pill::Priority => "No priorities in the loaded issues",
        Pill::Status => "No statuses in the loaded issues",
    }
}

#[must_use]
pub fn pill_search(pill: Pill) -> &'static str {
    match pill {
        Pill::Epic => "Find an epic",
        Pill::Label => "Find a label",
        Pill::Assignee => "Find a person",
        Pill::Priority => "Find a priority",
        Pill::Status => "Find a status",
    }
}

#[must_use]
pub fn nothing_matches(trimmed: &str) -> String {
    format!("Nothing matches \"{trimmed}\"")
}

pub const PALETTE: &str = "Command palette";
pub const PALETTE_COMMANDS: &str = "Commands";
pub const PALETTE_PROJECTS: &str = "Go to project";
pub const PALETTE_COMMAND_PLACEHOLDER: &str = "Type a command";
pub const PALETTE_PROJECT_PLACEHOLDER: &str = "Find a project";
pub const PALETTE_RECENT: &str = "Recent";
pub const PALETTE_HINT: &str = "↑↓ move · Enter run · Esc close";
pub const PALETTE_ISSUES: &str = "Go to issue";
pub const PALETTE_ISSUE_PLACEHOLDER: &str = "Find an issue by key or summary";
pub const PALETTE_ISSUE_HINT: &str = "↑↓ move · Enter open · Esc close";
pub const GO_TO_PROJECT: &str = "Go to project";
pub const GO_TO_ISSUES: &str = "Go to Issues";
pub const GO_TO_EPICS: &str = "Go to Epics";
pub const GO_TO_BOARD: &str = "Go to Board";
pub const GO_TO_BACKLOG: &str = "Go to Backlog";
pub const SHOW_DONE_COMMAND: &str = "Show done";
pub const HIDE_DONE_COMMAND: &str = "Hide done";
pub const SELECT: &str = "Select";
pub const FOCUS_FILTER: &str = "Focus filter";
pub const SWITCH_THEME: &str = "Switch theme";
pub const SIGN_OUT_COMMAND: &str = "Sign out";
pub const CHANGE_STATUS_COMMAND: &str = "Change status";
pub const ASSIGN_COMMAND: &str = "Assign";
pub const CHANGE_PRIORITY_COMMAND: &str = "Change priority";
pub const SET_EPIC_COMMAND: &str = "Set epic";
pub const EDIT_LABELS_COMMAND: &str = "Edit labels";

#[must_use]
pub fn palette_issue_group(key: &str) -> String {
    format!("On {key}")
}

#[must_use]
pub fn palette_searching(project: &str) -> String {
    format!("Searching {project}")
}

#[must_use]
pub fn palette_recent_issues(project: &str) -> String {
    format!("Recently updated in {project}")
}

#[must_use]
pub fn looking_up(key: &str) -> String {
    format!("Looking up {key}…")
}

#[must_use]
pub fn no_issue_under(key: &str) -> String {
    format!("Jira has no issue you can browse under {key}.")
}

#[must_use]
pub fn lookup_failed(key: &str, status: Option<u16>) -> String {
    match status {
        Some(status) => format!("Looking up {key} failed · HTTP {status}"),
        None => format!("Looking up {key} failed"),
    }
}

#[must_use]
pub fn issue_result_label(
    kind: &str,
    key: &str,
    status: &str,
    summary: &str,
    from: Option<&str>,
) -> String {
    let head = if kind.is_empty() {
        key.to_owned()
    } else {
        format!("{kind} {key}")
    };
    let label = format!("{head}, {status}, {summary}");
    match from {
        Some(project) => format!("{label}, {project}"),
        None => label,
    }
}

#[must_use]
pub fn palette_context(key: &str) -> String {
    format!("Issue commands apply to {key}")
}

#[must_use]
pub fn value_label(text: &str, count: usize) -> String {
    format!("{text}, {}", issue_count(count))
}

fn pill_nouns(pill: Pill) -> &'static str {
    match pill {
        Pill::Epic => "epics",
        Pill::Label => "labels",
        Pill::Assignee => "people",
        Pill::Priority => "priorities",
        Pill::Status => "statuses",
    }
}

#[must_use]
pub fn pill_count(pill: Pill, count: usize, mode: LabelMode) -> String {
    let noun = pill_nouns(pill);
    match (pill, mode) {
        (Pill::Label, LabelMode::All) => format!("{count} {noun}, all"),
        _ => format!("{count} {noun}"),
    }
}

pub const DONE_TAG: &str = "Done";
pub const ISSUES_PILL_HINT: &str = "↑↓ move · Enter tick · Esc close";
pub const VALUES_PAST_THE_LIMIT: &str = "there are more than the app can list.";
const ANSWER_NOT_READ: &str = "its answer could not be read.";

#[must_use]
pub fn values_loading(pill: Pill) -> String {
    format!("Reading the {} from Jira…", pill_nouns(pill))
}

#[must_use]
pub fn no_epics_yet(project: &str) -> String {
    format!("{project} has no epics yet.")
}

#[must_use]
pub fn no_values_yet(pill: Pill, project: &str) -> String {
    match pill {
        Pill::Epic => no_epics_yet(project),
        Pill::Label => "Jira lists no labels yet.".to_owned(),
        Pill::Assignee => "Nobody can be assigned yet.".to_owned(),
        Pill::Priority => "Jira lists no priorities.".to_owned(),
        Pill::Status => format!("{project} has no statuses yet."),
    }
}

#[must_use]
pub fn no_value_matches(pill: Pill, text: &str) -> String {
    let noun = match pill {
        Pill::Epic => "epic",
        Pill::Label => "label",
        Pill::Assignee => "person",
        Pill::Priority => "priority",
        Pill::Status => "status",
    };
    format!("No {noun} matches \"{text}\".")
}

#[must_use]
pub fn values_heading(pill: Pill, project: &str, site: &str) -> Option<String> {
    match pill {
        Pill::Epic => Some(format!("Epics of {project}")),
        Pill::Label => Some(format!("Labels of {site}")),
        Pill::Assignee | Pill::Priority | Pill::Status => None,
    }
}

fn values_named(pill: Pill, project: &str, site: &str) -> String {
    match pill {
        Pill::Epic => format!("the epics of {project}"),
        Pill::Label => format!("the labels of {site}"),
        Pill::Assignee => "the people".to_owned(),
        Pill::Priority => "the priorities".to_owned(),
        Pill::Status => format!("the statuses of {project}"),
    }
}

#[must_use]
pub fn values_not_listed(pill: Pill, project: &str, site: &str, reason: &str) -> String {
    format!(
        "Jira could not list {}: {reason}",
        values_named(pill, project, site)
    )
}

#[must_use]
pub fn value_reason(error: &JiraError) -> String {
    let said = |messages: &[String]| {
        messages
            .iter()
            .map(|message| message.trim())
            .find(|message| !message.is_empty())
            .map(str::to_owned)
    };
    match error {
        JiraError::Status { code, messages, .. } => {
            said(messages).unwrap_or_else(|| format!("it answered {code}."))
        }
        JiraError::Plain { code, .. } => format!("it answered {code}."),
        JiraError::RateLimited { messages, .. } => {
            said(messages).unwrap_or_else(|| FILTER_THROTTLED.to_owned())
        }
        JiraError::Unreachable | JiraError::NoSuchHost => NO_RESPONSE.to_owned(),
        JiraError::Decode(_) => ANSWER_NOT_READ.to_owned(),
    }
}

#[must_use]
pub fn same_name_cue(name: &str, account_id: &str) -> String {
    let tail: Vec<char> = account_id.chars().rev().take(6).collect();
    let tail: String = tail.into_iter().rev().collect();
    format!("{name} (…{tail})")
}

#[must_use]
pub fn offers_no_standard_type(key: &str) -> String {
    format!("{key} offers no standard issue type to create.")
}

#[must_use]
pub fn offers_no_child_type(key: &str) -> String {
    format!("{key} offers no issue type that can be created inside an epic.")
}

#[must_use]
pub fn attach_picker_title(project: &str, epic: &str) -> String {
    format!("Add an open {project} issue to {epic}")
}

#[must_use]
pub fn from_epic(key: &str) -> String {
    format!("from {key}")
}

#[must_use]
pub fn candidate_label(kind: &str, key: &str, summary: &str, from: Option<&str>) -> String {
    let named = format!("{kind} {key} {summary}");
    let named = named.trim();
    match from {
        Some(note) => format!("{named}, {note}"),
        None => named.to_owned(),
    }
}

#[must_use]
pub fn candidates_failure_line(error: &JiraError) -> String {
    match error {
        JiraError::Unreachable | JiraError::NoSuchHost => NO_RESPONSE.to_owned(),
        other => http_line(other, Messages::First),
    }
}

#[must_use]
pub fn attach_added(key: &str, epic: &str) -> String {
    format!("{key} added to {epic}")
}

#[must_use]
pub fn attach_unconfirmed(key: &str, epic: &str, error: &JiraError) -> String {
    let status = error.status_code().map_or_else(
        || NO_RESPONSE.trim_end_matches('.').to_owned(),
        |code| code.to_string(),
    );
    format!(
        "{}, but Jira did not confirm it: {status}. Refresh to check.",
        attach_added(key, epic)
    )
}

#[must_use]
pub fn attach_refused(key: &str, epic: &str, error: &JiraError) -> String {
    let messages = match error {
        JiraError::Status {
            code: 400,
            messages,
            fields,
        } => joined_message(PARENT_ID, messages, fields),
        _ => None,
    };
    let reason = messages.unwrap_or_else(|| {
        error.status_code().map_or_else(
            || NO_RESPONSE.to_owned(),
            |code| format!("Jira answered {code}"),
        )
    });
    let reason = reason.trim_end_matches('.');
    format!("Couldn't add {key} to {epic}: {reason}. Your change was undone.")
}

#[must_use]
pub fn remove_child_label(key: &str, epic: &str) -> String {
    format!("Remove {key} from {epic}")
}

#[must_use]
pub fn removed_from(key: &str, epic: &str) -> String {
    format!("{key} removed from {epic}")
}

#[must_use]
pub fn removal_refused(key: &str, epic: &str, reason: &str) -> String {
    format!("Couldn't remove {key} from {epic}: {reason} Your change was undone.")
}

#[must_use]
pub fn removal_kept(key: &str, epic: &str) -> String {
    removal_refused(
        key,
        epic,
        "Jira accepted the removal but still holds the issue in the epic.",
    )
}

#[must_use]
pub fn removal_unconfirmed(key: &str, epic: &str, reason: &str) -> String {
    format!(
        "{}, but Jira did not confirm it: {reason} Refresh to check.",
        removed_from(key, epic)
    )
}

#[must_use]
pub fn removal_reason(error: &JiraError) -> String {
    let said = match error {
        JiraError::Unreachable | JiraError::NoSuchHost => return NO_RESPONSE.to_owned(),
        JiraError::Status {
            messages, fields, ..
        }
        | JiraError::RateLimited {
            messages, fields, ..
        } => first_reason(messages, fields),
        JiraError::Plain { .. } | JiraError::Decode(_) => None,
    };
    let reason = said.unwrap_or_else(|| {
        let code = error.status_code().unwrap_or(200);
        format!("Jira answered {code}")
    });
    format!("{}.", reason.trim_end_matches('.'))
}

fn first_reason(messages: &[String], fields: &[FieldError]) -> Option<String> {
    let said = |text: &str| Some(text.trim().to_owned()).filter(|text| !text.is_empty());
    messages
        .iter()
        .find_map(|message| said(message))
        .or_else(|| {
            fields
                .iter()
                .find_map(|field| said(&field.text).map(|text| format!("{}: {text}", field.id)))
        })
}

#[must_use]
pub fn locked_epic_label(key: &str, summary: &str) -> String {
    let named = format!("{EPIC_FIELD}, read-only: {key} {summary}");
    named.trim_end().to_owned()
}

#[must_use]
pub fn browser_not_in_epic(epic: &str) -> String {
    format!("An issue created in the browser is not in {epic} yet. Add it with Add existing.")
}

pub const REQUIRED_MARK: &str = "*";

pub const SET_IN_BROWSER: &str = "Set in the browser";
pub const SET_BY_JIRA: &str = "Default (set by Jira)";
pub const NO_MATCHES: &str = "No matches";
pub const NONE: &str = "None";
pub const BACKLOG: &str = "Backlog";
pub const ACTIVE_MARK: &str = "active";
pub const NO_DATES_YET: &str = "No dates yet";
pub const ACTIVE_ON_THE_BOARD: &str = "active, on the board";
pub const FURTHER_ACTIVE: &str = "active";
pub const NO_SPRINT_DETAIL: &str = "no sprint";
pub const MOVE_TO: &str = "Move to";
const DROP_TARGET: &str = "drop target";

#[must_use]
pub fn move_to_label(key: &str) -> String {
    format!("{MOVE_TO}, {key}")
}

#[must_use]
pub fn move_menu_title(key: &str) -> String {
    format!("Move {key} to")
}

#[must_use]
pub fn drop_target_label(label: &str) -> String {
    format!("{label}, {DROP_TARGET}")
}

pub const ESC_HINT: &str = "Esc";
pub const SELECTION_BAR: &str = "Selected issues";
pub const MOVE_SELECTION_LABEL: &str = "Move the selected issues to";

#[must_use]
pub fn select_label(key: &str) -> String {
    format!("Select {key}")
}

#[must_use]
pub fn move_many_title(count: usize) -> String {
    format!("Move {} to", drag_count(count))
}

#[must_use]
pub fn drag_count(count: usize) -> String {
    format!("{} issues", grouped(count))
}

#[must_use]
pub fn moved_many_to(count: usize, sprint: &str) -> String {
    format!("Moved {} to {sprint}", drag_count(count))
}

#[must_use]
pub fn moved_many_to_backlog(count: usize) -> String {
    format!("Moved {} to the backlog", drag_count(count))
}

#[must_use]
pub fn many_did_not_move(count: usize) -> String {
    format!(
        "{} did not move. They are back where they were.",
        drag_count(count)
    )
}

#[must_use]
pub fn move_failed(key: &str, former: &str) -> String {
    format!("1 issue did not move. {key} is back in {former}.")
}
pub const ACTIVE_SPRINT: &str = "Active";
pub const LOADING: &str = "Loading…";
pub const NO_PEOPLE_TO_ASSIGN: &str = "No people to assign";
pub const NO_EPICS: &str = "No epics";
pub const NO_SPRINTS: &str = "No sprints";
pub const NO_LABELS: &str = "No labels";
pub const NO_OPTIONS: &str = "No options";
pub const TYPE_TO_SEARCH_PEOPLE: &str = "Type a name to search people";
pub const NO_SCRUM_BOARD: &str = "This project has no scrum board with sprints.";
pub const LABEL_NO_SPACES: &str = "A label can't contain spaces";
pub const CLEAR_LIST: &str = "Clear";
pub const ENTER_TOGGLES: &str = "Enter toggles";
pub const ENTER_CHOOSES: &str = "Enter chooses";

#[must_use]
pub fn create_label(text: &str) -> String {
    format!("Create {text}")
}

#[must_use]
pub fn landing_sprint(key: &str, sprint: &str) -> String {
    format!("Created in {key}. It lands in {sprint}.")
}

#[must_use]
pub fn created_in_sprint(key: &str, sprint: &str) -> String {
    format!("Created {key} in {sprint}.")
}

#[must_use]
pub fn created_in_sprint_hidden(key: &str, sprint: &str) -> String {
    format!("Created {key} in {sprint}. Hidden by the current filters.")
}

#[must_use]
pub fn date_range(from: &str, to: &str) -> String {
    format!("{from} to {to}")
}

#[must_use]
pub fn moved_to(key: &str, sprint: &str) -> String {
    format!("{key} moved to {sprint}")
}

#[must_use]
pub fn moved_to_backlog(key: &str) -> String {
    format!("{key} moved to the backlog")
}

#[must_use]
pub fn must_be_number(name: &str) -> String {
    format!("{name} must be a number")
}

#[must_use]
pub fn must_be_date(name: &str) -> String {
    format!("{name} must be a date as YYYY-MM-DD")
}

#[must_use]
pub fn list_search_label(name: &str) -> String {
    format!("Search {name}")
}

#[must_use]
pub fn field_value_label(name: &str, value: &str) -> String {
    format!("{name}: {value}")
}

#[must_use]
pub fn create_fields_header(key: &str, type_name: &str, required: bool) -> String {
    let article = a_or_an(type_name);
    let head = format!("Fields on the {key} create screen for {article} {type_name}");
    if required {
        format!("{head} · {REQUIRED_MARK} required")
    } else {
        head
    }
}

#[must_use]
pub fn required_field_label(name: &str) -> String {
    format!("{name}, required")
}

#[must_use]
pub fn requires_fields(key: &str, names: &[&str], issue_type: &str) -> String {
    let article = a_or_an(issue_type);
    format!(
        "{key} requires {} on {article} {issue_type}",
        and_list(names)
    )
}

#[must_use]
pub fn cannot_fill(name: &str, issue_type: &str, key: &str) -> String {
    let article = a_or_an(issue_type);
    format!("{name} is required on {article} {issue_type} in {key}, and this app cannot fill it")
}

fn a_or_an(word: &str) -> &'static str {
    let vowel = word
        .chars()
        .next()
        .is_some_and(|first| "aeiou".contains(first.to_ascii_lowercase()));
    if vowel { "an" } else { "a" }
}

#[must_use]
pub fn dialog_heading(project_name: &str, action: &str) -> String {
    format!("{project_name} › {action}")
}

pub const BROWSER_NOT_OPENED: &str = "Jira could not be opened in the browser.";

#[must_use]
pub fn landing_backlog(key: &str) -> String {
    format!("Created in {key}. It lands in the backlog.")
}

#[must_use]
pub fn landing_starts(key: &str, status: &str) -> String {
    format!("Created in {key}. It starts in {status}.")
}

#[must_use]
pub fn created_toast(key: &str) -> String {
    format!("Created {key}.")
}

#[must_use]
pub fn created_in_project(key: &str, project: &str) -> String {
    format!("Created {key} in {project}.")
}

#[must_use]
pub fn created_hidden(key: &str) -> String {
    format!("Created {key}. Hidden by the current filters.")
}

#[must_use]
pub fn answer_text(error: &JiraError) -> String {
    match error {
        JiraError::Status {
            code,
            messages,
            fields,
        } => {
            let mut parts = vec![format!("Jira answered {code}.")];
            parts.extend(
                messages
                    .iter()
                    .map(|message| message.trim().to_owned())
                    .filter(|message| !message.is_empty()),
            );
            parts.extend(
                fields
                    .iter()
                    .map(|field| format!("{}: {}", field.id, field.text)),
            );
            parts.join(" ")
        }
        JiraError::RateLimited { .. } => "Jira answered 429.".to_string(),
        JiraError::Plain { code, line } => format!("Jira answered {code}: {line}"),
        JiraError::Unreachable | JiraError::NoSuchHost => "Jira could not be reached.".to_string(),
        JiraError::Decode(_) => "Jira answered something this app cannot read.".to_string(),
    }
}

#[must_use]
pub fn empty_field_count(count: usize) -> String {
    if count == 1 {
        "1 empty field".to_owned()
    } else {
        format!("{count} empty fields")
    }
}

#[must_use]
pub fn property_label(name: &str, value: &str) -> String {
    format!("{name}: {value}")
}

#[must_use]
pub fn saving_label(label: &str) -> String {
    format!("{label}, saving")
}

#[must_use]
pub fn locked_label(name: &str, value: &str) -> String {
    format!("{name}: {value}, locked. Opens the issue in the browser")
}

#[cfg(test)]
mod tests {
    use crate::state::kept_list::Extent;
    use jira_api::JiraError;

    fn line_of(code: u16, messages: &[&str]) -> String {
        super::filter_refusal_line(&JiraError::status(
            code,
            messages
                .iter()
                .map(|message| (*message).to_owned())
                .collect(),
        ))
    }

    #[test]
    fn a_refused_filter_reads_the_first_message_as_jira_wrote_it() {
        let parser = "Error in the JQL Query: The quoted string is not terminated.";
        for code in [400, 403, 404, 500] {
            assert_eq!(line_of(code, &[parser]), parser, "{code}");
        }
        assert_eq!(line_of(400, &["first", "second"]), "first");
    }

    #[test]
    fn a_refused_filter_without_a_message_reads_the_fallback() {
        for messages in [&[][..], &[""][..], &["  "][..]] {
            assert_eq!(line_of(400, messages), super::SEARCH_NOT_ANSWERED);
        }
        assert_eq!(line_of(503, &[]), super::SEARCH_NOT_ANSWERED);
        let gateway = JiraError::Plain {
            code: 502,
            line: "Bad Gateway".to_owned(),
        };
        assert_eq!(
            super::filter_refusal_line(&gateway),
            super::SEARCH_NOT_ANSWERED
        );
    }

    #[test]
    fn a_lost_connection_reads_the_fallback() {
        for error in [
            JiraError::Unreachable,
            JiraError::NoSuchHost,
            JiraError::Decode("nope".to_owned()),
        ] {
            assert_eq!(
                super::filter_refusal_line(&error),
                super::SEARCH_NOT_ANSWERED,
                "{error:?}"
            );
        }
    }

    #[test]
    fn a_429_reads_the_status_alone() {
        for error in [
            JiraError::rate_limited(Some(1)),
            JiraError::rate_limited(None),
        ] {
            assert_eq!(super::filter_refusal_line(&error), "Jira answered 429.");
        }
    }

    #[test]
    fn the_counts_ends_and_type_button_read_as_the_book_words_them() {
        assert_eq!(super::counted(1000, true), "1,000+");
        assert_eq!(super::counted(472, false), "472");
        assert_eq!(super::issues_counted(2000, true), "2,000+ issues");
        assert_eq!(super::issues_counted(1, false), "1 issue");
        assert_eq!(super::cut_off_line(1000), "1,000 shown. Jira has more.");
        assert_eq!(
            super::page_failed_line(1100),
            "1,100 shown. A page did not load."
        );
        assert_eq!(
            super::load_more_name(1000),
            "Load more: 1,000 shown, Jira has more"
        );
        assert_eq!(super::type_button(&[]), "Type");
        assert_eq!(super::type_button(&["Bug", "Task"]), "Type: Bug, Task");
    }

    #[test]
    fn a_backlog_age_reads_just_now_then_whole_minutes_hours_and_days() {
        let now = 40_000_000;
        for (ago, shown) in [
            (0, "just now"),
            (59, "just now"),
            (60, "1m"),
            (3_599, "59m"),
            (3_600, "1h"),
            (86_399, "23h"),
            (86_400, "1d"),
            (8 * 86_400, "8d"),
            (400 * 86_400, "400d"),
            (-10, "just now"),
        ] {
            assert_eq!(super::backlog_age(now - ago, now), shown, "{ago}");
        }
    }

    #[test]
    fn the_kanban_backlog_line_counts_the_rows_and_names_each_status() {
        for (rows, names, extent, line) in [
            (
                1,
                &["Backlog"][..],
                Extent::Whole,
                "1 issue in the Backlog status, in the order Jira ranks them.",
            ),
            (
                12,
                &["Backlog", "Icebox"][..],
                Extent::Whole,
                "12 issues in the Backlog and Icebox statuses, in the order Jira ranks them.",
            ),
            (
                1_000,
                &["A", "B", "C"][..],
                Extent::Open,
                "1,000+ issues in the A, B and C statuses, in the order Jira ranks them.",
            ),
        ] {
            assert_eq!(super::kanban_backlog_line(rows, names, extent), line);
        }
    }

    #[test]
    fn the_kanban_empty_line_says_why() {
        assert_eq!(
            super::KANBAN_BACKLOG_EMPTY,
            "The backlog is empty. Every open issue is on the board."
        );
    }

    #[test]
    fn a_tally_counts_one_issue_many_with_a_comma_and_an_open_list_as_more() {
        for (rows, extent, count) in [
            (0, Extent::Whole, "0 issues"),
            (0, Extent::Open, "0+ issues"),
            (1, Extent::Whole, "1 issue"),
            (2, Extent::Whole, "2 issues"),
            (1_000, Extent::Whole, "1,000 issues"),
            (1_000, Extent::Open, "1,000+ issues"),
            (1, Extent::Open, "1+ issues"),
            (1_150, Extent::Open, "1,150+ issues"),
            (0, Extent::Unread, "—"),
        ] {
            assert_eq!(super::issue_tally(None, rows, extent), count);
        }
    }

    #[test]
    fn a_filtered_tally_reads_n_of_m_with_the_noun_of_m_and_nothing_of_nothing() {
        for (matched, loaded, extent, count) in [
            (1, 1, Extent::Whole, "1 of 1 issue"),
            (0, 1, Extent::Whole, "0 of 1 issue"),
            (3, 8, Extent::Whole, "3 of 8 issues"),
            (100, 1_000, Extent::Whole, "100 of 1,000 issues"),
            (100, 1_000, Extent::Open, "100 of 1,000+ issues"),
            (1_005, 1_150, Extent::Open, "1,005 of 1,150+ issues"),
            (0, 0, Extent::Whole, "0 issues"),
            (0, 0, Extent::Open, "0+ issues"),
            (3, 0, Extent::Unread, "—"),
        ] {
            assert_eq!(super::issue_tally(Some(matched), loaded, extent), count);
        }
    }

    #[test]
    fn a_column_tally_has_no_noun_and_the_plus_of_an_open_list_sits_on_m() {
        for (matched, loaded, extent, count) in [
            (None, 0, Extent::Whole, "0"),
            (Some(0), 0, Extent::Whole, "0"),
            (None, 1_000, Extent::Whole, "1,000"),
            (Some(100), 1_000, Extent::Whole, "100 of 1,000"),
            (Some(0), 3, Extent::Whole, "0 of 3"),
            (Some(1), 1, Extent::Whole, "1 of 1"),
            (None, 1_000, Extent::Open, "1,000+"),
            (Some(3), 612, Extent::Open, "3 of 612+"),
            (None, 0, Extent::Open, "0+"),
            (Some(3), 5, Extent::Unread, "—"),
        ] {
            assert_eq!(super::column_tally(matched, loaded, extent), count);
        }
    }

    #[test]
    fn the_tab_and_category_counts_carry_the_plus_of_an_open_list_and_a_dash_of_an_unread_one() {
        for (rows, extent, tab) in [
            (0, Extent::Whole, "0"),
            (30, Extent::Whole, "30"),
            (1_300, Extent::Whole, "1,300"),
            (1_000, Extent::Open, "1,000+"),
            (999, Extent::Open, "999+"),
            (0, Extent::Unread, "—"),
        ] {
            assert_eq!(super::tab_tally(rows, extent), tab);
            assert_eq!(super::category_tally(rows, extent), tab);
        }
        assert_eq!(super::backlog_tab_label(None), "Backlog");
        assert_eq!(super::backlog_tab_label(Some("0")), "Backlog, 0");
        assert_eq!(super::more_labels(2), "+2");
    }

    #[test]
    fn a_list_button_names_its_place_and_its_count() {
        use super::ListPlace::{Backlog, Board, Sprint};
        assert_eq!(
            super::load_more_in(Sprint("Sprint 14"), 1_000),
            "Load more in Sprint 14: 1,000 shown, Jira has more"
        );
        assert_eq!(
            super::try_again_in(Backlog, 1_100),
            "Try again in the Backlog: 1,100 shown, a page did not load"
        );
        assert_eq!(
            super::load_more_in(Board, 1_000),
            "Load more on the board: 1,000 shown, Jira has more"
        );
    }

    use super::{
        ISSUES_NOT_REACHED, Messages, NO_DESCRIPTION, age, and_list, browser_failed, cannot_fill,
        epic_age, epic_chip_text, epics_failure_line, http_line, issue_count, issues_failure_line,
        left_failure_line, lock_note, not_saved, not_shown, not_shown_label, refresh_banner,
        requires_fields,
    };
    use super::{
        OtherFields, add_label, content_not_saved, content_required, edit_label, failure_reason,
        open_field_in_browser,
    };
    use super::{removal_kept, removal_reason, removal_refused, removal_unconfirmed};
    use super::{sprint_empty, sprint_end_suffix, sprint_suffix};
    use jira_api::FieldError;

    fn refused(code: u16, messages: &[&str], fields: &[(&str, &str)]) -> JiraError {
        JiraError::Status {
            code,
            messages: messages.iter().map(ToString::to_string).collect(),
            fields: fields
                .iter()
                .map(|(id, text)| FieldError {
                    id: (*id).to_string(),
                    text: (*text).to_string(),
                })
                .collect(),
        }
    }

    #[test]
    fn an_epic_updated_under_a_minute_ago_reads_just_now_and_older_ones_their_age() {
        let now = 1_000_000;

        assert_eq!(epic_age(now, now), "just now");
        assert_eq!(epic_age(now - 59, now), "just now");
        assert_eq!(epic_age(now - 60, now), "1m");
    }

    #[test]
    fn a_dialog_line_takes_an_before_a_vowel_and_a_before_anything_else() {
        assert_eq!(
            requires_fields("EPR", &["Due date"], "Epic"),
            "EPR requires Due date on an Epic"
        );
        assert_eq!(
            requires_fields("CASE1", &["Summary"], "Saga"),
            "CASE1 requires Summary on a Saga"
        );
        assert_eq!(
            cannot_fill("Affected service", "epic", "OPS"),
            "Affected service is required on an epic in OPS, and this app cannot fill it"
        );
    }

    #[test]
    fn the_epic_count_names_one_apart_and_groups_thousands() {
        assert_eq!(super::epic_count(0, false), "0 epics");
        assert_eq!(super::epic_count(1, false), "1 epic");
        assert_eq!(super::epic_count(2, false), "2 epics");
        assert_eq!(super::epic_count(1000, false), "1,000 epics");
        assert_eq!(super::epic_count(1000, true), "1,000+ epics");
        assert_eq!(super::epic_count(1_234_567, false), "1,234,567 epics");
    }

    #[test]
    fn the_progress_texts_count_done_out_of_all() {
        assert_eq!(super::progress_text(1, 3, false), "1 of 3");
        assert_eq!(super::progress_text(412, 1000, true), "412 of 1,000+");
        assert_eq!(super::progress_text(538, 1300, false), "538 of 1,300");
        assert_eq!(
            super::children_done(412, 1000, true),
            "412 of 1,000+ children done"
        );
        assert_eq!(super::children_label(9, 12, false), "9 of 12 done");
        assert_eq!(
            super::progress_label(1, 1, 4),
            "1 done, 1 in progress, 2 to do"
        );
    }

    #[test]
    fn a_content_failure_quotes_its_own_field_or_the_general_message_and_no_other() {
        let cases = [
            (
                refused(400, &["general"], &[("description", "Keyed")]),
                Some("Keyed (HTTP 400)".to_owned()),
            ),
            (
                refused(400, &["general"], &[("summary", "Other")]),
                Some("general (HTTP 400)".to_owned()),
            ),
            (
                refused(400, &[], &[("summary", "Other")]),
                Some("Jira answered 400.".to_owned()),
            ),
            (refused(401, &["no"], &[]), None),
        ];
        for (error, reason) in cases {
            assert_eq!(
                failure_reason("description", &error, OtherFields::Ignored),
                reason,
                "{error:?}"
            );
        }
    }

    #[test]
    fn the_content_words_name_the_field() {
        assert_eq!(
            content_not_saved("CASE-3", "Environment", "Jira answered 503."),
            "CASE-3 Environment not saved: Jira answered 503."
        );
        assert_eq!(content_required("Environment"), "Environment is required.");
        assert_eq!(edit_label("Description"), "Edit Description");
        assert_eq!(add_label("Environment"), "Add Environment");
        assert_eq!(
            open_field_in_browser("Acceptance criteria"),
            "Open Acceptance criteria in browser"
        );
    }

    #[test]
    fn a_failed_save_quotes_the_keyed_message_then_the_general_one_then_names_the_status() {
        let long = "Summary must be less than 255 characters.";
        let gone = "Issue does not exist or you do not have permission to see it.";
        let cases = [
            (
                refused(400, &["general"], &[("summary", long)]),
                format!("{long} (HTTP 400)"),
            ),
            (
                refused(400, &["First general", "Second general"], &[]),
                "First general (HTTP 400)".to_string(),
            ),
            (
                refused(
                    400,
                    &[" "],
                    &[("customfield_10030", "Severity is required.")],
                ),
                "customfield_10030: Severity is required. (HTTP 400)".to_string(),
            ),
            (refused(400, &[], &[]), "Jira answered 400.".to_string()),
            (
                JiraError::Plain {
                    code: 400,
                    line: "<html>".to_string(),
                },
                "Jira answered 400.".to_string(),
            ),
            (refused(404, &[gone], &[]), format!("{gone} (HTTP 404)")),
            (
                JiraError::Plain {
                    code: 503,
                    line: "Service unavailable".to_string(),
                },
                "Jira answered 503.".to_string(),
            ),
            (refused(200, &[], &[]), "Jira answered 200.".to_string()),
            (
                JiraError::rate_limited(None),
                "Jira answered 429.".to_string(),
            ),
            (JiraError::Unreachable, "no response from Jira.".to_string()),
            (JiraError::NoSuchHost, "no response from Jira.".to_string()),
        ];
        for (error, reason) in cases {
            assert_eq!(
                not_saved("CASE-3", "summary", "Summary", &error),
                Some(format!("CASE-3 Summary not saved: {reason}")),
                "{error:?}"
            );
        }
    }

    #[test]
    fn a_401_on_a_save_shows_no_toast() {
        for error in [
            refused(401, &[], &[]),
            JiraError::Plain {
                code: 401,
                line: "x".to_string(),
            },
        ] {
            assert_eq!(not_saved("CASE-3", "summary", "Summary", &error), None);
        }
    }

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
        assert_eq!(ISSUES_NOT_REACHED, "Jira could not be reached");
    }

    #[test]
    fn a_status_error_names_its_code_and_reason() {
        assert_eq!(
            issues_failure_line(&JiraError::status(503, Vec::new())),
            "Jira answered with 503 Service Unavailable"
        );
        assert_eq!(
            issues_failure_line(&JiraError::status(500, Vec::new())),
            "Jira answered with 500 Internal Server Error"
        );
        assert_eq!(
            issues_failure_line(&JiraError::rate_limited(None)),
            "Jira answered with 429 Too Many Requests"
        );
        assert_eq!(
            issues_failure_line(&JiraError::status(599, Vec::new())),
            "Jira answered with 599"
        );
    }

    #[test]
    fn the_banners_wrap_the_failure_line() {
        let error = JiraError::status(500, Vec::new());
        assert_eq!(
            refresh_banner(&issues_failure_line(&error)),
            "The list could not be refreshed. Jira answered with 500 Internal Server Error."
        );
    }

    #[test]
    fn the_epics_failure_line_adds_jiras_first_message_to_the_status() {
        let limited = JiraError::RateLimited {
            retry_after: None,
            messages: vec!["Too many requests.".to_string()],
            fields: Vec::new(),
        };
        let cases = [
            (
                refused(
                    400,
                    &["  ", " No such project. ", "Second."],
                    &[("jql", "Bad query.")],
                ),
                "Jira answered with 400 Bad Request: No such project.",
            ),
            (
                refused(400, &[], &[("jql", "Bad query.")]),
                "Jira answered with 400 Bad Request: Bad query.",
            ),
            (
                refused(400, &[" "], &[]),
                "Jira answered with 400 Bad Request",
            ),
            (
                limited,
                "Jira answered with 429 Too Many Requests: Too many requests.",
            ),
            (
                JiraError::Decode("<html></html>".to_string()),
                ISSUES_NOT_REACHED,
            ),
            (JiraError::Unreachable, ISSUES_NOT_REACHED),
            (JiraError::NoSuchHost, ISSUES_NOT_REACHED),
        ];
        for (error, line) in cases {
            assert_eq!(epics_failure_line(&error), line, "{error:?}");
        }
    }

    #[test]
    fn a_refusal_with_no_messages_and_one_field_text_shows_that_text_in_every_line() {
        let text = "Severity is required.";
        let error = refused(400, &[], &[("customfield_10050", text)]);

        assert_eq!(
            http_line(&error, Messages::First),
            "HTTP 400: Severity is required."
        );
        assert_eq!(
            http_line(&error, Messages::All),
            "HTTP 400: Severity is required."
        );
        assert_eq!(
            epics_failure_line(&error),
            "Jira answered with 400 Bad Request: Severity is required."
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
            let line = issues_failure_line(&error);
            assert!(!refresh_banner(&line).contains(secret));
        }
    }

    #[test]
    fn the_count_reads_one_issue_and_many_issues() {
        assert_eq!(issue_count(0), "0 issues");
        assert_eq!(issue_count(1), "1 issue");
        assert_eq!(issue_count(9), "9 issues");
    }

    #[test]
    fn the_age_rounds_down_at_every_bound() {
        let now = 10_000_000_000;
        let before = |seconds: i64| age(now - seconds, now);
        assert_eq!(before(0), "now");
        assert_eq!(before(59), "now");
        assert_eq!(before(60), "1m");
        assert_eq!(before(59 * 60 + 59), "59m");
        assert_eq!(before(3_600), "1h");
        assert_eq!(before(23 * 3_600 + 59 * 60), "23h");
        assert_eq!(before(86_400), "1d");
        assert_eq!(before(7 * 86_400), "7d");
        assert_eq!(before(8 * 86_400), "1w");
        assert_eq!(before(364 * 86_400), "52w");
        assert_eq!(before(365 * 86_400), "1y");
        assert_eq!(before(-30), "now");
    }

    #[test]
    fn the_http_line_names_the_code_and_jiras_first_message() {
        let not_found = JiraError::status(
            404,
            vec!["Issue does not exist or you do not have permission to see it.".to_string()],
        );
        assert_eq!(
            http_line(&not_found, Messages::First),
            "HTTP 404: Issue does not exist or you do not have permission to see it."
        );
        let limited = JiraError::RateLimited {
            retry_after: None,
            messages: vec!["Too many requests.".to_string()],
            fields: Vec::new(),
        };
        assert_eq!(
            http_line(&limited, Messages::First),
            "HTTP 429: Too many requests."
        );
        assert_eq!(
            http_line(
                &refused(400, &[], &[("jql", "Bad query.")]),
                Messages::First
            ),
            "HTTP 400: Bad query."
        );
    }

    #[test]
    fn the_http_line_joins_every_message_only_when_asked() {
        let two = refused(400, &["One."], &[("summary", "Two.")]);

        assert_eq!(http_line(&two, Messages::First), "HTTP 400: One.");
        assert_eq!(http_line(&two, Messages::All), "HTTP 400: One.; Two.");
    }

    #[test]
    fn the_http_line_is_the_code_alone_when_jira_gave_no_readable_message() {
        for (error, line) in [
            (JiraError::status(500, Vec::new()), "HTTP 500"),
            (JiraError::status(502, vec!["  ".to_string()]), "HTTP 502"),
            (JiraError::rate_limited(Some(1)), "HTTP 429"),
            (
                JiraError::Decode("<html>secret-token</html>".to_string()),
                "HTTP 200",
            ),
        ] {
            assert_eq!(http_line(&error, Messages::First), line);
            assert_eq!(http_line(&error, Messages::All), line);
        }
    }

    #[test]
    fn the_http_line_says_jira_could_not_be_reached_with_no_code() {
        assert_eq!(
            http_line(&JiraError::Unreachable, Messages::First),
            ISSUES_NOT_REACHED
        );
        assert_eq!(
            http_line(&JiraError::NoSuchHost, Messages::All),
            ISSUES_NOT_REACHED
        );
    }

    #[test]
    fn a_left_save_line_names_the_field_before_the_http_line() {
        let error = refused(400, &[], &[("summary", "Summary must be less than 255.")]);

        assert_eq!(
            left_failure_line("Title", &error, Messages::First),
            "Title not saved: HTTP 400: Summary must be less than 255."
        );
    }

    #[test]
    fn the_chip_text_joins_the_key_and_summary() {
        assert_eq!(
            epic_chip_text("CASE-12", "Intake revamp"),
            "CASE-12 Intake revamp"
        );
        assert_eq!(epic_chip_text("CASE-12", ""), "CASE-12");
    }

    #[test]
    fn the_required_line_joins_the_names_and_names_the_project_and_type() {
        assert_eq!(
            requires_fields("CASE", &["Severity"], "Bug"),
            "CASE requires Severity on a Bug"
        );
        assert_eq!(
            requires_fields("CASE", &["Summary", "Severity"], "Bug"),
            "CASE requires Summary and Severity on a Bug"
        );
        assert_eq!(
            requires_fields("CASE", &["Summary", "Description", "Severity"], "Bug"),
            "CASE requires Summary, Description and Severity on a Bug"
        );
    }

    #[test]
    fn the_lock_explanation_names_the_field_type_and_project() {
        assert_eq!(
            cannot_fill("Affected service", "Bug", "OPS"),
            "Affected service is required on a Bug in OPS, and this app cannot fill it"
        );
    }

    fn note_of(case: &str) -> Option<String> {
        let document = jira_api::local_jira::descriptions::document(case).unwrap();
        match adf::to_view(Some(&document)) {
            adf::DescriptionView::Empty => None,
            adf::DescriptionView::Shown(shown) => lock_note(&shown.held),
        }
    }

    #[test]
    fn the_lock_note_lists_what_each_case_holds_in_document_order() {
        let cases = [
            ("panel_table_image", "a panel, a table and an image"),
            ("two_images", "an image"),
            ("nested", "an image and a panel"),
            ("unsupported_marks", "formatting"),
            ("mixed", "a panel, formatting and an image"),
            ("inline_nodes", "an emoji and a status"),
            (
                "other_kinds",
                "a link card, an expand, a layout, a decision and a some new node",
            ),
            ("large", "a panel"),
            (
                "every_named_kind",
                "a panel, a table, an image, a link card, an emoji, a status, a date, a macro, \
                 an unknown widget, an expand, a layout and a decision",
            ),
            ("formatting_outside_the_subset", "formatting"),
            ("deeply_nested", "an image"),
        ];
        for (case, held) in cases {
            assert_eq!(
                note_of(case),
                Some(format!("Holds {held}. Edit in the browser.")),
                "{case}"
            );
        }
    }

    #[test]
    fn formatting_takes_no_article_wherever_it_stands() {
        let held = [adf::Held::Formatting, adf::Held::Kind("Panel".to_owned())];
        assert_eq!(
            lock_note(&held).as_deref(),
            Some("Holds formatting and a panel. Edit in the browser.")
        );
    }

    #[test]
    fn a_description_that_holds_nothing_has_no_lock_note() {
        assert_eq!(lock_note(&[]), None);
        for case in [
            "supported_only",
            "links_and_mentions",
            "blank_paragraph",
            "empty_document",
        ] {
            assert_eq!(note_of(case), None, "{case}");
        }
    }

    #[test]
    fn a_placeholder_reads_its_name_in_a_block_and_in_a_sentence() {
        assert_eq!(not_shown("Panel"), "Panel is not shown here.");
        assert_eq!(not_shown_label("Emoji"), "Emoji, not shown here");
        assert_eq!(NO_DESCRIPTION, "No description.");
    }

    #[test]
    fn the_browser_failure_names_the_address() {
        assert_eq!(
            browser_failed("https://acme.atlassian.net/browse/CASE-3"),
            "No browser could be opened. The address is https://acme.atlassian.net/browse/CASE-3"
        );
    }

    #[test]
    fn a_removal_reason_is_jiras_first_message_ending_in_one_full_stop() {
        let status =
            |code, messages: &[&str], fields: &[(&str, &str)]| refused(code, messages, fields);
        let limited = |messages: &[&str]| JiraError::RateLimited {
            retry_after: None,
            messages: messages.iter().map(|text| (*text).to_owned()).collect(),
            fields: Vec::new(),
        };
        for (error, reason) in [
            (
                status(400, &["Try later", "Second."], &[("parent", "Locked.")]),
                "Try later.",
            ),
            (status(400, &[], &[("parent", "Locked")]), "parent: Locked."),
            (
                status(400, &["  "], &[("parent", " "), ("summary", "Bad...")]),
                "summary: Bad.",
            ),
            (status(403, &["You cannot edit."], &[]), "You cannot edit."),
            (status(404, &["Gone"], &[]), "Gone."),
            (status(400, &[], &[]), "Jira answered 400."),
            (status(500, &[], &[]), "Jira answered 500."),
            (status(200, &[], &[]), "Jira answered 200."),
            (
                JiraError::Plain {
                    code: 502,
                    line: "<html>".to_owned(),
                },
                "Jira answered 502.",
            ),
            (limited(&[]), "Jira answered 429."),
            (limited(&["Slow down"]), "Slow down."),
            (JiraError::Decode("x".to_owned()), "Jira answered 200."),
            (JiraError::Unreachable, "no response from Jira."),
            (JiraError::NoSuchHost, "no response from Jira."),
        ] {
            assert_eq!(removal_reason(&error), reason, "{error:?}");
        }
    }

    #[test]
    fn the_removal_toasts_name_the_issue_the_epic_and_the_reason() {
        assert_eq!(
            removal_refused("CASE-12", "CASE-100", "Jira answered 500."),
            "Couldn't remove CASE-12 from CASE-100: Jira answered 500. Your change was undone."
        );
        assert_eq!(
            removal_kept("CASE-12", "CASE-100"),
            "Couldn't remove CASE-12 from CASE-100: Jira accepted the removal but still holds the issue in the epic. Your change was undone."
        );
        assert_eq!(
            removal_unconfirmed("CASE-12", "CASE-100", "no response from Jira."),
            "CASE-12 removed from CASE-100, but Jira did not confirm it: no response from Jira. Refresh to check."
        );
    }

    #[test]
    fn a_sprint_suffix_names_the_sprint_and_its_end_suffix_names_the_day() {
        assert_eq!(sprint_suffix("Sprint 14"), " \u{b7} Sprint 14");
        assert_eq!(sprint_end_suffix("Nov 28"), ", ends Nov 28");
    }

    #[test]
    fn the_empty_sprint_line_names_the_sprint() {
        assert_eq!(
            sprint_empty("Sprint 14"),
            "No issue in Sprint 14 is in a board column yet"
        );
    }

    #[test]
    fn the_board_move_lines_name_the_issue_and_what_stopped_it() {
        let refused = JiraError::status(503, Vec::new());
        assert_eq!(
            super::card_cannot_move("OPS-1", "Done", "To Do"),
            "OPS-1 cannot move from Done to To Do"
        );
        assert_eq!(
            super::card_screen_fields("OPS-2", "Done", &["Resolution", "Fix versions"]),
            "OPS-2 needs Resolution, Fix versions to move to Done"
        );
        for (error, failed, unconfirmed) in [
            (
                refused,
                "Could not move OPS-1 (HTTP 503).",
                "The move of OPS-1 could not be confirmed (HTTP 503).",
            ),
            (
                JiraError::Decode("bad".to_owned()),
                "Could not move OPS-1 (HTTP 200, Jira's answer could not be read).",
                "The move of OPS-1 could not be confirmed (HTTP 200, Jira's answer could not be read).",
            ),
            (
                JiraError::Unreachable,
                "Could not move OPS-1: Jira could not be reached.",
                "The move of OPS-1 could not be confirmed (Jira could not be reached).",
            ),
        ] {
            assert_eq!(super::card_move_failed("OPS-1", &error), failed);
            assert_eq!(super::move_unconfirmed("OPS-1", &error), unconfirmed);
        }
    }
}
