use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use jira_api::{IssueRow, ParentRef};

use super::issues::scoped_rows;
use super::{AppModel, Cmd, Place};
use crate::copy;
use crate::snapshot::{PillFooter, PillList, PillSearch, PillView, ValueView};
use crate::state::filters::{Filters, contains_needle, needle_of};
use crate::state::highlight;
use crate::state::issues::ProjectMemory;
use crate::state::value_filters::{EpicGroup, LabelMode, Pill, ValueFilters, ValueKey};

pub(super) struct ValueOption {
    pub key: ValueKey,
    pub text: String,
    pub short: String,
    pub group: Option<EpicGroup>,
}

#[derive(Default)]
struct Collected {
    keys: Vec<ValueKey>,
    at: HashMap<String, usize>,
    groups: HashMap<String, EpicGroup>,
}

impl Collected {
    fn add(&mut self, key: ValueKey, group: Option<EpicGroup>) {
        let token = key.token();
        if let Some(group) = group {
            self.groups.insert(token.clone(), group);
        }
        if let Some(&at) = self.at.get(&token) {
            if let (
                ValueKey::Epic { summary, .. },
                ValueKey::Epic {
                    summary: offered, ..
                },
            ) = (&mut self.keys[at], &key)
                && summary.is_empty()
            {
                summary.clone_from(offered);
            }
        } else {
            self.at.insert(token, self.keys.len());
            self.keys.push(key);
        }
    }
}

pub(super) fn epic_summary(parent: &ParentRef, epics: &HashMap<String, String>) -> String {
    parent
        .fields
        .as_ref()
        .map(|fields| fields.summary.clone())
        .filter(|summary| !summary.is_empty())
        .or_else(|| epics.get(&parent.key).cloned())
        .unwrap_or_default()
}

pub(super) fn row_values(
    row: &IssueRow,
    pill: Pill,
    epics: &HashMap<String, String>,
) -> Vec<ValueKey> {
    let fields = &row.fields;
    match pill {
        Pill::Epic => vec![match &fields.parent {
            Some(parent) => ValueKey::Epic {
                key: parent.key.clone(),
                summary: epic_summary(parent, epics),
            },
            None => ValueKey::None,
        }],
        Pill::Label if fields.labels.is_empty() => vec![ValueKey::None],
        Pill::Label => fields.labels.iter().cloned().map(ValueKey::Label).collect(),
        Pill::Assignee => vec![match &fields.assignee {
            Some(person) => ValueKey::Person {
                account_id: person.account_id.clone(),
                name: person.display_name.clone(),
            },
            None => ValueKey::None,
        }],
        Pill::Priority => fields
            .priority
            .iter()
            .map(|priority| ValueKey::Priority {
                id: priority.id.clone(),
                name: priority.name.clone(),
            })
            .collect(),
        Pill::Status => vec![ValueKey::Status(fields.status.name.clone())],
    }
}

