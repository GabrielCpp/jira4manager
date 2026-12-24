use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use crate::local_jira::jql::{self, Field, JqlError, Order, OrderField, Query};
use crate::model::Person;
use crate::port::{GO_TO_ISSUE_LIMIT, MOVE_LIMIT};
use crate::text::words;
use crate::time::{civil_from_days, days_from_civil};

pub const MANAGER_ID: &str = "5b10ac8d82e05b22cc7d4ef5";
pub const RILEY_ID: &str = "fake-riley-0001";
pub const SAM_ID: &str = "fake-sam-0001";
pub const BLANK_NAMED_ID: &str = "fake-blank-0001";
pub const MANAGER_NAME: &str = "Ana Ruiz";
pub const MANAGER_EMAIL: &str = "ana.ruiz@acme-labs.test";

const ISSUE_BASE_URL: &str = "https://fake-jira.test/rest/api/3/issue";
const MISSING_PROJECT_ID: &str = "The projectId parameter is required.";
const COMMENT_PAGE_CAP: usize = 5000;
const MISSING_ISSUE: &str = "Issue does not exist or you do not have permission to see it.";
const NO_BACKLOG: &str = "The board does not support a backlog.";
const UNREADABLE_BACKLOG: &str = "The backlog could not be read.";
const MISSING_FILTER: &str = "The selected filter is not available to you, perhaps it has been deleted or had its permissions changed.";
const MISSING_BOARD: &str = "Board does not exist or you do not have permission to see it.";
const MISSING_SPRINT: &str = "Sprint does not exist or you do not have permission to see it.";
const TOO_MANY_ISSUES: &str = "Cannot move more than 50 issues at once.";
const BACKLOG_DESTINATION: &str = "backlog";
const MOVE_LIMITED: &str = "The move was rate limited.";
const MOVE_FAILED: &str = "The issues could not be moved.";
const SPRINT_FIELD: &str = "cf[Sprint]";
const UNBOUNDED: &str =
    "Unbounded JQL queries are not allowed here. Please add a search restriction to your query.";
const SUMMARY_LIMIT: usize = 255;
const NOT_A_DOCUMENT: &str = "Operation value must be an Atlassian Document";
const BAD_TOKEN: &str = "The provided next page token is invalid or expired.";
const TYPE_INVALID: &str = "The issue type selected is invalid.";
const PHANTOM_ID_BASE: usize = 30_000;
const BAD_PAYLOAD: &str =
    "Invalid request payload. Refer to the REST API documentation and try again.";
const DEFAULT_PAGE: usize = 50;
const GROUP_PAGE_FAILED: &str = "The page could not be read.";
const PAGE_WAIT_SECONDS: u64 = 2;
const PEOPLE_TIMEOUT: &str = "Jira did not answer in time.";
const PEOPLE_PAGE: usize = 50;
pub const PHANTOM_ACCOUNT: &str = "phantom-account";
const TODO_LIMITED: &str = "Rate limit exceeded.";
pub const FAKE_EPOCH: i64 = days_from_civil(2026, 11, 19) * 86_400 + 9 * 3_600;

const PRIORITIES: [(&str, &str); 6] = [
    ("1", "Highest"),
    ("2", "High"),
    ("3", "Medium"),
    ("4", "Low"),
    ("5", "Lowest"),
    ("6", "Trivial"),
];
const STANDARD_PRIORITIES: usize = 5;
const PICKER_BUSY: &str = "Jira is still busy.";

const TYPES: [(&str, i32); 5] = [
    ("Bug", 0),
    ("Story", 0),
    ("Task", 0),
    ("Epic", 1),
    ("Sub-task", -1),
];

const SEVERITIES: [&str; 4] = ["S1 Critical", "S2 Major", "S3 Minor", "S4 Trivial"];
const BROWSERS: [&str; 4] = ["Chrome", "Firefox", "Safari", "Edge"];
const REGIONS: [&str; 4] = ["EMEA", "APAC", "Americas", "Nordics"];
const ESCALATIONS: [&str; 3] = ["Routine", "Urgent", "Critical"];
const DEFAULT_PRIORITY: &str = "Medium";

const CASE_FLOW: [(&str, &str); 4] = [
    ("To Do", "new"),
    ("In Progress", "indeterminate"),
    ("In Review", "indeterminate"),
    ("Done", "done"),
];
const PORTAL_FLOW: [(&str, &str); 4] = [
    ("Backlog", "new"),
    ("To Do", "new"),
    ("In Progress", "indeterminate"),
    ("Done", "done"),
];
const OPS_FLOW: [(&str, &str); 3] = [
    ("To Do", "new"),
    ("In Progress", "indeterminate"),
    ("Done", "done"),
];
const SQUAD_ORDINAL: u32 = 20;
const SQUAD_SPRINT: u32 = 101;
const SQUAD_SCRUM_BOARD: u32 = 4;
const SQUAD_FLOW_BOARD: u32 = 5;
const SQUAD_LITE_BOARD: u32 = 6;
const BOARD_LIST_FAILED: &str = "The board list could not be read.";

pub(super) const LEADING: [&str; 5] = [
    "summary!",
    "issuetype!",
    "project!",
    "description",
    "reporter!",
];

const EXTRAS: [&str; 8] = [
    "attachment",
    "issuelinks",
    "comment",
    "issuerestriction",
    "environment",
    "cf[Team]",
    "cf[Flagged]",
    "cf[Rank]",
];

const FLAGS: [&str; 1] = ["Impediment"];

const CATEGORIES: [(&str, u32, &str); 4] = [
    ("new", 2, "To Do"),
    ("indeterminate", 4, "In Progress"),
    ("done", 3, "Done"),
    ("undefined", 1, "No Category"),
];

const LABEL_PAGE: usize = 1000;

struct Kind {
    label: &'static str,
    name: &'static str,
    ty: &'static str,
    items: Option<&'static str>,
    system: Option<&'static str>,
    custom: Option<&'static str>,
    ops: &'static [&'static str],
}

const fn system(
    label: &'static str,
    name: &'static str,
    ty: &'static str,
    items: Option<&'static str>,
    ops: &'static [&'static str],
) -> Kind {
    Kind {
        label,
        name,
        ty,
        items,
        system: Some(label),
        custom: None,
        ops,
    }
}

const fn custom(
    label: &'static str,
    name: &'static str,
    ty: &'static str,
    items: Option<&'static str>,
    kind: &'static str,
    ops: &'static [&'static str],
) -> Kind {
    Kind {
        label,
        name,
        ty,
        items,
        system: None,
        custom: Some(kind),
        ops,
    }
}

const SET: &[&str] = &["set"];
const NONE: &[&str] = &[];
const ADD_SET_REMOVE: &[&str] = &["add", "set", "remove"];
const SET_ADD_REMOVE: &[&str] = &["set", "add", "remove"];
const COPY_SET: &[&str] = &["set", "copy"];
const ADD_COPY: &[&str] = &["add", "copy"];
const ADD_EDIT_REMOVE: &[&str] = &["add", "edit", "remove"];

const KINDS: [Kind; 39] = [
    system("summary", "Summary", "string", None, SET),
    system("issuetype", "Issue Type", "issuetype", None, NONE),
    system("project", "Project", "project", None, SET),
    system("description", "Description", "string", None, SET),
    system("priority", "Priority", "priority", None, SET),
    system("assignee", "Assignee", "user", None, SET),
    system("parent", "Parent", "issuelink", None, SET),
    system("duedate", "Due date", "date", None, SET),
    system("environment", "Environment", "string", None, SET),
    system("labels", "Labels", "array", Some("string"), ADD_SET_REMOVE),
    system(
        "components",
        "Components",
        "array",
        Some("component"),
        ADD_SET_REMOVE,
    ),
    system(
        "fixVersions",
        "Fix versions",
        "array",
        Some("version"),
        SET_ADD_REMOVE,
    ),
    custom(
        "cf[Sprint]",
        "Sprint",
        "array",
        Some("json"),
        "com.pyxis.greenhopper.jira:gh-sprint",
        SET,
    ),
    custom(
        "cf[Story Points]",
        "Story Points",
        "number",
        None,
        "com.atlassian.jira.plugin.system.customfieldtypes:float",
        SET,
    ),
    custom(
        "cf[Reviewer]",
        "Reviewer",
        "user",
        None,
        "com.atlassian.jira.plugin.system.customfieldtypes:userpicker",
        SET,
    ),
    custom(
        "cf[QA engineer]",
        "QA engineer",
        "user",
        None,
        "com.atlassian.jira.plugin.system.customfieldtypes:userpicker",
        SET,
    ),
    custom(
        "cf[Designer]",
        "Designer",
        "user",
        None,
        "com.atlassian.jira.plugin.system.customfieldtypes:userpicker",
        SET,
    ),
    custom(
        "cf[Severity]",
        "Severity",
        "option",
        None,
        "com.atlassian.jira.plugin.system.customfieldtypes:select",
        SET,
    ),
    custom(
        "cf[Acceptance criteria]",
        "Acceptance criteria",
        "string",
        None,
        "com.atlassian.jira.plugin.system.customfieldtypes:textarea",
        SET,
    ),
    custom(
        "cf[Root cause]",
        "Root cause",
        "option-with-child",
        None,
        "com.atlassian.jira.plugin.system.customfieldtypes:cascadingselect",
        SET,
    ),
    custom(
        "cf[Affected service]",
        "Affected service",
        "option-with-child",
        None,
        "com.atlassian.jira.plugin.system.customfieldtypes:cascadingselect",
        SET,
    ),
    custom(
        "cf[Story point estimate]",
        "Story point estimate",
        "number",
        None,
        "com.pyxis.greenhopper.jira:jsw-story-points",
        SET,
    ),
    custom(
        "cf[Browsers]",
        "Browsers",
        "array",
        Some("option"),
        "com.atlassian.jira.plugin.system.customfieldtypes:multicheckboxes",
        ADD_SET_REMOVE,
    ),
    custom(
        "cf[Regions]",
        "Regions",
        "array",
        Some("option"),
        "com.atlassian.jira.plugin.system.customfieldtypes:multiselect",
        ADD_SET_REMOVE,
    ),
    custom(
        "cf[Escalation]",
        "Escalation",
        "option",
        None,
        "com.atlassian.jira.plugin.system.customfieldtypes:radiobuttons",
        SET,
    ),
    custom(
        "cf[Go-live]",
        "Go-live",
        "date",
        None,
        "com.atlassian.jira.plugin.system.customfieldtypes:datepicker",
        SET,
    ),
    custom(
        "cf[Ticket ref]",
        "Ticket ref",
        "string",
        None,
        "com.atlassian.jira.plugin.system.customfieldtypes:textfield",
        SET,
    ),
    custom(
        "cf[Runbook]",
        "Runbook",
        "string",
        None,
        "com.atlassian.jira.plugin.system.customfieldtypes:url",
        SET,
    ),
    system(
        "versions",
        "Affects versions",
        "array",
        Some("version"),
        SET_ADD_REMOVE,
    ),
    custom(
        "cf[Approvers]",
        "Approvers",
        "array",
        Some("user"),
        "com.atlassian.jira.plugin.system.customfieldtypes:multiuserpicker",
        ADD_SET_REMOVE,
    ),
    custom(
        "cf[Epic Name]",
        "Epic Name",
        "string",
        None,
        "com.pyxis.greenhopper.jira:gh-epic-label",
        SET,
    ),
    system("reporter", "Reporter", "user", None, SET),
    system(
        "attachment",
        "Attachment",
        "array",
        Some("attachment"),
        COPY_SET,
    ),
    system(
        "issuelinks",
        "Linked Issues",
        "array",
        Some("issuelinks"),
        ADD_COPY,
    ),
    system("comment", "Comment", "comments-page", None, ADD_EDIT_REMOVE),
    system(
        "issuerestriction",
        "Restrict to",
        "issuerestriction",
        None,
        SET,
    ),
    custom(
        "cf[Team]",
        "Team",
        "team",
        None,
        "com.atlassian.jira.plugin.system.customfieldtypes:atlassian-team",
        SET,
    ),
    custom(
        "cf[Flagged]",
        "Flagged",
        "array",
        Some("option"),
        "com.atlassian.jira.plugin.system.customfieldtypes:multicheckboxes",
        ADD_SET_REMOVE,
    ),
    custom(
        "cf[Rank]",
        "Rank",
        "any",
        None,
        "com.pyxis.greenhopper.jira:gh-lexo-rank",
        SET,
    ),
];

const CUSTOM_BASE: usize = 10_000;

fn kind(label: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.label == label)
}

pub(super) fn field_id(label: &str) -> String {
    match KINDS
        .iter()
        .filter(|k| k.custom.is_some())
        .position(|k| k.label == label)
    {
        Some(at) => format!("customfield_{}", CUSTOM_BASE + at),
        None => label.to_owned(),
    }
}

fn label_for(id: &str) -> Option<&'static str> {
    KINDS
        .iter()
        .find(|k| k.custom.is_none() && k.label == id)
        .or_else(|| {
            let number = id.strip_prefix("customfield_")?.parse::<usize>().ok()?;
            KINDS
                .iter()
                .filter(|k| k.custom.is_some())
                .nth(number.checked_sub(CUSTOM_BASE)?)
        })
        .map(|k| k.label)
}

fn schema_of(k: &Kind) -> Value {
    let mut map = Map::new();
    map.insert("type".to_owned(), json!(k.ty));
    if let Some(items) = k.items {
        map.insert("items".to_owned(), json!(items));
    }
    if let Some(system) = k.system {
        map.insert("system".to_owned(), json!(system));
    }
    if let Some(custom) = k.custom {
        map.insert("custom".to_owned(), json!(custom));
    }
    Value::Object(map)
}

#[must_use]
pub fn format_time(offset: i64) -> String {
    crate::time::format_jira_time(FAKE_EPOCH + offset)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub body: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenKind {
    Required,
    RequiredPair,
    Optional,
    Defaulted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    pub target: String,
    pub kind: ScreenKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub status: u16,
    pub body: Value,
    pub retry_after: Option<u64>,
    pub wait_text: Option<String>,
}

impl Refusal {
    #[must_use]
    pub fn new(status: u16, text: &str) -> Self {
        Self {
            status,
            body: json!({"errorMessages": [text], "errors": {}}),
            retry_after: None,
            wait_text: None,
        }
    }

    #[must_use]
    pub fn empty(status: u16) -> Self {
        Self {
            status,
            body: Value::Null,
            retry_after: None,
            wait_text: None,
        }
    }

    #[must_use]
    pub fn limited_saying(wait: Option<&str>) -> Self {
        Self {
            wait_text: wait.map(str::to_owned),
            ..Self::new(429, TODO_LIMITED)
        }
    }

    #[must_use]
    pub fn limited(seconds: u64) -> Self {
        Self {
            retry_after: Some(seconds),
            ..Self::new(429, TODO_LIMITED)
        }
    }

    #[must_use]
    pub fn messages(&self) -> Vec<String> {
        self.body
            .get("errorMessages")
            .and_then(Value::as_array)
            .map_or_default(|list| {
                list.iter()
                    .filter_map(|m| m.as_str().map(str::to_owned))
                    .collect()
            })
    }

    #[must_use]
    pub fn fields(&self) -> Vec<(String, String)> {
        self.body
            .get("errors")
            .and_then(Value::as_object)
            .map_or_default(|map| {
                map.iter()
                    .filter_map(|(id, text)| text.as_str().map(|t| (id.clone(), t.to_owned())))
                    .collect()
            })
    }
}

pub type Outcome = Result<Answer, Refusal>;

fn done(status: u16, body: Value) -> Answer {
    Answer { status, body }
}

#[allow(clippy::unnecessary_wraps)]
fn ok(body: Value) -> Outcome {
    Ok(done(200, body))
}

fn field_error(field: &str, text: &str) -> Refusal {
    Refusal {
        status: 400,
        body: json!({"errorMessages": [], "errors": {field: text}}),
        retry_after: None,
        wait_text: None,
    }
}

fn summary_refusal(text: &str) -> Option<Refusal> {
    if text.trim().is_empty() {
        return Some(field_error(
            "summary",
            "You must specify a summary of the issue.",
        ));
    }
    (text.chars().count() > SUMMARY_LIMIT).then(|| {
        field_error(
            "summary",
            &format!("Summary must be less than {SUMMARY_LIMIT} characters."),
        )
    })
}

fn bad_payload() -> Refusal {
    Refusal::new(400, BAD_PAYLOAD)
}

fn comment_body(payload: &Value) -> Result<Value, Refusal> {
    payload
        .get("body")
        .filter(|body| body.is_object())
        .cloned()
        .ok_or_else(|| Refusal::new(400, BAD_PAYLOAD))
}

fn missing_issue() -> Refusal {
    Refusal::new(404, MISSING_ISSUE)
}

fn missing_project(key: &str) -> Refusal {
    Refusal::new(404, &format!("No project could be found with key '{key}'."))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    Case,
    Portal,
    Ops,
    Squad,
}

impl Profile {
    fn flow(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Case => &CASE_FLOW,
            Self::Portal | Self::Squad => &PORTAL_FLOW,
            Self::Ops => &OPS_FLOW,
        }
    }

    fn initial(self) -> &'static str {
        match self {
            Self::Squad => "To Do",
            Self::Case | Self::Portal | Self::Ops => self.flow()[0].0,
        }
    }

    fn creates(self, type_name: &str) -> bool {
        self != Self::Squad || matches!(type_name, "Task" | "Epic" | "Sub-task")
    }

    fn forbidden(self, from: &str, to: &str) -> bool {
        self == Self::Case && from == "In Review" && to == "To Do"
    }

    fn default_of(self, type_name: &str, label: &str) -> Option<&'static str> {
        match (self, type_name, label) {
            (Self::Case | Self::Ops | Self::Squad, _, "priority") => Some(DEFAULT_PRIORITY),
            (Self::Ops, "Story", "cf[Escalation]") => Some(ESCALATIONS[0]),
            _ => None,
        }
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn screen(self, type_name: &str) -> &'static [&'static str] {
        match (self, type_name) {
            (Self::Case, "Bug") => &[
                "cf[Severity]!",
                "priority",
                "assignee",
                "cf[Reviewer]",
                "cf[QA engineer]",
                "parent",
                "cf[Sprint]",
                "labels",
                "components",
                "fixVersions",
                "versions",
                "environment",
                "cf[Root cause]",
            ],
            (Self::Case, "Story") => &[
                "priority",
                "assignee",
                "cf[Reviewer]",
                "cf[QA engineer]",
                "cf[Approvers]",
                "cf[Story Points]",
                "parent",
                "cf[Sprint]",
                "labels",
                "components",
                "fixVersions",
                "duedate",
                "cf[Acceptance criteria]",
            ],
            (Self::Case, "Task") => &[
                "priority",
                "assignee",
                "cf[Reviewer]",
                "parent",
                "cf[Sprint]",
                "labels",
                "components",
                "duedate",
                "cf[Regions]",
                "cf[Go-live]",
                "cf[Ticket ref]",
                "cf[Runbook]",
            ],
            (Self::Case, "Epic") => &[
                "priority",
                "assignee",
                "labels",
                "components",
                "fixVersions",
                "duedate",
            ],
            (Self::Portal, "Bug") => &[
                "assignee",
                "cf[Browsers]",
                "parent",
                "labels",
                "duedate",
                "environment",
            ],
            (Self::Portal, "Story") => &[
                "assignee",
                "cf[Designer]",
                "cf[Story point estimate]",
                "parent",
                "labels",
                "duedate",
            ],
            (Self::Portal, "Task") => &[
                "assignee",
                "cf[Story point estimate]",
                "parent",
                "labels",
                "duedate",
            ],
            (Self::Ops, "Bug") => &[
                "cf[Affected service]!",
                "priority",
                "assignee",
                "parent",
                "labels",
                "components",
                "environment",
            ],
            (Self::Ops, "Story") => &[
                "priority",
                "assignee",
                "parent",
                "labels",
                "components",
                "duedate",
                "cf[Escalation]",
                "cf[Regions]",
            ],
            (Self::Ops, "Task") => &[
                "priority",
                "assignee",
                "parent",
                "labels",
                "components",
                "duedate",
            ],
            (Self::Portal, "Epic") => &["assignee", "labels", "duedate"],
            (Self::Ops, "Epic") => &[
                "priority",
                "assignee",
                "labels",
                "duedate",
                "cf[Escalation]!",
            ],
            (Self::Squad, "Task") => &["priority", "assignee", "parent", "cf[Sprint]", "labels"],
            (Self::Squad, "Epic") => &["priority", "assignee", "labels"],
            (Self::Portal, "Sub-task") => &["assignee", "parent", "labels"],
            (_, "Sub-task") => &["priority", "assignee", "parent", "labels"],
            _ => &[],
        }
    }
}

