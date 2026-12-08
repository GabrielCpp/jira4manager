use jira_api::{
    Board, CreateField, Created, IssueRow, IssueType, JiraError, NewIssue, RowFields, Status,
    TypeStatuses, format_jira_time,
};

use super::{AppModel, Cmd, Msg, NewRow, PickOwner, Place, create_fields, timer};
use crate::copy;
use crate::snapshot::{CreateReturn, CreateView, Intent, Opens, Submit, TypeOption, ViewKind};
use crate::state::create::{
    ChildOf, CreateDialog, DESCRIPTION_TARGET, Load, Phase, Purpose, Route, SUBMIT_TARGET,
    SUMMARY_TARGET, Sent, board_kind, create_path,
};
use crate::state::field_value::Pick;
use crate::state::groups::{Category, group_id};
use crate::state::issues::IssuesState;
use crate::state::messages::Toast;
use crate::state::pick_list::{PickAnswer, PickRead};

impl AppModel {
    pub(super) fn open_create(&mut self) -> Vec<Cmd> {
        let Some(target) = self.create_target() else {
            return Vec::new();
        };
        let epic = self
            .filters
            .values
            .single_epic()
            .map(|(key, summary)| Pick::epic(key, summary));
        let dialog = CreateDialog::open(&target.key, &target.id, &target.name, target.generation)
            .starting_parent(epic);
        self.open_project_dialog(dialog)
    }

    pub(super) fn open_child_create(&mut self, opener: Option<String>) -> Vec<Cmd> {
        let Some((epic, summary)) = self.child_entry() else {
            return Vec::new();
        };
        let Some(target) = self.create_target() else {
            return Vec::new();
        };
        let child = ChildOf {
            epic: Pick::epic(&epic, &summary),
            view: self.view,
        };
        let dialog = CreateDialog::for_child(
            &target.key,
            &target.id,
            &target.name,
            target.generation,
            child,
            opener,
        );
        self.open_project_dialog(dialog)
    }

    fn create_target(&mut self) -> Option<CreateTarget> {
        if self.place != Place::Main || self.create.is_some() {
            return None;
        }
        let key = self.current.clone()?;
        let id = self.project_id(&key)?;
        let name = self.project_name(&key);
        Some(CreateTarget {
            key,
            id,
            name,
            generation: self.next_generation(),
        })
    }

    fn open_project_dialog(&mut self, dialog: CreateDialog) -> Vec<Cmd> {
        let project = dialog.project_key.clone();
        let generation = dialog.generation;
        self.create = Some(dialog);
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

    pub(super) fn open_epic_create(&mut self, opener: Option<String>) -> Vec<Cmd> {
        if self.view != ViewKind::Epics {
            return Vec::new();
        }
        let Some(kind) = self
            .current
            .as_ref()
            .and_then(|project| self.epic_kinds.get(project))
            .cloned()
            .flatten()
        else {
            return Vec::new();
        };
        let Some(target) = self.create_target() else {
            return Vec::new();
        };
        let type_id = kind.id.clone();
        let mut dialog = CreateDialog::for_epic(
            &target.key,
            &target.id,
            &target.name,
            target.generation,
            kind,
            opener,
        );
        let read = dialog.start_fields_read();
        self.create = Some(dialog);
        vec![Cmd::LoadCreateFields {
            epoch: self.epoch,
            project: target.key,
            type_id,
            generation: target.generation,
            read,
        }]
    }

    pub(super) fn close_create(&mut self) -> Vec<Cmd> {
        if let Some(dialog) = self.create.take_if(|dialog| !dialog.sending())
            && dialog.purpose != Purpose::Issue
        {
            self.return_from_create(dialog.opener, None);
        }
        Vec::new()
    }

    fn return_from_create(&mut self, opener: Option<String>, created: Option<String>) {
        let serial = self.next_generation();
        self.create_return = Some(CreateReturn {
            serial,
            opener,
            created,
        });
    }

    fn epic_created(&mut self, dialog: CreateDialog, key: String) -> Vec<Cmd> {
        let project = dialog.project_key;
        let here = self.view == ViewKind::Epics && self.current.as_deref() == Some(&project);
        self.return_from_create(dialog.opener.filter(|_| here), here.then(|| key.clone()));
        let text = if here {
            copy::created_toast(&key)
        } else {
            copy::created_in_project(&key, &project)
        };
        let toast = Toast::created_epic(text, &project, &key);
        let mut cmds = vec![Cmd::ReadNewRow {
            epoch: self.epoch,
            project,
            key,
            of: NewRow::Epic,
        }];
        cmds.extend(self.post(toast));
        cmds
    }

    fn child_created(
        &mut self,
        dialog: CreateDialog,
        sprint: Option<&str>,
        key: String,
    ) -> Vec<Cmd> {
        let Some(child) = dialog.child else {
            return Vec::new();
        };
        let project = dialog.project_key;
        let epic = child.epic.token;
        let here = self.view == child.view
            && self.current.as_deref() == Some(&project)
            && self.pane_shows(&epic);
        self.return_from_create(dialog.opener.filter(|_| here), None);
        self.forget_running_count(&project, &epic);
        let text = sprint.map_or_else(
            || copy::created_toast(&key),
            |sprint| copy::created_in_sprint(&key, sprint),
        );
        let toast = Toast::created_child(
            text,
            Opens::Child {
                project: project.clone(),
                view: child.view,
                epic: epic.clone(),
                key: key.clone(),
            },
        );
        let mut cmds = vec![Cmd::ReadNewRow {
            epoch: self.epoch,
            project,
            key,
            of: NewRow::Child { epic },
        }];
        cmds.extend(self.post(toast));
        cmds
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
            Ok(types) if dialog.purpose == Purpose::Child => {
                dialog.hold_creatable(types);
                self.load_child_screens()
            }
            Ok(types) => {
                dialog.offer(types);
                self.load_chosen_fields()
            }
            Err(error) => {
                dialog.types = Load::Failed(copy::answer_text(&error));
                Vec::new()
            }
        }
    }

