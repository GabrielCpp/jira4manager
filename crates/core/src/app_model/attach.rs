use jira_api::{
    IssueRow, JiraError, ParentFields, ParentRef, Status, format_jira_time, parse_jira_time,
};
use serde_json::Value;

use super::option_list::{show_state, single_view};
use super::{AppModel, Candidates, Cmd, Msg, Place};
use crate::copy;
use crate::snapshot::{Intent, IssueOption, ListFooter, ListRowView, ListView, RowGroup};
use crate::state::attach::{Attach, AttachPicker, Candidate, CandidateRead, may_attach, offered};
use crate::state::content::SaveKey;
use crate::state::detail::PARENT_ID;
use crate::state::epics::{Children, EpicPane, RowProgress};
use crate::state::field_kind::FieldKind;
use crate::state::highlight;
use crate::state::issues::{ISSUE_CAP, RowPatch, RowValue};
use crate::state::messages::Toast;
use crate::state::option_list::ListState;
use crate::state::property_edit::PropertySave;

const LOOSE: RowGroup = RowGroup {
    id: "loose",
    name: copy::IN_NO_EPIC,
};
const ELSEWHERE: RowGroup = RowGroup {
    id: "elsewhere",
    name: copy::IN_ANOTHER_EPIC,
};

fn tokens(candidates: &[Candidate<'_>]) -> Vec<String> {
    candidates
        .iter()
        .map(|candidate| candidate.row.key.clone())
        .collect()
}

fn row_view(candidate: Candidate<'_>, highlight: Option<&str>) -> ListRowView {
    let Candidate { row, from } = candidate;
    let issue_type = row.fields.issuetype.as_ref().map(|kind| kind.name.clone());
    let from = from.map(copy::from_epic);
    ListRowView {
        token: row.key.clone(),
        label: copy::candidate_label(
            issue_type.as_deref().unwrap_or_default(),
            &row.key,
            &row.fields.summary,
            from.as_deref(),
        ),
        detail: None,
        chosen: false,
        highlighted: highlight == Some(row.key.as_str()),
        group: Some(if from.is_some() { ELSEWHERE } else { LOOSE }),
        issue: Some(IssueOption {
            issue_type,
            key: row.key.clone(),
            summary: row.fields.summary.clone(),
            from,
        }),
    }
}

fn under(row: &IssueRow, parent: Option<ParentRef>) -> IssueRow {
    let mut row = row.clone();
    row.fields.parent = parent;
    row
}

impl AppModel {
    pub(super) fn attach_intent(&mut self, intent: Intent) -> Vec<Cmd> {
        if self.place != Place::Main {
            return Vec::new();
        }
        match intent {
            Intent::OpenAttachPicker => return self.open_attach_picker(),
            Intent::SetAttachSearch { text } => self.set_attach_search(text),
            Intent::MoveAttachHighlight { down } => self.move_attach_highlight(down),
            Intent::ChooseAttachHighlight => return self.choose_attach_highlight(),
            Intent::ChooseAttachRow { token } => return self.choose_attach_row(&token),
            Intent::RetryAttachPicker => return self.retry_attach_picker(),
            Intent::CloseAttachPicker => self.close_attach_picker(),
            _ => {}
        }
        Vec::new()
    }

    pub(super) fn attach_answered(&mut self, answer: Msg) -> Vec<Cmd> {
        match answer {
            Msg::CandidatesLoaded {
                epoch,
                project,
                epic,
                serial,
                result,
            } if self.in_main(epoch) && self.current.as_deref() == Some(project.as_str()) => {
                self.candidates_loaded(&project, &epic, serial, self.token_hidden(result));
                Vec::new()
            }
            Msg::AttachSent { epoch, key, result } if self.in_main(epoch) => {
                self.attach_sent(&key, self.token_hidden(result))
            }
            Msg::MembershipRead { epoch, key, result } if self.in_main(epoch) => {
                self.membership_read(&key, self.token_hidden(result))
            }
            _ => Vec::new(),
        }
    }

    fn parent_writing(&self, key: &str) -> bool {
        self.property_saves.contains(&SaveKey::new(key, PARENT_ID))
    }

    fn picker(&self) -> Option<&AttachPicker> {
        self.epic_pane.as_ref()?.picker.as_ref()
    }

    fn picker_mut(&mut self) -> Option<&mut AttachPicker> {
        self.epic_pane.as_mut()?.picker.as_mut()
    }

    fn picker_tokens(&self) -> Vec<String> {
        self.picker().map_or_else(Vec::new, |picker| {
            tokens(&picker.candidates(|key| self.parent_writing(key)))
        })
    }

    fn open_attach_picker(&mut self) -> Vec<Cmd> {
        let Some((epic, _)) = self.child_entry() else {
            return Vec::new();
        };
        let Some(project) = self.current.clone() else {
            return Vec::new();
        };
        let serial = self.next_generation();
        self.close_property_control();
        if let Some(pane) = self.epic_pane.as_mut() {
            pane.picker = Some(AttachPicker::open(&epic, &project, serial));
        }
        self.load_candidates()
    }

    fn load_candidates(&self) -> Vec<Cmd> {
        let Some(picker) = self.picker() else {
            return Vec::new();
        };
        let Some(project_id) = self.project_id(&picker.project) else {
            return Vec::new();
        };
        let excluded = self
            .property_saves
            .iter()
            .filter(|(at, _)| at.field == PARENT_ID)
            .map(|(at, _)| at.issue.clone())
            .collect();
        vec![Cmd::LoadCandidates {
            epoch: self.epoch,
            project: picker.project.clone(),
            project_id,
            epic: picker.epic.clone(),
            serial: picker.serial,
            type_ids: self.standard_types.get(&picker.project).cloned(),
            excluded,
        }]
    }

    fn retry_attach_picker(&mut self) -> Vec<Cmd> {
        let serial = self.next_generation();
        let Some(picker) = self
            .picker_mut()
            .filter(|picker| matches!(picker.read, CandidateRead::Failed(_)))
        else {
            return Vec::new();
        };
        picker.serial = serial;
        picker.read = CandidateRead::Loading;
        self.load_candidates()
    }

    fn close_attach_picker(&mut self) {
        if let Some(pane) = self.epic_pane.as_mut() {
            pane.picker = None;
        }
    }

    fn settle_attach_highlight(&mut self, held: Option<&str>) {
        let next = highlight::settle(&self.picker_tokens(), held);
        if let Some(picker) = self.picker_mut() {
            picker.highlight = next;
        }
    }

    fn set_attach_search(&mut self, text: String) {
        let Some(picker) = self.picker_mut().filter(|picker| picker.text != text) else {
            return;
        };
        picker.text = text;
        self.settle_attach_highlight(None);
    }

    fn move_attach_highlight(&mut self, down: bool) {
        let tokens = self.picker_tokens();
        if let Some(picker) = self.picker_mut() {
            let next = highlight::moved(&tokens, picker.highlight.as_deref(), down);
            picker.highlight = next;
        }
    }

    fn choose_attach_highlight(&mut self) -> Vec<Cmd> {
        let held = self.picker().and_then(|picker| picker.highlight.clone());
        held.map_or_else(Vec::new, |token| self.choose_attach_row(&token))
    }

    fn choose_attach_row(&mut self, token: &str) -> Vec<Cmd> {
        if self.child_entry().is_none() {
            return Vec::new();
        }
        let Some(picker) = self.picker() else {
            return Vec::new();
        };
        let CandidateRead::Listed { type_ids, .. } = &picker.read else {
            return Vec::new();
        };
        let chosen = picker
            .candidates(|key| self.parent_writing(key))
            .into_iter()
            .find(|candidate| candidate.row.key == token)
            .filter(|candidate| may_attach(candidate.row, &picker.project, type_ids))
            .map(|candidate| candidate.row.clone());
        let Some(row) = chosen else {
            return Vec::new();
        };
        let (project, epic) = (picker.project.clone(), picker.epic.clone());
        self.close_attach_picker();
        self.pick_child(&project, epic, &row)
    }

    fn pick_child(&mut self, project: &str, epic: String, row: &IssueRow) -> Vec<Cmd> {
        let Some(pane) = self.pane.as_ref().filter(|pane| pane.key == epic) else {
            return Vec::new();
        };
        let status = self
            .changes
            .get(&epic)
            .map_or_else(|| pane.status.clone(), |change| change.chosen.clone());
        let target = ParentRef {
            key: epic.clone(),
            fields: Some(ParentFields {
                summary: self.shown_title(pane).unwrap_or_default(),
                status: Some(status),
            }),
        };
        let Ok(pending) = serde_json::to_value(&target) else {
            return Vec::new();
        };
        let key = row.key.clone();
        let former = row.fields.parent.clone();
        let moved = under(row, Some(target));
        let save = PropertySave {
            name: copy::EPIC_FIELD.to_owned(),
            kind: FieldKind::Parent,
            pending,
            confirmed_at: None,
            confirmation: None,
        };
        self.begin_save(&key, PARENT_ID, save);
        self.attaches.insert(
            key.clone(),
            Attach {
                project: project.to_owned(),
                epic: epic.clone(),
                former: former.clone(),
                row: moved.clone(),
                confirmed_at: None,
            },
        );
        self.shift_member(
            project,
            &key,
            former
                .as_ref()
                .map(|parent| (parent.key.as_str(), &row.fields.status)),
            Some((&epic, &moved)),
        );
        vec![Cmd::AttachChild {
            epoch: self.epoch,
            key,
            epic,
        }]
    }

    fn shift_member(
        &mut self,
        project: &str,
        key: &str,
        from: Option<(&str, &Status)>,
        to: Option<(&str, &IssueRow)>,
    ) {
        if let Some((epic, status)) = from {
            if let Some(Children::Listed {
                list,
                capped: false,
            }) = self.section_of(epic)
            {
                list.remove(key);
            }
            if let Some(RowProgress::Counted(counted)) = self.progress_row(project, epic) {
                counted.remove(status);
            }
        }
        if let Some((epic, row)) = to {
            if let Some(Children::Listed {
                list,
                capped: false,
            }) = self.section_of(epic)
                && list.len() < ISSUE_CAP
            {
                list.insert_created(row.clone());
            }
            if let Some(progress) = self.progress_row(project, epic)
                && let RowProgress::Counted(counted) = progress
            {
                if counted.total >= ISSUE_CAP {
                    *progress = RowProgress::Unavailable;
                } else {
                    counted.add(&row.fields.status);
                }
            }
        }
        self.agree_with_section();
    }

    fn section_of(&mut self, epic: &str) -> Option<&mut Children> {
        self.epic_pane
            .as_mut()
            .filter(|pane| pane.key == epic)
            .map(|pane| &mut pane.children)
    }

    fn progress_row(&mut self, project: &str, epic: &str) -> Option<&mut RowProgress> {
        self.epic_memories.get_mut(project)?.progress.get_mut(epic)
    }

    fn candidates_loaded(
        &mut self,
        project: &str,
        epic: &str,
        serial: u64,
        result: Result<Candidates, JiraError>,
    ) {
        if !self
            .picker()
            .is_some_and(|picker| picker.epic == epic && picker.serial == serial)
        {
            return;
        }
        let read = match result {
            Ok(found) => {
                if !found.type_ids.is_empty() {
                    self.standard_types
                        .insert(project.to_owned(), found.type_ids.clone());
                }
                CandidateRead::Listed {
                    rows: found.rows,
                    more: found.more,
                    type_ids: found.type_ids,
                }
            }
            Err(error) => {
                CandidateRead::Failed(self.without_token(copy::candidates_failure_line(&error)))
            }
        };
        if let Some(picker) = self.picker_mut() {
            picker.read = read;
        }
        let held = self.picker().and_then(|picker| picker.highlight.clone());
        self.settle_attach_highlight(held.as_deref());
    }

    fn attach_sent(&mut self, key: &str, result: Result<(), JiraError>) -> Vec<Cmd> {
        let Some(attach) = self.attaches.get_mut(key) else {
            return Vec::new();
        };
        let error = match result {
            Ok(()) => {
                attach.confirmed_at = Some(self.now);
                return vec![Cmd::ReadMembership {
                    epoch: self.epoch,
                    key: key.to_owned(),
                }];
            }
            Err(error) => error,
        };
        let listed = self.row_matches(key);
        let Some(attach) = self.end_attach(key) else {
            return Vec::new();
        };
        let restored = under(&attach.row, attach.former.clone());
        let status = restored.fields.status.clone();
        self.shift_member(
            &attach.project,
            key,
            Some((&attach.epic, &status)),
            attach
                .former
                .as_ref()
                .map(|parent| (parent.key.as_str(), &restored)),
        );
        self.pin_listed(key, listed);
        self.settle_property_list();
        self.settle_left(key);
        let text = self.without_token(copy::attach_refused(key, &attach.epic, &error));
        self.save_failed(key, text)
    }

    fn end_attach(&mut self, key: &str) -> Option<Attach> {
        self.property_saves.end(&SaveKey::new(key, PARENT_ID));
        self.attaches.remove(key)
    }

    fn membership_read(&mut self, key: &str, result: Result<IssueRow, JiraError>) -> Vec<Cmd> {
        let listed = self.row_matches(key);
        let Some(attach) = self.end_attach(key) else {
            return Vec::new();
        };
        let sent = attach.confirmed_at.unwrap_or(self.now);
        let (parent, status, updated, toast) = match result {
            Ok(read) => {
                let parent = read.fields.parent;
                let status = read.fields.status;
                let updated = parse_jira_time(&read.fields.updated).unwrap_or(sent);
                let mut moved = under(&attach.row, parent.clone());
                moved.fields.status = status.clone();
                moved.fields.updated = format_jira_time(updated);
                let from = attach.row.fields.status.clone();
                self.shift_member(
                    &attach.project,
                    key,
                    Some((&attach.epic, &from)),
                    parent.as_ref().map(|parent| (parent.key.as_str(), &moved)),
                );
                let added = parent
                    .as_ref()
                    .is_some_and(|parent| parent.key == attach.epic);
                let toast = added.then(|| Toast::added(copy::attach_added(key, &attach.epic)));
                (parent, Some(status), updated, toast)
            }
            Err(error) => {
                let line = copy::attach_unconfirmed(key, &attach.epic, &error);
                let toast = Toast::unconfirmed(self.without_token(line));
                (attach.row.fields.parent.clone(), None, sent, Some(toast))
            }
        };
        let confirmed = status.is_some();
        let value = parent
            .as_ref()
            .and_then(|parent| serde_json::to_value(parent).ok())
            .unwrap_or(Value::Null);
        let patch = RowPatch {
            status,
            updated: Some(format_jira_time(updated)),
            values: vec![RowValue::Parent(parent)],
            ..RowPatch::default()
        };
        self.keep(key, patch);
        self.pin_listed(key, listed);
        self.settle_pane_value(key, PARENT_ID, value, confirmed);
        self.settle_property_list();
        self.settle_left(key);
        let mut cmds = self.write_confirmed(key, PARENT_ID, updated);
        cmds.extend(self.reread_epics_after(key, PARENT_ID));
        if let Some(toast) = toast {
            cmds.extend(self.post(toast));
        }
        cmds
    }

    pub(super) fn attach_touches(&self, epic: &str) -> bool {
        self.attaches.values().any(|attach| {
            attach.epic == epic
                || attach
                    .former
                    .as_ref()
                    .is_some_and(|former| former.key == epic)
        })
    }

    pub(super) fn attach_list(&self, pane: &EpicPane) -> Option<Box<ListView>> {
        let picker = pane.picker.as_ref()?;
        let pending = |key: &str| self.parent_writing(key);
        let rows = picker
            .candidates(pending)
            .into_iter()
            .map(|candidate| row_view(candidate, picker.highlight.as_deref()))
            .collect();
        let title = copy::attach_picker_title(&picker.project, &picker.epic);
        let mut view = single_view(&format!("attach-{}", picker.serial), &title, rows);
        view.title = Some(title);
        copy::FIND_AN_ISSUE.clone_into(&mut view.search_label);
        view.loading_label = copy::LOADING_ISSUES;
        match &picker.read {
            CandidateRead::Loading => show_state(&mut view, ListState::Loading, ""),
            CandidateRead::Failed(line) => {
                show_state(&mut view, ListState::Failed(line.clone()), "");
            }
            CandidateRead::Listed { rows, more, .. } => {
                if offered(rows, &picker.epic, pending).is_empty() {
                    view.nothing = Some(copy::NO_OPEN_ISSUE_TO_ADD.to_owned());
                } else if view.rows.is_empty() {
                    view.nothing = Some(copy::NO_MATCHING_ISSUES.to_owned());
                }
                view.footer = more.then(|| ListFooter {
                    text: copy::CANDIDATE_CAP_NOTE.to_owned(),
                    clear: false,
                });
            }
        }
        Some(Box::new(view))
    }
}
