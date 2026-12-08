use std::borrow::Cow;
use std::collections::HashSet;

use jira_api::{IssueRow, JiraError};

use super::palette::Row;
use super::{AppModel, Cmd, Place};
use crate::copy;
use crate::snapshot::{Intent, IssueOption, PaletteMode, RowGroup, RowMark, ViewKind};
use crate::state::board::BoardResult;
use crate::state::epics::Children;
use crate::state::filters::is_epic_type;
use crate::state::go_to_issue::{self, Lookup, MAX_ROWS};
use crate::state::navigation::{Start, project_of};
use crate::state::projects::ProjectsState;

pub(super) const LOOKUP_TOKEN: &str = "lookup";

impl AppModel {
    pub(super) fn loaded_issues(&self) -> Vec<&IssueRow> {
        let Some(project) = self.current.as_deref() else {
            return Vec::new();
        };
        let mut rows: Vec<&IssueRow> = Vec::new();
        if let Some(memory) = self.memories.get(project) {
            rows.extend(
                memory
                    .open
                    .rows()
                    .iter()
                    .chain(memory.todo_rows())
                    .chain(memory.done.rows()),
            );
        }
        if let Some(memory) = self.epic_memories.get(project) {
            rows.extend(memory.open.rows().iter().chain(memory.done.rows()));
        }
        if let Some(held) = self.held_epics.get(project) {
            rows.extend(held);
        }
        if let Some(pane) = &self.epic_pane {
            rows.extend(&pane.held);
            if let Children::Listed { list, .. } = &pane.children {
                rows.extend(list.rows());
            }
        }
        if let Some(memory) = self.board_memories.get(project) {
            for result in memory.kept.values() {
                if let BoardResult::Cards(cards) = result {
                    rows.extend(cards.list.rows());
                }
            }
            for kept in memory.backlogs.values() {
                rows.extend(kept.result.loaded_rows());
            }
        }
        let mut seen = HashSet::new();
        rows.retain(|row| project_of(&row.key) == Some(project) && seen.insert(row.key.as_str()));
        rows
    }

    fn sidebar_holds(&self, project: &str) -> bool {
        matches!(&self.projects, ProjectsState::Loaded(list) if list.iter().any(|held| held.key == project))
    }

    fn sidebar_has_projects(&self) -> bool {
        matches!(&self.projects, ProjectsState::Loaded(list) if !list.is_empty())
    }

    fn send_lookup(&mut self, key: String) -> Vec<Cmd> {
        let serial = self.next_generation();
        if let Some(palette) = self.palette.as_mut() {
            palette
                .lookups
                .insert(key.clone(), Lookup::InFlight { serial });
        }
        vec![Cmd::LookUpIssue {
            epoch: self.epoch,
            key,
            serial,
        }]
    }

    pub(super) fn start_pending_lookup(&mut self) -> Vec<Cmd> {
        let Some(palette) = self
            .palette
            .as_ref()
            .filter(|palette| palette.mode == PaletteMode::Issues)
        else {
            return Vec::new();
        };
        let Some(key) = go_to_issue::complete_key(&palette.text) else {
            return Vec::new();
        };
        if palette.lookups.contains_key(&key)
            || !self.sidebar_has_projects()
            || self
                .loaded_issues()
                .iter()
                .any(|row| row.key.eq_ignore_ascii_case(&key))
        {
            return Vec::new();
        }
        self.send_lookup(key)
    }

    pub(super) fn retry_lookup(&mut self) -> Vec<Cmd> {
        let Some(key) = self
            .palette
            .as_ref()
            .filter(|palette| palette.mode == PaletteMode::Issues)
            .and_then(|palette| go_to_issue::complete_key(&palette.text))
        else {
            return Vec::new();
        };
        let failed = self
            .palette
            .as_ref()
            .is_some_and(|palette| matches!(palette.lookups.get(&key), Some(Lookup::Failed(_))));
        if !failed {
            return Vec::new();
        }
        self.send_lookup(key)
    }