    fn load_chosen_fields(&mut self) -> Vec<Cmd> {
        let epoch = self.epoch;
        let Some(dialog) = self.create.as_mut() else {
            return Vec::new();
        };
        let Some(type_id) = dialog.chosen.clone() else {
            return Vec::new();
        };
        let read = dialog.start_fields_read();
        vec![Cmd::LoadCreateFields {
            epoch,
            project: dialog.project_key.clone(),
            type_id,
            generation: dialog.generation,
            read,
        }]
    }

    fn load_child_screens(&mut self) -> Vec<Cmd> {
        let epoch = self.epoch;
        let Some((project, generation, creatable)) = self.create.as_ref().and_then(|dialog| {
            Some((
                dialog.project_key.clone(),
                dialog.generation,
                dialog.creatable()?.to_vec(),
            ))
        }) else {
            return Vec::new();
        };
        let Some(project_id) = self.project_id(&project) else {
            return Vec::new();
        };
        if let Some(dialog) = self.create.as_mut() {
            dialog.types = Load::Reading;
        }
        vec![Cmd::LoadChildScreens {
            epoch,
            project,
            project_id,
            generation,
            creatable,
        }]
    }

    pub(super) fn child_screens_loaded(
        &mut self,
        epoch: u64,
        generation: u64,
        result: Result<Vec<(IssueType, Vec<CreateField>)>, JiraError>,
    ) -> Vec<Cmd> {
        if let Some(dialog) = self.live_create(epoch, generation) {
            match result {
                Ok(screens) => dialog.offer_screens(screens),
                Err(error) => dialog.types = Load::Failed(copy::answer_text(&error)),
            }
        }
        Vec::new()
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
            Ok(fields) if dialog.loses_parent(read, &fields) => {
                dialog.clear_notices();
                dialog.drop_chosen();
                return self.load_chosen_fields();
            }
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
        if matches!(dialog.types, Load::Failed(_)) {
            if dialog.creatable().is_some() {
                return self.load_child_screens();
            }
            dialog.types = Load::Reading;
            return vec![Cmd::LoadCreateTypes {
                epoch,
                project: dialog.project_key.clone(),
                generation: dialog.generation,
            }];
        }
        if matches!(dialog.fields, Load::Failed(_)) {
            return self.load_chosen_fields();
        }
        Vec::new()
    }

