use jira_api::{
    Board, CreateField, Created, IssueRow, IssueType, JiraError, NewIssue, RowFields, Status,
    TypeStatuses, format_jira_time,
};

use super::{AppModel, Cmd, Place, create_fields};
use crate::copy;
use crate::snapshot::{CreateView, Submit, TypeOption};
use crate::state::create::{CreateDialog, Load, Phase, SUMMARY_TARGET, Sent, board_kind};
use crate::state::groups::group_id;
use crate::state::issues::IssuesState;
use crate::state::pick_list::{PickAnswer, PickRead};

impl AppModel {
    pub(super) fn open_create(&mut self) -> Vec<Cmd> {
        if self.place != Place::Main || self.create.is_some() {
            return Vec::new();
        }
        let Some(project) = self.current.clone() else {
            return Vec::new();
        };
        let generation = self.next_generation();
        let name = self.project_name(&project);
        self.create = Some(CreateDialog::open(&project, &name, generation));
        vec![
            Cmd::LoadCreateTypes {
                epoch: self.epoch,
                project: project.clone(),
                generation,
            },
            Cmd::LoadLanding {
                epoch: self.epoch,
                project,
                generation,
            },
        ]
    }

    pub(super) fn close_create(&mut self) -> Vec<Cmd> {
        if self.create.as_ref().is_some_and(|dialog| !dialog.sending()) {
            self.create = None;
        }
        Vec::new()
    }

    fn live_create(&mut self, epoch: u64, generation: u64) -> Option<&mut CreateDialog> {
        if !self.in_main(epoch) {
            return None;
        }
        self.create
            .as_mut()
            .filter(|dialog| dialog.generation == generation)
    }

    pub(super) fn create_types_loaded(
        &mut self,
        epoch: u64,
        generation: u64,
        result: Result<Vec<IssueType>, JiraError>,
    ) -> Vec<Cmd> {
        let Some(dialog) = self.live_create(epoch, generation) else {
            return Vec::new();
        };
        match result {
            Ok(types) => {
                dialog.offer(types);
                let Some(type_id) = dialog.chosen.clone() else {
                    return Vec::new();
                };
                let read = dialog.start_fields_read();
                let project = dialog.project_key.clone();
                vec![Cmd::LoadCreateFields {
                    epoch,
                    project,
                    type_id,
                    generation,
                    read,
                }]
            }
            Err(error) => {
                dialog.types = Load::Failed(copy::answer_text(&error));
                Vec::new()
            }
        }
    }

    pub(super) fn create_fields_loaded(
        &mut self,
        epoch: u64,
        generation: u64,
        read: u64,
        result: Result<Vec<CreateField>, JiraError>,
    ) -> Vec<Cmd> {
        let Some(dialog) = self.live_create(epoch, generation) else {
            return Vec::new();
        };
        match result {
            Ok(fields) => dialog.hold_fields(read, &fields),
            Err(error) if read == dialog.fields_read => {
                dialog.fields = Load::Failed(copy::answer_text(&error));
            }
            Err(_) => {}
        }
        Vec::new()
    }

    pub(super) fn landing_loaded(
        &mut self,
        epoch: u64,
        generation: u64,
        boards: &Result<Vec<Board>, JiraError>,
        statuses: Result<Vec<TypeStatuses>, JiraError>,
    ) -> Vec<Cmd> {
        if let Some(dialog) = self.live_create(epoch, generation) {
            let kind = boards.as_ref().ok().and_then(|boards| board_kind(boards));
            dialog.hold_landing(kind, statuses.unwrap_or_default());
        }
        Vec::new()
    }

    pub(super) fn retry_create_read(&mut self) -> Vec<Cmd> {
        let epoch = self.epoch;
        let Some(dialog) = self.create.as_mut() else {
            return Vec::new();
        };
        let project = dialog.project_key.clone();
        let generation = dialog.generation;
        if matches!(dialog.types, Load::Failed(_)) {
            dialog.types = Load::Reading;
            return vec![Cmd::LoadCreateTypes {
                epoch,
                project,
                generation,
            }];
        }
        if matches!(dialog.fields, Load::Failed(_))
            && let Some(type_id) = dialog.chosen.clone()
        {
            let read = dialog.start_fields_read();
            return vec![Cmd::LoadCreateFields {
                epoch,
                project,
                type_id,
                generation,
                read,
            }];
        }
        Vec::new()
    }

    pub(super) fn choose_create_type(&mut self, id: &str) -> Vec<Cmd> {
        let epoch = self.epoch;
        let Some(dialog) = self.create.as_mut() else {
            return Vec::new();
        };
        let offered = dialog.offered().iter().any(|kind| kind.id == id);
        if !offered || dialog.sending() || dialog.chosen.as_deref() == Some(id) {
            return Vec::new();
        }
        dialog.chosen = Some(id.to_owned());
        dialog.clear_notices();
        let read = dialog.start_fields_read();
        vec![Cmd::LoadCreateFields {
            epoch,
            project: dialog.project_key.clone(),
            type_id: id.to_owned(),
            generation: dialog.generation,
            read,
        }]
    }

