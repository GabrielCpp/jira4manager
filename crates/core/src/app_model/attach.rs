use jira_api::{
    IssueQuery, IssueRow, JiraError, ParentRef, PortScope, format_jira_time, parse_jira_time,
};

use super::issue_lists::refused_view;
use super::list_end::{added_among, candidates_end, page_cmds};
use super::membership::{Joining, ParentEnd, parent_save, under};
use super::{AppModel, Cmd, Msg, PageQuery, Place};
use crate::copy;
use crate::snapshot::{CandidateRow, CandidatesView, Intent, ListEnd, ListId, TextBoxView};
use crate::state::attach::{
    AttachPicker, Candidate, CandidateTypes, first_page_in, may_attach, press_reach, sift,
};
use crate::state::detail_pane::{PARENT_ID, Pane};
use crate::state::epic_list::EpicPane;
use crate::state::filtered::Filtered;
use crate::state::highlight;
use crate::state::issue_filter::IssueFilter;
use crate::state::issue_list::RowValue;
use crate::state::issue_lists::FilterState;
use crate::state::kept_list::{KeptList, Paged};
use crate::state::membership::{ParentMove, parent_since};
use crate::state::message::Toast;
use crate::state::paged_list::{Ask, PageAnswer, Phase};

fn tokens(candidates: &[Candidate<'_>]) -> Vec<String> {
    candidates
        .iter()
        .map(|candidate| candidate.row.key.clone())
        .collect()
}

fn row_view(candidate: Candidate<'_>, highlight: Option<&str>) -> CandidateRow {
    let Candidate { row, from } = candidate;
    let kind = row
        .fields
        .issuetype
        .as_ref()
        .map(|kind| kind.name.clone())
        .unwrap_or_default();
    CandidateRow {
        key: row.key.clone(),
        kind,
        summary: row.fields.summary.clone(),
        from: from.map(str::to_owned),
        label: copy::candidate_label(&row.key, &row.fields.summary, from),
        highlighted: highlight == Some(row.key.as_str()),
    }
}

pub(super) struct Landing<'a> {
    pub generation: u64,
    pub asked: u64,
    pub token: Option<&'a str>,
    pub result: PageAnswer,
}

impl AppModel {
    pub(super) fn attach_intent(&mut self, intent: Intent) -> Vec<Cmd> {
        if self.place != Place::Main {
            return Vec::new();
        }
        match intent {
            Intent::OpenAttachPicker => return self.open_attach_picker(),
            Intent::MoveAttachHighlight { down } => self.move_attach_highlight(down),
            Intent::HighlightCandidate { key } => self.highlight_candidate(key),
            Intent::ChooseAttachHighlight => return self.choose_attach_highlight(),
            Intent::ChooseAttachRow { token } => return self.choose_attach_row(&token),
            Intent::CloseAttachPicker => return self.drop_picker(),
            Intent::SetCandidateText { text } => return self.set_candidate_text(&text),
            Intent::ClearCandidateText => return self.clear_candidate_text(),
            Intent::TryCandidatesAgain => return self.send_candidate_text(),
            _ => {}
        }
        Vec::new()
    }

