use std::borrow::Cow;

use jira_api::{IssueEdit, IssueRow, IssueSummary, JiraError, format_jira_time};

use super::navigate::LineShown;
use super::{AppModel, Cmd, Place};
use crate::copy::{self, Messages};
use crate::snapshot::{Intent, TitleControl};
use crate::state::detail_pane::{Pane, ReadState};
use crate::state::in_flight::Sent;
use crate::state::issue_list::{RowPatch, RowValue, write_parent};
use crate::state::message::Toast;
use crate::state::title_save::{Enter, Kept, TitleEdit, TitleSave, judge};

const SUMMARY_ID: &str = "summary";

pub(super) fn control(pane: &Pane, saving: bool, title: Option<&str>) -> TitleControl {
    if saving && title.is_some() {
        return TitleControl::Saving;
    }
    if let Some(edit) = &pane.retitle.edit {
        return TitleControl::Open {
            revision: edit.revision,
            text: title.unwrap_or_default().to_string(),
            required: edit.required.then(|| copy::TITLE_REQUIRED.to_string()),
        };
    }
    match &pane.read {
        ReadState::Done(loaded) if loaded.title_editable => TitleControl::Editable,
        ReadState::Done(_) => TitleControl::Plain,
        ReadState::Loading | ReadState::Failed(_) if title.is_some() => TitleControl::Held,
        ReadState::Loading | ReadState::Failed(_) => TitleControl::Absent,
    }
}

impl AppModel {
    pub(super) fn pane_on(&mut self, key: &str) -> Option<&mut Pane> {
        if self.place != Place::Main {
            return None;
        }
        self.pane.as_mut().filter(|pane| pane.key == key)
    }

    pub(super) fn title_intent(&mut self, intent: Intent) -> Vec<Cmd> {
        match intent {
            Intent::StartTitleEdit { key } => self.start_title_edit(&key),
            Intent::SetTitleText { key } => self.set_title_text(&key),
            Intent::SubmitTitle { key, text } => return self.submit_title(&key, &text),
            Intent::CancelTitleEdit { key } => self.cancel_title_edit(&key),
            _ => {}
        }
        Vec::new()
    }

    fn start_title_edit(&mut self, key: &str) {
        if self.title_saves.contains(key) {
            return;
        }
        let revision = self.title_revision + 1;
        let Some(pane) = self.pane_on(key) else {
            return;
        };
        let editable = matches!(&pane.read, ReadState::Done(loaded) if loaded.title_editable);
        if !editable || pane.retitle.edit.is_some() {
            return;
        }
        pane.control = None;
        pane.retitle.edit = Some(TitleEdit {
            revision,
            required: false,
        });
        pane.retitle.reread = false;
        self.title_revision = revision;
    }

    fn set_title_text(&mut self, key: &str) {
        if let Some(edit) = self
            .pane_on(key)
            .and_then(|pane| pane.retitle.edit.as_mut())
        {
            edit.required = false;
        }
    }

    fn cancel_title_edit(&mut self, key: &str) {
        if let Some(pane) = self.pane_on(key) {
            pane.retitle.edit = None;
        }
    }

    fn submit_title(&mut self, key: &str, text: &str) -> Vec<Cmd> {
        if self.title_saves.contains(key) {
            return Vec::new();
        }
        let Some(pane) = self.pane_on(key) else {
            return Vec::new();
        };
        let (Some(edit), Some(shown)) = (pane.retitle.edit.as_mut(), pane.title.as_ref()) else {
            return Vec::new();
        };
        let pending = match judge(text, shown) {
            Enter::Required => {
                edit.required = true;
                return Vec::new();
            }
            Enter::Unchanged => {
                pane.retitle.edit = None;
                return Vec::new();
            }
            Enter::Changed(pending) => pending,
        };
        let prior = shown.clone();
        pane.retitle.edit = None;
        let edit = IssueEdit::summary(&pending);
        self.title_saves.begin(
            key,
            TitleSave {
                prior,
                pending,
                confirmed_at: None,
            },
        );
        self.restart_save(key, SUMMARY_ID);
        vec![Cmd::SaveTitle {
            epoch: self.epoch,
            key: key.to_string(),
            edit,
        }]
    }

    pub(super) fn title_sent(
        &mut self,
        epoch: u64,
        key: &str,
        result: Result<(), JiraError>,
    ) -> Vec<Cmd> {
        if !self.in_main(epoch) {
            return Vec::new();
        }
        let (save, error) = match self.title_saves.sent(key, result, self.now) {
            Sent::Confirmed => {
                return vec![Cmd::ReadTitle {
                    epoch,
                    key: key.to_string(),
                }];
            }
            Sent::Refused(save, error) => (save, error),
            Sent::Gone => return Vec::new(),
        };
        let prior = RowPatch {
            summary: Some(save.prior.clone()),
            ..RowPatch::default()
        };
        self.write_row(key, &prior);
        if let Some(pane) = self.pane_on(key) {
            pane.title = Some(save.prior);
            pane.retitle.kept = false;
        }
        self.refused_save(
            key,
            SUMMARY_ID,
            copy::TITLE_LABEL,
            &error,
            Messages::First,
            LineShown::WhereLeft,
        );
        self.settle_left(key);
        let Some(text) = copy::not_saved(key, SUMMARY_ID, copy::SUMMARY, &error) else {
            return Vec::new();
        };
        self.save_failed(key, text)
    }

