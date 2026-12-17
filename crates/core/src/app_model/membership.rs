use jira_api::{IssueRow, ParentFields, ParentRef, Status, format_jira_time};
use serde_json::Value;

use super::{AppModel, Cmd};
use crate::copy;
use crate::state::content_edit::SaveKey;
use crate::state::detail_pane::{PARENT_ID, Pane};
use crate::state::epic_list::{EpicList, RowProgress};
use crate::state::field_kind::FieldKind;
use crate::state::filter::EPIC_PARENT;
use crate::state::issue_list::{RowPatch, RowValue};
use crate::state::membership::ParentMove;
use crate::state::property_edit::PropertySave;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Joining {
    New,
    Back,
}

pub(super) struct ParentEnd {
    pub parent: Option<ParentRef>,
    pub status: Option<Status>,
    pub updated: i64,
    pub confirmed: bool,
}

pub(super) fn under(row: &IssueRow, parent: Option<ParentRef>) -> IssueRow {
    let mut row = row.clone();
    row.fields.parent = parent;
    row
}

pub(super) fn moved_as_read(row: &IssueRow, read: &IssueRow) -> IssueRow {
    let mut moved = under(row, read.fields.parent.clone());
    moved.fields.status.clone_from(&read.fields.status);
    moved.fields.updated.clone_from(&read.fields.updated);
    moved
}

pub(super) fn parent_save(id: u64, pending: Value) -> PropertySave {
    PropertySave {
        id,
        name: copy::EPIC_FIELD.to_owned(),
        kind: FieldKind::Parent,
        pending,
        confirmed_at: None,
    }
}

impl AppModel {
    pub(super) fn parent_writing(&self, key: &str) -> bool {
        self.property_saves.contains(&SaveKey::new(key, PARENT_ID))
    }

    pub(super) fn child_target(&self) -> Option<(String, String)> {
        let (epic, _) = self.child_entry()?;
        Some((self.current.clone()?, epic))
    }

    pub(super) fn move_touches(&self, epic: &str) -> bool {
        self.parent_moves
            .values()
            .any(|moving| moving.touches(epic))
    }

    pub(super) fn removal_leaves(&self, epic: &str) -> bool {
        self.parent_moves
            .values()
            .any(|moving| moving.to.is_none() && moving.touches(epic))
    }

    pub(super) fn epic_ref(&self, pane: &Pane) -> ParentRef {
        let status = self
            .changes
            .get(&pane.key)
            .map_or_else(|| pane.status.clone(), |change| change.chosen.clone());
        ParentRef {
            key: pane.key.clone(),
            fields: Some(ParentFields {
                summary: self.shown_title(pane).unwrap_or_default(),
                status: Some(status),
                issuetype: Some(EPIC_PARENT),
            }),
        }
    }

    pub(super) fn shift_member(
        &mut self,
        project: &str,
        key: &str,
        from: Option<(&str, &Status)>,
        to: Option<(&str, &IssueRow, Joining)>,
    ) {
        if let Some((epic, status)) = from {
            if let Some(children) = self.section_of(epic) {
                for list in children.lists_mut() {
                    list.rows.remove(key);
                }
            }
            if let Some(RowProgress::Counted(counted)) = self.progress_row(project, epic) {
                counted.remove(status);
            }
        }
        if let Some((epic, row, joining)) = to {
            if let Some(children) = self.section_of(epic) {
                if joining == Joining::Back {
                    for list in children.lists_mut() {
                        list.rows.keep(row.clone());
                    }
                } else {
                    children.append_local(row, None);
                }
            }
            if let Some(RowProgress::Counted(counted)) = self.progress_row(project, epic) {
                counted.add(&row.fields.status);
            }
        }
        self.agree_with_section();
    }

    fn section_of(&mut self, epic: &str) -> Option<&mut EpicList> {
        self.epic_pane
            .as_mut()
            .filter(|pane| pane.key == epic)
            .map(|pane| &mut pane.children)
    }

    fn progress_row(&mut self, project: &str, epic: &str) -> Option<&mut RowProgress> {
        self.epic_memories.get_mut(project)?.progress.get_mut(epic)
    }

    pub(super) fn end_move(&mut self, key: &str) -> Option<ParentMove> {
        self.property_saves.end(&SaveKey::new(key, PARENT_ID));
        self.parent_moves.remove(key)
    }

    pub(super) fn undo_move(&mut self, key: &str) -> Option<ParentMove> {
        let moving = self.end_move(key)?;
        let restored = under(&moving.row, moving.former.clone());
        let status = restored.fields.status.clone();
        self.shift_member(
            &moving.project,
            key,
            moving.to.as_deref().map(|epic| (epic, &status)),
            moving
                .former
                .as_ref()
                .map(|former| (former.key.as_str(), &restored, Joining::Back)),
        );
        self.settle_property_list();
        self.settle_left(key);
        Some(moving)
    }

    pub(super) fn settle_parent_end(&mut self, key: &str, end: ParentEnd) -> Vec<Cmd> {
        let value = end
            .parent
            .as_ref()
            .and_then(|parent| serde_json::to_value(parent).ok())
            .unwrap_or(Value::Null);
        let patch = RowPatch {
            status: end.status,
            updated: Some(format_jira_time(end.updated)),
            values: vec![RowValue::Parent(end.parent)],
            ..RowPatch::default()
        };
        self.keep(key, patch);
        self.settle_pane_value(key, PARENT_ID, value, end.confirmed);
        self.settle_property_list();
        self.settle_left(key);
        self.write_confirmed(key, PARENT_ID, end.updated)
    }
}
