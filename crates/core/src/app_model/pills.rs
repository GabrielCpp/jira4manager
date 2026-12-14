use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use jira_api::{IssueRow, ParentRef};

use super::board_filters::FilterScope;
use super::{AppModel, Cmd};
use crate::copy;
use crate::snapshot::{PillFooter, PillList, PillRead, PillSearch, PillView, ValueView};
use crate::state::filter::{Filters, contains_needle, needle_of};
use crate::state::highlight;
use crate::state::issue_values::Mark;
use crate::state::read_list::ReadList;
use crate::state::value_filters::{EpicGroup, LabelMode, Pill, ValueFilters, ValueKey};

const ISSUE_PILLS: [Pill; 4] = [Pill::Epic, Pill::Label, Pill::Priority, Pill::Status];

#[derive(Clone, Copy)]
enum Send {
    Pause,
    Now,
}

type PillSource<'a> = (Vec<Cow<'a, IssueRow>>, Cow<'a, HashMap<String, String>>);

pub(super) struct ValueOption {
    pub key: ValueKey,
    pub text: String,
    pub short: String,
    pub group: Option<EpicGroup>,
    pub mark: Mark,
}

#[derive(Default)]
struct Collected {
    keys: Vec<ValueKey>,
    at: HashMap<String, usize>,
    groups: HashMap<String, EpicGroup>,
}

