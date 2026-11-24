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
    pub fields: Load<bool>,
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
            self.fields = Load::Ready(fields.iter().any(|field| field.field_id == "description"));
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
        self.fields != Load::Ready(false)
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
        let description = if self.fields == Load::Ready(true) {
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

pub fn board_kind(boards: &[jira_api::Board]) -> Option<BoardKind> {
    match boards.first()?.kind.as_str() {
        "scrum" => Some(BoardKind::Scrum),
        "kanban" => Some(BoardKind::Kanban),
        _ => None,
    }
}
