use jira_api::{AllowedValue, IssueContent, JiraError, format_jira_time};
use serde_json::Value;

use super::navigate::LineShown;
use super::option_list::list_view;
use super::{AppModel, Cmd, PickOwner, Place};
use crate::copy::{self, Messages, OtherFields};
use crate::snapshot::{Intent, LineKind, ListView, PropertyControl, ValueStyle};
use crate::state::content_edit::SaveKey;
use crate::state::detail_pane::{Loaded, PARENT_ID, Pane, ReadState};
use crate::state::field_kind::{FieldKind, is_assignee};
use crate::state::field_value::Held;
use crate::state::in_flight::Sent;
use crate::state::issue_list::{RowPatch, RowValue};
use crate::state::option_list::{Clearing, ListField, OptionList, ReadScope};
use crate::state::pick_list::{PickAnswer, PickRead};
use crate::state::properties::{Entry, Lead, Reading, shown_sprint};
use crate::state::property_edit::{
    Change, PaneControl, PropertyInput, PropertySave, Typed, change_of, choices_of, choose,
    editable, held_of, input_text, judge_input, readable,
};

struct PropertyField {
    id: String,
    name: String,
    kind: FieldKind,
    assignee: bool,
    required: bool,
    choices: Vec<AllowedValue>,
    value: Value,
    held: Held,
}

impl PropertyField {
    fn list_field(&self) -> ListField<'_> {
        ListField {
            id: &self.id,
            name: &self.name,
            kind: self.kind,
            assignee: self.assignee,
            required: self.required,
            defaulted: false,
            allowed: &self.choices,
            held: Some(&self.held),
            clearing: Clearing::Edit,
        }
    }
}

fn pane_entry<'a>(pane: &'a Pane, id: &str) -> Option<&'a Entry> {
    let ReadState::Done(loaded) = &pane.read else {
        return None;
    };
    loaded.screen.entry(id).map(|(_, entry)| entry)
}

fn active_mark(kind: FieldKind, value: &Value) -> Option<String> {
    (kind == FieldKind::Sprint && shown_sprint(value).is_some_and(|sprint| sprint.active))
        .then(|| copy::ACTIVE_MARK.to_owned())
}

fn label_of(lead: Option<Lead>, entry: &Entry) -> &str {
    match lead {
        Some(lead) => lead.label(),
        None => &entry.name,
    }
}

impl AppModel {
    fn property_field(&self, pane: &Pane, id: &str) -> Option<PropertyField> {
        let ReadState::Done(loaded) = &pane.read else {
            return None;
        };
        let (lead, entry) = loaded.screen.entry(id)?;
        let field = loaded.edit_field(id);
        if !editable(entry, field) {
            return None;
        }
        let field = field?;
        let value = self
            .property_saves
            .get(&SaveKey::new(&pane.key, id))
            .map_or(&entry.value, |save| &save.pending)
            .clone();
        let choices = choices_of(entry.kind, &value, &field.allowed_values);
        let held = held_of(entry.kind, &value, &choices);
        Some(PropertyField {
            id: id.to_owned(),
            name: label_of(lead, entry).to_owned(),
            kind: entry.kind,
            assignee: is_assignee(&entry.schema),
            required: field.required,
            choices,
            value,
            held,
        })
    }

    fn property_scope(&self, key: &str) -> ReadScope {
        let project = self.current.clone().unwrap_or_default();
        let epic_types = self
            .memories
            .get(&project)
            .and_then(|memory| memory.epic_types.clone());
        ReadScope {
            project,
            issue: Some(key.to_owned()),
            epic_types,
        }
    }

    pub(super) fn shown_pane(&self) -> Option<&Pane> {
        self.pane.as_ref().filter(|_| self.place == Place::Main)
    }

    pub(super) fn pane_read(&self, read: Option<PickRead>) -> Vec<Cmd> {
        let Some(pane) = self.shown_pane() else {
            return Vec::new();
        };
        read.map(|read| Cmd::LoadPicks {
            epoch: self.epoch,
            owner: PickOwner::Pane(pane.generation),
            read,
        })
        .into_iter()
        .collect()
    }