    pub(super) fn attach_answered(&mut self, answer: Msg) -> Vec<Cmd> {
        match answer {
            Msg::CandidateTypesRead {
                epoch,
                project,
                serial,
                result,
            } if self.in_main(epoch) && self.current.as_deref() == Some(project.as_str()) => {
                self.candidate_types_read(&project, serial, self.token_hidden(result))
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

    pub(super) fn picker(&self) -> Option<&AttachPicker> {
        self.epic_pane.as_ref()?.picker.as_ref()
    }

    pub(super) fn picker_mut(&mut self) -> Option<&mut AttachPicker> {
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
        let mut cmds = self.drop_picker();
        let known = self.standard_types.get(&project).cloned();
        if let Some(pane) = self.epic_pane.as_mut() {
            let mut picker = AttachPicker::open(&epic, &project, serial);
            if let Some(ids) = known {
                picker.types = CandidateTypes::Known(ids);
            }
            pane.picker = Some(picker);
        }
        cmds.extend(self.start_candidates());
        cmds
    }

    pub(super) fn drop_picker(&mut self) -> Vec<Cmd> {
        let held = self
            .epic_pane
            .as_mut()
            .is_some_and(|pane| pane.picker.take().is_some());
        if held {
            vec![Cmd::StopList {
                list: ListId::AddExisting,
            }]
        } else {
            Vec::new()
        }
    }

    fn types_cmd(&mut self) -> Vec<Cmd> {
        let serial = self.next_generation();
        let Some(picker) = self.picker_mut() else {
            return Vec::new();
        };
        picker.serial = serial;
        picker.types = CandidateTypes::Asking;
        let project = picker.project.clone();
        let Some(project_id) = self.project_id(&project) else {
            if let Some(picker) = self.picker_mut() {
                picker.types = CandidateTypes::Failed;
            }
            return Vec::new();
        };
        vec![Cmd::ReadCandidateTypes {
            epoch: self.epoch,
            project,
            project_id,
            serial,
        }]
    }

    fn start_candidates(&mut self) -> Vec<Cmd> {
        let known = self
            .picker()
            .is_some_and(|picker| picker.type_ids().is_some());
        if !known {
            return self.types_cmd();
        }
        let generation = self.next_generation();
        let Some(picker) = self.picker_mut() else {
            return Vec::new();
        };
        let Some(query) = picker.asked() else {
            picker.list = Some(KeptList::settled(none_asked(&picker.project), generation));
            return Vec::new();
        };
        let (list, asks) = KeptList::started_with(query, generation, press_reach());
        picker.list = Some(list);
        self.candidates_cmds(asks)
    }

    fn candidate_types_read(
        &mut self,
        project: &str,
        serial: u64,
        result: Result<Vec<String>, JiraError>,
    ) -> Vec<Cmd> {
        if self.picker().is_none_or(|picker| picker.serial != serial) {
            return Vec::new();
        }
        let Ok(ids) = result else {
            if let Some(picker) = self.picker_mut() {
                picker.types = CandidateTypes::Failed;
            }
            return Vec::new();
        };
        if !ids.is_empty() {
            self.standard_types.insert(project.to_owned(), ids.clone());
        }
        if let Some(picker) = self.picker_mut() {
            picker.types = CandidateTypes::Known(ids);
        }
        self.start_candidates()
    }

    pub(super) fn candidates_cmds(&self, asks: Vec<Ask>) -> Vec<Cmd> {
        let (Some(project), Some(list)) = (
            self.current.as_deref(),
            self.picker().and_then(|picker| picker.list.as_ref()),
        ) else {
            return Vec::new();
        };
        page_cmds(
            (self.epoch, project),
            ListId::AddExisting,
            self.generation,
            asks,
            |generation| {
                list.query_of(generation)
                    .cloned()
                    .map(|query| PageQuery::Candidates(Box::new(query)))
            },
        )
    }

    pub(super) fn restart_candidates(&mut self) -> Vec<Cmd> {
        let Some(known) = self.picker().map(|picker| picker.type_ids().is_some()) else {
            return Vec::new();
        };
        if !known {
            return self.types_cmd();
        }
        let mut counter = self.generation;
        let mut next = || {
            counter += 1;
            counter
        };
        let generation = next();
        let Some(picker) = self.picker_mut() else {
            return Vec::new();
        };
        let asks = match (picker.asked(), picker.list.as_mut()) {
            (Some(query), Some(list)) => {
                list.restart_with(query, generation, &mut next, press_reach())
            }
            (Some(query), None) => {
                let (list, asks) = KeptList::started_with(query, generation, press_reach());
                picker.list = Some(list);
                asks
            }
            (None, _) => {
                picker.list = Some(KeptList::settled(none_asked(&picker.project), generation));
                Vec::new()
            }
        };
        self.generation = counter;
        self.candidates_cmds(asks)
    }

    pub(super) fn refresh_candidates(&mut self) -> Vec<Cmd> {
        let Some(picker) = self.picker_mut() else {
            return Vec::new();
        };
        let sent = picker.sent();
        picker.run.refresh(&sent);
        picker.pause.stop();
        self.restart_candidates()
    }

    pub(super) fn press_candidates_end(&mut self) -> Vec<Cmd> {
        if self.place != Place::Main {
            return Vec::new();
        }
        let Some(picker) = self.picker() else {
            return Vec::new();
        };
        if picker.run.dimmed() {
            return Vec::new();
        }
        match picker.types {
            CandidateTypes::Failed => return self.types_cmd(),
            CandidateTypes::Asking => return Vec::new(),
            CandidateTypes::Known(_) => {}
        }
        let Some(list) = self.picker_mut().and_then(|picker| picker.list.as_mut()) else {
            return Vec::new();
        };
        if list.restart.is_none()
            && (list.refresh_failed || matches!(list.shown.phase, Phase::FailedEmpty { .. }))
        {
            return self.restart_candidates();
        }
        let asks = list.press();
        self.candidates_cmds(asks)
    }

    fn sift_candidates(&self, rows: Vec<IssueRow>, epic: &str, asked: u64) -> Vec<IssueRow> {
        let written = |key: &str| {
            let value = self
                .kept
                .get(key)
                .and_then(|ends| parent_since(ends, asked))?;
            match value {
                RowValue::Parent(parent) => Some(parent),
                _ => None,
            }
        };
        sift(rows, epic, written, |key| self.parent_writing(key))
    }

    pub(super) fn candidates_page(
        &mut self,
        (epoch, project): (u64, &str),
        landing: Landing<'_>,
    ) -> Vec<Cmd> {
        let Landing {
            generation,
            asked,
            token,
            result,
        } = landing;
        if !self.in_project(epoch, project) {
            return Vec::new();
        }
        let Some(epic) = self
            .picker()
            .filter(|picker| picker.list.is_some())
            .map(|picker| picker.epic.clone())
        else {
            return Vec::new();
        };
        let error = result.as_ref().err().cloned();
        let result = result.map(|(rows, next)| (self.sift_candidates(rows, &epic, asked), next));
        let next = self.generation + 1;
        let Some(picker) = self.picker_mut() else {
            return Vec::new();
        };
        let Some(list) = picker.list.as_mut() else {
            return Vec::new();
        };
        let Some(paged) = list.page_to_goal(generation, token, result) else {
            return Vec::new();
        };
        let state = picker.run.state();
        let filtering = state == FilterState::Filtering;
        let mut failed = false;
        let mut refused = None;
        let asks = match paged {
            Paged::Shown(asks) => {
                if filtering && first_page_in(&list.shown) {
                    picker.run.landed();
                } else if filtering && matches!(list.shown.phase, Phase::FailedEmpty { .. }) {
                    refused = error;
                }
                asks
            }
            Paged::Restart(asks) => {
                let waiting = matches!(state, FilterState::Waiting { .. });
                if !waiting && picker.land_restart() && filtering {
                    picker.run.landed();
                }
                asks
            }
            Paged::RestartFailed { .. } if filtering => {
                refused = error;
                failed = true;
                list.drop_restart(next)
            }
            Paged::RestartFailed { .. } => {
                list.fail_restart(next);
                failed = true;
                Vec::new()
            }
        };
        let unrefused_failure = failed && refused.is_none();
        if let Some(error) = refused
            && let Some(picker) = self.picker_mut()
        {
            picker.run.refuse(copy::filter_refusal_line(&error));
        }
        if failed {
            self.generation = next;
        }
        if unrefused_failure && let Some((activity, _)) = self.live_epics() {
            activity.failed_since_start = true;
        }
        self.settle_attach_highlight();
        self.candidates_cmds(asks)
    }

    pub(super) fn settle_attach_highlight(&mut self) {
        let held = self.picker().and_then(|picker| picker.highlight.as_deref());
        let next = highlight::settle(&self.picker_tokens(), held);
        if let Some(picker) = self.picker_mut() {
            picker.highlight = next;
        }
    }

    fn highlight_candidate(&mut self, key: String) {
        if !self.picker_tokens().contains(&key) {
            return;
        }
        if let Some(picker) = self.picker_mut() {
            picker.highlight = Some(key);
        }
    }

    fn move_attach_highlight(&mut self, down: bool) {
        let tokens = self.picker_tokens();
        if let Some(picker) = self.picker_mut() {
            let next = highlight::moved(&tokens, picker.highlight.as_deref(), down);
            picker.highlight = next;
        }
    }

    fn choose_attach_highlight(&mut self) -> Vec<Cmd> {
        if self.picker().is_none_or(|picker| !picker.run.idle()) {
            return Vec::new();
        }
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
        let Some(type_ids) = picker.type_ids() else {
            return Vec::new();
        };
        let listed = picker.candidates(|key| self.parent_writing(key));
        let chosen = listed
            .iter()
            .find(|candidate| candidate.row.key == token)
            .filter(|candidate| may_attach(candidate.row, &picker.project, type_ids))
            .map(|candidate| candidate.row.clone());
        let Some(row) = chosen else {
            return Vec::new();
        };
        let next = highlight::after(&tokens(&listed), token);
        let (project, epic) = (picker.project.clone(), picker.epic.clone());
        let cmds = self.pick_child(&project, epic, &row);
        if let Some(picker) = self.picker_mut() {
            picker.highlight = next;
        }
        cmds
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

    fn candidate_returns(&mut self, restored: &IssueRow) {
        if let Some(picker) = self.picker_mut() {
            let own = restored
                .fields
                .parent
                .as_ref()
                .is_some_and(|parent| parent.key == picker.epic);
            if !own {
                picker.return_row(restored);
            }
        }
    }

    fn candidate_taken(&mut self, key: &str, epic: &str) {
        if let Some(picker) = self.picker_mut()
            && picker.epic == epic
        {
            picker.drop_row(key);
        }
    }

    fn candidate_parent(&mut self, row: &IssueRow, parent: Option<&ParentRef>) {
        let Some(picker) = self.picker_mut() else {
            return;
        };
        if parent.is_some_and(|parent| parent.key == picker.epic) {
            picker.drop_row(&row.key);
        } else {
            picker.drop_row(&row.key);
            picker.return_row(&under(row, parent.cloned()));
        }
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
        let Some((epic, restored)) = self
            .undo_move(key)
            .and_then(|moving| Some((moving.to.clone()?, under(&moving.row, moving.former))))
        else {
            return Vec::new();
        };
        self.candidate_returns(&restored);
        let text = self.without_token(copy::attach_refused(key, &epic, &error));
        self.save_failed(key, text)
    }

    fn membership_read(&mut self, key: &str, result: Result<IssueRow, JiraError>) -> Vec<Cmd> {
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
                self.candidate_parent(&attach.row, parent.as_ref());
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
                self.candidate_taken(key, epic);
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
        cmds.extend(self.reread_epics_after(key, PARENT_ID));
        if let Some(toast) = toast {
            cmds.extend(self.post(toast));
        }
        cmds
    }

    pub(super) fn candidates_view(
        &self,
        pane: &Pane,
        epic: &EpicPane,
    ) -> Option<Box<CandidatesView>> {
        let picker = epic.picker.as_ref()?;
        let candidates = picker.candidates(|key| self.parent_writing(key));
        let drawn: Vec<&str> = candidates
            .iter()
            .map(|candidate| candidate.row.key.as_str())
            .collect();
        let dimmed = picker.run.dimmed();
        let end = candidates_end(picker, drawn.len());
        let list = picker.list.as_ref();
        let waiting = matches!(end.as_ref().map(|view| &view.end), Some(ListEnd::Loading));
        let refresh_failed = list.is_some_and(|kept| kept.restart.is_none() && kept.refresh_failed);
        let failed_first = matches!(picker.types, CandidateTypes::Failed)
            || (refresh_failed && drawn.is_empty())
            || list.is_some_and(|kept| {
                kept.restart.is_none() && matches!(kept.shown.phase, Phase::FailedEmpty { .. })
            });
        let count = if dimmed {
            copy::FILTERING.to_owned()
        } else if failed_first {
            copy::NO_COUNT.to_owned()
        } else if waiting || list.is_none() {
            copy::LOADING.to_owned()
        } else {
            let whole = list.is_some_and(|kept| kept.shown.is_whole());
            copy::issues_counted(drawn.len(), !whole || refresh_failed)
        };
        let empty =
            list.filter(|kept| kept.shown.is_whole() && drawn.is_empty() && !refresh_failed);
        let filtered = empty.is_some_and(|kept| !kept.shown.query.filter.is_empty());
        let nothing = empty
            .filter(|_| !filtered)
            .map(|_| copy::NO_OPEN_ISSUE_TO_ADD.to_owned());
        let no_match = empty
            .filter(|_| filtered)
            .map(|_| copy::NO_MATCH.to_owned());
        let added = list.and_then(|kept| added_among(ListId::AddExisting, kept, &drawn));
        let named = pane.title.clone().unwrap_or_else(|| epic.key.clone());
        let rows = candidates
            .into_iter()
            .map(|candidate| row_view(candidate, picker.highlight.as_deref()))
            .collect();
        Some(Box::new(CandidatesView {
            epic: epic.key.clone(),
            opened: picker.opened,
            dialog: copy::add_existing_dialog(&named),
            title: copy::ADD_EXISTING_HEADING.to_owned(),
            count,
            count_quiet: list.is_some_and(KeptList::in_flight),
            rows,
            nothing,
            no_match,
            text: TextBoxView {
                text: picker.text.clone(),
                revision: picker.revision,
                enabled: true,
            },
            refused: refused_view(&picker.run, false),
            dimmed,
            end,
            added,
            landed: picker.landed,
        }))
    }
}

fn none_asked(project: &str) -> Filtered<IssueQuery> {
    Filtered::new(
        IssueQuery::new(project, &[], PortScope::Candidates),
        IssueFilter::default(),
    )
}
