use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Myself {
    pub account_id: String,
    pub display_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub account_id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub email_address: Option<String>,
}

impl Person {
    #[must_use]
    pub fn second_line(&self) -> String {
        match self
            .email_address
            .as_deref()
            .filter(|email| !email.is_empty())
        {
            Some(email) => email.to_owned(),
            None => self.account_id.chars().take(8).collect(),
        }
    }

    #[must_use]
    pub fn as_assignee(&self) -> Myself {
        Myself {
            account_id: self.account_id.clone(),
            display_name: self.display_name.clone(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sprint {
    pub id: u64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub start_date: Option<String>,
    #[serde(default)]
    pub end_date: Option<String>,
    #[serde(default)]
    pub goal: Option<String>,
}

const fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SprintPage {
    #[serde(default)]
    pub values: Vec<Sprint>,
    #[serde(default = "yes")]
    pub is_last: bool,
    #[serde(default)]
    pub start_at: u32,
    #[serde(default)]
    pub max_results: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LabelPage {
    #[serde(default)]
    pub values: Vec<String>,
    #[serde(default)]
    pub is_last: Option<bool>,
}

impl LabelPage {
    #[must_use]
    pub fn is_final(&self, size: usize) -> bool {
        self.is_last == Some(true) || self.values.len() < size
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PriorityPage {
    #[serde(default)]
    pub values: Vec<Priority>,
    #[serde(default)]
    pub is_last: Option<bool>,
}

impl PriorityPage {
    #[must_use]
    pub fn is_final(&self) -> bool {
        self.is_last == Some(true) || self.values.is_empty()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentAuthor {
    #[serde(default)]
    pub account_id: Option<String>,
    #[serde(default)]
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub author: Option<CommentAuthor>,
    #[serde(default)]
    pub body: Option<Value>,
    #[serde(default)]
    pub created: Option<String>,
    #[serde(default)]
    pub updated: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentPage {
    #[serde(default)]
    pub start_at: u32,
    #[serde(default)]
    pub max_results: u32,
    #[serde(default)]
    pub total: u32,
    #[serde(default)]
    pub comments: Vec<Comment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub style: Option<String>,
    #[serde(default)]
    pub simplified: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectPage {
    pub values: Vec<Project>,
    #[serde(default)]
    pub start_at: u32,
    #[serde(default)]
    pub max_results: u32,
    #[serde(default)]
    pub total: Option<u32>,
    #[serde(default)]
    pub is_last: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueType {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub hierarchy_level: Option<i32>,
    #[serde(default)]
    pub subtask: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Paged<T> {
    #[serde(default = "Vec::new", alias = "issueTypes", alias = "fields")]
    pub items: Vec<T>,
    #[serde(default)]
    pub start_at: u32,
    #[serde(default)]
    pub max_results: u32,
    #[serde(default)]
    pub total: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusCategory {
    pub key: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub status_category: Option<StatusCategory>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TypeStatuses {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub subtask: bool,
    #[serde(default)]
    pub statuses: Vec<Status>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Priority {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParentFields {
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub status: Option<Status>,
    #[serde(default)]
    pub issuetype: Option<ParentType>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParentType {
    #[serde(default)]
    pub hierarchy_level: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParentRef {
    pub key: String,
    #[serde(default)]
    pub fields: Option<ParentFields>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowFields {
    #[serde(default)]
    pub summary: String,
    pub status: Status,
    #[serde(default)]
    pub issuetype: Option<IssueType>,
    #[serde(default)]
    pub priority: Option<Priority>,
    #[serde(default)]
    pub assignee: Option<Myself>,
    #[serde(default)]
    pub parent: Option<ParentRef>,
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub updated: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<Project>,
}

impl RowFields {
    #[must_use]
    pub fn updated_at(&self) -> Option<i64> {
        crate::time::parse_jira_time(&self.updated)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueRow {
    pub key: String,
    pub fields: RowFields,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    pub issues: Vec<IssueRow>,
    #[serde(default)]
    pub is_last: Option<bool>,
    #[serde(default)]
    pub next_page_token: Option<String>,
}

impl SearchPage {
    #[must_use]
    pub fn continues(&self) -> bool {
        self.next_page_token.is_some() && self.is_last != Some(true)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct DetailFields {
    #[serde(default)]
    pub summary: String,
    pub status: Status,
    #[serde(default)]
    pub description: Option<Value>,
    #[serde(flatten)]
    pub values: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct EditField {
    pub id: String,
    pub name: String,
    pub required: bool,
    pub schema: FieldSchema,
    pub allowed_values: Vec<AllowedValue>,
    pub operations: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct EditMeta {
    #[serde(default, deserialize_with = "edit_fields")]
    pub fields: Vec<EditField>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EditFieldBody {
    #[serde(default)]
    name: String,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    schema: FieldSchema,
    #[serde(default)]
    allowed_values: Vec<AllowedValue>,
    #[serde(default)]
    operations: Vec<String>,
}

fn edit_fields<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<EditField>, D::Error> {
    let entries = crate::ordered::entries::<D, EditFieldBody>(deserializer)?;
    Ok(entries
        .into_iter()
        .map(|(id, body)| EditField {
            id,
            name: body.name,
            required: body.required,
            schema: body.schema,
            allowed_values: body.allowed_values,
            operations: body.operations,
        })
        .collect())
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct IssueDetail {
    pub key: String,
    pub fields: DetailFields,
    #[serde(default)]
    pub names: std::collections::HashMap<String, Option<String>>,
    #[serde(default)]
    pub editmeta: EditMeta,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusFields {
    pub status: Status,
    #[serde(default)]
    pub updated: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueStatus {
    pub key: String,
    pub fields: StatusFields,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Transition {
    pub id: String,
    pub name: String,
    pub to: Status,
    #[serde(default)]
    pub has_screen: bool,
    #[serde(default = "available")]
    pub is_available: bool,
    #[serde(default, deserialize_with = "screen_fields")]
    pub fields: Vec<ScreenField>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenField {
    pub id: String,
    pub name: String,
    pub required: bool,
    pub has_default_value: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScreenFieldBody {
    #[serde(default)]
    name: String,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    has_default_value: bool,
}

fn screen_fields<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<ScreenField>, D::Error> {
    let entries = crate::ordered::entries::<D, ScreenFieldBody>(deserializer)?;
    Ok(entries
        .into_iter()
        .map(|(id, body)| ScreenField {
            id,
            name: body.name,
            required: body.required,
            has_default_value: body.has_default_value,
        })
        .collect())
}

impl ScreenField {
    #[must_use]
    pub fn blocks(&self) -> bool {
        self.required && !self.has_default_value
    }
}

impl CreateField {
    #[must_use]
    pub fn filled_by_jira(&self) -> bool {
        self.has_default_value && self.default_value.is_none()
    }

    #[must_use]
    pub fn blocks(&self) -> bool {
        self.required && !self.filled_by_jira()
    }
}

fn available() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Transitions {
    pub transitions: Vec<Transition>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct FieldSchema {
    #[serde(default)]
    pub custom: Option<String>,
    #[serde(default)]
    pub system: Option<String>,
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    #[serde(default)]
    pub items: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct AllowedValue {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub value: Option<String>,
}

impl AllowedValue {
    #[must_use]
    pub fn label(&self) -> &str {
        self.value
            .as_deref()
            .or(self.name.as_deref())
            .unwrap_or(&self.id)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateField {
    pub field_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub has_default_value: bool,
    #[serde(default)]
    pub schema: FieldSchema,
    #[serde(default)]
    pub allowed_values: Vec<AllowedValue>,
    #[serde(default)]
    pub default_value: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Board {
    pub id: u64,
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "type")]
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct BoardsPage {
    #[serde(default)]
    pub values: Vec<Board>,
    #[serde(default, rename = "isLast")]
    pub is_last: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "ConfigurationWire")]
pub struct BoardConfiguration {
    pub columns: Vec<BoardColumn>,
    pub sub_query: Option<String>,
    pub filter_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardColumn {
    pub name: String,
    pub status_ids: Vec<String>,
}

impl BoardColumn {
    #[must_use]
    pub fn new(name: &str, status_ids: &[&str]) -> Self {
        Self {
            name: name.to_owned(),
            status_ids: status_ids.iter().map(|id| (*id).to_owned()).collect(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConfigurationWire {
    #[serde(default)]
    column_config: ColumnConfigWire,
    #[serde(default)]
    sub_query: Option<SubQueryWire>,
    #[serde(default)]
    filter: Option<FilterRefWire>,
}

#[derive(Deserialize)]
struct FilterRefWire {
    #[serde(default)]
    id: Option<IdWire>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum IdWire {
    Text(String),
    Number(u64),
}

impl IdWire {
    fn into_text(self) -> String {
        match self {
            Self::Text(text) => text,
            Self::Number(number) => number.to_string(),
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct SavedFilter {
    pub(crate) jql: String,
}

#[derive(Default, Deserialize)]
struct ColumnConfigWire {
    #[serde(default)]
    columns: Vec<ColumnWire>,
}

#[derive(Deserialize)]
struct ColumnWire {
    #[serde(default)]
    name: String,
    #[serde(default)]
    statuses: Vec<ColumnStatusWire>,
}

#[derive(Deserialize)]
struct ColumnStatusWire {
    id: String,
}

#[derive(Deserialize)]
struct SubQueryWire {
    #[serde(default)]
    query: String,
}

impl From<ConfigurationWire> for BoardConfiguration {
    fn from(wire: ConfigurationWire) -> Self {
        Self {
            columns: wire
                .column_config
                .columns
                .into_iter()
                .map(|column| BoardColumn {
                    name: column.name,
                    status_ids: column
                        .statuses
                        .into_iter()
                        .map(|status| status.id)
                        .collect(),
                })
                .collect(),
            sub_query: wire.sub_query.map(|sub| sub.query),
            filter_id: wire
                .filter
                .and_then(|filter| filter.id)
                .map(IdWire::into_text),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewIssue {
    pub project_key: String,
    pub type_id: String,
    pub summary: String,
    pub description: Option<Value>,
    pub values: Vec<(String, Value)>,
}

impl NewIssue {
    #[must_use]
    pub fn body(&self) -> Value {
        let mut fields = serde_json::json!({
            "project": { "key": self.project_key },
            "issuetype": { "id": self.type_id },
            "summary": self.summary,
        });
        if let Some(description) = &self.description {
            fields["description"] = description.clone();
        }
        for (id, value) in &self.values {
            fields[id.as_str()] = value.clone();
        }
        serde_json::json!({ "fields": fields })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct IssueEdit {
    pub fields: serde_json::Map<String, Value>,
    pub update: serde_json::Map<String, Value>,
}

impl IssueEdit {
    #[must_use]
    pub fn summary(text: &str) -> Self {
        Self::field("summary", Value::String(text.to_owned()))
    }

    #[must_use]
    pub fn content(field_id: &str, doc: Option<Value>) -> Self {
        Self::field(field_id, doc.unwrap_or(Value::Null))
    }

    #[must_use]
    pub fn field(field_id: &str, value: Value) -> Self {
        Self {
            fields: serde_json::Map::from_iter([(field_id.to_owned(), value)]),
            update: serde_json::Map::new(),
        }
    }

    #[must_use]
    pub fn set_parent(epic: &str) -> Self {
        Self::field("parent", serde_json::json!({ "key": epic }))
    }

    #[must_use]
    pub fn clear_parent() -> Self {
        Self::field("parent", Value::Null)
    }

    #[must_use]
    pub fn add_label(label: &str) -> Self {
        Self::operation("labels", serde_json::json!({ "add": label }))
    }

    #[must_use]
    pub fn remove_label(label: &str) -> Self {
        Self::operation("labels", serde_json::json!({ "remove": label }))
    }

    fn operation(field_id: &str, operation: Value) -> Self {
        Self {
            fields: serde_json::Map::new(),
            update: serde_json::Map::from_iter([(
                field_id.to_owned(),
                Value::Array(vec![operation]),
            )]),
        }
    }

    #[must_use]
    pub fn body(&self) -> Value {
        let mut body = serde_json::Map::new();
        for (name, members) in [("fields", &self.fields), ("update", &self.update)] {
            if !members.is_empty() {
                body.insert(name.to_owned(), Value::Object(members.clone()));
            }
        }
        Value::Object(body)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SummaryFields {
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub updated: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct IssueSummary {
    pub key: String,
    pub fields: SummaryFields,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct IssueContent {
    pub key: String,
    pub fields: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Created {
    pub key: String,
}
