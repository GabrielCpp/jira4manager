use std::borrow::Cow;
use std::collections::HashSet;

use jira_api::{IssueRow, JiraError, format_jira_time};

use super::issue_list::assignee_of;
use super::{AppModel, Cmd, EpicsOpened, Gathered, Msg, NewRow, Place, timer};
use crate::copy;
use crate::snapshot::{
    BoardTab, ChildRowView, ChildrenView, DoneLine, EpicGroupView, EpicParts, EpicRowView,
    EpicsContent, EpicsView, GroupHead, Indicator, Intent, KeyHint, NewEpic, ProgressView,
    RemoveView, ToggleView, ViewKind,
};
use crate::state::detail_pane::{Loaded, Pane, ReadState};
use crate::state::epic_list::{
    Activity, Children, DoneRead, EpicPane, EpicsLoad, EpicsMemory, EpicsState, ProgressQuery,
    RowProgress, TypeSet,
};
use crate::state::groups::{Category, Group, epic_groups, shown_keys};
use crate::state::highlight;
use crate::state::issue_list::{ISSUE_CAP, ShowDone};
use crate::state::membership::{
    replay_children, replay_progress, section_count, settle_children, settle_progress,
};
use crate::state::navigation::Start;
use crate::state::progress::{Tally, batches, order_children, tally, tally_of};
use crate::state::properties::Lead;
use crate::state::title_save::Kept;

struct LiveEpics<'a> {
    epoch: u64,
    project: &'a str,
    generation: u64,
    activity: &'a mut Activity,
    memory: &'a mut EpicsMemory,
}

#[derive(Default)]
struct ShownEpics<'a> {
    open: Vec<Cow<'a, IssueRow>>,
    done: Vec<Cow<'a, IssueRow>>,
}

impl ShownEpics<'_> {
    fn rows(&self) -> impl Iterator<Item = &IssueRow> {
        self.open.iter().chain(&self.done).map(Cow::as_ref)
    }

    fn groups(&self) -> Vec<Group<'_>> {
        epic_groups(
            self.open.iter().map(Cow::as_ref),
            self.done.iter().map(Cow::as_ref),
        )
    }
}

pub(super) fn takes(intent: &Intent) -> bool {
    matches!(
        intent,
        Intent::ToggleShowDone
            | Intent::ToggleGroup { .. }
            | Intent::HighlightNext
            | Intent::HighlightPrevious
            | Intent::OpenHighlighted
            | Intent::OpenCreate
    )
}

impl AppModel {
    pub(super) fn epics_intent(&mut self, intent: Intent) -> Vec<Cmd> {
        if self.place != Place::Main {
            return Vec::new();
        }
        match intent {
            Intent::ShowView { view } => self.choose_view(view),
            Intent::Refresh => self.refresh_view(),
            Intent::RetryEpics => self.retry_epics(),
            Intent::RetryDoneEpics => self.retry_done_epics(),
            Intent::RetryEpicProgress => self.retry_epic_progress(),
            Intent::RetryEpicChildren => self.retry_epic_children(),
            Intent::SelectEpic { key } => self.select_epic(&key),
            Intent::ToggleShowDone => self.toggle_epics_done(),
            Intent::ToggleGroup { id } => {
                self.toggle_epic_group(&id);
                Vec::new()
            }
            Intent::HighlightNext => self.move_epic_highlight(true),
            Intent::HighlightPrevious => self.move_epic_highlight(false),
            Intent::OpenHighlighted => self.open_epic_highlight(),
            Intent::OpenEpicCreate { opener } => self.open_epic_create(opener),
            Intent::OpenCreatedEpic { project, key } => self.open_created_epic(&project, &key),
            Intent::OpenChildCreate { opener } => self.open_child_create(opener),
            Intent::OpenCreatedChild {
                project,
                view,
                epic,
                key,
            } => self.open_created_child(&project, view, &epic, &key),
            _ => Vec::new(),
        }
    }

    pub(super) fn epics_answered(&mut self, answer: Msg) -> Vec<Cmd> {
        match answer {
            Msg::EpicsOpened {
                epoch,
                project,
                generation,
                result,
            } if self.answers_epics(epoch, &project, generation) => {
                self.epics_opened(self.explained(result))
            }
            Msg::DoneEpicsLoaded {
                epoch,
                project,
                generation,
                serial,
                result,
            } if self.answers_epics(epoch, &project, generation) => {
                self.done_epics_loaded(serial, self.explained(result))
            }
            Msg::ProgressCounted {
                epoch,
                project,
                generation,
                serial,
                result,
            } if self.answers_epics(epoch, &project, generation) => {
                self.progress_counted(serial, self.explained(result))
            }
            Msg::ChildrenLoaded {
                epoch,
                project,
                key,
                generation,
                result,
            } if self.current.as_deref() == Some(project.as_str()) => {
                self.children_loaded(epoch, &key, generation, self.explained(result));
                Vec::new()
            }
            Msg::EpicTypesRead {
                epoch,
                project,
                types,
                standard,
            } if self.in_main(epoch) => {
                if !standard.is_empty() {
                    self.standard_types.insert(project.clone(), standard);
                }
                self.epic_kinds.insert(project, types.into_iter().next());
                Vec::new()
            }
            Msg::NewRowRead {
                epoch,
                project,
                key,
                of,
                result,
            } if self.in_main(epoch) => {
                let result = self.token_hidden(result);
                match of {
                    NewRow::Epic => self.new_epic_read(&project, &key, result),
                    NewRow::Child { epic } => self.new_child_read(&project, &epic, &key, result),
                }
            }
            _ => Vec::new(),
        }
    }

