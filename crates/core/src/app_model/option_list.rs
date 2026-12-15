use crate::copy;
use crate::snapshot::{ListFooter, ListRowView, ListView};
use crate::state::field_kind::FieldKind;
use crate::state::field_value::Entry;
use crate::state::option_list::{
    Clearing, ListField, ListRow, ListState, NEW_LABEL_TOKEN, NONE_TOKEN, OptionList,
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
    let rows = row_views(list.rows(field), list.highlight.as_deref(), |token| {
        chosen(field, token)
    });
    let mut view = single_view(field.id, field.name, rows);
    view.radio = field.kind == FieldKind::Radio;
    view.footer = footer;
    if field.kind.multiple() {
        view.multi = true;
        copy::ENTER_TOGGLES.clone_into(&mut view.hint);
    }
    show_state(&mut view, list.state(field), empty_text(field));
    view
}

pub(super) fn row_views(
    rows: Vec<ListRow>,
    highlight: Option<&str>,
    chosen: impl Fn(&str) -> bool,
) -> Vec<ListRowView> {
    rows.into_iter()
        .map(|row| ListRowView {
            chosen: chosen(&row.token),
            highlighted: highlight == Some(row.token.as_str()),
            token: row.token,
            label: row.label,
            detail: row.detail,
            group: None,
            issue: None,
            trailing: None,
            busy: false,
        })
        .collect()
}

pub(super) fn single_view(field: &str, name: &str, rows: Vec<ListRowView>) -> ListView {
    ListView {
        field: field.to_owned(),
        name: name.to_owned(),
        multi: false,
        radio: false,
        title: None,
        search_label: copy::list_search_label(name),
        rows,
        nothing: None,
        loading: false,
        loading_label: copy::LOADING,
        error: None,
        spaces: None,
        footer: None,
        hint: copy::ENTER_CHOOSES.to_owned(),
        notes: Vec::new(),
        selects_highlight: false,
    }
}

pub(super) fn show_state(view: &mut ListView, state: ListState, empty: &str) {
    match state {
        ListState::Rows => {}
        ListState::Loading => view.loading = true,
        ListState::Failed(text) => view.error = Some(text),
        ListState::Empty => view.nothing = Some(empty.to_owned()),
        ListState::NoMatches => view.nothing = Some(copy::NO_MATCHES.to_owned()),
        ListState::Hint => view.nothing = Some(copy::TYPE_TO_SEARCH_PEOPLE.to_owned()),
        ListState::NoBoard => view.nothing = Some(copy::NO_SCRUM_BOARD.to_owned()),
        ListState::Spaces => view.spaces = Some(copy::LABEL_NO_SPACES.to_owned()),
    }
}
