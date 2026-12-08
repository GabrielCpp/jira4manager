use std::collections::HashSet;

use jira_api::{IssueRow, JiraError, ListScope, Scope};

use super::board_filters::FilterScope;
use super::pills::{epic_summary, idle_pills};
use super::todo::{
    TodoHead, holds_a_state, left_todo, throttle_view, todo_category, todo_foot, todo_head,
    view_count,
};
use super::{AppModel, Cmd, IssuesPage, Opened, PageRequest, Place};
use crate::copy;
use crate::jql;
use crate::snapshot::{
    ClearView, EpicChip, FilterBarView, GroupFoot, GroupHead, GroupView, Indicator,
    IssuesState as Shown, IssuesView, MoveControl, RowView, ToggleView, ToolbarView, ViewKind,
};
use crate::state::filters::type_chips;
use crate::state::groups::{Category, Group, StatusBook, group, group_id, shown_keys};
use crate::state::issues::{
    Appended, Banner, ISSUE_CAP, IssueList, IssuesLoad, IssuesState, Listing, Paging,
    ProjectMemory, Refresh, ShowDone,
};
use crate::state::navigation::Start;
use crate::state::todo::TodoGroup;

impl AppModel {
    pub(super) fn start_project(&mut self, key: &str) -> Vec<Cmd> {
        let mut cmds = self.clear_detail();
        self.leave_project();
        self.leave_epics();
        self.leave_board();
        self.current = Some(key.to_string());
        self.filters.reset();
        self.board_filters.reset();
        cmds.extend(self.open_view(key));
        cmds
    }

    pub(super) fn open_view(&mut self, key: &str) -> Vec<Cmd> {
        match self.view {
            ViewKind::Issues => self.open_issues_view(key),
            ViewKind::Epics => self.open_epics_view(key),
            ViewKind::Board => self.open_board_view(key),
        }
    }

    fn open_issues_view(&mut self, key: &str) -> Vec<Cmd> {
        let generation = self.next_generation();
        let stop = self.clear_detail();
        self.highlight = None;
        let (state, kept_types) = match self.memories.get_mut(key) {
            Some(memory) => (
                IssuesState::Listing(Box::new(Listing::remembered(memory))),
                Some(memory.types.clone()),
            ),
            None => (IssuesState::Skeleton, None),
        };
        let asks_now = kept_types.filter(|_| self.todo_needs_filter_search(key));
        self.issues = Some(IssuesLoad {
            project: key.to_string(),
            generation,
            state,
            todo_asked: asks_now.as_ref().map(|_| generation),
        });
        let mut cmds: Vec<Cmd> = stop
            .into_iter()
            .chain([self.load_issues(key, generation)])
            .collect();
        if let Some(types) = asks_now {
            cmds.extend(self.open_todo(key, types.as_deref()));
        }
        cmds
    }

    pub(super) fn leave_project(&mut self) {
        let Some(load) = self.issues.as_ref() else {
            return;
        };
        let Some(memory) = self.memories.get_mut(&load.project) else {
            return;
        };
        if memory.show_done == ShowDone::Pending {
            memory.show_done = ShowDone::Off;
        }
        memory.todo = memory.todo.take().and_then(TodoGroup::left);
    }

    fn load_issues(&self, project: &str, generation: u64) -> Cmd {
        Cmd::LoadIssues {
            epoch: self.epoch,
            project: project.to_string(),
            generation,
        }
    }

    fn load_page(&self, request: PageRequest) -> Option<Cmd> {
        let load = self.issues.as_ref()?;
        Some(Cmd::LoadPage {
            epoch: self.epoch,
            project: load.project.clone(),
            generation: load.generation,
            page: request,
        })
    }

    fn restamp(&mut self) -> u64 {
        let generation = self.next_generation();
        if let Some(load) = self.issues.as_mut() {
            load.generation = generation;
        }
        generation
    }

    fn listing(&mut self) -> Option<(&mut Listing, &mut ProjectMemory)> {
        let load = self.issues.as_mut()?;
        let memory = self.memories.get_mut(&load.project)?;
        match &mut load.state {
            IssuesState::Listing(listing) => Some((listing, memory)),
            IssuesState::Skeleton | IssuesState::Failed(_) => None,
        }
    }