fn components_of(profile: Profile) -> &'static [&'static str] {
    match profile {
        Profile::Case => &["Intake", "Review queue", "Audit", "Attachments"],
        Profile::Ops => &["Backups", "Databases", "Email"],
        Profile::Portal | Profile::Squad => &[],
    }
}

fn versions_of(profile: Profile) -> &'static [&'static str] {
    match profile {
        Profile::Case => &["2026.12", "2027.01"],
        _ => &[],
    }
}

#[derive(Debug, Clone)]
pub struct ProjectDef {
    pub key: String,
    pub name: String,
    pub ordinal: u32,
    pub profile: Profile,
    extra_statuses: Vec<(String, String)>,
    hidden_statuses: Vec<String>,
}

impl ProjectDef {
    #[must_use]
    pub fn new(key: &str, name: &str, ordinal: u32, profile: Profile) -> Self {
        Self {
            key: key.to_owned(),
            name: name.to_owned(),
            ordinal,
            profile,
            extra_statuses: Vec::new(),
            hidden_statuses: Vec::new(),
        }
    }

    fn flow(&self) -> Vec<(&str, &str)> {
        self.profile
            .flow()
            .iter()
            .copied()
            .chain(
                self.extra_statuses
                    .iter()
                    .map(|(name, category)| (name.as_str(), category.as_str())),
            )
            .collect()
    }

    #[must_use]
    pub fn id(&self) -> String {
        (10_000 + self.ordinal).to_string()
    }

    fn simplified(&self) -> bool {
        self.profile == Profile::Portal
    }

