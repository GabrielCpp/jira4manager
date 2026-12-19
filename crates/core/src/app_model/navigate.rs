use jira_api::{IssueRow, JiraError, ParentRef, Status};

use super::{AppModel, Cmd, Place, STATUS_ID, timer};
use crate::copy::{self, Messages};
use crate::snapshot::{EpicChip, ListId, NavView, ViewKind};
use crate::state::comment::{Comments, CommentsState};
use crate::state::content_edit::SaveKey;
use crate::state::detail_pane::{Crumb, Loaded, PARENT_ID, Pane, ReadState};
use crate::state::epic_list::EpicPane;
use crate::state::filter::is_epic_type;
use crate::state::issue_list::read_as;
use crate::state::left_saves::LeftFailure;
use crate::state::navigation::{Navigation, Start, project_of};
use crate::state::picker::PickerState;
use crate::state::title_save::PaneTitle;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LineShown {
    WhereLeft,
    OnOpenPane,
}

#[derive(Clone, Copy)]
pub(super) struct SaveStart {
    at: u64,
    as_epic: bool,
}

pub(super) fn typed_epic(row: &IssueRow) -> Option<bool> {
    row.fields
        .issuetype
        .as_ref()
        .filter(|kind| kind.hierarchy_level.is_some())
        .map(is_epic_type)
}

impl AppModel {
    pub(super) fn clear_detail(&mut self) -> Vec<Cmd> {
        let mut cmds = Vec::new();
        if let Some(pane) = self.pane.take() {
            let saving = self.saves_running(&pane.key);
            self.left.leave(&pane.key, saving);
            if matches!(pane.read, ReadState::Loading)
                || matches!(pane.comments.state, CommentsState::Loading)
            {
                cmds.push(Cmd::StopRead);
            }
        }
        if self.epic_pane.take().is_some() {
            cmds.push(Cmd::StopList {
                list: ListId::Children,
            });
            cmds.push(Cmd::StopList {
                list: ListId::AddExisting,
            });
        }
        self.nav = None;
        cmds
    }

    pub(super) fn in_selected_project(&self, key: &str) -> bool {
        project_of(key).is_some_and(|project| self.current.as_deref() == Some(project))
    }

    pub(super) fn open_row_epic(&mut self, row: &str, epic: &str) -> Vec<Cmd> {
        if self.place != Place::Main
            || self.view != ViewKind::Issues
            || self.listed_row(row).is_none()
            || !self.in_selected_project(epic)
        {
            return Vec::new();
        }
        self.navigate_to_epic(epic, Start::RowChip(row.to_owned()))
    }

    pub(super) fn open_pane_epic(&mut self, epic: &str) -> Vec<Cmd> {
        let Some(start) = self.start_towards(epic, self.pane.is_some()) else {
            return Vec::new();
        };
        self.navigate_to_epic(epic, start)
    }

    pub(super) fn open_child(&mut self, key: &str) -> Vec<Cmd> {
        let Some(start) = self.start_towards(key, self.lists_child(key)) else {
            return Vec::new();
        };
        self.open_issue_pane(key, None, start, true)
    }

    fn start_towards(&self, key: &str, offered: bool) -> Option<Start> {
        let allowed = self.place == Place::Main && offered && self.in_selected_project(key);
        self.nav
            .as_ref()
            .filter(|_| allowed)
            .map(|nav| nav.start.clone())
    }

    fn lists_child(&self, key: &str) -> bool {
        self.epic_pane.as_ref().is_some_and(|pane| {
            pane.children
                .shown
                .rows
                .rows()
                .iter()
                .any(|row| row.key == key)
        })
    }

    pub(super) fn navigate_to_epic(&mut self, epic: &str, start: Start) -> Vec<Cmd> {
        if self.pane_shows(epic) {
            self.set_nav(start, true);
            let mut cmds = self.retry_issue();
            cmds.extend(self.retry_epic_children());
            return cmds;
        }
        self.open_epic_pane(epic, None, start, true)
    }

    pub(super) fn set_nav(&mut self, start: Start, navigated: bool) {
        let serial = if navigated || matches!(start, Start::Palette { .. }) {
            self.next_generation()
        } else {
            0
        };
        self.nav = Some(Navigation {
            start,
            navigated,
            serial,
        });
    }

    pub(super) fn restart_from(&mut self, start: Start) {
        if let Some(nav) = self.nav.as_mut() {
            nav.start = start;
        }
    }