    pub(super) fn retry_issues(&mut self) -> Vec<Cmd> {
        if self.place != Place::Main {
            return Vec::new();
        }
        let Some(load) = self.issues.as_mut() else {
            return Vec::new();
        };
        let project = load.project.clone();
        if matches!(load.state, IssuesState::Failed(_)) {
            load.state = IssuesState::Skeleton;
            self.filters.values.close_list();
            let stop = self.clear_detail();
            self.highlight = None;
            let generation = self.restamp();
            return stop
                .into_iter()
                .chain([self.load_issues(&project, generation)])
                .collect();
        }
        let banner = match &mut load.state {
            IssuesState::Listing(listing) => listing.banner.take(),
            IssuesState::Skeleton | IssuesState::Failed(_) => None,
        };
        match banner {
            None => Vec::new(),
            Some(Banner::Refresh(_)) => self.restart_open(&project),
            Some(Banner::Done(_)) => self.retry_done(),
            Some(Banner::Page { resume, .. }) => self.resume_page(resume),
        }
    }

    fn restart_open(&mut self, project: &str) -> Vec<Cmd> {
        let generation = self.restamp();
        let Some((listing, memory)) = self.listing() else {
            return Vec::new();
        };
        listing.refresh = Some(Refresh::starting(memory));
        if listing.done_busy() {
            listing.done_refresh = None;
            listing.done_paging = Paging::resting(memory.done_capped);
            if memory.show_done == ShowDone::Pending {
                listing.done_waiting = true;
            }
        }
        vec![self.load_issues(project, generation)]
    }

    fn retry_done(&mut self) -> Vec<Cmd> {
        let asks_again = self
            .listing()
            .is_some_and(|(_, memory)| !memory.done_loaded);
        if asks_again {
            self.filters.pinned.clear();
        }
        let Some((listing, memory)) = self.listing() else {
            return Vec::new();
        };
        if asks_again {
            memory.show_done = ShowDone::Pending;
        }
        if listing.open_busy() {
            listing.done_waiting = true;
            return Vec::new();
        }
        self.start_done()
    }

    fn resume_page(&mut self, request: PageRequest) -> Vec<Cmd> {
        let open = request.query.scope != Scope::DoneRecent;
        let parks_done = open
            && self
                .listing()
                .is_some_and(|(listing, _)| listing.done_busy());
        if parks_done {
            self.restamp();
        }
        let Some((listing, memory)) = self.listing() else {
            return Vec::new();
        };
        if open {
            if parks_done {
                listing.done_refresh = None;
                listing.done_paging = Paging::resting(memory.done_capped);
                if memory.show_done != ShowDone::Off {
                    listing.done_waiting = true;
                }
            }
            listing.open_paging = Paging::Fetching;
        } else {
            listing.done_paging = Paging::Fetching;
        }
        self.load_page(request).into_iter().collect()
    }

    fn live(&mut self, epoch: u64, project: &str, generation: u64) -> bool {
        self.in_main(epoch)
            && self
                .issues
                .as_ref()
                .is_some_and(|load| load.project == project && load.generation == generation)
    }

    pub(super) fn issues_opened(
        &mut self,
        epoch: u64,
        project: &str,
        generation: u64,
        result: Result<Opened, JiraError>,
    ) -> Vec<Cmd> {
        let cmds = self.show_opened(epoch, project, generation, result);
        self.replay_kept_on_issues(generation);
        cmds
    }

    fn show_opened(
        &mut self,
        epoch: u64,
        project: &str,
        generation: u64,
        result: Result<Opened, JiraError>,
    ) -> Vec<Cmd> {
        if !self.live(epoch, project, generation) {
            return Vec::new();
        }
        let opened = match result {
            Ok(opened) => opened,
            Err(error) => {
                self.open_failed(&copy::issues_failure_line(&error), true);
                if let Some(todo) = self
                    .memories
                    .get_mut(project)
                    .and_then(|memory| memory.todo.as_mut())
                {
                    todo.open_failed();
                }
                return self.after_open(false);
            }
        };
        let Opened {
            statuses,
            types,
            epics,
            epic_types,
            page,
        } = opened;
        let todo_types = types.clone();
        let visible = !(page.rows.is_empty() && page.next.is_some());
        let skeleton = matches!(
            self.issues.as_ref().map(|load| &load.state),
            Some(IssuesState::Skeleton)
        );
        let mut cmds = if skeleton {
            let mut memory = ProjectMemory::new(StatusBook::new(&statuses), epics, types);
            memory.epic_types = epic_types;
            let appended = memory.open.append(page, 0);
            let mut listing = Listing::fresh();
            listing.open_paging = Paging::of(&appended);
            self.memories.insert(project.to_string(), memory);
            if let Some(load) = self.issues.as_mut() {
                load.state = IssuesState::Listing(Box::new(listing));
            }
            self.after_append(appended)
        } else {
            let appended = {
                let Some((listing, memory)) = self.listing() else {
                    return Vec::new();
                };
                memory.epic_types = epic_types.or_else(|| memory.epic_types.take());
                let Some(refresh) = listing.refresh.as_mut() else {
                    return Vec::new();
                };
                refresh.statuses = StatusBook::new(&statuses);
                refresh.epics = epics;
                refresh.types = types;
                refresh.list.append(page, 0)
            };
            self.after_append(appended)
        };
        let asked = self
            .issues
            .as_ref()
            .is_some_and(|load| load.todo_asked == Some(generation));
        if !asked {
            cmds.extend(self.open_todo(project, todo_types.as_deref()));
        }
        if visible {
            cmds.extend(self.persist_choice(project));
        }
        cmds
    }