    pub(super) fn lookup_answered(
        &mut self,
        epoch: u64,
        key: &str,
        serial: u64,
        result: Result<IssueRow, JiraError>,
    ) -> Vec<Cmd> {
        if !self.in_main(epoch) {
            return Vec::new();
        }
        let waiting = self.palette.as_ref().is_some_and(|palette| {
            matches!(
                palette.lookups.get(key),
                Some(Lookup::InFlight { serial: held }) if *held == serial
            )
        });
        if !waiting {
            return Vec::new();
        }
        let answer = match result {
            Ok(row) => {
                let project = row
                    .fields
                    .project
                    .as_ref()
                    .map(|project| project.key.as_str());
                if project.is_some_and(|project| self.sidebar_holds(project)) {
                    Lookup::Found(Box::new(row))
                } else {
                    Lookup::NotFound
                }
            }
            Err(error) if error.status_code() == Some(404) => Lookup::NotFound,
            Err(error) => Lookup::Failed(error.status_code()),
        };
        let found = matches!(answer, Lookup::Found(_));
        let Some(palette) = self.palette.as_mut() else {
            return Vec::new();
        };
        palette.lookups.insert(key.to_owned(), answer);
        let queued = palette.queued.take_if(|queued| queued == key);
        let holds = go_to_issue::complete_key(&palette.text).as_deref() == Some(key);
        if found && holds && queued.is_some() {
            return self.choose_issue(&self.found_token(key));
        }
        Vec::new()
    }

    fn found_token(&self, key: &str) -> String {
        match self
            .palette
            .as_ref()
            .and_then(|palette| palette.lookups.get(key))
        {
            Some(Lookup::Found(row)) => row.key.clone(),
            _ => key.to_owned(),
        }
    }

    fn issue_row(row: &IssueRow, from: Option<&str>) -> Row {
        let kind = row.fields.issuetype.as_ref().map(|kind| kind.name.clone());
        let status = row.fields.status.name.clone();
        Row {
            token: row.key.clone(),
            label: copy::issue_result_label(
                kind.as_deref().unwrap_or_default(),
                &row.key,
                &status,
                &row.fields.summary,
                from,
            ),
            trailing: None,
            group: None,
            command: None,
            chosen: false,
            issue: Some(IssueOption {
                issue_type: kind,
                key: row.key.clone(),
                summary: row.fields.summary.clone(),
                status: Some(status),
                from: from.map(str::to_owned),
            }),
            mark: None,
        }
    }

    fn lookup_row(label: String, mark: Option<RowMark>) -> Row {
        Row {
            token: LOOKUP_TOKEN.to_owned(),
            label,
            trailing: None,
            group: None,
            command: None,
            chosen: false,
            issue: None,
            mark,
        }
    }

    pub(super) fn issue_rows(&self, text: &str) -> Vec<Row> {
        let text = text.trim();
        let loaded = self.loaded_issues();
        let project = self.current.as_deref().unwrap_or_default();
        if text.is_empty() {
            let group = RowGroup {
                id: "recent-issues",
                name: Cow::Owned(copy::palette_recent_issues(&self.selected_project_name())),
            };
            return go_to_issue::recent(&loaded)
                .into_iter()
                .map(|row| Row {
                    group: Some(group.clone()),
                    ..Self::issue_row(row, None)
                })
                .collect();
        }
        let mut rows = Vec::new();
        let complete = go_to_issue::complete_key(text)
            .filter(|key| !loaded.iter().any(|row| row.key.eq_ignore_ascii_case(key)));
        if let (Some(key), Some(palette)) = (complete, self.palette.as_ref()) {
            let state = palette.lookups.get(&key);
            let state = match state {
                None if self.sidebar_has_projects() => Some(&Lookup::InFlight { serial: 0 }),
                None => Some(&Lookup::NotFound),
                held => held,
            };
            match state {
                Some(Lookup::InFlight { .. }) => rows.push(Self::lookup_row(
                    copy::looking_up(&key),
                    Some(RowMark::Busy),
                )),
                Some(Lookup::NotFound) => {
                    rows.push(Self::lookup_row(copy::no_issue_under(&key), None));
                }
                Some(Lookup::Failed(status)) => rows.push(Self::lookup_row(
                    copy::lookup_failed(&key, *status),
                    Some(RowMark::Failed),
                )),
                Some(Lookup::Found(found)) => {
                    let from = found
                        .fields
                        .project
                        .as_ref()
                        .map(|held| held.key.as_str())
                        .filter(|held| *held != project);
                    rows.push(Self::issue_row(found, from));
                }
                None => {}
            }
        }
        for row in go_to_issue::ranked(text, &loaded) {
            if rows.iter().all(|held| held.token != row.key) {
                rows.push(Self::issue_row(row, None));
            }
        }
        rows.truncate(MAX_ROWS);
        rows
    }

