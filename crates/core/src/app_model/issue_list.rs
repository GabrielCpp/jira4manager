use jira_api::{IssueRow, JiraError};

use super::board_filters::FilterScope;
use super::issue_lists::{added_views, end_views, refused_view, type_names, view_count};
use super::pills::epic_summary;
use super::{AppModel, Cmd, Opened, Place};
use crate::copy;
use crate::jql;
use crate::snapshot::{
    EpicChip, GroupHead, GroupView, Indicator, IssuesState as Shown, IssuesView, ListId,
    MoveControl, RowView, ToggleView, ToolbarView, ViewKind,
};
use crate::state::groups::{Group, ListKind, StatusBook, issue_groups, shown_keys};
use crate::state::issue_list::{IssuesLoad, IssuesState, Listing, ProjectMemory, ShowDone};
use crate::state::navigation::Start;

impl AppModel {
    pub(super) fn start_project(&mut self, key: &str) -> Vec<Cmd> {
        let mut cmds = self.clear_detail();
        cmds.extend(self.leave_project());
        for memory in self.memories.values_mut() {
            memory.lists.refused.forget();
        }
        self.forget_people();
        self.forget_values();
        cmds.extend(self.leave_epics());
        cmds.extend(self.leave_board());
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
        let state = match self.memories.get(key) {
            Some(_) => IssuesState::Listing(Box::new(Listing::remembered())),
            None => IssuesState::Skeleton,
        };
        self.issues = Some(IssuesLoad {
            project: key.to_string(),
            generation,
            state,
        });
        stop.into_iter()
            .chain([self.load_issues(key, generation)])
            .collect()
    }

    pub(super) fn leave_project(&mut self) -> Vec<Cmd> {
        self.pause.stop();
        let Some(project) = self.issues.as_ref().map(|load| load.project.clone()) else {
            return Vec::new();
        };
        self.leave_lists(&project)
    }

    pub(super) fn leave_issues_view(&mut self) -> Vec<ListId> {
        if let Some(project) = self.issues.as_ref().map(|load| load.project.clone()) {
            self.leave_lists(&project);
        }
        Vec::new()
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
            Some(IssuesState::Listing(listing)) if !listing.reading => {
                let mut cmds = self.refresh_people();
                cmds.extend(self.refresh_values());
                cmds.extend(self.reread_issues());
                cmds
            }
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
        let mut cmds = if self.filter_in_flight(&project) {
            self.begin_filtering(&project)
        } else {
            Vec::new()
        };
        let generation = self.restamp();
        cmds.push(self.load_issues(&project, generation));
        cmds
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
                return if self.filter_is_sent(project) {
                    self.send_filter(project)
                } else {
                    Vec::new()
                };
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
            self.drop_unoffered_types();
        }
        let mut cmds = if skeleton {
            self.open_lists(project, group_types.as_deref(), generation)
        } else {
            self.refresh_lists(project, generation)
        };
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

    pub(super) fn choose_type(&mut self, id: Option<&str>) -> Vec<Cmd> {
        if self.filter_scope() == Some(FilterScope::Board) {
            self.choose_board_type(id);
        }
        Vec::new()
    }

    pub(super) fn set_filter_text(&mut self, text: &str) -> Vec<Cmd> {
        match self.filter_scope() {
            Some(FilterScope::Board) => {
                self.filters_mut(FilterScope::Board).text = text.replace(['\r', '\n'], " ");
                self.retain_highlight();
                Vec::new()
            }
            Some(FilterScope::Issues) => self.set_issues_text(text),
            None if self.view == ViewKind::Issues => self.set_issues_text(text),
            None => Vec::new(),
        }
    }

