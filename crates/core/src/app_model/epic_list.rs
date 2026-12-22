use std::borrow::Cow;
use std::collections::HashSet;

use jira_api::{IssueQuery, IssueRow, JiraError, ParentRef, PortScope, format_jira_time};

use super::issue_list::assignee_of;
use super::list_end::{added, end_view, page_cmds};
use super::membership::under;
use super::{AppModel, Cmd, EpicsOpened, Gathered, Msg, NewRow, PageQuery, Place, timer};
use crate::copy::{self, ListPlace};
use crate::snapshot::{
    Added, BoardTab, ChildRowView, ChildrenView, EpicGroupView, EpicParts, EpicRowView,
    EpicsContent, EpicsView, GroupHead, Indicator, Intent, KeyHint, ListEnd, ListEndView, ListId,
    NewEpic, ProgressView, RemoveView, ToggleView, ViewKind,
};
use crate::state::detail_pane::{Loaded, Pane, ReadState};
use crate::state::epic_list::{
    Activity, EpicList, EpicPane, EpicsLoad, EpicsMemory, EpicsState, ProgressQuery, RowProgress,
    TypeSet,
};
use crate::state::groups::{Category, Group, ListKind, epic_groups, shown_keys};
use crate::state::highlight;
use crate::state::issue_list::{ISSUE_CAP, ShowDone};
use crate::state::kept_list::Paged;
use crate::state::membership::{
    replay_children, replay_progress, section_count, settle_children, settle_progress,
};
use crate::state::navigation::Start;
use crate::state::paged_list::{Ask, PageAnswer, PagedList, Phase};
use crate::state::progress::{Tally, batches, order_children, tally, tally_of};
use crate::state::properties::Lead;
use crate::state::title_save::Kept;

fn epic_query(kind: ListKind, project: &str, type_ids: &[String]) -> IssueQuery {
    let scope = match kind {
        ListKind::Open => PortScope::OpenEpicRows,
        ListKind::Done => PortScope::DoneEpicRows,
    };
    IssueQuery::new(project, type_ids, scope)
}

