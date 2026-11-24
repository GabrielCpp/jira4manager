use std::collections::HashMap;

use jira_api::IssueRow;

use super::issues::scoped_rows;
use super::{AppModel, Cmd, Place};
use crate::copy;
use crate::snapshot::{PillFooter, PillList, PillView, ValueView};
use crate::state::issues::ProjectMemory;
use crate::state::value_filters::{LabelMode, Pill, ValueFilters, ValueKey};

pub(super) struct ValueOption {
    pub key: ValueKey,
    pub text: String,
    pub short: String,
}

#[derive(Default)]
struct Collected {
    keys: Vec<ValueKey>,
    at: HashMap<String, usize>,
}

impl Collected {
    fn add(&mut self, key: ValueKey) {
        let token = key.token();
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

fn epic_summary(row: &IssueRow, epics: &HashMap<String, String>) -> String {
    row.fields
        .parent
        .as_ref()
        .map(|parent| {
            parent
                .fields
                .as_ref()
                .map(|fields| fields.summary.clone())
                .filter(|summary| !summary.is_empty())
                .or_else(|| epics.get(&parent.key).cloned())
                .unwrap_or_default()
        })
        .unwrap_or_default()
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
        found.add(ValueKey::None);
    }
    for row in rows {
        let fields = &row.fields;
        match pill {
            Pill::Epic => {
                if let Some(parent) = &fields.parent {
                    found.add(ValueKey::Epic {
                        key: parent.key.clone(),
                        summary: epic_summary(row, epics),
                    });
                }
            }
            Pill::Label => {
                for label in &fields.labels {
                    found.add(ValueKey::Label(label.clone()));
                }
            }
            Pill::Assignee => {
                if let Some(person) = &fields.assignee {
                    found.add(ValueKey::Person {
                        account_id: person.account_id.clone(),
                        name: person.display_name.clone(),
                    });
                }
            }
            Pill::Priority => {
                if let Some(priority) = &fields.priority {
                    found.add(ValueKey::Priority {
                        id: priority.id.clone(),
                        name: priority.name.clone(),
                    });
                }
            }
            Pill::Status => found.add(ValueKey::Status(fields.status.name.clone())),
        }
    }
    for key in values.ticked(pill) {
        found.add(key.clone());
    }
    let mut keys = found.keys;
    keys.sort_by(ValueKey::order);
    let mut names: HashMap<String, usize> = HashMap::new();
    for key in &keys {
        if let ValueKey::Person { name, .. } = key {
            *names.entry(name.clone()).or_default() += 1;
        }
    }
    keys.into_iter()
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
            ValueOption { key, text, short }
        })
        .collect()
}

fn pill_view<'a>(
    pill: Pill,
    values: &ValueFilters,
    rows: impl Iterator<Item = &'a IssueRow>,
    epics: &HashMap<String, String>,
    enabled: bool,
) -> PillView {
    let ticks = values.count(pill);
    let open = enabled && values.open == Some(pill);
    let listed = if open || ticks == 1 {
        options(rows, epics, values, pill)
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
    let list = open.then(|| PillList {
        mode: (pill == Pill::Label).then(|| values.label_mode()),
        footer: if ticks == 0 {
            PillFooter::Pick
        } else {
            PillFooter::Selected(ticks)
        },
        empty: listed
            .is_empty()
            .then(|| copy::pill_empty(pill).to_string()),
        values: listed
            .iter()
            .map(|option| ValueView {
                token: option.key.token(),
                text: option.text.clone(),
                ticked: values.is_ticked(pill, &option.key),
            })
            .collect(),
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

pub(super) fn pills_view(memory: &ProjectMemory, values: &ValueFilters) -> Vec<PillView> {
    Pill::ALL
        .iter()
        .map(|&pill| pill_view(pill, values, scoped_rows(memory), &memory.epics, true))
        .collect()
}

pub(super) fn idle_pills(values: &ValueFilters) -> Vec<PillView> {
    let epics = HashMap::new();
    Pill::ALL
        .iter()
        .map(|&pill| pill_view(pill, values, std::iter::empty(), &epics, false))
        .collect()
}

impl AppModel {
    fn pills_ready(&self) -> bool {
        self.place == Place::Main && self.shown_memory().is_some()
    }

    fn pill_key(&self, pill: Pill, token: &str) -> Option<ValueKey> {
        let (_, memory) = self.shown_memory()?;
        options(
            scoped_rows(memory),
            &memory.epics,
            &self.filters.values,
            pill,
        )
        .into_iter()
        .find(|option| option.key.token() == token)
        .map(|option| option.key)
    }

    pub(super) fn toggle_pill(&mut self, pill: Pill) -> Vec<Cmd> {
        if !self.pills_ready() {
            return Vec::new();
        }
        let values = &mut self.filters.values;
        values.open = if values.open == Some(pill) {
            None
        } else {
            Some(pill)
        };
        Vec::new()
    }

    pub(super) fn toggle_value(&mut self, pill: Pill, token: &str) -> Vec<Cmd> {
        if !self.pills_ready() {
            return Vec::new();
        }
        if let Some(key) = self.pill_key(pill, token) {
            self.filters.values.toggle(pill, key);
            self.retain_highlight();
        }
        Vec::new()
    }

    pub(super) fn set_label_mode(&mut self, mode: LabelMode) -> Vec<Cmd> {
        if !self.pills_ready() {
            return Vec::new();
        }
        self.filters.values.set_mode(mode);
        self.retain_highlight();
        Vec::new()
    }

    pub(super) fn clear_pill(&mut self, pill: Pill) -> Vec<Cmd> {
        if !self.pills_ready() {
            return Vec::new();
        }
        self.filters.values.clear_pill(pill);
        self.retain_highlight();
        Vec::new()
    }

    pub(super) fn remove_pill(&mut self, pill: Pill) -> Vec<Cmd> {
        if !self.pills_ready() {
            return Vec::new();
        }
        self.filters.values.clear_pill(pill);
        self.filters.values.open = None;
        self.retain_highlight();
        Vec::new()
    }

    pub(super) fn tick_label(&mut self, label: &str) -> Vec<Cmd> {
        if !self.pills_ready() {
            return Vec::new();
        }
        self.filters.values.tick_label(label);
        self.retain_highlight();
        Vec::new()
    }
}