    fn after_append(&mut self, appended: Appended) -> Vec<Cmd> {
        match appended {
            Appended::Next(request) => self.load_page(request).into_iter().collect(),
            Appended::Complete => self.open_finished(false),
            Appended::Capped => self.open_finished(true),
        }
    }

    fn open_failed(&mut self, text: &str, first_page: bool) {
        let Some(load) = self.issues.as_mut() else {
            return;
        };
        let project = load.project.clone();
        match &mut load.state {
            IssuesState::Skeleton => load.state = IssuesState::Failed(text.to_string()),
            IssuesState::Failed(_) => {}
            IssuesState::Listing(listing) => {
                if listing.refresh.take().is_some() {
                    listing.banner = Some(Banner::Refresh(text.to_string()));
                } else if first_page
                    || self
                        .memories
                        .get(&project)
                        .is_none_or(|m| m.open.is_empty())
                {
                    load.state = IssuesState::Failed(text.to_string());
                    self.memories.remove(&project);
                }
            }
        }
        if matches!(load.state, IssuesState::Failed(_)) {
            self.filters.values.close_list();
        }
    }

    fn open_finished(&mut self, capped: bool) -> Vec<Cmd> {
        let Some((listing, memory)) = self.listing() else {
            return Vec::new();
        };
        let refreshed = if let Some(refresh) = listing.refresh.take() {
            let (list, statuses, epics, types) = refresh.finish();
            memory.statuses = statuses;
            memory.epics = epics;
            memory.types = types;
            memory.open = list;
            true
        } else {
            false
        };
        memory.open_capped = capped;
        listing.open_paging = Paging::resting(capped);
        if refreshed {
            self.filters.pinned.clear();
            self.drop_unoffered_type();
        }
        self.after_open(refreshed)
    }

    fn drop_unoffered_type(&mut self) {
        let Some(id) = self.filters.type_id.clone() else {
            return;
        };
        let offered = self
            .issues
            .as_ref()
            .and_then(|load| self.memories.get(&load.project))
            .and_then(|memory| memory.types.as_ref())
            .is_some_and(|types| types.iter().any(|kind| kind.id == id));
        if !offered {
            self.filters.type_id = None;
            self.retain_highlight();
        }
    }

    pub(super) fn choose_type(&mut self, id: Option<String>) -> Vec<Cmd> {
        match self.filter_scope() {
            Some(FilterScope::Issues) => {}
            Some(FilterScope::Board) => {
                self.choose_board_type(id.as_deref());
                return Vec::new();
            }
            None => return Vec::new(),
        }
        let Some((_, memory)) = self.shown_memory() else {
            return Vec::new();
        };
        if let Some(id) = &id
            && !memory
                .types
                .as_ref()
                .is_some_and(|types| types.iter().any(|kind| &kind.id == id))
        {
            return Vec::new();
        }
        self.filters.type_id = id;
        self.retain_highlight();
        self.todo_filter_changed()
    }

    pub(super) fn set_filter_text(&mut self, text: &str) -> Vec<Cmd> {
        let Some(scope) = self.filter_scope() else {
            return Vec::new();
        };
        self.filters_mut(scope).text = text.replace(['\r', '\n'], " ");
        self.retain_highlight();
        if scope == FilterScope::Issues {
            self.todo_filter_changed()
        } else {
            Vec::new()
        }
    }

    pub(super) fn clear_filters(&mut self) -> Vec<Cmd> {
        let issues = match self.filter_scope() {
            Some(FilterScope::Issues) => {
                self.filters.reset();
                true
            }
            Some(FilterScope::Board) => {
                self.board_filters.reset();
                false
            }
            None => return Vec::new(),
        };
        self.retain_highlight();
        if issues {
            self.todo_filter_changed()
        } else {
            Vec::new()
        }
    }

    fn after_open(&mut self, refreshed: bool) -> Vec<Cmd> {
        let Some((listing, memory)) = self.listing() else {
            return Vec::new();
        };
        let start = listing.done_waiting || (refreshed && memory.show_done == ShowDone::On);
        listing.done_waiting = false;
        if start { self.start_done() } else { Vec::new() }
    }

