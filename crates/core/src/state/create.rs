use std::collections::BTreeMap;

use jira_api::{CreateField, IssueType, NewIssue, Priority, TypeStatuses};

use crate::copy;
use crate::state::field_kind::{FieldKind, RANK_SCHEMA, kind_of};
use crate::state::field_value::{Entry, Held, reconcile, valid_date, valid_number};
use crate::state::filters::is_standard;
use crate::state::highlight;

pub const NONE_TOKEN: &str = "none";
pub const SUMMARY_TARGET: &str = "summary";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionList {
    pub field: String,
    pub search: String,
    pub highlight: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListRow {
    pub token: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Load<T> {
    Reading,
    Ready(T),
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardKind {
    Scrum,
    Kanban,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Boards {
    Reading,
    Unnamed,
    First(BoardKind),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Sending(Box<NewIssue>),
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateDialog {
    pub project_key: String,
    pub project_name: String,
    pub generation: u64,
    pub types: Load<Vec<IssueType>>,
    pub chosen: Option<String>,
    pub fields: Load<Vec<CreateField>>,
    pub description_shown: bool,
    pub fields_read: u64,
    pub boards: Boards,
    pub statuses: Vec<TypeStatuses>,
    pub summary: String,
    pub description: String,
    pub marked: bool,
    pub phase: Phase,
    pub values: BTreeMap<String, Held>,
    pub marks: BTreeMap<String, String>,
    pub list: Option<OptionList>,
    pub values_revision: u64,
    pub focus: Option<(u64, String)>,
    focus_serial: u64,
}

impl CreateDialog {
    #[must_use]
    pub fn open(project_key: &str, project_name: &str, generation: u64) -> Self {
        Self {
            project_key: project_key.to_owned(),
            project_name: project_name.to_owned(),
            generation,
            types: Load::Reading,
            chosen: None,
            fields: Load::Reading,
            description_shown: true,
            fields_read: 0,
            boards: Boards::Reading,
            statuses: Vec::new(),
            summary: String::new(),
            description: String::new(),
            marked: false,
            phase: Phase::Idle,
            values: BTreeMap::new(),
            marks: BTreeMap::new(),
            list: None,
            values_revision: 0,
            focus: None,
            focus_serial: 0,
        }
    }

    pub fn offer(&mut self, types: Vec<IssueType>) {
        let offered: Vec<IssueType> = types.into_iter().filter(is_standard).collect();
        self.chosen = offered.first().map(|kind| kind.id.clone());
        self.types = Load::Ready(offered);
    }

    pub fn start_fields_read(&mut self) -> u64 {
        self.fields = Load::Reading;
        self.fields_read += 1;
        self.fields_read
    }

    pub fn hold_fields(&mut self, read: u64, fields: &[CreateField]) {
        if read == self.fields_read {
            self.description_shown = fields.iter().any(|field| field.field_id == "description");
            let mut next = BTreeMap::new();
            for field in fields.iter().filter(|field| listed(field)) {
                let kind = kind_of(&field.schema);
                if kind.supported() {
                    let held = reconcile(self.values.get(&field.field_id), field, kind);
                    next.insert(field.field_id.clone(), held);
                }
            }
            self.values = next;
            self.values_revision += 1;
            self.marks.clear();
            self.list = None;
            self.fields = Load::Ready(fields.to_vec());
        }
    }

    pub fn hold_landing(&mut self, boards: Option<BoardKind>, statuses: Vec<TypeStatuses>) {
        self.boards = boards.map_or(Boards::Unnamed, Boards::First);
        self.statuses = statuses;
    }

    #[must_use]
    pub fn offered(&self) -> &[IssueType] {
        match &self.types {
            Load::Ready(types) => types,
            Load::Reading | Load::Failed(_) => &[],
        }
    }

    #[must_use]
    pub fn chosen_type(&self) -> Option<&IssueType> {
        let id = self.chosen.as_deref()?;
        self.offered().iter().find(|kind| kind.id == id)
    }

    #[must_use]
    pub fn none_offered(&self) -> bool {
        matches!(&self.types, Load::Ready(types) if types.is_empty())
    }

    #[must_use]
    pub fn loading(&self) -> bool {
        self.types == Load::Reading
            || (matches!(&self.types, Load::Ready(types) if !types.is_empty())
                && self.fields == Load::Reading)
    }

    #[must_use]
    pub fn load_error(&self) -> Option<&str> {
        match (&self.types, &self.fields) {
            (Load::Failed(text), _) | (_, Load::Failed(text)) => Some(text),
            _ => None,
        }
    }

    #[must_use]
    pub fn description_visible(&self) -> bool {
        self.description_shown
    }

    #[must_use]
    pub fn rows(&self) -> Option<Vec<&CreateField>> {
        self.chosen_type()?;
        match &self.fields {
            Load::Ready(fields) => Some(fields.iter().filter(|field| listed(field)).collect()),
            Load::Reading | Load::Failed(_) => None,
        }
    }

    #[must_use]
    pub fn header(&self) -> Option<String> {
        let rows = self.rows()?;
        let kind = self.chosen_type()?;
        let required = rows.iter().any(|field| field.required);
        Some(copy::create_fields_header(
            &self.project_key,
            &kind.name,
            required,
        ))
    }

    pub fn clear_notices(&mut self) {
        self.marked = false;
        self.marks.clear();
        self.list = None;
        if matches!(self.phase, Phase::Failed(_)) {
            self.phase = Phase::Idle;
        }
    }

    #[must_use]
    pub fn sending(&self) -> bool {
        matches!(self.phase, Phase::Sending(_))
    }

    #[must_use]
    pub fn can_create(&self) -> bool {
        self.chosen_type().is_some()
            && self.load_error().is_none()
            && !self.sending()
            && !self.loading()
    }

    #[must_use]
    pub fn line(&self) -> String {
        match self.chosen_type() {
            Some(kind) => format!("{} · {}", self.project_key, kind.name),
            None => self.project_key.clone(),
        }
    }

    #[must_use]
    pub fn mark_text(&self) -> Option<String> {
        let kind = self.chosen_type()?;
        self.marked
            .then(|| copy::requires_summary(&self.project_key, &kind.name))
    }

    fn chosen_statuses(&self) -> Option<&[jira_api::Status]> {
        let id = self.chosen.as_deref()?;
        let entry = self.statuses.iter().find(|entry| entry.id == id)?;
        Some(&entry.statuses)
    }

    fn is_new(status: &jira_api::Status) -> bool {
        status
            .status_category
            .as_ref()
            .is_some_and(|category| category.key == "new")
    }

    #[must_use]
    pub fn landing_status(&self) -> Option<&jira_api::Status> {
        self.chosen_statuses()?
            .first()
            .filter(|status| Self::is_new(status))
    }

    #[must_use]
    pub fn start_status(&self) -> Option<&jira_api::Status> {
        self.chosen_statuses()?
            .iter()
            .find(|status| Self::is_new(status))
    }

    #[must_use]
    pub fn landing(&self) -> Option<String> {
        if self.none_offered() {
            return None;
        }
        let Boards::First(kind) = self.boards else {
            return None;
        };
        match kind {
            BoardKind::Scrum => Some(copy::landing_backlog(&self.project_key)),
            BoardKind::Kanban => self
                .landing_status()
                .map(|status| copy::landing_starts(&self.project_key, &status.name)),
        }
    }

    #[must_use]
    pub fn request(&self) -> Option<NewIssue> {
        let kind = self.chosen_type()?;
        let screen_has_description = matches!(
            &self.fields,
            Load::Ready(fields) if fields.iter().any(|field| field.field_id == "description")
        );
        let description = if self.description_shown && screen_has_description {
            adf::from_markdown(&self.description)
        } else {
            None
        };
        let values = self
            .screen()
            .iter()
            .filter(|field| listed(field))
            .filter_map(|field| {
                let json = self.values.get(&field.field_id)?.json(field)?;
                Some((field.field_id.clone(), json))
            })
            .collect();
        Some(NewIssue {
            project_key: self.project_key.clone(),
            type_id: kind.id.clone(),
            summary: self.summary.trim().to_owned(),
            description,
            values,
        })
    }

    #[must_use]
    pub fn sent_priority(&self, sent: &NewIssue) -> Option<Priority> {
        let (_, value) = sent.values.iter().find(|(id, _)| id == "priority")?;
        let id = value.get("id")?.as_str()?;
        let field = self
            .screen()
            .iter()
            .find(|field| field.field_id == "priority")?;
        let allowed = field
            .allowed_values
            .iter()
            .find(|allowed| allowed.id == id)?;
        Some(Priority {
            id: allowed.id.clone(),
            name: allowed.label().to_owned(),
        })
    }

    fn screen(&self) -> &[CreateField] {
        match &self.fields {
            Load::Ready(fields) => fields,
            Load::Reading | Load::Failed(_) => &[],
        }
    }

    #[must_use]
    pub fn field(&self, id: &str) -> Option<(&CreateField, FieldKind)> {
        self.chosen_type()?;
        let field = self
            .screen()
            .iter()
            .find(|field| field.field_id == id && listed(field))?;
        let kind = kind_of(&field.schema);
        kind.supported().then_some((field, kind))
    }

    #[must_use]
    pub fn held(&self, id: &str) -> Option<&Held> {
        self.values.get(id)
    }

    fn editable(&self, id: &str) -> Option<(&CreateField, FieldKind)> {
        if self.sending() {
            return None;
        }
        self.field(id)
    }

    pub fn set_text(&mut self, id: &str, text: String) {
        let Some(kind) = self
            .editable(id)
            .map(|(_, kind)| kind)
            .filter(|kind| kind.is_text())
        else {
            return;
        };
        self.values.insert(
            id.to_owned(),
            Held {
                kind,
                entry: Entry::Text(text),
                touched: true,
            },
        );
        self.marks.remove(id);
    }

    pub fn choose(&mut self, id: &str, option: Option<&str>) {
        let option = option.filter(|token| *token != NONE_TOKEN);
        let Some((field, kind)) = self.editable(id) else {
            return;
        };
        let allowed = match option {
            Some(token) => field.allowed_values.iter().any(|value| value.id == token),
            None => !field.required,
        };
        if !kind.is_single() || !allowed {
            return;
        }
        let entry = Entry::Choice(option.map(str::to_owned));
        self.values.insert(
            id.to_owned(),
            Held {
                kind,
                entry,
                touched: true,
            },
        );
        self.marks.remove(id);
    }

    pub fn toggle(&mut self, id: &str, option: &str) {
        let Some((field, kind)) = self.editable(id) else {
            return;
        };
        if !kind.is_set() || !field.allowed_values.iter().any(|value| value.id == option) {
            return;
        }
        let mut ids = self
            .values
            .get(id)
            .map(|held| held.ticked().to_vec())
            .unwrap_or_default();
        if let Some(at) = ids.iter().position(|own| own == option) {
            ids.remove(at);
        } else {
            ids.push(option.to_owned());
        }
        self.values.insert(
            id.to_owned(),
            Held {
                kind,
                entry: Entry::Set(ids),
                touched: true,
            },
        );
        self.marks.remove(id);
    }

    #[must_use]
    pub fn list_rows(&self) -> Vec<ListRow> {
        let Some(list) = &self.list else {
            return Vec::new();
        };
        let Some((field, kind)) = self.field(&list.field) else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        if kind.is_single() && !field.required {
            rows.push(ListRow {
                token: NONE_TOKEN.to_owned(),
                label: copy::NONE.to_owned(),
            });
        }
        rows.extend(field.allowed_values.iter().map(|value| ListRow {
            token: value.id.clone(),
            label: value.label().to_owned(),
        }));
        let needle = list.search.to_lowercase();
        rows.retain(|row| {
            if row.token == NONE_TOKEN {
                needle.is_empty()
            } else {
                row.label.to_lowercase().contains(&needle)
            }
        });
        rows
    }

    fn list_tokens(&self) -> Vec<String> {
        self.list_rows().into_iter().map(|row| row.token).collect()
    }

    fn current_token(&self, id: &str) -> Option<String> {
        let (field, _) = self.field(id)?;
        let held = self.held(id)?;
        match &held.entry {
            Entry::Choice(Some(token)) => Some(token.clone()),
            Entry::Set(ids) => field
                .allowed_values
                .iter()
                .find(|value| ids.contains(&value.id))
                .map(|value| value.id.clone()),
            Entry::Choice(None) | Entry::Text(_) => None,
        }
    }

    pub fn open_list(&mut self, id: &str) {
        if self.list.as_ref().is_some_and(|list| list.field == id) {
            return;
        }
        let Some(kind) = self.editable(id).map(|(_, kind)| kind) else {
            return;
        };
        if !kind.has_list() {
            return;
        }
        self.list = Some(OptionList {
            field: id.to_owned(),
            search: String::new(),
            highlight: None,
        });
        let current = self.current_token(id);
        let highlighted = highlight::settle(&self.list_tokens(), current.as_deref());
        if let Some(list) = self.list.as_mut() {
            list.highlight = highlighted;
        }
    }

    pub fn close_list(&mut self) {
        self.list = None;
    }

    pub fn set_list_search(&mut self, text: String) {
        let Some(list) = self.list.as_mut() else {
            return;
        };
        list.search = text;
        let current = list.highlight.clone();
        let highlighted = highlight::settle(&self.list_tokens(), current.as_deref());
        if let Some(list) = self.list.as_mut() {
            list.highlight = highlighted;
        }
    }

    pub fn move_list_highlight(&mut self, down: bool) {
        let tokens = self.list_tokens();
        let Some(list) = self.list.as_mut() else {
            return;
        };
        if let Some(token) = highlight::moved(&tokens, list.highlight.as_deref(), down) {
            list.highlight = Some(token);
        }
    }

    pub fn choose_highlighted(&mut self) {
        let Some(token) = self.list.as_ref().and_then(|list| list.highlight.clone()) else {
            return;
        };
        self.choose_row(&token);
    }

    pub fn choose_row(&mut self, token: &str) {
        let Some(field) = self.list.as_ref().map(|list| list.field.clone()) else {
            return;
        };
        if !self.list_tokens().iter().any(|own| own == token) {
            return;
        }
        let multi = self
            .field(&field)
            .is_some_and(|(_, kind)| kind == FieldKind::MultiSelect);
        if multi {
            self.toggle(&field, token);
            if let Some(list) = self.list.as_mut() {
                list.highlight = Some(token.to_owned());
            }
        } else {
            self.choose(&field, Some(token));
            self.list = None;
        }
    }

    #[must_use]
    pub fn check(&self) -> Vec<(String, String)> {
        self.screen()
            .iter()
            .filter(|field| listed(field))
            .filter_map(|field| {
                let held = self.values.get(&field.field_id)?;
                let text = held.text();
                if text.trim().is_empty() {
                    return None;
                }
                let message = match held.kind {
                    FieldKind::Number if !valid_number(text) => copy::must_be_number(&field.name),
                    FieldKind::Date if !valid_date(text) => copy::must_be_date(&field.name),
                    _ => return None,
                };
                Some((field.field_id.clone(), message))
            })
            .collect()
    }

    pub fn ask_focus(&mut self, target: &str) {
        self.focus_serial += 1;
        self.focus = Some((self.focus_serial, target.to_owned()));
    }
}

const OWNED_FIELD_IDS: [&str; 4] = ["summary", "description", "issuetype", "project"];

#[must_use]
pub fn listed(field: &CreateField) -> bool {
    !OWNED_FIELD_IDS.contains(&field.field_id.as_str())
        && field.schema.custom.as_deref() != Some(RANK_SCHEMA)
}

pub fn board_kind(boards: &[jira_api::Board]) -> Option<BoardKind> {
    match boards.first()?.kind.as_str() {
        "scrum" => Some(BoardKind::Scrum),
        "kanban" => Some(BoardKind::Kanban),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_rows::{create_field, rank_field};

    fn ids(rows: Option<Vec<&CreateField>>) -> Vec<String> {
        rows.unwrap_or_default()
            .iter()
            .map(|field| field.field_id.clone())
            .collect()
    }

    fn dialog_with(fields: &[CreateField]) -> CreateDialog {
        let mut dialog = CreateDialog::open("CASE", "Case", 1);
        dialog.offer(vec![IssueType {
            id: "1".to_owned(),
            name: "Bug".to_owned(),
            hierarchy_level: Some(0),
            subtask: false,
        }]);
        let read = dialog.start_fields_read();
        dialog.hold_fields(read, fields);
        dialog
    }

    #[test]
    fn owned_fields_go_by_id_and_rank_by_its_schema_never_by_name() {
        let dialog = dialog_with(&[
            create_field("summary", "Summary", true),
            create_field("description", "Description", false),
            create_field("issuetype", "Issue Type", true),
            create_field("project", "Project", true),
            rank_field("customfield_10019", "Board order", RANK_SCHEMA),
            create_field("customfield_10100", "Summary", false),
            rank_field("customfield_10101", "Rank", "other:key"),
        ]);
        assert_eq!(
            ids(dialog.rows()),
            ["customfield_10100", "customfield_10101"]
        );
    }

    #[test]
    fn the_rank_field_the_sandbox_answered_is_left_out_whatever_its_name() {
        let page: serde_json::Value = serde_json::from_str(include_str!(
            "../../../jira-api/fixtures/jira/configuration/createmeta-rank-field.json"
        ))
        .unwrap();
        let field: CreateField = serde_json::from_value(page["fields"][0].clone()).unwrap();
        assert_eq!(field.name, "Classement");
        assert!(!listed(&field));
    }

    #[test]
    fn rows_keep_jiras_order() {
        let dialog = dialog_with(&[
            create_field("summary", "Summary", true),
            create_field("priority", "Priority", false),
            create_field("assignee", "Assignee", false),
            create_field("labels", "Labels", false),
        ]);
        assert_eq!(ids(dialog.rows()), ["priority", "assignee", "labels"]);
    }

    #[test]
    fn the_header_names_the_type_and_has_a_required_part_only_for_a_listed_required_row() {
        let required = dialog_with(&[
            create_field("summary", "Summary", true),
            create_field("customfield_10005", "Severity", true),
        ]);
        assert_eq!(
            required.header().as_deref(),
            Some("Fields on the CASE create screen for a Bug · * required")
        );
        let summary_only = dialog_with(&[
            create_field("summary", "Summary", true),
            create_field("priority", "Priority", false),
        ]);
        assert_eq!(
            summary_only.header().as_deref(),
            Some("Fields on the CASE create screen for a Bug")
        );
        let owned_only = dialog_with(&[
            create_field("summary", "Summary", true),
            create_field("issuetype", "Issue Type", true),
            create_field("project", "Project", true),
            create_field("description", "Description", false),
        ]);
        assert_eq!(ids(owned_only.rows()), Vec::<String>::new());
        assert_eq!(
            owned_only.header().as_deref(),
            Some("Fields on the CASE create screen for a Bug")
        );
    }

    #[test]
    fn no_header_or_rows_while_a_read_is_out_or_failed() {
        let mut dialog = dialog_with(&[create_field("priority", "Priority", false)]);
        dialog.start_fields_read();
        assert!(dialog.rows().is_none() && dialog.header().is_none());
        dialog.fields = Load::Failed("no".to_owned());
        assert!(dialog.rows().is_none() && dialog.header().is_none());
    }

    #[test]
    fn description_follows_the_last_answered_screen_not_the_read_in_flight() {
        let mut dialog = CreateDialog::open("CASE", "Case", 1);
        assert!(dialog.description_visible());
        let with = vec![create_field("description", "Description", false)];
        let without = vec![create_field("priority", "Priority", false)];
        let read = dialog.start_fields_read();
        dialog.hold_fields(read, &without);
        assert!(!dialog.description_visible());
        dialog.start_fields_read();
        assert!(!dialog.description_visible());
        dialog.fields = Load::Failed("no".to_owned());
        assert!(!dialog.description_visible());
        let read = dialog.start_fields_read();
        dialog.hold_fields(read, &with);
        assert!(dialog.description_visible());
        dialog.start_fields_read();
        assert!(dialog.description_visible());
        dialog.fields = Load::Failed("no".to_owned());
        assert!(dialog.description_visible(), "a failed read keeps it shown");
    }
}
