use jira_api::{IssueRow, JiraError};

use super::board_filters::FilterScope;
use super::issues_groups::{
    group_foot, group_header, head_text, holds_a_state, refused_view, throttle_view, view_count,
};
use super::pills::{epic_summary, idle_pills};
use super::{AppModel, Cmd, Opened, Place};
use crate::copy;
use crate::jql;
use crate::snapshot::{
    ClearView, EpicChip, FilterBarView, GroupHead, GroupView, Indicator, IssuesState as Shown,
    IssuesView, ListId, MoveControl, RowView, ToggleView, ToolbarView, ViewKind,
};
use crate::state::filters::type_chips;
use crate::state::groups::{Group, GroupKind, StatusBook, shown_keys};
use crate::state::issues::{IssuesLoad, IssuesState, Listing, ProjectMemory, ShowDone};
use crate::state::issues_group::IssuesGroup;
use crate::state::navigation::Start;
use crate::state::paged_list::{Header, Phase};

impl AppModel {
    pub(super) fn start_project(&mut self, key: &str) -> Vec<Cmd> {
        let mut cmds = self.clear_detail();
        cmds.extend(self.leave_project());
        for memory in self.memories.values_mut() {
            memory.groups.refused.clear();
        }
        self.leave_epics();
        self.leave_board();
        self.current = Some(key.to_string());
        self.filters.reset();
        self.board_filters.reset();
        self.forget_hidden_when_unfiltered(key);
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
        let (state, kept_types) = match self.memories.get(key) {
            Some(memory) => (
                IssuesState::Listing(Box::new(Listing::remembered())),
                Some(memory.types.clone()),
            ),
            None => (IssuesState::Skeleton, None),
        };
        let asks_now = kept_types.filter(|_| self.groups_need_filter_search(key));
        self.issues = Some(IssuesLoad {
            project: key.to_string(),
            generation,
            state,
            searched: asks_now
                .as_ref()
                .map_or_else(Vec::new, |_| GroupKind::ALL.to_vec()),
        });
        let mut cmds: Vec<Cmd> = stop
            .into_iter()
            .chain([self.load_issues(key, generation)])
            .collect();
        if let Some(types) = asks_now {
            cmds.extend(self.open_groups(key, types.as_deref(), generation, &[]));
        }
        cmds
    }

    pub(super) fn leave_project(&mut self) -> Vec<Cmd> {
        self.pause.stop();
        let Some(project) = self
            .issues
            .as_ref()
            .map(|load| load.project.clone())
            .or_else(|| self.current.clone())
        else {
            return Vec::new();
        };
        let away = self.issues.is_none();
        let Some(memory) = self.memories.get_mut(&project) else {
            return Vec::new();
        };
        let waiting = memory.groups.waiting_kinds();
        if away && waiting.is_empty() {
            return Vec::new();
        }
        memory.groups = std::mem::take(&mut memory.groups).left();
        waiting
            .into_iter()
            .map(|kind| Cmd::StopList {
                list: ListId::Issues(kind),
                counts: true,
            })
            .collect()
    }

    pub(super) fn leave_issues_view(&mut self) -> Vec<ListId> {
        self.pause.stop();
        let Some(load) = self.issues.as_ref() else {
            return Vec::new();
        };
        let Some(memory) = self.memories.get_mut(&load.project) else {
            return Vec::new();
        };
        let (groups, kept) = std::mem::take(&mut memory.groups).left_view();
        memory.groups = groups;
        kept.into_iter().map(ListId::Issues).collect()
    }

    fn load_issues(&self, project: &str, generation: u64) -> Cmd {
        Cmd::LoadIssues {
            epoch: self.epoch,
            project: project.to_string(),
            generation,
        }
    }

