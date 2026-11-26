use std::collections::{HashMap, HashSet};

use jira_api::{EditField, IssueDetail, ParentRef, Status};
use serde::Deserialize as _;
use serde_json::Value;

use super::content::{Content, ContentEditor, EndedContent};
use super::left_saves::LeftFailure;
use super::picker::PickerState;
use super::properties::Screen;
use super::property_edit::PaneControl;
use super::title_save::PaneTitle;
use crate::copy;

pub const DESCRIPTION_ID: &str = "description";
pub const PARENT_ID: &str = "parent";

#[must_use]
pub fn issue_type_of(detail: &IssueDetail) -> Option<String> {
    detail
        .fields
        .values
        .get("issuetype")
        .and_then(|kind| kind.get("name"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

#[must_use]
pub fn parent_of(value: &Value) -> Option<ParentRef> {
    ParentRef::deserialize(value).ok()
}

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
    pub parent: Option<ParentRef>,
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
            parent: detail.fields.values.get(PARENT_ID).and_then(parent_of),
        }
    }

    pub fn set_value(&mut self, id: &str, value: Value) {
        if id == PARENT_ID {
            self.parent = parent_of(&value);
        }
        self.screen.set_value(id, value);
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
    pub failures: Vec<LeftFailure>,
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn detail(parent: Option<Value>) -> IssueDetail {
        let mut fields = json!({
            "summary": "Postcode lookup",
            "status": {"id": "1", "name": "To Do"},
            "issuetype": {"name": "Story"},
        });
        if let Some(parent) = parent {
            fields["parent"] = parent;
        }
        serde_json::from_value(json!({"key": "CASE-2", "fields": fields})).unwrap()
    }

    fn epic() -> Value {
        json!({"key": "CASE-1", "fields": {"summary": "Intake revamp"}})
    }

    #[test]
    fn the_read_holds_the_epic_it_answers_and_none_when_it_answers_none() {
        let read = Loaded::read(&detail(Some(epic())));

        assert_eq!(read.parent.map(|parent| parent.key), Some("CASE-1".into()));
        assert_eq!(Loaded::read(&detail(None)).parent, None);
    }

    #[test]
    fn a_new_parent_value_replaces_the_held_epic() {
        let mut read = Loaded::read(&detail(Some(epic())));

        read.set_value(PARENT_ID, json!({"key": "CASE-9"}));
        assert_eq!(
            read.parent.as_ref().map(|parent| parent.key.as_str()),
            Some("CASE-9")
        );
        read.set_value(PARENT_ID, Value::Null);
        assert_eq!(read.parent, None);
    }

    #[test]
    fn the_type_name_comes_from_the_read() {
        assert_eq!(issue_type_of(&detail(None)), Some("Story".to_string()));
    }
}