    pub(super) fn choose_create_type(&mut self, id: &str) -> Vec<Cmd> {
        let Some(dialog) = self.create.as_mut() else {
            return Vec::new();
        };
        let offered = dialog.offered().iter().any(|kind| kind.id == id);
        if !offered || dialog.sending() || dialog.chosen.as_deref() == Some(id) {
            return Vec::new();
        }
        dialog.chosen = Some(id.to_owned());
        dialog.clear_notices();
        self.load_chosen_fields()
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

    pub(super) fn create_answered(&mut self, answer: Msg) -> Vec<Cmd> {
        match answer {
            Msg::CreateTypesLoaded {
                epoch,
                generation,
                result,
            } => self.create_types_loaded(epoch, generation, self.token_hidden(result)),
            Msg::CreateFieldsLoaded {
                epoch,
                generation,
                read,
                result,
            } => self.create_fields_loaded(epoch, generation, read, self.token_hidden(result)),
            Msg::PicksLoaded {
                epoch,
                owner,
                serial,
                result,
            } => self.picks_loaded(epoch, owner, serial, self.token_hidden(result)),
            Msg::LandingLoaded {
                epoch,
                generation,
                boards,
                statuses,
            } => self.landing_loaded(epoch, generation, &boards, statuses),
            Msg::IssueCreated {
                epoch,
                generation,
                result,
            } => self.issue_created(epoch, generation, self.token_hidden(result)),
            Msg::ChildScreensLoaded {
                epoch,
                generation,
                result,
            } => self.child_screens_loaded(epoch, generation, self.token_hidden(result)),
            _ => Vec::new(),
        }
    }

    pub(super) fn create_intent(&mut self, intent: Intent) -> Vec<Cmd> {
        match intent {
            Intent::OpenCreate => self.open_create(),
            Intent::CloseCreate => self.close_create(),
            Intent::ChooseCreateType { id } => self.choose_create_type(&id),
            Intent::SetCreateSummary { text } => self.set_create_summary(text),
            Intent::SetCreateDescription { text } => self.set_create_description(text),
            Intent::SetCreateFieldText { id, text } => self.set_create_field_text(&id, text),
            Intent::ChooseCreateOption { id, option } => {
                self.choose_create_option(&id, option.as_deref())
            }
            Intent::ToggleCreateOption { id, option } => self.toggle_create_option(&id, &option),
            Intent::OpenCreateList { id } => self.open_create_list(&id),
            Intent::CloseCreateList => self.close_create_list(),
            Intent::SetCreateListSearch { text } => self.set_create_list_search(&text),
            Intent::RetryCreateList => self.retry_create_list(),
            Intent::ClearCreateList => self.clear_create_list(),
            Intent::MoveCreateListHighlight { down } => self.move_create_list_highlight(down),
            Intent::ChooseCreateListHighlight => self.choose_create_list_highlight(),
            Intent::ChooseCreateListRow { token } => self.choose_create_list_row(&token),
            Intent::SubmitCreate => self.submit_create(),
            Intent::RetryCreateRead => self.retry_create_read(),
            Intent::OpenCreated { key } => self.open_created(&key),
            _ => Vec::new(),
        }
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
            owner: PickOwner::Create(dialog.generation),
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
        owner: PickOwner,
        serial: u64,
        result: Result<PickAnswer, JiraError>,
    ) -> Vec<Cmd> {
        let result = result.map_err(|error| copy::answer_text(&error));
        match owner {
            PickOwner::Create(generation) => {
                if let Some(dialog) = self.live_create(epoch, generation) {
                    dialog.hold_rows(serial, result);
                }
            }
            PickOwner::Pane(generation) => {
                self.hold_property_rows(epoch, generation, serial, result);
            }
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
            dialog.marks.remove(SUMMARY_TARGET);
        }
        Vec::new()
    }

    pub(super) fn set_create_description(&mut self, text: String) -> Vec<Cmd> {
        if let Some(dialog) = self.editing_create() {
            dialog.description = text;
            dialog.marks.remove(DESCRIPTION_TARGET);
        }
        Vec::new()
    }

    pub(super) fn submit_create(&mut self) -> Vec<Cmd> {
        let epoch = self.epoch;
        let site = self.session.as_ref().map(|session| session.site.clone());
        let Some(dialog) = self.create.as_mut() else {
            return Vec::new();
        };
        match dialog.route() {
            Route::Unavailable | Route::Busy => Vec::new(),
            Route::Browser => {
                let (Some(site), Some(type_id)) = (site, dialog.chosen.clone()) else {
                    return Vec::new();
                };
                dialog.close_list();
                dialog.clear_notices();
                let url = site.url(&create_path(&dialog.project_id, &type_id));
                dialog.handed.push(url.clone());
                dialog.last_address = Some(url.clone());
                vec![Cmd::OpenUrl(url)]
            }
            Route::Create => {
                dialog.close_list();
                dialog.clear_notices();
                let marks = dialog.press_marks();
                if let Some((target, _)) = marks.first() {
                    let target = target.clone();
                    dialog.marks = marks.into_iter().collect();
                    dialog.ask_focus(&target);
                    return Vec::new();
                }
                let Some(issue) = dialog.request() else {
                    return Vec::new();
                };
                dialog.phase = Phase::Sending(Box::new(issue.clone()));
                vec![Cmd::CreateIssue {
                    epoch,
                    generation: dialog.generation,
                    issue,
                }]
            }
        }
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
            Err(JiraError::Status {
                code: 400,
                messages,
                fields,
            }) => {
                let target = dialog.refuse(messages, fields);
                dialog.ask_focus(target.as_deref().unwrap_or(SUBMIT_TARGET));
                return Vec::new();
            }
            Err(error) => {
                dialog.fail(&error);
                return Vec::new();
            }
        };
        let Some(dialog) = self.create.take() else {
            return Vec::new();
        };
        let Phase::Sending(sent) = &dialog.phase else {
            return Vec::new();
        };
        match dialog.purpose {
            Purpose::Epic => return self.epic_created(dialog, created.key),
            Purpose::Child => {
                let sprint = dialog.sent(sent).sprint;
                return self.child_created(dialog, sprint.as_deref(), created.key);
            }
            Purpose::Issue => {}
        }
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
        self.post(Toast::created(text, &key))
    }

