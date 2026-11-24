use super::AppModel;
use crate::copy;
use crate::snapshot::{EmptyLine, ParagraphView, PropertiesView, PropertyRow};
use crate::state::detail::Pane;
use crate::state::properties::{Entry, Reading, Screen, paragraph_lines};

fn row(entry: &Entry, name: &str, leading: bool, reading: Option<Reading>) -> PropertyRow {
    PropertyRow {
        id: entry.id.clone(),
        name: name.to_owned(),
        value: reading.unwrap_or_else(|| Reading::Text(copy::NONE.to_owned())),
        leading,
        locked: entry.locked(),
    }
}

pub(super) fn paragraph_views(pane: &Pane, screen: &Screen) -> Vec<ParagraphView> {
    screen
        .paragraphs
        .iter()
        .filter_map(|entry| {
            let lines = paragraph_lines(&entry.value);
            (pane.reveal || !lines.is_empty()).then(|| ParagraphView {
                id: entry.id.clone(),
                name: entry.name.clone(),
                lines,
            })
        })
        .collect()
}

impl AppModel {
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
        let (filled, empty): (Vec<&Entry>, Vec<&Entry>) = screen
            .others
            .iter()
            .partition(|entry| entry.reading(self.now, &self.zone).is_some());
        for entry in filled {
            rows.push(row(
                entry,
                &entry.name,
                false,
                entry.reading(self.now, &self.zone),
            ));
        }
        let count = empty.len() + screen.empty_paragraphs();
        if pane.reveal {
            for entry in empty {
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
