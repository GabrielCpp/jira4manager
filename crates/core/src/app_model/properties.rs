use super::{AppModel, content};
use crate::copy;
use crate::snapshot::{EmptyLine, PropertiesView, PropertyRow};
use crate::state::content::ContentSave;
use crate::state::detail::{Pane, ReadState};
use crate::state::properties::{Entry, Reading, Screen};

fn row(entry: &Entry, name: &str, leading: bool, reading: Option<Reading>) -> PropertyRow {
    PropertyRow {
        id: entry.id.clone(),
        name: name.to_owned(),
        value: reading.unwrap_or_else(|| Reading::Text(copy::NONE.to_owned())),
        leading,
        locked: entry.locked(),
    }
}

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

    pub(super) fn properties_view(&self, pane: &Pane, screen: &Screen) -> PropertiesView {
        let mut rows = vec![PropertyRow {
            id: "status".to_owned(),
            name: copy::STATUS_LABEL.to_owned(),
            value: Reading::Text(self.shown_status(&pane.key, &pane.status)),
            leading: true,
            locked: false,
        }];
        for (lead, entry) in &screen.leading {
            let reading = entry
                .reading(self.now, &self.zone)
                .unwrap_or_else(|| Reading::Text(lead.empty_text().to_owned()));
            rows.push(row(entry, lead.label(), true, Some(reading)));
        }
        let counted =
            content::counted(&self.content_saves, &pane.key, ContentSave::counts_as_empty);
        let split = screen.split(self.now, &self.zone, counted);
        let count = split.empty_count;
        for (entry, reading) in split.filled {
            rows.push(row(entry, &entry.name, false, Some(reading)));
        }
        if pane.reveal {
            for entry in split.empty {
                rows.push(row(entry, &entry.name, false, None));
            }
        }
        let line = (count > 0).then(|| EmptyLine {
            text: if pane.reveal {
                copy::HIDE_EMPTY_FIELDS.to_owned()
            } else {
                copy::empty_field_count(count)
            },
            revealed: pane.reveal,
        });
        PropertiesView { rows, line }
    }
}