    pub(super) fn page_loaded(
        &mut self,
        epoch: u64,
        project: &str,
        generation: u64,
        request: PageRequest,
        result: Result<IssuesPage, JiraError>,
    ) -> Vec<Cmd> {
        let cmds = self.show_page(epoch, project, generation, request, result);
        self.replay_kept_on_issues(generation);
        cmds
    }

    fn show_page(
        &mut self,
        epoch: u64,
        project: &str,
        generation: u64,
        request: PageRequest,
        result: Result<IssuesPage, JiraError>,
    ) -> Vec<Cmd> {
        if !self.live(epoch, project, generation) {
            return Vec::new();
        }
        if request.query.scope == Scope::DoneRecent {
            self.done_page(&request, result)
        } else {
            self.open_page(request, result)
        }
    }

    fn open_page(
        &mut self,
        request: PageRequest,
        result: Result<IssuesPage, JiraError>,
    ) -> Vec<Cmd> {
        let page = match result {
            Ok(page) => page,
            Err(error) => {
                let text = copy::issues_failure_line(&error);
                let Some((listing, memory)) = self.listing() else {
                    return Vec::new();
                };
                if listing.refresh.take().is_some() {
                    listing.banner = Some(Banner::Refresh(text));
                } else if memory.open.is_empty() {
                    self.open_failed(&text, false);
                    return Vec::new();
                } else {
                    listing.open_paging = Paging::resting(memory.open_capped);
                    listing.banner = Some(Banner::Page {
                        text,
                        resume: request,
                    });
                }
                return self.after_open(false);
            }
        };
        let (appended, first_rows) = {
            let Some((listing, memory)) = self.listing() else {
                return Vec::new();
            };
            if let Some(refresh) = listing.refresh.as_mut() {
                (refresh.list.append(page, 0), false)
            } else {
                let was_empty = memory.open.is_empty();
                let appended = memory.open.append(page, 0);
                listing.open_paging = Paging::of(&appended);
                (appended, was_empty && !memory.open.is_empty())
            }
        };
        let mut cmds = self.after_append(appended);
        if first_rows && let Some(project) = self.issues.as_ref().map(|load| load.project.clone()) {
            cmds.extend(self.persist_choice(&project));
        }
        cmds
    }

    fn done_page(
        &mut self,
        request: &PageRequest,
        result: Result<IssuesPage, JiraError>,
    ) -> Vec<Cmd> {
        let first = request.token.is_none();
        let Some((listing, memory)) = self.listing() else {
            return Vec::new();
        };
        let page = match result {
            Ok(page) => page,
            Err(error) => {
                let text = copy::issues_failure_line(&error);
                listing.done_paging = Paging::resting(memory.done_capped);
                if listing.done_refresh.take().is_some() {
                    listing.banner = Some(Banner::Done(text));
                } else if first {
                    memory.show_done = ShowDone::Off;
                    listing.banner = Some(Banner::Done(text));
                } else {
                    listing.banner = Some(Banner::Page {
                        text,
                        resume: request.clone(),
                    });
                }
                return Vec::new();
            }
        };
        let taken = memory.open.len();
        let appended = if let Some(list) = listing.done_refresh.as_mut() {
            list.append(page, taken)
        } else {
            if first {
                memory.show_done = ShowDone::On;
                memory.done_loaded = true;
            }
            let appended = memory.done.append(page, taken);
            listing.done_paging = Paging::of(&appended);
            appended
        };
        match appended {
            Appended::Next(next) => self.load_page(next).into_iter().collect(),
            Appended::Complete | Appended::Capped => {
                let capped = appended == Appended::Capped;
                if let Some((listing, memory)) = self.listing() {
                    if let Some(list) = listing.done_refresh.take() {
                        memory.done = list;
                    }
                    memory.done_capped = capped;
                    listing.done_paging = Paging::resting(capped);
                }
                Vec::new()
            }
        }
    }

    fn start_done(&mut self) -> Vec<Cmd> {
        self.restamp();
        let project = self
            .issues
            .as_ref()
            .map(|load| load.project.clone())
            .unwrap_or_default();
        let Some((listing, memory)) = self.listing() else {
            return Vec::new();
        };
        listing.clear_done_banner();
        if memory.open.len() >= ISSUE_CAP {
            if memory.show_done == ShowDone::Pending {
                memory.show_done = ShowDone::On;
                memory.done_loaded = true;
            }
            listing.done_paging = Paging::resting(memory.done_capped);
            return Vec::new();
        }
        if memory.done_loaded {
            listing.done_refresh = Some(IssueList::default());
        }
        listing.done_paging = Paging::Fetching;
        let request = PageRequest {
            query: crate::jql::issues_search(&project, &memory.type_ids(), ListScope::DoneRecent),
            token: None,
        };
        self.load_page(request).into_iter().collect()
    }