    fn new_epic_read(
        &mut self,
        project: &str,
        key: &str,
        result: Result<IssueRow, JiraError>,
    ) -> Vec<Cmd> {
        let shown = self
            .epics
            .as_ref()
            .is_some_and(|load| load.project == project);
        let row = match result {
            Ok(row) => row,
            Err(error) => {
                tracing::warn!(%key, %error, "the new epic was not read");
                return if shown {
                    self.reload_epics()
                } else {
                    Vec::new()
                };
            }
        };
        let held = self.held_epics.entry(project.to_owned()).or_default();
        held.retain(|known| known.key != row.key);
        held.push(row);
        if let Some(memory) = self.epic_memories.get_mut(project) {
            for row in held.iter() {
                memory.insert_created(row.clone());
            }
        }
        match self
            .epics
            .as_ref()
            .filter(|_| shown)
            .map(|load| &load.state)
        {
            Some(EpicsState::Shown(activity)) if !activity.refreshing => {
                self.held_epics.remove(project);
                Vec::new()
            }
            Some(EpicsState::Failed(_)) => self.retry_epics(),
            Some(EpicsState::Shown(_) | EpicsState::FirstLoad) | None => Vec::new(),
        }
    }

    fn new_child_read(
        &mut self,
        project: &str,
        epic: &str,
        key: &str,
        result: Result<IssueRow, JiraError>,
    ) -> Vec<Cmd> {
        self.forget_running_count(project, epic);
        let row = match result {
            Ok(row) => row,
            Err(error) => {
                tracing::warn!(%key, %error, "the new child was not read");
                let mut cmds = if self.pane_shows(epic) {
                    self.reread_children()
                } else {
                    Vec::new()
                };
                cmds.extend(self.recount_epic(project, epic, false));
                return cmds;
            }
        };
        let (reread, placed) = self.place_child(epic, &row);
        self.count_child(project, epic, &row);
        let mut cmds = if reread {
            self.reread_children()
        } else {
            Vec::new()
        };
        self.insert_created(project, &row);
        cmds.extend(self.recount_epic(project, epic, placed || reread));
        cmds
    }

    pub(super) fn pane_shows(&self, epic: &str) -> bool {
        self.epic_pane.as_ref().is_some_and(|pane| pane.key == epic)
    }

    fn place_child(&mut self, epic: &str, row: &IssueRow) -> (bool, bool) {
        let Some(pane) = self.epic_pane.as_mut().filter(|pane| pane.key == epic) else {
            return (false, false);
        };
        match &mut pane.children {
            Children::Loading => {
                pane.held.push(row.clone());
                (false, false)
            }
            Children::Failed(_) | Children::Listed { capped: true, .. } => (false, false),
            Children::Listed { list, .. } if list.rows().len() >= ISSUE_CAP => (true, false),
            Children::Listed { list, .. } => {
                list.keep(row.clone());
                if pane.rereading {
                    pane.held.push(row.clone());
                }
                (false, true)
            }
        }
    }

    fn count_child(&mut self, project: &str, epic: &str, row: &IssueRow) {
        let section = self.section_tally(epic);
        let Some(RowProgress::Counted(counted)) = self
            .epic_memories
            .get_mut(project)
            .and_then(|memory| memory.progress.get_mut(epic))
        else {
            return;
        };
        match section {
            Some(section) => counted.agree_with(section),
            None => counted.add(&row.fields.status),
        }
    }

    fn section_tally(&self, epic: &str) -> Option<Tally> {
        match &self
            .epic_pane
            .as_ref()
            .filter(|pane| pane.key == epic)?
            .children
        {
            Children::Listed {
                list,
                capped: false,
            } => Some(section_count(epic, list, &self.parent_moves)),
            Children::Loading | Children::Failed(_) | Children::Listed { .. } => None,
        }
    }

    pub(super) fn forget_running_count(&mut self, project: &str, epic: &str) {
        if let Some(EpicsLoad {
            project: shown,
            state: EpicsState::Shown(activity),
            ..
        }) = &mut self.epics
            && shown == project
        {
            activity.forget_count(epic);
        }
    }

    fn recount_epic(&mut self, project: &str, epic: &str, settled: bool) -> Vec<Cmd> {
        let due = self
            .epics
            .as_ref()
            .filter(|load| load.project == project)
            .and_then(|_| self.shown_epics())
            .filter(|memory| memory.lists(epic))
            .is_some_and(|memory| match memory.progress_of(epic) {
                RowProgress::Loading => true,
                RowProgress::Counted(_) => !settled,
                RowProgress::Unavailable | RowProgress::Failed => false,
            });
        if due {
            self.ask_progress(vec![epic.to_owned()])
        } else {
            Vec::new()
        }
    }

    pub(super) fn agree_with_section(&mut self) {
        let Some(epic) = self.epic_pane.as_ref().map(|pane| pane.key.clone()) else {
            return;
        };
        let Some(section) = self.section_tally(&epic) else {
            return;
        };
        if let Some((_, memory)) = self.live_epics()
            && let Some(RowProgress::Counted(counted)) = memory.progress.get_mut(&epic)
        {
            counted.agree_with(section);
        }
    }

    pub(super) fn child_entry(&self) -> Option<(String, String)> {
        let epic = self.epic_pane.as_ref()?;
        let pane = self.pane.as_ref().filter(|pane| pane.key == epic.key)?;
        let offered = self.in_selected_project(&epic.key)
            && matches!(epic.children, Children::Listed { .. })
            && !self.withheld(pane);
        offered.then(|| (epic.key.clone(), self.shown_title(pane).unwrap_or_default()))
    }

    pub(super) fn withheld(&self, pane: &Pane) -> bool {
        self.navigated() && !matches!(pane.read, ReadState::Done(_))
    }