    pub(super) fn property_intent(&mut self, intent: Intent) -> Vec<Cmd> {
        match intent {
            Intent::OpenProperty { key, field } => return self.open_property(&key, &field),
            Intent::OpenLead { lead } => return self.open_lead(lead),
            intent @ (Intent::SetPropertySearch { .. }
            | Intent::MovePropertyHighlight { .. }
            | Intent::ChoosePropertyHighlight
            | Intent::ChoosePropertyRow { .. }
            | Intent::RetryPropertyList)
                if self.sprint_picker_open() =>
            {
                return self.sprint_intent(intent);
            }
            Intent::SetPropertySearch { text } => return self.set_property_search(&text),
            Intent::MovePropertyHighlight { down } => self.move_property_highlight(down),
            Intent::ChoosePropertyHighlight => return self.choose_property_highlight(),
            Intent::ChoosePropertyRow { token } => return self.choose_property_row(&token),
            Intent::RetryPropertyList => return self.retry_property_list(),
            Intent::ClosePropertyControl => self.close_property_control(),
            Intent::SetPropertyText { key, field } => self.set_property_text(&key, &field),
            Intent::SubmitProperty { key, field, text } => {
                return self.submit_property(&key, &field, &text);
            }
            Intent::CancelProperty { key, field } => self.cancel_property(&key, &field),
            _ => {}
        }
        Vec::new()
    }

    fn open_property(&mut self, key: &str, id: &str) -> Vec<Cmd> {
        if self.property_saves.contains(&SaveKey::new(key, id)) {
            return Vec::new();
        }
        let Some(pane) = self.shown_pane().filter(|pane| pane.key == key) else {
            return Vec::new();
        };
        if pane
            .control
            .as_ref()
            .is_some_and(|control| control.field() == id)
        {
            return Vec::new();
        }
        if pane_entry(pane, id).is_some_and(|entry| entry.kind == FieldKind::Sprint) {
            return if pane.is_epic() {
                Vec::new()
            } else {
                self.open_sprint(key, id)
            };
        }
        let Some(field) = self.property_field(pane, id) else {
            return Vec::new();
        };
        self.control_serial += 1;
        let (control, read) = if field.kind.is_text() {
            let input = PropertyInput {
                field: id.to_owned(),
                revision: self.control_serial,
                message: None,
            };
            (PaneControl::Input(input), None)
        } else {
            let scope = self.property_scope(key);
            let (list, read) = OptionList::open(&field.list_field(), &scope, self.control_serial);
            (PaneControl::List(list), read)
        };
        if let Some(pane) = self.pane_on(key) {
            pane.reread_props.remove(id);
        }
        self.hold_control(key, control);
        self.pane_read(read)
    }

    pub(super) fn hold_control(&mut self, key: &str, control: PaneControl) {
        if let Some(epic) = self.epic_pane.as_mut() {
            epic.picker = None;
        }
        if let Some(pane) = self.pane_on(key) {
            pane.retitle.edit = None;
            pane.editor = None;
            pane.control = Some(control);
        }
    }

    pub(super) fn open_lead(&mut self, lead: Lead) -> Vec<Cmd> {
        let Some(pane) = self.shown_pane() else {
            return Vec::new();
        };
        let ReadState::Done(loaded) = &pane.read else {
            return Vec::new();
        };
        let Some((_, entry)) = loaded.screen.leading.iter().find(|(own, _)| *own == lead) else {
            return Vec::new();
        };
        let (key, id) = (pane.key.clone(), entry.id.clone());
        self.open_property(&key, &id)
    }

    fn open_list_of_pane(&self) -> Option<(&Pane, &OptionList, PropertyField)> {
        let pane = self.shown_pane()?;
        let Some(PaneControl::List(list)) = &pane.control else {
            return None;
        };
        let field = self.property_field(pane, &list.field)?;
        Some((pane, list, field))
    }