    pub(super) fn choose_issue(&mut self, token: &str) -> Vec<Cmd> {
        let Some(palette) = self.palette.as_ref() else {
            return Vec::new();
        };
        if token == LOOKUP_TOKEN {
            let Some(key) = go_to_issue::complete_key(&palette.text) else {
                return Vec::new();
            };
            return match palette.lookups.get(&key) {
                Some(Lookup::Failed(_)) => self.retry_lookup(),
                Some(Lookup::InFlight { .. }) => {
                    if let Some(palette) = self.palette.as_mut() {
                        palette.queued = Some(key);
                    }
                    Vec::new()
                }
                _ => Vec::new(),
            };
        }
        let found = self
            .loaded_issues()
            .into_iter()
            .find(|row| row.key == token)
            .cloned()
            .or_else(|| {
                palette.lookups.values().find_map(|lookup| match lookup {
                    Lookup::Found(row) if row.key == token => Some((**row).clone()),
                    _ => None,
                })
            });
        match found {
            Some(row) => self.go_to_issue(&row),
            None => Vec::new(),
        }
    }

    fn origin_row(&self, origin: &str) -> String {
        let loaded = self.loaded_issues();
        let held = |key: &str| loaded.iter().any(|row| row.key == key);
        ["issue-", "epic-", "card-", "backlog-row-"]
            .iter()
            .filter_map(|prefix| origin.strip_prefix(prefix))
            .flat_map(|rest| [Some(rest), rest.strip_suffix("-epic")])
            .flatten()
            .find(|key| held(key))
            .map(str::to_owned)
            .unwrap_or_default()
    }

    fn go_to_issue(&mut self, row: &IssueRow) -> Vec<Cmd> {
        let Some(palette) = self.palette.take() else {
            return Vec::new();
        };
        let origin = palette.context.focused.clone().unwrap_or_default();
        let placed = self.origin_row(&origin);
        let start = Start::Palette {
            origin,
            row: placed,
        };
        let held = row
            .fields
            .project
            .as_ref()
            .map(|project| project.key.clone())
            .filter(|project| self.current.as_deref() != Some(project));
        let Some(project) = held else {
            return self.open_here(row, start);
        };
        let mut cmds = self.clear_detail();
        if self.view != ViewKind::Issues {
            cmds.extend(self.leave_view());
            self.view = ViewKind::Issues;
        }
        cmds.extend(self.intent(Intent::SelectProject { key: project }));
        let start = Start::Palette {
            origin: String::new(),
            row: String::new(),
        };
        cmds.extend(self.open_here(row, start));
        cmds
    }

    fn open_here(&mut self, row: &IssueRow, start: Start) -> Vec<Cmd> {
        if self.place != Place::Main {
            return Vec::new();
        }
        let epic =
            self.is_epic(&row.key) || row.fields.issuetype.as_ref().is_some_and(is_epic_type);
        let shown = self.pane.as_ref().is_some_and(|pane| pane.key == row.key)
            && self.epic_pane.is_some() == epic;
        if shown {
            self.set_nav(start, false);
            return Vec::new();
        }
        if epic {
            return self.open_epic_pane(&row.key, Some(row.fields.summary.clone()), start, false);
        }
        self.open_issue_pane(&row.key, Some(row), start, false)
    }
}
