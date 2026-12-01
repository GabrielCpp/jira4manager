use super::backlog_move::MoveStart;
use super::option_list::{row_views, show_state, single_view};
use super::{AppModel, Cmd};
use crate::copy;
use crate::snapshot::{Intent, ListView, PropertyControl, SectionKey};
use crate::state::content::SaveKey;
use crate::state::detail::{Loaded, Pane, ReadState};
use crate::state::field_kind::FieldKind;
use crate::state::option_list::ListState;
use crate::state::pick_list::{PickAnswer, PickRead};
use crate::state::properties::{Entry, shown_sprint};
use crate::state::property_edit::{PaneControl, PropertySave, movable};
use crate::state::sprint_picker::{Choice, PickerContext, SprintPicker};

const SPRINT_NAME: &str = "Sprint";
const DONE_CATEGORY: &str = "done";

struct SprintField {
    required: bool,
    current: SectionKey,
    former: String,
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

    fn without_destination(&self, entry: &Entry) -> bool {
        if shown_sprint(&entry.value).is_some() {
            return false;
        }
        let kept = self.current.as_ref().and_then(|project| {
            let board = self.move_board(project)?;
            self.board_memories.get(project)?.backlog(board)
        });
        kept.is_some_and(|kept| !kept.sections().is_empty() && kept.heads().is_empty())
    }

    fn offers_move(&self, pane: &Pane, loaded: &Loaded, entry: &Entry) -> bool {
        !pane.sprint_fixed
            && self.movable_here(pane, loaded, entry)
            && !self.without_destination(entry)
    }

    fn sprint_field(&self, pane: &Pane, id: &str) -> Option<SprintField> {
        let ReadState::Done(loaded) = &pane.read else {
            return None;
        };
        let (_, entry) = loaded.screen.entry(id)?;
        if self.backlog_moves.contains(&pane.key) || !self.offers_move(pane, loaded, entry) {
            return None;
        }
        let required = loaded.edit_field(id)?.required;
        let (current, former) = shown_sprint(&entry.value).map_or_else(
            || (SectionKey::Backlog, copy::BACKLOG.to_owned()),
            |sprint| (SectionKey::Sprint(sprint.id), sprint.name.to_owned()),
        );
        Some(SprintField {
            required,
            current,
            former,
        })
    }

    fn picker_context(&self, field: &SprintField) -> PickerContext {
        PickerContext {
            backlog: !field.required,
            current: field.current,
            now: self.now,
        }
    }

    pub(super) fn open_sprint(&mut self, key: &str, id: &str) -> Vec<Cmd> {
        let Some(pane) = self.shown_pane() else {
            return Vec::new();
        };
        if self.sprint_field(pane, id).is_none() {
            return Vec::new();
        }
        let project = self.current.clone().unwrap_or_default();
        let serial = self.control_serial + 1;
        let (picker, read) = SprintPicker::open(id, &project, serial);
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
        change: impl FnOnce(&mut SprintPicker, PickerContext, &mut u64) -> Option<PickRead>,
    ) -> Vec<Cmd> {
        let Some((_, picker, field)) = self.open_picker() else {
            return Vec::new();
        };
        let mut picker = picker.clone();
        let mut serial = self.control_serial;
        let read = change(&mut picker, self.picker_context(&field), &mut serial);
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
        let empty = self.open_picker().is_some_and(|(_, picker, field)| {
            picker.state(self.picker_context(&field)) == ListState::Empty
        });
        if empty {
            self.close_property_control();
            if let Some(pane) = self.pane.as_mut() {
                pane.sprint_fixed = true;
            }
        }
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
            || picker.enter(context),
            |token| picker.choose(token, context),
        );
        let Choice::Move(destination) = choice else {
            return Vec::new();
        };
        let (key, id) = (pane.key.clone(), picker.field.clone());
        self.close_property_control();
        let save = PropertySave {
            id: self.next_generation(),
            name: SPRINT_NAME.to_owned(),
            kind: FieldKind::Sprint,
            pending: destination.sprint_value(),
            confirmed_at: None,
        };
        self.begin_save(&key, &id, save);
        self.start_move(
            &key,
            MoveStart {
                to: destination,
                from: field.current,
                former: field.former,
                field: Some(id),
            },
        )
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
        if self.backlog_moves.contains(&pane.key)
            || self
                .property_saves
                .contains(&SaveKey::new(&pane.key, &entry.id))
        {
            PropertyControl::Saving
        } else if self.offers_move(pane, loaded, entry) {
            PropertyControl::Pick
        } else {
            PropertyControl::None
        }
    }

    pub(super) fn sprint_list_view(&self, pane: &Pane, picker: &SprintPicker) -> Option<ListView> {
        let field = self.sprint_field(pane, &picker.field)?;
        let context = self.picker_context(&field);
        let rows = row_views(picker.rows(context), picker.highlight.as_deref(), |_| false);
        let mut view = single_view(&picker.field, SPRINT_NAME, rows);
        show_state(&mut view, picker.state(context), copy::NO_SPRINTS);
        Some(view)
    }
}
