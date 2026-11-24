use jira_api::{CreateField, IssueType, NewIssue, TypeStatuses};

use crate::copy;
use crate::state::filters::is_standard;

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
        Some(NewIssue {
            project_key: self.project_key.clone(),
            type_id: kind.id.clone(),
            summary: self.summary.trim().to_owned(),
            description,
        })
    }
}

const OWNED_FIELD_IDS: [&str; 4] = ["summary", "description", "issuetype", "project"];
const RANK_SCHEMA: &str = "com.pyxis.greenhopper.jira:gh-lexo-rank";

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