    pub(super) fn bump_navigated(&mut self) {
        if self.nav.as_ref().is_some_and(|nav| nav.navigated) {
            let serial = self.next_generation();
            if let Some(nav) = self.nav.as_mut() {
                nav.serial = serial;
            }
        }
    }

    pub(super) fn navigated(&self) -> bool {
        self.nav.as_ref().is_some_and(|nav| nav.navigated)
    }

    pub(super) fn open_issue_pane(
        &mut self,
        key: &str,
        row: Option<&IssueRow>,
        start: Start,
        navigated: bool,
    ) -> Vec<Cmd> {
        let mut cmds = self.clear_detail();
        let issue_type = row
            .and_then(|row| row.fields.issuetype.as_ref())
            .map(|kind| kind.name.clone());
        let status = row.map(|row| row.fields.status.clone()).unwrap_or_default();
        let generation = self.new_pane(key, issue_type, None, status);
        self.set_nav(start, navigated);
        cmds.extend(self.pane_reads(key, generation));
        cmds
    }

    fn new_pane(
        &mut self,
        key: &str,
        issue_type: Option<String>,
        title: Option<String>,
        status: Status,
    ) -> u64 {
        let generation = self.next_generation();
        self.pane = Some(Pane {
            read_asked: generation,
            editor: None,
            ended_content: std::collections::HashMap::new(),
            reread_content: std::collections::HashSet::new(),
            control: None,
            ended_props: std::collections::HashMap::new(),
            reread_props: std::collections::HashSet::new(),
            failures: Vec::new(),
            sprint_fixed: false,
            ended_sprint: None,
            status_ask: 0,
            key: key.to_owned(),
            crumb: Crumb {
                project: self.selected_project_name(),
                issue_type,
            },
            title,
            status,
            generation,
            read: ReadState::Loading,
            comments: Comments::loading(generation),
            reveal: false,
            status_confirmed: false,
            updated: None,
            picker: PickerState::Loading,
            retitle: PaneTitle::default(),
        });
        generation
    }

    fn pane_reads(&self, key: &str, generation: u64) -> [Cmd; 3] {
        [
            Cmd::ReadIssue {
                epoch: self.epoch,
                key: key.to_owned(),
                generation,
            },
            Cmd::LoadTransitions {
                epoch: self.epoch,
                key: key.to_owned(),
                generation,
            },
            Cmd::ReadComments {
                epoch: self.epoch,
                key: key.to_owned(),
                generation,
            },
        ]
    }

    pub(super) fn open_epic_pane(
        &mut self,
        key: &str,
        summary: Option<String>,
        start: Start,
        navigated: bool,
    ) -> Vec<Cmd> {
        let mut cmds = self.clear_detail();
        cmds.extend(timer(self.messages.dismiss_finish_except(key)));
        self.opened_epics.insert(key.to_owned());
        let status = self
            .held_epic(key)
            .map(|row| row.fields.status.clone())
            .unwrap_or_default();
        let generation = self.new_pane(key, None, summary, status);
        let project = self.current.clone().unwrap_or_default();
        let (children, asks) = self.start_children(&project, key);
        self.epic_pane = Some(EpicPane {
            key: key.to_owned(),
            children,
            picker: None,
        });
        self.set_nav(start, navigated);
        cmds.extend(self.pane_reads(key, generation));
        cmds.extend(self.children_cmds(asks));
        cmds
    }

    pub(super) fn selected_project_name(&self) -> String {
        self.current
            .as_deref()
            .map(|key| self.project_name(key))
            .unwrap_or_default()
    }

    pub(super) fn nav_view(&self) -> Option<NavView> {
        let nav = self.nav.as_ref()?;
        let back = match self.view {
            ViewKind::Issues => copy::BACK_TO_ISSUES,
            ViewKind::Epics => copy::BACK_TO_EPICS,
            ViewKind::Board if self.on_backlog() => copy::BACK_TO_BACKLOG,
            ViewKind::Board => copy::BACK_TO_BOARD,
        };
        Some(NavView {
            serial: nav.serial,
            navigated: nav.navigated,
            palette: matches!(nav.start, Start::Palette { .. }),
            origin_id: nav.start.control_id(),
            origin_row: nav.start.row().to_owned(),
            back: back.to_owned(),
        })
    }

    pub(super) fn pane_epic(&self, pane: &Pane, loaded: &Loaded) -> Option<EpicChip> {
        let save = self.property_saves.get(&SaveKey::new(&pane.key, PARENT_ID));
        let parent = match save {
            Some(save) => read_as(&save.pending),
            None => loaded.parent.clone(),
        }?;
        Some(self.chip_for(&parent))
    }