    fn editing_create(&mut self) -> Option<&mut CreateDialog> {
        self.create.as_mut().filter(|dialog| !dialog.sending())
    }

    pub(super) fn set_create_field_text(&mut self, id: &str, text: String) -> Vec<Cmd> {
        if let Some(dialog) = self.editing_create() {
            dialog.set_text(id, text);
        }
        Vec::new()
    }

    pub(super) fn choose_create_option(&mut self, id: &str, option: Option<&str>) -> Vec<Cmd> {
        if let Some(dialog) = self.editing_create() {
            dialog.choose(id, option);
        }
        Vec::new()
    }

    pub(super) fn toggle_create_option(&mut self, id: &str, option: &str) -> Vec<Cmd> {
        if let Some(dialog) = self.editing_create() {
            dialog.toggle(id, option);
        }
        Vec::new()
    }

    fn pick_read(&self, read: Option<PickRead>) -> Vec<Cmd> {
        let Some(dialog) = &self.create else {
            return Vec::new();
        };
        read.map(|read| Cmd::LoadPicks {
            epoch: self.epoch,
            generation: dialog.generation,
            read,
        })
        .into_iter()
        .collect()
    }

    pub(super) fn open_create_list(&mut self, id: &str) -> Vec<Cmd> {
        let read = self
            .editing_create()
            .and_then(|dialog| dialog.open_list(id));
        self.pick_read(read)
    }

    pub(super) fn retry_create_list(&mut self) -> Vec<Cmd> {
        let read = self.editing_create().and_then(CreateDialog::retry_list);
        self.pick_read(read)
    }

    pub(super) fn clear_create_list(&mut self) -> Vec<Cmd> {
        if let Some(dialog) = self.editing_create() {
            dialog.clear_list();
        }
        Vec::new()
    }

    pub(super) fn picks_loaded(
        &mut self,
        epoch: u64,
        generation: u64,
        serial: u64,
        result: Result<PickAnswer, JiraError>,
    ) -> Vec<Cmd> {
        if let Some(dialog) = self.live_create(epoch, generation) {
            dialog.hold_rows(serial, result.map_err(|error| copy::answer_text(&error)));
        }
        Vec::new()
    }

    pub(super) fn close_create_list(&mut self) -> Vec<Cmd> {
        if let Some(dialog) = self.create.as_mut() {
            dialog.close_list();
        }
        Vec::new()
    }

    pub(super) fn set_create_list_search(&mut self, text: &str) -> Vec<Cmd> {
        let read = self
            .editing_create()
            .and_then(|dialog| dialog.set_list_search(text));
        self.pick_read(read)
    }

    pub(super) fn move_create_list_highlight(&mut self, down: bool) -> Vec<Cmd> {
        if let Some(dialog) = self.editing_create() {
            dialog.move_list_highlight(down);
        }
        Vec::new()
    }

    pub(super) fn choose_create_list_highlight(&mut self) -> Vec<Cmd> {
        if let Some(dialog) = self.editing_create() {
            dialog.choose_highlighted();
        }
        Vec::new()
    }

    pub(super) fn choose_create_list_row(&mut self, token: &str) -> Vec<Cmd> {
        if let Some(dialog) = self.editing_create() {
            dialog.choose_row(token);
        }
        Vec::new()
    }

    pub(super) fn set_create_summary(&mut self, text: String) -> Vec<Cmd> {
        if let Some(dialog) = self.editing_create() {
            dialog.summary = text;
            dialog.marked = false;
        }
        Vec::new()
    }

    pub(super) fn set_create_description(&mut self, text: String) -> Vec<Cmd> {
        if let Some(dialog) = self.editing_create() {
            dialog.description = text;
        }
        Vec::new()
    }

    pub(super) fn submit_create(&mut self) -> Vec<Cmd> {
        let epoch = self.epoch;
        let Some(dialog) = self.create.as_mut() else {
            return Vec::new();
        };
        if !dialog.can_create() {
            return Vec::new();
        }
        dialog.close_list();
        let blank = dialog.summary.trim().is_empty();
        let marks = dialog.check();
        if blank || !marks.is_empty() {
            let target = if blank {
                SUMMARY_TARGET.to_owned()
            } else {
                marks.first().map(|(id, _)| id.clone()).unwrap_or_default()
            };
            dialog.marked = blank;
            dialog.marks = marks.into_iter().collect();
            dialog.phase = Phase::Idle;
            dialog.ask_focus(&target);
            return Vec::new();
        }
        let Some(issue) = dialog.request() else {
            return Vec::new();
        };
        dialog.marked = false;
        dialog.marks.clear();
        dialog.phase = Phase::Sending(Box::new(issue.clone()));
        vec![Cmd::CreateIssue {
            epoch,
            generation: dialog.generation,
            issue,
        }]
    }