pub(super) fn options<'a>(
    rows: impl Iterator<Item = &'a IssueRow>,
    epics: &HashMap<String, String>,
    values: &ValueFilters,
    pill: Pill,
) -> Vec<ValueOption> {
    let mut found = Collected::default();
    let with_none = match pill {
        Pill::Epic | Pill::Assignee => true,
        Pill::Label => values.label_mode() == LabelMode::Any,
        Pill::Priority | Pill::Status => false,
    };
    if with_none {
        found.add(ValueKey::None, None);
    }
    for row in rows {
        let group = row
            .fields
            .parent
            .as_ref()
            .filter(|_| pill == Pill::Epic)
            .and_then(EpicGroup::read);
        for key in row_values(row, pill, epics) {
            if key == ValueKey::None && !with_none {
                continue;
            }
            found.add(key, group);
        }
    }
    for key in values.ticked(pill) {
        found.add(key.clone(), None);
    }
    let mut names: HashMap<String, usize> = HashMap::new();
    for key in &found.keys {
        if let ValueKey::Person { name, .. } = key {
            *names.entry(name.clone()).or_default() += 1;
        }
    }
    let groups = found.groups;
    let mut listed: Vec<ValueOption> = found
        .keys
        .into_iter()
        .map(|key| {
            let (text, short) = match &key {
                ValueKey::None => {
                    let text = match pill {
                        Pill::Epic => copy::NO_EPIC,
                        Pill::Label => copy::NO_LABEL,
                        _ => copy::UNASSIGNED,
                    };
                    (text.to_string(), text.to_string())
                }
                ValueKey::Epic { key, summary } if summary.is_empty() => (key.clone(), key.clone()),
                ValueKey::Epic { key, summary } => (format!("{key} {summary}"), summary.clone()),
                ValueKey::Label(text) | ValueKey::Status(text) => (text.clone(), text.clone()),
                ValueKey::Priority { name, .. } => (name.clone(), name.clone()),
                ValueKey::Person { account_id, name } => {
                    let text = if names.get(name).copied().unwrap_or(0) > 1 {
                        copy::same_name_cue(name, account_id)
                    } else {
                        name.clone()
                    };
                    (text.clone(), text)
                }
            };
            let group = match &key {
                ValueKey::Epic { key: epic, .. } => Some(
                    groups
                        .get(&key.token())
                        .or_else(|| values.epic_groups.get(epic))
                        .copied()
                        .unwrap_or(EpicGroup::Open),
                ),
                _ => None,
            };
            ValueOption {
                key,
                text,
                short,
                group,
            }
        })
        .collect();
    listed.sort_by(|left, right| {
        left.group
            .cmp(&right.group)
            .then_with(|| left.key.order(&right.key))
    });
    listed
}

pub(super) fn counts<'a>(
    rows: impl Iterator<Item = &'a IssueRow>,
    epics: &HashMap<String, String>,
    filters: &Filters,
    pill: Pill,
) -> HashMap<String, usize> {
    let needle = filters.needle();
    let needle = needle.as_deref();
    let mut counts: HashMap<String, usize> = HashMap::new();
    for row in rows {
        if !filters.matches_except(row, needle, Some(pill)) {
            continue;
        }
        let tokens: HashSet<String> = row_values(row, pill, epics)
            .iter()
            .map(ValueKey::token)
            .collect();
        for token in tokens {
            *counts.entry(token).or_default() += 1;
        }
    }
    counts
}

pub(super) fn shown<'a>(listed: &'a [ValueOption], search: &str) -> Vec<&'a ValueOption> {
    match needle_of(search) {
        Some(needle) => listed
            .iter()
            .filter(|option| contains_needle(&option.text, &needle))
            .collect(),
        None => listed.iter().collect(),
    }
}

fn pill_view(
    pill: Pill,
    filters: &Filters,
    rows: &[&IssueRow],
    epics: &HashMap<String, String>,
    enabled: bool,
) -> PillView {
    let values = &filters.values;
    let ticks = values.count(pill);
    let open = enabled && values.open == Some(pill);
    let listed = if open || ticks == 1 {
        options(rows.iter().copied(), epics, values, pill)
    } else {
        Vec::new()
    };
    let value_text = match ticks {
        0 => None,
        1 => Some(
            listed
                .iter()
                .find(|option| values.is_ticked(pill, &option.key))
                .map(|option| option.short.clone())
                .unwrap_or_default(),
        ),
        count => Some(copy::pill_count(pill, count, values.label_mode())),
    };
    let name = copy::pill_name(pill).to_string();
    let label = match &value_text {
        Some(text) => format!("{name}: {text}"),
        None => name.clone(),
    };
    let list = open.then(|| {
        let tally = counts(rows.iter().copied(), epics, filters, pill);
        let visible = shown(&listed, &values.search);
        let trimmed = values.search.trim();
        PillList {
            mode: (pill == Pill::Label).then(|| values.label_mode()),
            footer: if ticks == 0 {
                PillFooter::Pick
            } else {
                PillFooter::Selected(ticks)
            },
            empty: listed
                .is_empty()
                .then(|| copy::pill_empty(pill).to_string()),
            nothing: (!listed.is_empty() && visible.is_empty())
                .then(|| copy::nothing_matches(trimmed)),
            search: PillSearch {
                label: copy::pill_search(pill).to_string(),
                text: values.search.clone(),
                revision: values.search_revision,
            },
            highlight: values.highlight.clone(),
            values: visible
                .iter()
                .map(|option| {
                    let count = tally.get(&option.key.token()).copied().unwrap_or(0);
                    ValueView {
                        token: option.key.token(),
                        text: option.text.clone(),
                        ticked: values.is_ticked(pill, &option.key),
                        count,
                        label: copy::value_label(&option.text, count),
                        group: option.group,
                    }
                })
                .collect(),
        }
    });
    PillView {
        pill,
        name,
        value_text,
        label,
        applied: ticks > 0,
        open,
        enabled,
        list,
    }
}