fn children_query(project: &str, epic: &str) -> IssueQuery {
    IssueQuery::under(
        project,
        std::slice::from_ref(&epic.to_owned()),
        PortScope::Children,
    )
}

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
            Intent::Refresh => {
                let mut cmds = self.refresh_view();
                cmds.extend(self.refresh_candidates());
                cmds
            }
            Intent::RetryEpicProgress => self.retry_epic_progress(),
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
            Msg::ProgressCounted {
                epoch,
                project,
                generation,
                serial,
                result,
            } if self.answers_epics(epoch, &project, generation) => {
                self.progress_counted(serial, self.explained(result))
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
            Some(EpicsState::Failed) => self.retry_epics(),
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
                    self.restart_children()
                } else {
                    Vec::new()
                };
                cmds.extend(self.recount_epic(project, epic, false));
                return cmds;
            }
        };
        let placed = self.place_child(epic, &row);
        self.count_child(project, epic, &row);
        self.insert_created(project, &row);
        self.recount_epic(project, epic, placed)
    }

    pub(super) fn pane_shows(&self, epic: &str) -> bool {
        self.epic_pane.as_ref().is_some_and(|pane| pane.key == epic)
    }

    fn place_child(&mut self, epic: &str, row: &IssueRow) -> bool {
        self.epic_pane
            .as_mut()
            .filter(|pane| pane.key == epic)
            .is_some_and(|pane| pane.children.append_local(row, None))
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
            Some(section) => *counted = section,
            None => counted.add(&row.fields.status),
        }
    }

    fn section_tally(&self, epic: &str) -> Option<Tally> {
        let children = &self
            .epic_pane
            .as_ref()
            .filter(|pane| pane.key == epic)?
            .children;
        (children.shown.is_whole() && children.restart.is_none())
            .then(|| section_count(epic, &children.shown.rows, &self.parent_moves))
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
                RowProgress::CutOff(_) | RowProgress::Failed => false,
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
        if let Some((activity, memory)) = self.live_epics()
            && memory.held_row(&epic).is_some()
        {
            memory
                .progress
                .insert(epic.clone(), RowProgress::Counted(section));
            memory.owed.remove(&epic);
            activity.forget_count(&epic);
        }
    }

    pub(super) fn child_entry(&self) -> Option<(String, String)> {
        let epic = self.epic_pane.as_ref()?;
        let pane = self.pane.as_ref().filter(|pane| pane.key == epic.key)?;
        let offered = self.in_selected_project(&epic.key)
            && epic.children.shown.first_landed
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

    pub(super) fn leave_view(&mut self) -> Vec<Cmd> {
        match self.view {
            ViewKind::Issues => {
                let keep = self.leave_issues_view();
                self.filters.values.close_list();
                self.highlight = None;
                self.issues = None;
                vec![Cmd::StopIssues { keep }]
            }
            ViewKind::Epics => self.leave_epics(),
            ViewKind::Board => self.leave_board(),
        }
    }

    pub(super) fn leave_epics(&mut self) -> Vec<Cmd> {
        self.epic_highlight = None;
        let Some(load) = self.epics.take() else {
            return Vec::new();
        };
        let mut cmds = Vec::new();
        if let Some(memory) = self.epic_memories.get_mut(&load.project) {
            for kind in ListKind::ALL {
                let Some(kept) = memory.kept_mut(kind) else {
                    continue;
                };
                if !kept.leave() {
                    *memory.slot(kind) = None;
                }
                cmds.push(Cmd::StopList {
                    list: ListId::Epics(kind),
                });
            }
        }
        cmds
    }

    pub(super) fn epic_stops() -> Vec<Cmd> {
        [
            ListId::Epics(ListKind::Open),
            ListId::Epics(ListKind::Done),
            ListId::Children,
            ListId::AddExisting,
        ]
        .into_iter()
        .map(|list| Cmd::StopList { list })
        .collect()
    }

    pub(super) fn open_epics_view(&mut self, project: &str) -> Vec<Cmd> {
        let state = match self.epic_memories.get_mut(project) {
            Some(memory) => {
                memory.owe_progress();
                EpicsState::Shown(Activity::reading())
            }
            None => EpicsState::FirstLoad,
        };
        let mut cmds = self.load_epics(project.to_string(), state);
        cmds.extend(self.restart_epic_lists(project, &ListKind::ALL));
        cmds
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
                state: EpicsState::Failed,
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

    fn shown_load(&self) -> Result<String, Option<String>> {
        let Some(load) = &self.epics else {
            return Err(None);
        };
        match &load.state {
            EpicsState::Shown(_) => Ok(load.project.clone()),
            EpicsState::FirstLoad => Err(None),
            EpicsState::Failed => Err(Some(load.project.clone())),
        }
    }

    fn refresh_epics(&mut self) -> Vec<Cmd> {
        let project = match self.shown_load() {
            Ok(project) => project,
            Err(Some(_)) => return self.retry_epics(),
            Err(None) => return Vec::new(),
        };
        let first_run = self.epic_memories.get(&project).is_some_and(|memory| {
            memory
                .kept(ListKind::Open)
                .is_some_and(|kept| kept.restart.is_none() && kept.shown.first_run())
        });
        if first_run {
            return Vec::new();
        }
        let mut cmds = self.open_epics_view(&project);
        cmds.extend(self.refresh_children());
        cmds
    }

    fn refresh_children(&mut self) -> Vec<Cmd> {
        let restarts = self.epic_pane.as_ref().is_some_and(|pane| {
            self.listed_epic(&pane.key)
                && !(pane.children.restart.is_none() && pane.children.shown.first_run())
        });
        if restarts {
            self.restart_children()
        } else {
            Vec::new()
        }
    }

    pub(super) fn parent_written(&mut self, key: &str, parent: Option<&ParentRef>) -> Vec<Cmd> {
        let Some(pane) = self.epic_pane.as_mut() else {
            return Vec::new();
        };
        let arrives = parent.is_some_and(|parent| parent.key == pane.key);
        let held = pane
            .children
            .lists()
            .any(|list| list.rows.rows().iter().any(|row| row.key == key));
        if !arrives {
            for list in pane.children.lists_mut() {
                list.rows.remove(key);
            }
            self.agree_with_section();
            return Vec::new();
        }
        if held || self.parent_moves.contains_key(key) {
            return Vec::new();
        }
        let known = self
            .loaded_issues()
            .into_iter()
            .find(|row| row.key == key)
            .cloned();
        let Some(row) = known else {
            return self.restart_children();
        };
        let moved = under(&row, parent.cloned());
        if let Some(pane) = self.epic_pane.as_mut() {
            pane.children.append_local(&moved, None);
        }
        self.agree_with_section();
        Vec::new()
    }

    pub(super) fn restart_children(&mut self) -> Vec<Cmd> {
        let Some(project) = self.current.clone() else {
            return Vec::new();
        };
        let mut counter = self.generation;
        let mut next = || {
            counter += 1;
            counter
        };
        let generation = next();
        let Some(pane) = self.epic_pane.as_mut() else {
            return Vec::new();
        };
        let query = children_query(&project, &pane.key);
        let asks = pane.children.restart(query, generation, &mut next);
        self.generation = counter;
        self.children_cmds(asks)
    }

    pub(super) fn children_cmds(&self, asks: Vec<Ask>) -> Vec<Cmd> {
        let (Some(project), Some(pane)) = (self.current.as_deref(), self.epic_pane.as_ref()) else {
            return Vec::new();
        };
        page_cmds(
            (self.epoch, project),
            ListId::Children,
            self.generation,
            asks,
            |generation| {
                pane.children
                    .query_of(generation)
                    .cloned()
                    .map(PageQuery::Rows)
            },
        )
    }

    fn epic_page_cmds(&self, project: &str, kind: ListKind, asks: Vec<Ask>) -> Vec<Cmd> {
        let Some(memory) = self.epic_memories.get(project) else {
            return Vec::new();
        };
        page_cmds(
            (self.epoch, project),
            ListId::Epics(kind),
            self.generation,
            asks,
            |generation| {
                memory
                    .kept(kind)?
                    .query_of(generation)
                    .cloned()
                    .map(PageQuery::Rows)
            },
        )
    }

    fn restart_epic_lists(&mut self, project: &str, kinds: &[ListKind]) -> Vec<Cmd> {
        let Some(memory) = self.epic_memories.get_mut(project) else {
            return Vec::new();
        };
        let TypeSet::Found(type_ids) = memory.types.clone() else {
            return Vec::new();
        };
        let mut counter = self.generation;
        let mut next = || {
            counter += 1;
            counter
        };
        let mut asked = Vec::new();
        let mut stopped = Vec::new();
        for kind in kinds {
            let kind = *kind;
            let hidden = kind == ListKind::Done && !memory.done_visible();
            let loading_first = memory
                .kept(kind)
                .is_some_and(|kept| kept.restart.is_none() && kept.shown.first_run());
            if hidden {
                if memory.slot(kind).take().is_some() {
                    stopped.push(Cmd::StopList {
                        list: ListId::Epics(kind),
                    });
                }
                continue;
            }
            if loading_first {
                continue;
            }
            let generation = next();
            let asks = EpicList::restart_in(
                memory.slot(kind),
                epic_query(kind, project, &type_ids),
                generation,
                &mut next,
            );
            asked.push((kind, asks));
        }
        self.generation = counter;
        let mut cmds = stopped;
        cmds.extend(
            asked
                .into_iter()
                .flat_map(|(kind, asks)| self.epic_page_cmds(project, kind, asks)),
        );
        cmds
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
            EpicsState::FirstLoad | EpicsState::Failed => None,
        }
    }

    pub(super) fn live_epics(&mut self) -> Option<(&mut Activity, &mut EpicsMemory)> {
        self.live_load().map(|live| (live.activity, live.memory))
    }

    pub(super) fn listed_epics(&self) -> Vec<IssueRow> {
        let Some(memory) = self.shown_epics() else {
            return Vec::new();
        };
        let shown = self.shown_epic_rows(memory);
        let mut wanted: HashSet<&str> = shown.rows().map(|row| row.key.as_str()).collect();
        [ListKind::Open, ListKind::Done]
            .into_iter()
            .flat_map(|kind| memory.rows(kind))
            .filter(|row| wanted.remove(row.key.as_str()))
            .cloned()
            .collect()
    }

    pub(super) fn epic_type_ids(&self) -> Vec<String> {
        let Some(memory) = self
            .current
            .as_ref()
            .and_then(|project| self.epic_memories.get(project))
        else {
            return Vec::new();
        };
        match &memory.types {
            TypeSet::Found(ids) => ids.clone(),
            TypeSet::None => Vec::new(),
        }
    }

    fn shown_epics(&self) -> Option<&EpicsMemory> {
        let load = self.epics.as_ref()?;
        match load.state {
            EpicsState::Shown(_) => self.epic_memories.get(&load.project),
            EpicsState::FirstLoad | EpicsState::Failed => None,
        }
    }

    fn shown_epic_rows<'a>(&self, memory: &'a EpicsMemory) -> ShownEpics<'a> {
        let show_done = memory.show_done == ShowDone::On;
        let rows = memory
            .rows(ListKind::Open)
            .iter()
            .map(|row| (row, false))
            .chain(memory.rows(ListKind::Done).iter().map(|row| (row, true)));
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
        let Some(load) = self.epics.as_mut() else {
            return Vec::new();
        };
        let project = load.project.clone();
        let Ok(opened) = result else {
            match &mut load.state {
                EpicsState::Shown(activity) => {
                    activity.refreshing = false;
                    activity.failed_since_start = true;
                }
                EpicsState::FirstLoad | EpicsState::Failed => {
                    load.state = EpicsState::Failed;
                }
            }
            return Vec::new();
        };
        let mut activity = match std::mem::replace(&mut load.state, EpicsState::FirstLoad) {
            EpicsState::Shown(activity) => activity,
            EpicsState::FirstLoad | EpicsState::Failed => Activity::reading(),
        };
        activity.refreshing = false;
        load.state = EpicsState::Shown(activity);
        let mut cmds = match opened {
            EpicsOpened::NoType => {
                self.epic_memories
                    .insert(project.clone(), EpicsMemory::new(TypeSet::None));
                let mut cmds = Self::epic_stops();
                if self.epic_pane.is_some() {
                    cmds.extend(self.clear_detail());
                }
                self.epic_highlight = None;
                cmds
            }
            EpicsOpened::Listed { type_ids } => {
                let memory = self
                    .epic_memories
                    .entry(project.clone())
                    .or_insert_with(|| EpicsMemory::new(TypeSet::None));
                let changed = memory.types != TypeSet::Found(type_ids.clone());
                let missing = memory.kept(ListKind::Open).is_none();
                memory.types = TypeSet::Found(type_ids);
                let cmds = if changed || missing {
                    self.restart_epic_lists(&project, &ListKind::ALL)
                } else {
                    Vec::new()
                };
                if let Some(memory) = self.epic_memories.get_mut(&project) {
                    for row in self.held_epics.remove(&project).unwrap_or_default() {
                        memory.insert_created(row);
                    }
                }
                self.list_summary_on_pane(&project);
                cmds
            }
        };
        cmds.extend(self.persist_choice(&project));
        cmds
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

    fn toggle_epics_done(&mut self) -> Vec<Cmd> {
        let Some((_, memory)) = self.live_epics() else {
            return Vec::new();
        };
        if memory.types == TypeSet::None {
            return Vec::new();
        }
        if memory.done_visible() {
            memory.show_done = ShowDone::Off;
            return Vec::new();
        }
        memory.show_done = ShowDone::On;
        let missing = memory.kept(ListKind::Done).is_none();
        let Some(project) = self.epics.as_ref().map(|load| load.project.clone()) else {
            return Vec::new();
        };
        let mut cmds = if missing {
            self.restart_epic_lists(&project, &[ListKind::Done])
        } else {
            Vec::new()
        };
        if let Some(memory) = self.epic_memories.get_mut(&project) {
            memory.park_for_done();
        }
        cmds.extend(self.ask_missing_progress());
        cmds
    }

    fn ask_progress(&mut self, mut keys: Vec<String>) -> Vec<Cmd> {
        let asked = self.next_generation();
        let Some(live) = self.live_load() else {
            return Vec::new();
        };
        keys.retain(|key| !live.activity.counting(key));
        for key in &keys {
            live.memory.take_owed(key);
        }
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
        keys.retain(|key| {
            memory.progress_of(key) == RowProgress::Loading || memory.owed.contains(key)
        });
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
            Ok(gathered) => {
                for (key, counted) in tally(gathered.list.rows(), &keys) {
                    memory.cut_progress(key, counted);
                }
                self.agree_with_section();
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

    pub(super) fn retry_epic_children(&mut self) -> Vec<Cmd> {
        let failed = self.epic_pane.as_ref().is_some_and(|pane| {
            pane.children.restart.is_none()
                && matches!(pane.children.shown.phase, Phase::FailedEmpty { .. })
        });
        if failed {
            self.restart_children()
        } else {
            Vec::new()
        }
    }

    pub(super) fn start_children(&mut self, project: &str, epic: &str) -> (EpicList, Vec<Ask>) {
        let generation = self.next_generation();
        EpicList::started(children_query(project, epic), generation)
    }

    pub(super) fn press_epics_end(&mut self, kind: ListKind) -> Vec<Cmd> {
        if self.place != Place::Main || self.view != ViewKind::Epics {
            return Vec::new();
        }
        let project = match self.shown_load() {
            Ok(project) => project,
            Err(Some(project)) => {
                return if kind == ListKind::Open {
                    self.load_epics(project, EpicsState::FirstLoad)
                } else {
                    Vec::new()
                };
            }
            Err(None) => return Vec::new(),
        };
        let Some(memory) = self.epic_memories.get_mut(&project) else {
            return Vec::new();
        };
        if memory.types == TypeSet::None {
            return Vec::new();
        }
        let Some(kept) = memory.kept_mut(kind) else {
            return if kind == ListKind::Open {
                self.load_epics(project, EpicsState::Shown(Activity::reading()))
            } else {
                Vec::new()
            };
        };
        if kept.restart.is_none() && matches!(kept.shown.phase, Phase::FailedEmpty { .. }) {
            return self.restart_epic_lists(&project, &[kind]);
        }
        let asks = kept.press();
        self.epic_page_cmds(&project, kind, asks)
    }

    pub(super) fn press_children_end(&mut self) -> Vec<Cmd> {
        if self.place != Place::Main {
            return Vec::new();
        }
        let Some(pane) = self.epic_pane.as_mut() else {
            return Vec::new();
        };
        if pane.children.restart.is_none()
            && matches!(pane.children.shown.phase, Phase::FailedEmpty { .. })
        {
            return self.restart_children();
        }
        let asks = pane.children.press();
        self.children_cmds(asks)
    }

    pub(super) fn epics_page(
        &mut self,
        list: ListId,
        epoch: u64,
        project: &str,
        (generation, asked): (u64, u64),
        token: Option<&str>,
        result: PageAnswer,
    ) -> Vec<Cmd> {
        if !self.in_project(epoch, project) {
            return Vec::new();
        }
        match list {
            ListId::Epics(kind) => {
                self.epics_list_page(kind, project, (generation, asked), token, result)
            }
            ListId::Children => self.children_page((generation, asked), token, result),
            ListId::Issues(_)
            | ListId::AddExisting
            | ListId::Board
            | ListId::Section(_)
            | ListId::KanbanBacklog => Vec::new(),
        }
    }

    fn epics_list_page(
        &mut self,
        kind: ListKind,
        project: &str,
        (generation, asked): (u64, u64),
        token: Option<&str>,
        result: PageAnswer,
    ) -> Vec<Cmd> {
        let before = self.kept_epic_rows(project);
        let next = self.generation + 1;
        let Some(kept) = self
            .epic_memories
            .get_mut(project)
            .and_then(|memory| memory.kept_mut(kind))
        else {
            return Vec::new();
        };
        let Some(paged) = kept.page(generation, token, result) else {
            return Vec::new();
        };
        let (asks, landed, failed) = match paged {
            Paged::Shown(asks) => (asks, true, false),
            Paged::Restart(asks) => {
                let landed = kept.restart_landed() && kept.land();
                (asks, landed, false)
            }
            Paged::RestartFailed { .. } => (kept.drop_restart(next), false, true),
        };
        if failed {
            self.generation = next;
            if let Some((activity, _)) = self.live_epics() {
                activity.failed_since_start = true;
            }
        }
        let mut cmds = self.epic_page_cmds(project, kind, asks);
        if landed {
            self.replay_kept_on_epics(project, asked, &before);
            self.list_summary_on_pane(project);
            cmds.extend(self.ask_missing_progress());
        }
        cmds
    }

    fn children_page(
        &mut self,
        (generation, asked): (u64, u64),
        token: Option<&str>,
        result: PageAnswer,
    ) -> Vec<Cmd> {
        let next = self.generation + 1;
        let Some(pane) = self.epic_pane.as_mut() else {
            return Vec::new();
        };
        let Some(paged) = pane.children.page(generation, token, result) else {
            return Vec::new();
        };
        let (asks, failed) = match paged {
            Paged::Shown(asks) => (asks, false),
            Paged::Restart(asks) => {
                if pane.children.restart_landed() {
                    pane.children.land();
                }
                (asks, false)
            }
            Paged::RestartFailed { .. } => (pane.children.drop_restart(next), true),
        };
        let epic = pane.key.clone();
        for list in pane.children.lists_mut() {
            settle_children(&epic, &mut list.rows, &self.parent_moves);
            replay_children(&epic, &mut list.rows, &self.kept, asked);
        }
        if failed {
            self.generation = next;
            if let Some((activity, _)) = self.live_epics() {
                activity.failed_since_start = true;
            }
        }
        self.agree_with_section();
        self.children_cmds(asks)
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
            EpicsState::Failed => Indicator::RefreshFailed,
            EpicsState::Shown(activity) => {
                let paging = self.epic_memories.get(&load.project).is_some_and(|memory| {
                    memory.visible_kinds().into_iter().any(|kind| {
                        memory
                            .kept(kind)
                            .is_some_and(|kept| kept.lists().any(PagedList::loading))
                    })
                }) || self.epic_pane.as_ref().is_some_and(|pane| {
                    pane.children.lists().any(PagedList::loading)
                        || pane.picker.as_ref().is_some_and(|picker| {
                            picker
                                .list
                                .as_ref()
                                .is_some_and(|kept| kept.lists().any(PagedList::loading))
                        })
                });
                if activity.busy() || paging {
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
        let (show_done, count, count_quiet, content) =
            match (&load.state, self.epic_memories.get(&load.project)) {
                (EpicsState::Failed, _) => (
                    idle,
                    Some(copy::NO_COUNT.to_owned()),
                    false,
                    EpicsContent::Groups {
                        groups: Vec::new(),
                        ends: vec![failed_first_page(ListKind::Open)],
                        added: Vec::new(),
                        progress_failure: None,
                    },
                ),
                (EpicsState::Shown(_), Some(memory)) if memory.types == TypeSet::None => {
                    (idle, None, false, EpicsContent::NoType)
                }
                (EpicsState::Shown(activity), Some(memory)) => {
                    self.epic_listing(&load.project, activity, memory)
                }
                (EpicsState::FirstLoad | EpicsState::Shown(_), _) => {
                    (idle, None, false, EpicsContent::Loading)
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
            count_quiet,
            content,
        }
    }

    fn epic_listing(
        &self,
        project: &str,
        activity: &Activity,
        memory: &EpicsMemory,
    ) -> (ToggleView, Option<String>, bool, EpicsContent) {
        let on = memory.done_visible();
        let kinds = memory.visible_kinds();
        let open = memory.shown(ListKind::Open);
        let toggle = ToggleView {
            label: copy::SHOW_DONE_EPICS.to_string(),
            on,
            pending: memory
                .shown(ListKind::Done)
                .is_some_and(|list| on && list.awaits_first_page()),
            enabled: true,
        };
        let shown = self.shown_epic_rows(memory);
        let total = shown.rows().count();
        let missing_open = open.is_none();
        let cut = kinds
            .iter()
            .any(|kind| memory.shown(*kind).is_some_and(|list| !list.is_whole()));
        let quiet = kinds
            .iter()
            .any(|kind| memory.shown(*kind).is_some_and(PagedList::loading));
        let first_failed = missing_open
            || open.is_some_and(|list| matches!(list.phase, Phase::FailedEmpty { .. }));
        let mut ends: Vec<ListEndView> = kinds
            .iter()
            .filter_map(|kind| {
                end_view(
                    ListId::Epics(*kind),
                    ListPlace::Epics(*kind),
                    memory.kept(*kind)?,
                )
            })
            .collect();
        if missing_open {
            ends.insert(0, failed_first_page(ListKind::Open));
        }
        if open.is_some_and(PagedList::awaits_first_page) && shown.done.is_empty() {
            return (toggle, None, quiet, EpicsContent::Loading);
        }
        let count = if total == 0 && first_failed {
            copy::NO_COUNT.to_owned()
        } else {
            copy::epic_count(total, cut)
        };
        if total == 0 && open.is_some_and(PagedList::is_whole) {
            let every = on
                && memory
                    .shown(ListKind::Done)
                    .is_some_and(PagedList::is_whole);
            let name = self.project_name(project);
            let heading = if every {
                copy::no_epics(&name)
            } else {
                copy::no_open_epics(&name)
            };
            return (
                toggle,
                Some(count),
                quiet,
                EpicsContent::Empty { heading, ends },
            );
        }
        let groups = shown
            .groups()
            .into_iter()
            .map(|group| self.epic_group_view(group, memory))
            .collect();
        let added: Vec<Added> = kinds
            .iter()
            .filter_map(|kind| added(ListId::Epics(*kind), memory.kept(*kind)?))
            .collect();
        let progress_failure = activity.failure.clone().filter(|_| {
            shown
                .rows()
                .any(|row| memory.progress_of(&row.key) == RowProgress::Failed)
        });
        (
            toggle,
            Some(count),
            quiet,
            EpicsContent::Groups {
                groups,
                ends,
                added,
                progress_failure,
            },
        )
    }

    fn epic_group_view(&self, group: Group<'_>, memory: &EpicsMemory) -> EpicGroupView {
        let expanded = !memory.collapsed.contains(&group.id);
        let kind = ListKind::of(group.category);
        let cut = memory.shown(kind).is_some_and(|list| !list.is_whole());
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
            list: ListId::Epics(kind),
            head: GroupHead {
                count_text: copy::counted(group.rows.len(), cut),
                count_label: copy::epic_count(group.rows.len(), cut),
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
            picker: self.candidates_view(pane, epic).filter(|_| child_actions),
            updated,
            hints,
            focus: self
                .child_focus
                .as_ref()
                .filter(|(on, _)| *on == epic.key)
                .map(|(_, focus)| focus.clone()),
        }
    }

    fn children_view(&self, epic: &str, children: &EpicList, offered: bool) -> ChildrenView {
        let shown = &children.shown;
        let rows = shown.rows.rows();
        let end = end_view(ListId::Children, ListPlace::Children, children).map(Box::new);
        let added = added(ListId::Children, children);
        if matches!(shown.phase, Phase::FailedEmpty { .. }) {
            return ChildrenView::Listed {
                label: copy::PROGRESS_UNAVAILABLE.to_owned(),
                progress: ProgressView::Failed,
                rows: Vec::new(),
                end,
                added,
            };
        }
        if rows.is_empty() {
            return if shown.is_whole() {
                ChildrenView::Empty(copy::NO_CHILDREN.to_string())
            } else {
                ChildrenView::Loading
            };
        }
        let cut = !shown.is_whole();
        let counted = tally_of(rows);
        let mut ordered: Vec<&IssueRow> = rows.iter().collect();
        order_children(&mut ordered);
        ChildrenView::Listed {
            label: copy::children_label(counted.done, counted.total, cut),
            progress: counted_view(counted, cut),
            rows: ordered
                .into_iter()
                .map(|row| self.child_view(epic, row, offered))
                .collect(),
            end,
            added,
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

fn failed_first_page(kind: ListKind) -> ListEndView {
    ListEndView {
        list: ListId::Epics(kind),
        end: ListEnd::PageFailed {
            line: copy::page_failed_line(0),
            name: copy::try_again_in(ListPlace::Epics(kind), 0),
        },
    }
}

fn progress_view(progress: RowProgress) -> ProgressView {
    match progress {
        RowProgress::Loading => ProgressView::Loading,
        RowProgress::Counted(counted) => counted_view(counted, false),
        RowProgress::CutOff(counted) => counted_view(counted, true),
        RowProgress::Failed => ProgressView::Failed,
    }
}

fn counted_view(
    Tally {
        done,
        in_progress,
        total,
    }: Tally,
    cut: bool,
) -> ProgressView {
    if total == 0 {
        return ProgressView::NoIssues;
    }
    let name = if cut || total > ISSUE_CAP {
        copy::children_done(done, total, cut)
    } else {
        copy::progress_label(done, in_progress, total)
    };
    ProgressView::Counted {
        done,
        in_progress,
        total,
        text: copy::progress_text(done, total, cut),
        name,
    }
}
