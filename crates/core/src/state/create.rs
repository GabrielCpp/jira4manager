use std::collections::BTreeMap;

use jira_api::{
    CreateField, FieldError, IssueType, JiraError, Myself, NewIssue, ParentFields, ParentRef,
    Priority, TypeStatuses,
};
use serde_json::Value;

use crate::copy;
use crate::snapshot::ViewKind;
use crate::state::detail::PARENT_ID;
use crate::state::field_kind::{EPIC_NAME_SCHEMA, FieldKind, RANK_SCHEMA, is_assignee, kind_of};
use crate::state::field_value::{Entry, Held, Pick, flipped, reconcile, valid_date, valid_number};
use crate::state::filters::is_standard;
use crate::state::option_list::{
    Clearing, ListField, ListRow, NONE_TOKEN, OptionList, ReadScope, clearing_label,
};
use crate::state::pick_list::{PickAnswer, PickRead};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Issue,
    Epic,
    Child,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildOf {
    pub epic: Pick,
    pub view: ViewKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateOutcome {
    NothingMade,
    Unknown,
}

fn outcome_of(error: &JiraError) -> CreateOutcome {
    match error {
        JiraError::Unreachable | JiraError::NoSuchHost | JiraError::Decode(_) => {
            CreateOutcome::Unknown
        }
        JiraError::Plain { code, .. } if (200..300).contains(code) => CreateOutcome::Unknown,
        JiraError::Plain { .. } | JiraError::Status { .. } | JiraError::RateLimited { .. } => {
            CreateOutcome::NothingMade
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateDialog {
    pub purpose: Purpose,
    pub opener: Option<String>,
    pub child: Option<ChildOf>,
    pub outcome: Option<CreateOutcome>,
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
    creatable: Option<Vec<IssueType>>,
    preselect: Option<Pick>,
}

impl CreateDialog {
    #[must_use]
    pub fn open(project_key: &str, project_id: &str, project_name: &str, generation: u64) -> Self {
        Self {
            purpose: Purpose::Issue,
            opener: None,
            child: None,
            outcome: None,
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
            creatable: None,
            preselect: None,
        }
    }

    #[must_use]
    pub fn for_epic(
        project_key: &str,
        project_id: &str,
        project_name: &str,
        generation: u64,
        kind: IssueType,
        opener: Option<String>,
    ) -> Self {
        let mut dialog = Self::open(project_key, project_id, project_name, generation);
        dialog.purpose = Purpose::Epic;
        dialog.opener = opener;
        dialog.chosen = Some(kind.id.clone());
        dialog.types = Load::Ready(vec![kind]);
        dialog.boards = Boards::Unnamed;
        dialog
    }

    #[must_use]
    pub fn for_child(
        project_key: &str,
        project_id: &str,
        project_name: &str,
        generation: u64,
        child: ChildOf,
        opener: Option<String>,
    ) -> Self {
        let mut dialog = Self::open(project_key, project_id, project_name, generation);
        dialog.purpose = Purpose::Child;
        dialog.opener = opener;
        dialog.preselect = Some(child.epic.clone());
        dialog.child = Some(child);
        dialog
    }

    #[must_use]
    pub fn locked_epic(&self, field: &CreateField) -> Option<&Pick> {
        self.child
            .as_ref()
            .filter(|_| self.field_kind(field) == FieldKind::Parent)
            .map(|child| &child.epic)
    }

    pub fn hold_creatable(&mut self, types: Vec<IssueType>) {
        self.creatable = Some(types);
    }

    #[must_use]
    pub fn creatable(&self) -> Option<&[IssueType]> {
        self.creatable.as_deref()
    }

    pub fn offer_screens(&mut self, screens: Vec<(IssueType, Vec<CreateField>)>) {
        let (types, held): (Vec<IssueType>, Vec<Vec<CreateField>>) = screens
            .into_iter()
            .filter(|(_, fields)| holds_parent(fields))
            .unzip();
        self.chosen = types.first().map(|kind| kind.id.clone());
        self.types = Load::Ready(types);
        if let Some(fields) = held.first() {
            let read = self.start_fields_read();
            self.hold_fields(read, fields);
        }
    }

    #[must_use]
    pub fn loses_parent(&self, read: u64, fields: &[CreateField]) -> bool {
        self.purpose == Purpose::Child && read == self.fields_read && !holds_parent(fields)
    }

    pub fn drop_chosen(&mut self) -> Option<String> {
        let gone = self.chosen.take()?;
        if let Load::Ready(types) = &mut self.types {
            types.retain(|kind| kind.id != gone);
            self.chosen = types.first().map(|kind| kind.id.clone());
        }
        self.chosen.clone()
    }

    #[must_use]
    pub fn none_text(&self) -> Option<String> {
        self.none_offered().then(|| match self.purpose {
            Purpose::Child => copy::offers_no_child_type(&self.project_key),
            Purpose::Issue | Purpose::Epic => copy::offers_no_standard_type(&self.project_key),
        })
    }

    #[must_use]
    pub fn browser_note(&self) -> Option<String> {
        let child = self.child.as_ref()?;
        (self.route() == Route::Browser).then(|| copy::browser_not_in_epic(&child.epic.token))
    }

    #[must_use]
    pub fn field_kind(&self, field: &CreateField) -> FieldKind {
        match kind_of(&field.schema) {
            FieldKind::Parent | FieldKind::Sprint if self.purpose == Purpose::Epic => {
                FieldKind::Locked
            }
            kind => kind,
        }
    }

    #[must_use]
    pub fn heading(&self) -> String {
        let action = match self.purpose {
            Purpose::Issue => copy::NEW_ISSUE,
            Purpose::Epic => copy::NEW_EPIC,
            Purpose::Child => copy::NEW_CHILD_ISSUE,
        };
        copy::dialog_heading(&self.project_name, action)
    }

    #[must_use]
    pub fn outcome_line(&self) -> Option<&'static str> {
        if self.purpose != Purpose::Epic {
            return None;
        }
        self.outcome.map(|outcome| match outcome {
            CreateOutcome::NothingMade => copy::NOTHING_CREATED,
            CreateOutcome::Unknown => copy::OUTCOME_UNKNOWN,
        })
    }

    pub fn fail(&mut self, error: &JiraError) {
        self.phase = Phase::Failed(copy::answer_text(error));
        self.outcome = Some(outcome_of(error));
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
                let kind = self.field_kind(field);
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
        self.outcome = None;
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
            .filter(|field| field.required && self.field_kind(field) == FieldKind::Locked)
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
        (field.required && self.field_kind(field) == FieldKind::Locked)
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
        self.fail(&JiraError::Status {
            code: 400,
            messages,
            fields: unplaced,
        });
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
        let summary = self.summary.trim().to_owned();
        let mut values: Vec<(String, Value)> = self
            .screen()
            .iter()
            .filter(|field| listed(field))
            .filter_map(|field| {
                let json = self.values.get(&field.field_id)?.json(field)?;
                Some((field.field_id.clone(), json))
            })
            .collect();
        values.extend(
            self.screen()
                .iter()
                .filter(|_| self.purpose != Purpose::Child)
                .filter(|field| field.required && is_epic_name(field))
                .map(|field| (field.field_id.clone(), Value::String(summary.clone()))),
        );
        Some(NewIssue {
            project_key: self.project_key.clone(),
            type_id: kind.id.clone(),
            summary,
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
        let kind = self.field_kind(field);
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
            .filter(|(field, _)| self.locked_epic(field).is_none())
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
        let ticked = self.values.get(id).map(Held::ticked).unwrap_or_default();
        let ids = flipped(ticked, option.to_owned(), String::eq);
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
    pub fn list_field(&self, id: &str) -> Option<ListField<'_>> {
        let (field, kind) = self.field(id)?;
        Some(ListField {
            id: &field.field_id,
            name: &field.name,
            kind,
            assignee: is_assignee(&field.schema),
            required: field.required,
            allowed: &field.allowed_values,
            held: self.held(id),
            clearing: Clearing::Create,
        })
    }

    #[must_use]
    pub fn clearing_text(&self, id: &str) -> Option<&'static str> {
        self.list_field(id).and_then(|field| clearing_label(&field))
    }

    fn read_scope(&self) -> ReadScope {
        ReadScope {
            project: self.project_key.clone(),
            issue: None,
            epic_types: Some(self.epic_types.clone()),
        }
    }

    fn with_list<T>(
        &mut self,
        act: impl FnOnce(&mut OptionList, &ListField<'_>, &ReadScope, &mut u64) -> T,
    ) -> Option<T> {
        let mut list = self.list.take()?;
        let scope = self.read_scope();
        let mut reads = self.list_reads;
        let done = self
            .list_field(&list.field)
            .map(|field| act(&mut list, &field, &scope, &mut reads));
        self.list_reads = reads;
        self.list = Some(list);
        done
    }

    #[must_use]
    pub fn list_rows(&self) -> Vec<ListRow> {
        self.list
            .as_ref()
            .and_then(|list| Some(list.rows(&self.list_field(&list.field)?)))
            .unwrap_or_default()
    }

    #[must_use]
    pub fn ticked_count(&self, id: &str) -> usize {
        self.held(id).map_or(0, |held| match &held.entry {
            Entry::Set(ids) => ids.len(),
            Entry::Many(picks) => picks.len(),
            Entry::Choice(_) | Entry::Text(_) | Entry::One(_) => 0,
        })
    }

    pub fn open_list(&mut self, id: &str) -> Option<PickRead> {
        if self.list.as_ref().is_some_and(|list| list.field == id) {
            return None;
        }
        self.editable(id).filter(|(_, kind)| kind.has_list())?;
        let serial = self.list_reads + 1;
        let (list, read) = OptionList::open(&self.list_field(id)?, &self.read_scope(), serial);
        self.list_reads = serial;
        self.list = Some(list);
        read
    }

    pub fn close_list(&mut self) {
        self.list = None;
    }

    pub fn set_list_search(&mut self, text: &str) -> Option<PickRead> {
        self.with_list(|list, field, scope, reads| list.set_search(field, scope, text, reads))
            .flatten()
    }

    pub fn retry_list(&mut self) -> Option<PickRead> {
        self.with_list(OptionList::retry).flatten()
    }

    pub fn hold_rows(&mut self, serial: u64, answer: Result<PickAnswer, String>) {
        self.with_list(|list, field, _, _| list.hold(field, serial, answer));
    }

    pub fn move_list_highlight(&mut self, down: bool) {
        self.with_list(|list, field, _, _| list.move_highlight(field, down));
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
        let picks: Vec<Pick> = self
            .held(id)
            .map(|held| held.picked().into_iter().cloned().collect())
            .unwrap_or_default();
        let picks = flipped(&picks, pick, |own, other| own.token == other.token);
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
        self.with_list(|list, field, _, _| list.settle_highlight(field, false));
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
            let follow = row.followed().to_owned();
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
            .find(|field| self.field_kind(field) == FieldKind::Sprint)?;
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
            let kind = self.field_kind(field);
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
                            issuetype: None,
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
        && !is_epic_name(field)
}

fn holds_parent(fields: &[CreateField]) -> bool {
    fields.iter().any(|field| field.field_id == PARENT_ID)
}

fn is_epic_name(field: &CreateField) -> bool {
    field.schema.custom.as_deref() == Some(EPIC_NAME_SCHEMA)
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
    use crate::test_rows::{create_field, parent_field, rank_field, sprint_field};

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

    fn epic_dialog(fields: &[CreateField]) -> CreateDialog {
        let kind = IssueType {
            id: "10".to_owned(),
            name: "Epic".to_owned(),
            hierarchy_level: Some(1),
            subtask: false,
        };
        let mut dialog = CreateDialog::for_epic("EPN", "10000", "Names", 1, kind, None);
        let read = dialog.start_fields_read();
        dialog.hold_fields(read, fields);
        dialog.summary = "  Checkout  ".to_owned();
        dialog
    }

    fn typed_kind(id: &str, name: &str) -> IssueType {
        IssueType {
            id: id.to_owned(),
            name: name.to_owned(),
            hierarchy_level: Some(0),
            subtask: false,
        }
    }

    fn child_dialog() -> CreateDialog {
        let child = ChildOf {
            epic: Pick::epic("CASE-5", "Checkout revamp"),
            view: ViewKind::Epics,
        };
        CreateDialog::for_child("CASE", "10000", "Case", 1, child, None)
    }

    fn offering(screens: Vec<(IssueType, Vec<CreateField>)>) -> CreateDialog {
        let mut dialog = child_dialog();
        dialog.offer_screens(screens);
        dialog.summary = "Checkout".to_owned();
        dialog
    }

    fn offered_names(dialog: &CreateDialog) -> Vec<String> {
        dialog
            .offered()
            .iter()
            .map(|kind| kind.name.clone())
            .collect()
    }

    #[test]
    fn a_child_dialog_offers_the_types_whose_screen_holds_parent_and_draws_the_first_one_read() {
        let dialog = offering(vec![
            (
                typed_kind("1", "Bug"),
                vec![create_field("priority", "Priority", false)],
            ),
            (
                typed_kind("2", "Story"),
                vec![
                    create_field("priority", "Priority", false),
                    parent_field(false),
                ],
            ),
            (typed_kind("3", "Task"), vec![parent_field(false)]),
        ]);

        assert_eq!(offered_names(&dialog), ["Story", "Task"]);
        assert_eq!(dialog.chosen.as_deref(), Some("2"));
        assert_eq!(ids(dialog.rows()), ["priority", "parent"]);
        assert_eq!(dialog.fields_read, 1);
        assert_eq!(dialog.heading(), "Case › New child issue");
        assert_eq!(dialog.route(), Route::Create);
        assert_eq!(dialog.none_text(), None);
    }

    #[test]
    fn a_project_with_no_type_holding_parent_says_so_and_offers_no_create() {
        let none = [
            vec![(
                typed_kind("1", "Bug"),
                vec![create_field("priority", "Priority", false)],
            )],
            Vec::new(),
        ];
        for screens in none {
            let dialog = offering(screens);

            assert_eq!(
                dialog.none_text().as_deref(),
                Some("CASE offers no issue type that can be created inside an epic.")
            );
            assert_eq!(dialog.route(), Route::Unavailable);
            assert!(!dialog.loading());
            assert_eq!(dialog.request(), None);
        }
    }

    #[test]
    fn the_epic_of_a_child_dialog_refuses_every_edit_and_is_sent_as_the_parent() {
        let mut dialog = offering(vec![(typed_kind("2", "Story"), vec![parent_field(false)])]);

        dialog.choose_pick("parent", None);
        dialog.choose("parent", Some("CASE-9"));
        dialog.set_text("parent", "CASE-9".to_owned());
        assert!(dialog.open_list("parent").is_none() && dialog.list.is_none());

        let sent = dialog.request().unwrap();
        assert_eq!(
            sent.values,
            [("parent".to_owned(), serde_json::json!({ "key": "CASE-5" }))]
        );
        assert_eq!(
            dialog.sent(&sent).parent.map(|parent| parent.key),
            Some("CASE-5".to_owned())
        );
        let field = parent_field(false);
        assert_eq!(
            dialog.locked_epic(&field).map(|epic| epic.token.as_str()),
            Some("CASE-5")
        );
    }

    #[test]
    fn an_issue_dialog_never_locks_its_parent() {
        let dialog = dialog_with(&[parent_field(false)]);

        assert!(dialog.locked_epic(&parent_field(false)).is_none());
        assert!(dialog.editable("parent").is_some());
    }

    #[test]
    fn the_epic_wins_over_a_parent_default_and_fills_a_required_parent() {
        let defaulted = CreateField {
            has_default_value: true,
            default_value: Some(serde_json::json!({ "key": "CASE-9" })),
            ..parent_field(true)
        };
        let dialog = offering(vec![(typed_kind("2", "Story"), vec![defaulted])]);

        assert_eq!(dialog.press_marks(), Vec::new());
        assert_eq!(dialog.route(), Route::Create);
        assert_eq!(
            dialog.request().unwrap().values,
            [("parent".to_owned(), serde_json::json!({ "key": "CASE-5" }))]
        );
    }

    #[test]
    fn a_child_request_never_holds_epic_name_even_where_the_screen_requires_it() {
        let epic_name = CreateField {
            required: true,
            ..rank_field("customfield_10011", "Epic Name", EPIC_NAME_SCHEMA)
        };
        let dialog = offering(vec![(
            typed_kind("2", "Story"),
            vec![parent_field(false), epic_name],
        )]);

        let sent = dialog.request().unwrap().values;

        assert_eq!(sent.len(), 1, "{sent:?}");
        assert_eq!(sent[0].0, "parent");
    }

    #[test]
    fn dropping_the_chosen_type_picks_the_first_remaining_and_ends_with_none() {
        let mut dialog = offering(vec![
            (typed_kind("2", "Story"), vec![parent_field(false)]),
            (typed_kind("3", "Task"), vec![parent_field(false)]),
        ]);
        let read = dialog.start_fields_read();
        let without = [create_field("priority", "Priority", false)];

        assert!(dialog.loses_parent(read, &without));
        assert!(!dialog.loses_parent(read - 1, &without));
        assert!(!dialog.loses_parent(read, &[parent_field(false)]));
        assert_eq!(dialog.drop_chosen().as_deref(), Some("3"));
        assert_eq!(offered_names(&dialog), ["Task"]);
        assert_eq!(dialog.drop_chosen(), None);
        assert!(dialog.none_text().is_some());
        let issue = dialog_with(&without);
        assert!(!issue.loses_parent(issue.fields_read, &without));
    }

    #[test]
    fn only_a_child_dialog_that_goes_to_the_browser_says_the_issue_is_not_in_the_epic() {
        let stop = CreateField {
            required: true,
            ..create_field("customfield_10005", "Affected service", true)
        };
        let child = offering(vec![(
            typed_kind("1", "Bug"),
            vec![parent_field(false), stop.clone()],
        )]);
        let ready = offering(vec![(typed_kind("2", "Story"), vec![parent_field(false)])]);

        assert_eq!(child.route(), Route::Browser);
        assert_eq!(
            child.browser_note().as_deref(),
            Some("An issue created in the browser is not in CASE-5 yet. Add it with Add existing.")
        );
        assert_eq!(ready.browser_note(), None);
        assert_eq!(dialog_with(&[stop]).browser_note(), None);
    }

    #[test]
    fn epic_name_is_found_by_its_schema_and_sent_as_the_summary_only_when_required() {
        for required in [true, false] {
            let epic_name = CreateField {
                required,
                ..rank_field("customfield_10011", "Nom de l'epic", EPIC_NAME_SCHEMA)
            };
            let namesake = rank_field(
                "customfield_10200",
                "Epic Name",
                "com.atlassian.jira.plugin.system.customfieldtypes:textfield",
            );
            let dialog = epic_dialog(&[epic_name, namesake]);

            assert_eq!(ids(dialog.rows()), ["customfield_10200"]);
            let sent = dialog.request().unwrap().values;
            let expected = ("customfield_10011".to_owned(), Value::from("Checkout"));
            assert_eq!(sent.contains(&expected), required, "{sent:?}");
            assert_eq!(sent.len(), usize::from(required), "{sent:?}");
        }
    }

    #[test]
    fn a_parent_and_a_sprint_are_locked_on_an_epic_and_a_required_one_goes_to_the_browser() {
        for (field, kind) in [
            (parent_field(true), FieldKind::Parent),
            (sprint_field(true), FieldKind::Sprint),
        ] {
            let id = field.field_id.clone();

            let epic = epic_dialog(std::slice::from_ref(&field));
            let issue = dialog_with(std::slice::from_ref(&field));

            assert_eq!(epic.field_kind(&field), FieldKind::Locked, "{id}");
            assert_eq!(epic.route(), Route::Browser, "{id}");
            assert_eq!(issue.field_kind(&field), kind, "{id}");
        }
    }

    #[test]
    fn only_the_epic_dialog_says_whether_anything_was_created() {
        let mut issue = dialog_with(&[]);
        let mut epic = epic_dialog(&[]);

        issue.fail(&JiraError::Unreachable);
        epic.fail(&JiraError::Unreachable);

        assert_eq!(issue.heading(), "Case › New issue");
        assert_eq!(epic.heading(), "Names › New epic");
        assert_eq!(issue.outcome_line(), None);
        assert_eq!(epic.outcome_line(), Some(copy::OUTCOME_UNKNOWN));
        epic.clear_notices();
        assert_eq!(epic.outcome_line(), None);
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