    fn style(&self) -> &'static str {
        if self.simplified() {
            "next-gen"
        } else {
            "classic"
        }
    }

    fn types(&self) -> impl Iterator<Item = (&'static str, i32)> {
        let profile = self.profile;
        TYPES
            .into_iter()
            .filter(move |(name, _)| profile.creates(name))
    }

    fn type_id(&self, type_name: &str) -> Option<String> {
        let at = TYPES.iter().position(|(name, _)| *name == type_name)?;
        let stride = u32::try_from(TYPES.len()).ok()?;
        Some((10_100 + self.ordinal * stride + u32::try_from(at).ok()?).to_string())
    }

    fn type_with_id(&self, id: &str) -> Option<&'static str> {
        self.types()
            .find(|(name, _)| self.type_id(name).as_deref() == Some(id))
            .map(|(name, _)| name)
    }

    fn type_named(&self, text: &str) -> Option<&'static str> {
        self.types()
            .find(|(name, _)| {
                self.type_id(name).as_deref() == Some(text) || name.eq_ignore_ascii_case(text)
            })
            .map(|(name, _)| name)
    }

    fn status_id(&self, status: &str) -> Option<String> {
        let at = self.flow().iter().position(|(name, _)| *name == status)?;
        Some((20_000 + self.ordinal * 10 + u32::try_from(at).ok()?).to_string())
    }

    fn status(&self, status: &str) -> Value {
        let category = self
            .flow()
            .iter()
            .find(|(name, _)| *name == status)
            .map_or("undefined", |(_, category)| *category);
        let mut value = json!({
            "id": self.status_id(status).unwrap_or_default(),
            "name": status,
        });
        if let Some((key, id, name)) = CATEGORIES.iter().find(|(key, _, _)| *key == category) {
            value["statusCategory"] = json!({"key": key, "id": id, "name": name});
        } else if !category.is_empty() {
            value["statusCategory"] = json!({"key": category});
        }
        value
    }

    fn issue_type(&self, type_name: &str) -> Value {
        let level = TYPES
            .iter()
            .find(|(name, _)| *name == type_name)
            .map_or(0, |(_, level)| *level);
        json!({
            "id": self.type_id(type_name).unwrap_or_default(),
            "name": type_name,
            "hierarchyLevel": level,
            "subtask": level < 0,
        })
    }

    fn value(&self) -> Value {
        json!({
            "id": self.id(),
            "key": self.key,
            "name": self.name,
            "projectTypeKey": "software",
            "simplified": self.simplified(),
            "style": self.style(),
        })
    }

    fn board_id(&self) -> Option<u32> {
        (self.ordinal < 3).then_some(self.ordinal + 1)
    }

    fn is_scrum(&self) -> bool {
        self.profile == Profile::Case
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FakeGroup {
    Done,
    Open,
    OpenEpics,
    DoneEpics,
    Children,
    Candidates,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FakeSection {
    Sprint(u32),
    Backlog(u32),
    Cards(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SectionFault {
    section: FakeSection,
    page: u32,
    spent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextAnswer {
    Refused(String),
    Limited,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PaletteFault {
    project: String,
    word: String,
    spent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ListRefusal {
    project: String,
    word: String,
    message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TextFault {
    project: String,
    section: Option<FakeSection>,
    word: String,
    answer: TextAnswer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageAnswer {
    Failed,
    SignedOut,
    Limited,
    Empty,
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListFault {
    PageEnds {
        group: FakeGroup,
        project: String,
        page: u32,
        token: bool,
    },
    PageWaits {
        group: FakeGroup,
        project: String,
        page: u32,
        wait: Option<String>,
        times: u32,
    },
    PageAnswers {
        group: FakeGroup,
        project: String,
        page: u32,
        answer: PageAnswer,
    },
    FirstDelayed {
        group: FakeGroup,
        project: String,
        millis: u64,
        spent: bool,
    },
    Limited {
        group: FakeGroup,
        project: String,
        seconds: u64,
        times: Option<u32>,
    },
    Delayed {
        group: FakeGroup,
        project: String,
        millis: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterFault {
    Refused { project: String, type_id: String },
    Failed { project: String, type_id: String },
    Limited { project: String, type_id: String },
}

impl FilterFault {
    fn meets(&self, project: &str, asked: &BTreeSet<String>) -> bool {
        let (held, type_id) = match self {
            Self::Refused { project, type_id }
            | Self::Failed { project, type_id }
            | Self::Limited { project, type_id } => (project, type_id),
        };
        held.eq_ignore_ascii_case(project) && asked.contains(type_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PeopleFault {
    project: String,
    page: usize,
    armed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerRead {
    Epics,
    Labels,
    Priorities,
    Statuses,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ReadFault {
    read: PickerRead,
    project: String,
    times: usize,
    asked: usize,
    armed: bool,
    passed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Assignable {
    accounts: Vec<String>,
    page: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PhantomType {
    project: String,
    name: String,
    id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupSearch {
    pub group: FakeGroup,
    pub project: String,
    pub page: u32,
    pub text: bool,
    pub picks: bool,
    pub token: bool,
    pub types: Vec<String>,
    pub people: Vec<String>,
}

impl GroupSearch {
    fn of(&self, group: FakeGroup, project: &str) -> bool {
        self.group == group && self.project.eq_ignore_ascii_case(project)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BacklogFault {
    pub status: u16,
    pub after: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardDef {
    pub id: u32,
    pub name: String,
    pub kind: String,
    pub columns: Vec<(String, Vec<String>)>,
    pub sub_query: Option<String>,
}

impl BoardDef {
    fn of_squad() -> Vec<Self> {
        vec![
            Self::new(
                SQUAD_SCRUM_BOARD,
                "MULTI scrum",
                "scrum",
                &[
                    ("To Do", &["To Do"]),
                    ("In Progress", &["In Progress"]),
                    ("Done", &["Done"]),
                ],
            ),
            Self::new(
                SQUAD_FLOW_BOARD,
                "MULTI flow",
                "kanban",
                &[
                    ("Backlog", &["Backlog"]),
                    ("Selected", &["To Do"]),
                    ("Doing", &["In Progress"]),
                    ("Shipped", &["Done"]),
                ],
            ),
            Self::new(
                SQUAD_LITE_BOARD,
                "MULTI lite",
                "kanban",
                &[("Queue", &["Backlog", "To Do"]), ("Closed", &["Done"])],
            ),
        ]
    }

    fn seeded(def: &ProjectDef) -> Vec<Self> {
        if def.profile == Profile::Squad {
            return Self::of_squad();
        }
        Self::derived(def).into_iter().collect()
    }

    #[must_use]
    pub fn new(id: u32, name: &str, kind: &str, columns: &[(&str, &[&str])]) -> Self {
        Self {
            id,
            name: name.to_owned(),
            kind: kind.to_owned(),
            columns: columns
                .iter()
                .map(|(name, statuses)| {
                    (
                        (*name).to_owned(),
                        statuses.iter().map(|status| (*status).to_owned()).collect(),
                    )
                })
                .collect(),
            sub_query: None,
        }
    }

    #[must_use]
    pub fn derived(def: &ProjectDef) -> Option<Self> {
        Some(Self {
            id: def.board_id()?,
            name: format!("{} board", def.key),
            kind: if def.is_scrum() { "scrum" } else { "kanban" }.to_owned(),
            columns: def
                .flow()
                .iter()
                .map(|(name, _)| ((*name).to_owned(), vec![(*name).to_owned()]))
                .collect(),
            sub_query: None,
        })
    }

    fn backlog_column(&self) -> Option<usize> {
        self.columns
            .iter()
            .position(|(name, _)| self.kind != "scrum" && name == "Backlog")
    }

    fn column_holds(&self, at: usize, status: &str) -> bool {
        self.columns
            .get(at)
            .is_some_and(|(_, statuses)| statuses.iter().any(|held| held == status))
    }

    fn shows(&self, status: &str) -> bool {
        let backlog = self.backlog_column();
        (0..self.columns.len()).any(|at| Some(at) != backlog && self.column_holds(at, status))
    }

    fn keeps_in_backlog(&self, status: &str, planned: bool) -> bool {
        if self.kind == "scrum" {
            let last = self.columns.len().checked_sub(1);
            !planned && !last.is_some_and(|at| self.column_holds(at, status))
        } else {
            self.backlog_column()
                .is_some_and(|at| self.column_holds(at, status))
        }
    }
}

#[derive(Debug, Clone)]
pub struct CommentRec {
    pub id: u64,
    pub author: Option<String>,
    pub body: Value,
    pub created: i64,
    pub updated: i64,
}

#[derive(Debug, Clone)]
pub struct IssueRec {
    pub id: u64,
    pub key: String,
    pub project: String,
    pub issue_type: String,
    pub summary: String,
    pub status: String,
    pub priority: Option<String>,
    pub reporter: String,
    pub assignee: Option<String>,
    pub parent: Option<String>,
    pub labels: Vec<String>,
    pub description: Option<Value>,
    pub created: i64,
    pub updated: i64,
    pub extra: BTreeMap<String, Value>,
    pub comments: Vec<CommentRec>,
}

impl IssueRec {
    fn untouched(at: i64) -> Self {
        Self {
            id: 0,
            key: String::new(),
            project: String::new(),
            issue_type: String::new(),
            summary: String::new(),
            status: String::new(),
            priority: None,
            reporter: MANAGER_ID.to_owned(),
            assignee: None,
            parent: None,
            labels: Vec::new(),
            description: None,
            created: at,
            updated: at,
            extra: BTreeMap::new(),
            comments: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub id: String,
    pub target: String,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PageAsk<'a> {
    pub text: Option<&'a str>,
    pub max_results: Option<u32>,
    pub fields: &'a [String],
    pub token: Option<&'a str>,
}

impl<'a> PageAsk<'a> {
    fn stated_text(&self) -> Option<&'a str> {
        self.text.filter(|text| !text.trim().is_empty())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SprintDef {
    pub id: u32,
    pub name: String,
    pub state: String,
    pub start: Option<String>,
    pub end: Option<String>,
    pub goal: Option<String>,
    pub board: u32,
}

impl SprintDef {
    #[must_use]
    pub fn new(id: u32, name: &str, state: &str) -> Self {
        Self {
            id,
            name: name.to_owned(),
            state: state.to_owned(),
            start: None,
            end: None,
            goal: None,
            board: 1,
        }
    }

    #[must_use]
    pub fn dated(mut self, start: &str, end: &str) -> Self {
        self.start = Some(start.to_owned());
        self.end = Some(end.to_owned());
        self
    }

    fn on_board(mut self, board: u32) -> Self {
        self.board = board;
        self
    }

    fn goal(mut self, goal: &str) -> Self {
        self.goal = Some(goal.to_owned());
        self
    }
}

fn seeded_sprints() -> Vec<SprintDef> {
    vec![
        SprintDef::new(14, "Sprint 14", "active")
            .dated(ACTIVE_SPRINT_START, ACTIVE_SPRINT_END)
            .goal("Intake v2 on staging"),
        SprintDef::new(15, "Sprint 15", "future").goal("Audit trail, first slice"),
        SprintDef::new(16, "Sprint 16", "future"),
        SprintDef::new(SQUAD_SPRINT, "MULTI Sprint 1", "active")
            .dated(ACTIVE_SPRINT_START, ACTIVE_SPRINT_END)
            .on_board(SQUAD_SCRUM_BOARD),
    ]
}

#[derive(Debug, Clone, Default)]
struct TypeQuirks {
    level_one_name: Option<String>,
    unlevelled: bool,
    withheld_level_one: bool,
    withheld_standard: bool,
}

#[derive(Debug, Clone, Default)]
pub struct World {
    pub projects: Vec<ProjectDef>,
    pub sprints: Vec<SprintDef>,
    sprint_page: Option<usize>,
    required_on_edit: BTreeSet<(String, String, String)>,
    required_of_issue: BTreeSet<(String, String)>,
    many_labels: Option<(usize, usize)>,
    pub issues: Vec<IssueRec>,
    pub transition_screen: Option<Screen>,
    pub offers: BTreeMap<String, Vec<Offer>>,
    pub subtasks: bool,
    pub people: BTreeMap<String, Person>,
    counters: BTreeMap<String, u32>,
    next_id: u64,
    next_comment: u64,
    clock: i64,
    next_token: u64,
    tokens: BTreeMap<String, (String, usize, u32)>,
    without_summary: BTreeSet<String>,
    type_quirks: BTreeMap<String, TypeQuirks>,
    screen_overrides: BTreeMap<(String, String), Vec<&'static str>>,
    issue_screens: BTreeMap<String, Vec<&'static str>>,
    issue_flows: BTreeMap<String, Vec<(String, String)>>,
    board_overrides: BTreeMap<String, Vec<BoardDef>>,
    board_page: Option<usize>,
    unreadable_boards: BTreeSet<u32>,
    failing_board_lists: BTreeSet<String>,
    backlog_faults: BTreeMap<u32, BacklogFault>,
    move_faults: BTreeMap<String, u16>,
    list_faults: Vec<ListFault>,
    failed_pages: BTreeMap<usize, BTreeSet<String>>,
    undated: BTreeSet<String>,
    section_faults: Vec<SectionFault>,
    text_faults: Vec<TextFault>,
    palette_faults: Vec<PaletteFault>,
    list_refusals: Vec<ListRefusal>,
    person_delays: Vec<(String, u64)>,
    unreadable_filters: BTreeSet<u32>,
    filter_faults: Vec<FilterFault>,
    people_faults: Vec<PeopleFault>,
    read_faults: Vec<ReadFault>,
    phantom_epics: BTreeSet<String>,
    every_priority: bool,
    assignable: BTreeMap<String, Assignable>,
    phantom_people: BTreeSet<String>,
    phantoms: Vec<PhantomType>,
    closed_routes: BTreeSet<(String, String, String)>,
    unreachable: BTreeSet<(String, String)>,
    project_screens: BTreeMap<String, ScreenKind>,
}

fn marked_required(entries: Vec<&'static str>) -> Vec<(&'static str, bool)> {
    entries
        .into_iter()
        .map(|entry| match entry.strip_suffix('!') {
            Some(label) => (label, true),
            None => (entry, false),
        })
        .collect()
}

fn screen_fields(kind: ScreenKind) -> Value {
    let field = |name: &str| {
        json!({
            "name": name,
            "required": kind != ScreenKind::Optional,
            "hasDefaultValue": kind == ScreenKind::Defaulted,
        })
    };
    let mut fields = json!({ "resolution": field("Resolution") });
    if kind == ScreenKind::RequiredPair {
        fields["fixVersions"] = field("Fix versions");
    }
    fields
}

fn text_of(value: &Value) -> Option<&str> {
    value.as_str()
}

fn typed_words(query: &Query) -> BTreeSet<String> {
    leaves_of(query, Field::Text)
        .flat_map(|filter| &filter.values)
        .flat_map(|value| words(value))
        .collect()
}

fn leaves_of(query: &Query, field: Field) -> impl Iterator<Item = &jql::Filter> {
    query
        .filters
        .iter()
        .chain(query.group_leaves())
        .filter(move |f| f.field == field)
}

fn is_an_id(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

fn names_account(account_id: &str) -> bool {
    matches!(account_id, MANAGER_ID | RILEY_ID | SAM_ID | BLANK_NAMED_ID)
}

fn user_value(account_id: &str) -> Value {
    let name = match account_id {
        MANAGER_ID => MANAGER_NAME,
        RILEY_ID => "Riley Quinn",
        SAM_ID => "Sam Rivera",
        BLANK_NAMED_ID => "",
        other => other,
    };
    json!({
        "accountId": account_id,
        "displayName": name,
        "active": true,
        "accountType": "atlassian",
    })
}

fn person_matches(person: &Person, needle: &str) -> bool {
    needle.is_empty()
        || person.display_name.to_lowercase().contains(needle)
        || person
            .email_address
            .as_deref()
            .is_some_and(|email| email.to_lowercase().contains(needle))
}

fn person_value(person: &Person) -> Value {
    let mut map = Map::new();
    map.insert("accountId".to_owned(), json!(person.account_id));
    map.insert("displayName".to_owned(), json!(person.display_name));
    if let Some(email) = &person.email_address {
        map.insert("emailAddress".to_owned(), json!(email));
    }
    map.insert("active".to_owned(), json!(true));
    map.insert("accountType".to_owned(), json!("atlassian"));
    Value::Object(map)
}

fn priority_value(name: &str) -> Value {
    let id = PRIORITIES
        .iter()
        .find(|(_, n)| *n == name)
        .map_or("", |(id, _)| *id);
    json!({"id": id, "name": name})
}

fn priority_named(offered: &[(&'static str, &'static str)], value: &Value) -> Option<&'static str> {
    let id = value.get("id").and_then(text_of);
    let name = value.get("name").and_then(text_of);
    offered
        .iter()
        .find(|(pid, pname)| {
            Some(*pid) == id || name.is_some_and(|n| n.eq_ignore_ascii_case(pname))
        })
        .map(|(_, pname)| *pname)
}

fn priority_value_rank(name: Option<&str>) -> usize {
    name.and_then(|n| PRIORITIES.iter().position(|(_, p)| *p == n))
        .map_or(0, |at| PRIORITIES.len() - at)
}

fn issue_url(id: u64) -> String {
    format!("{ISSUE_BASE_URL}/{id}")
}

fn clamp(requested: Option<u32>, default: usize, cap: usize) -> usize {
    match requested {
        None => default,
        Some(n) => usize::try_from(n).unwrap_or(cap).min(cap),
    }
}

fn paged<T: Clone>(items: &[T], start_at: usize, size: usize) -> Vec<T> {
    items.iter().skip(start_at).take(size).cloned().collect()
}

impl World {
    #[must_use]
    pub fn empty() -> Self {
        Self {
            sprints: seeded_sprints(),
            ..Self::default()
        }
    }

    pub fn add_sprint(&mut self, sprint: SprintDef) {
        self.sprints.retain(|held| held.id != sprint.id);
        self.sprints.push(sprint);
    }

    pub fn state_sprint(&mut self, sprint: SprintDef) {
        let value = sprint_value(&sprint, true);
        for issue in &mut self.issues {
            let held = issue.extra.get_mut(SPRINT_FIELD);
            for entry in held.and_then(Value::as_array_mut).into_iter().flatten() {
                if entry["id"] == json!(sprint.id) {
                    entry.clone_from(&value);
                }
            }
        }
        match self.sprint_mut(sprint.id) {
            Some(held) => *held = sprint,
            None => self.sprints.push(sprint),
        }
    }

    pub fn page_sprints(&mut self, size: usize) {
        self.sprint_page = Some(size);
    }

    pub fn page_boards(&mut self, size: usize) {
        self.board_page = Some(size);
    }

    pub fn make_board_unreadable(&mut self, id: u32, unreadable: bool) {
        if unreadable {
            self.unreadable_boards.insert(id);
        } else {
            self.unreadable_boards.remove(&id);
        }
    }

    pub fn fail_board_list(&mut self, project: &str, failing: bool) {
        if failing {
            self.failing_board_lists.insert(project.to_owned());
        } else {
            self.failing_board_lists.remove(project);
        }
    }

    pub fn require_on_edit(&mut self, project: &str, type_name: &str, label: &str) {
        self.required_on_edit
            .insert((project.to_owned(), type_name.to_owned(), label.to_owned()));
    }

    pub fn screen_without_summary(&mut self, key: &str) {
        self.without_summary.insert(key.to_owned());
    }

    fn lacks_summary(&self, key: &str, label: &str) -> bool {
        label == "summary" && self.without_summary.contains(key)
    }

    #[must_use]
    pub fn mockup() -> Self {
        let mut world = Self::empty();
        world.projects = vec![
            ProjectDef::new("CASE", "Case Platform", 0, Profile::Case),
            ProjectDef::new("CASE1", "Case Portal", 1, Profile::Portal),
            ProjectDef::new("OPS", "Operations", 2, Profile::Ops),
            ProjectDef::new("MULTI", "Squad Delivery", SQUAD_ORDINAL, Profile::Squad),
        ];
        world.seed();
        world.add_person_with_email(MANAGER_ID, MANAGER_NAME, Some(MANAGER_EMAIL));
        world
    }

    fn seed_comments(&mut self) {
        let table = json!({"type": "doc", "version": 1, "content": [
            {"type": "paragraph", "content": [{"type": "text", "text": "Who owns what."}]},
            {"type": "table", "attrs": {"layout": "default"}, "content": [
                {"type": "tableRow", "content": [
                    {"type": "tableHeader", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Owner"}]}]},
                    {"type": "tableHeader", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Area"}]}]},
                ]},
                {"type": "tableRow", "content": [
                    {"type": "tableCell", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Ana"}]}]},
                    {"type": "tableCell", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Intake"}]}]},
                ]},
            ]},
            {"type": "paragraph", "content": [{"type": "text", "text": "Ask Ana first."}]},
        ]});
        let mention = json!({"type": "doc", "version": 1, "content": [
            {"type": "paragraph", "content": [
                {"type": "text", "text": "Thanks "},
                {"type": "mention", "attrs": {"id": RILEY_ID, "text": "@Riley Quinn"}},
                {"type": "text", "text": ", the "},
                {"type": "text", "text": "intake_form", "marks": [{"type": "code"}]},
                {"type": "text", "text": " field is filled in now."},
            ]},
        ]});
        let first = plain_document("Asked the claimant for the missing form.");
        let rows = [
            (RILEY_ID, first, -50_000, -40_000),
            (RILEY_ID, table, -30_000, -30_000),
            (MANAGER_ID, mention, -9_000, -9_000),
        ];
        for (author, body, created, updated) in rows {
            self.add_comment("CASE-1", Some(author), body, created, updated);
        }
    }

    fn seed(&mut self) {
        let rows: [(&str, &str, &str, &str, &str, i64); 8] = [
            (
                "CASE",
                "Task",
                "Draft the intake checklist",
                "To Do",
                "High",
                3,
            ),
            (
                "CASE",
                "Story",
                "Show the audit trail on a case",
                "In Progress",
                "Highest",
                5,
            ),
            ("CASE", "Task", "Archive closed cases", "To Do", "Medium", 8),
            (
                "CASE",
                "Story",
                "Route cases to the review queue",
                "In Review",
                "Low",
                2,
            ),
            (
                "CASE",
                "Bug",
                "Attachments fail to upload",
                "To Do",
                "High",
                6,
            ),
            (
                "CASE",
                "Task",
                "Remove the legacy exporter",
                "Done",
                "Low",
                20,
            ),
            (
                "CASE",
                "Story",
                "Notify the owner on reassignment",
                "To Do",
                "Medium",
                4,
            ),
            (
                "CASE",
                "Task",
                "Tune the intake form copy",
                "In Progress",
                "Lowest",
                9,
            ),
        ];
        for (project, kind, summary, status, priority, hours) in rows {
            let key = self.add_issue(project, kind, summary, status, priority);
            if let Some(issue) = self.issue_mut(&key) {
                issue.updated = -hours * 3_600;
                issue.created = -hours * 3_600 - 86_400;
            }
        }
        if let Some(issue) = self.issue_mut("CASE-1") {
            issue.description = Some(plain_document("Capture who reported the case and when."));
            issue.assignee = Some(MANAGER_ID.to_owned());
        }
        self.seed_comments();
        let portal = self.add_issue(
            "CASE1",
            "Story",
            "Refresh the portal landing page",
            "Backlog",
            "Medium",
        );
        let ops = self.add_issue(
            "OPS",
            "Task",
            "Rotate the backup credentials",
            "To Do",
            "High",
        );
        for key in [portal, ops] {
            if let Some(issue) = self.issue_mut(&key) {
                issue.updated = -7_200;
                issue.created = -90_000;
            }
        }
    }

    #[must_use]
    pub fn now(&self) -> i64 {
        self.clock
    }

    pub fn tick(&mut self) -> i64 {
        self.clock += 1;
        self.clock
    }

    #[must_use]
    pub fn project(&self, key: &str) -> Option<&ProjectDef> {
        self.projects
            .iter()
            .find(|p| p.key.eq_ignore_ascii_case(key))
    }

    fn project_by_key_or_id(&self, text: &str) -> Option<&ProjectDef> {
        self.projects
            .iter()
            .find(|p| p.key.eq_ignore_ascii_case(text) || p.id() == text)
    }

    #[must_use]
    pub fn issue(&self, key: &str) -> Option<&IssueRec> {
        self.issues.iter().find(|i| i.key == key)
    }

    pub fn add_person(&mut self, account_id: &str, name: &str) {
        self.add_person_with_email(account_id, name, None);
    }

    pub fn add_person_with_email(&mut self, account_id: &str, name: &str, email: Option<&str>) {
        self.people.insert(
            account_id.to_owned(),
            Person {
                account_id: account_id.to_owned(),
                display_name: name.to_owned(),
                email_address: email.map(str::to_owned),
            },
        );
    }

    fn person(&self, account_id: &str) -> Value {
        match self.people.get(account_id) {
            Some(person) => person_value(person),
            None => user_value(account_id),
        }
    }

    fn matching_people(&self, query: Option<&str>) -> Vec<Value> {
        let needle = query.unwrap_or_default().to_lowercase();
        self.people
            .values()
            .filter(|person| person_matches(person, &needle))
            .map(person_value)
            .collect()
    }

    pub fn assignable_people(&self, project: &str, query: Option<&str>) -> Outcome {
        let key = self.assignable_project(Some(project), None)?;
        self.people_page(&key, query, None, None)
    }

    pub fn assignable_for(
        &mut self,
        project: Option<&str>,
        issue_key: Option<&str>,
        query: Option<&str>,
        start_at: Option<u32>,
        max_results: Option<u32>,
    ) -> Outcome {
        let key = self.assignable_project(project, issue_key)?;
        if let Some(held) = self.assignable.get(&key) {
            let page = clamp(start_at, 0, usize::MAX) / held.page.max(1) + 1;
            for fault in &mut self.people_faults {
                if fault.armed && fault.page == page && fault.project.eq_ignore_ascii_case(&key) {
                    fault.armed = false;
                    return Err(Refusal::new(503, PEOPLE_TIMEOUT));
                }
            }
        }
        self.people_page(&key, query, start_at, max_results)
    }

    fn assignable_project(
        &self,
        project: Option<&str>,
        issue_key: Option<&str>,
    ) -> Result<String, Refusal> {
        let key = match issue_key {
            Some(issue) => self.issue(issue).ok_or_else(missing_issue)?.project.clone(),
            None => project.unwrap_or_default().trim().to_owned(),
        };
        let def = self.project(&key).ok_or_else(|| missing_project(&key))?;
        Ok(def.key.clone())
    }

    fn people_page(
        &self,
        key: &str,
        query: Option<&str>,
        start_at: Option<u32>,
        max_results: Option<u32>,
    ) -> Outcome {
        let start = clamp(start_at, 0, usize::MAX);
        let size = clamp(max_results, PEOPLE_PAGE, usize::MAX);
        let Some(held) = self.assignable.get(key) else {
            return ok(Value::Array(paged(
                &self.matching_people(query),
                start,
                size,
            )));
        };
        let size = size.min(held.page);
        let needle = query.unwrap_or_default().to_lowercase();
        let listed: Vec<Value> = held
            .accounts
            .iter()
            .filter_map(|account| self.people.get(account))
            .filter(|person| person_matches(person, &needle))
            .map(person_value)
            .collect();
        ok(Value::Array(paged(&listed, start, size)))
    }

    pub fn add_people_fault(&mut self, project: &str, page: u32) {
        self.people_faults.push(PeopleFault {
            project: project.to_owned(),
            page: usize::try_from(page).unwrap_or(usize::MAX),
            armed: false,
        });
    }

    pub fn list_assignable(&mut self, project: &str, accounts: Vec<String>, page: usize) {
        if let Some(def) = self.project(project) {
            let key = def.key.clone();
            self.assignable.insert(key, Assignable { accounts, page });
        }
    }

    pub fn assign_also(&mut self, project: &str, account: &str) {
        if let Some(list) = self.assignable.get_mut(project) {
            list.accounts.push(account.to_owned());
        }
    }

    pub fn add_phantom_epic(&mut self, project: &str, name: &str, number: u32) -> String {
        let now = self.now();
        let made = self.put_issue(project, "Epic", name, "To Do", "Medium", now - 600);
        let key = format!("{project}-{number}");
        self.renumber(&made, &key);
        self.phantom_epics.insert(key.clone());
        key
    }

    pub fn add_phantom_person(&mut self, project: &str, name: &str) {
        self.add_person(PHANTOM_ACCOUNT, name);
        self.phantom_people.insert(PHANTOM_ACCOUNT.to_owned());
        let Some(key) = self.project(project).map(|def| def.key.clone()) else {
            return;
        };
        let held: Vec<String> = self.people.keys().cloned().collect();
        let list = self.assignable.entry(key).or_insert_with(|| Assignable {
            accounts: held,
            page: usize::MAX,
        });
        list.accounts.retain(|account| account != PHANTOM_ACCOUNT);
        let before_last = list.accounts.len().saturating_sub(1);
        list.accounts
            .insert(before_last, PHANTOM_ACCOUNT.to_owned());
    }

    pub fn find_people(&self, query: Option<&str>) -> Outcome {
        if query.is_none() {
            return Err(Refusal::new(
                400,
                "One of the following query parameters must be provided: query, accountId, property.",
            ));
        }
        ok(Value::Array(self.matching_people(query)))
    }

    #[must_use]
    pub fn offered_priorities(&self) -> &'static [(&'static str, &'static str)] {
        let count = if self.every_priority {
            PRIORITIES.len()
        } else {
            STANDARD_PRIORITIES
        };
        &PRIORITIES[..count]
    }

    pub fn offer_every_priority(&mut self) {
        self.every_priority = true;
    }

    pub fn priorities(&mut self, start_at: Option<u32>, max_results: Option<u32>) -> Outcome {
        self.meet_read_fault(PickerRead::Priorities, None)?;
        let offered = self.offered_priorities();
        let start = clamp(start_at, 0, usize::MAX);
        let size = clamp(max_results, DEFAULT_PAGE, DEFAULT_PAGE);
        let values: Vec<Value> = paged(offered, start, size)
            .iter()
            .map(|(id, name)| json!({"id": id, "name": name}))
            .collect();
        ok(json!({
            "values": values,
            "startAt": start,
            "maxResults": size,
            "total": offered.len(),
            "isLast": start.saturating_add(size) >= offered.len(),
        }))
    }

    pub fn add_read_fault(&mut self, read: PickerRead, project: &str, times: usize) {
        self.read_faults.push(ReadFault {
            read,
            project: project.to_owned(),
            times,
            asked: 0,
            armed: false,
            passed: false,
        });
    }

    fn meet_read_fault(&mut self, read: PickerRead, project: Option<&str>) -> Result<(), Refusal> {
        for fault in &mut self.read_faults {
            let held = project.is_none_or(|key| fault.project.eq_ignore_ascii_case(key));
            if fault.read != read || !fault.armed || !held {
                continue;
            }
            if read == PickerRead::Statuses && !fault.passed {
                fault.passed = true;
                continue;
            }
            if fault.asked < fault.times {
                fault.asked += 1;
                let message = if fault.asked == 1 {
                    PEOPLE_TIMEOUT
                } else {
                    PICKER_BUSY
                };
                return Err(Refusal::new(503, message));
            }
        }
        Ok(())
    }

    fn meet_epic_read_fault(&mut self, query: &Query, token: Option<&str>) -> Result<(), Refusal> {
        let Some(project) = single(query, Field::Project) else {
            return Ok(());
        };
        let Some(def) = self.project(&project) else {
            return Ok(());
        };
        let types: Vec<&jql::Filter> = query
            .filters
            .iter()
            .filter(|f| f.field == Field::IssueType)
            .collect();
        let epic_types = !types.is_empty()
            && types.iter().flat_map(|f| &f.values).all(|id| {
                def.type_with_id(id)
                    .and_then(|name| TYPES.iter().find(|(held, _)| *held == name))
                    .is_some_and(|(_, level)| *level == 1)
            });
        let open = query.filters.iter().any(|f| {
            f.field == Field::StatusCategory
                && f.cmp == jql::Cmp::Ne
                && f.values.iter().any(|v| category_matches(v, "done"))
        });
        let by_key = query
            .order
            .first()
            .is_some_and(|order| order.field == OrderField::Key);
        if token.is_none() && epic_types && open && by_key {
            return self.meet_read_fault(PickerRead::Epics, Some(&project));
        }
        Ok(())
    }

    pub fn hold_many_labels(&mut self, count: usize, page: usize) {
        self.many_labels = Some((count, page));
    }

    pub fn labels(&mut self, start_at: Option<u32>, max_results: Option<u32>) -> Outcome {
        self.meet_read_fault(PickerRead::Labels, None)?;
        let (count, page) = self.many_labels.unwrap_or((0, LABEL_PAGE));
        let mut held: Vec<&str> = self
            .issues
            .iter()
            .flat_map(|issue| issue.labels.iter().map(String::as_str))
            .collect();
        held.sort_unstable();
        held.dedup();
        let total = held.len() + count;
        let start = clamp(start_at, 0, usize::MAX);
        let size = clamp(max_results, LABEL_PAGE, page);
        let end = start.saturating_add(size);
        let values: Vec<String> = (start..end.min(total))
            .map(|at| {
                held.get(at).map_or_else(
                    || format!("label-{:06}", at - held.len() + 1),
                    ToString::to_string,
                )
            })
            .collect();
        ok(json!({
            "values": values,
            "startAt": start,
            "maxResults": size,
            "total": total,
            "isLast": end >= total,
        }))
    }

    fn priority_for(&self, project: &str, type_name: &str, wanted: &str) -> Option<String> {
        let def = self.project(project)?;
        def.profile
            .screen(type_name)
            .contains(&"priority")
            .then(|| wanted.to_owned())
    }

    pub fn issue_mut(&mut self, key: &str) -> Option<&mut IssueRec> {
        self.issues.iter_mut().find(|i| i.key == key)
    }

    pub fn add_issue(
        &mut self,
        project: &str,
        type_name: &str,
        summary: &str,
        status: &str,
        priority: &str,
    ) -> String {
        let at = self.tick();
        let priority = self.priority_for(project, type_name, priority);
        self.push_issue(IssueRec {
            project: project.to_owned(),
            issue_type: type_name.to_owned(),
            summary: summary.to_owned(),
            status: status.to_owned(),
            priority,
            ..IssueRec::untouched(at)
        })
    }

    pub fn put_issue(
        &mut self,
        project: &str,
        type_name: &str,
        summary: &str,
        status: &str,
        priority: &str,
        updated: i64,
    ) -> String {
        self.push_issue(IssueRec {
            project: project.to_owned(),
            issue_type: type_name.to_owned(),
            summary: summary.to_owned(),
            status: status.to_owned(),
            priority: Some(priority.to_owned()),
            created: updated - 86_400,
            ..IssueRec::untouched(updated)
        })
    }

    fn push_issue(&mut self, mut issue: IssueRec) -> String {
        let counter = self.counters.entry(issue.project.clone()).or_insert(0);
        *counter += 1;
        issue.key = format!("{}-{counter}", issue.project);
        self.next_id += 1;
        issue.id = 10_000 + self.next_id;
        let key = issue.key.clone();
        self.issues.push(issue);
        key
    }

    #[must_use]
    pub fn initial_status(&self, project: &str) -> &'static str {
        self.project(project)
            .map_or("To Do", |def| def.profile.initial())
    }

    pub fn remove_project_issues(&mut self, project: &str) {
        self.issues.retain(|i| i.project != project);
        self.counters.insert(project.to_owned(), 0);
    }

    pub fn number_after(&mut self, project: &str, last: u32) {
        self.counters.insert(project.to_owned(), last);
    }

    pub fn renumber(&mut self, from: &str, to: &str) {
        let moved = self.issues.iter().position(|issue| issue.key == from);
        let held = self.issues.iter().position(|issue| issue.key == to);
        let Some(moved) = moved else {
            return;
        };
        if let Some(held) = held {
            from.clone_into(&mut self.issues[held].key);
        }
        to.clone_into(&mut self.issues[moved].key);
        let project = self.issues[moved].project.clone();
        let number = to
            .rsplit_once('-')
            .and_then(|(_, number)| number.parse::<u32>().ok());
        if let Some(number) = number {
            let counter = self.counters.entry(project).or_insert(0);
            *counter = (*counter).max(number);
        }
    }

    #[must_use]
    pub fn epic_keys(&self, project: &str) -> Vec<String> {
        self.issues
            .iter()
            .filter(|issue| issue.project == project && issue.issue_type == "Epic")
            .map(|issue| issue.key.clone())
            .collect()
    }

    pub fn forget_issue(&mut self, key: &str) {
        self.issues.retain(|issue| issue.key != key);
    }

    pub fn delete_issue(&mut self, key: &str) -> Outcome {
        self.issue(key).ok_or_else(missing_issue)?;
        self.forget_issue(key);
        Ok(done(204, Value::Null))
    }

    pub fn close_route(&mut self, project: &str, from: &str, to: &str) {
        self.closed_routes
            .insert((project.to_owned(), from.to_owned(), to.to_owned()));
    }

    pub fn make_unreachable(&mut self, project: &str, status: &str) {
        self.unreachable
            .insert((project.to_owned(), status.to_owned()));
    }

    pub fn screen_into_done(&mut self, project: &str, kind: ScreenKind) {
        self.project_screens.insert(project.to_owned(), kind);
    }

    fn reaches(&self, def: &ProjectDef, from: &str, to: &str) -> bool {
        let project = def.key.clone();
        !def.profile.forbidden(from, to)
            && !self
                .closed_routes
                .contains(&(project.clone(), from.to_owned(), to.to_owned()))
            && !self.unreachable.contains(&(project, to.to_owned()))
    }

    pub fn set_screen(&mut self, project: &str, type_name: &str, entries: &[&'static str]) {
        self.screen_overrides
            .insert((project.to_owned(), type_name.to_owned()), entries.to_vec());
    }

    pub fn set_issue_screen(&mut self, key: &str, entries: &[&'static str]) {
        self.issue_screens.insert(key.to_owned(), entries.to_vec());
    }

    pub fn put_on_screen(&mut self, key: &str, field: &str, needed: bool) -> bool {
        let Some(label) = KINDS.iter().find(|k| k.name == field).map(|k| k.label) else {
            return false;
        };
        let Some(issue) = self.issue(key).cloned() else {
            return false;
        };
        let Some(def) = self.project(&issue.project) else {
            return false;
        };
        let mut entries: Vec<&'static str> = match self.issue_screens.get(key) {
            Some(entries) => entries.clone(),
            None => self
                .screen_of(def, &issue.issue_type)
                .into_iter()
                .map(|(label, _)| label)
                .collect(),
        };
        if !entries.contains(&label) {
            entries.push(label);
        }
        self.issue_screens.insert(key.to_owned(), entries);
        if needed {
            self.required_of_issue
                .insert((key.to_owned(), label.to_owned()));
        }
        true
    }

    pub fn set_issue_flow(&mut self, key: &str, moves: &[(&str, &str)]) {
        let moves = moves
            .iter()
            .map(|(from, to)| ((*from).to_owned(), (*to).to_owned()))
            .collect();
        self.issue_flows.insert(key.to_owned(), moves);
    }

    fn screen_of(&self, issue_project: &ProjectDef, type_name: &str) -> Vec<(&'static str, bool)> {
        let held = self
            .screen_overrides
            .get(&(issue_project.key.clone(), type_name.to_owned()));
        let entries: Vec<&'static str> = if let Some(entries) = held {
            entries.clone()
        } else {
            let own = issue_project.profile.screen(type_name);
            LEADING
                .iter()
                .chain(own)
                .chain(EXTRAS.iter().filter(|extra| !own.contains(extra)))
                .copied()
                .collect()
        };
        marked_required(entries)
    }

    fn edit_screen(
        &self,
        issue_project: &ProjectDef,
        issue: &IssueRec,
    ) -> Vec<(&'static str, bool)> {
        match self.issue_screens.get(&issue.key) {
            Some(entries) => marked_required(entries.clone()),
            None => self.screen_of(issue_project, &issue.issue_type),
        }
    }

    fn render(&self, issue: &IssueRec, label: &str) -> Option<Value> {
        let def = self.project(&issue.project)?;
        let value = match label {
            "summary" => json!(issue.summary),
            "issuetype" => self.type_value(def, &issue.issue_type),
            "project" => def.value(),
            "description" => issue.description.clone().unwrap_or(Value::Null),
            "priority" => issue
                .priority
                .as_deref()
                .map_or(Value::Null, priority_value),
            "assignee" => issue
                .assignee
                .as_deref()
                .map_or(Value::Null, |id| self.person(id)),
            "parent" => {
                let parent = self.issue(issue.parent.as_deref()?)?;
                let parent_def = self.project(&parent.project)?;
                json!({
                    "id": parent.id.to_string(),
                    "key": parent.key,
                    "fields": {
                        "summary": parent.summary,
                        "status": parent_def.status(&parent.status),
                        "issuetype": self.type_value(parent_def, &parent.issue_type),
                    },
                })
            }
            "labels" => json!(issue.labels),
            "reporter" => self.person(&issue.reporter),
            "attachment" | "issuelinks" => json!([]),
            "comment" => json!({"comments": [], "maxResults": 0, "total": 0, "startAt": 0}),
            "issuerestriction" => json!({"issuerestrictions": {}, "shouldDisplay": true}),
            "cf[Rank]" => json!(format!("0|i{:05}:", issue.id)),
            "components" | "fixVersions" | "versions" => {
                issue.extra.get(label).cloned().unwrap_or_else(|| json!([]))
            }
            _ => issue.extra.get(label).cloned().unwrap_or(Value::Null),
        };
        Some(value)
    }

    fn render_named(&self, issue: &IssueRec, name: &str) -> Option<(String, Value)> {
        let def = self.project(&issue.project)?;
        let value = match name {
            "status" => def.status(&issue.status),
            "updated" => json!(format_time(issue.updated)),
            "created" => json!(format_time(issue.created)),
            "creator" => user_value(MANAGER_ID),
            other => return Some((other.to_owned(), self.render(issue, label_for(other)?)?)),
        };
        Some((name.to_owned(), value))
    }

    fn fields_for(&self, issue: &IssueRec, names: &[String]) -> (Map<String, Value>, Vec<String>) {
        let everything = names.iter().any(|n| n == "*all" || n == "*navigable");
        let wanted: Vec<String> = if everything {
            let screen = self
                .project(&issue.project)
                .map_or_default(|def| self.edit_screen(def, issue));
            let mut list: Vec<String> = screen.iter().map(|(label, _)| field_id(label)).collect();
            for name in ["status", "updated", "created", "reporter", "creator"] {
                if !list.iter().any(|held| held == name) {
                    list.push(name.to_owned());
                }
            }
            list
        } else {
            names.to_vec()
        };
        let mut fields = Map::new();
        for name in &wanted {
            if let Some((_, value)) = self.render_named(issue, name) {
                fields.insert(name.clone(), value);
            }
        }
        (fields, wanted)
    }

    fn issue_body(&self, issue: &IssueRec, names: &[String]) -> Value {
        let (fields, _) = self.fields_for(issue, names);
        json!({
            "id": issue.id.to_string(),
            "key": issue.key,
            "self": issue_url(issue.id),
            "fields": fields,
        })
    }

    pub fn myself(&mut self) -> Outcome {
        for fault in &mut self.people_faults {
            fault.armed = true;
        }
        for fault in &mut self.read_faults {
            fault.armed = true;
            fault.asked = 0;
            fault.passed = false;
        }
        ok(json!({
            "accountId": MANAGER_ID,
            "displayName": MANAGER_NAME,
            "accountType": "atlassian",
            "active": true,
        }))
    }

    pub fn search_projects(
        &self,
        start_at: Option<u32>,
        max_results: Option<u32>,
        _order_by: Option<&str>,
    ) -> Outcome {
        let mut defs: Vec<&ProjectDef> = self.projects.iter().collect();
        defs.sort_by_key(|p| p.name.to_lowercase());
        let start = clamp(start_at, 0, usize::MAX);
        let size = clamp(max_results, DEFAULT_PAGE, 100);
        let values: Vec<Value> = paged(&defs, start, size)
            .iter()
            .map(|p| p.value())
            .collect();
        let last = start + size >= defs.len();
        ok(json!({
            "values": values,
            "startAt": start,
            "maxResults": size,
            "isLast": last,
        }))
    }

    pub fn creatable_types(
        &self,
        key: &str,
        start_at: Option<u32>,
        max_results: Option<u32>,
    ) -> Outcome {
        let def = self.project(key).ok_or_else(|| missing_project(key))?;
        let start = clamp(start_at, 0, usize::MAX);
        let size = clamp(max_results, DEFAULT_PAGE, 200);
        let quirks = self.type_quirks.get(&def.key);
        let all: Vec<Value> = def
            .types()
            .filter(|(_, level)| *level >= 0 || self.subtasks)
            .filter(|(_, level)| *level != 1 || !quirks.is_some_and(|q| q.withheld_level_one))
            .filter(|(_, level)| *level != 0 || !quirks.is_some_and(|q| q.withheld_standard))
            .map(|(name, _)| {
                let mut value = self.type_value(def, name);
                if quirks.is_some_and(|q| q.unlevelled)
                    && let Some(object) = value.as_object_mut()
                {
                    object.remove("hierarchyLevel");
                }
                value
            })
            .chain(
                self.phantoms
                    .iter()
                    .filter(|p| p.project.eq_ignore_ascii_case(&def.key))
                    .map(|p| {
                        json!({
                            "id": p.id,
                            "name": p.name,
                            "hierarchyLevel": 0,
                            "subtask": false,
                        })
                    }),
            )
            .collect();
        ok(json!({
            "issueTypes": paged(&all, start, size),
            "startAt": start,
            "maxResults": size,
            "total": all.len(),
        }))
    }

    fn type_value(&self, def: &ProjectDef, type_name: &str) -> Value {
        let mut value = def.issue_type(type_name);
        let renamed = self
            .type_quirks
            .get(&def.key)
            .and_then(|quirks| quirks.level_one_name.as_ref())
            .filter(|_| value["hierarchyLevel"] == 1);
        if let Some(name) = renamed {
            value["name"] = json!(name);
        }
        value
    }

    fn quirks(&mut self, project: &str) -> &mut TypeQuirks {
        self.type_quirks.entry(project.to_owned()).or_default()
    }

    pub fn name_level_one(&mut self, project: &str, name: &str) {
        self.quirks(project).level_one_name = Some(name.to_owned());
    }

    pub fn unlevel_creatable(&mut self, project: &str) {
        self.quirks(project).unlevelled = true;
    }

    pub fn withhold_level_one(&mut self, project: &str) {
        self.quirks(project).withheld_level_one = true;
    }

    pub fn withhold_standard(&mut self, project: &str) {
        self.quirks(project).withheld_standard = true;
    }

    pub fn project_issue_types(&self, id: Option<&str>) -> Outcome {
        let id = id.ok_or_else(|| Refusal::new(400, MISSING_PROJECT_ID))?;
        if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(Refusal::new(400, &format!("'{id}' is not a valid ID.")));
        }
        let def = self.projects.iter().find(|p| p.id() == id).ok_or_else(|| {
            Refusal::new(404, &format!("No project could be found with id '{id}'."))
        })?;
        let types: Vec<Value> = def
            .types()
            .filter(|(_, level)| *level >= 0 || self.subtasks)
            .map(|(name, _)| self.type_value(def, name))
            .collect();
        ok(Value::Array(types))
    }

    pub fn project_statuses(&mut self, key: &str) -> Outcome {
        self.meet_read_fault(PickerRead::Statuses, Some(key))?;
        let def = self.project(key).ok_or_else(|| missing_project(key))?;
        let statuses: Vec<Value> = def
            .flow()
            .iter()
            .filter(|(name, _)| !def.hidden_statuses.iter().any(|hidden| hidden == name))
            .map(|(name, _)| def.status(name))
            .collect();
        let entries: Vec<Value> = def
            .types()
            .filter(|(_, level)| *level >= 0 || self.subtasks)
            .map(|(name, level)| {
                json!({
                    "id": def.type_id(name).unwrap_or_default(),
                    "name": self.type_value(def, name)["name"],
                    "subtask": level < 0,
                    "statuses": statuses,
                })
            })
            .collect();
        ok(Value::Array(entries))
    }

    pub fn add_status(&mut self, project: &str, name: &str, category: &str) {
        if let Some(def) = self
            .projects
            .iter_mut()
            .find(|p| p.key.eq_ignore_ascii_case(project))
            && !def.flow().iter().any(|(held, _)| *held == name)
        {
            def.extra_statuses
                .push((name.to_owned(), category.to_owned()));
        }
    }

    pub fn hide_status(&mut self, project: &str, name: &str) {
        if let Some(def) = self
            .projects
            .iter_mut()
            .find(|p| p.key.eq_ignore_ascii_case(project))
        {
            def.hidden_statuses.push(name.to_owned());
        }
    }

    fn allowed_values(def: &ProjectDef, label: &str) -> Option<Vec<Value>> {
        let named = |list: &[&str], base: usize| -> Vec<Value> {
            list.iter()
                .enumerate()
                .map(|(at, name)| json!({"id": (base + at).to_string(), "name": name}))
                .collect()
        };
        let options = |list: &[&str], base: usize| -> Vec<Value> {
            list.iter()
                .enumerate()
                .map(|(at, name)| json!({"id": (base + at).to_string(), "value": name}))
                .collect()
        };
        match label {
            "priority" => Some(
                PRIORITIES[..STANDARD_PRIORITIES]
                    .iter()
                    .map(|(id, name)| json!({"id": id, "name": name}))
                    .collect(),
            ),
            "components" => Some(named(components_of(def.profile), 10_300)),
            "fixVersions" | "versions" => Some(named(versions_of(def.profile), 10_400)),
            "cf[Severity]" => Some(options(&SEVERITIES, 10_500)),
            "cf[Browsers]" => Some(options(&BROWSERS, 10_600)),
            "cf[Regions]" => Some(options(&REGIONS, 10_700)),
            "cf[Escalation]" => Some(options(&ESCALATIONS, 10_800)),
            "cf[Flagged]" => Some(options(&FLAGS, 10_900)),
            _ => None,
        }
    }

    fn field_meta(def: &ProjectDef, label: &str, required: bool) -> Option<Map<String, Value>> {
        let k = kind(label)?;
        let id = field_id(label);
        let mut map = Map::new();
        map.insert("key".to_owned(), json!(id));
        map.insert("name".to_owned(), json!(k.name));
        map.insert("required".to_owned(), json!(required));
        map.insert("schema".to_owned(), schema_of(k));
        map.insert("operations".to_owned(), json!(k.ops));
        if let Some(allowed) = Self::allowed_values(def, label) {
            map.insert("allowedValues".to_owned(), Value::Array(allowed));
        }
        Some(map)
    }

    fn edit_meta(&self, issue: &IssueRec) -> Value {
        let mut fields = Map::new();
        if let Some(def) = self.project(&issue.project) {
            for (label, required) in self.edit_screen(def, issue) {
                if matches!(label, "issuetype" | "project") || self.lacks_summary(&issue.key, label)
                {
                    continue;
                }
                let required = required
                    || self.required_on_edit.contains(&(
                        issue.project.clone(),
                        issue.issue_type.clone(),
                        label.to_owned(),
                    ))
                    || self
                        .required_of_issue
                        .contains(&(issue.key.clone(), label.to_owned()));
                if let Some(meta) = Self::field_meta(def, label, required) {
                    fields.insert(field_id(label), Value::Object(meta));
                }
            }
        }
        json!({ "fields": fields })
    }

    pub fn create_fields(
        &self,
        key: &str,
        type_id: &str,
        start_at: Option<u32>,
        max_results: Option<u32>,
    ) -> Outcome {
        if max_results.is_some_and(|n| n > 200) {
            return Err(Refusal::new(
                400,
                "Parameter 'maxResults' must not exceed the limit '200'",
            ));
        }
        let def = self.project(key).ok_or_else(|| missing_project(key))?;
        if type_id.is_empty() || !type_id.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(Refusal::new(
                400,
                &format!("'{type_id}' is not a valid ID."),
            ));
        }
        let type_name = def
            .type_with_id(type_id)
            .ok_or_else(|| Refusal::empty(404))?;
        let entries: Vec<Value> = self
            .screen_of(def, type_name)
            .into_iter()
            .filter_map(|(label, required)| {
                let mut map = Self::field_meta(def, label, required)?;
                let allowed = Self::allowed_values(def, label);
                let default = def
                    .profile
                    .default_of(type_name, label)
                    .and_then(|wanted| {
                        allowed.as_ref()?.iter().find(|entry| {
                            entry["name"] == json!(wanted) || entry["value"] == json!(wanted)
                        })
                    })
                    .cloned();
                map.insert("fieldId".to_owned(), json!(field_id(label)));
                map.insert(
                    "hasDefaultValue".to_owned(),
                    json!(default.is_some() || filled_by_jira(label)),
                );
                if let Some(default) = default {
                    map.insert("defaultValue".to_owned(), default);
                }
                Some(Value::Object(map))
            })
            .collect();
        let start = clamp(start_at, 0, usize::MAX);
        let size = clamp(max_results, 50, 200);
        ok(json!({
            "fields": paged(&entries, start, size),
            "startAt": start,
            "maxResults": size,
            "total": entries.len(),
        }))
    }

    fn matches(&self, issue: &IssueRec, query: &Query) -> bool {
        let now = self.now();
        let Some(def) = self.project(&issue.project) else {
            return false;
        };
        query
            .filters
            .iter()
            .all(|filter| Self::holds(issue, def, filter, now))
            && query.either.iter().all(|group| {
                group.iter().any(|part| {
                    part.iter()
                        .all(|filter| Self::holds(issue, def, filter, now))
                })
            })
    }

    fn holds(issue: &IssueRec, def: &ProjectDef, filter: &jql::Filter, now: i64) -> bool {
        let values = &filter.values;
        let any = match filter.field {
            Field::Updated => {
                let limit = now - filter.seconds.unwrap_or(0);
                return match filter.cmp {
                    jql::Cmp::Ge => issue.updated >= limit,
                    jql::Cmp::Gt => issue.updated > limit,
                    jql::Cmp::Le => issue.updated <= limit,
                    jql::Cmp::Lt => issue.updated < limit,
                    _ => false,
                };
            }
            Field::Project => values.iter().any(|v| issue.project.eq_ignore_ascii_case(v)),
            Field::IssueType => values.iter().any(|v| {
                def.type_id(&issue.issue_type).as_deref() == Some(v.as_str())
                    || issue.issue_type.eq_ignore_ascii_case(v)
            }),
            Field::StatusCategory => {
                let category = def
                    .flow()
                    .iter()
                    .find(|(name, _)| *name == issue.status)
                    .map_or("", |(_, c)| *c);
                values.iter().any(|v| category_matches(v, category))
            }
            Field::Status => values.iter().any(|v| {
                issue.status.eq_ignore_ascii_case(v)
                    || def.status_id(&issue.status).as_deref() == Some(v.as_str())
            }),
            Field::Parent if matches!(filter.cmp, jql::Cmp::Is | jql::Cmp::IsNot) => {
                issue.parent.is_none()
            }
            Field::Parent => values.iter().any(|v| {
                issue
                    .parent
                    .as_deref()
                    .is_some_and(|p| p.eq_ignore_ascii_case(v))
            }),
            Field::Labels if matches!(filter.cmp, jql::Cmp::Is | jql::Cmp::IsNot) => {
                issue.labels.is_empty()
            }
            Field::Labels => values.iter().any(|v| issue.labels.contains(v)),
            Field::Assignee if matches!(filter.cmp, jql::Cmp::Is | jql::Cmp::IsNot) => {
                issue.assignee.is_none()
            }
            Field::Assignee => values
                .iter()
                .any(|v| issue.assignee.as_deref() == Some(v.as_str())),
            Field::Priority if matches!(filter.cmp, jql::Cmp::Is | jql::Cmp::IsNot) => {
                issue.priority.is_none()
            }
            Field::Priority => values.iter().any(|v| {
                PRIORITIES.iter().any(|(id, name)| {
                    issue.priority.as_deref() == Some(*name)
                        && (*id == v.as_str() || name.eq_ignore_ascii_case(v))
                })
            }),
            Field::Sprint => values
                .iter()
                .any(|v| v.parse().is_ok_and(|id| holds_sprint(issue, id))),
            Field::Key => values.iter().any(|v| issue.key.eq_ignore_ascii_case(v)),
            Field::Text => values.iter().all(|v| holds_words(&issue.summary, v)),
        };
        any != filter.cmp.is_negative()
    }

    fn compare(&self, ranked: usize, other: usize, order: Order) -> Ordering {
        let (a, b) = (&self.issues[ranked], &self.issues[other]);
        let position = |issue: &IssueRec| {
            self.project(&issue.project)
                .and_then(|d| d.flow().iter().position(|(n, _)| *n == issue.status))
                .unwrap_or(0)
        };
        let ord = match order.field {
            OrderField::Rank => ranked.cmp(&other),
            OrderField::Priority => priority_value_rank(a.priority.as_deref())
                .cmp(&priority_value_rank(b.priority.as_deref())),
            OrderField::Updated => a.updated.cmp(&b.updated),
            OrderField::Created => a.id.cmp(&b.id),
            OrderField::Status => position(a).cmp(&position(b)).then(a.id.cmp(&b.id)),
            OrderField::Key => key_order(&a.key).cmp(&key_order(&b.key)),
        };
        if order.descending { ord.reverse() } else { ord }
    }

    fn found(&self, text: &str) -> Result<(Query, Vec<usize>), Refusal> {
        let query = parse_query(text)?;
        let hits = self.ordered(|issue| self.matches(issue, &query), &query.order);
        Ok((query, hits))
    }

    pub fn matching_keys(&mut self, jql: &str) -> Result<Vec<String>, Refusal> {
        let answer = self.search(jql, Some(5_000), &[], None)?;
        Ok(answer.body["issues"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| row["key"].as_str())
            .map(str::to_owned)
            .collect())
    }

    pub fn search(
        &mut self,
        text: &str,
        max_results: Option<u32>,
        fields: &[String],
        next_page_token: Option<&str>,
    ) -> Outcome {
        let (query, hits) = self.found(text)?;
        self.refuse_unknown(&query)?;
        self.meet_palette_fault(&query, max_results)?;
        self.meet_epic_read_fault(&query, next_page_token)?;
        if let Some(answer) = self.meet_group_search(text, &query, next_page_token)? {
            return Ok(answer);
        }
        if let Some(section) = self.fallback_section(&query) {
            self.meet_section_fault(section, next_page_token)?;
            self.meet_text_fault(Some(section), None, &query)?;
        }
        let at_odds = self.end_at_odds(&query, next_page_token);
        let mut answer = self.token_page(text, &hits, max_results, fields, next_page_token)?;
        match at_odds {
            Some(true) => answer.body["isLast"] = json!(true),
            Some(false) => {
                answer.body["isLast"] = json!(false);
                if let Some(body) = answer.body.as_object_mut() {
                    body.remove("nextPageToken");
                }
            }
            None => {}
        }
        Ok(answer)
    }

    fn end_at_odds(&self, query: &Query, asked: Option<&str>) -> Option<bool> {
        let searched = self.group_of(query, asked)?;
        self.list_faults.iter().find_map(|fault| match fault {
            ListFault::PageEnds {
                group,
                project,
                page,
                token,
            } if searched.of(*group, project) && *page == searched.page => Some(*token),
            _ => None,
        })
    }

    pub fn keep_dated(&mut self, key: &str) {
        self.undated.insert(key.to_owned());
    }

    pub fn add_list_fault(&mut self, fault: ListFault) {
        self.list_faults.push(fault);
    }

    pub fn clear_list_faults(&mut self) {
        self.list_faults.clear();
        self.failed_pages.clear();
    }

    pub fn add_filter_fault(&mut self, fault: FilterFault) {
        self.filter_faults.push(fault);
    }

    pub fn add_phantom_type(&mut self, project: &str, name: &str) {
        let id = (PHANTOM_ID_BASE + self.phantoms.len()).to_string();
        self.phantoms.push(PhantomType {
            project: project.to_owned(),
            name: name.to_owned(),
            id: id.clone(),
        });
        self.add_filter_fault(FilterFault::Refused {
            project: project.to_owned(),
            type_id: id,
        });
    }

    pub fn remove_type(&mut self, project: &str, name: &str) {
        self.issues
            .retain(|i| i.project != project || !i.issue_type.eq_ignore_ascii_case(name));
    }

    #[must_use]
    pub fn type_id_of(&self, project: &str, text: &str) -> Option<String> {
        let def = self.project(project)?;
        let phantom = self.phantoms.iter().find(|p| {
            p.project.eq_ignore_ascii_case(&def.key)
                && (p.id == text || p.name.eq_ignore_ascii_case(text))
        });
        match phantom {
            Some(phantom) => Some(phantom.id.clone()),
            None => def.type_named(text).and_then(|name| def.type_id(name)),
        }
    }

    fn offered_type_ids(&self, def: &ProjectDef) -> BTreeSet<String> {
        def.types()
            .filter(|(_, level)| *level == 0)
            .filter_map(|(name, _)| def.type_id(name))
            .chain(
                self.phantoms
                    .iter()
                    .filter(|p| p.project.eq_ignore_ascii_case(&def.key))
                    .map(|p| p.id.clone()),
            )
            .collect()
    }

    fn holds_type_id(&self, id: &str) -> bool {
        self.projects
            .iter()
            .any(|def| def.type_with_id(id).is_some())
            || self.phantoms.iter().any(|p| p.id == id)
    }

    fn holds_person(&self, account: &str) -> bool {
        let listed = self.people.contains_key(account) && !self.phantom_people.contains(account);
        listed
            || names_account(account)
            || self
                .issues
                .iter()
                .any(|issue| issue.assignee.as_deref() == Some(account))
    }

    fn unknown_value(query: &Query, field: Field, known: impl Fn(&str) -> bool) -> Option<&String> {
        leaves_of(query, field)
            .filter(|f| !f.cmp.is_negative())
            .flat_map(|f| &f.values)
            .filter(|value| !value.eq_ignore_ascii_case("empty"))
            .find(|value| !known(value))
    }

    fn refuse_unknown(&self, query: &Query) -> Result<(), Refusal> {
        self.refuse_unknown_types(query)?;
        self.refuse_unknown_people(query)?;
        self.refuse_unknown_keys(query)?;
        self.refuse_unknown_parents(query)?;
        self.refuse_unknown_priorities(query)?;
        self.refuse_unknown_statuses(query)
    }

    pub fn add_text_fault(
        &mut self,
        project: &str,
        section: Option<FakeSection>,
        word: &str,
        answer: TextAnswer,
    ) {
        self.text_faults.push(TextFault {
            project: project.to_owned(),
            section,
            word: word.to_lowercase(),
            answer,
        });
    }

    pub fn add_palette_fault(&mut self, project: &str, word: &str) {
        self.palette_faults.push(PaletteFault {
            project: project.to_owned(),
            word: word.to_lowercase(),
            spent: false,
        });
    }

    pub fn delay_lists_of(&mut self, account: &str, millis: u64) {
        self.person_delays.push((account.to_owned(), millis));
    }

    pub fn refuse_list_once(&mut self, project: &str, word: &str, message: &str) {
        self.list_refusals.push(ListRefusal {
            project: project.to_owned(),
            word: word.to_lowercase(),
            message: message.to_owned(),
        });
    }

    fn meet_list_refusal(&mut self, project: &str, query: &Query) -> Result<(), Refusal> {
        let typed = typed_words(query);
        let met = self.list_refusals.iter().position(|refusal| {
            refusal.project.eq_ignore_ascii_case(project) && typed.contains(&refusal.word)
        });
        match met {
            Some(at) => {
                let refusal = self.list_refusals.remove(at);
                Err(Refusal::new(400, &refusal.message))
            }
            None => Ok(()),
        }
    }

    fn meet_palette_fault(
        &mut self,
        query: &Query,
        max_results: Option<u32>,
    ) -> Result<(), Refusal> {
        if max_results != Some(GO_TO_ISSUE_LIMIT)
            || leaves_of(query, Field::IssueType).next().is_some()
        {
            return Ok(());
        }
        let Some(project) = single(query, Field::Project) else {
            return Ok(());
        };
        let typed = typed_words(query);
        let met = self.palette_faults.iter_mut().find(|fault| {
            !fault.spent
                && fault.project.eq_ignore_ascii_case(&project)
                && typed.contains(&fault.word)
        });
        match met {
            Some(fault) => {
                fault.spent = true;
                Err(Refusal::empty(500))
            }
            None => Ok(()),
        }
    }

    fn meet_text_fault(
        &self,
        section: Option<FakeSection>,
        project: Option<&str>,
        query: &Query,
    ) -> Result<(), Refusal> {
        let typed = typed_words(query);
        for fault in &self.text_faults {
            let here = match section {
                Some(_) => fault.section == section,
                None => {
                    fault.section.is_none()
                        && project.is_some_and(|key| key.eq_ignore_ascii_case(&fault.project))
                }
            };
            if here && typed.contains(&fault.word) {
                return Err(match &fault.answer {
                    TextAnswer::Refused(message) => Refusal::new(400, message),
                    TextAnswer::Limited => Refusal::limited(0),
                });
            }
        }
        Ok(())
    }

    fn refuse_unknown_people(&self, query: &Query) -> Result<(), Refusal> {
        match Self::unknown_value(query, Field::Assignee, |value| self.holds_person(value)) {
            Some(account) => Err(Refusal::new(
                400,
                &format!("The value '{account}' does not exist for the field 'assignee'."),
            )),
            None => Ok(()),
        }
    }

    fn refuse_unknown_parents(&self, query: &Query) -> Result<(), Refusal> {
        let held = |key: &str| {
            !self.phantom_epics.contains(key)
                && self
                    .issues
                    .iter()
                    .any(|issue| issue.key.eq_ignore_ascii_case(key))
        };
        match Self::unknown_value(query, Field::Parent, held) {
            Some(key) => Err(Refusal::new(
                400,
                &format!("An issue with key '{key}' does not exist for field 'parent'."),
            )),
            None => Ok(()),
        }
    }

    fn refuse_unknown_priorities(&self, query: &Query) -> Result<(), Refusal> {
        let offered = self.offered_priorities();
        let known = |value: &str| {
            is_an_id(value)
                || offered
                    .iter()
                    .any(|(_, name)| name.eq_ignore_ascii_case(value))
        };
        match Self::unknown_value(query, Field::Priority, known) {
            Some(name) => Err(Refusal::new(
                400,
                &format!("The value '{name}' does not exist for the field 'priority'."),
            )),
            None => Ok(()),
        }
    }

    fn refuse_unknown_statuses(&self, query: &Query) -> Result<(), Refusal> {
        let known = |value: &str| {
            is_an_id(value)
                || self.projects.iter().any(|def| {
                    def.flow()
                        .iter()
                        .any(|(name, _)| name.eq_ignore_ascii_case(value))
                })
                || self
                    .issues
                    .iter()
                    .any(|issue| issue.status.eq_ignore_ascii_case(value))
        };
        match Self::unknown_value(query, Field::Status, known) {
            Some(name) => Err(Refusal::new(
                400,
                &format!("The value '{name}' does not exist for the field 'status'."),
            )),
            None => Ok(()),
        }
    }

    fn refuse_unknown_keys(&self, query: &Query) -> Result<(), Refusal> {
        let unknown = leaves_of(query, Field::Key)
            .flat_map(|f| &f.values)
            .find(|value| {
                !self
                    .issues
                    .iter()
                    .any(|issue| issue.key.eq_ignore_ascii_case(value))
            });
        match unknown {
            Some(key) => Err(Refusal::new(
                400,
                &format!("An issue with key '{key}' does not exist for field 'key'."),
            )),
            None => Ok(()),
        }
    }

    fn refuse_unknown_types(&self, query: &Query) -> Result<(), Refusal> {
        let unknown = leaves_of(query, Field::IssueType)
            .flat_map(|f| &f.values)
            .any(|value| {
                !value.is_empty()
                    && value.bytes().all(|b| b.is_ascii_digit())
                    && !self.holds_type_id(value)
            });
        if unknown {
            return Err(Refusal::new(400, TYPE_INVALID));
        }
        Ok(())
    }

    fn filter_refusal(&self, searched: &GroupSearch) -> Option<Refusal> {
        let def = self.project(&searched.project)?;
        let offered = self.offered_type_ids(def);
        let asked: BTreeSet<String> = searched
            .types
            .iter()
            .map(|text| {
                self.type_id_of(&def.key, text)
                    .unwrap_or_else(|| text.clone())
            })
            .collect();
        let filtered =
            !asked.is_empty() && asked.is_subset(&offered) && asked.len() < offered.len();
        if !filtered {
            return None;
        }
        let hit = |wanted: fn(&FilterFault) -> bool| {
            self.filter_faults
                .iter()
                .any(|fault| wanted(fault) && fault.meets(&def.key, &asked))
        };
        if hit(|fault| matches!(fault, FilterFault::Refused { .. })) {
            return Some(Refusal::new(400, TYPE_INVALID));
        }
        if hit(|fault| matches!(fault, FilterFault::Failed { .. })) {
            return Some(Refusal::empty(500));
        }
        if hit(|fault| matches!(fault, FilterFault::Limited { .. })) {
            return Some(Refusal::limited(0));
        }
        None
    }

    #[must_use]
    pub fn group_search(&self, text: &str, token: Option<&str>) -> Option<GroupSearch> {
        let query = jql::parse(text).ok()?;
        self.group_of(&query, token)
    }

    #[must_use]
    pub fn group_delay(&mut self, searched: &GroupSearch) -> Option<u64> {
        for fault in &mut self.list_faults {
            if let ListFault::FirstDelayed {
                group,
                project,
                millis,
                spent,
            } = fault
                && !*spent
                && !searched.token
                && searched.of(*group, project)
            {
                *spent = true;
                return Some(*millis);
            }
        }
        if searched.group == FakeGroup::Open {
            let held = self
                .person_delays
                .iter()
                .find(|(account, _)| searched.people.contains(account));
            if let Some((_, millis)) = held {
                return Some(*millis);
            }
        }
        if !searched.token && !searched.text && !searched.picks {
            return None;
        }
        self.list_faults
            .iter()
            .filter_map(|fault| match fault {
                ListFault::Delayed {
                    group,
                    project,
                    millis,
                } if searched.of(*group, project) => Some(*millis),
                _ => None,
            })
            .max()
    }

    fn group_of(&self, query: &Query, token: Option<&str>) -> Option<GroupSearch> {
        let project = single(query, Field::Project)?;
        let first = query.order.first().map(|order| order.field);
        let by_parent = query.filters.iter().any(|f| f.field == Field::Parent);
        let group = if lists_open(query) {
            FakeGroup::Open
        } else if by_parent && first == Some(OrderField::Status) {
            FakeGroup::Children
        } else if lists_not_done(query) && first == Some(OrderField::Updated) {
            FakeGroup::OpenEpics
        } else if first == Some(OrderField::Key) && self.asks_candidates(&project, query) {
            FakeGroup::Candidates
        } else {
            let category = single(query, Field::StatusCategory)?;
            let windowed = query.filters.iter().any(|f| f.field == Field::Updated);
            if !category_matches(&category, "done") {
                return None;
            }
            if windowed {
                FakeGroup::Done
            } else if first == Some(OrderField::Updated) {
                FakeGroup::DoneEpics
            } else {
                return None;
            }
        };
        let page = self.page_of(token).unwrap_or(1);
        Some(GroupSearch {
            group,
            project,
            page,
            text: query
                .filters
                .iter()
                .chain(query.group_leaves())
                .any(|f| f.field == Field::Text),
            picks: query
                .group_leaves()
                .any(|f| !matches!(f.field, Field::Key | Field::Text))
                || query.filters.iter().any(|f| {
                    matches!(
                        f.field,
                        Field::Parent
                            | Field::Assignee
                            | Field::Labels
                            | Field::Priority
                            | Field::Status
                    )
                }),
            token: token.is_some(),
            types: query
                .filters
                .iter()
                .filter(|f| f.field == Field::IssueType && !f.cmp.is_negative())
                .flat_map(|f| f.values.iter().cloned())
                .collect(),
            people: leaves_of(query, Field::Assignee)
                .flat_map(|f| f.values.iter().cloned())
                .collect(),
        })
    }

    fn asks_candidates(&self, project: &str, query: &Query) -> bool {
        let epic = self.type_id_of(project, "Epic");
        let mut types = query
            .filters
            .iter()
            .filter(|f| f.field == Field::IssueType)
            .peekable();
        let named = types.peek().is_some();
        let epics = types.any(|f| epic.as_ref().is_some_and(|epic| f.values.contains(epic)));
        named
            && !epics
            && lists_not_done(query)
            && !query
                .filters
                .iter()
                .chain(query.group_leaves())
                .any(|f| f.field == Field::Parent)
    }

    fn meet_group_search(
        &mut self,
        scope: &str,
        query: &Query,
        token: Option<&str>,
    ) -> Result<Option<Answer>, Refusal> {
        let Some(searched) = self.group_of(query, token) else {
            return Ok(None);
        };
        if matches!(searched.group, FakeGroup::Open | FakeGroup::Done)
            && let Some(refusal) = self.filter_refusal(&searched)
        {
            return Err(refusal);
        }
        if searched.group == FakeGroup::Open {
            self.meet_list_refusal(&searched.project, query)?;
        }
        if searched.group == FakeGroup::Candidates {
            self.meet_text_fault(None, Some(&searched.project), query)?;
        }
        let asked = token.unwrap_or_default();
        for (at, fault) in self.list_faults.iter_mut().enumerate() {
            match fault {
                ListFault::PageWaits {
                    group,
                    project,
                    page,
                    wait,
                    times,
                } if searched.of(*group, project) && *page == searched.page && *times > 0 => {
                    *times -= 1;
                    return Err(Refusal::limited_saying(wait.as_deref()));
                }
                ListFault::PageAnswers {
                    group,
                    project,
                    page,
                    answer,
                } if searched.of(*group, project) && *page == searched.page => {
                    let met = self.failed_pages.entry(at).or_default();
                    if met.insert(asked.to_owned()) {
                        return match answer {
                            PageAnswer::Failed => Err(Refusal::new(500, GROUP_PAGE_FAILED)),
                            PageAnswer::SignedOut => Err(Refusal::empty(401)),
                            PageAnswer::Limited => Err(Refusal::limited(PAGE_WAIT_SECONDS)),
                            PageAnswer::Unreadable => ok(json!({"issues": "not a list"})).map(Some),
                            PageAnswer::Empty => {
                                self.next_token += 1;
                                let next = format!("fake-page-{}", self.next_token);
                                met.insert(next.clone());
                                let offset = self.tokens.get(asked).map_or(0, |(_, at, _)| *at);
                                self.tokens.insert(
                                    next.clone(),
                                    (scope.to_owned(), offset, searched.page),
                                );
                                ok(json!({"issues": [], "isLast": false, "nextPageToken": next}))
                                    .map(Some)
                            }
                        };
                    }
                }
                ListFault::Limited {
                    group,
                    project,
                    seconds,
                    times,
                } if searched.of(*group, project) => match times {
                    Some(0) => {}
                    Some(left) => {
                        *left -= 1;
                        return Err(Refusal::limited(*seconds));
                    }
                    None => return Err(Refusal::limited(*seconds)),
                },
                _ => {}
            }
        }
        Ok(None)
    }

    #[must_use]
    pub fn page_of(&self, token: Option<&str>) -> Option<u32> {
        match token {
            None => Some(1),
            Some(token) => self.tokens.get(token).map(|(_, _, page)| *page),
        }
    }

    #[must_use]
    pub fn section_named(&self, project: &str, name: &str) -> Option<FakeSection> {
        let def = self.project(project)?;
        let boards = self.boards_of(def);
        if let Some(sprint) = self.sprints.iter().find(|sprint| {
            sprint.name == name && boards.iter().any(|board| board.id == sprint.board)
        }) {
            return Some(FakeSection::Sprint(sprint.id));
        }
        match name {
            "Board" => boards
                .iter()
                .find(|board| board.kind != "scrum")
                .map(|board| FakeSection::Cards(board.id)),
            "Backlog" => boards.first().map(|board| FakeSection::Backlog(board.id)),
            _ => None,
        }
    }

    pub fn add_section_fault(&mut self, section: FakeSection, page: u32) {
        self.section_faults.push(SectionFault {
            section,
            page,
            spent: false,
        });
    }

    pub fn make_filter_unreadable(&mut self, board: u32) {
        self.unreadable_filters.insert(board);
    }

    fn meet_section_fault(
        &mut self,
        section: FakeSection,
        token: Option<&str>,
    ) -> Result<(), Refusal> {
        let Some(page) = self.page_of(token) else {
            return Ok(());
        };
        for fault in &mut self.section_faults {
            if fault.section == section && fault.page == page && !fault.spent {
                fault.spent = true;
                return Err(Refusal::new(500, GROUP_PAGE_FAILED));
            }
        }
        Ok(())
    }

    fn shows_card(&self, board: &BoardDef, issue: &IssueRec) -> bool {
        board.shows(&issue.status)
            && (board.kind != "scrum"
                || self.in_a_sprint(issue, |sprint| {
                    sprint.board == board.id && sprint.state == "active"
                }))
    }

    fn fallback_section(&self, query: &Query) -> Option<FakeSection> {
        let project = single(query, Field::Project)?;
        let backlog = query
            .filters
            .iter()
            .any(|filter| filter.field == Field::Status)
            && query
                .filters
                .iter()
                .all(|filter| filter.field != Field::StatusCategory)
            && query
                .order
                .first()
                .is_some_and(|order| order.field == OrderField::Rank);
        if !backlog {
            return None;
        }
        let def = self.project(&project)?;
        self.boards_of(def)
            .iter()
            .find(|board| board.kind != "scrum")
            .map(|board| FakeSection::Backlog(board.id))
    }

    fn holds_section(&self, section: FakeSection, issue: &IssueRec) -> bool {
        match section {
            FakeSection::Sprint(id) => holds_sprint(issue, id),
            FakeSection::Backlog(id) => self.find_board(id).is_some_and(|(def, board)| {
                issue.project == def.key
                    && board.keeps_in_backlog(
                        &issue.status,
                        self.in_a_sprint(issue, |sprint| sprint.state != "closed"),
                    )
            }),
            FakeSection::Cards(id) => self.find_board(id).is_some_and(|(def, board)| {
                issue.project == def.key && self.shows_card(&board, issue)
            }),
        }
    }

    fn section_statuses(&self, section: FakeSection) -> Vec<String> {
        let flat = |columns: Vec<&(String, Vec<String>)>| -> Vec<String> {
            columns
                .into_iter()
                .flat_map(|(_, statuses)| statuses.iter().cloned())
                .collect()
        };
        match section {
            FakeSection::Sprint(id) => self
                .sprint_def(id)
                .and_then(|sprint| self.board_def(sprint.board))
                .map_or_else(Vec::new, |board| flat(board.columns.iter().collect())),
            FakeSection::Cards(id) => self.board_def(id).map_or_else(Vec::new, |board| {
                let backlog = board.backlog_column();
                flat(
                    board
                        .columns
                        .iter()
                        .enumerate()
                        .filter(|(at, _)| Some(*at) != backlog)
                        .map(|(_, column)| column)
                        .collect(),
                )
            }),
            FakeSection::Backlog(id) => self.board_def(id).map_or_else(Vec::new, |board| {
                if board.kind == "scrum" {
                    let last = board.columns.len().saturating_sub(1);
                    flat(board.columns.iter().take(last).collect())
                } else {
                    let at = board.backlog_column();
                    flat(
                        at.and_then(|at| board.columns.get(at))
                            .into_iter()
                            .collect(),
                    )
                }
            }),
        }
    }

    fn section_positions(&self, project: &str, section: Option<FakeSection>) -> Vec<usize> {
        let Some(def) = self.project(project) else {
            return Vec::new();
        };
        (0..self.issues.len())
            .filter(|at| {
                let issue = &self.issues[*at];
                if let Some(section) = section {
                    return self.holds_section(section, issue);
                }
                let done = def
                    .flow()
                    .iter()
                    .find(|(name, _)| *name == issue.status)
                    .is_some_and(|(_, category)| category_matches("done", category));
                issue.project.eq_ignore_ascii_case(project) && issue.issue_type != "Epic" && !done
            })
            .collect()
    }

    fn last_positions(
        &self,
        project: &str,
        section: Option<FakeSection>,
        count: usize,
    ) -> Result<(Vec<usize>, Vec<usize>), String> {
        let held = self.section_positions(project, section);
        if count > held.len() {
            return Err(format!(
                "the section holds {} issues and {count} were asked",
                held.len()
            ));
        }
        let (rest, last) = held.split_at(held.len() - count);
        Ok((rest.to_vec(), last.to_vec()))
    }

    pub fn word_the_last_issues(
        &mut self,
        project: &str,
        section: Option<FakeSection>,
        word: &str,
        count: usize,
    ) -> Result<(), String> {
        let (_, last) = self.last_positions(project, section, count)?;
        for at in last {
            self.issues[at].summary.push(' ');
            self.issues[at].summary.push_str(word);
        }
        Ok(())
    }

    pub fn type_the_last_issues(
        &mut self,
        project: &str,
        section: Option<FakeSection>,
        type_name: &str,
        count: usize,
    ) -> Result<(), String> {
        let def = self
            .project(project)
            .ok_or_else(|| format!("no project {project}"))?;
        if def.type_id(type_name).is_none() {
            return Err(format!("project {project} has no type {type_name}"));
        }
        let (rest, last) = self.last_positions(project, section, count)?;
        for at in rest {
            "Task".clone_into(&mut self.issues[at].issue_type);
        }
        for at in last {
            type_name.clone_into(&mut self.issues[at].issue_type);
        }
        Ok(())
    }

    pub fn fill_section(&mut self, project: &str, section: FakeSection, name: &str, count: usize) {
        let gone: BTreeSet<String> = self
            .issues
            .iter()
            .filter(|issue| self.holds_section(section, issue))
            .map(|issue| issue.key.clone())
            .collect();
        self.issues.retain(|issue| !gone.contains(&issue.key));
        for issue in &mut self.issues {
            if issue.parent.as_ref().is_some_and(|key| gone.contains(key)) {
                issue.parent = None;
            }
        }
        let statuses = self.section_statuses(section);
        let sprint = match section {
            FakeSection::Sprint(id) => self.sprint_def(id).map(|sprint| sprint_value(sprint, true)),
            FakeSection::Backlog(_) | FakeSection::Cards(_) => None,
        };
        for at in 0..count {
            let status = statuses
                .get(at % statuses.len().max(1))
                .map_or("To Do", String::as_str);
            let kind = ["Bug", "Story", "Task"][at % 3];
            let summary = format!("{name} issue {}", at + 1);
            let updated = -60 - i64::try_from(at).unwrap_or_default();
            self.put_issue(project, kind, &summary, status, "Medium", updated);
            if let (Some(sprint), Some(issue)) = (&sprint, self.issues.last_mut()) {
                issue
                    .extra
                    .insert(SPRINT_FIELD.to_owned(), json!([sprint.clone()]));
            }
        }
    }

    pub fn sprint_issues(&mut self, sprint: &str, ask: &PageAsk) -> Outcome {
        let wanted = sprint
            .parse()
            .ok()
            .and_then(|id: u32| self.sprint_def(id))
            .ok_or_else(|| missing_sprint(sprint))?
            .id;
        self.meet_section_fault(FakeSection::Sprint(wanted), ask.token)?;
        let text = ask.stated_text();
        let query = text.map(parse_query).transpose()?;
        if let Some(query) = &query {
            self.refuse_unknown(query)?;
            self.meet_text_fault(Some(FakeSection::Sprint(wanted)), None, query)?;
        }
        let order = query.as_ref().map_or_default(|query| query.order.clone());
        let hits = self.ordered(
            |issue| {
                holds_sprint(issue, wanted)
                    && query
                        .as_ref()
                        .is_none_or(|query| self.matches(issue, query))
            },
            &order,
        );
        let scope = format!("sprint {wanted} {}", text.unwrap_or_default());
        self.token_page(&scope, &hits, ask.max_results, ask.fields, ask.token)
    }

    fn ordered(&self, keep: impl Fn(&IssueRec) -> bool, order: &[Order]) -> Vec<usize> {
        let mut hits: Vec<usize> = (0..self.issues.len())
            .filter(|at| keep(&self.issues[*at]))
            .collect();
        if !order.is_empty() {
            hits.sort_by(|a, b| {
                order
                    .iter()
                    .map(|o| self.compare(*a, *b, *o))
                    .find(|o| o.is_ne())
                    .unwrap_or(Ordering::Equal)
            });
        }
        hits
    }

    fn token_page(
        &mut self,
        scope: &str,
        hits: &[usize],
        max_results: Option<u32>,
        fields: &[String],
        next_page_token: Option<&str>,
    ) -> Outcome {
        let offset = match next_page_token {
            None => 0,
            Some(token) => match self.tokens.get(token) {
                Some((issued, at, _)) if issued == scope => *at,
                _ => return Err(Refusal::new(400, BAD_TOKEN)),
            },
        };
        let size = match max_results {
            None | Some(0) => DEFAULT_PAGE,
            Some(n) => clamp(Some(n), DEFAULT_PAGE, 5_000),
        };
        let rows: Vec<Value> = hits
            .iter()
            .skip(offset)
            .take(size)
            .map(|at| {
                let issue = &self.issues[*at];
                if fields.is_empty() {
                    json!({"id": issue.id.to_string(), "key": issue.key, "fields": {}})
                } else {
                    self.issue_body(issue, fields)
                }
            })
            .collect();
        let more = offset + size < hits.len();
        let mut body = json!({"issues": rows, "isLast": !more});
        if more {
            self.next_token += 1;
            let token = format!("fake-page-{}", self.next_token);
            let page = u32::try_from((offset + size) / size + 1).unwrap_or(u32::MAX);
            self.tokens
                .insert(token.clone(), (scope.to_owned(), offset + size, page));
            body["nextPageToken"] = json!(token);
        }
        ok(body)
    }

    pub fn scripted_search_page(
        &self,
        keys: &[String],
        is_last: Option<bool>,
        token: Option<String>,
        fields: &[String],
    ) -> Outcome {
        let rows: Vec<Value> = keys
            .iter()
            .filter_map(|key| self.issue(key))
            .map(|issue| self.issue_body(issue, fields))
            .collect();
        let mut body = json!({"issues": rows});
        if let Some(is_last) = is_last {
            body["isLast"] = json!(is_last);
        }
        if let Some(token) = token {
            body["nextPageToken"] = json!(token);
        }
        ok(body)
    }

    pub fn read_issue(&self, key: &str, fields: Option<&str>, expand: Option<&str>) -> Outcome {
        let issue = self.issue(key).ok_or_else(missing_issue)?;
        let names: Vec<String> = match fields {
            None => vec!["*all".to_owned()],
            Some(list) => list
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect(),
        };
        let (map, wanted) = self.fields_for(issue, &names);
        let mut body = json!({
            "id": issue.id.to_string(),
            "key": issue.key,
            "self": issue_url(issue.id),
            "fields": map,
        });
        let expands: Vec<&str> = expand.map_or_default(|e| e.split(',').map(str::trim).collect());
        let present: Vec<&String> = wanted.iter().filter(|n| map_has(&body, n)).collect();
        if expands.contains(&"names") {
            let mut names = Map::new();
            for id in &present {
                names.insert((*id).clone(), json!(name_of(id)));
            }
            body["names"] = Value::Object(names);
        }
        if expands.contains(&"schema") {
            let mut schema = Map::new();
            for id in &present {
                if let Some(k) = label_for(id).and_then(kind) {
                    schema.insert((*id).clone(), schema_of(k));
                }
            }
            body["schema"] = Value::Object(schema);
        }
        if expands.contains(&"editmeta") {
            body["editmeta"] = self.edit_meta(issue);
        }
        ok(body)
    }

    fn offers_for(&self, issue: &IssueRec) -> Vec<Offer> {
        if let Some(list) = self.offers.get(&issue.key) {
            return list.clone();
        }
        let Some(def) = self.project(&issue.project) else {
            return Vec::new();
        };
        let own = self.issue_flows.get(&issue.key);
        def.flow()
            .iter()
            .enumerate()
            .filter(|(_, (name, _))| match own {
                Some(moves) => moves
                    .iter()
                    .any(|(from, to)| *from == issue.status && to == name),
                None => *name != issue.status && self.reaches(def, &issue.status, name),
            })
            .map(|(at, (name, _))| Offer {
                id: ((at + 1) * 10 + 1).to_string(),
                target: (*name).to_owned(),
            })
            .collect()
    }

    fn comment_value(&self, issue: &IssueRec, comment: &CommentRec) -> Value {
        let mut body = json!({
            "id": comment.id.to_string(),
            "self": format!("{}/comment/{}", issue_url(issue.id), comment.id),
            "body": comment.body,
            "created": format_time(comment.created),
            "updated": format_time(comment.updated),
        });
        if let Some(author) = &comment.author {
            body["author"] = self.person(author);
            body["updateAuthor"] = self.person(author);
        }
        body
    }

    pub fn issue_comments(
        &self,
        key: &str,
        start_at: Option<u32>,
        max_results: Option<u32>,
        order_by: Option<&str>,
    ) -> Outcome {
        let issue = self.issue(key).ok_or_else(missing_issue)?;
        if order_by.is_some_and(|order| !order.trim().eq_ignore_ascii_case("created")) {
            return Err(Refusal::new(400, "The orderBy value is not supported."));
        }
        let start = clamp(start_at, 0, usize::MAX);
        let size = clamp(max_results, COMMENT_PAGE_CAP, COMMENT_PAGE_CAP);
        let values: Vec<Value> = paged(&issue.comments, start, size)
            .iter()
            .map(|comment| self.comment_value(issue, comment))
            .collect();
        ok(json!({
            "startAt": start,
            "maxResults": size,
            "total": issue.comments.len(),
            "comments": values,
        }))
    }

    pub fn add_comment(
        &mut self,
        key: &str,
        author: Option<&str>,
        body: Value,
        created: i64,
        updated: i64,
    ) -> Option<String> {
        self.next_comment += 1;
        let id = 10_000 + self.next_comment;
        let issue = self.issue_mut(key)?;
        issue.comments.push(CommentRec {
            id,
            author: author.map(str::to_owned),
            body,
            created,
            updated,
        });
        Some(id.to_string())
    }

    pub fn write_comment(&mut self, key: &str, payload: &Value) -> Outcome {
        self.issue(key).ok_or_else(missing_issue)?;
        let body = comment_body(payload)?;
        let at = self.tick();
        self.add_comment(key, Some(MANAGER_ID), body, at, at);
        let issue = self.issue(key).ok_or_else(missing_issue)?;
        let comment = issue.comments.last().ok_or_else(missing_issue)?;
        Ok(done(201, self.comment_value(issue, comment)))
    }

    pub fn edit_comment(&mut self, key: &str, id: &str, payload: &Value) -> Outcome {
        self.issue(key).ok_or_else(missing_issue)?;
        let body = comment_body(payload)?;
        let at = self.tick();
        let issue = self.issue_mut(key).ok_or_else(missing_issue)?;
        let comment = issue
            .comments
            .iter_mut()
            .find(|comment| comment.id.to_string() == id)
            .ok_or_else(|| {
                Refusal::new(404, &format!("Can not find a comment for the id: {id}."))
            })?;
        comment.body = body;
        comment.updated = at;
        let issue = self.issue(key).ok_or_else(missing_issue)?;
        let comment = issue
            .comments
            .iter()
            .find(|comment| comment.id.to_string() == id)
            .ok_or_else(missing_issue)?;
        ok(self.comment_value(issue, comment))
    }

    pub fn transitions(&self, key: &str) -> Outcome {
        let issue = self.issue(key).ok_or_else(missing_issue)?;
        let def = self.project(&issue.project).ok_or_else(missing_issue)?;
        let list: Vec<Value> = self
            .offers_for(issue)
            .iter()
            .map(|offer| {
                let screen = self.screen_for(def, &offer.target);
                let mut transition = json!({
                    "id": offer.id,
                    "name": offer.target,
                    "to": def.status(&offer.target),
                    "hasScreen": screen.is_some(),
                    "isAvailable": true,
                    "isGlobal": false,
                    "isInitial": false,
                    "isConditional": false,
                    "isLooped": false,
                });
                if let Some(screen) = screen {
                    transition["fields"] = screen_fields(screen);
                }
                transition
            })
            .collect();
        ok(json!({"transitions": list}))
    }

    fn screen_for(&self, def: &ProjectDef, target: &str) -> Option<ScreenKind> {
        let named = self
            .transition_screen
            .as_ref()
            .filter(|screen| screen.target.eq_ignore_ascii_case(target))
            .map(|screen| screen.kind);
        named.or_else(|| {
            let kind = self.project_screens.get(&def.key)?;
            def.flow()
                .iter()
                .any(|(name, category)| name.eq_ignore_ascii_case(target) && *category == "done")
                .then_some(*kind)
        })
    }

    pub fn run_transition(&mut self, key: &str, id: &str) -> Outcome {
        let issue = self.issue(key).ok_or_else(missing_issue)?;
        let offer = self
            .offers_for(issue)
            .into_iter()
            .find(|o| o.id == id)
            .ok_or_else(|| {
                Refusal::new(
                    400,
                    &format!("Transition id '{id}' is not valid for this issue."),
                )
            })?;
        let def = self.project(&issue.project).ok_or_else(missing_issue)?;
        if matches!(
            self.screen_for(def, &offer.target),
            Some(ScreenKind::Required | ScreenKind::RequiredPair)
        ) {
            return Err(field_error("resolution", "Resolution is required."));
        }
        let at = self.tick();
        if let Some(issue) = self.issue_mut(key) {
            issue.status = offer.target;
            issue.updated = at;
        }
        Ok(done(204, Value::Null))
    }

    pub fn create_issue(&mut self, payload: &Value) -> Outcome {
        let fields = payload
            .get("fields")
            .and_then(Value::as_object)
            .ok_or_else(bad_payload)?;
        let project_ref = fields
            .get("project")
            .and_then(|p| p.get("key").or_else(|| p.get("id")))
            .and_then(text_of)
            .unwrap_or_default();
        let def = self
            .project_by_key_or_id(project_ref)
            .ok_or_else(|| field_error("project", "Specify a valid project ID or key"))?
            .clone();
        let type_ref = fields
            .get("issuetype")
            .and_then(|t| t.get("id").or_else(|| t.get("name")))
            .and_then(text_of)
            .unwrap_or_default();
        let type_name = def
            .type_named(type_ref)
            .ok_or_else(|| field_error("issuetype", "Specify an issue type"))?;
        let summary = fields.get("summary").and_then(text_of).unwrap_or_default();
        if let Some(refusal) = summary_refusal(summary) {
            return Err(refusal);
        }
        let screen = self.screen_of(&def, type_name);
        for key in fields.keys() {
            let allowed = label_for(key).is_some_and(|l| screen.iter().any(|(s, _)| *s == l));
            if !allowed {
                return Err(off_screen(key));
            }
        }
        refuse_unreadable(&screen, fields)?;
        for (label, required) in &screen {
            let supplied = label_for(&field_id(label)).is_some()
                && fields.get(&field_id(label)).is_some_and(|v| !v.is_null());
            if *required && !supplied && !filled_by_jira(label) {
                let name = kind(label).map_or(*label, |k| k.name);
                return Err(field_error(
                    &field_id(label),
                    &format!("{name} is required."),
                ));
            }
        }
        let at = self.tick();
        let counter = self.counters.get(&def.key).copied().unwrap_or(0) + 1;
        let mut issue = IssueRec {
            id: 10_000 + self.next_id + 1,
            key: format!("{}-{counter}", def.key),
            project: def.key.clone(),
            issue_type: type_name.to_owned(),
            summary: summary.to_owned(),
            status: def.profile.initial().to_owned(),
            priority: self.priority_for(&def.key, type_name, DEFAULT_PRIORITY),
            ..IssueRec::untouched(at)
        };
        for (name, value) in fields {
            if let Some(label) = label_for(name) {
                self.set_field(&mut issue, label, value)?;
            }
        }
        self.counters.insert(def.key.clone(), counter);
        self.next_id += 1;
        let body = json!({
            "id": issue.id.to_string(),
            "key": issue.key,
            "self": issue_url(issue.id),
        });
        self.issues.push(issue);
        Ok(done(201, body))
    }

    pub fn edit_issue(&mut self, key: &str, payload: &Value) -> Outcome {
        let current = self.issue(key).ok_or_else(missing_issue)?.clone();
        let def = self
            .project(&current.project)
            .ok_or_else(missing_issue)?
            .clone();
        let object = payload.as_object().ok_or_else(bad_payload)?;
        let fields = match object.get("fields") {
            None => Map::new(),
            Some(value) => value.as_object().ok_or_else(bad_payload)?.clone(),
        };
        let update = match object.get("update") {
            None => Map::new(),
            Some(value) => value.as_object().ok_or_else(bad_payload)?.clone(),
        };
        let screen = self.edit_screen(&def, &current);
        for name in fields.keys().chain(update.keys()) {
            let allowed = label_for(name).is_some_and(|l| {
                !self.lacks_summary(key, l) && screen.iter().any(|(s, _)| *s == l)
            });
            if !allowed {
                return Err(off_screen(name));
            }
        }
        refuse_plain_paragraph(&screen, &fields)?;
        let mut issue = current;
        for (name, value) in &fields {
            if let Some(label) = label_for(name) {
                self.set_field(&mut issue, label, value)?;
            }
        }
        let mut written = !fields.is_empty() || update.is_empty();
        for (name, ops) in &update {
            if let Some(label) = label_for(name) {
                written |= self.apply_update(&mut issue, label, ops)?;
            }
        }
        if written && !self.undated.contains(&issue.key) {
            issue.updated = self.tick();
        }
        if let Some(slot) = self.issue_mut(key) {
            *slot = issue;
        }
        Ok(done(204, Value::Null))
    }

    pub(super) fn seed_field(&mut self, key: &str, field_id: &str, value: &Value) {
        let (Some(mut issue), Some(label)) = (self.issue(key).cloned(), label_for(field_id)) else {
            return;
        };
        if self.set_field(&mut issue, label, value).is_ok()
            && let Some(slot) = self.issue_mut(key)
        {
            *slot = issue;
        }
    }

    fn list_get(issue: &IssueRec, label: &str) -> Vec<Value> {
        if label == "labels" {
            return issue.labels.iter().map(|l| json!(l)).collect();
        }
        issue
            .extra
            .get(label)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    fn list_put(issue: &mut IssueRec, label: &str, items: Vec<Value>) {
        if label == "labels" {
            issue.labels = items
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
        } else {
            issue.extra.insert(label.to_owned(), Value::Array(items));
        }
    }

    fn normalise_item(
        &self,
        issue: &IssueRec,
        label: &str,
        item: &Value,
    ) -> Result<Value, Refusal> {
        let def = self.project(&issue.project).ok_or_else(missing_issue)?;
        let id = field_id(label);
        match label {
            "labels" => item.as_str().map(|s| json!(s)).ok_or_else(bad_payload),
            "components" | "fixVersions" | "versions" => {
                let list = Self::allowed_values(def, label).unwrap_or_default();
                let name = item.get("name").and_then(text_of);
                let wanted = item.get("id").and_then(text_of);
                list.into_iter()
                    .find(|entry| {
                        name.is_some_and(|n| entry["name"] == json!(n))
                            || wanted.is_some_and(|w| entry["id"] == json!(w))
                    })
                    .ok_or_else(|| field_error(&id, "The value is not valid."))
            }
            "cf[Severity]" | "cf[Escalation]" | "cf[Browsers]" | "cf[Regions]" => {
                let list = Self::allowed_values(def, label).unwrap_or_default();
                let name = item.get("value").and_then(text_of);
                let wanted = item.get("id").and_then(text_of);
                list.into_iter()
                    .find(|entry| {
                        name.is_some_and(|n| entry["value"] == json!(n))
                            || wanted.is_some_and(|w| entry["id"] == json!(w))
                    })
                    .map(|entry| json!({"value": entry["value"]}))
                    .ok_or_else(|| field_error(&id, "The option is not valid."))
            }
            _ => Err(bad_payload()),
        }
    }

    fn apply_update(
        &self,
        issue: &mut IssueRec,
        label: &str,
        ops: &Value,
    ) -> Result<bool, Refusal> {
        let ops = ops.as_array().ok_or_else(bad_payload)?;
        let mut written = false;
        for op in ops {
            let op = op.as_object().ok_or_else(bad_payload)?;
            if label == "parent" {
                if let Some(value) = op.get("set")
                    && value.get("none").and_then(Value::as_bool) != Some(true)
                {
                    self.set_field(issue, label, value)?;
                    written = true;
                }
                continue;
            }
            written = true;
            if !matches!(
                label,
                "labels"
                    | "components"
                    | "fixVersions"
                    | "versions"
                    | "cf[Browsers]"
                    | "cf[Regions]"
            ) {
                if let Some(value) = op.get("set") {
                    self.set_field(issue, label, value)?;
                }
                continue;
            }
            let mut items = Self::list_get(issue, label);
            if let Some(value) = op.get("add") {
                let item = self.normalise_item(issue, label, value)?;
                if !items.contains(&item) {
                    items.push(item);
                }
            }
            if let Some(value) = op.get("remove") {
                let item = self.normalise_item(issue, label, value)?;
                items.retain(|existing| *existing != item);
            }
            if let Some(value) = op.get("set") {
                let list = value.as_array().ok_or_else(bad_payload)?;
                items = list
                    .iter()
                    .map(|v| self.normalise_item(issue, label, v))
                    .collect::<Result<_, _>>()?;
            }
            Self::list_put(issue, label, items);
        }
        Ok(written)
    }

    #[allow(clippy::too_many_lines)]
    fn set_field(&self, issue: &mut IssueRec, label: &str, value: &Value) -> Result<(), Refusal> {
        let id = field_id(label);
        match label {
            "issuetype" | "project" => {}
            "summary" => {
                let text = value.as_str().unwrap_or_default();
                if let Some(refusal) = summary_refusal(text) {
                    return Err(refusal);
                }
                text.clone_into(&mut issue.summary);
            }
            "description" => {
                issue.description = (!value.is_null()).then(|| value.clone());
            }
            "priority" => {
                issue.priority = if value.is_null() {
                    None
                } else {
                    let name =
                        priority_named(self.offered_priorities(), value).ok_or_else(|| {
                            field_error("priority", "The priority selected is invalid.")
                        })?;
                    Some(name.to_owned())
                };
            }
            "reporter" => {
                issue.reporter = match value {
                    Value::Object(map) => map
                        .get("accountId")
                        .and_then(text_of)
                        .map(str::to_owned)
                        .ok_or_else(bad_payload)?,
                    Value::Null => return Err(field_error("reporter", "Reporter is required.")),
                    _ => return Err(bad_payload()),
                };
            }
            "assignee" => {
                issue.assignee = match value {
                    Value::Null => None,
                    Value::Object(map) => map.get("accountId").and_then(text_of).map(str::to_owned),
                    _ => return Err(bad_payload()),
                };
            }
            "parent" => {
                issue.parent = match value {
                    Value::Null => None,
                    Value::Object(map) => {
                        let target = map.get("key").and_then(text_of).ok_or_else(bad_payload)?;
                        if self.issue(target).is_none() {
                            return Err(field_error("parent", "Issue does not exist"));
                        }
                        Some(target.to_owned())
                    }
                    _ => return Err(bad_payload()),
                };
            }
            "labels" | "components" | "fixVersions" | "versions" | "cf[Browsers]"
            | "cf[Regions]" => {
                let list = if value.is_null() {
                    Vec::new()
                } else {
                    value.as_array().ok_or_else(bad_payload)?.clone()
                };
                let items = list
                    .iter()
                    .map(|v| self.normalise_item(issue, label, v))
                    .collect::<Result<Vec<_>, _>>()?;
                Self::list_put(issue, label, items);
            }
            "cf[Severity]" | "cf[Escalation]" => {
                if value.is_null() {
                    issue.extra.remove(label);
                } else {
                    let item = self.normalise_item(issue, label, value)?;
                    issue.extra.insert(label.to_owned(), item);
                }
            }
            "cf[Reviewer]" | "cf[QA engineer]" | "cf[Designer]" => match value {
                Value::Null => {
                    issue.extra.remove(label);
                }
                Value::Object(map) => {
                    let account = map
                        .get("accountId")
                        .and_then(text_of)
                        .ok_or_else(bad_payload)?;
                    issue.extra.insert(label.to_owned(), self.person(account));
                }
                _ => return Err(bad_payload()),
            },
            "cf[Approvers]" => match value {
                Value::Null => {
                    issue.extra.remove(label);
                }
                Value::Array(list) => {
                    let mut people = Vec::new();
                    for entry in list {
                        let account = entry
                            .get("accountId")
                            .and_then(text_of)
                            .ok_or_else(bad_payload)?;
                        people.push(self.person(account));
                    }
                    issue.extra.insert(label.to_owned(), Value::Array(people));
                }
                _ => return Err(bad_payload()),
            },
            "cf[Root cause]" | "cf[Affected service]" => match value {
                Value::Null => {
                    issue.extra.remove(label);
                }
                Value::Object(map) => {
                    let text = map.get("value").and_then(text_of).ok_or_else(bad_payload)?;
                    let mut chosen = json!({"value": text});
                    if let Some(child) = map.get("child") {
                        let inner = child
                            .get("value")
                            .and_then(text_of)
                            .ok_or_else(bad_payload)?;
                        chosen["child"] = json!({"value": inner});
                    }
                    issue.extra.insert(label.to_owned(), chosen);
                }
                _ => return Err(bad_payload()),
            },
            "cf[Sprint]" => match value {
                Value::Null => {
                    issue.extra.remove(label);
                }
                other => {
                    let ids: Vec<&Value> = match other {
                        Value::Array(list) => list.iter().collect(),
                        single => vec![single],
                    };
                    let mut sprints = Vec::new();
                    for raw in ids {
                        let number = raw.as_u64().ok_or_else(bad_payload)?;
                        let sprint = self
                            .sprints
                            .iter()
                            .find(|sprint| u64::from(sprint.id) == number)
                            .ok_or_else(|| field_error(&id, "The sprint is not valid."))?;
                        sprints.push(sprint_value(sprint, true));
                    }
                    issue.extra.insert(label.to_owned(), Value::Array(sprints));
                }
            },
            "cf[Story Points]" | "cf[Story point estimate]" => {
                if value.is_null() {
                    issue.extra.remove(label);
                } else if value.is_number() {
                    issue.extra.insert(label.to_owned(), value.clone());
                } else {
                    return Err(bad_payload());
                }
            }
            _ => {
                if value.is_null() {
                    issue.extra.remove(label);
                } else {
                    issue.extra.insert(label.to_owned(), value.clone());
                }
            }
        }
        Ok(())
    }

    pub fn boards(
        &self,
        project: Option<&str>,
        start_at: Option<u32>,
        max_results: Option<u32>,
    ) -> Outcome {
        let listed: Vec<&ProjectDef> = self
            .projects
            .iter()
            .filter(|p| {
                project.is_none_or(|text| p.key.eq_ignore_ascii_case(text) || p.id() == text)
            })
            .collect();
        if listed
            .iter()
            .any(|p| self.failing_board_lists.contains(&p.key))
        {
            return Err(Refusal::new(500, BOARD_LIST_FAILED));
        }
        let all: Vec<Value> = listed
            .into_iter()
            .flat_map(|p| self.boards_of(p))
            .map(|board| {
                json!({
                    "id": board.id,
                    "name": board.name,
                    "type": board.kind,
                })
            })
            .collect();
        let start = clamp(start_at, 0, usize::MAX);
        let size = clamp(max_results, self.board_page.unwrap_or(DEFAULT_PAGE), 100);
        ok(json!({
            "values": paged(&all, start, size),
            "startAt": start,
            "maxResults": size,
            "total": all.len(),
            "isLast": start.saturating_add(size) >= all.len(),
        }))
    }

    fn boards_of(&self, def: &ProjectDef) -> Vec<BoardDef> {
        self.board_overrides
            .get(&def.key)
            .cloned()
            .unwrap_or_else(|| BoardDef::seeded(def))
    }

    pub fn set_boards(&mut self, project: &str, boards: Vec<BoardDef>) {
        self.board_overrides.insert(project.to_owned(), boards);
    }

    #[must_use]
    pub fn board_id_named(&self, name: &str) -> Option<u32> {
        self.projects
            .iter()
            .flat_map(|def| self.boards_of(def))
            .find(|board| board.name == name)
            .map(|board| board.id)
    }

    #[must_use]
    pub fn board_def(&self, id: u32) -> Option<BoardDef> {
        self.find_board(id).map(|(_, board)| board)
    }

    fn find_board(&self, wanted: u32) -> Option<(&ProjectDef, BoardDef)> {
        self.projects.iter().find_map(|def| {
            self.boards_of(def)
                .into_iter()
                .find(|board| board.id == wanted)
                .map(|board| (def, board))
        })
    }

    fn board(&self, id: &str) -> Result<(&ProjectDef, BoardDef), Refusal> {
        id.parse()
            .ok()
            .and_then(|wanted| self.find_board(wanted))
            .ok_or_else(|| Refusal::new(404, MISSING_BOARD))
    }

    pub fn board_configuration(&self, id: &str) -> Outcome {
        let (def, board) = self.board(id)?;
        if self.unreadable_boards.contains(&board.id) {
            return Err(Refusal::new(404, MISSING_BOARD));
        }
        let columns: Vec<Value> = board
            .columns
            .iter()
            .map(|(name, statuses)| {
                let statuses: Vec<Value> = statuses
                    .iter()
                    .filter_map(|status| def.status_id(status))
                    .map(|id| json!({"id": id}))
                    .collect();
                json!({"name": name, "statuses": statuses})
            })
            .collect();
        let filter = self.filter_of(def, &board);
        let mut body = json!({
            "id": board.id,
            "name": board.name,
            "type": board.kind,
            "filter": {"id": filter},
            "columnConfig": {"columns": columns},
        });
        if let Some(query) = &board.sub_query {
            body["subQuery"] = json!({"query": query});
        }
        ok(body)
    }

    fn filter_of(&self, def: &ProjectDef, board: &BoardDef) -> String {
        let first = self.boards_of(def).first().map(|held| held.id);
        let filter = if first == Some(board.id) {
            10_000 + def.ordinal
        } else {
            20_000 + board.id
        };
        filter.to_string()
    }

    pub fn read_filter(&self, id: &str) -> Outcome {
        let unreadable = self.projects.iter().any(|def| {
            self.boards_of(def).iter().any(|board| {
                self.unreadable_filters.contains(&board.id) && self.filter_of(def, board) == id
            })
        });
        if unreadable {
            return Err(Refusal::new(500, GROUP_PAGE_FAILED));
        }
        self.projects
            .iter()
            .flat_map(|def| {
                self.boards_of(def)
                    .into_iter()
                    .map(move |board| (def, board))
            })
            .find(|(def, board)| self.filter_of(def, board) == id)
            .map_or_else(
                || Err(Refusal::new(400, MISSING_FILTER)),
                |(def, board)| {
                    ok(json!({
                        "id": id,
                        "name": format!("Filter for {}", board.name),
                        "jql": format!("project = {} ORDER BY Rank ASC", def.key),
                    }))
                },
            )
    }

    pub fn board_issues(&mut self, id: &str, ask: &PageAsk) -> Outcome {
        let board = self.board(id)?.1.id;
        self.meet_section_fault(FakeSection::Cards(board), ask.token)?;
        let (scope, hits) = self.board_hits(
            "board",
            id,
            ask,
            FakeSection::Cards(board),
            |board, issue| self.shows_card(board, issue),
        )?;
        self.token_page(&scope, &hits, ask.max_results, ask.fields, ask.token)
    }

    pub fn set_backlog_fault(&mut self, board: u32, fault: Option<BacklogFault>) {
        match fault {
            Some(fault) => self.backlog_faults.insert(board, fault),
            None => self.backlog_faults.remove(&board),
        };
    }

    fn meet_backlog_fault(&mut self, id: &str) -> Result<(), Refusal> {
        let board = self.board(id)?.1.id;
        let Some(fault) = self.backlog_faults.get_mut(&board) else {
            return Ok(());
        };
        if fault.after > 0 {
            fault.after -= 1;
            return Ok(());
        }
        let message = if fault.status == 400 {
            NO_BACKLOG
        } else {
            UNREADABLE_BACKLOG
        };
        Err(Refusal::new(fault.status, message))
    }

    pub fn board_backlog(&mut self, id: &str, ask: &PageAsk) -> Outcome {
        self.meet_backlog_fault(id)?;
        let board = self.board(id)?.1.id;
        self.meet_section_fault(FakeSection::Backlog(board), ask.token)?;
        let (scope, hits) = self.board_hits(
            "backlog",
            id,
            ask,
            FakeSection::Backlog(board),
            |board, issue| {
                let planned = self.in_a_sprint(issue, |sprint| sprint.state != "closed");
                board.keeps_in_backlog(&issue.status, planned)
            },
        )?;
        self.token_page(&scope, &hits, ask.max_results, ask.fields, ask.token)
    }

    fn in_a_sprint(&self, issue: &IssueRec, wanted: impl Fn(&SprintDef) -> bool) -> bool {
        self.sprints
            .iter()
            .any(|sprint| wanted(sprint) && holds_sprint(issue, sprint.id))
    }

    fn board_hits(
        &self,
        list: &str,
        id: &str,
        ask: &PageAsk,
        section: FakeSection,
        keeps: impl Fn(&BoardDef, &IssueRec) -> bool,
    ) -> Result<(String, Vec<usize>), Refusal> {
        let (def, board) = self.board(id)?;
        let text = ask.stated_text();
        let query = text.map(parse_query).transpose()?;
        if let Some(query) = &query {
            self.refuse_unknown(query)?;
            self.meet_text_fault(Some(section), None, query)?;
        }
        let hits = self.ordered(
            |issue| {
                issue.project == def.key
                    && keeps(&board, issue)
                    && query
                        .as_ref()
                        .is_none_or(|query| self.matches(issue, query))
            },
            &[],
        );
        let scope = format!("{list} {} {}", board.id, text.unwrap_or_default());
        Ok((scope, hits))
    }

    pub fn rank_before(&mut self, key: &str, other: &str) {
        let Some(from) = self.issues.iter().position(|issue| issue.key == key) else {
            return;
        };
        let moved = self.issues.remove(from);
        let to = self
            .issues
            .iter()
            .position(|issue| issue.key == other)
            .unwrap_or(self.issues.len());
        self.issues.insert(to, moved);
    }

    pub fn rank_issues(&mut self, payload: &Value) -> Outcome {
        let moved = moved_keys(payload)?;
        let before = payload
            .get("rankBeforeIssue")
            .and_then(Value::as_str)
            .ok_or_else(bad_payload)?;
        let mut named = moved.iter().map(String::as_str).chain([before]);
        if named.any(|key| self.issue(key).is_none()) {
            return Err(missing_issue());
        }
        for key in moved.iter().filter(|key| *key != before) {
            self.rank_before(key, before);
        }
        Ok(done(204, Value::Null))
    }

    pub fn board_sprints(
        &self,
        id: &str,
        state: Option<&str>,
        start_at: Option<u32>,
        max_results: Option<u32>,
    ) -> Outcome {
        let (_, board) = self.board(id)?;
        let sprinted = board.kind == "simple" && self.sprints.iter().any(|s| s.board == board.id);
        if board.kind != "scrum" && !sprinted {
            return Err(Refusal::new(400, "The board does not support sprints"));
        }
        let wanted: Vec<&str> = state.map_or_default(|s| s.split(',').collect());
        let listed: Vec<Value> = self
            .sprints
            .iter()
            .filter(|sprint| sprint.board == board.id)
            .filter(|sprint| wanted.is_empty() || wanted.contains(&sprint.state.as_str()))
            .map(|sprint| sprint_value(sprint, false))
            .collect();
        let size = clamp(max_results, self.sprint_page.unwrap_or(DEFAULT_PAGE), 100);
        let start = start_at.map_or(0, |at| usize::try_from(at).unwrap_or(usize::MAX));
        let values = paged(&listed, start, size);
        let is_last = start.saturating_add(values.len()) >= listed.len();
        ok(json!({
            "values": values,
            "startAt": start,
            "maxResults": size,
            "isLast": is_last,
        }))
    }

    fn sprint(&self, id: &str) -> Result<&SprintDef, Refusal> {
        let number = id
            .parse::<u32>()
            .ok()
            .ok_or_else(|| Refusal::new(404, MISSING_SPRINT))?;
        self.sprint_def(number).ok_or_else(|| missing_sprint(id))
    }

    fn sprint_def(&self, id: u32) -> Option<&SprintDef> {
        self.sprints.iter().find(|sprint| sprint.id == id)
    }

    pub fn sprint_mut(&mut self, id: u32) -> Option<&mut SprintDef> {
        self.sprints.iter_mut().find(|sprint| sprint.id == id)
    }

    #[must_use]
    pub fn holds_destination(&self, destination: &str) -> bool {
        destination == BACKLOG_DESTINATION
            || self.sprints.iter().any(|sprint| sprint.name == destination)
    }

    pub fn set_move_fault(&mut self, destination: &str, status: Option<u16>) {
        match status {
            Some(status) => self.move_faults.insert(destination.to_owned(), status),
            None => self.move_faults.remove(destination),
        };
    }

    pub fn update_sprint(&mut self, id: &str, payload: &Value) -> Outcome {
        let mut sprint = self.sprint(id)?.clone();
        let sent = payload.as_object().ok_or_else(bad_payload)?;
        for (name, value) in sent {
            let text = value.as_str().ok_or_else(bad_payload)?.to_owned();
            match name.as_str() {
                "name" => sprint.name = text,
                "state" => sprint.state = text,
                "startDate" => sprint.start = Some(text),
                "endDate" => sprint.end = Some(text),
                "goal" => sprint.goal = Some(text),
                _ => return Err(bad_payload()),
            }
        }
        let value = sprint_value(&sprint, false);
        self.state_sprint(sprint);
        ok(value)
    }

    pub fn move_to_sprint(&mut self, sprint: &str, payload: &Value) -> Outcome {
        let keys = moved_keys(payload)?;
        let sprint = self.sprint(sprint)?;
        let (name, destination) = (sprint.name.clone(), sprint_value(sprint, true));
        self.move_issues(&keys, &name, Some(&destination))
    }

    pub fn move_to_backlog(&mut self, payload: &Value) -> Outcome {
        let keys = moved_keys(payload)?;
        self.move_issues(&keys, BACKLOG_DESTINATION, None)
    }

    fn meet_move_fault(&self, destination: &str) -> Result<(), Refusal> {
        let Some(&status) = self.move_faults.get(destination) else {
            return Ok(());
        };
        let message = if status == 429 {
            MOVE_LIMITED
        } else {
            MOVE_FAILED
        };
        Err(Refusal::new(status, message))
    }

    fn move_issues(&mut self, keys: &[String], name: &str, destination: Option<&Value>) -> Outcome {
        for key in keys {
            self.issue(key).ok_or_else(missing_issue)?;
        }
        self.meet_move_fault(name)?;
        for key in keys {
            let Some(issue) = self.issue(key) else {
                continue;
            };
            let held = issue.extra.get(SPRINT_FIELD).cloned();
            let mut after: Vec<Value> = held
                .as_ref()
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|sprint| sprint["state"] == "closed")
                .cloned()
                .collect();
            after.extend(destination.cloned());
            let after = (!after.is_empty()).then(|| Value::Array(after));
            if after == held {
                continue;
            }
            let at = self.tick();
            if let Some(issue) = self.issue_mut(key) {
                match after {
                    Some(value) => issue.extra.insert(SPRINT_FIELD.to_owned(), value),
                    None => issue.extra.remove(SPRINT_FIELD),
                };
                issue.updated = at;
            }
        }
        Ok(done(204, Value::Null))
    }
}

fn missing_sprint(id: &str) -> Refusal {
    Refusal::new(404, &format!("Sprint with id {id} does not exist."))
}

fn parse_query(text: &str) -> Result<Query, Refusal> {
    jql::parse(text).map_err(|error| match error {
        JqlError::Unbounded => Refusal::new(400, UNBOUNDED),
        JqlError::Invalid(message) => Refusal::new(400, &message),
        JqlError::Outside(field) => {
            Refusal::new(400, &format!("The fake Jira takes no clause on '{field}'."))
        }
    })
}

fn holds_words(summary: &str, wanted: &str) -> bool {
    let held: BTreeSet<String> = words(summary).collect();
    let open = wanted
        .strip_suffix('*')
        .is_some_and(|rest| !rest.ends_with('\\'));
    let mut asked: Vec<String> = words(wanted).collect();
    let begun = if open { asked.pop() } else { None };
    asked.iter().all(|word| held.contains(word))
        && begun.is_none_or(|prefix| held.iter().any(|word| word.starts_with(&prefix)))
}

fn holds_sprint(issue: &IssueRec, sprint: u32) -> bool {
    issue
        .extra
        .get(SPRINT_FIELD)
        .and_then(Value::as_array)
        .is_some_and(|held| held.iter().any(|own| own["id"] == sprint))
}

fn moved_keys(payload: &Value) -> Result<Vec<String>, Refusal> {
    let keys: Vec<String> = payload
        .get("issues")
        .and_then(Value::as_array)
        .and_then(|list| {
            list.iter()
                .map(|key| key.as_str().map(str::to_owned))
                .collect()
        })
        .ok_or_else(bad_payload)?;
    if keys.len() > MOVE_LIMIT {
        return Err(Refusal::new(400, TOO_MANY_ISSUES));
    }
    Ok(keys)
}

fn key_order(key: &str) -> (&str, u64) {
    key.rsplit_once('-').map_or((key, 0), |(project, number)| {
        (project, number.parse().unwrap_or(0))
    })
}

const ACTIVE_SPRINT_START: &str = "2026-11-16T09:00:00.000Z";
const ACTIVE_SPRINT_END: &str = "2026-11-30T09:00:00.000Z";

fn sprint_value(sprint: &SprintDef, on_issue: bool) -> Value {
    let mut map = Map::new();
    map.insert("id".to_owned(), json!(sprint.id));
    map.insert("name".to_owned(), json!(sprint.name));
    map.insert("state".to_owned(), json!(sprint.state));
    let board = if on_issue { "boardId" } else { "originBoardId" };
    map.insert(board.to_owned(), json!(sprint.board));
    if let Some(start) = &sprint.start {
        map.insert("startDate".to_owned(), json!(start));
    }
    if let Some(end) = &sprint.end {
        map.insert("endDate".to_owned(), json!(end));
    }
    if let Some(goal) = &sprint.goal {
        map.insert("goal".to_owned(), json!(goal));
    }
    Value::Object(map)
}

fn sent_value<'a>(fields: &'a Map<String, Value>, label: &str) -> Option<(String, &'a Value)> {
    let id = field_id(label);
    fields.get(&id).filter(|v| !v.is_null()).map(|v| (id, v))
}

fn refuse_plain_paragraph(
    screen: &[(&str, bool)],
    fields: &Map<String, Value>,
) -> Result<(), Refusal> {
    for (label, _) in screen {
        if let Some((id, value)) = sent_value(fields, label)
            && is_paragraph(label)
            && !value.is_object()
        {
            return Err(field_error(&id, NOT_A_DOCUMENT));
        }
    }
    Ok(())
}

fn refuse_unreadable(screen: &[(&str, bool)], fields: &Map<String, Value>) -> Result<(), Refusal> {
    refuse_plain_paragraph(screen, fields)?;
    for (label, _) in screen {
        if let Some((id, value)) = sent_value(fields, label)
            && is_date(label)
            && !value.as_str().is_some_and(is_calendar_day)
        {
            let text = value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned);
            return Err(field_error(
                &id,
                &format!("Error parsing date string: {text}"),
            ));
        }
    }
    Ok(())
}

fn is_paragraph(label: &str) -> bool {
    matches!(label, "description" | "environment")
        || kind(label).is_some_and(|k| k.custom.is_some_and(|c| c.ends_with("textarea")))
}

fn is_date(label: &str) -> bool {
    label == "duedate"
        || kind(label).is_some_and(|k| k.custom.is_some_and(|c| c.ends_with("datepicker")))
}

fn is_calendar_day(text: &str) -> bool {
    let bytes = text.as_bytes();
    let shaped = bytes.len() == 10
        && bytes.iter().enumerate().all(|(at, byte)| match at {
            4 | 7 => *byte == b'-',
            _ => byte.is_ascii_digit(),
        });
    if !shaped {
        return false;
    }
    let part = |range: std::ops::Range<usize>| text[range].parse::<i64>().ok();
    let (Some(year), Some(month), Some(day)) = (part(0..4), part(5..7), part(8..10)) else {
        return false;
    };
    civil_from_days(days_from_civil(year, month, day)) == (year, month, day)
}

fn filled_by_jira(label: &str) -> bool {
    label == "reporter"
}

fn off_screen(key: &str) -> Refusal {
    field_error(
        key,
        &format!("Field '{key}' cannot be set. It is not on the appropriate screen, or unknown."),
    )
}

fn single(query: &Query, field: Field) -> Option<String> {
    query.filters.iter().find_map(|f| {
        (f.field == field && f.cmp == jql::Cmp::Eq && f.values.len() == 1)
            .then(|| f.values[0].clone())
    })
}

fn lists_not_done(query: &Query) -> bool {
    let mut categories = query
        .filters
        .iter()
        .filter(|f| f.field == Field::StatusCategory);
    let not_done = categories.next().is_some_and(|f| {
        f.cmp == jql::Cmp::Ne && f.values.len() == 1 && category_matches(&f.values[0], "done")
    });
    not_done && categories.next().is_none()
}

fn lists_open(query: &Query) -> bool {
    lists_not_done(query)
        && query
            .order
            .first()
            .is_some_and(|order| order.field == OrderField::Priority)
}

#[must_use]
pub fn is_open_list(query: &Query) -> bool {
    single(query, Field::Project).is_some() && lists_open(query)
}

fn category_matches(text: &str, category: &str) -> bool {
    let lower = text.to_lowercase();
    match category {
        "done" => lower == "done",
        "new" => lower == "to do" || lower == "new",
        "indeterminate" => lower == "in progress" || lower == "indeterminate",
        _ => false,
    }
}

fn map_has(body: &Value, name: &str) -> bool {
    body.get("fields").and_then(|f| f.get(name)).is_some()
}

fn name_of(id: &str) -> String {
    match id {
        "status" => "Status".to_owned(),
        "updated" => "Updated".to_owned(),
        "created" => "Created".to_owned(),
        "reporter" => "Reporter".to_owned(),
        "creator" => "Creator".to_owned(),
        other => label_for(other)
            .and_then(kind)
            .map_or_else(|| other.to_owned(), |k| k.name.to_owned()),
    }
}

#[must_use]
pub fn plain_document(text: &str) -> Value {
    json!({
        "type": "doc",
        "version": 1,
        "content": [{"type": "paragraph", "content": [{"type": "text", "text": text}]}],
    })
}

#[must_use]
pub fn generated_project(index: usize) -> ProjectDef {
    let name = if index.is_multiple_of(2) {
        format!("project {index:03}")
    } else {
        format!("Project {index:03}")
    };
    ProjectDef::new(
        &format!("P{index:03}"),
        &name,
        3 + u32::try_from(index).unwrap_or(0),
        Profile::Ops,
    )
}