impl Collected {
    fn read(&mut self, key: ValueKey, group: Option<EpicGroup>) {
        let token = key.token();
        if let Some(group) = group {
            self.groups.insert(token.clone(), group);
        }
        let blank = matches!(&key, ValueKey::Epic { summary, .. } if summary.is_empty());
        match self.at.get(&token) {
            Some(&at) if !blank => self.keys[at] = key,
            _ => self.add(key),
        }
    }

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

pub(super) fn caption(
    pill: Pill,
    key: &ValueKey,
    names: &HashMap<String, usize>,
) -> (String, String) {
    match key {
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
    }
}

pub(super) fn options<'a>(
    rows: impl Iterator<Item = &'a IssueRow>,
    epics: &HashMap<String, String>,
    values: &ValueFilters,
    pill: Pill,
) -> Vec<ValueOption> {
    let mut found = Collected::default();
    let with_none = matches!(pill, Pill::Epic | Pill::Label | Pill::Assignee);
    if with_none {
        found.add(ValueKey::None);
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
            found.read(key, group);
        }
    }
    for key in values.ticked(pill) {
        found.add(key.clone());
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
            let (text, short) = caption(pill, &key, &names);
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
                mark: Mark::Plain,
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

fn pill_names(pill: Pill, value_text: Option<&str>) -> (String, String) {
    let name = copy::pill_name(pill).to_string();
    let label = match value_text {
        Some(text) => format!("{name}: {text}"),
        None => name.clone(),
    };
    (name, label)
}

fn value_view(
    values: &ValueFilters,
    pill: Pill,
    option: &ValueOption,
    count: Option<usize>,
) -> ValueView {
    ValueView {
        token: option.key.token(),
        text: option.text.clone(),
        ticked: values.is_ticked(pill, &option.key),
        count,
        label: count.map_or_else(
            || option.text.clone(),
            |count| copy::value_label(&option.text, count),
        ),
        group: option.group,
        tag: matches!(option.mark, Mark::Done).then(|| copy::DONE_TAG.to_owned()),
        category: match option.mark {
            Mark::Category(category) => Some(category),
            Mark::Plain | Mark::Done => None,
        },
    }
}

fn ready_list(
    pill: Pill,
    values: &ValueFilters,
    ticks: usize,
    shown_values: Vec<ValueView>,
) -> PillList {
    PillList {
        read: PillRead::Ready,
        heading: None,
        hint: copy::PILL_KEY_HINT,
        mode: (pill == Pill::Label).then(|| values.label_mode()),
        footer: if ticks == 0 {
            PillFooter::Pick
        } else {
            PillFooter::Selected(ticks)
        },
        empty: None,
        nothing: None,
        search: PillSearch {
            label: copy::pill_search(pill).to_string(),
            text: values.search.clone(),
            revision: values.search_revision,
        },
        highlight: values.highlight.clone(),
        values: shown_values,
    }
}

fn pill_view(
    pill: Pill,
    filters: &Filters,
    rows: &[&IssueRow],
    epics: &HashMap<String, String>,
    enabled: bool,
    counted: bool,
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
    let (name, label) = pill_names(pill, value_text.as_deref());
    let list = open.then(|| {
        let tally = counts(rows.iter().copied(), epics, filters, pill);
        let visible = shown(&listed, &values.search);
        let trimmed = values.search.trim();
        let views = visible
            .iter()
            .map(|option| {
                let count = counted.then(|| tally.get(&option.key.token()).copied().unwrap_or(0));
                value_view(values, pill, option, count)
            })
            .collect();
        PillList {
            empty: listed
                .is_empty()
                .then(|| copy::pill_empty(pill).to_string()),
            nothing: (!listed.is_empty() && visible.is_empty())
                .then(|| copy::nothing_matches(trimmed)),
            ..ready_list(pill, values, ticks, views)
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

pub(super) fn pills_over(
    rows: &[&IssueRow],
    epics: &HashMap<String, String>,
    filters: &Filters,
    counted: bool,
) -> Vec<PillView> {
    Pill::ALL
        .iter()
        .map(|&pill| pill_view(pill, filters, rows, epics, true, counted))
        .collect()
}

pub(super) fn idle_pills(filters: &Filters) -> Vec<PillView> {
    let epics = HashMap::new();
    Pill::ALL
        .iter()
        .map(|&pill| pill_view(pill, filters, &[], &epics, false, true))
        .collect()
}

impl AppModel {
    fn open_scope(&self) -> Option<FilterScope> {
        self.filter_scope()
            .filter(|&scope| self.filters_of(scope).values.open.is_some())
            .filter(|&scope| !self.assignee_owns(scope))
    }

    fn assignee_owns(&self, scope: FilterScope) -> bool {
        scope == FilterScope::Issues && self.filters_of(scope).values.open == Some(Pill::Assignee)
    }

    fn pill_source(&self, scope: FilterScope) -> Option<PillSource<'_>> {
        match scope {
            FilterScope::Board => Some((self.loaded_rows()?, self.board_epics())),
            FilterScope::Issues => None,
        }
    }

    fn listed_options(&self, scope: FilterScope, pill: Pill) -> Vec<ValueOption> {
        if scope == FilterScope::Issues {
            return self.issue_options(pill);
        }
        let Some((rows, epics)) = self.pill_source(scope) else {
            return Vec::new();
        };
        options(
            rows.iter().map(Cow::as_ref),
            &epics,
            &self.filters_of(scope).values,
            pill,
        )
    }

    fn issue_options(&self, pill: Pill) -> Vec<ValueOption> {
        let names = HashMap::new();
        self.values
            .offered(pill, self.filters.values.ticked(pill))
            .into_iter()
            .map(|offered| {
                let (text, short) = caption(pill, &offered.key, &names);
                ValueOption {
                    key: offered.key,
                    text,
                    short,
                    group: None,
                    mark: offered.mark,
                }
            })
            .collect()
    }

    fn shown_tokens(&self, scope: FilterScope) -> Vec<String> {
        let values = &self.filters_of(scope).values;
        let Some(pill) = values.open else {
            return Vec::new();
        };
        shown(&self.listed_options(scope, pill), &values.search)
            .iter()
            .map(|option| option.key.token())
            .collect()
    }

    pub(super) fn settle_pill(&mut self) {
        let Some(scope) = self.filter_scope() else {
            return;
        };
        if self.assignee_owns(scope) {
            return;
        }
        let remembered = self.remembered_epic_groups(scope);
        let values = &mut self.filters_mut(scope).values;
        values.epic_groups.extend(remembered);
        if values.open.is_none() {
            values.highlight = None;
            return;
        }
        let tokens = self.shown_tokens(scope);
        let values = &mut self.filters_mut(scope).values;
        values.highlight = highlight::settle(&tokens, values.highlight.as_deref());
    }

    fn remembered_epic_groups(&self, scope: FilterScope) -> Vec<(String, EpicGroup)> {
        let ticked: Vec<&str> = self
            .filters_of(scope)
            .values
            .ticked(Pill::Epic)
            .iter()
            .filter_map(|key| match key {
                ValueKey::Epic { key, .. } => Some(key.as_str()),
                _ => None,
            })
            .collect();
        if ticked.is_empty() {
            return Vec::new();
        }
        let read = |rows: &mut dyn Iterator<Item = &IssueRow>| {
            let mut found: HashMap<String, EpicGroup> = HashMap::new();
            for row in rows {
                if let Some(parent) = &row.fields.parent
                    && ticked.contains(&parent.key.as_str())
                    && let Some(group) = EpicGroup::read(parent)
                {
                    found.insert(parent.key.clone(), group);
                }
            }
            found
        };
        match scope {
            FilterScope::Board => self.loaded_rows().map_or_else(Vec::new, |rows| {
                read(&mut rows.iter().map(Cow::as_ref))
                    .into_iter()
                    .collect()
            }),
            FilterScope::Issues => Vec::new(),
        }
    }

    pub(super) fn toggle_pill(&mut self, pill: Pill) -> Vec<Cmd> {
        let Some(scope) = self.filter_scope() else {
            return Vec::new();
        };
        if scope == FilterScope::Issues && pill == Pill::Assignee {
            return Vec::new();
        }
        let values = &mut self.filters_mut(scope).values;
        if values.open == Some(pill) {
            values.close_list();
            return Vec::new();
        }
        values.open_list(pill);
        if scope != FilterScope::Issues {
            return Vec::new();
        }
        self.filters.types_open = false;
        let Some(project) = self.issues_project() else {
            return Vec::new();
        };
        let unread = self.values.list(pill).is_some_and(ReadList::needs_read);
        if unread {
            return self.start_values_read(&project, pill);
        }
        Vec::new()
    }

    pub(super) fn toggle_value(&mut self, pill: Pill, token: &str) -> Vec<Cmd> {
        let Some(scope) = self.filter_scope() else {
            return Vec::new();
        };
        if scope == FilterScope::Issues && pill == Pill::Assignee {
            return Vec::new();
        }
        let found = self
            .listed_options(scope, pill)
            .into_iter()
            .find(|option| option.key.token() == token)
            .map(|option| option.key);
        let Some(key) = found else {
            return Vec::new();
        };
        self.edit_values(scope, Send::Pause, |values| {
            values.toggle(pill, key);
            if values.open == Some(pill) {
                values.highlight = Some(token.to_string());
            }
        })
    }

    fn edit_values(
        &mut self,
        scope: FilterScope,
        send: Send,
        edit: impl FnOnce(&mut ValueFilters),
    ) -> Vec<Cmd> {
        let before = self.filters_of(scope).values.selection();
        edit(&mut self.filters_mut(scope).values);
        let changed = self.filters_of(scope).values.selection() != before;
        self.sent_after_edit(scope, changed, send)
    }

    fn sent_after_edit(&mut self, scope: FilterScope, changed: bool, send: Send) -> Vec<Cmd> {
        if scope != FilterScope::Issues || !changed {
            return Vec::new();
        }
        let Some(project) = self.main_issues_project() else {
            return Vec::new();
        };
        match send {
            Send::Pause => self.start_pause(&project),
            Send::Now => self.send_now(&project),
        }
    }

    pub(super) fn set_pill_search(&mut self, text: &str) -> Vec<Cmd> {
        let Some(scope) = self.open_scope() else {
            return Vec::new();
        };
        self.filters_mut(scope).values.set_search(text);
        self.settle_pill();
        Vec::new()
    }

    pub(super) fn move_value_highlight(&mut self, down: bool) -> Vec<Cmd> {
        let Some(scope) = self.open_scope() else {
            return Vec::new();
        };
        let tokens = self.shown_tokens(scope);
        let values = &mut self.filters_mut(scope).values;
        if let Some(token) = highlight::moved(&tokens, values.highlight.as_deref(), down) {
            values.highlight = Some(token);
        }
        Vec::new()
    }

    pub(super) fn toggle_highlighted_value(&mut self) -> Vec<Cmd> {
        let Some(scope) = self.open_scope() else {
            return Vec::new();
        };
        let values = &self.filters_of(scope).values;
        let (Some(pill), Some(token)) = (values.open, values.highlight.clone()) else {
            return Vec::new();
        };
        self.toggle_value(pill, &token)
    }

    pub(super) fn highlight_value(&mut self, token: &str) -> Vec<Cmd> {
        let Some(scope) = self.open_scope() else {
            return Vec::new();
        };
        if self.shown_tokens(scope).iter().any(|own| own == token) {
            self.filters_mut(scope).values.highlight = Some(token.to_string());
        }
        Vec::new()
    }

    pub(super) fn close_pill(&mut self) -> Vec<Cmd> {
        if let Some(scope) = self.open_scope() {
            self.filters_mut(scope).values.close_list();
        }
        Vec::new()
    }

    pub(super) fn set_label_mode(&mut self, mode: LabelMode) -> Vec<Cmd> {
        let Some(scope) = self.filter_scope() else {
            return Vec::new();
        };
        let values = &self.filters_of(scope).values;
        let changed = values.label_mode() != mode && values.count(Pill::Label) > 0;
        self.filters_mut(scope).values.set_mode(mode);
        self.sent_after_edit(scope, changed, Send::Pause)
    }

    pub(super) fn clear_pill(&mut self, pill: Pill) -> Vec<Cmd> {
        match self.filter_scope() {
            Some(FilterScope::Issues) if pill == Pill::Assignee => Vec::new(),
            Some(scope) => self.edit_values(scope, Send::Pause, |values| values.clear_pill(pill)),
            None => Vec::new(),
        }
    }

    pub(super) fn remove_pill(&mut self, pill: Pill) -> Vec<Cmd> {
        match self.filter_scope() {
            Some(FilterScope::Issues) if pill == Pill::Assignee => Vec::new(),
            Some(scope) => self.edit_values(scope, Send::Now, |values| {
                values.clear_pill(pill);
                values.close_list();
            }),
            None => Vec::new(),
        }
    }

    pub(super) fn tick_label(&mut self, label: &str) -> Vec<Cmd> {
        match self.filter_scope() {
            Some(scope) => self.edit_values(scope, Send::Pause, |values| values.tick_label(label)),
            None => Vec::new(),
        }
    }

    pub(super) fn issue_pills(&self, enabled: bool) -> Vec<PillView> {
        ISSUE_PILLS
            .iter()
            .map(|&pill| self.issue_pill_view(pill, enabled))
            .collect()
    }

    fn issue_pill_view(&self, pill: Pill, enabled: bool) -> PillView {
        let values = &self.filters.values;
        let ticks = values.count(pill);
        let open = enabled && values.open == Some(pill);
        let names = HashMap::new();
        let value_text = match ticks {
            0 => None,
            1 => values
                .ticked(pill)
                .first()
                .map(|key| caption(pill, key, &names).1),
            count => Some(copy::pill_count(pill, count, values.label_mode())),
        };
        let (name, label) = pill_names(pill, value_text.as_deref());
        PillView {
            pill,
            name,
            value_text,
            label,
            applied: ticks > 0,
            open,
            enabled,
            list: open.then(|| self.issue_pill_list(pill, ticks)),
        }
    }

    fn issue_pill_list(&self, pill: Pill, ticks: usize) -> PillList {
        let values = &self.filters.values;
        let project = self.issues_project().unwrap_or_default();
        let project_name = self.project_name(&project);
        let site = self
            .session
            .as_ref()
            .map(|session| session.site.field_form())
            .unwrap_or_default();
        let list = self.values.list(pill);
        let read = match list {
            Some(ReadList::Ready { .. }) => PillRead::Ready,
            Some(ReadList::Failed { reason }) => PillRead::Failed {
                reason: copy::values_not_listed(pill, &project_name, &site, reason),
            },
            _ => PillRead::Loading {
                line: copy::values_loading(pill),
            },
        };
        let ready = matches!(read, PillRead::Ready);
        let listed = self.issue_options(pill);
        let visible = shown(&listed, &values.search);
        let trimmed = values.search.trim();
        let views = visible
            .iter()
            .map(|option| value_view(values, pill, option, None))
            .collect();
        PillList {
            read,
            heading: copy::values_heading(pill, &project_name, &site),
            hint: copy::ISSUES_PILL_HINT,
            empty: (ready && listed.is_empty()).then(|| copy::no_values_yet(pill, &project_name)),
            nothing: (ready && !listed.is_empty() && visible.is_empty())
                .then(|| copy::no_value_matches(pill, trimmed)),
            ..ready_list(pill, values, ticks, views)
        }
    }
}
