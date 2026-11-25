use super::{AppModel, content};
use crate::copy;
use crate::snapshot::{EmptyLine, PropertiesView, PropertyControl, PropertyRow, ValueStyle};
use crate::state::content::ContentSave;
use crate::state::detail::{Loaded, Pane, ReadState};
use crate::state::properties::Reading;

impl AppModel {
    pub(super) fn counts_an_empty_field(
        &self,
        empty_while_saving: fn(&ContentSave) -> bool,
    ) -> bool {
        let Some(pane) = self.pane.as_ref() else {
            return false;
        };
        let ReadState::Done(loaded) = &pane.read else {
            return false;
        };
        let counted = content::counted(&self.content_saves, &pane.key, empty_while_saving);
        loaded
            .screen
            .split(self.now, &self.zone, counted)
            .empty_count
            > 0
    }

    pub(super) fn properties_view(&self, pane: &Pane, loaded: &Loaded) -> PropertiesView {
        let mut rows = vec![PropertyRow {
            id: "status".to_owned(),
            name: copy::STATUS_LABEL.to_owned(),
            value: Reading::Text(self.shown_status(&pane.key, &pane.status)),
            leading: true,
            locked: false,
            control: PropertyControl::None,
            style: ValueStyle::Plain,
            note: None,
            mark: None,
        }];
        let screen = &loaded.screen;
        for (lead, entry) in &screen.leading {
            rows.push(self.property_row(pane, loaded, Some(*lead), entry));
        }
        let counted =
            content::counted(&self.content_saves, &pane.key, ContentSave::counts_as_empty);
        let split = screen.split(self.now, &self.zone, counted);
        let count = split.empty_count;
        let empty = split
            .empty
            .into_iter()
            .filter(|entry| pane.reveal || self.property_in_sight(pane, &entry.id));
        for entry in split
            .filled
            .into_iter()
            .map(|(entry, _)| entry)
            .chain(empty)
        {
            rows.push(self.property_row(pane, loaded, None, entry));
        }
        let line = (count > 0).then(|| EmptyLine {
            text: if pane.reveal {
                copy::HIDE_EMPTY_FIELDS.to_owned()
            } else {
                copy::empty_field_count(count)
            },
            revealed: pane.reveal,
        });
        PropertiesView {
            rows,
            line,
            list: self.property_list(pane),
        }
    }
}