    pub(super) fn toggle_show_done(&mut self) -> Vec<Cmd> {
        if self.place != Place::Main {
            return Vec::new();
        }
        let listed = self
            .listing()
            .is_some_and(|(listing, memory)| !listing.is_skeleton(memory));
        if !listed {
            return Vec::new();
        }
        self.filters.pinned.clear();
        let Some((listing, memory)) = self.listing() else {
            return Vec::new();
        };
        let busy = listing.open_busy();
        let mut stop_done = false;
        let mut turned_on = false;
        match memory.show_done {
            ShowDone::Off => {
                memory.show_done = if memory.done_loaded {
                    ShowDone::On
                } else {
                    ShowDone::Pending
                };
                if busy {
                    listing.done_waiting = true;
                    return Vec::new();
                }
                turned_on = true;
            }
            ShowDone::Pending | ShowDone::On => {
                memory.show_done = ShowDone::Off;
                listing.done_waiting = false;
                listing.clear_done_banner();
                if listing.done_busy() {
                    listing.done_refresh = None;
                    listing.done_paging = Paging::resting(memory.done_capped);
                    stop_done = true;
                }
            }
        }
        if stop_done {
            self.restamp();
        }
        if turned_on {
            self.start_done()
        } else {
            Vec::new()
        }
    }

    pub(super) fn toggle_group(&mut self, id: &str) -> Vec<Cmd> {
        if self.place != Place::Main {
            return Vec::new();
        }
        if let Some((_, memory)) = self.listing()
            && !memory.collapsed.remove(id)
        {
            memory.collapsed.insert(id.to_string());
        }
        Vec::new()
    }

    pub(super) fn select_issue(&mut self, key: &str) -> Vec<Cmd> {
        if self.place != Place::Main || self.listed_row(key).is_none() {
            return Vec::new();
        }
        self.highlight = Some(key.to_string());
        self.open_issue(key)
    }

    pub(super) fn open_highlighted(&mut self) -> Vec<Cmd> {
        if self.place != Place::Main {
            return Vec::new();
        }
        let Some(key) = self.highlight.clone() else {
            return Vec::new();
        };
        self.open_issue(&key)
    }

    pub(super) fn move_highlight(&mut self, forward: bool) -> Vec<Cmd> {
        if self.place != Place::Main {
            return Vec::new();
        }
        let keys = self.visible_keys();
        let Some(last) = keys.len().checked_sub(1) else {
            return Vec::new();
        };
        let at = self
            .highlight
            .as_ref()
            .and_then(|key| keys.iter().position(|shown| shown == key));
        let next = match at {
            None => 0,
            Some(at) if forward => (at + 1).min(last),
            Some(at) => at.saturating_sub(1),
        };
        let key = keys[next].clone();
        self.highlight = Some(key.clone());
        if self.nav.is_some() {
            self.open_issue(&key)
        } else {
            Vec::new()
        }
    }

    pub(super) fn retain_highlight(&mut self) {
        self.settle_pill();
        let Some(key) = self.highlight.as_ref() else {
            return;
        };
        if !self.visible_keys().contains(key) {
            self.highlight = None;
        }
    }

    pub(super) fn listed_row(&self, key: &str) -> Option<IssueRow> {
        let (_, memory) = self.shown_memory()?;
        memory
            .open
            .rows()
            .iter()
            .chain(memory.todo_rows())
            .chain(memory.done.rows())
            .find(|row| row.key == key)
            .cloned()
    }

    pub(super) fn shown_memory(&self) -> Option<(&Listing, &ProjectMemory)> {
        let load = self.issues.as_ref()?;
        let memory = self.memories.get(&load.project)?;
        match &load.state {
            IssuesState::Listing(listing) if !listing.is_skeleton(memory) => {
                Some((listing, memory))
            }
            IssuesState::Listing(_) | IssuesState::Skeleton | IssuesState::Failed(_) => None,
        }
    }

    pub(super) fn visible_keys(&self) -> Vec<String> {
        let Some((_, memory)) = self.shown_memory() else {
            return Vec::new();
        };
        shown_keys(self.visible_groups(memory), &memory.collapsed)
    }

    pub(super) fn open_issue(&mut self, key: &str) -> Vec<Cmd> {
        if self.pane.as_ref().is_some_and(|pane| pane.key == key) {
            self.restart_from(Start::IssueRow(key.to_owned()));
            return Vec::new();
        }
        let Some(row) = self.listed_row(key).or_else(|| {
            self.last_created
                .clone()
                .filter(|created| created.key == key)
        }) else {
            return Vec::new();
        };
        self.open_issue_pane(
            &row.key,
            Some(&row),
            Start::IssueRow(row.key.clone()),
            false,
        )
    }