    pub(super) fn clear_filters(&mut self) -> Vec<Cmd> {
        match self.filter_scope() {
            Some(FilterScope::Board) => {
                self.board_filters.reset();
                self.retain_highlight();
                Vec::new()
            }
            Some(FilterScope::Issues) => self.clear_issue_filters(),
            None if self.view == ViewKind::Issues => self.clear_issue_filters(),
            None => Vec::new(),
        }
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
        memory.lists.rows().find(|row| row.key == key).cloned()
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
        shown_keys(Self::issue_groups(memory), &memory.collapsed)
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
                    text: self.text_box(false),
                    types: Self::idle_type_picker(),
                    assignee: Self::idle_assignee_picker(),
                    pills: self.issue_pills(false),
                    jql: None,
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
                    text: self.text_box(false),
                    types: Self::idle_type_picker(),
                    assignee: Self::idle_assignee_picker(),
                    pills: self.issue_pills(false),
                    jql: None,
                },
                Shown::Loading,
            ),
        };
        let listed = match &load.state {
            IssuesState::Listing(_) => self.memories.get(&load.project),
            IssuesState::Skeleton | IssuesState::Failed(_) => None,
        };
        IssuesView {
            project_key: load.project.clone(),
            project_name: self.project_name(&load.project),
            toolbar,
            state,
            dimmed: listed.is_some_and(|memory| memory.lists.dimmed()),
            refused: listed.and_then(|memory| refused_view(&memory.lists, self.people_loading())),
        }
    }

    fn listing_view(
        &self,
        listing: &Listing,
        memory: &ProjectMemory,
        selected: Option<&str>,
    ) -> (ToolbarView, Shown) {
        let lists = &memory.lists;
        let on = memory.show_done == ShowDone::On;
        let groups = Self::issue_groups(memory);
        let displayed: usize = groups.iter().map(|group| group.rows.len()).sum();
        let in_flight = listing.reading || lists.restarting() || lists.paging();
        let indicator = if in_flight {
            Indicator::Refreshing
        } else if listing.banner.is_some() {
            Indicator::RefreshFailed
        } else {
            Indicator::Updated
        };
        let pending = lists.kept(ListKind::Done).is_some_and(|kept| {
            kept.restart.is_some() || (kept.shown.loading() && kept.shown.rows.is_empty())
        });
        let (count, count_quiet) = view_count(lists);
        let offered = memory.types.as_deref().unwrap_or_default();
        let names = type_names(offered, &lists.answered().types);
        let project = self
            .issues
            .as_ref()
            .map(|load| load.project.as_str())
            .unwrap_or_default();
        let toolbar = ToolbarView {
            show_done: ToggleView {
                label: copy::SHOW_DONE.to_string(),
                on,
                pending,
                enabled: true,
            },
            count: Some(count),
            count_quiet,
            indicator,
            text: self.text_box(true),
            types: self.type_picker(memory, true),
            assignee: self.assignee_picker(true),
            pills: self.issue_pills(true),
            jql: Some(jql::issues_echo(project, &names, on, lists.answered())),
        };
        let banner = listing.banner.as_deref().map(copy::refresh_banner);
        if displayed == 0 && lists.empty_and_whole() && !lists.restarting() {
            if lists.answered().is_empty() {
                return (toolbar, Shown::Empty { banner });
            }
            return (
                toolbar,
                Shown::NoMatch {
                    line: copy::NO_MATCH.to_string(),
                    banner,
                },
            );
        }
        let views = groups
            .iter()
            .map(|group| self.group_view(group, memory, selected))
            .collect();
        (
            toolbar,
            Shown::Groups {
                groups: views,
                ends: end_views(lists),
                added: added_views(lists),
                banner,
            },
        )
    }

    fn group_view(
        &self,
        group: &Group<'_>,
        memory: &ProjectMemory,
        selected: Option<&str>,
    ) -> GroupView {
        let kind = ListKind::of(group.category);
        let cut = memory
            .lists
            .shown(kind)
            .is_some_and(|list| !list.is_whole());
        let expanded = !memory.collapsed.contains(&group.id);
        GroupView {
            list: ListId::Issues(kind),
            head: GroupHead {
                id: group.id.clone(),
                name: group.name.clone(),
                category: group.category,
                count_text: copy::counted(group.rows.len(), cut),
                count_label: copy::issues_counted(group.rows.len(), cut),
                expanded,
                busy: false,
            },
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

    pub(super) fn issue_groups(memory: &ProjectMemory) -> Vec<Group<'_>> {
        let lists = &memory.lists;
        let rows_of = |kind: ListKind| {
            lists
                .shown(kind)
                .filter(|_| kind == ListKind::Open || lists.done_visible())
                .map(|list| list.rows.rows())
                .unwrap_or_default()
        };
        issue_groups(
            rows_of(ListKind::Open),
            rows_of(ListKind::Done),
            |row| memory.category_of(row),
            |key| {
                ListKind::ALL.into_iter().any(|kind| {
                    lists
                        .shown(kind)
                        .is_some_and(|list| list.rows.listed_unranked(key))
                })
            },
            lists.answered().key(),
        )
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
