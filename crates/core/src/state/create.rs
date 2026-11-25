use std::collections::BTreeMap;

use jira_api::{
    CreateField, FieldError, IssueType, JiraError, Myself, NewIssue, ParentFields, ParentRef,
    Priority, TypeStatuses,
};

use crate::copy;
use crate::state::field_kind::{FieldKind, RANK_SCHEMA, is_assignee, kind_of};
use crate::state::field_value::{Entry, Held, Pick, reconcile, valid_date, valid_number};
use crate::state::filters::is_standard;
use crate::state::highlight;
use crate::state::pick_list::{PickAnswer, PickRead, PickWhat, Rows, Source, label_rows, narrow};

pub const NONE_TOKEN: &str = "none";
pub const NEW_LABEL_TOKEN: &str = " new label";
pub const SUMMARY_TARGET: &str = "summary";
pub const DESCRIPTION_TARGET: &str = "description";
pub const SUBMIT_TARGET: &str = "submit";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkKind {
    Required,
    Invalid,
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub kind: MarkKind,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Unavailable,
    Create,
    Browser,
    Busy,
}

#[must_use]
pub fn create_path(project_id: &str, type_id: &str) -> String {
    format!("/secure/CreateIssueDetails!init.jspa?pid={project_id}&issuetype={type_id}")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionList {
    pub field: String,
    pub search: String,
    pub highlight: Option<String>,
    pub serial: u64,
    pub moved: bool,
    pub rows: Rows,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListRow {
    pub token: String,
    pub label: String,
    pub detail: Option<String>,
    pub pick: Option<Pick>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListState {
    Rows,
    Loading,
    Failed(String),
    Empty,
    NoMatches,
    Hint,
    NoBoard,
    Spaces,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sent {
    pub assignee: Option<Myself>,
    pub labels: Vec<String>,
    pub parent: Option<ParentRef>,
    pub sprint: Option<String>,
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
    pub project_id: String,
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
    pub phase: Phase,
    pub values: BTreeMap<String, Held>,
    pub marks: BTreeMap<String, Mark>,
    pub browser_failed: bool,
    pub handed: Vec<String>,
    pub last_address: Option<String>,
    pub list: Option<OptionList>,
    pub values_revision: u64,
    pub focus: Option<(u64, String)>,
    focus_serial: u64,
    list_reads: u64,
    epic_types: Vec<String>,
    preselect: Option<Pick>,
}

impl CreateDialog {
    #[must_use]
    pub fn open(project_key: &str, project_id: &str, project_name: &str, generation: u64) -> Self {
        Self {
            project_key: project_key.to_owned(),
            project_id: project_id.to_owned(),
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
            phase: Phase::Idle,
            values: BTreeMap::new(),
            marks: BTreeMap::new(),
            browser_failed: false,
            handed: Vec::new(),
            last_address: None,
            list: None,
            values_revision: 0,
            focus: None,
            focus_serial: 0,
            list_reads: 0,
            epic_types: Vec::new(),
            preselect: None,
        }
    }

    #[must_use]
    pub fn starting_parent(mut self, epic: Option<Pick>) -> Self {
        self.preselect = epic;
        self
    }

    fn held_for(&self, field: &CreateField, kind: FieldKind) -> Held {
        let own = self.values.get(&field.field_id);
        match &self.preselect {
            Some(epic)
                if kind == FieldKind::Parent
                    && !own.is_some_and(|held| held.kind == kind && held.touched) =>
            {
                Held {
                    kind,
                    entry: Entry::One(Some(epic.clone())),
                    touched: false,
                }
            }
            _ => reconcile(own, field, kind),
        }
    }

    pub fn offer(&mut self, types: Vec<IssueType>) {
        self.epic_types = types
            .iter()
            .filter(|kind| kind.hierarchy_level == Some(1))
            .map(|kind| kind.id.clone())
            .collect();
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
                    let held = self.held_for(field, kind);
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
        self.marks.clear();
        self.browser_failed = false;
        self.last_address = None;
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
    pub fn mark_of(&self, target: &str) -> Option<String> {
        self.marks.get(target).map(|mark| mark.text.clone())
    }

    #[must_use]
    pub fn stops(&self) -> Vec<&CreateField> {
        self.rows()
            .unwrap_or_default()
            .into_iter()
            .filter(|field| field.required && kind_of(&field.schema) == FieldKind::Locked)
            .collect()
    }

    #[must_use]
    pub fn route(&self) -> Route {
        if self.sending() {
            Route::Busy
        } else if !self.can_create() {
            Route::Unavailable
        } else if self.stops().is_empty() {
            Route::Create
        } else {
            Route::Browser
        }
    }

    fn description_field(&self) -> Option<&CreateField> {
        if !self.description_shown {
            return None;
        }
        self.screen()
            .iter()
            .find(|field| field.field_id == "description")
    }

    #[must_use]
    pub fn screen_order(&self) -> Vec<String> {
        let mut order = vec![SUMMARY_TARGET.to_owned()];
        if self.description_field().is_some() {
            order.push(DESCRIPTION_TARGET.to_owned());
        }
        if let Some(rows) = self.rows() {
            order.extend(rows.into_iter().map(|field| field.field_id.clone()));
        }
        order
    }

    fn name_of(&self, target: &str) -> Option<String> {
        match target {
            SUMMARY_TARGET => Some("Summary".to_owned()),
            DESCRIPTION_TARGET => Some("Description".to_owned()),
            id => self.field(id).map(|(field, _)| field.name.clone()),
        }
    }

    #[must_use]
    pub fn required_line(&self) -> Option<String> {
        let kind = self.chosen_type()?;
        let names: Vec<String> = self
            .screen_order()
            .iter()
            .filter(|target| {
                self.marks
                    .get(*target)
                    .is_some_and(|mark| mark.kind == MarkKind::Required)
            })
            .filter_map(|target| self.name_of(target))
            .collect();
        if names.is_empty() {
            return None;
        }
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        Some(copy::requires_fields(&self.project_key, &names, &kind.name))
    }

    #[must_use]
    pub fn error_line(&self) -> Option<String> {
        self.required_line()
            .or_else(|| match &self.phase {
                Phase::Failed(text) => Some(text.clone()),
                Phase::Idle | Phase::Sending(_) => None,
            })
            .or_else(|| {
                self.browser_failed
                    .then(|| copy::BROWSER_NOT_OPENED.to_owned())
            })
    }

    #[must_use]
    pub fn explanation(&self, field: &CreateField) -> Option<String> {
        let kind = self.chosen_type()?;
        (field.required && kind_of(&field.schema) == FieldKind::Locked)
            .then(|| copy::cannot_fill(&field.name, &kind.name, &self.project_key))
    }

    pub fn refuse(&mut self, messages: Vec<String>, fields: Vec<FieldError>) -> Option<String> {
        let order = self.screen_order();
        let mut unplaced = Vec::new();
        for field in fields {
            if order.contains(&field.id) {
                self.marks.insert(
                    field.id,
                    Mark {
                        kind: MarkKind::Refused,
                        text: field.text,
                    },
                );
            } else {
                unplaced.push(field);
            }
        }
        self.phase = Phase::Failed(copy::answer_text(&JiraError::Status {
            code: 400,
            messages,
            fields: unplaced,
        }));
        order
            .into_iter()
            .find(|target| self.marks.contains_key(target))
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
            BoardKind::Scrum => Some(match self.chosen_sprint() {
                Some(sprint) => copy::landing_sprint(&self.project_key, &sprint.label),
                None => copy::landing_backlog(&self.project_key),
            }),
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

    fn list_context(&self) -> Option<(&OptionList, &CreateField, FieldKind)> {
        let list = self.list.as_ref()?;
        let (field, kind) = self.field(&list.field)?;
        Some((list, field, kind))
    }

    fn clearing_label(field: &CreateField, kind: FieldKind) -> Option<&'static str> {
        if field.required {
            return None;
        }
        match kind {
            FieldKind::Person if is_assignee(&field.schema) => Some(copy::UNASSIGNED),
            FieldKind::Priority | FieldKind::Select | FieldKind::Person => Some(copy::NONE),
            FieldKind::Parent => Some(copy::NO_EPIC),
            FieldKind::Sprint => Some(copy::BACKLOG),
            _ => None,
        }
    }

    #[must_use]
    pub fn clearing_text(&self, id: &str) -> Option<&'static str> {
        let (field, kind) = self.field(id)?;
        Self::clearing_label(field, kind)
    }

    fn screen_rows(field: &CreateField, kind: FieldKind, needle: &str) -> Vec<ListRow> {
        let mut rows: Vec<ListRow> = field
            .allowed_values
            .iter()
            .map(|value| ListRow {
                token: value.id.clone(),
                label: value.label().to_owned(),
                detail: None,
                pick: None,
            })
            .collect();
        if kind == FieldKind::Components {
            rows.sort_by_key(|row| row.label.to_lowercase());
        }
        let needle = needle.to_lowercase();
        rows.retain(|row| row.label.to_lowercase().contains(&needle));
        rows
    }

    fn pick_row(pick: &Pick) -> ListRow {
        ListRow {
            token: pick.token.clone(),
            label: pick.label.clone(),
            detail: pick.detail.clone(),
            pick: Some(pick.clone()),
        }
    }

    fn chosen_rows(&self, field: &CreateField, kind: FieldKind) -> Vec<ListRow> {
        let Some(held) = self.held(&field.field_id) else {
            return Vec::new();
        };
        if kind.is_set() {
            return Self::screen_rows(field, kind, "")
                .into_iter()
                .filter(|row| held.ticked().contains(&row.token))
                .collect();
        }
        held.picked().into_iter().map(Self::pick_row).collect()
    }

    fn body_rows(&self, list: &OptionList, field: &CreateField, kind: FieldKind) -> Vec<ListRow> {
        match &list.rows {
            Rows::Loading | Rows::Hint | Rows::NoBoard => Vec::new(),
            Rows::Failed(_) => self.chosen_rows(field, kind),
            Rows::Screen => Self::screen_rows(field, kind, &list.search),
            Rows::Ready(picks) => match kind {
                FieldKind::Labels => {
                    let ticked: Vec<Pick> = self
                        .held(&field.field_id)
                        .map(|held| held.picked().into_iter().cloned().collect())
                        .unwrap_or_default();
                    let found = label_rows(picks, &ticked, &list.search);
                    let mut rows: Vec<ListRow> = found.rows.iter().map(Self::pick_row).collect();
                    if let Some(text) = found.create {
                        rows.push(ListRow {
                            token: NEW_LABEL_TOKEN.to_owned(),
                            label: copy::create_label(&text),
                            detail: None,
                            pick: Some(Pick::label(&text)),
                        });
                    }
                    rows
                }
                FieldKind::Parent | FieldKind::Sprint => narrow(picks, &list.search)
                    .iter()
                    .map(Self::pick_row)
                    .collect(),
                _ => picks.iter().map(Self::pick_row).collect(),
            },
        }
    }

    #[must_use]
    pub fn list_rows(&self) -> Vec<ListRow> {
        let Some((list, field, kind)) = self.list_context() else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        if list.search.is_empty()
            && let Some(label) = Self::clearing_label(field, kind)
        {
            rows.push(ListRow {
                token: NONE_TOKEN.to_owned(),
                label: label.to_owned(),
                detail: None,
                pick: None,
            });
        }
        rows.extend(self.body_rows(list, field, kind));
        rows
    }

    #[must_use]
    pub fn list_state(&self) -> Option<ListState> {
        let (list, field, kind) = self.list_context()?;
        Some(match &list.rows {
            Rows::Loading => ListState::Loading,
            Rows::Failed(text) => ListState::Failed(text.clone()),
            Rows::Hint => ListState::Hint,
            Rows::NoBoard => ListState::NoBoard,
            Rows::Screen | Rows::Ready(_) => {
                if kind == FieldKind::Labels && list.search.contains(char::is_whitespace) {
                    ListState::Spaces
                } else if !self.body_rows(list, field, kind).is_empty() {
                    ListState::Rows
                } else if list.search.is_empty() {
                    ListState::Empty
                } else {
                    ListState::NoMatches
                }
            }
        })
    }

    fn list_tokens(&self) -> Vec<String> {
        self.list_rows().into_iter().map(|row| row.token).collect()
    }

    #[must_use]
    pub fn ticked_count(&self, id: &str) -> usize {
        self.held(id).map_or(0, |held| match &held.entry {
            Entry::Set(ids) => ids.len(),
            Entry::Many(picks) => picks.len(),
            Entry::Choice(_) | Entry::Text(_) | Entry::One(_) => 0,
        })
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
            Entry::One(Some(pick)) => Some(pick.token.clone()),
            Entry::Many(picks) => picks.first().map(|pick| pick.token.clone()),
            Entry::Choice(None) | Entry::Text(_) | Entry::One(None) => None,
        }
    }

    fn plan_read(&self, source: Source, text: &str) -> (Rows, Option<PickWhat>) {
        let project = self.project_key.clone();
        match source {
            Source::Screen => (Rows::Screen, None),
            Source::Assignable => (
                Rows::Loading,
                Some(PickWhat::Assignable {
                    project,
                    issue: None,
                    text: (!text.is_empty()).then(|| text.to_owned()),
                }),
            ),
            Source::People if text.is_empty() => (Rows::Hint, None),
            Source::People => (
                Rows::Loading,
                Some(PickWhat::People {
                    text: text.to_owned(),
                }),
            ),
            Source::Labels if text.contains(char::is_whitespace) => (Rows::Ready(Vec::new()), None),
            Source::Labels => (
                Rows::Loading,
                Some(PickWhat::Labels {
                    prefix: (!text.is_empty()).then(|| text.to_owned()),
                }),
            ),
            Source::Epics if self.epic_types.is_empty() => (Rows::Ready(Vec::new()), None),
            Source::Epics => (
                Rows::Loading,
                Some(PickWhat::Epics {
                    project,
                    types: self.epic_types.clone(),
                }),
            ),
            Source::Sprints => (Rows::Loading, Some(PickWhat::Sprints { project })),
        }
    }

    fn list_source(&self) -> Option<Source> {
        let (_, field, kind) = self.list_context()?;
        Some(Source::of(kind, is_assignee(&field.schema)))
    }

    fn settle_highlight(&mut self, prefer_current: bool) {
        let Some(list) = self.list.as_ref() else {
            return;
        };
        let current = if prefer_current {
            self.current_token(&list.field)
        } else {
            list.highlight.clone()
        };
        let highlighted = highlight::settle(&self.list_tokens(), current.as_deref());
        if let Some(list) = self.list.as_mut() {
            list.highlight = highlighted;
        }
    }

    fn restart_read(&mut self, text: &str) -> Option<PickRead> {
        let source = self.list_source()?;
        let (rows, what) = self.plan_read(source, text);
        self.list_reads += 1;
        let serial = self.list_reads;
        let list = self.list.as_mut()?;
        list.rows = rows;
        list.serial = serial;
        self.settle_highlight(false);
        what.map(|what| PickRead { serial, what })
    }

    pub fn open_list(&mut self, id: &str) -> Option<PickRead> {
        if self.list.as_ref().is_some_and(|list| list.field == id) {
            return None;
        }
        let (kind, assignee) = self
            .editable(id)
            .map(|(field, kind)| (kind, is_assignee(&field.schema)))?;
        if !kind.has_list() {
            return None;
        }
        let (rows, what) = self.plan_read(Source::of(kind, assignee), "");
        self.list_reads += 1;
        let serial = self.list_reads;
        self.list = Some(OptionList {
            field: id.to_owned(),
            search: String::new(),
            highlight: None,
            serial,
            moved: false,
            rows,
        });
        self.settle_highlight(true);
        what.map(|what| PickRead { serial, what })
    }

    pub fn close_list(&mut self) {
        self.list = None;
    }

    pub fn set_list_search(&mut self, text: &str) -> Option<PickRead> {
        let source = self.list_source()?;
        let list = self.list.as_mut()?;
        text.clone_into(&mut list.search);
        list.moved = false;
        if source.reads_by_text() || matches!(list.rows, Rows::Failed(_)) {
            return self.restart_read(text);
        }
        self.settle_highlight(false);
        None
    }

    pub fn retry_list(&mut self) -> Option<PickRead> {
        let list = self.list.as_ref()?;
        if !matches!(list.rows, Rows::Failed(_)) {
            return None;
        }
        let text = list.search.clone();
        self.restart_read(&text)
    }

    pub fn hold_rows(&mut self, serial: u64, answer: Result<PickAnswer, String>) {
        let Some(list) = self.list.as_mut().filter(|list| list.serial == serial) else {
            return;
        };
        list.rows = match answer {
            Ok(PickAnswer::Picks(picks)) => Rows::Ready(picks),
            Ok(PickAnswer::NoBoard) => Rows::NoBoard,
            Err(text) => Rows::Failed(text),
        };
        let prefer = !list.moved;
        self.settle_highlight(prefer);
    }

    pub fn move_list_highlight(&mut self, down: bool) {
        let tokens = self.list_tokens();
        let Some(list) = self.list.as_mut() else {
            return;
        };
        if let Some(token) = highlight::moved(&tokens, list.highlight.as_deref(), down) {
            list.highlight = Some(token);
            list.moved = true;
        }
    }

    pub fn choose_highlighted(&mut self) {
        let Some(token) = self.list.as_ref().and_then(|list| list.highlight.clone()) else {
            return;
        };
        self.choose_row(&token);
    }

    pub fn choose_pick(&mut self, id: &str, pick: Option<Pick>) {
        let Some((_, kind)) = self.editable(id) else {
            return;
        };
        if !kind.is_one() {
            return;
        }
        self.values.insert(
            id.to_owned(),
            Held {
                kind,
                entry: Entry::One(pick),
                touched: true,
            },
        );
        self.marks.remove(id);
    }

    pub fn toggle_pick(&mut self, id: &str, pick: Pick) {
        let Some((_, kind)) = self.editable(id) else {
            return;
        };
        if !kind.is_many() {
            return;
        }
        let mut picks: Vec<Pick> = self
            .held(id)
            .map(|held| held.picked().into_iter().cloned().collect())
            .unwrap_or_default();
        if let Some(at) = picks.iter().position(|own| own.token == pick.token) {
            picks.remove(at);
        } else {
            picks.push(pick);
        }
        self.values.insert(
            id.to_owned(),
            Held {
                kind,
                entry: Entry::Many(picks),
                touched: true,
            },
        );
        self.marks.remove(id);
    }

    pub fn clear_list(&mut self) {
        let Some(id) = self.list.as_ref().map(|list| list.field.clone()) else {
            return;
        };
        let Some((_, kind)) = self.editable(&id) else {
            return;
        };
        let entry = if kind.is_many() {
            Entry::Many(Vec::new())
        } else if kind.is_set() {
            Entry::Set(Vec::new())
        } else {
            return;
        };
        self.values.insert(
            id.clone(),
            Held {
                kind,
                entry,
                touched: true,
            },
        );
        self.marks.remove(&id);
        self.settle_highlight(false);
    }

    pub fn choose_row(&mut self, token: &str) {
        let Some(id) = self.list.as_ref().map(|list| list.field.clone()) else {
            return;
        };
        let rows = self.list_rows();
        let Some(row) = rows.iter().find(|row| row.token == token) else {
            return;
        };
        let Some((_, kind)) = self.field(&id) else {
            return;
        };
        if kind.is_one() {
            self.choose_pick(&id, row.pick.clone());
            self.list = None;
        } else if kind.is_many() {
            let follow = row
                .pick
                .as_ref()
                .map_or_else(|| token.to_owned(), |pick| pick.token.clone());
            if let Some(pick) = row.pick.clone() {
                self.toggle_pick(&id, pick);
            }
            self.keep_highlight(&follow);
        } else if kind.multi_list() {
            self.toggle(&id, token);
            self.keep_highlight(token);
        } else {
            self.choose(&id, Some(token));
            self.list = None;
        }
    }

    fn keep_highlight(&mut self, token: &str) {
        if let Some(list) = self.list.as_mut() {
            list.highlight = Some(token.to_owned());
        }
    }

    fn chosen_sprint(&self) -> Option<&Pick> {
        let field = self
            .screen()
            .iter()
            .filter(|field| listed(field))
            .find(|field| kind_of(&field.schema) == FieldKind::Sprint)?;
        self.held(&field.field_id)?.picked().into_iter().next()
    }

    #[must_use]
    pub fn sent(&self, issue: &NewIssue) -> Sent {
        let carried = |id: &str| {
            issue
                .values
                .iter()
                .any(|(own, value)| own == id && !value.is_null())
        };
        let mut sent = Sent::default();
        for field in self.screen().iter().filter(|field| listed(field)) {
            let kind = kind_of(&field.schema);
            if !carried(&field.field_id) {
                continue;
            }
            let Some(held) = self.held(&field.field_id) else {
                continue;
            };
            let picks = held.picked();
            match kind {
                FieldKind::Person if is_assignee(&field.schema) => {
                    sent.assignee = picks.first().map(|pick| Myself {
                        account_id: pick.token.clone(),
                        display_name: pick.label.clone(),
                    });
                }
                FieldKind::Labels => {
                    sent.labels = picks.iter().map(|pick| pick.token.clone()).collect();
                }
                FieldKind::Parent => {
                    sent.parent = picks.first().map(|pick| ParentRef {
                        key: pick.token.clone(),
                        fields: Some(ParentFields {
                            summary: pick.summary().to_owned(),
                            status: None,
                        }),
                    });
                }
                FieldKind::Sprint => {
                    sent.sprint = picks.first().map(|pick| pick.label.clone());
                }
                _ => {}
            }
        }
        sent
    }

    #[must_use]
    pub fn press_marks(&self) -> Vec<(String, Mark)> {
        let Some(kind) = self.chosen_type() else {
            return Vec::new();
        };
        let required = |name: &str| Mark {
            kind: MarkKind::Required,
            text: copy::requires_fields(&self.project_key, &[name], &kind.name),
        };
        let mut marks = Vec::new();
        if self.summary.trim().is_empty() {
            marks.push((SUMMARY_TARGET.to_owned(), required("Summary")));
        }
        if self.description_field().is_some_and(|field| field.required)
            && self.description.trim().is_empty()
        {
            marks.push((DESCRIPTION_TARGET.to_owned(), required("Description")));
        }
        for field in self.screen().iter().filter(|field| listed(field)) {
            let Some(held) = self.values.get(&field.field_id) else {
                continue;
            };
            if field.required && held.is_empty() {
                marks.push((field.field_id.clone(), required(&field.name)));
                continue;
            }
            if held.text().trim().is_empty() {
                continue;
            }
            let message = match held.kind {
                FieldKind::Number if !valid_number(held.text()) => {
                    copy::must_be_number(&field.name)
                }
                FieldKind::Date if !valid_date(held.text()) => copy::must_be_date(&field.name),
                _ => continue,
            };
            marks.push((
                field.field_id.clone(),
                Mark {
                    kind: MarkKind::Invalid,
                    text: message,
                },
            ));
        }
        marks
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
        let mut dialog = CreateDialog::open("CASE", "10000", "Case", 1);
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
        let mut dialog = CreateDialog::open("CASE", "10000", "Case", 1);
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