    pub(super) fn issue_created(
        &mut self,
        epoch: u64,
        generation: u64,
        result: Result<Created, JiraError>,
    ) -> Vec<Cmd> {
        let Some(dialog) = self.live_create(epoch, generation) else {
            return Vec::new();
        };
        let created = match result {
            Ok(created) => created,
            Err(error) => {
                dialog.phase = Phase::Failed(copy::answer_text(&error));
                return Vec::new();
            }
        };
        let Some(dialog) = self.create.take() else {
            return Vec::new();
        };
        let Phase::Sending(sent) = &dialog.phase else {
            return Vec::new();
        };
        let key = created.key;
        let known = dialog.start_status().cloned();
        let extras = dialog.sent(sent);
        let row = created_row(&dialog, sent, &extras, &key, known.clone(), self.now);
        let placed = known.is_some()
            && row
                .clone()
                .is_some_and(|row| self.insert_created(&dialog.project_key, row));
        self.last_created = row;
        let hidden = placed && !self.visible_keys().contains(&key);
        let text = match (&extras.sprint, hidden) {
            (Some(sprint), true) => copy::created_in_sprint_hidden(&key, sprint),
            (Some(sprint), false) => copy::created_in_sprint(&key, sprint),
            (None, true) => copy::created_hidden(&key),
            (None, false) => copy::created_toast(&key),
        };
        let (generation, duration) = self.messages.show_created(text, &key);
        vec![Cmd::StartTimer {
            generation,
            duration,
        }]
    }

    pub(super) fn open_created(&mut self, key: &str) -> Vec<Cmd> {
        if self.place != Place::Main {
            return Vec::new();
        }
        self.messages.clear();
        self.open_issue(key)
    }

    fn insert_created(&mut self, project: &str, row: IssueRow) -> bool {
        let Some(load) = self.issues.as_mut() else {
            return false;
        };
        if load.project != project {
            return false;
        }
        let IssuesState::Listing(listing) = &mut load.state else {
            return false;
        };
        let Some(memory) = self.memories.get_mut(project) else {
            return false;
        };
        if listing.is_skeleton(memory) {
            return false;
        }
        if let Some(refresh) = listing.refresh.as_mut() {
            refresh.created.push(row.clone());
        }
        let type_id = row
            .fields
            .issuetype
            .as_ref()
            .map(|kind| kind.id.clone())
            .unwrap_or_default();
        let category = memory.statuses.category(&type_id, &row.fields.status.name);
        memory
            .collapsed
            .remove(&group_id(category, &row.fields.status.name));
        memory.open.insert_created(row)
    }

    pub(super) fn create_view(dialog: &CreateDialog) -> CreateView {
        CreateView {
            revision: dialog.generation,
            project_key: dialog.project_key.clone(),
            project_name: dialog.project_name.clone(),
            line: dialog.line(),
            types: dialog
                .offered()
                .iter()
                .map(|kind| TypeOption {
                    id: kind.id.clone(),
                    name: kind.name.clone(),
                    selected: dialog.chosen.as_deref() == Some(kind.id.as_str()),
                })
                .collect(),
            none: dialog
                .none_offered()
                .then(|| copy::offers_no_standard_type(&dialog.project_key)),
            loading: dialog.loading(),
            load_error: dialog.load_error().map(str::to_owned),
            fields: create_fields::field_list(dialog),
            list: create_fields::list_view(dialog),
            values_revision: dialog.values_revision,
            focus: dialog.focus.clone(),
            description_visible: dialog.description_visible(),
            mark: dialog.mark_text(),
            landing: dialog.landing(),
            error: match &dialog.phase {
                Phase::Failed(text) => Some(text.clone()),
                Phase::Idle | Phase::Sending(_) => None,
            },
            submit: if dialog.sending() {
                Submit::Busy
            } else if dialog.can_create() {
                Submit::Available
            } else {
                Submit::Unavailable
            },
        }
    }
}

fn created_row(
    dialog: &CreateDialog,
    sent: &NewIssue,
    extras: &Sent,
    key: &str,
    status: Option<Status>,
    now: i64,
) -> Option<IssueRow> {
    let kind = dialog
        .offered()
        .iter()
        .find(|kind| kind.id == sent.type_id)?
        .clone();
    Some(IssueRow {
        key: key.to_owned(),
        fields: RowFields {
            summary: sent.summary.clone(),
            status: status.unwrap_or(Status {
                id: String::new(),
                name: String::new(),
                status_category: None,
            }),
            issuetype: Some(kind),
            priority: dialog.sent_priority(sent),
            assignee: extras.assignee.clone(),
            parent: extras.parent.clone(),
            labels: extras.labels.clone(),
            updated: format_jira_time(now),
        },
    })
}
