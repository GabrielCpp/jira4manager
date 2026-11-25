use crate::copy;
use crate::snapshot::{ListFooter, ListRowView, ListView};
use crate::state::field_kind::FieldKind;
use crate::state::field_value::Entry;
use crate::state::option_list::{
    Clearing, ListField, ListState, NEW_LABEL_TOKEN, NONE_TOKEN, OptionList,
};

fn empty_text(field: &ListField<'_>) -> &'static str {
    match field.kind {
        FieldKind::Person if field.assignee => copy::NO_PEOPLE_TO_ASSIGN,
        FieldKind::Parent => copy::NO_EPICS,
        FieldKind::Sprint => copy::NO_SPRINTS,
        FieldKind::Labels => copy::NO_LABELS,
        FieldKind::Components | FieldKind::Versions => copy::NO_OPTIONS,
        _ if field.clearing == Clearing::Edit => copy::NO_OPTIONS,
        _ => copy::NO_MATCHES,
    }
}

fn chosen(field: &ListField<'_>, token: &str) -> bool {
    if token == NEW_LABEL_TOKEN {
        return false;
    }
    match field.held.map(|held| &held.entry) {
        Some(Entry::Choice(Some(id))) => id == token,
        Some(Entry::Choice(None) | Entry::One(None)) => token == NONE_TOKEN,
        Some(Entry::Set(ids)) => ids.iter().any(|own| own == token),
        Some(Entry::One(Some(pick))) => pick.token == token,
        Some(Entry::Many(picks)) => picks.iter().any(|own| own.token == token),
        Some(Entry::Text(_)) | None => false,
    }
}

pub(super) fn list_view(
    list: &OptionList,
    field: &ListField<'_>,
    footer: Option<ListFooter>,
) -> ListView {
    let rows = list
        .rows(field)
        .into_iter()
        .map(|row| ListRowView {
            chosen: chosen(field, &row.token),
            highlighted: list.highlight.as_deref() == Some(row.token.as_str()),
            token: row.token,
            label: row.label,
            detail: row.detail,
        })
        .collect();
    let multi = field.kind.multiple();
    let mut view = ListView {
        field: field.id.to_owned(),
        name: field.name.to_owned(),
        multi,
        radio: field.kind == FieldKind::Radio,
        search_label: copy::list_search_label(field.name),
        rows,
        nothing: None,
        loading: false,
        error: None,
        spaces: None,
        footer,
        hint: if multi {
            copy::ENTER_TOGGLES.to_owned()
        } else {
            copy::ENTER_CHOOSES.to_owned()
        },
    };
    match list.state(field) {
        ListState::Rows => {}
        ListState::Loading => view.loading = true,
        ListState::Failed(text) => view.error = Some(text),
        ListState::Empty => view.nothing = Some(empty_text(field).to_owned()),
        ListState::NoMatches => view.nothing = Some(copy::NO_MATCHES.to_owned()),
        ListState::Hint => view.nothing = Some(copy::TYPE_TO_SEARCH_PEOPLE.to_owned()),
        ListState::NoBoard => view.nothing = Some(copy::NO_SCRUM_BOARD.to_owned()),
        ListState::Spaces => view.spaces = Some(copy::LABEL_NO_SPACES.to_owned()),
    }
    view
}
