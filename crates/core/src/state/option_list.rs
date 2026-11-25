use jira_api::AllowedValue;

use crate::copy;
use crate::state::field_kind::FieldKind;
use crate::state::field_value::{Entry, Held, Pick};
use crate::state::highlight;
use crate::state::pick_list::{PickAnswer, PickRead, PickWhat, Rows, Source, label_rows, narrow};

pub const NONE_TOKEN: &str = "none";
pub const NEW_LABEL_TOKEN: &str = " new label";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clearing {
    Create,
    Edit,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReadScope {
    pub project: String,
    pub issue: Option<String>,
    pub epic_types: Vec<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct ListField<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub kind: FieldKind,
    pub assignee: bool,
    pub required: bool,
    pub allowed: &'a [AllowedValue],
    pub held: Option<&'a Held>,
    pub clearing: Clearing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionList {
    pub field: String,
    pub search: String,
    pub highlight: Option<String>,
    pub serial: u64,
    pub moved: bool,
    pub rows: Rows,
    spaces_left: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListRow {
    pub token: String,
    pub label: String,
    pub detail: Option<String>,
    pub pick: Option<Pick>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListState {
    Rows,
    Loading,
    Failed(String),
    Empty,
    NoMatches,
    Hint,
    NoBoard,
    Spaces,
}

#[must_use]
pub fn clearing_label(field: &ListField<'_>) -> Option<&'static str> {
    if field.required {
        return None;
    }
    let creating = field.clearing == Clearing::Create;
    match field.kind {
        FieldKind::Person if field.assignee => Some(copy::UNASSIGNED),
        FieldKind::Select | FieldKind::Person => Some(copy::NONE),
        FieldKind::Priority if creating => Some(copy::NONE),
        FieldKind::Parent => Some(copy::NO_EPIC),
        FieldKind::Sprint if creating => Some(copy::BACKLOG),
        _ => None,
    }
}

impl ListField<'_> {
    fn source(&self) -> Source {
        Source::of(self.kind, self.assignee)
    }

    fn screen_rows(&self, needle: &str) -> Vec<ListRow> {
        let mut rows: Vec<ListRow> = self
            .allowed
            .iter()
            .map(|value| ListRow {
                token: value.id.clone(),
                label: value.label().to_owned(),
                detail: None,
                pick: None,
            })
            .collect();
        if self.kind == FieldKind::Components {
            rows.sort_by_key(|row| row.label.to_lowercase());
        }
        let needle = needle.to_lowercase();
        rows.retain(|row| row.label.to_lowercase().contains(&needle));
        rows
    }

    fn chosen_rows(&self) -> Vec<ListRow> {
        let Some(held) = self.held else {
            return Vec::new();
        };
        if self.kind.is_set() {
            return self
                .screen_rows("")
                .into_iter()
                .filter(|row| held.ticked().contains(&row.token))
                .collect();
        }
        held.picked().into_iter().map(pick_row).collect()
    }

    fn ticked_picks(&self) -> Vec<Pick> {
        self.held
            .map(|held| held.picked().into_iter().cloned().collect())
            .unwrap_or_default()
    }

    fn current_token(&self) -> Option<String> {
        match &self.held?.entry {
            Entry::Choice(Some(token)) => Some(token.clone()),
            Entry::Set(ids) => self
                .allowed
                .iter()
                .find(|value| ids.contains(&value.id))
                .map(|value| value.id.clone()),
            Entry::One(Some(pick)) => Some(pick.token.clone()),
            Entry::Many(picks) => picks.first().map(|pick| pick.token.clone()),
            Entry::Choice(None) | Entry::Text(_) | Entry::One(None) => None,
        }
    }

    fn plan_read(&self, scope: &ReadScope, text: &str) -> (Rows, Option<PickWhat>) {
        let project = scope.project.clone();
        match self.source() {
            Source::Screen => (Rows::Screen, None),
            Source::Assignable => (
                Rows::Loading,
                Some(PickWhat::Assignable {
                    project,
                    issue: scope.issue.clone(),
                    text: (!text.is_empty()).then(|| text.to_owned()),
                }),
            ),
            Source::People if text.is_empty() => (Rows::Hint, None),
            Source::People => (
                Rows::Loading,
                Some(PickWhat::People {
                    text: text.to_owned(),
                }),
            ),
            Source::Labels if text.contains(char::is_whitespace) => (Rows::Ready(Vec::new()), None),
            Source::Labels => (
                Rows::Loading,
                Some(PickWhat::Labels {
                    prefix: (!text.is_empty()).then(|| text.to_owned()),
                }),
            ),
            Source::Epics if scope.epic_types.is_empty() => (Rows::Ready(Vec::new()), None),
            Source::Epics => (
                Rows::Loading,
                Some(PickWhat::Epics {
                    project,
                    types: scope.epic_types.clone(),
                }),
            ),
            Source::Sprints => (Rows::Loading, Some(PickWhat::Sprints { project })),
        }
    }
}

fn pick_row(pick: &Pick) -> ListRow {
    ListRow {
        token: pick.token.clone(),
        label: pick.label.clone(),
        detail: pick.detail.clone(),
        pick: Some(pick.clone()),
    }
}

fn create_row(text: &str) -> ListRow {
    ListRow {
        token: NEW_LABEL_TOKEN.to_owned(),
        label: copy::create_label(text),
        detail: None,
        pick: Some(Pick::label(text)),
    }
}

impl OptionList {
    #[must_use]
    pub fn open(field: &ListField<'_>, scope: &ReadScope, serial: u64) -> (Self, Option<PickRead>) {
        let (rows, what) = field.plan_read(scope, "");
        let mut list = Self {
            field: field.id.to_owned(),
            search: String::new(),
            highlight: None,
            serial,
            moved: false,
            rows,
            spaces_left: false,
        };
        list.settle_highlight(field, true);
        (list, what.map(|what| PickRead { serial, what }))
    }

    fn body_rows(&self, field: &ListField<'_>) -> Vec<ListRow> {
        match &self.rows {
            Rows::Loading if self.spaces_left => self.waiting_create(field),
            Rows::Loading | Rows::Hint | Rows::NoBoard => Vec::new(),
            Rows::Failed(_) => field.chosen_rows(),
            Rows::Screen => field.screen_rows(&self.search),
            Rows::Ready(picks) => match field.kind {
                FieldKind::Labels => {
                    let found = label_rows(picks, &field.ticked_picks(), &self.search);
                    let mut rows: Vec<ListRow> = found.rows.iter().map(pick_row).collect();
                    if let Some(text) = found.create {
                        rows.push(create_row(&text));
                    }
                    rows
                }
                FieldKind::Parent | FieldKind::Sprint => {
                    narrow(picks, &self.search).iter().map(pick_row).collect()
                }
                _ => picks.iter().map(pick_row).collect(),
            },
        }
    }

    fn waiting_create(&self, field: &ListField<'_>) -> Vec<ListRow> {
        let offered = !self.search.is_empty()
            && !field
                .ticked_picks()
                .iter()
                .any(|pick| pick.token == self.search);
        if offered {
            vec![create_row(&self.search)]
        } else {
            Vec::new()
        }
    }

    #[must_use]
    pub fn rows(&self, field: &ListField<'_>) -> Vec<ListRow> {
        let mut rows = Vec::new();
        if self.search.is_empty()
            && let Some(label) = clearing_label(field)
        {
            rows.push(ListRow {
                token: NONE_TOKEN.to_owned(),
                label: label.to_owned(),
                detail: None,
                pick: None,
            });
        }
        rows.extend(self.body_rows(field));
        rows
    }

    fn tokens(&self, field: &ListField<'_>) -> Vec<String> {
        self.rows(field).into_iter().map(|row| row.token).collect()
    }

    #[must_use]
    pub fn state(&self, field: &ListField<'_>) -> ListState {
        match &self.rows {
            Rows::Loading => ListState::Loading,
            Rows::Failed(text) => ListState::Failed(text.clone()),
            Rows::Hint => ListState::Hint,
            Rows::NoBoard => ListState::NoBoard,
            Rows::Screen | Rows::Ready(_) => {
                if field.kind == FieldKind::Labels && self.search.contains(char::is_whitespace) {
                    return ListState::Spaces;
                }
                let found = self
                    .body_rows(field)
                    .iter()
                    .any(|row| field.clearing == Clearing::Create || row.token != NEW_LABEL_TOKEN);
                if found {
                    ListState::Rows
                } else if self.search.is_empty() {
                    ListState::Empty
                } else {
                    ListState::NoMatches
                }
            }
        }
    }

    pub fn settle_highlight(&mut self, field: &ListField<'_>, prefer_current: bool) {
        let current = if prefer_current {
            field.current_token()
        } else {
            self.highlight.clone()
        };
        let tokens = self.tokens(field);
        let kept = current.filter(|token| tokens.contains(token));
        let lone_create = field.clearing == Clearing::Edit
            && tokens.first().is_some_and(|token| token == NEW_LABEL_TOKEN);
        self.highlight = match kept {
            Some(token) => Some(token),
            None if lone_create => None,
            None => highlight::settle(&tokens, None),
        };
    }

    fn restart(
        &mut self,
        field: &ListField<'_>,
        scope: &ReadScope,
        serial: &mut u64,
    ) -> Option<PickRead> {
        let (rows, what) = field.plan_read(scope, &self.search);
        *serial += 1;
        self.rows = rows;
        self.serial = *serial;
        self.settle_highlight(field, false);
        what.map(|what| PickRead {
            serial: *serial,
            what,
        })
    }

    pub fn set_search(
        &mut self,
        field: &ListField<'_>,
        scope: &ReadScope,
        text: &str,
        serial: &mut u64,
    ) -> Option<PickRead> {
        let had_space = self.search.contains(char::is_whitespace);
        self.spaces_left = field.kind == FieldKind::Labels
            && !text.contains(char::is_whitespace)
            && (had_space || self.spaces_left);
        text.clone_into(&mut self.search);
        self.moved = false;
        if field.source().reads_by_text() || matches!(self.rows, Rows::Failed(_)) {
            return self.restart(field, scope, serial);
        }
        self.settle_highlight(field, false);
        None
    }

    pub fn retry(
        &mut self,
        field: &ListField<'_>,
        scope: &ReadScope,
        serial: &mut u64,
    ) -> Option<PickRead> {
        if !matches!(self.rows, Rows::Failed(_)) {
            return None;
        }
        self.restart(field, scope, serial)
    }

    pub fn hold(&mut self, field: &ListField<'_>, serial: u64, answer: Result<PickAnswer, String>) {
        if self.serial != serial {
            return;
        }
        self.rows = match answer {
            Ok(PickAnswer::Picks(picks)) => Rows::Ready(picks),
            Ok(PickAnswer::NoBoard) => Rows::NoBoard,
            Err(text) => Rows::Failed(text),
        };
        self.spaces_left = false;
        let prefer = !self.moved;
        self.settle_highlight(field, prefer);
    }

    pub fn move_highlight(&mut self, field: &ListField<'_>, down: bool) {
        let tokens = self.tokens(field);
        if let Some(token) = highlight::moved(&tokens, self.highlight.as_deref(), down) {
            self.highlight = Some(token);
            self.moved = true;
        }
    }
}
