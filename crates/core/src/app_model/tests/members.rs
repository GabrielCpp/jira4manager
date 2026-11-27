use jira_api::{IssueRow, ParentRef};

use super::create_child::{EPIC, child, progress_of, section_keys, section_progress};
use super::create_epic::rows;
use crate::app_model::AppModel;
use crate::snapshot::{MessageKind, ProgressView};

pub(super) const OTHER: &str = "A-2";

pub(super) fn under(key: &str, category: &str, parent: Option<&str>) -> IssueRow {
    let mut row = child(key, category);
    row.fields.parent = parent.map(|parent| ParentRef {
        key: parent.to_owned(),
        fields: None,
    });
    row
}

pub(super) fn toast(model: &AppModel) -> Option<(String, MessageKind)> {
    model.snapshot().message.map(|view| (view.text, view.kind))
}

pub(super) fn marked_epics(model: &AppModel) -> Vec<String> {
    rows(model)
        .into_iter()
        .filter(|row| row.saving)
        .map(|row| row.key)
        .collect()
}

pub(super) fn dimmed_epics(model: &AppModel) -> Vec<String> {
    rows(model)
        .into_iter()
        .filter(|row| row.dimmed)
        .map(|row| row.key)
        .collect()
}

pub(super) fn membership(
    model: &AppModel,
) -> (Vec<String>, Option<ProgressView>, [ProgressView; 2]) {
    (
        section_keys(model),
        section_progress(model),
        [progress_of(model, EPIC), progress_of(model, OTHER)],
    )
}