    pub(super) fn save_failed(&mut self, key: &str, text: String) -> Vec<Cmd> {
        let at = self.next_generation();
        self.post(Toast::dismissable(text, copy::SAVE_FAILURE_TIME).about(key, at))
    }

    pub(super) fn title_read(
        &mut self,
        epoch: u64,
        key: &str,
        result: Result<IssueSummary, JiraError>,
    ) -> Vec<Cmd> {
        if !self.in_main(epoch) {
            return Vec::new();
        }
        let Some(save) = self.title_saves.end(key) else {
            return Vec::new();
        };
        let read = result.ok().and_then(|read| read.fields.summary);
        let confirmed = read.is_some();
        let title = read.unwrap_or(save.pending);
        let updated = save.confirmed_at.unwrap_or(self.now);
        let patch = RowPatch {
            summary: Some(title.clone()),
            updated: Some(format_jira_time(updated)),
            ..RowPatch::default()
        };
        self.keep(key, patch);
        if let Some(pane) = self.pane_on(key) {
            pane.title = Some(title);
            pane.retitle.kept = true;
            pane.retitle.reread = !confirmed;
        }
        self.settle_left(key);
        let mut cmds = self.write_confirmed(key, SUMMARY_ID, updated);
        cmds.extend(self.reread_epics_after(key, SUMMARY_ID));
        cmds
    }

    pub(super) fn replay_kept_on_issues(&mut self, asked: u64) {
        let later: Vec<(String, RowPatch)> = self
            .kept
            .iter()
            .filter_map(|(key, ends)| Some((key.clone(), Kept::merged_since(ends, asked)?)))
            .collect();
        for (key, patch) in later {
            self.write_issue_rows(&key, &patch);
        }
    }

    pub(super) fn keep(&mut self, key: &str, patch: RowPatch) {
        let after = self.generation;
        let ends = self.kept.entry(key.to_owned()).or_default();
        let mut written = patch.clone();
        ends.push(Kept { patch, after });
        written.updated = ends
            .iter()
            .filter_map(|end| end.patch.updated.clone())
            .max();
        self.write_row(key, &written);
        if written.summary.is_some() || written.status.is_some() {
            self.epic_changed(key, written.summary.as_deref());
        }
    }

    fn write_row(&mut self, key: &str, patch: &RowPatch) {
        for memory in self.epic_memories.values_mut() {
            memory.set_saved(key, patch);
        }
        if let Some(pane) = self.epic_pane.as_mut() {
            let mut children = patch.clone();
            children
                .values
                .retain(|value| !matches!(value, RowValue::Parent(_)));
            for list in pane.children.lists_mut() {
                list.rows.set_saved(key, &children);
            }
        }
        self.agree_with_section();
        for memory in self.board_memories.values_mut() {
            memory.set_saved(key, patch);
        }
        self.recount_shown_backlog();
        self.write_issue_rows(key, patch);
    }

    fn write_issue_rows(&mut self, key: &str, patch: &RowPatch) {
        for memory in self.memories.values_mut() {
            memory.set_saved(key, patch);
        }
        if let Some(Pane {
            read: ReadState::Done(loaded),
            ..
        }) = &mut self.pane
        {
            write_parent(loaded.parent.as_mut(), key, patch.summary.as_deref(), None);
        }
    }

    pub(super) fn shown_title(&self, pane: &Pane) -> Option<String> {
        self.title_saves
            .get(&pane.key)
            .map(|save| save.pending.clone())
            .or_else(|| pane.title.clone())
    }

    pub(super) fn shown_row<'a>(&self, row: &'a IssueRow) -> Cow<'a, IssueRow> {
        let mut shown = Cow::Borrowed(row);
        if let Some(save) = self.title_saves.get(&row.key) {
            shown.to_mut().fields.summary.clone_from(&save.pending);
        }
        for (at, save) in self.property_saves.iter() {
            if at.issue == row.key
                && let Some(value) = RowValue::of(&at.field, &save.pending)
            {
                value.write_row(shown.to_mut());
            }
        }
        if let Some(parent) = shown.fields.parent.as_ref().map(|held| held.key.clone()) {
            let summary = self
                .title_saves
                .get(&parent)
                .map(|save| save.pending.as_str());
            let status = self.changes.get(&parent).map(|change| &change.chosen);
            if summary.is_some() || status.is_some() {
                let held = shown.to_mut().fields.parent.as_mut();
                write_parent(held, &parent, summary, status);
            }
        }
        shown
    }
}