    pub(super) fn open_created_child(
        &mut self,
        project: &str,
        view: ViewKind,
        epic: &str,
        key: &str,
    ) -> Vec<Cmd> {
        if self.place != Place::Main {
            return Vec::new();
        }
        let from_epic = self
            .nav
            .as_ref()
            .filter(|_| self.view == view && self.pane_shows(epic))
            .map(|nav| nav.start.clone());
        let mut cmds = self.return_to_origin(project, view);
        if self.current.as_deref() != Some(project) {
            return cmds;
        }
        let start = from_epic.unwrap_or_else(|| match view {
            ViewKind::Epics => Start::EpicRow(epic.to_owned()),
            ViewKind::Issues => Start::IssueRow(key.to_owned()),
            ViewKind::Board if self.on_backlog() => Start::BacklogRow(epic.to_owned()),
            ViewKind::Board => Start::BoardCard(epic.to_owned()),
        });
        cmds.extend(self.open_issue_pane(key, None, start, true));
        cmds
    }

    fn return_to_origin(&mut self, project: &str, view: ViewKind) -> Vec<Cmd> {
        let mut cmds = timer(self.messages.dismiss());
        cmds.extend(self.choose_project(project));
        cmds.extend(self.show_view(view));
        cmds
    }

    fn open_created_epic(&mut self, project: &str, key: &str) -> Vec<Cmd> {
        let mut cmds = self.return_to_origin(project, ViewKind::Epics);
        if self.current.as_deref() != Some(project) {
            return cmds;
        }
        self.epic_highlight = Some(key.to_owned());
        let summary = self.held_epic(key).map(|row| row.fields.summary.clone());
        cmds.extend(self.open_epic_pane(key, summary, Start::EpicRow(key.to_owned()), false));
        cmds
    }

    fn refresh_view(&mut self) -> Vec<Cmd> {
        match self.view {
            ViewKind::Issues => self.refresh_issues(),
            ViewKind::Epics => self.refresh_epics(),
            ViewKind::Board => self.refresh_board(),
        }
    }

    fn choose_view(&mut self, view: ViewKind) -> Vec<Cmd> {
        if view == ViewKind::Board && self.view == view && self.on_backlog() {
            let mut cmds = self.clear_detail();
            cmds.extend(self.show_tab(BoardTab::Board));
            return cmds;
        }
        self.show_view(view)
    }

    fn show_view(&mut self, view: ViewKind) -> Vec<Cmd> {
        let Some(project) = self.current.clone().filter(|_| self.view != view) else {
            return Vec::new();
        };
        let mut cmds = self.clear_detail();
        cmds.extend(self.leave_view());
        self.view = view;
        cmds.extend(self.open_view(&project));
        cmds
    }

    pub(super) fn leave_view(&mut self) -> Option<Cmd> {
        match self.view {
            ViewKind::Issues => {
                let keep = self.leave_issues_view();
                self.filters.values.close_list();
                self.highlight = None;
                self.issues = None;
                return Some(Cmd::StopIssues { keep });
            }
            ViewKind::Epics => self.leave_epics(),
            ViewKind::Board => self.leave_board(),
        }
        None
    }

    pub(super) fn leave_epics(&mut self) {
        if let Some(load) = self.epics.take()
            && let Some(memory) = self.epic_memories.get_mut(&load.project)
            && !memory.done_loaded
        {
            memory.show_done = ShowDone::Off;
        }
        self.epic_highlight = None;
    }

    pub(super) fn open_epics_view(&mut self, project: &str) -> Vec<Cmd> {
        let state = match self.epic_memories.get_mut(project) {
            Some(memory) => {
                memory.forget_unfinished_progress();
                let mut activity = Activity::reading();
                if memory.show_done == ShowDone::Pending {
                    activity.done = DoneRead::Loading;
                }
                EpicsState::Shown(activity)
            }
            None => EpicsState::FirstLoad,
        };
        self.load_epics(project.to_string(), state)
    }

    fn load_epics(&mut self, project: String, state: EpicsState) -> Vec<Cmd> {
        let Some(project_id) = self.project_id(&project) else {
            return Vec::new();
        };
        let generation = self.next_generation();
        self.epics = Some(EpicsLoad {
            project: project.clone(),
            generation,
            state,
        });
        vec![Cmd::LoadEpics {
            epoch: self.epoch,
            project,
            project_id,
            generation,
        }]
    }

    fn retry_epics(&mut self) -> Vec<Cmd> {
        match &self.epics {
            Some(EpicsLoad {
                project,
                state: EpicsState::Failed(_),
                ..
            }) => {
                let project = project.clone();
                self.load_epics(project, EpicsState::FirstLoad)
            }
            _ => Vec::new(),
        }
    }

    fn reload_epics(&mut self) -> Vec<Cmd> {
        match &self.epics {
            Some(EpicsLoad {
                project,
                state: EpicsState::FirstLoad,
                ..
            }) => {
                let project = project.clone();
                self.load_epics(project, EpicsState::FirstLoad)
            }
            _ => self.refresh_epics(),
        }
    }

    fn refresh_epics(&mut self) -> Vec<Cmd> {
        let Some(load) = &self.epics else {
            return Vec::new();
        };
        let project = load.project.clone();
        let done_failed = match &load.state {
            EpicsState::FirstLoad => return Vec::new(),
            EpicsState::Failed(_) => return self.retry_epics(),
            EpicsState::Shown(activity) => matches!(activity.done, DoneRead::Failed(_)),
        };
        if done_failed
            && let Some(memory) = self.epic_memories.get_mut(&project)
            && !memory.done_loaded
        {
            memory.show_done = ShowDone::Pending;
        }
        let mut cmds = self.open_epics_view(&project);
        cmds.extend(self.reread_epic_pane());
        cmds
    }