    pub(super) fn issues_view(&self, load: &IssuesLoad) -> IssuesView {
        let selected = self.highlight.as_deref();
        let idle = ToggleView {
            label: copy::SHOW_DONE.to_string(),
            on: false,
            pending: false,
            enabled: false,
        };
        let (toolbar, state) = match (&load.state, self.memories.get(&load.project)) {
            (IssuesState::Failed(text), _) => (
                ToolbarView {
                    show_done: idle,
                    count: None,
                    count_quiet: false,
                    indicator: Indicator::RefreshFailed,
                    filters: self.idle_filter_bar(),
                },
                Shown::Failed(text.clone()),
            ),
            (IssuesState::Listing(listing), Some(memory)) if !listing.is_skeleton(memory) => {
                self.listing_view(listing, memory, selected)
            }
            _ => (
                ToolbarView {
                    show_done: idle,
                    count: None,
                    count_quiet: false,
                    indicator: Indicator::Refreshing,
                    filters: self.idle_filter_bar(),
                },
                Shown::Loading,
            ),
        };
        let throttle = match &load.state {
            IssuesState::Listing(_) => self
                .memories
                .get(&load.project)
                .and_then(|memory| throttle_view(memory.todo.as_ref())),
            IssuesState::Skeleton | IssuesState::Failed(_) => None,
        };
        IssuesView {
            project_key: load.project.clone(),
            project_name: self.project_name(&load.project),
            toolbar,
            state,
            throttle,
        }
    }

    fn listing_view(
        &self,
        listing: &Listing,
        memory: &ProjectMemory,
        selected: Option<&str>,
    ) -> (ToolbarView, Shown) {
        let on = memory.show_done == ShowDone::On;
        let groups = self.visible_groups(memory);
        let todo = memory.todo.as_ref();
        let todo_shown: usize = groups
            .iter()
            .filter(|group| group.category == Category::ToDo)
            .map(|group| group.rows.len())
            .sum();
        let displayed: usize = groups.iter().map(|group| group.rows.len()).sum();
        let others = displayed - todo_shown;
        let in_flight = listing.open_busy()
            || listing.done_busy()
            || listing.done_waiting
            || memory.show_done == ShowDone::Pending;
        let indicator = if in_flight {
            Indicator::Refreshing
        } else if listing.banner.is_some() {
            Indicator::RefreshFailed
        } else {
            Indicator::Updated
        };
        let toolbar = ToolbarView {
            show_done: ToggleView {
                label: if on {
                    copy::SHOWING_DONE
                } else {
                    copy::SHOW_DONE
                }
                .to_string(),
                on,
                pending: memory.show_done == ShowDone::Pending,
                enabled: true,
            },
            count: None,
            count_quiet: false,
            indicator,
            filters: self.filter_bar(memory),
        };
        let banner = listing.banner.as_ref().map(|banner| match banner {
            Banner::Refresh(cause) => copy::refresh_banner(cause),
            Banner::Done(cause) => copy::done_banner(cause),
            Banner::Page { text, .. } => copy::incomplete_banner(text),
        });
        let loading_more = (listing.open_paging == Paging::Fetching && listing.refresh.is_none())
            || (on
                && listing.done_paging == Paging::Fetching
                && listing.done_refresh.is_none()
                && !memory.done.is_empty());
        let cap_notice =
            listing.open_paging == Paging::Capped || (on && listing.done_paging == Paging::Capped);
        let (count, count_quiet) = view_count(todo, todo_shown, others, cap_notice);
        let toolbar = ToolbarView {
            count: Some(count),
            count_quiet,
            ..toolbar
        };
        let answered_empty = todo.is_some_and(|todo| !todo.on_screen()) && !holds_a_state(todo);
        let empty_view = displayed == 0 && !holds_a_state(todo);
        if empty_view && (in_scope(memory) > 0 || (answered_empty && self.filters.active())) {
            let line = no_match_line(cap_notice, todo, banner.is_some(), in_flight);
            return (
                toolbar,
                Shown::NoMatch {
                    line: line.to_string(),
                    cap_notice,
                    loading_more,
                    banner,
                },
            );
        }
        if empty_view && listing.open_paging != Paging::Fetching {
            return (toolbar, Shown::Empty { banner });
        }
        let views = groups
            .iter()
            .map(|group| {
                let foot = (group.category == Category::ToDo).then(|| {
                    todo_foot(
                        todo,
                        listing.banner.as_ref(),
                        group.rows.len(),
                        others,
                        self.filters.active(),
                    )
                });
                self.group_view(group, memory, selected, foot.flatten())
            })
            .collect();
        (
            toolbar,
            Shown::Groups {
                groups: views,
                cap_notice,
                loading_more,
                banner,
            },
        )
    }

