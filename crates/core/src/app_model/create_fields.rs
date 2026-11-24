use jira_api::CreateField;

use crate::copy;
use crate::snapshot::{
    FieldControl, FieldList, FieldRow, LineKind, ListRowView, ListView, OptionView,
};
use crate::state::create::{CreateDialog, NONE_TOKEN};
use crate::state::field_kind::{FieldKind, kind_of};
use crate::state::field_value::{Entry, start};

pub(super) fn field_list(dialog: &CreateDialog) -> Option<FieldList> {
    let header = dialog.header()?;
    let rows = dialog.rows()?;
    Some(FieldList {
        header,
        rows: rows
            .into_iter()
            .map(|field| row_of(dialog, field))
            .collect(),
    })
}

fn row_of(dialog: &CreateDialog, field: &CreateField) -> FieldRow {
    let kind = kind_of(&field.schema);
    let control = match kind {
        FieldKind::Sibling => FieldControl::Bare,
        FieldKind::Locked => FieldControl::Locked,
        _ => control_of(dialog, field, kind),
    };
    FieldRow {
        id: field.field_id.clone(),
        name: field.name.clone(),
        required: field.required,
        control,
        mark: dialog.marks.get(&field.field_id).cloned(),
    }
}

fn label_of(field: &CreateField, id: &str) -> String {
    field
        .allowed_values
        .iter()
        .find(|value| value.id == id)
        .map(|value| value.label().to_owned())
        .unwrap_or_default()
}

fn options_of(field: &CreateField, chosen: &dyn Fn(&str) -> bool) -> Vec<OptionView> {
    field
        .allowed_values
        .iter()
        .map(|value| OptionView {
            token: value.id.clone(),
            label: value.label().to_owned(),
            chosen: chosen(&value.id),
        })
        .collect()
}

fn control_of(dialog: &CreateDialog, field: &CreateField, kind: FieldKind) -> FieldControl {
    let held = dialog
        .held(&field.field_id)
        .cloned()
        .unwrap_or_else(|| start(field, kind));
    let open = dialog
        .list
        .as_ref()
        .is_some_and(|list| list.field == field.field_id);
    match (&held.entry, kind) {
        (Entry::Choice(choice), FieldKind::Radio) => {
            let mut options = options_of(field, &|id| choice.as_deref() == Some(id));
            if !field.required {
                options.push(OptionView {
                    token: NONE_TOKEN.to_owned(),
                    label: copy::NONE.to_owned(),
                    chosen: choice.is_none(),
                });
            }
            FieldControl::Radio(options)
        }
        (Entry::Choice(choice), _) => {
            let text = match choice {
                Some(id) => label_of(field, id),
                None if field.required => String::new(),
                None => copy::NONE.to_owned(),
            };
            FieldControl::Picker {
                multi: false,
                text,
                open,
            }
        }
        (Entry::Set(ids), FieldKind::Checkbox) => {
            FieldControl::Checkbox(options_of(field, &|id| ids.iter().any(|own| own == id)))
        }
        (Entry::Set(ids), _) => {
            let labels: Vec<String> = options_of(field, &|id| ids.iter().any(|own| own == id))
                .into_iter()
                .filter(|option| option.chosen)
                .map(|option| option.label)
                .collect();
            FieldControl::Picker {
                multi: true,
                text: labels.join(", "),
                open,
            }
        }
        (Entry::Text(text), FieldKind::Paragraph) => FieldControl::Paragraph { text: text.clone() },
        (Entry::Text(text), _) => FieldControl::Line {
            kind: match kind {
                FieldKind::Number => LineKind::Number,
                FieldKind::Date => LineKind::Date,
                FieldKind::Url => LineKind::Url,
                _ => LineKind::Text,
            },
            text: text.clone(),
        },
    }
}

pub(super) fn list_view(dialog: &CreateDialog) -> Option<ListView> {
    let list = dialog.list.as_ref()?;
    let (field, kind) = dialog.field(&list.field)?;
    let held = dialog.held(&list.field);
    let chosen = |token: &str| match held.map(|held| &held.entry) {
        Some(Entry::Choice(Some(id))) => id == token,
        Some(Entry::Choice(None)) => token == NONE_TOKEN,
        Some(Entry::Set(ids)) => ids.iter().any(|own| own == token),
        Some(Entry::Text(_)) | None => false,
    };
    let rows: Vec<ListRowView> = dialog
        .list_rows()
        .into_iter()
        .map(|row| ListRowView {
            chosen: chosen(&row.token),
            highlighted: list.highlight.as_deref() == Some(row.token.as_str()),
            token: row.token,
            label: row.label,
        })
        .collect();
    let nothing = rows.is_empty().then(|| copy::NO_MATCHES.to_owned());
    Some(ListView {
        field: field.field_id.clone(),
        name: field.name.clone(),
        multi: kind == FieldKind::MultiSelect,
        search_label: copy::list_search_label(&field.name),
        rows,
        nothing,
    })
}
