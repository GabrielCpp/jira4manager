use std::borrow::Cow;

use jira_api::{IssueRow, JiraError, format_jira_time, parse_jira_time};

use super::membership::{Joining, ParentEnd, parent_save, under};
use super::option_list::{show_state, single_view};
use super::{AppModel, Candidates, Cmd, Msg, Place};
use crate::copy;
use crate::snapshot::{Intent, IssueOption, ListFooter, ListRowView, ListView, RowGroup};
use crate::state::attach::{AttachPicker, Candidate, CandidateRead, may_attach, offered};
use crate::state::detail_pane::PARENT_ID;
use crate::state::epic_list::EpicPane;
use crate::state::highlight;
use crate::state::membership::ParentMove;
use crate::state::message::Toast;
use crate::state::option_list::ListState;

const LOOSE: RowGroup = RowGroup {
    id: "loose",
    name: Cow::Borrowed(copy::IN_NO_EPIC),
};
const ELSEWHERE: RowGroup = RowGroup {
    id: "elsewhere",
    name: Cow::Borrowed(copy::IN_ANOTHER_EPIC),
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
            status: None,
            from,
        }),
        trailing: None,
        mark: None,
    }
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
        let Some((project, epic)) = self.child_target() else {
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

    fn settle_attach_highlight(&mut self) {
        let held = self.picker().and_then(|picker| picker.highlight.as_deref());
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
        self.settle_attach_highlight();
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
        let Some(target) = self
            .pane
            .as_ref()
            .filter(|pane| pane.key == epic)
            .map(|pane| self.epic_ref(pane))
        else {
            return Vec::new();
        };
        let Ok(pending) = serde_json::to_value(&target) else {
            return Vec::new();
        };
        let key = row.key.clone();
        let former = row.fields.parent.clone();
        let moved = under(row, Some(target));
        let save = parent_save(self.next_generation(), pending);
        self.begin_save(&key, PARENT_ID, save);
        self.parent_moves.insert(
            key.clone(),
            ParentMove {
                project: project.to_owned(),
                to: Some(epic.clone()),
                former: former.clone(),
                row: moved.clone(),
                confirmed_at: None,
                focus_put: None,
            },
        );
        self.shift_member(
            project,
            &key,
            former
                .as_ref()
                .map(|parent| (parent.key.as_str(), &row.fields.status)),
            Some((&epic, &moved, Joining::New)),
        );
        vec![Cmd::AttachChild {
            epoch: self.epoch,
            key,
            epic,
        }]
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
        self.settle_attach_highlight();
    }

    fn attach_sent(&mut self, key: &str, result: Result<(), JiraError>) -> Vec<Cmd> {
        let Some(attach) = self
            .parent_moves
            .get_mut(key)
            .filter(|moving| moving.to.is_some())
        else {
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
        let Some(epic) = self.undo_move(key).and_then(|moving| moving.to) else {
            return Vec::new();
        };
        self.pin_listed(key, listed);
        let text = self.without_token(copy::attach_refused(key, &epic, &error));
        self.save_failed(key, text)
    }

    fn membership_read(&mut self, key: &str, result: Result<IssueRow, JiraError>) -> Vec<Cmd> {
        let listed = self.row_matches(key);
        let Some(attach) = self.end_move(key) else {
            return Vec::new();
        };
        let Some(epic) = attach.to.as_deref() else {
            return Vec::new();
        };
        let sent = attach.confirmed_at.unwrap_or(self.now);
        let (end, toast) = match result {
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
                    Some((epic, &from)),
                    parent
                        .as_ref()
                        .map(|parent| (parent.key.as_str(), &moved, Joining::New)),
                );
                let added = parent.as_ref().is_some_and(|parent| parent.key == epic);
                let toast = added.then(|| Toast::added(copy::attach_added(key, epic)));
                let end = ParentEnd {
                    parent,
                    status: Some(status),
                    updated,
                    confirmed: true,
                };
                (end, toast)
            }
            Err(error) => {
                let line = copy::attach_unconfirmed(key, epic, &error);
                let toast = Toast::unconfirmed(self.without_token(line));
                let end = ParentEnd {
                    parent: attach.row.fields.parent.clone(),
                    status: None,
                    updated: sent,
                    confirmed: false,
                };
                (end, Some(toast))
            }
        };
        let mut cmds = self.settle_parent_end(key, end);
        self.pin_listed(key, listed);
        cmds.extend(self.reread_epics_after(key, PARENT_ID));
        if let Some(toast) = toast {
            cmds.extend(self.post(toast));
        }
        cmds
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
        let mut view = single_view(&format!("attach-{}", picker.opened), &title, rows);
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
