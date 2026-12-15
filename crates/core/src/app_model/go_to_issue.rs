use std::borrow::Cow;
use std::collections::HashSet;

use jira_api::{IssueRow, JiraError};

use super::palette::Row;
use super::{AppModel, Cmd, Place, timer};
use crate::copy;
use crate::jql::PaletteQuery;
use crate::snapshot::{Intent, IssueOption, ListNote, NoteKind, PaletteMode, RowGroup, ViewKind};
use crate::state::board::BoardResult;
use crate::state::filter::is_epic_type;
use crate::state::go_to_issue::{self, Lookup, Search};
use crate::state::groups::ListKind;
use crate::state::navigation::{Start, project_of};
use crate::state::project::ProjectsState;

pub(super) const LOOKUP_TOKEN: &str = "lookup";
const LOOKUP_RETRY_TOKEN: &str = "lookup-retry";
const SEARCH_RETRY_TOKEN: &str = "search-retry";

pub(super) struct IssueStatus {
    pub loading: bool,
    pub notes: Vec<ListNote>,
}

impl AppModel {
    pub(super) fn loaded_issues(&self) -> Vec<&IssueRow> {
        let Some(project) = self.current.as_deref() else {
            return Vec::new();
        };
        let mut rows: Vec<&IssueRow> = Vec::new();
        if let Some(memory) = self.memories.get(project) {
            rows.extend(memory.lists.rows());
        }
        if let Some(memory) = self.epic_memories.get(project) {
            rows.extend(
                memory
                    .rows(ListKind::Open)
                    .iter()
                    .chain(memory.rows(ListKind::Done)),
            );
        }
        if let Some(held) = self.held_epics.get(project) {
            rows.extend(held);
        }
        if let Some(pane) = &self.epic_pane {
            rows.extend(pane.children.shown.rows.rows());
        }
        if let Some(memory) = self.board_memories.get(project) {
            for result in memory.kept.values() {
                if let BoardResult::Cards(cards) = result {
                    rows.extend(cards.kept.shown.rows.rows());
                }
            }
            for kept in memory.backlogs.values() {
                rows.extend(kept.loaded_rows());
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
            busy: false,
        }
    }

    fn text_row(token: &str, label: String, busy: bool) -> Row {
        Row {
            token: token.to_owned(),
            label,
            trailing: None,
            group: None,
            command: None,
            chosen: false,
            issue: None,
            busy,
        }
    }

    fn key_part(&self, text: &str) -> Option<(String, Lookup)> {
        let key = go_to_issue::complete_key(text)?;
        let palette = self.palette.as_ref()?;
        if let Some(held) = palette.lookups.get(&key) {
            return Some((key, held.clone()));
        }
        if self
            .loaded_issues()
            .iter()
            .any(|row| row.key.eq_ignore_ascii_case(&key))
        {
            return None;
        }
        let state = if self.sidebar_has_projects() {
            Lookup::InFlight { serial: 0 }
        } else {
            Lookup::NotFound
        };
        Some((key, state))
    }

    fn key_rows(&self, key: &str, state: &Lookup) -> Vec<Row> {
        let project = self.current.as_deref().unwrap_or_default();
        match state {
            Lookup::InFlight { .. } => {
                vec![Self::text_row(LOOKUP_TOKEN, copy::looking_up(key), true)]
            }
            Lookup::NotFound => {
                vec![Self::text_row(
                    LOOKUP_TOKEN,
                    copy::no_issue_under(key),
                    false,
                )]
            }
            Lookup::Failed(status) => vec![
                Self::text_row(LOOKUP_TOKEN, copy::lookup_failed(key, *status), false),
                Self::text_row(LOOKUP_RETRY_TOKEN, copy::TRY_AGAIN.to_owned(), false),
            ],
            Lookup::Found(found) => {
                let from = found
                    .fields
                    .project
                    .as_ref()
                    .map(|held| held.key.as_str())
                    .filter(|held| *held != project);
                vec![Self::issue_row(found, from)]
            }
        }
    }

    pub(super) fn issue_status(&self, text: &str) -> IssueStatus {
        let key = self.key_part(text);
        let search = self.palette.as_ref().map(|palette| &palette.search);
        let key_busy = matches!(&key, Some((_, Lookup::InFlight { .. })));
        let mut notes = Vec::new();
        if search.is_some_and(Search::busy) && key.is_none() {
            notes.push(ListNote {
                id: "option-search",
                text: copy::SEARCHING_JIRA.to_owned(),
                kind: NoteKind::Busy,
            });
        }
        if let Some((key, Lookup::Failed(status))) = &key {
            notes.push(ListNote {
                id: "error",
                text: copy::lookup_failed(key, *status),
                kind: NoteKind::Failed,
            });
        }
        if let Some(Search::Failed(status)) = search {
            notes.push(ListNote {
                id: "search-error",
                text: copy::search_failed(*status),
                kind: NoteKind::Failed,
            });
        }
        IssueStatus {
            loading: key_busy || search.is_some_and(Search::busy),
            notes,
        }
    }

    pub(super) fn issue_rows(&self, text: &str) -> Vec<Row> {
        let text = text.trim();
        let loaded = self.loaded_issues();
        if text.is_empty() {
            let group = RowGroup {
                id: "recent",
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
        let key = self.key_part(text);
        let mut rows = key
            .as_ref()
            .map(|(key, state)| self.key_rows(key, state))
            .unwrap_or_default();
        let answer: &[IssueRow] = match self.palette.as_ref().map(|palette| &palette.search) {
            Some(Search::Listed(answer)) => answer,
            Some(Search::Failed(_)) => &[],
            _ => return rows,
        };
        if key.is_none()
            && let Some(held) = go_to_issue::complete_key(text).and_then(|key| {
                loaded
                    .iter()
                    .find(|row| row.key.eq_ignore_ascii_case(&key))
                    .filter(|row| !answer.iter().any(|found| found.key == row.key))
            })
        {
            rows.push(Self::issue_row(held, None));
        }
        let answer: Vec<&IssueRow> = answer.iter().collect();
        for row in go_to_issue::ranked(text, &answer) {
            if rows.iter().all(|held| held.token != row.key) {
                rows.push(Self::issue_row(row, None));
            }
        }
        rows.extend(self.search_retry_row(text));
        rows
    }

    fn search_retry_row(&self, text: &str) -> Option<Row> {
        let failed = self
            .palette
            .as_ref()
            .is_some_and(|palette| matches!(palette.search, Search::Failed(_)));
        (failed && !text.is_empty())
            .then(|| Self::text_row(SEARCH_RETRY_TOKEN, copy::TRY_AGAIN.to_owned(), false))
    }

    pub(super) fn set_palette_text(&mut self, text: String) -> Vec<Cmd> {
        let project = self.current.clone();
        let stamp = self.next_generation();
        let Some(palette) = self.palette.as_mut() else {
            return Vec::new();
        };
        if palette.text == text {
            return Vec::new();
        }
        let searchable = palette.mode == PaletteMode::Issues
            && project
                .as_deref()
                .is_some_and(|project| PaletteQuery::read(project, &text).is_some());
        palette.text = text;
        palette.highlight = None;
        palette.queued = None;
        if palette.mode != PaletteMode::Issues {
            return Vec::new();
        }
        if searchable {
            palette.search = Search::Waiting;
            timer(Some(palette.pause.restart(stamp)))
        } else {
            palette.search = Search::Idle;
            palette.pause.stop();
            Vec::new()
        }
    }

    pub(super) fn palette_pause_ended(&mut self, generation: u64) -> Option<Vec<Cmd>> {
        let ended = self
            .palette
            .as_mut()
            .is_some_and(|palette| palette.pause.ends(generation));
        ended.then(|| self.send_search())
    }

    fn send_search(&mut self) -> Vec<Cmd> {
        let Some(project) = self.current.clone() else {
            return Vec::new();
        };
        let serial = self.next_generation();
        let epoch = self.epoch;
        let Some(palette) = self.palette.as_mut() else {
            return Vec::new();
        };
        palette.pause.stop();
        let Some(query) = PaletteQuery::read(&project, &palette.text) else {
            palette.search = Search::Idle;
            return Vec::new();
        };
        palette.search = Search::InFlight { serial };
        vec![Cmd::SearchPalette {
            epoch,
            serial,
            query,
        }]
    }

    pub(super) fn palette_searched(
        &mut self,
        epoch: u64,
        serial: u64,
        result: Result<Vec<IssueRow>, JiraError>,
    ) -> Vec<Cmd> {
        if !self.in_main(epoch) {
            return Vec::new();
        }
        if let Some(palette) = self
            .palette
            .as_mut()
            .filter(|palette| palette.search.takes(serial))
        {
            palette.search = match result {
                Ok(rows) => Search::Listed(rows),
                Err(error) => Search::Failed(error.status_code()),
            };
        }
        Vec::new()
    }

    fn retry_search(&mut self) -> Vec<Cmd> {
        let failed = self
            .palette
            .as_ref()
            .is_some_and(|palette| matches!(palette.search, Search::Failed(_)));
        if !failed {
            return Vec::new();
        }
        if let Some(palette) = self.palette.as_mut() {
            palette.highlight = None;
        }
        self.send_search()
    }

    pub(super) fn choose_issue(&mut self, token: &str) -> Vec<Cmd> {
        let Some(palette) = self.palette.as_ref() else {
            return Vec::new();
        };
        match token {
            LOOKUP_RETRY_TOKEN => return self.retry_lookup(),
            SEARCH_RETRY_TOKEN => return self.retry_search(),
            LOOKUP_TOKEN => {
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
            _ => {}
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
            })
            .or_else(|| match &palette.search {
                Search::Listed(rows) => rows.iter().find(|row| row.key == token).cloned(),
                _ => None,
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
