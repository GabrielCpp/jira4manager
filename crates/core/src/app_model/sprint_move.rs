use serde_json::{Value, json};

use super::{AppModel, Cmd};
use crate::copy;
use crate::snapshot::{Intent, ListRowView, ListView, PropertyControl};
use crate::state::content::SaveKey;
use crate::state::detail::{Loaded, Pane, ReadState};
use crate::state::field_kind::FieldKind;
use crate::state::option_list::{ListState, NONE_TOKEN};
use crate::state::pick_list::{PickAnswer, PickRead};
use crate::state::properties::{Entry, shown_sprint};
use crate::state::property_edit::{PaneControl, PropertySave, movable};
use crate::state::sprint_picker::{Choice, PickerContext, SprintPicker};

const SPRINT_NAME: &str = "Sprint";
const DONE_CATEGORY: &str = "done";

struct SprintField {
    required: bool,
    ticked: Option<String>,
}

impl AppModel {
    fn shown_done(&self, pane: &Pane) -> bool {
        let status = self
            .changes
            .get(&pane.key)
            .map_or(&pane.status, |change| &change.chosen);
        status
            .status_category
            .as_ref()
            .is_some_and(|category| category.key == DONE_CATEGORY)
    }

    fn movable_here(&self, pane: &Pane, loaded: &Loaded, entry: &Entry) -> bool {
        movable(entry, loaded.edit_field(&entry.id), self.shown_done(pane))
    }

    fn sprint_field(&self, pane: &Pane, id: &str) -> Option<SprintField> {
        let ReadState::Done(loaded) = &pane.read else {
            return None;
        };
        let (_, entry) = loaded.screen.entry(id)?;
        if !self.movable_here(pane, loaded, entry) {
            return None;
        }
        let required = loaded.edit_field(id)?.required;
        let ticked = match shown_sprint(&entry.value) {
            Some(sprint) => Some(sprint.id.to_string()),
            None => (!required).then(|| NONE_TOKEN.to_owned()),
        };
        Some(SprintField { required, ticked })
    }

    fn picker_context<'a>(&'a self, field: &'a SprintField) -> PickerContext<'a> {
        PickerContext {
            backlog: !field.required,
            ticked: field.ticked.as_deref(),
            now: self.now,
            zone: &self.zone,
        }
    }

    pub(super) fn open_sprint(&mut self, key: &str, id: &str) -> Vec<Cmd> {
        let Some(pane) = self.shown_pane() else {
            return Vec::new();
        };
        let Some(field) = self.sprint_field(pane, id) else {
            return Vec::new();
        };
        let project = self.current.clone().unwrap_or_default();
        let serial = self.control_serial + 1;
        let (picker, read) = SprintPicker::open(id, &project, &self.picker_context(&field), serial);
        self.control_serial = serial;
        self.hold_control(key, PaneControl::Sprint(picker));
        self.pane_read(Some(read))
    }

    fn open_picker(&self) -> Option<(&Pane, &SprintPicker, SprintField)> {
        let pane = self.shown_pane()?;
        let Some(PaneControl::Sprint(picker)) = &pane.control else {
            return None;
        };
        let field = self.sprint_field(pane, &picker.field)?;
        Some((pane, picker, field))
    }

    pub(super) fn sprint_picker_open(&self) -> bool {
        self.open_picker().is_some()
    }

