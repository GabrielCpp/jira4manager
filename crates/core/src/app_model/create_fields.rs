use jira_api::CreateField;

use super::option_list::list_view;
use crate::copy;
use crate::snapshot::{
    FieldControl, FieldList, FieldRow, LineKind, ListFooter, ListView, OptionView,
};
use crate::state::create::CreateDialog;
use crate::state::field_kind::FieldKind;
use crate::state::field_value::{Entry, start};
use crate::state::option_list::NONE_TOKEN;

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
    let kind = dialog.field_kind(field);
    let epic = dialog.locked_epic(field);
    let control = match (epic, kind) {
        (Some(epic), _) => FieldControl::Epic {
            key: epic.token.clone(),
            summary: epic.summary().to_owned(),
        },
        (None, FieldKind::Locked) => FieldControl::Locked,
        (None, _) => control_of(dialog, field, kind),
    };
    let name = if epic.is_some() {
        copy::EPIC_FIELD.to_owned()
    } else {
        field.name.clone()
    };
    FieldRow {
        id: field.field_id.clone(),
        name,
        required: field.blocks(),
        control,
        mark: dialog.mark_of(&field.field_id),
        stop: dialog.explanation(field),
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
                detail: None,
                open,
                defaulted: false,
            }
        }
        (Entry::One(pick), _) => {
            let (text, detail) = match pick {
                Some(pick) => (pick.label.clone(), pick.detail.clone()),
                None => (
                    dialog
                        .clearing_text(&field.field_id)
                        .map(str::to_owned)
                        .unwrap_or_default(),
                    None,
                ),
            };
            FieldControl::Picker {
                multi: false,
                text,
                detail,
                open,
                defaulted: pick.is_none() && field.required && field.filled_by_jira(),
            }
        }
        (Entry::Many(picks), _) => FieldControl::Picker {
            multi: true,
            text: picks
                .iter()
                .map(|pick| pick.label.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            detail: None,
            open,
            defaulted: false,
        },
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
                detail: None,
                open,
                defaulted: false,
            }
        }
        (Entry::Text(text), FieldKind::Paragraph) => FieldControl::Paragraph { text: text.clone() },
        (Entry::Text(text), _) => FieldControl::Line {
            kind: LineKind::of(kind),
            text: text.clone(),
        },
    }
}

pub(super) fn create_list(dialog: &CreateDialog) -> Option<ListView> {
    let list = dialog.list.as_ref()?;
    let field = dialog.list_field(&list.field)?;
    let footer = field.kind.multi_list().then(|| {
        let count = dialog.ticked_count(field.id);
        ListFooter {
            text: if count == 0 {
                copy::PICK_ONE_OR_MORE.to_owned()
            } else {
                copy::selected_count(count)
            },
            clear: count > 0,
        }
    });
    Some(list_view(list, &field, footer))
}
