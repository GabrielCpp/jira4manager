use std::collections::{HashMap, HashSet};

use jira_api::{EditField, IssueDetail, ParentRef, Status, parse_jira_time};
use serde_json::Value;

use super::comment::Comments;
use super::content_edit::{Content, ContentEditor, EndedContent};
use super::issue_list::read_as;
use super::left_saves::LeftFailure;
use super::picker::PickerState;
use super::properties::{Entry, Lead, Screen, Split};
use super::property_edit::PaneControl;
use super::title_save::PaneTitle;
use super::when::Zone;
use crate::copy;

pub const DESCRIPTION_ID: &str = "description";
pub const PARENT_ID: &str = "parent";
pub const UPDATED_ID: &str = "updated";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneKind {
    Issue,
    Epic,
}

impl PaneKind {
    #[must_use]
    pub fn leads_with(self, lead: Lead) -> bool {
        self == Self::Issue || !matches!(lead, Lead::Epic | Lead::Sprint)
    }
}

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
pub fn updated_of(detail: &IssueDetail) -> Option<i64> {
    detail
        .fields
        .values
        .get(UPDATED_ID)
        .and_then(Value::as_str)
        .and_then(parse_jira_time)
}

#[derive(Debug, Clone)]
pub enum ReadState {
    Loading,
    Failed(String),
    Done(Box<Loaded>),
}

#[derive(Debug, Clone)]
pub struct Loaded {
    pub kind: PaneKind,
    pub description: Content,
    pub paragraphs: Vec<Content>,
    pub screen: Screen,
    pub title_editable: bool,
    pub editmeta: Vec<EditField>,
    pub parent: Option<ParentRef>,
}

impl Loaded {
    #[must_use]
    pub fn read(detail: &IssueDetail, kind: PaneKind) -> Self {
        let on_screen = |id: &str| detail.editmeta.fields.iter().find(|field| field.id == id);
        let description = on_screen(DESCRIPTION_ID);
        let screen = Screen::read(detail, kind);
        let paragraphs = screen
            .paragraphs
            .iter()
            .map(|entry| {
                let required = on_screen(&entry.id).is_some_and(|field| field.required);
                Content::read(&entry.id, &entry.name, &entry.value, true, required)
            })
            .collect();
        Self {
            kind,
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
            parent: detail
                .fields
                .values
                .get(PARENT_ID)
                .filter(|_| kind == PaneKind::Issue)
                .and_then(read_as),
        }
    }

    #[must_use]
    pub fn is_epic(&self) -> bool {
        self.kind == PaneKind::Epic
    }

    #[must_use]
    pub fn split<'a>(
        &'a self,
        now: i64,
        zone: &Zone,
        counted: impl Fn(&Entry) -> bool,
    ) -> Split<'a> {
        let epic = self.is_epic();
        self.screen
            .split(now, zone, |entry| !epic && counted(entry))
    }

    pub fn set_value(&mut self, id: &str, value: Value) {
        if id == PARENT_ID {
            self.parent = read_as(&value);
        }
        self.screen.set_value(id, value);
    }

    pub fn set_sprint(&mut self, value: Value) -> Option<String> {
        let id = self.screen.sprint_field()?.id.clone();
        self.set_value(&id, value);
        Some(id)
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
    pub read_asked: u64,
    pub crumb: Crumb,
    pub title: Option<String>,
    pub status: Status,
    pub status_confirmed: bool,
    pub updated: Option<i64>,
    pub generation: u64,
    pub read: ReadState,
    pub comments: Comments,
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
    pub sprint_fixed: bool,
    pub ended_sprint: Option<Value>,
    pub status_ask: u64,
}

impl Pane {
    #[must_use]
    pub fn is_epic(&self) -> bool {
        matches!(&self.read, ReadState::Done(loaded) if loaded.is_epic())
    }

    pub fn hold_sprint(&mut self, value: Value) {
        match &mut self.read {
            ReadState::Done(loaded) => {
                if let Some(id) = loaded.set_sprint(value) {
                    self.reread_props.remove(&id);
                }
            }
            ReadState::Loading | ReadState::Failed(_) => self.ended_sprint = Some(value),
        }
    }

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
        let read = Loaded::read(&detail(Some(epic())), PaneKind::Issue);

        assert_eq!(read.parent.map(|parent| parent.key), Some("CASE-1".into()));
        assert_eq!(Loaded::read(&detail(None), PaneKind::Issue).parent, None);
    }

    #[test]
    fn a_new_parent_value_replaces_the_held_epic() {
        let mut read = Loaded::read(&detail(Some(epic())), PaneKind::Issue);

        read.set_value(PARENT_ID, json!({"key": "CASE-9"}));
        assert_eq!(
            read.parent.as_ref().map(|parent| parent.key.as_str()),
            Some("CASE-9")
        );
        read.set_value(PARENT_ID, Value::Null);
        assert_eq!(read.parent, None);
    }

    fn sandbox_screen() -> IssueDetail {
        serde_json::from_str(include_str!(
            "../../../jira-api/fixtures/jira/issues/read-issue-editmeta-sandbox.json"
        ))
        .unwrap()
    }

    #[test]
    fn an_epic_drops_the_parent_row_and_lists_the_sprint_with_the_other_fields() {
        let read = |kind| Loaded::read(&sandbox_screen(), kind).screen;

        let issue = read(PaneKind::Issue);
        let epic = read(PaneKind::Epic);

        let leads = |screen: &Screen| -> Vec<Lead> {
            screen.leading.iter().map(|(lead, _)| *lead).collect()
        };
        assert!(leads(&issue).contains(&Lead::Epic));
        assert!(leads(&issue).contains(&Lead::Sprint));
        let kept: Vec<Lead> = leads(&issue)
            .into_iter()
            .filter(|lead| !matches!(lead, Lead::Epic | Lead::Sprint))
            .collect();
        assert_eq!(leads(&epic), kept);
        let sprint = &issue
            .leading
            .iter()
            .find(|(lead, _)| *lead == Lead::Sprint)
            .unwrap()
            .1;
        assert!(!issue.others.contains(sprint));
        assert!(epic.others.contains(sprint));
        let others: Vec<&str> = epic
            .others
            .iter()
            .filter(|entry| entry.id != sprint.id)
            .map(|entry| entry.id.as_str())
            .collect();
        let issue_others: Vec<&str> = issue.others.iter().map(|entry| entry.id.as_str()).collect();
        assert_eq!(others, issue_others);
        assert_eq!(
            Loaded::read(&detail(Some(self::epic())), PaneKind::Epic).parent,
            None
        );
    }

    #[test]
    fn an_epics_empty_paragraphs_are_never_counted_as_empty_fields() {
        let document = json!({"type": "doc", "version": 1, "content": []});
        let mut read = detail(None);
        read.editmeta = serde_json::from_value(json!({"fields": {
            "environment": {
                "name": "Environment",
                "schema": {"type": "string", "system": "environment"},
                "operations": ["set"],
            },
        }}))
        .unwrap();
        read.fields
            .values
            .insert("environment".to_owned(), document);

        let count = |kind| {
            Loaded::read(&read, kind)
                .split(0, &Zone::default(), |_| true)
                .empty_count
        };

        assert_eq!(count(PaneKind::Issue), 1);
        assert_eq!(count(PaneKind::Epic), 0);
    }

    #[test]
    fn the_type_name_comes_from_the_read() {
        assert_eq!(issue_type_of(&detail(None)), Some("Story".to_string()));
    }
}