    fn with_picker(
        &mut self,
        change: impl FnOnce(&mut SprintPicker, &PickerContext<'_>, &mut u64) -> Option<PickRead>,
    ) -> Vec<Cmd> {
        let Some((_, picker, field)) = self.open_picker() else {
            return Vec::new();
        };
        let mut picker = picker.clone();
        let mut serial = self.control_serial;
        let read = change(&mut picker, &self.picker_context(&field), &mut serial);
        self.control_serial = serial;
        if let Some(pane) = self.pane.as_mut() {
            pane.control = Some(PaneControl::Sprint(picker));
        }
        self.pane_read(read)
    }

    pub(super) fn hold_sprints(&mut self, serial: u64, answer: Result<PickAnswer, String>) {
        self.with_picker(|picker, context, _| {
            picker.hold(serial, answer, context);
            None
        });
    }

    pub(super) fn sprint_intent(&mut self, intent: Intent) -> Vec<Cmd> {
        match intent {
            Intent::SetPropertySearch { text } => self.with_picker(|picker, context, _| {
                picker.set_search(&text, context);
                None
            }),
            Intent::MovePropertyHighlight { down } => self.with_picker(|picker, context, _| {
                picker.move_highlight(context, down);
                None
            }),
            Intent::RetryPropertyList => {
                let project = self.current.clone().unwrap_or_default();
                self.with_picker(|picker, context, serial| picker.retry(&project, context, serial))
            }
            Intent::ChoosePropertyHighlight => self.choose_sprint(None),
            Intent::ChoosePropertyRow { token } => self.choose_sprint(Some(&token)),
            _ => Vec::new(),
        }
    }

    fn choose_sprint(&mut self, token: Option<&str>) -> Vec<Cmd> {
        let Some((pane, picker, field)) = self.open_picker() else {
            return Vec::new();
        };
        let context = self.picker_context(&field);
        let choice = token.map_or_else(
            || picker.enter(&context),
            |token| picker.choose(token, &context),
        );
        let (key, id) = (pane.key.clone(), picker.field.clone());
        let (pending, confirmation, to) = match choice {
            Choice::Nothing => return Vec::new(),
            Choice::Close => {
                self.close_property_control();
                return Vec::new();
            }
            Choice::Move(Some(sprint)) => (
                json!([{"id": sprint.id, "name": sprint.name, "state": sprint.state}]),
                copy::moved_to(&key, &sprint.name),
                Some(sprint.id),
            ),
            Choice::Move(None) => (Value::Null, copy::moved_to_backlog(&key), None),
        };
        self.close_property_control();
        let save = PropertySave {
            name: SPRINT_NAME.to_owned(),
            kind: FieldKind::Sprint,
            pending,
            confirmed_at: None,
            confirmation: Some(confirmation),
        };
        self.begin_save(&key, &id, save);
        vec![Cmd::MoveIssue {
            epoch: self.epoch,
            key,
            field: id,
            to,
        }]
    }

    pub(super) fn close_unoffered_sprint_picker(&mut self) {
        let stored = self
            .pane
            .as_ref()
            .is_some_and(|pane| matches!(pane.control, Some(PaneControl::Sprint(_))));
        if stored && !self.sprint_picker_open() {
            self.close_property_control();
        }
    }

    pub(super) fn sprint_control(
        &self,
        pane: &Pane,
        loaded: &Loaded,
        entry: &Entry,
    ) -> PropertyControl {
        if self
            .property_saves
            .contains(&SaveKey::new(&pane.key, &entry.id))
        {
            PropertyControl::Saving
        } else if self.movable_here(pane, loaded, entry) {
            PropertyControl::Pick
        } else {
            PropertyControl::None
        }
    }

    pub(super) fn sprint_list_view(&self, pane: &Pane, picker: &SprintPicker) -> Option<ListView> {
        let field = self.sprint_field(pane, &picker.field)?;
        let context = self.picker_context(&field);
        let rows = picker
            .rows(&context)
            .into_iter()
            .map(|row| ListRowView {
                chosen: context.ticked == Some(row.token.as_str()),
                highlighted: picker.highlight.as_deref() == Some(row.token.as_str()),
                token: row.token,
                label: row.label,
                detail: row.detail,
            })
            .collect();
        let mut view = ListView {
            field: picker.field.clone(),
            name: SPRINT_NAME.to_owned(),
            multi: false,
            radio: false,
            search_label: copy::list_search_label(SPRINT_NAME),
            rows,
            nothing: None,
            loading: false,
            error: None,
            spaces: None,
            footer: None,
            hint: copy::ENTER_CHOOSES.to_owned(),
        };
        match picker.state(&context) {
            ListState::Loading => view.loading = true,
            ListState::Failed(text) => view.error = Some(text),
            ListState::Empty => view.nothing = Some(copy::NO_SPRINTS.to_owned()),
            ListState::NoMatches => view.nothing = Some(copy::NO_MATCHES.to_owned()),
            ListState::NoBoard => view.nothing = Some(copy::NO_SCRUM_BOARD.to_owned()),
            ListState::Rows | ListState::Hint | ListState::Spaces => {}
        }
        Some(view)
    }
}