    fn reread_epic_pane(&mut self) -> Vec<Cmd> {
        let open = self.epic_pane.as_ref().is_some_and(|pane| {
            !matches!(pane.children, Children::Loading) && self.listed_epic(&pane.key)
        });
        if !open {
            return Vec::new();
        }
        self.reread_children()
    }

    pub(super) fn reread_children(&mut self) -> Vec<Cmd> {
        let generation = self.next_generation();
        let Some(pane) = self.epic_pane.as_mut() else {
            return Vec::new();
        };
        pane.generation = generation;
        pane.rereading = matches!(pane.children, Children::Listed { .. });
        if !pane.rereading {
            pane.children = Children::Loading;
        }
        let key = pane.key.clone();
        self.load_children(key, generation).into_iter().collect()
    }

    fn answers_epics(&self, epoch: u64, project: &str, generation: u64) -> bool {
        self.in_main(epoch)
            && self
                .epics
                .as_ref()
                .is_some_and(|load| load.project == project && load.generation == generation)
    }

    fn live_load(&mut self) -> Option<LiveEpics<'_>> {
        let epoch = self.epoch;
        let load = self.epics.as_mut()?;
        let memory = self.epic_memories.get_mut(&load.project)?;
        match &mut load.state {
            EpicsState::Shown(activity) => Some(LiveEpics {
                epoch,
                project: &load.project,
                generation: load.generation,
                activity,
                memory,
            }),
            EpicsState::FirstLoad | EpicsState::Failed(_) => None,
        }
    }

    fn live_epics(&mut self) -> Option<(&mut Activity, &mut EpicsMemory)> {
        self.live_load().map(|live| (live.activity, live.memory))
    }

    fn shown_epics(&self) -> Option<&EpicsMemory> {
        let load = self.epics.as_ref()?;
        match load.state {
            EpicsState::Shown(_) => self.epic_memories.get(&load.project),
            EpicsState::FirstLoad | EpicsState::Failed(_) => None,
        }
    }

    fn shown_epic_rows<'a>(&self, memory: &'a EpicsMemory) -> ShownEpics<'a> {
        let show_done = memory.show_done == ShowDone::On;
        let rows = memory
            .open
            .rows()
            .iter()
            .map(|row| (row, false))
            .chain(memory.done.rows().iter().map(|row| (row, true)));
        let mut seen = HashSet::new();
        let mut shown = ShownEpics::default();
        for (row, mut done) in rows {
            if !seen.insert(row.key.as_str()) {
                continue;
            }
            let mut row = self.shown_row(row);
            if let Some(change) = self.changes.get(&row.key) {
                done = Category::of(&change.chosen) == Category::Done;
                let pending = row.to_mut();
                pending.fields.status = change.chosen.clone();
                pending.fields.updated = format_jira_time(self.now);
            }
            if !done {
                shown.open.push(row);
            } else if show_done {
                shown.done.push(row);
            }
        }
        shown
    }

    fn listed_epic(&self, key: &str) -> bool {
        self.shown_epics().is_some_and(|memory| {
            self.shown_epic_rows(memory)
                .rows()
                .any(|row| row.key == key)
        })
    }

    pub(super) fn held_epic(&self, key: &str) -> Option<&IssueRow> {
        self.shown_epics()?.held_row(key)
    }

    fn kept_epic_rows(&self, project: &str) -> Vec<IssueRow> {
        let Some(memory) = self.epic_memories.get(project) else {
            return Vec::new();
        };
        self.kept
            .keys()
            .filter_map(|key| memory.held_row(key).cloned())
            .collect()
    }

    fn replay_kept_on_epics(&mut self, project: &str, asked: u64, before: &[IssueRow]) {
        let Some(memory) = self.epic_memories.get_mut(project) else {
            return;
        };
        for (key, ends) in &self.kept {
            let Some(patch) = Kept::merged_since(ends, asked) else {
                continue;
            };
            let held = memory
                .held_row(key)
                .or_else(|| before.iter().find(|row| row.key == *key));
            if let Some(mut row) = held.cloned() {
                patch.write_row(&mut row);
                memory.place(row);
            }
        }
    }

    fn explained<T>(&self, result: Result<T, JiraError>) -> Result<T, String> {
        result.map_err(|error| self.without_token(copy::epics_failure_line(&error)))
    }

    fn epics_opened(&mut self, result: Result<EpicsOpened, String>) -> Vec<Cmd> {
        let Some((project, asked)) = self.shown_load() else {
            return Vec::new();
        };
        let before = self.kept_epic_rows(&project);
        let Some(load) = self.epics.as_mut() else {
            return Vec::new();
        };
        let opened = match result {
            Ok(opened) => opened,
            Err(line) => {
                let done_waits = match &mut load.state {
                    EpicsState::Shown(activity) => {
                        activity.refreshing = false;
                        activity.failed_since_start = true;
                        activity.done == DoneRead::Loading
                    }
                    EpicsState::FirstLoad | EpicsState::Failed(_) => {
                        load.state = EpicsState::Failed(line);
                        return Vec::new();
                    }
                };
                let mut cmds = if done_waits {
                    self.load_done_epics()
                } else {
                    Vec::new()
                };
                cmds.extend(self.ask_missing_progress());
                return cmds;
            }
        };
        let mut activity = match std::mem::replace(&mut load.state, EpicsState::FirstLoad) {
            EpicsState::Shown(activity) => activity,
            EpicsState::FirstLoad | EpicsState::Failed(_) => Activity::reading(),
        };
        activity.refreshing = false;
        let mut cmds = match opened {
            EpicsOpened::NoType => {
                load.state = EpicsState::Shown(Activity {
                    refreshing: false,
                    ..Activity::reading()
                });
                self.epic_memories
                    .insert(project.clone(), EpicsMemory::new(TypeSet::None));
                let cmds = if self.epic_pane.is_some() {
                    self.clear_detail()
                } else {
                    Vec::new()
                };
                self.epic_highlight = None;
                cmds
            }
            EpicsOpened::Listed { type_ids, gathered } => {
                let memory = self
                    .epic_memories
                    .entry(project.clone())
                    .or_insert_with(|| EpicsMemory::new(TypeSet::None));
                memory.types = TypeSet::Found(type_ids);
                memory.open = gathered.list;
                memory.open_capped = gathered.capped;
                for row in self.held_epics.remove(&project).unwrap_or_default() {
                    memory.insert_created(row);
                }
                let done_wanted = memory.show_done != ShowDone::Off;
                if done_wanted {
                    activity.done = DoneRead::Loading;
                    activity.owes_open = true;
                }
                load.state = EpicsState::Shown(activity);
                self.replay_kept_on_epics(&project, asked, &before);
                self.list_summary_on_pane(&project);
                let keys = self
                    .shown_epics()
                    .map(EpicsMemory::listed_keys)
                    .unwrap_or_default();
                if done_wanted {
                    self.load_done_epics()
                } else {
                    self.ask_progress(keys)
                }
            }
        };
        cmds.extend(self.persist_choice(&project));
        cmds
    }

    fn shown_load(&self) -> Option<(String, u64)> {
        self.epics
            .as_ref()
            .map(|load| (load.project.clone(), load.generation))
    }

    fn list_summary_on_pane(&mut self, project: &str) {
        let (Some(memory), Some(epic)) = (self.epic_memories.get(project), &self.epic_pane) else {
            return;
        };
        let Some(pane) = self.pane.as_mut().filter(|pane| {
            pane.key == epic.key
                && !pane.retitle.kept
                && !self.title_saves.contains(&pane.key)
                && memory.lists(&pane.key)
        }) else {
            return;
        };
        if let (Some(title), Some(row)) = (pane.title.as_mut(), memory.held_row(&epic.key)) {
            title.clone_from(&row.fields.summary);
        }
    }

    fn load_done_epics(&mut self) -> Vec<Cmd> {
        let asked = self.next_generation();
        let Some(live) = self.live_load() else {
            return Vec::new();
        };
        let TypeSet::Found(type_ids) = &live.memory.types else {
            return Vec::new();
        };
        vec![Cmd::LoadDoneEpics {
            epoch: live.epoch,
            project: live.project.to_owned(),
            generation: live.generation,
            serial: live.activity.start_done_read(asked),
            type_ids: type_ids.clone(),
            taken: live.memory.open.len(),
        }]
    }

    fn toggle_epics_done(&mut self) -> Vec<Cmd> {
        let Some((activity, memory)) = self.live_epics() else {
            return Vec::new();
        };
        if memory.types == TypeSet::None {
            return Vec::new();
        }
        if memory.show_done != ShowDone::Off {
            memory.show_done = ShowDone::Off;
            activity.done = DoneRead::Idle;
            if !std::mem::take(&mut activity.owes_open) {
                return Vec::new();
            }
            let keys = memory.listed_keys();
            return self.ask_progress(keys);
        }
        let refreshing = activity.refreshing;
        if memory.done_loaded {
            memory.show_done = ShowDone::On;
            return if refreshing {
                Vec::new()
            } else {
                self.ask_missing_progress()
            };
        }
        memory.show_done = ShowDone::Pending;
        activity.done = DoneRead::Loading;
        if refreshing {
            Vec::new()
        } else {
            self.load_done_epics()
        }
    }

    fn retry_done_epics(&mut self) -> Vec<Cmd> {
        let Some((activity, memory)) = self.live_epics() else {
            return Vec::new();
        };
        if !matches!(activity.done, DoneRead::Failed(_)) {
            return Vec::new();
        }
        if !memory.done_loaded {
            memory.show_done = ShowDone::Pending;
        }
        activity.done = DoneRead::Loading;
        if activity.refreshing {
            Vec::new()
        } else {
            self.load_done_epics()
        }
    }

    fn done_epics_loaded(&mut self, serial: u64, result: Result<Gathered, String>) -> Vec<Cmd> {
        let Some((project, _)) = self.shown_load() else {
            return Vec::new();
        };
        let before = self.kept_epic_rows(&project);
        let Some((activity, memory)) = self.live_epics() else {
            return Vec::new();
        };
        let awaited = activity.done == DoneRead::Loading && activity.awaited_done == serial;
        if !awaited || memory.show_done == ShowDone::Off {
            return Vec::new();
        }
        memory.show_done = ShowDone::On;
        let asked = activity.done_asked;
        let owes_open = std::mem::take(&mut activity.owes_open);
        let loaded = match result {
            Ok(gathered) => {
                activity.done = DoneRead::Idle;
                memory.done = gathered.list;
                memory.done_capped = gathered.capped;
                memory.done_loaded = true;
                true
            }
            Err(line) => {
                activity.done = DoneRead::Failed(line);
                activity.failed_since_start = true;
                false
            }
        };
        if loaded {
            self.replay_kept_on_epics(&project, asked, &before);
        }
        let Some(memory) = self.shown_epics() else {
            return Vec::new();
        };
        let mut keys = memory.listed_keys();
        let keys = if owes_open {
            keys
        } else if loaded {
            keys.split_off(memory.open.len().min(keys.len()))
        } else {
            Vec::new()
        };
        self.ask_progress(keys)
    }

    fn ask_progress(&mut self, mut keys: Vec<String>) -> Vec<Cmd> {
        let asked = self.next_generation();
        let Some(live) = self.live_load() else {
            return Vec::new();
        };
        keys.retain(|key| !live.activity.counting(key));
        live.memory.start_progress(&keys);
        batches(&keys)
            .into_iter()
            .map(|keys| Cmd::CountProgress {
                epoch: live.epoch,
                project: live.project.to_owned(),
                generation: live.generation,
                serial: live.activity.start_query(keys.clone(), asked),
                keys,
            })
            .collect()
    }

    fn ask_missing_progress(&mut self) -> Vec<Cmd> {
        let Some(memory) = self.shown_epics() else {
            return Vec::new();
        };
        let mut keys = memory.listed_keys();
        keys.retain(|key| memory.progress_of(key) == RowProgress::Loading);
        self.ask_progress(keys)
    }

    fn progress_counted(&mut self, serial: u64, result: Result<Gathered, String>) -> Vec<Cmd> {
        let Some((activity, memory)) = self.live_epics() else {
            return Vec::new();
        };
        let Some(ProgressQuery {
            keys,
            asked_alone,
            asked,
        }) = activity.running.remove(&serial)
        else {
            return Vec::new();
        };
        match result {
            Err(line) => {
                activity.failed_since_start = true;
                if memory.fail_progress(&keys) {
                    activity.failed.push(keys);
                    activity.failure = Some(line);
                }
                Vec::new()
            }
            Ok(mut gathered) if !gathered.capped => {
                replay_progress(&mut gathered.list, &self.kept, asked);
                settle_progress(&mut gathered.list, &keys, &self.parent_moves);
                if let Some((_, memory)) = self.live_epics() {
                    memory.count_progress(tally(gathered.list.rows(), &keys));
                }
                self.agree_with_section();
                Vec::new()
            }
            Ok(_) if !asked_alone => keys
                .into_iter()
                .flat_map(|key| self.ask_progress(vec![key]))
                .collect(),
            Ok(_) => {
                for key in keys {
                    memory.progress.insert(key, RowProgress::Unavailable);
                }
                Vec::new()
            }
        }
    }

    pub(super) fn recount_epics(&mut self) -> Vec<Cmd> {
        let Some((activity, memory)) = self.live_epics() else {
            return Vec::new();
        };
        activity.running.clear();
        activity.failed.clear();
        activity.failure = None;
        let keys = memory.listed_keys();
        memory.progress.retain(|key, _| keys.contains(key));
        self.ask_progress(keys)
    }

    fn retry_epic_progress(&mut self) -> Vec<Cmd> {
        let Some((activity, _)) = self.live_epics() else {
            return Vec::new();
        };
        activity.failure = None;
        std::mem::take(&mut activity.failed)
            .into_iter()
            .flat_map(|keys| self.ask_progress(keys))
            .collect()
    }

    fn select_epic(&mut self, key: &str) -> Vec<Cmd> {
        if !self.listed_epic(key) {
            return Vec::new();
        }
        self.epic_highlight = Some(key.to_string());
        self.open_epic(key)
    }

    fn open_epic(&mut self, key: &str) -> Vec<Cmd> {
        if self.pane_shows(key) {
            self.restart_from(Start::EpicRow(key.to_owned()));
            let mut cmds = self.retry_issue();
            cmds.extend(self.retry_epic_children());
            return cmds;
        }
        let summary = self
            .held_epic(key)
            .filter(|_| self.listed_epic(key))
            .map(|row| row.fields.summary.clone());
        let Some(summary) = summary else {
            return Vec::new();
        };
        self.open_epic_pane(key, Some(summary), Start::EpicRow(key.to_owned()), false)
    }

    pub(super) fn load_children(&mut self, key: String, generation: u64) -> Option<Cmd> {
        let asked = self.next_generation();
        if let Some(pane) = self.epic_pane.as_mut() {
            pane.asked = asked;
        }
        Some(Cmd::LoadChildren {
            epoch: self.epoch,
            project: self.current.clone()?,
            key,
            generation,
        })
    }

    pub(super) fn retry_epic_children(&mut self) -> Vec<Cmd> {
        let Some(pane) = self
            .epic_pane
            .as_mut()
            .filter(|pane| matches!(pane.children, Children::Failed(_)))
        else {
            return Vec::new();
        };
        pane.children = Children::Loading;
        let (key, generation) = (pane.key.clone(), pane.generation);
        self.load_children(key, generation).into_iter().collect()
    }

    fn live_epic_pane(&mut self, epoch: u64, key: &str, generation: u64) -> Option<&mut EpicPane> {
        if !self.in_main(epoch) {
            return None;
        }
        self.epic_pane
            .as_mut()
            .filter(|pane| pane.key == key && pane.generation == generation)
    }

    fn children_loaded(
        &mut self,
        epoch: u64,
        key: &str,
        generation: u64,
        result: Result<Gathered, String>,
    ) {
        let Some(pane) = self.live_epic_pane(epoch, key, generation) else {
            return;
        };
        let rereading = std::mem::take(&mut pane.rereading);
        let held = std::mem::take(&mut pane.held);
        let asked = pane.asked;
        match result {
            Err(line) if !rereading => {
                pane.children = Children::Failed(line);
            }
            Err(_) => {
                if let Some((activity, _)) = self.live_epics() {
                    activity.failed_since_start = true;
                }
            }
            Ok(gathered) => {
                let Gathered { mut list, capped } = gathered;
                if !capped {
                    for row in held {
                        if list.rows().len() < ISSUE_CAP {
                            list.keep(row);
                        }
                    }
                }
                replay_children(key, &mut list, &self.kept, asked);
                settle_children(key, &mut list, capped, &self.parent_moves);
                let counted = (!capped).then(|| section_count(key, &list, &self.parent_moves));
                let Some(pane) = self.live_epic_pane(epoch, key, generation) else {
                    return;
                };
                pane.children = Children::Listed { list, capped };
                match counted {
                    Some(counted) => {
                        if let Some((_, memory)) = self.live_epics() {
                            memory.count_progress([(key.to_string(), counted)].into());
                        }
                    }
                    None => self.mark_uncountable(key),
                }
            }
        }
    }

    fn mark_uncountable(&mut self, epic: &str) {
        if let Some(memory) = self
            .current
            .as_ref()
            .and_then(|project| self.epic_memories.get_mut(project))
            && memory.lists(epic)
        {
            memory
                .progress
                .insert(epic.to_owned(), RowProgress::Unavailable);
        }
    }

    fn visible_epic_keys(&self) -> Vec<String> {
        let Some(memory) = self.shown_epics() else {
            return Vec::new();
        };
        shown_keys(self.shown_epic_rows(memory).groups(), &memory.collapsed)
    }

    pub(super) fn selected_epic_in_sight(&self) -> Option<String> {
        self.epic_highlight
            .clone()
            .filter(|key| self.nav.is_none() && self.visible_epic_keys().contains(key))
    }

    pub(super) fn drop_hidden_epic_selection(&mut self, was_in_sight: Option<&str>) {
        if was_in_sight.is_some()
            && self.nav.is_none()
            && self.epic_highlight.as_deref() == was_in_sight
            && self.selected_epic_in_sight().is_none()
        {
            self.epic_highlight = None;
        }
    }

    fn toggle_epic_group(&mut self, id: &str) {
        if let Some((_, memory)) = self.live_epics()
            && !memory.collapsed.remove(id)
        {
            memory.collapsed.insert(id.to_string());
        }
    }

    fn move_epic_highlight(&mut self, forward: bool) -> Vec<Cmd> {
        let keys = self.visible_epic_keys();
        let Some(next) = highlight::moved(&keys, self.epic_highlight.as_deref(), forward) else {
            return Vec::new();
        };
        self.epic_highlight = Some(next.clone());
        let shows_next = self.epic_pane.as_ref().is_some_and(|pane| pane.key == next);
        if self.nav.is_some() && !shows_next {
            self.open_epic(&next)
        } else {
            Vec::new()
        }
    }

    fn open_epic_highlight(&mut self) -> Vec<Cmd> {
        let visible = self.visible_epic_keys();
        let Some(key) = self
            .epic_highlight
            .clone()
            .filter(|key| visible.contains(key))
        else {
            return Vec::new();
        };
        self.open_epic(&key)
    }

    pub(super) fn epics_indicator(&self) -> Option<Indicator> {
        let load = self.epics.as_ref()?;
        Some(match &load.state {
            EpicsState::FirstLoad => Indicator::Refreshing,
            EpicsState::Failed(_) => Indicator::RefreshFailed,
            EpicsState::Shown(activity) => {
                if activity.busy() || self.epic_pane.as_ref().is_some_and(|pane| pane.rereading) {
                    Indicator::Refreshing
                } else if activity.failed_since_start {
                    Indicator::RefreshFailed
                } else {
                    Indicator::Updated
                }
            }
        })
    }

    pub(super) fn epics_view(&self, load: &EpicsLoad) -> EpicsView {
        let idle = ToggleView {
            label: copy::SHOW_DONE_EPICS.to_string(),
            on: false,
            pending: false,
            enabled: false,
        };
        let (show_done, count, content) = match (&load.state, self.epic_memories.get(&load.project))
        {
            (EpicsState::Failed(text), _) => (idle, None, EpicsContent::Failed(text.clone())),
            (EpicsState::Shown(_), Some(memory)) if memory.types == TypeSet::None => {
                (idle, None, EpicsContent::NoType)
            }
            (EpicsState::Shown(activity), Some(memory)) => {
                self.epic_listing(&load.project, activity, memory)
            }
            (EpicsState::FirstLoad | EpicsState::Shown(_), _) => {
                (idle, None, EpicsContent::Loading)
            }
        };
        let new_epic = match self.epic_kinds.get(&load.project) {
            Some(Some(_)) => NewEpic::Enabled,
            Some(None) => NewEpic::Absent,
            None => NewEpic::Disabled,
        };
        EpicsView {
            new_epic,
            project_key: load.project.clone(),
            project_name: self.project_name(&load.project),
            show_done,
            count,
            content,
        }
    }

    fn epic_listing(
        &self,
        project: &str,
        activity: &Activity,
        memory: &EpicsMemory,
    ) -> (ToggleView, Option<String>, EpicsContent) {
        let on = memory.show_done == ShowDone::On;
        let toggle = ToggleView {
            label: if on {
                copy::SHOWING_DONE_EPICS
            } else {
                copy::SHOW_DONE_EPICS
            }
            .to_string(),
            on,
            pending: memory.show_done == ShowDone::Pending,
            enabled: true,
        };
        let done = match &activity.done {
            _ if memory.show_done == ShowDone::Pending => DoneLine::Loading,
            DoneRead::Failed(text) => DoneLine::Failed(text.clone()),
            DoneRead::Idle | DoneRead::Loading => DoneLine::None,
        };
        let shown = self.shown_epic_rows(memory);
        let keys: Vec<&str> = shown.rows().map(|row| row.key.as_str()).collect();
        let listed = if memory.capped() {
            keys.len().min(ISSUE_CAP)
        } else {
            keys.len()
        };
        let count = copy::epic_count(listed, memory.capped());
        if keys.is_empty() {
            let every = on && memory.done_loaded && !matches!(done, DoneLine::Failed(_));
            let name = self.project_name(project);
            let heading = if every {
                copy::no_epics(&name)
            } else {
                copy::no_open_epics(&name)
            };
            return (toggle, Some(count), EpicsContent::Empty { heading, done });
        }
        let groups = shown
            .groups()
            .into_iter()
            .map(|group| self.epic_group_view(group, memory))
            .collect();
        let progress_failure = activity.failure.clone().filter(|_| {
            keys.iter()
                .any(|key| memory.progress_of(key) == RowProgress::Failed)
        });
        (
            toggle,
            Some(count),
            EpicsContent::Groups {
                groups,
                cap_notice: memory.capped(),
                done,
                progress_failure,
            },
        )
    }

    fn epic_group_view(&self, group: Group<'_>, memory: &EpicsMemory) -> EpicGroupView {
        let expanded = !memory.collapsed.contains(&group.id);
        let rows = if expanded {
            group
                .rows
                .iter()
                .map(|row| self.epic_row_view(row, group.category, memory))
                .collect()
        } else {
            Vec::new()
        };
        EpicGroupView {
            head: GroupHead {
                count_text: group.rows.len().to_string(),
                count_label: copy::epic_count(group.rows.len(), false),
                id: group.id,
                name: group.name,
                category: group.category,
                expanded,
                busy: false,
            },
            rows,
        }
    }

    fn epic_row_view(
        &self,
        row: &IssueRow,
        category: Category,
        memory: &EpicsMemory,
    ) -> EpicRowView {
        EpicRowView {
            key: row.key.clone(),
            summary: row.fields.summary.clone(),
            status: row.fields.status.name.clone(),
            category,
            progress: progress_view(memory.progress_of(&row.key)),
            assignee: assignee_of(row),
            age: self.age_of(row, copy::epic_age),
            selected: self.epic_highlight.as_deref() == Some(row.key.as_str()),
            saving: self.saves_running(&row.key) || self.move_touches(&row.key),
            dimmed: self.removal_leaves(&row.key),
        }
    }

    pub(super) fn epic_parts(&self, pane: &Pane, epic: &EpicPane) -> EpicParts {
        let (updated, hints) = match &pane.read {
            ReadState::Done(loaded) => (
                pane.updated
                    .map(|updated| copy::updated_line(updated, self.now)),
                key_hints(loaded),
            ),
            ReadState::Loading | ReadState::Failed(_) => (None, Vec::new()),
        };
        let child_actions = self.child_entry().is_some();
        EpicParts {
            children: (!self.withheld(pane))
                .then(|| self.children_view(&epic.key, &epic.children, child_actions)),
            child_actions,
            picker: self.attach_list(epic).filter(|_| child_actions),
            updated,
            hints,
            focus: self
                .child_focus
                .as_ref()
                .filter(|(on, _)| *on == epic.key)
                .map(|(_, focus)| focus.clone()),
        }
    }

    fn children_view(&self, epic: &str, children: &Children, offered: bool) -> ChildrenView {
        match children {
            Children::Loading => ChildrenView::Loading,
            Children::Failed(text) => ChildrenView::Failed(text.clone()),
            Children::Listed { list, capped } if list.is_empty() && !capped => {
                ChildrenView::Empty(copy::NO_CHILDREN.to_string())
            }
            Children::Listed { list, capped } => {
                let mut rows: Vec<&IssueRow> = list.rows().iter().collect();
                order_children(&mut rows);
                ChildrenView::Listed {
                    progress: (!capped).then(|| counted_view(tally_of(list.rows()))),
                    rows: rows
                        .into_iter()
                        .map(|row| self.child_view(epic, row, offered))
                        .collect(),
                    notice: capped.then(|| copy::CHILDREN_CAP_NOTICE.to_string()),
                }
            }
        }
    }

    fn child_view(&self, epic: &str, row: &IssueRow, offered: bool) -> ChildRowView {
        ChildRowView {
            key: row.key.clone(),
            issue_type: row.fields.issuetype.as_ref().map(|kind| kind.name.clone()),
            summary: row.fields.summary.clone(),
            status: row.fields.status.name.clone(),
            category: Category::of(&row.fields.status),
            assignee: assignee_of(row),
            saving: self.parent_moves.contains_key(&row.key),
            remove: offered.then(|| RemoveView {
                label: copy::remove_child_label(&row.key, epic),
                enabled: !self.parent_writing(&row.key),
            }),
        }
    }
}

fn key_hints(loaded: &Loaded) -> Vec<KeyHint> {
    let held = [
        (Lead::Assignee, copy::ASSIGNEE_HINT),
        (Lead::Priority, copy::PRIORITY_HINT),
        (Lead::Labels, copy::LABELS_HINT),
    ]
    .into_iter()
    .filter(|(lead, _)| loaded.screen.leading.iter().any(|(own, _)| own == lead))
    .map(|(_, hint)| hint);
    std::iter::once(copy::STATUS_HINT).chain(held).collect()
}

fn progress_view(progress: RowProgress) -> ProgressView {
    match progress {
        RowProgress::Loading => ProgressView::Loading,
        RowProgress::Counted(counted) => counted_view(counted),
        RowProgress::Unavailable => ProgressView::CountUnavailable,
        RowProgress::Failed => ProgressView::Failed,
    }
}

fn counted_view(
    Tally {
        done,
        in_progress,
        total,
    }: Tally,
) -> ProgressView {
    if total == 0 {
        ProgressView::NoIssues
    } else {
        ProgressView::Counted {
            done,
            in_progress,
            total,
            text: copy::progress_text(done, total),
        }
    }
}