    fn with_property_list(
        &mut self,
        change: impl FnOnce(&mut OptionList, &ListField<'_>, &ReadScope, &mut u64) -> Option<PickRead>,
    ) -> Vec<Cmd> {
        let Some((pane, list, field)) = self.open_list_of_pane() else {
            return Vec::new();
        };
        let scope = self.property_scope(&pane.key);
        let mut list = list.clone();
        let read = change(
            &mut list,
            &field.list_field(),
            &scope,
            &mut self.control_serial,
        );
        if let Some(pane) = self.pane.as_mut() {
            pane.control = Some(PaneControl::List(list));
        }
        self.pane_read(read)
    }

    fn set_property_search(&mut self, text: &str) -> Vec<Cmd> {
        self.with_property_list(|list, field, scope, serial| {
            list.set_search(field, scope, text, serial)
        })
    }

    fn retry_property_list(&mut self) -> Vec<Cmd> {
        self.with_property_list(OptionList::retry)
    }

    fn move_property_highlight(&mut self, down: bool) {
        self.with_property_list(|list, field, _, _| {
            list.move_highlight(field, down);
            None
        });
    }

    pub(super) fn hold_property_rows(
        &mut self,
        epoch: u64,
        generation: u64,
        serial: u64,
        answer: Result<PickAnswer, String>,
    ) {
        if self.live_pane(epoch, generation).is_none() {
            return;
        }
        if self.sprint_picker_open() {
            self.hold_sprints(serial, answer);
            return;
        }
        self.with_property_list(|list, field, _, _| {
            list.hold(field, serial, answer);
            None
        });
    }

    fn choose_property_highlight(&mut self) -> Vec<Cmd> {
        let token = self
            .open_list_of_pane()
            .and_then(|(_, list, _)| list.highlight.clone());
        token.map_or_else(Vec::new, |token| self.choose_property_row(&token))
    }

    fn choose_property_row(&mut self, token: &str) -> Vec<Cmd> {
        let Some((pane, list, field)) = self.open_list_of_pane() else {
            return Vec::new();
        };
        if self
            .property_saves
            .contains(&SaveKey::new(&pane.key, &field.id))
        {
            return Vec::new();
        }
        let rows = list.rows(&field.list_field());
        let Some(row) = rows.iter().find(|row| row.token == token) else {
            return Vec::new();
        };
        let Some(change) = choose(&field.id, &field.held, row, field.required, &field.choices)
        else {
            return Vec::new();
        };
        let picked = row.pick.as_ref().map(|pick| pick.token.as_str());
        let unchanged = field.kind == FieldKind::Parent
            && field.held.picked().first().map(|pick| pick.token.as_str()) == picked
            && !self.parent_write_unread(&pane.key);
        let key = pane.key.clone();
        let follow = row.followed().to_owned();
        if let Some(pane) = self.pane.as_mut() {
            match &mut pane.control {
                Some(PaneControl::List(list)) if field.kind.multiple() => {
                    list.highlight = Some(follow);
                }
                Some(PaneControl::List(_) | PaneControl::Input(_) | PaneControl::Sprint(_))
                | None => pane.control = None,
            }
        }
        if unchanged {
            return Vec::new();
        }
        self.begin_property_save(&key, field, change)
    }

    fn begin_property_save(&mut self, key: &str, field: PropertyField, change: Change) -> Vec<Cmd> {
        let save = PropertySave {
            id: self.next_generation(),
            name: field.name,
            kind: field.kind,
            pending: change.pending,
            confirmed_at: None,
        };
        self.begin_save(key, &field.id, save);
        vec![Cmd::SaveProperty {
            epoch: self.epoch,
            key: key.to_owned(),
            field: field.id,
            edit: change.edit,
        }]
    }

    pub(super) fn begin_save(&mut self, key: &str, id: &str, save: PropertySave) {
        self.start_save(key, id, save);
    }

    pub(super) fn start_save(&mut self, key: &str, id: &str, save: PropertySave) {
        self.restart_save(key, id);
        if let Some(pane) = self.pane_on(key) {
            pane.reread_props.remove(id);
        }
        self.property_saves.begin(SaveKey::new(key, id), save);
    }

    fn input_of(&mut self, key: &str, id: &str) -> Option<&mut PropertyInput> {
        match &mut self.pane_on(key)?.control {
            Some(PaneControl::Input(input)) if input.field == id => Some(input),
            Some(PaneControl::List(_) | PaneControl::Input(_) | PaneControl::Sprint(_)) | None => {
                None
            }
        }
    }

    fn set_property_text(&mut self, key: &str, id: &str) {
        if let Some(input) = self.input_of(key, id) {
            input.message = None;
        }
    }

    fn submit_property(&mut self, key: &str, id: &str, text: &str) -> Vec<Cmd> {
        if self.input_of(key, id).is_none() {
            return Vec::new();
        }
        let Some(field) = self
            .shown_pane()
            .and_then(|pane| self.property_field(pane, id))
        else {
            return Vec::new();
        };
        let typed = judge_input(field.kind, text, &field.value, field.required, &field.name);
        if let Typed::Invalid(message) = typed {
            if let Some(input) = self.input_of(key, id) {
                input.message = Some(message);
            }
            return Vec::new();
        }
        self.close_property_control();
        let Typed::Send(after) = typed else {
            return Vec::new();
        };
        let change = change_of(id, &after, &[]);
        self.begin_property_save(key, field, change)
    }

    fn cancel_property(&mut self, key: &str, id: &str) {
        if self.input_of(key, id).is_some() {
            self.close_property_control();
        }
    }

    pub(super) fn close_property_control(&mut self) {
        if let Some(pane) = self.pane.as_mut() {
            pane.control = None;
        }
    }

    pub(super) fn settle_property_list(&mut self) {
        self.with_property_list(|list, field, _, _| {
            list.settle_highlight(field, false);
            None
        });
    }

    pub(super) fn property_sent(
        &mut self,
        epoch: u64,
        at: &SaveKey,
        result: Result<(), JiraError>,
    ) -> Vec<Cmd> {
        if !self.in_main(epoch) {
            return Vec::new();
        }
        let (save, error) = match self.property_saves.sent(at, result, self.now) {
            Sent::Confirmed => return self.read_property(at),
            Sent::Refused(save, error) => (save, error),
            Sent::Gone => return Vec::new(),
        };
        self.save_refused(at, &save.name, &error, LineShown::WhereLeft);
        let Some(reason) = copy::failure_reason(&at.field, &error, OtherFields::Joined) else {
            return Vec::new();
        };
        let text = copy::content_not_saved(&at.issue, &save.name, &reason);
        self.save_failed(&at.issue, text)
    }

    pub(super) fn move_answered(
        &mut self,
        at: &SaveKey,
        result: Result<(), JiraError>,
    ) -> Vec<Cmd> {
        match self.property_saves.sent(at, result, self.now) {
            Sent::Confirmed => self.read_property(at),
            Sent::Refused(save, error) => {
                self.save_refused(at, &save.name, &error, LineShown::OnOpenPane);
                Vec::new()
            }
            Sent::Gone => Vec::new(),
        }
    }

    fn read_property(&self, at: &SaveKey) -> Vec<Cmd> {
        self.property_saves
            .get(at)
            .map(|save| Cmd::ReadProperty {
                epoch: self.epoch,
                key: at.issue.clone(),
                field: at.field.clone(),
                save: save.id,
            })
            .into_iter()
            .collect()
    }

    fn save_refused(&mut self, at: &SaveKey, name: &str, error: &JiraError, shown: LineShown) {
        self.settle_property_list();
        self.refused_save(&at.issue, &at.field, name, error, Messages::All, shown);
        self.settle_left(&at.issue);
    }

    pub(super) fn property_read(
        &mut self,
        epoch: u64,
        at: &SaveKey,
        asked: u64,
        result: Result<IssueContent, JiraError>,
    ) -> Vec<Cmd> {
        if !self.in_main(epoch)
            || self
                .property_saves
                .get(at)
                .is_none_or(|save| save.id != asked)
        {
            return Vec::new();
        }
        let (key, id) = (at.issue.as_str(), at.field.as_str());
        let Some(save) = self.property_saves.end(at) else {
            return Vec::new();
        };
        let read = result
            .ok()
            .map(|mut read| read.fields.remove(id).unwrap_or(Value::Null))
            .filter(|value| readable(save.kind, value));
        let confirmed = read.is_some();
        let value = read.unwrap_or(save.pending);
        let updated = save.confirmed_at.unwrap_or(self.now);
        let values: Vec<RowValue> = RowValue::of(id, &value).into_iter().collect();
        let parent_written = values.iter().find_map(|value| match value {
            RowValue::Parent(parent) if confirmed => Some(parent.clone()),
            _ => None,
        });
        let patch = RowPatch {
            updated: Some(format_jira_time(updated)),
            values,
            ..RowPatch::default()
        };
        self.keep(key, patch);
        self.settle_pane_value(key, id, value, confirmed);
        self.settle_property_list();
        self.settle_left(key);
        let mut cmds = self.write_confirmed(key, id, updated);
        if let Some(parent) = parent_written {
            cmds.extend(self.parent_written(key, parent.as_ref()));
        }
        cmds.extend(self.reread_epics_after(key, id));
        cmds
    }

    pub(super) fn settle_pane_value(&mut self, key: &str, id: &str, value: Value, confirmed: bool) {
        if id == PARENT_ID {
            self.note_parent_write(key, confirmed);
        }
        if let Some(pane) = self.pane_on(key) {
            match &mut pane.read {
                ReadState::Done(loaded) => loaded.set_value(id, value),
                ReadState::Loading | ReadState::Failed(_) => {
                    pane.ended_props.insert(id.to_owned(), value);
                }
            }
            if !confirmed {
                pane.reread_props.insert(id.to_owned());
            }
        }
    }

    pub(super) fn property_saving(&self, key: &str) -> bool {
        self.property_saves.iter().any(|(at, _)| at.issue == key)
    }

    pub(super) fn issue_saving(&self, key: &str) -> bool {
        self.changes.contains(key) || self.title_saves.contains(key) || self.property_saving(key)
    }

    pub(super) fn property_in_sight(&self, pane: &Pane, id: &str) -> bool {
        pane.control
            .as_ref()
            .is_some_and(|control| control.field() == id)
            || self.property_saves.contains(&SaveKey::new(&pane.key, id))
    }

    fn property_control(&self, pane: &Pane, loaded: &Loaded, entry: &Entry) -> PropertyControl {
        if self
            .property_saves
            .contains(&SaveKey::new(&pane.key, &entry.id))
        {
            return PropertyControl::Saving;
        }
        if let Some(PaneControl::Input(input)) = &pane.control
            && input.field == entry.id
        {
            return PropertyControl::Open {
                revision: input.revision,
                text: input_text(&entry.value),
                kind: LineKind::of(entry.kind),
                message: input.message.clone(),
            };
        }
        if entry.kind == FieldKind::Sprint {
            return if loaded.is_epic() {
                PropertyControl::None
            } else {
                self.sprint_control(pane, loaded, entry)
            };
        }
        if !editable(entry, loaded.edit_field(&entry.id)) {
            PropertyControl::None
        } else if entry.kind.is_text() {
            PropertyControl::Input
        } else {
            PropertyControl::Pick
        }
    }

    pub(super) fn property_row(
        &self,
        pane: &Pane,
        loaded: &Loaded,
        lead: Option<Lead>,
        entry: &Entry,
    ) -> crate::snapshot::PropertyRow {
        let moving = self
            .backlog_moves
            .get(&pane.key)
            .filter(|_| entry.kind == FieldKind::Sprint)
            .map(|moving| moving.to.sprint_value());
        let pending = moving.as_ref().or_else(|| {
            self.property_saves
                .get(&SaveKey::new(&pane.key, &entry.id))
                .map(|save| &save.pending)
        });
        let value = pending.unwrap_or(&entry.value);
        let reading = match pending {
            Some(pending) => Entry {
                value: pending.clone(),
                ..entry.clone()
            }
            .reading(self.now, &self.zone),
            None => entry.reading(self.now, &self.zone),
        };
        let empty = reading.is_none();
        let style = match entry.kind {
            FieldKind::Person => ValueStyle::Person { empty },
            FieldKind::Parent if !empty => ValueStyle::Chip,
            FieldKind::Priority
            | FieldKind::Select
            | FieldKind::MultiSelect
            | FieldKind::Radio
            | FieldKind::Checkbox
            | FieldKind::Number
            | FieldKind::Date
            | FieldKind::Text
            | FieldKind::Url
            | FieldKind::Paragraph
            | FieldKind::People
            | FieldKind::Labels
            | FieldKind::Components
            | FieldKind::Versions
            | FieldKind::Parent
            | FieldKind::Sprint
            | FieldKind::Locked => {
                if empty {
                    ValueStyle::Muted
                } else {
                    ValueStyle::Plain
                }
            }
        };
        let empty_text = lead.map_or(copy::NONE, Lead::empty_text);
        crate::snapshot::PropertyRow {
            id: entry.id.clone(),
            name: label_of(lead, entry).to_owned(),
            value: reading.unwrap_or_else(|| Reading::Text(empty_text.to_owned())),
            leading: lead.is_some(),
            locked: entry.locked() || (loaded.is_epic() && entry.kind == FieldKind::Sprint),
            control: self.property_control(pane, loaded, entry),
            style,
            note: pane
                .reread_props
                .contains(&entry.id)
                .then(|| copy::REREAD.to_owned()),
            mark: active_mark(entry.kind, value),
        }
    }

    pub(super) fn property_list(&self, pane: &Pane) -> Option<Box<ListView>> {
        let list = match &pane.control {
            Some(PaneControl::List(list)) => list,
            Some(PaneControl::Sprint(picker)) => {
                return self.sprint_list_view(pane, picker).map(Box::new);
            }
            Some(PaneControl::Input(_)) | None => return None,
        };
        let field = self.property_field(pane, &list.field)?;
        Some(Box::new(list_view(list, &field.list_field(), None)))
    }
}