    fn group_view(
        &self,
        group: &Group<'_>,
        memory: &ProjectMemory,
        selected: Option<&str>,
        foot: Option<GroupFoot>,
    ) -> GroupView {
        let expanded = !memory.collapsed.contains(&group.id);
        let todo = memory.todo.as_ref();
        let is_todo = group.category == Category::ToDo;
        let head = if is_todo {
            todo_head(todo, group.rows.len())
        } else {
            TodoHead {
                text: group.rows.len().to_string(),
                label: copy::issue_count(group.rows.len()),
            }
        };
        GroupView {
            head: GroupHead {
                id: group.id.clone(),
                name: group.name.clone(),
                category: group.category,
                count_text: head.text,
                count_label: head.label,
                expanded,
            },
            dimmed: is_todo && todo.is_some_and(TodoGroup::filtering),
            foot,
            rows: if expanded {
                group
                    .rows
                    .iter()
                    .map(|row| self.row_view(row, memory, selected))
                    .collect()
            } else {
                Vec::new()
            },
        }
    }

    fn idle_filter_bar(&self) -> FilterBarView {
        FilterBarView {
            types: type_chips([], self.filters.type_id.as_deref()),
            text: self.filters.text.clone(),
            text_revision: self.filters.revision,
            clear: self
                .filters
                .active()
                .then_some(ClearView { enabled: false }),
            enabled: false,
            jql: None,
            jql_note: None,
            pills: idle_pills(&self.filters),
        }
    }

    fn filter_bar(&self, memory: &ProjectMemory) -> FilterBarView {
        let chosen = self.filters.type_id.as_deref();
        let offered = memory.types.as_deref().unwrap_or_default();
        let types = type_chips(offered, chosen);
        let type_name = chosen.and_then(|id| {
            offered
                .iter()
                .find(|kind| kind.id == id)
                .map(|kind| kind.name.as_str())
        });
        let project = self
            .issues
            .as_ref()
            .map(|load| load.project.as_str())
            .unwrap_or_default();
        let jira_query = memory
            .todo
            .as_ref()
            .filter(|todo| !todo.on_screen())
            .map(TodoGroup::current_query);
        FilterBarView {
            types,
            text: self.filters.text.clone(),
            text_revision: self.filters.revision,
            clear: self.filters.active().then_some(ClearView { enabled: true }),
            enabled: true,
            jql: Some(match jira_query {
                Some(query) => query.jql(),
                None => jql::issues_echo(
                    project,
                    type_name,
                    &self.filters.values,
                    &self.filters.text,
                    memory.show_done != ShowDone::Off,
                ),
            }),
            jql_note: jira_query.map(|query| {
                if query.counts() {
                    copy::JIRA_COUNT_APPROXIMATE
                } else {
                    copy::NO_COUNT_ASKED
                }
                .to_owned()
            }),
            pills: self.pills_view(memory),
        }
    }

    pub(super) fn row_matches(&self, key: &str) -> bool {
        let needle = self.filters.needle();
        self.listed_row(key).is_some_and(|row| {
            self.filters
                .matches_with(&self.shown_row(&row), needle.as_deref())
        })
    }

    pub(super) fn pin_listed(&mut self, key: &str, listed: bool) {
        if listed {
            self.filters.pinned.insert(key.to_owned());
        }
    }