    fn restamp(&mut self) -> u64 {
        let generation = self.next_generation();
        if let Some(load) = self.issues.as_mut() {
            load.generation = generation;
            load.searched.clear();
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
        match &mut load.state {
            IssuesState::Failed(_) => {
                load.state = IssuesState::Skeleton;
                self.filters.values.close_list();
                let stop = self.clear_detail();
                self.highlight = None;
                let generation = self.restamp();
                stop.into_iter()
                    .chain([self.load_issues(&project, generation)])
                    .collect()
            }
            IssuesState::Listing(listing) if listing.banner.is_some() => self.reread_issues(),
            IssuesState::Listing(_) | IssuesState::Skeleton => Vec::new(),
        }
    }

    pub(super) fn refresh_issues(&mut self) -> Vec<Cmd> {
        if self.place != Place::Main {
            return Vec::new();
        }
        match self.issues.as_ref().map(|load| &load.state) {
            Some(IssuesState::Listing(listing)) if !listing.reading => self.reread_issues(),
            Some(IssuesState::Failed(_)) => self.retry_issues(),
            Some(IssuesState::Listing(_) | IssuesState::Skeleton) | None => Vec::new(),
        }
    }

    fn reread_issues(&mut self) -> Vec<Cmd> {
        let Some(load) = self.issues.as_mut() else {
            return Vec::new();
        };
        let project = load.project.clone();
        if let IssuesState::Listing(listing) = &mut load.state {
            listing.banner = None;
            listing.reading = true;
        }
        let generation = self.restamp();
        vec![self.load_issues(&project, generation)]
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
                self.open_failed(&copy::issues_failure_line(&error));
                return self.open_failed_groups(project, generation);
            }
        };
        let Opened {
            statuses,
            types,
            epics,
            epic_types,
        } = opened;
        let group_types = types.clone();
        let skeleton = matches!(
            self.issues.as_ref().map(|load| &load.state),
            Some(IssuesState::Skeleton)
        );
        if skeleton {
            let mut memory = ProjectMemory::new(StatusBook::new(&statuses), epics, types);
            memory.epic_types = epic_types;
            self.memories.insert(project.to_string(), memory);
            if let Some(load) = self.issues.as_mut() {
                load.state = IssuesState::Listing(Box::new(Listing::fresh()));
            }
        } else {
            let Some((listing, memory)) = self.listing() else {
                return Vec::new();
            };
            listing.reading = false;
            memory.statuses = StatusBook::new(&statuses);
            memory.epics = epics;
            memory.types = types;
            memory.epic_types = epic_types.or_else(|| memory.epic_types.take());
            self.filters.pinned.clear();
            self.drop_unoffered_type();
        }
        let searched = self
            .issues
            .as_ref()
            .map(|load| load.searched.clone())
            .unwrap_or_default();
        let mut cmds = self.open_groups(project, group_types.as_deref(), generation, &searched);
        cmds.extend(self.persist_choice(project));
        cmds
    }

    fn open_failed(&mut self, text: &str) {
        let Some(load) = self.issues.as_mut() else {
            return;
        };
        match &mut load.state {
            IssuesState::Skeleton => load.state = IssuesState::Failed(text.to_string()),
            IssuesState::Failed(_) => {}
            IssuesState::Listing(listing) => {
                listing.reading = false;
                listing.banner = Some(text.to_string());
            }
        }
        if matches!(load.state, IssuesState::Failed(_)) {
            self.filters.values.close_list();
        }
    }

    fn drop_unoffered_type(&mut self) {
        let Some(id) = self.filters.type_id.clone() else {
            return;
        };
        let Some(project) = self.issues.as_ref().map(|load| load.project.clone()) else {
            return;
        };
        let offered = self
            .memories
            .get(&project)
            .and_then(|memory| memory.types.as_ref())
            .is_some_and(|types| types.iter().any(|kind| kind.id == id));
        if !offered {
            self.filters.type_id = None;
            self.forget_hidden_when_unfiltered(&project);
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
        let before = self.filters.clauses();
        self.filters.type_id = id;
        self.retain_highlight();
        self.query_edited(&before)
    }

    pub(super) fn set_filter_text(&mut self, text: &str) -> Vec<Cmd> {
        let Some(scope) = self.filter_scope() else {
            return Vec::new();
        };
        let before = self.filters.clauses();
        self.filters_mut(scope).text = text.replace(['\r', '\n'], " ");
        self.retain_highlight();
        if scope == FilterScope::Issues {
            self.query_edited(&before)
        } else {
            Vec::new()
        }
    }

    pub(super) fn clear_filters(&mut self) -> Vec<Cmd> {
        let before = self.filters.clauses();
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
        if !issues {
            Vec::new()
        } else if self.filters.clauses() == before {
            self.ask_unanswered_filters()
        } else {
            self.query_edited(&before)
        }
    }

    pub(super) fn search_whole_project(&mut self) -> Vec<Cmd> {
        if !matches!(self.filter_scope(), Some(FilterScope::Issues)) {
            return Vec::new();
        }
        let before = self.filters.clauses();
        self.filters.clear_except_text();
        self.retain_highlight();
        self.query_edited(&before)
    }

    pub(super) fn toggle_show_done(&mut self) -> Vec<Cmd> {
        if self.place != Place::Main {
            return Vec::new();
        }
        let Some((_, memory)) = self.shown_memory() else {
            return Vec::new();
        };
        let on = memory.show_done == ShowDone::On;
        let Some(project) = self.issues_project() else {
            return Vec::new();
        };
        self.filters.pinned.clear();
        if on {
            self.show_done_off(&project)
        } else {
            self.show_done_on(&project)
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
        memory.groups.rows().find(|row| row.key == key).cloned()
    }

    pub(super) fn shown_memory(&self) -> Option<(&Listing, &ProjectMemory)> {
        let load = self.issues.as_ref()?;
        let memory = self.memories.get(&load.project)?;
        match &load.state {
            IssuesState::Listing(listing) if !memory.shows_skeleton() => Some((listing, memory)),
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
            (IssuesState::Listing(listing), Some(memory)) if !memory.shows_skeleton() => {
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
                .and_then(|memory| throttle_view(&memory.groups)),
            IssuesState::Skeleton | IssuesState::Failed(_) => None,
        };
        let refused = match &load.state {
            IssuesState::Listing(_) if throttle.is_none() => self
                .memories
                .get(&load.project)
                .and_then(|memory| refused_view(&memory.groups)),
            IssuesState::Listing(_) | IssuesState::Skeleton | IssuesState::Failed(_) => None,
        };
        IssuesView {
            project_key: load.project.clone(),
            project_name: self.project_name(&load.project),
            toolbar,
            state,
            throttle,
            refused,
        }
    }

    fn listing_view(
        &self,
        listing: &Listing,
        memory: &ProjectMemory,
        selected: Option<&str>,
    ) -> (ToolbarView, Shown) {
        let on = memory.show_done == ShowDone::On;
        let narrowed = self.narrowed_groups(memory);
        let displayed: usize = narrowed.iter().map(|(_, rows)| rows.len()).sum();
        let unread = narrowed.iter().all(|(group, _)| first_page_failed(group));
        let headers: Vec<Header> = narrowed
            .iter()
            .filter(|(group, _)| unread || !first_page_failed(group))
            .map(|(group, rows)| group_header(group, rows.len()))
            .collect();
        let filtering = memory.groups.iter().any(IssuesGroup::in_filter_spell);
        let in_flight = listing.reading
            || memory
                .groups
                .iter()
                .any(|group| group.refresh.is_some() || group.shown.in_first_run());
        let indicator = if in_flight {
            Indicator::Refreshing
        } else if listing.banner.is_some() {
            Indicator::RefreshFailed
        } else {
            Indicator::Updated
        };
        let pending = memory
            .groups
            .get(GroupKind::Done)
            .is_some_and(|done| done.shown.in_first_run());
        let (count, count_quiet) = view_count(&headers, filtering);
        let toolbar = ToolbarView {
            show_done: ToggleView {
                label: if on {
                    copy::SHOWING_DONE
                } else {
                    copy::SHOW_DONE
                }
                .to_string(),
                on,
                pending,
                enabled: true,
            },
            count: Some(count),
            count_quiet,
            indicator,
            filters: self.filter_bar(memory),
        };
        let banner = listing.banner.as_deref().map(copy::refresh_banner);
        let settled = !holds_a_state(&memory.groups);
        let answered = memory.groups.iter().any(IssuesGroup::asks_jira);
        let empty_view = displayed == 0 && settled;
        let in_scope = memory.groups.rows().count();
        let listed = memory.groups.iter().any(IssuesGroup::lists_a_filter);
        if empty_view && (in_scope > 0 || listed || (answered && self.filters.active())) {
            let line = no_match_line(banner.is_some(), in_flight);
            let search_whole = line == copy::NO_MATCH && self.offers_whole_project(memory);
            return (
                toolbar,
                Shown::NoMatch {
                    line: line.to_string(),
                    banner,
                    search_whole,
                },
            );
        }
        if empty_view {
            return (toolbar, Shown::Empty { banner });
        }
        let blank = !narrowed
            .iter()
            .any(|(group, rows)| drawn(group, rows.len(), displayed));
        let views = narrowed
            .iter()
            .filter(|(group, rows)| {
                drawn(group, rows.len(), displayed) || (blank && group.kind() == GroupKind::ToDo)
            })
            .map(|(group, rows)| self.group_view(group, rows, memory, selected))
            .collect();
        (
            toolbar,
            Shown::Groups {
                groups: views,
                banner,
            },
        )
    }

    fn offers_whole_project(&self, memory: &ProjectMemory) -> bool {
        !self.filters.text.trim().is_empty()
            && (self.filters.type_id.is_some() || self.filters.values.active())
            && memory.groups.iter().all(IssuesGroup::whole)
    }

    fn group_view(
        &self,
        group: &IssuesGroup,
        rows: &[&IssueRow],
        memory: &ProjectMemory,
        selected: Option<&str>,
    ) -> GroupView {
        let kind = group.kind();
        let id = kind.id();
        let expanded = !memory.collapsed.contains(&id);
        let head = head_text(group_header(group, rows.len()));
        let awaited = !group.filtering()
            && memory
                .groups
                .iter()
                .any(|other| other.filtering() || other.shown.arriving());
        GroupView {
            list: ListId::Issues(kind),
            head: GroupHead {
                id,
                name: kind.name().to_owned(),
                category: kind.category(),
                count_text: head.text,
                count_label: head.label,
                expanded,
                busy: group.filtering(),
            },
            dimmed: group.filtering(),
            foot: group_foot(group, rows.len(), self.filters.active(), awaited),
            rows: if expanded {
                rows.iter()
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
        let asking: Vec<&IssuesGroup> = memory
            .groups
            .iter()
            .filter(|group| group.asks_jira())
            .collect();
        FilterBarView {
            types,
            text: self.filters.text.clone(),
            text_revision: self.filters.revision,
            clear: self.filters.active().then_some(ClearView { enabled: true }),
            enabled: true,
            jql: Some(if asking.is_empty() {
                jql::issues_echo(
                    project,
                    type_name,
                    &self.filters.values,
                    &self.filters.text,
                    memory.show_done == ShowDone::On,
                )
            } else {
                asking
                    .iter()
                    .map(|group| group.current_query().jql())
                    .collect::<Vec<_>>()
                    .join("\n")
            }),
            jql_note: (!asking.is_empty()).then(|| {
                if asking.iter().all(|group| group.current_query().counts()) {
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

    fn narrowed_groups<'a>(
        &self,
        memory: &'a ProjectMemory,
    ) -> Vec<(&'a IssuesGroup, Vec<&'a IssueRow>)> {
        let needle = self.filters.needle();
        let listed = |row: &&IssueRow| self.filters.lists(&self.shown_row(row), needle.as_deref());
        memory
            .groups
            .iter()
            .map(|group| {
                let held = group.shown.rows.rows().iter();
                let mut rows: Vec<&IssueRow> = if group.on_screen() {
                    held.filter(listed).collect()
                } else {
                    held.collect()
                };
                rows.sort_by_key(|row| group.shown.rows.listed_unranked(&row.key));
                (group, rows)
            })
            .collect()
    }

    fn visible_groups<'a>(&self, memory: &'a ProjectMemory) -> Vec<Group<'a>> {
        let narrowed = self.narrowed_groups(memory);
        let displayed: usize = narrowed.iter().map(|(_, rows)| rows.len()).sum();
        narrowed
            .into_iter()
            .filter(|(group, rows)| drawn(group, rows.len(), displayed))
            .map(|(group, rows)| {
                let kind = group.kind();
                Group {
                    id: kind.id(),
                    name: kind.name().to_owned(),
                    category: kind.category(),
                    rows,
                }
            })
            .collect()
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

fn first_page_failed(group: &IssuesGroup) -> bool {
    matches!(group.shown.phase, Phase::FailedEmpty { .. })
}

fn drawn(group: &IssuesGroup, rows: usize, displayed: usize) -> bool {
    rows > 0 || !group.shown.is_whole() || (group.kind() == GroupKind::ToDo && displayed > 0)
}

fn no_match_line(banner: bool, in_flight: bool) -> &'static str {
    if banner {
        copy::NO_MATCH_INCOMPLETE
    } else if in_flight {
        copy::NO_MATCH_YET
    } else {
        copy::NO_MATCH
    }
}

pub(super) fn scoped_rows(memory: &ProjectMemory) -> impl Iterator<Item = &IssueRow> {
    memory.groups.rows()
}
