use std::collections::{HashMap, HashSet};

use jira_api::{EditField, IssueDetail, Status};
use serde_json::Value;

use super::content::{Content, ContentEditor, EndedContent};
use super::picker::PickerState;
use super::properties::Screen;
use super::property_edit::PaneControl;
use super::title_save::PaneTitle;
use crate::copy;

pub const DESCRIPTION_ID: &str = "description";

#[derive(Debug, Clone)]
pub enum ReadState {
    Loading,
    Failed(String),
    Done(Box<Loaded>),
}

#[derive(Debug, Clone)]
pub struct Loaded {
    pub description: Content,
    pub paragraphs: Vec<Content>,
    pub screen: Screen,
    pub title_editable: bool,
    pub editmeta: Vec<EditField>,
}

impl Loaded {
    #[must_use]
    pub fn read(detail: &IssueDetail) -> Self {
        let on_screen = |id: &str| detail.editmeta.fields.iter().find(|field| field.id == id);
        let description = on_screen(DESCRIPTION_ID);
        let screen = Screen::read(detail);
        let paragraphs = screen
            .paragraphs
            .iter()
            .map(|entry| {
                let required = on_screen(&entry.id).is_some_and(|field| field.required);
                Content::read(&entry.id, &entry.name, &entry.value, true, required)
            })
            .collect();
        Self {
            description: Content::read(
                DESCRIPTION_ID,
                copy::DESCRIPTION,
                detail.fields.description.as_ref().unwrap_or(&Value::Null),
                description.is_some(),
                description.is_some_and(|field| field.required),
            ),
            paragraphs,
            screen,
            title_editable: on_screen("summary").is_some(),
            editmeta: detail.editmeta.fields.clone(),
        }
    }

    #[must_use]
    pub fn edit_field(&self, id: &str) -> Option<&EditField> {
        self.editmeta.iter().find(|field| field.id == id)
    }

    #[must_use]
    pub fn content(&self, field: &str) -> Option<&Content> {
        std::iter::once(&self.description)
            .chain(&self.paragraphs)
            .find(|content| content.id == field)
    }

    pub fn set_content(&mut self, field: &str, doc: Option<&Value>) {
        let value = doc.cloned().unwrap_or(Value::Null);
        if let Some(content) = std::iter::once(&mut self.description)
            .chain(&mut self.paragraphs)
            .find(|content| content.id == field)
        {
            content.replace(&value);
        }
        if let Some(entry) = self
            .screen
            .paragraphs
            .iter_mut()
            .find(|entry| entry.id == field)
        {
            entry.value = value;
        }
    }
}

#[derive(Debug, Clone)]
pub struct Crumb {
    pub project: String,
    pub issue_type: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Pane {
    pub key: String,
    pub crumb: Crumb,
    pub title: Option<String>,
    pub status: Status,
    pub status_confirmed: bool,
    pub generation: u64,
    pub read: ReadState,
    pub reveal: bool,
    pub picker: PickerState,
    pub retitle: PaneTitle,
    pub editor: Option<ContentEditor>,
    pub ended_content: HashMap<String, EndedContent>,
    pub reread_content: HashSet<String>,
    pub control: Option<PaneControl>,
    pub ended_props: HashMap<String, Value>,
    pub reread_props: HashSet<String>,
}

impl Pane {
    #[must_use]
    pub fn hides_its_input(&self) -> bool {
        let (Some(PaneControl::Input(input)), ReadState::Done(loaded)) =
            (&self.control, &self.read)
        else {
            return false;
        };
        loaded
            .screen
            .others
            .iter()
            .any(|entry| entry.id == input.field && entry.is_empty())
    }
}