    pub(super) fn chip_for(&self, parent: &ParentRef) -> EpicChip {
        let pending = self.title_saves.get(&parent.key).map(|save| &save.pending);
        let held = parent.fields.as_ref().map(|fields| &fields.summary);
        EpicChip {
            summary: pending
                .or(held.filter(|summary| !summary.is_empty()))
                .unwrap_or(&parent.key)
                .clone(),
            opens: self.in_selected_project(&parent.key),
            key: parent.key.clone(),
        }
    }

    pub(super) fn saves_running(&self, key: &str) -> bool {
        self.issue_saving(key) || self.content_saves.iter().any(|(at, _)| at.issue == key)
    }

    pub(super) fn restart_save(&mut self, key: &str, field: &str) {
        let as_epic = if self.pane_on(key).is_some() {
            self.pane_shows(key)
        } else {
            self.is_epic(key)
        };
        self.record_save_start(key, field, as_epic);
    }

    pub(super) fn restart_card_save(&mut self, key: &str) {
        let as_epic = self.is_epic(key);
        self.record_save_start(key, STATUS_ID, as_epic);
    }

    fn record_save_start(&mut self, key: &str, field: &str, as_epic: bool) {
        let at = self.next_generation();
        self.save_starts
            .insert(SaveKey::new(key, field), SaveStart { at, as_epic });
        self.left.restart(key, field);
        if let Some(pane) = self.pane_on(key) {
            pane.failures.retain(|failure| failure.field != field);
        }
    }

    pub(super) fn refused_save(
        &mut self,
        key: &str,
        field: &str,
        name: &str,
        error: &JiraError,
        messages: Messages,
        shown: LineShown,
    ) {
        let on_open_pane = shown == LineShown::OnOpenPane
            && self
                .pane_on(key)
                .is_some_and(|pane| matches!(pane.read, ReadState::Done(_)));
        if !on_open_pane && !self.left.was_left(key) {
            return;
        }
        let failure = LeftFailure {
            field: field.to_owned(),
            line: self.without_token(copy::left_failure_line(name, error, messages)),
            at: self.next_generation(),
        };
        match self
            .pane_on(key)
            .filter(|pane| matches!(pane.read, ReadState::Done(_)))
        {
            Some(pane) => pane.failures.push(failure),
            None => self.left.keep(key, failure),
        }
    }

    pub(super) fn settle_left(&mut self, key: &str) {
        let saving = self.saves_running(key);
        self.left.settle(key, saving);
    }

    pub(super) fn is_epic(&self, key: &str) -> bool {
        self.heard_epic(key).unwrap_or_else(|| {
            self.opened_epics.contains(key)
                || self
                    .epic_memories
                    .values()
                    .any(|memory| memory.held_row(key).is_some())
        })
    }

    fn save_start(&self, key: &str, field: &str) -> Option<SaveStart> {
        self.save_starts.get(&SaveKey::new(key, field)).copied()
    }

    pub(super) fn saved_as_epic(&self, key: &str, field: &str) -> bool {
        self.save_start(key, field)
            .is_some_and(|start| start.as_epic)
    }

    pub(super) fn is_epic_row(&self, row: &IssueRow) -> bool {
        self.heard_epic(&row.key)
            .or_else(|| typed_epic(row))
            .unwrap_or_else(|| {
                self.is_epic(&row.key) || row.fields.issuetype.as_ref().is_some_and(is_epic_type)
            })
    }

    pub(super) fn write_confirmed(&mut self, key: &str, field: &str, updated: i64) -> Vec<Cmd> {
        if let Some(pane) = self.pane_on(key) {
            pane.updated = Some(updated);
        }
        let Some(start) = self.save_start(key, field).filter(|start| start.as_epic) else {
            return Vec::new();
        };
        if let Some(pane) = self.pane_on(key) {
            pane.failures.retain(|failure| failure.at > start.at);
        }
        self.left.forget_before(key, start.at);
        timer(self.messages.dismiss_about(key, start.at))
    }

    pub(super) fn reread_epics_after(&mut self, key: &str, field: &str) -> Vec<Cmd> {
        if self.saved_as_epic(key, field) && self.is_epic(key) {
            return Vec::new();
        }
        let mut cmds = if field == STATUS_ID || field == PARENT_ID {
            self.recount_epics()
        } else {
            Vec::new()
        };
        cmds.extend(self.retry_epic_children());
        cmds
    }
}