    pub(super) fn open_created(&mut self, key: &str) -> Vec<Cmd> {
        if self.place != Place::Main {
            return Vec::new();
        }
        let mut cmds = timer(self.messages.dismiss());
        cmds.extend(self.epics_intent(Intent::ShowView {
            view: ViewKind::Issues,
        }));
        cmds.extend(self.open_issue(key));
        cmds
    }

    pub(super) fn insert_created(&mut self, project: &str, row: IssueRow) -> bool {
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
        if category == Category::ToDo {
            memory
                .collapsed
                .remove(&group_id(category, copy::TODO_GROUP));
            if let Some(todo) = memory.todo.as_mut()
                && todo.shown.query.admits(&row)
            {
                todo.shown.rows.keep(row.clone());
            }
        }
        memory.open.keep(row)
    }

    pub(super) fn create_view(dialog: &CreateDialog) -> CreateView {
        CreateView {
            revision: dialog.generation,
            project_key: dialog.project_key.clone(),
            project_name: dialog.project_name.clone(),
            line: dialog.line(),
            heading: dialog.heading(),
            outcome: dialog.outcome_line().map(str::to_owned),
            types: dialog
                .offered()
                .iter()
                .filter(|_| dialog.purpose != Purpose::Epic)
                .map(|kind| TypeOption {
                    id: kind.id.clone(),
                    name: kind.name.clone(),
                    selected: dialog.chosen.as_deref() == Some(kind.id.as_str()),
                })
                .collect(),
            none: dialog.none_text(),
            loading: dialog.loading(),
            load_error: dialog.load_error().map(str::to_owned),
            fields: create_fields::field_list(dialog),
            list: create_fields::create_list(dialog),
            values_revision: dialog.values_revision,
            focus: dialog.focus.clone(),
            description_visible: dialog.description_visible(),
            mark: dialog.mark_of(SUMMARY_TARGET),
            description_mark: dialog.mark_of(DESCRIPTION_TARGET),
            landing: dialog.landing(),
            error: dialog.error_line(),
            browser_note: dialog.browser_note(),
            submit: match dialog.route() {
                Route::Busy => Submit::Busy,
                Route::Create => Submit::Available,
                Route::Browser => Submit::Browser,
                Route::Unavailable => Submit::Unavailable,
            },
        }
    }
}

struct CreateTarget {
    key: String,
    id: String,
    name: String,
    generation: u64,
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
            project: None,
        },
    })
}