    fn visible_groups<'a>(&self, memory: &'a ProjectMemory) -> Vec<Group<'a>> {
        let needle = self.filters.needle();
        let listed = |row: &&IssueRow| self.filters.lists(&self.shown_row(row), needle.as_deref());
        let (others, todo_rows) = split_rows(memory);
        let done: Vec<&IssueRow> = shown_done(memory).into_iter().filter(listed).collect();
        let mut groups = group(
            others.into_iter().filter(listed),
            done,
            &memory.statuses,
            |key| memory.listed_unranked(key),
        );
        let todo = memory.todo.as_ref();
        let by_values = |row: &&IssueRow| self.filters.lists_by_values(&self.shown_row(row));
        let rows: Vec<&IssueRow> = match todo {
            Some(todo) if todo.on_screen() => todo_rows.into_iter().filter(listed).collect(),
            Some(todo) if todo.shown.is_whole() && !todo.filtering() => {
                todo_rows.into_iter().filter(by_values).collect()
            }
            _ => todo_rows,
        };
        let drawn =
            !todo.is_some_and(TodoGroup::on_screen) || !rows.is_empty() || self.filters.active();
        if drawn {
            let at = groups
                .iter()
                .position(|group| group.category > Category::ToDo)
                .unwrap_or(groups.len());
            groups.insert(
                at,
                Group {
                    id: group_id(Category::ToDo, copy::TODO_GROUP),
                    name: copy::TODO_GROUP.to_owned(),
                    category: Category::ToDo,
                    rows,
                },
            );
        }
        groups
    }

    fn row_view(&self, row: &IssueRow, memory: &ProjectMemory, selected: Option<&str>) -> RowView {
        let shown = self.shown_row(row);
        let epic = shown.fields.parent.as_ref().map(|parent| EpicChip {
            opens: self.in_selected_project(&parent.key),
            key: parent.key.clone(),
            summary: Some(epic_summary(parent, &memory.epics))
                .filter(|summary| !summary.is_empty())
                .unwrap_or_else(|| parent.key.clone()),
        });
        let selected = selected == Some(shown.key.as_str());
        self.row_view_with(&shown, selected, epic, None)
    }

    pub(super) fn row_view_with(
        &self,
        row: &IssueRow,
        selected: bool,
        epic: Option<EpicChip>,
        more_labels: Option<String>,
    ) -> RowView {
        RowView {
            key: row.key.clone(),
            summary: row.fields.summary.clone(),
            status: self.shown_status(&row.key, &row.fields.status),
            selected,
            saving: self.issue_saving(&row.key),
            priority: row
                .fields
                .priority
                .as_ref()
                .map(|priority| priority.name.clone()),
            issue_type: row.fields.issuetype.as_ref().map(|kind| kind.name.clone()),
            labels: row.fields.labels.iter().take(2).cloned().collect(),
            more_labels,
            epic,
            assignee: assignee_of(row),
            age: self.age_of(row, copy::age),
            move_to: MoveControl::Hidden,
            targets: Vec::new(),
            checkbox: None,
        }
    }

    pub(super) fn age_of(&self, row: &IssueRow, wording: fn(i64, i64) -> String) -> String {
        row.fields
            .updated_at()
            .map_or_else(String::new, |updated| wording(updated, self.now))
    }
}

pub(super) fn assignee_of(row: &IssueRow) -> Option<String> {
    row.fields
        .assignee
        .as_ref()
        .map(|assignee| assignee.display_name.clone())
}

fn no_match_line(
    cap_notice: bool,
    todo: Option<&TodoGroup>,
    banner: bool,
    in_flight: bool,
) -> &'static str {
    if cap_notice && todo.is_none_or(TodoGroup::on_screen) {
        copy::NO_MATCH_CAPPED
    } else if banner {
        copy::NO_MATCH_INCOMPLETE
    } else if in_flight {
        copy::NO_MATCH_YET
    } else {
        copy::NO_MATCH
    }
}

fn split_rows(memory: &ProjectMemory) -> (Vec<&IssueRow>, Vec<&IssueRow>) {
    let open_keys: HashSet<&str> = memory
        .open
        .rows()
        .iter()
        .map(|row| row.key.as_str())
        .collect();
    let held: HashSet<&str> = memory
        .todo_rows()
        .iter()
        .map(|row| row.key.as_str())
        .collect();
    let mut others = Vec::new();
    let mut todo = Vec::new();
    let mut moved_in = Vec::new();
    for row in memory.open.rows() {
        if !todo_category(memory, row) {
            others.push(row);
        } else if memory.todo.is_none() {
            todo.push(row);
        } else if memory
            .todo
            .as_ref()
            .is_some_and(|group| !held.contains(row.key.as_str()) && group.shown.query.admits(row))
        {
            moved_in.push(row);
        }
    }
    for row in memory.todo_rows() {
        if !left_todo(memory, row) {
            todo.push(row);
        } else if !open_keys.contains(row.key.as_str()) {
            others.push(row);
        }
    }
    todo.extend(moved_in);
    (others, todo)
}

fn shown_done(memory: &ProjectMemory) -> Vec<&IssueRow> {
    if memory.show_done != ShowDone::On {
        return Vec::new();
    }
    let held: HashSet<&str> = memory
        .open
        .rows()
        .iter()
        .chain(memory.todo_rows())
        .map(|row| row.key.as_str())
        .collect();
    memory
        .done
        .rows()
        .iter()
        .filter(|row| !held.contains(row.key.as_str()))
        .collect()
}

pub(super) fn scoped_rows(memory: &ProjectMemory) -> impl Iterator<Item = &IssueRow> {
    let (others, todo) = split_rows(memory);
    others.into_iter().chain(todo).chain(shown_done(memory))
}

fn in_scope(memory: &ProjectMemory) -> usize {
    scoped_rows(memory).count()
}