fn pills_over(rows: &[&IssueRow], memory: &ProjectMemory, filters: &Filters) -> Vec<PillView> {
    Pill::ALL
        .iter()
        .map(|&pill| pill_view(pill, filters, rows, &memory.epics, true))
        .collect()
}

pub(super) fn idle_pills(filters: &Filters) -> Vec<PillView> {
    let epics = HashMap::new();
    Pill::ALL
        .iter()
        .map(|&pill| pill_view(pill, filters, &[], &epics, false))
        .collect()
}

impl AppModel {
    pub(super) fn pills_view(&self, memory: &ProjectMemory) -> Vec<PillView> {
        let rows = self.pill_rows(memory);
        let rows: Vec<&IssueRow> = rows.iter().map(Cow::as_ref).collect();
        pills_over(&rows, memory, &self.filters)
    }

    fn pill_rows<'a>(&self, memory: &'a ProjectMemory) -> Vec<Cow<'a, IssueRow>> {
        scoped_rows(memory)
            .map(|row| self.with_shown_parent(row))
            .collect()
    }

    fn with_shown_parent<'a>(&self, row: &'a IssueRow) -> Cow<'a, IssueRow> {
        let shown = self.shown_row(row);
        if shown.fields.parent == row.fields.parent {
            return Cow::Borrowed(row);
        }
        let mut placed = row.clone();
        placed.fields.parent.clone_from(&shown.fields.parent);
        Cow::Owned(placed)
    }

    fn pills_ready(&self) -> bool {
        self.place == Place::Main && self.shown_memory().is_some()
    }

    fn list_ready(&self) -> bool {
        self.pills_ready() && self.filters.values.open.is_some()
    }

    fn pill_key(&self, pill: Pill, token: &str) -> Option<ValueKey> {
        let (_, memory) = self.shown_memory()?;
        options(
            self.pill_rows(memory).iter().map(Cow::as_ref),
            &memory.epics,
            &self.filters.values,
            pill,
        )
        .into_iter()
        .find(|option| option.key.token() == token)
        .map(|option| option.key)
    }

    fn shown_tokens(&self) -> Vec<String> {
        let (Some(pill), Some((_, memory))) = (self.filters.values.open, self.shown_memory())
        else {
            return Vec::new();
        };
        let listed = options(
            self.pill_rows(memory).iter().map(Cow::as_ref),
            &memory.epics,
            &self.filters.values,
            pill,
        );
        shown(&listed, &self.filters.values.search)
            .iter()
            .map(|option| option.key.token())
            .collect()
    }

    pub(super) fn settle_pill(&mut self) {
        let remembered = self.remembered_epic_groups();
        let values = &mut self.filters.values;
        values.epic_groups.extend(remembered);
        if self.filters.values.open.is_none() {
            self.filters.values.highlight = None;
            return;
        }
        let tokens = self.shown_tokens();
        let values = &mut self.filters.values;
        values.highlight = highlight::settle(&tokens, values.highlight.as_deref());
    }

    fn remembered_epic_groups(&self) -> Vec<(String, EpicGroup)> {
        let ticked: Vec<&str> = self
            .filters
            .values
            .ticked(Pill::Epic)
            .iter()
            .filter_map(|key| match key {
                ValueKey::Epic { key, .. } => Some(key.as_str()),
                _ => None,
            })
            .collect();
        let Some((_, memory)) = self.shown_memory().filter(|_| !ticked.is_empty()) else {
            return Vec::new();
        };
        let read = |rows: &mut dyn Iterator<Item = &IssueRow>| {
            let mut found: HashMap<String, EpicGroup> = HashMap::new();
            for row in rows {
                if let Some(parent) = &self.with_shown_parent(row).fields.parent
                    && ticked.contains(&parent.key.as_str())
                    && let Some(group) = EpicGroup::read(parent)
                {
                    found.insert(parent.key.clone(), group);
                }
            }
            found
        };
        let mut found = read(&mut memory.open.rows().iter().chain(memory.done.rows()));
        found.extend(read(&mut scoped_rows(memory)));
        found.into_iter().collect()
    }

    pub(super) fn toggle_pill(&mut self, pill: Pill) -> Vec<Cmd> {
        if !self.pills_ready() {
            return Vec::new();
        }
        let values = &mut self.filters.values;
        if values.open == Some(pill) {
            values.close_list();
        } else {
            values.open_list(pill);
        }
        Vec::new()
    }

    pub(super) fn toggle_value(&mut self, pill: Pill, token: &str) -> Vec<Cmd> {
        if !self.pills_ready() {
            return Vec::new();
        }
        if let Some(key) = self.pill_key(pill, token) {
            self.filters.values.toggle(pill, key);
            if self.filters.values.open == Some(pill) {
                self.filters.values.highlight = Some(token.to_string());
            }
        }
        Vec::new()
    }

    pub(super) fn set_pill_search(&mut self, text: &str) -> Vec<Cmd> {
        if !self.list_ready() {
            return Vec::new();
        }
        self.filters.values.set_search(text);
        self.settle_pill();
        Vec::new()
    }

    pub(super) fn move_value_highlight(&mut self, down: bool) -> Vec<Cmd> {
        if !self.list_ready() {
            return Vec::new();
        }
        let tokens = self.shown_tokens();
        let current = self.filters.values.highlight.as_deref();
        if let Some(token) = highlight::moved(&tokens, current, down) {
            self.filters.values.highlight = Some(token);
        }
        Vec::new()
    }

    pub(super) fn toggle_highlighted_value(&mut self) -> Vec<Cmd> {
        let (Some(pill), Some(token)) = (
            self.filters.values.open.filter(|_| self.list_ready()),
            self.filters.values.highlight.clone(),
        ) else {
            return Vec::new();
        };
        self.toggle_value(pill, &token)
    }

    pub(super) fn highlight_value(&mut self, token: &str) -> Vec<Cmd> {
        if self.list_ready() && self.shown_tokens().iter().any(|own| own == token) {
            self.filters.values.highlight = Some(token.to_string());
        }
        Vec::new()
    }

    pub(super) fn close_pill(&mut self) -> Vec<Cmd> {
        if self.list_ready() {
            self.filters.values.close_list();
        }
        Vec::new()
    }

    pub(super) fn set_label_mode(&mut self, mode: LabelMode) -> Vec<Cmd> {
        if !self.pills_ready() {
            return Vec::new();
        }
        self.filters.values.set_mode(mode);
        Vec::new()
    }

    pub(super) fn clear_pill(&mut self, pill: Pill) -> Vec<Cmd> {
        if !self.pills_ready() {
            return Vec::new();
        }
        self.filters.values.clear_pill(pill);
        Vec::new()
    }

    pub(super) fn remove_pill(&mut self, pill: Pill) -> Vec<Cmd> {
        if !self.pills_ready() {
            return Vec::new();
        }
        self.filters.values.clear_pill(pill);
        self.filters.values.close_list();
        Vec::new()
    }

    pub(super) fn tick_label(&mut self, label: &str) -> Vec<Cmd> {
        if !self.pills_ready() {
            return Vec::new();
        }
        self.filters.values.tick_label(label);
        Vec::new()
    }
}
