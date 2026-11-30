use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt::Write;

use jira_api::{IssueRow, ParentRef};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pill {
    Epic,
    Label,
    Assignee,
    Priority,
    Status,
}

impl Pill {
    pub const ALL: [Pill; 5] = [
        Pill::Epic,
        Pill::Label,
        Pill::Assignee,
        Pill::Priority,
        Pill::Status,
    ];

    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Pill::Epic => "epic",
            Pill::Label => "label",
            Pill::Assignee => "assignee",
            Pill::Priority => "priority",
            Pill::Status => "status",
        }
    }

    fn index(self) -> usize {
        match self {
            Pill::Epic => 0,
            Pill::Label => 1,
            Pill::Assignee => 2,
            Pill::Priority => 3,
            Pill::Status => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LabelMode {
    #[default]
    Any,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EpicGroup {
    Open,
    Done,
}

impl EpicGroup {
    #[must_use]
    pub fn read(parent: &ParentRef) -> Option<EpicGroup> {
        let status = parent.fields.as_ref()?.status.as_ref()?;
        let done = status
            .status_category
            .as_ref()
            .is_some_and(|category| category.key == "done");
        Some(if done {
            EpicGroup::Done
        } else {
            EpicGroup::Open
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueKey {
    None,
    Epic { key: String, summary: String },
    Label(String),
    Person { account_id: String, name: String },
    Priority { id: String, name: String },
    Status(String),
}

impl ValueKey {
    #[must_use]
    pub fn token(&self) -> String {
        let identity = match self {
            ValueKey::None => return "none".to_string(),
            ValueKey::Epic { key, .. } => key,
            ValueKey::Label(text) | ValueKey::Status(text) => text,
            ValueKey::Person { account_id, .. } => account_id,
            ValueKey::Priority { id, .. } => id,
        };
        identity.bytes().fold(String::new(), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
    }

    #[must_use]
    pub fn order(&self, other: &ValueKey) -> Ordering {
        match (self, other) {
            (ValueKey::None, ValueKey::None) => Ordering::Equal,
            (ValueKey::None, _) => Ordering::Less,
            (_, ValueKey::None) => Ordering::Greater,
            (
                ValueKey::Epic { key, summary },
                ValueKey::Epic {
                    key: other_key,
                    summary: other_summary,
                },
            ) => folded(summary)
                .cmp(&folded(other_summary))
                .then_with(|| key_order(key, other_key)),
            (
                ValueKey::Person { account_id, name },
                ValueKey::Person {
                    account_id: other_id,
                    name: other_name,
                },
            ) => folded(name)
                .cmp(&folded(other_name))
                .then_with(|| account_id.cmp(other_id)),
            (
                ValueKey::Priority { id, name },
                ValueKey::Priority {
                    id: other_id,
                    name: other_name,
                },
            ) => number_order(id, other_id).then_with(|| name.cmp(other_name)),
            (ValueKey::Label(left), ValueKey::Label(right))
            | (ValueKey::Status(left), ValueKey::Status(right)) => text_order(left, right),
            _ => Ordering::Equal,
        }
    }
}

fn folded(text: &str) -> String {
    text.to_lowercase()
}

fn text_order(left: &str, right: &str) -> Ordering {
    folded(left)
        .cmp(&folded(right))
        .then_with(|| left.cmp(right))
}

pub(crate) fn key_order(left: &str, right: &str) -> Ordering {
    let split = |key: &str| -> (String, Option<u64>) {
        match key.rsplit_once('-') {
            Some((project, number)) => (project.to_string(), number.parse().ok()),
            None => (key.to_string(), None),
        }
    };
    let (left_project, left_number) = split(left);
    let (right_project, right_number) = split(right);
    left_project
        .cmp(&right_project)
        .then_with(|| left_number.cmp(&right_number))
        .then_with(|| left.cmp(right))
}

fn number_order(left: &str, right: &str) -> Ordering {
    match (left.parse::<u64>(), right.parse::<u64>()) {
        (Ok(left), Ok(right)) => left.cmp(&right),
        (Ok(_), Err(_)) => Ordering::Less,
        (Err(_), Ok(_)) => Ordering::Greater,
        (Err(_), Err(_)) => left.cmp(right),
    }
}

pub(super) fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

#[must_use]
pub(crate) fn status_in(names: &[&str]) -> Option<String> {
    let quoted: Vec<String> = names.iter().map(|name| quote(name)).collect();
    (!quoted.is_empty()).then(|| format!("status in ({})", quoted.join(", ")))
}

fn either(listed: Option<String>, empty: Option<String>) -> Option<String> {
    match (listed, empty) {
        (Some(listed), Some(empty)) => Some(format!("({listed} OR {empty})")),
        (Some(only), None) | (None, Some(only)) => Some(only),
        (None, None) => None,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ValueFilters {
    ticks: [Vec<ValueKey>; 5],
    label_mode: LabelMode,
    pub open: Option<Pill>,
    pub search: String,
    pub search_revision: u64,
    pub highlight: Option<String>,
    pub epic_groups: HashMap<String, EpicGroup>,
}

impl ValueFilters {
    #[must_use]
    pub fn selection(&self) -> ([Vec<ValueKey>; 5], LabelMode) {
        (self.ticks.clone(), self.label_mode)
    }

    #[must_use]
    pub fn ticked(&self, pill: Pill) -> &[ValueKey] {
        &self.ticks[pill.index()]
    }

    #[must_use]
    pub fn single_epic(&self) -> Option<(&str, &str)> {
        match self.ticked(Pill::Epic) {
            [ValueKey::Epic { key, summary }] => Some((key.as_str(), summary.as_str())),
            _ => None,
        }
    }

    #[must_use]
    pub fn count(&self, pill: Pill) -> usize {
        self.ticked(pill).len()
    }

    #[must_use]
    pub fn label_mode(&self) -> LabelMode {
        self.label_mode
    }

    #[must_use]
    pub fn is_ticked(&self, pill: Pill, key: &ValueKey) -> bool {
        let token = key.token();
        self.ticked(pill).iter().any(|own| own.token() == token)
    }

    #[must_use]
    pub fn active(&self) -> bool {
        self.ticks.iter().any(|ticked| !ticked.is_empty())
    }

    pub fn reset(&mut self) {
        let revision = self.search_revision + 1;
        *self = ValueFilters {
            search_revision: revision,
            ..ValueFilters::default()
        };
    }

    pub fn open_list(&mut self, pill: Pill) {
        self.open = Some(pill);
        self.end_search();
    }

    pub fn close_list(&mut self) {
        if self.open.is_none() && self.search.is_empty() && self.highlight.is_none() {
            return;
        }
        self.open = None;
        self.end_search();
    }

    fn end_search(&mut self) {
        self.search.clear();
        self.search_revision += 1;
        self.highlight = None;
    }

    pub fn set_search(&mut self, text: &str) {
        self.search = text.replace(['\r', '\n'], " ");
        self.highlight = None;
    }

    pub fn toggle(&mut self, pill: Pill, key: ValueKey) {
        if pill == Pill::Label && self.label_mode == LabelMode::All && key == ValueKey::None {
            return;
        }
        let token = key.token();
        let ticked = &mut self.ticks[pill.index()];
        match ticked.iter().position(|own| own.token() == token) {
            Some(at) => {
                if let ValueKey::Epic { key, .. } = ticked.remove(at) {
                    self.epic_groups.remove(&key);
                }
            }
            None => ticked.push(key),
        }
    }

    pub fn tick_label(&mut self, text: &str) {
        let key = ValueKey::Label(text.to_string());
        if !self.is_ticked(Pill::Label, &key) {
            self.ticks[Pill::Label.index()].push(key);
        }
    }

    pub fn set_mode(&mut self, mode: LabelMode) {
        self.label_mode = mode;
        if mode == LabelMode::All {
            self.ticks[Pill::Label.index()].retain(|key| *key != ValueKey::None);
        }
    }

    pub fn clear_pill(&mut self, pill: Pill) {
        self.ticks[pill.index()].clear();
        match pill {
            Pill::Label => self.label_mode = LabelMode::Any,
            Pill::Epic => self.epic_groups.clear(),
            _ => {}
        }
    }

    #[cfg(test)]
    #[must_use]
    pub fn passes(&self, row: &IssueRow) -> bool {
        self.passes_except(row, None)
    }

    #[must_use]
    pub fn passes_except(&self, row: &IssueRow, except: Option<Pill>) -> bool {
        Pill::ALL.iter().all(|&pill| {
            Some(pill) == except || self.ticked(pill).is_empty() || self.pill_passes(pill, row)
        })
    }

    fn pill_passes(&self, pill: Pill, row: &IssueRow) -> bool {
        let ticked = self.ticked(pill);
        let none = ticked.contains(&ValueKey::None);
        let fields = &row.fields;
        match pill {
            Pill::Epic => match &fields.parent {
                Some(parent) => ticked
                    .iter()
                    .any(|key| matches!(key, ValueKey::Epic { key, .. } if *key == parent.key)),
                None => none,
            },
            Pill::Label => match self.label_mode {
                LabelMode::Any => {
                    if fields.labels.is_empty() {
                        none
                    } else {
                        ticked.iter().any(
                            |key| matches!(key, ValueKey::Label(text) if fields.labels.contains(text)),
                        )
                    }
                }
                LabelMode::All => ticked.iter().all(
                    |key| matches!(key, ValueKey::Label(text) if fields.labels.contains(text)),
                ),
            },
            Pill::Assignee => match &fields.assignee {
                Some(person) => ticked.iter().any(
                    |key| matches!(key, ValueKey::Person { account_id, .. } if *account_id == person.account_id),
                ),
                None => none,
            },
            Pill::Priority => fields.priority.as_ref().is_some_and(|priority| {
                ticked.iter().any(
                    |key| matches!(key, ValueKey::Priority { name, .. } if *name == priority.name),
                )
            }),
            Pill::Status => ticked.iter().any(
                |key| matches!(key, ValueKey::Status(name) if *name == fields.status.name),
            ),
        }
    }

    fn sorted(&self, pill: Pill) -> Vec<&ValueKey> {
        let mut keys: Vec<&ValueKey> = self.ticked(pill).iter().collect();
        keys.sort_by(|left, right| left.order(right));
        keys
    }

    #[must_use]
    pub fn jql_clauses(&self) -> Vec<String> {
        let mut clauses = Vec::new();
        clauses.extend(self.epic_clause());
        clauses.extend(self.label_clauses());
        clauses.extend(self.assignee_clause());
        clauses.extend(self.priority_clause());
        clauses.extend(self.status_clause());
        clauses
    }

    fn epic_clause(&self) -> Option<String> {
        let keys: Vec<&str> = self
            .sorted(Pill::Epic)
            .into_iter()
            .filter_map(|key| match key {
                ValueKey::Epic { key, .. } => Some(key.as_str()),
                _ => None,
            })
            .collect();
        let listed = (!keys.is_empty()).then(|| format!("parent in ({})", keys.join(", ")));
        let none = self
            .is_ticked(Pill::Epic, &ValueKey::None)
            .then(|| "parent is EMPTY".to_string());
        either(listed, none)
    }

    fn label_clauses(&self) -> Vec<String> {
        let labels: Vec<String> = self
            .sorted(Pill::Label)
            .into_iter()
            .filter_map(|key| match key {
                ValueKey::Label(text) => Some(quote(text)),
                _ => None,
            })
            .collect();
        match self.label_mode {
            LabelMode::All => labels
                .iter()
                .map(|label| format!("labels = {label}"))
                .collect(),
            LabelMode::Any => {
                let listed =
                    (!labels.is_empty()).then(|| format!("labels in ({})", labels.join(", ")));
                let none = self
                    .is_ticked(Pill::Label, &ValueKey::None)
                    .then(|| "labels is EMPTY".to_string());
                either(listed, none).into_iter().collect()
            }
        }
    }

    fn assignee_clause(&self) -> Option<String> {
        let ids: Vec<String> = self
            .sorted(Pill::Assignee)
            .into_iter()
            .filter_map(|key| match key {
                ValueKey::Person { account_id, .. } => Some(quote(account_id)),
                _ => None,
            })
            .collect();
        let listed = (!ids.is_empty()).then(|| format!("assignee in ({})", ids.join(", ")));
        let none = self
            .is_ticked(Pill::Assignee, &ValueKey::None)
            .then(|| "assignee is EMPTY".to_string());
        either(listed, none)
    }

    fn priority_clause(&self) -> Option<String> {
        let names: Vec<String> = self
            .sorted(Pill::Priority)
            .into_iter()
            .filter_map(|key| match key {
                ValueKey::Priority { name, .. } => Some(quote(name)),
                _ => None,
            })
            .collect();
        (!names.is_empty()).then(|| format!("priority in ({})", names.join(", ")))
    }

    fn status_clause(&self) -> Option<String> {
        let names: Vec<&str> = self
            .sorted(Pill::Status)
            .into_iter()
            .filter_map(|key| match key {
                ValueKey::Status(name) => Some(name.as_str()),
                _ => None,
            })
            .collect();
        status_in(&names)
    }
}

#[cfg(test)]
mod tests {
    use jira_api::{Myself, ParentFields, ParentRef, Priority, Status, StatusCategory};

    use super::*;
    use crate::test_rows::row_with;

    fn epic(key: &str, summary: &str) -> ValueKey {
        ValueKey::Epic {
            key: key.to_string(),
            summary: summary.to_string(),
        }
    }

    fn label(text: &str) -> ValueKey {
        ValueKey::Label(text.to_string())
    }

    fn person(id: &str, name: &str) -> ValueKey {
        ValueKey::Person {
            account_id: id.to_string(),
            name: name.to_string(),
        }
    }

    fn priority(id: &str, name: &str) -> ValueKey {
        ValueKey::Priority {
            id: id.to_string(),
            name: name.to_string(),
        }
    }

    fn sorted(mut keys: Vec<ValueKey>) -> Vec<ValueKey> {
        keys.sort_by(ValueKey::order);
        keys
    }

    fn labelled(key: &str, labels: &[&str]) -> IssueRow {
        let mut row = row_with(key, "s", "To Do");
        row.fields.labels = labels.iter().map(ToString::to_string).collect();
        row
    }

    fn assigned(key: &str, id: &str) -> IssueRow {
        let mut row = row_with(key, "s", "To Do");
        row.fields.assignee = Some(Myself {
            account_id: id.to_string(),
            display_name: "Dana Lee".to_string(),
        });
        row
    }

    fn under(key: &str, parent: &str) -> IssueRow {
        let mut row = row_with(key, "s", "To Do");
        row.fields.parent = Some(ParentRef {
            key: parent.to_string(),
            fields: None,
        });
        row
    }

    #[test]
    fn the_token_is_none_for_the_none_entry_and_the_hex_of_the_identity_otherwise() {
        assert_eq!(ValueKey::None.token(), "none");
        assert_eq!(label("ui").token(), "7569");
        assert_eq!(epic("A-1", "x").token(), epic("A-1", "y").token());
        assert_eq!(priority("2", "High").token(), "32");
        assert_ne!(label("a").token(), label("A").token());
    }

    #[test]
    fn epics_sort_by_summary_ignoring_case_then_by_the_key_number_as_a_number() {
        let keys = sorted(vec![
            epic("CASE-10", "beta"),
            epic("CASE-9", "Beta"),
            epic("CASE-2", "Alpha"),
            epic("CASE-1", "alpha"),
        ]);

        let order: Vec<String> = keys.iter().map(ValueKey::token).collect();

        let expect: Vec<String> = ["CASE-1", "CASE-2", "CASE-9", "CASE-10"]
            .iter()
            .map(|key| epic(key, "").token())
            .collect();
        assert_eq!(order, expect);
    }

    #[test]
    fn epics_of_one_summary_sort_by_key_number() {
        let keys = sorted(vec![epic("CASE-10", "Same"), epic("CASE-9", "Same")]);

        assert_eq!(keys, vec![epic("CASE-9", "Same"), epic("CASE-10", "Same")]);
    }

    #[test]
    fn labels_sort_ignoring_case_then_by_the_exact_text() {
        let keys = sorted(vec![label("b"), label("B"), label("a"), label("Zed")]);

        assert_eq!(keys, vec![label("a"), label("B"), label("b"), label("Zed")]);
    }

    #[test]
    fn people_sort_by_name_ignoring_case_then_by_account_id() {
        let keys = sorted(vec![
            person("9", "dana lee"),
            person("2", "Dana Lee"),
            person("1", "Ana"),
        ]);

        assert_eq!(
            keys,
            vec![
                person("1", "Ana"),
                person("2", "Dana Lee"),
                person("9", "dana lee")
            ]
        );
    }

    #[test]
    fn priorities_sort_by_id_as_a_number() {
        let keys = sorted(vec![
            priority("10", "Custom"),
            priority("2", "High"),
            priority("1", "Highest"),
        ]);

        assert_eq!(
            keys,
            vec![
                priority("1", "Highest"),
                priority("2", "High"),
                priority("10", "Custom")
            ]
        );
    }

    #[test]
    fn the_none_entry_sorts_first() {
        let keys = sorted(vec![label("a"), ValueKey::None]);

        assert_eq!(keys, vec![ValueKey::None, label("a")]);
    }

    #[test]
    fn a_status_clause_quotes_and_escapes_each_name_and_is_absent_with_none() {
        assert_eq!(
            status_in(&["To Do", "Say \"go\"", "a\\b"]).as_deref(),
            Some("status in (\"To Do\", \"Say \\\"go\\\"\", \"a\\\\b\")")
        );
        assert_eq!(status_in(&[]), None);
    }

    #[test]
    fn toggling_a_value_twice_leaves_it_unticked() {
        let mut values = ValueFilters::default();

        values.toggle(Pill::Label, label("ui"));
        assert!(values.is_ticked(Pill::Label, &label("ui")));
        values.toggle(Pill::Label, label("ui"));

        assert!(!values.active());
    }

    #[test]
    fn a_label_click_never_unticks_and_keeps_the_mode_and_the_none_entry() {
        let mut values = ValueFilters::default();
        values.toggle(Pill::Label, ValueKey::None);
        values.tick_label("ui");

        values.tick_label("ui");
        values.tick_label("api");

        assert_eq!(values.count(Pill::Label), 3);
        assert!(values.is_ticked(Pill::Label, &ValueKey::None));
        assert_eq!(values.label_mode(), LabelMode::Any);
    }

    #[test]
    fn choosing_all_unticks_no_label_and_choosing_any_does_not_bring_it_back() {
        let mut values = ValueFilters::default();
        values.toggle(Pill::Label, ValueKey::None);
        values.tick_label("ui");

        values.set_mode(LabelMode::All);
        values.set_mode(LabelMode::Any);

        assert_eq!(values.ticked(Pill::Label), &[label("ui")]);
    }

    #[test]
    fn no_label_cannot_be_ticked_under_all() {
        let mut values = ValueFilters::default();
        values.set_mode(LabelMode::All);

        values.toggle(Pill::Label, ValueKey::None);

        assert!(!values.active());
    }

    #[test]
    fn only_exactly_one_epic_without_no_epic_is_a_single_epic() {
        let mut values = ValueFilters::default();
        assert_eq!(values.single_epic(), None);

        values.toggle(Pill::Epic, ValueKey::None);
        assert_eq!(values.single_epic(), None);

        values.toggle(Pill::Epic, epic("A-9", "Nine"));
        assert_eq!(values.single_epic(), None);

        values.toggle(Pill::Epic, ValueKey::None);
        assert_eq!(values.single_epic(), Some(("A-9", "Nine")));

        values.toggle(Pill::Epic, epic("A-8", "Eight"));
        assert_eq!(values.single_epic(), None);

        values.toggle(Pill::Epic, ValueKey::None);
        assert_eq!(values.single_epic(), None);

        values.reset();
        assert_eq!(values.single_epic(), None);
    }

    #[test]
    fn a_single_epic_ignores_the_other_pills() {
        let mut values = ValueFilters::default();
        values.toggle(Pill::Epic, epic("A-9", "Nine"));
        values.toggle(Pill::Label, label("ui"));
        values.toggle(Pill::Status, ValueKey::Status("To Do".to_string()));

        assert_eq!(values.single_epic(), Some(("A-9", "Nine")));
    }

    #[test]
    fn unticking_the_last_label_keeps_the_mode() {
        let mut values = ValueFilters::default();
        values.set_mode(LabelMode::All);
        values.toggle(Pill::Label, label("ui"));

        values.toggle(Pill::Label, label("ui"));

        assert_eq!(values.label_mode(), LabelMode::All);
    }

    #[test]
    fn clearing_the_label_pill_restores_any_and_leaves_the_other_pills() {
        let mut values = ValueFilters::default();
        values.set_mode(LabelMode::All);
        values.toggle(Pill::Label, label("ui"));
        values.toggle(Pill::Status, ValueKey::Status("To Do".to_string()));

        values.clear_pill(Pill::Label);

        assert_eq!(values.label_mode(), LabelMode::Any);
        assert_eq!(values.count(Pill::Label), 0);
        assert_eq!(values.count(Pill::Status), 1);
    }

    #[test]
    fn reset_clears_every_tick_the_mode_and_the_open_list() {
        let mut values = ValueFilters::default();
        values.set_mode(LabelMode::All);
        values.toggle(Pill::Epic, ValueKey::None);
        values.open_list(Pill::Status);
        values.set_search("x");

        values.reset();

        assert!(!values.active());
        assert_eq!(values.label_mode(), LabelMode::Any);
        assert_eq!(values.open, None);
        assert_eq!(values.search, "");
    }

    #[test]
    fn a_pill_without_ticks_does_not_filter() {
        let values = ValueFilters::default();

        assert!(values.passes(&row_with("A-1", "s", "To Do")));
    }

    #[test]
    fn an_epic_pill_passes_the_ticked_parent_and_no_parent_when_no_epic_is_ticked() {
        let mut values = ValueFilters::default();
        values.toggle(Pill::Epic, epic("A-9", "Nine"));

        assert!(values.passes(&under("A-1", "A-9")));
        assert!(!values.passes(&under("A-2", "A-8")));
        assert!(!values.passes(&row_with("A-3", "s", "To Do")));

        values.toggle(Pill::Epic, ValueKey::None);

        assert!(values.passes(&row_with("A-3", "s", "To Do")));
    }

    #[test]
    fn the_label_pill_under_any_passes_one_ticked_label_or_no_label_when_ticked() {
        let mut values = ValueFilters::default();
        values.tick_label("ui");

        assert!(values.passes(&labelled("A-1", &["x", "ui"])));
        assert!(!values.passes(&labelled("A-2", &["x"])));
        assert!(!values.passes(&labelled("A-3", &[])));

        values.toggle(Pill::Label, ValueKey::None);

        assert!(values.passes(&labelled("A-3", &[])));
    }

    #[test]
    fn the_label_pill_under_all_needs_every_ticked_label() {
        let mut values = ValueFilters::default();
        values.set_mode(LabelMode::All);
        values.tick_label("ui");
        values.tick_label("urgent");

        assert!(values.passes(&labelled("A-1", &["urgent", "ui", "x"])));
        assert!(!values.passes(&labelled("A-2", &["ui"])));
        assert!(!values.passes(&labelled("A-3", &[])));
    }

    #[test]
    fn the_assignee_pill_matches_by_account_id_not_by_name() {
        let mut values = ValueFilters::default();
        values.toggle(Pill::Assignee, person("id-1", "Dana Lee"));

        assert!(values.passes(&assigned("A-1", "id-1")));
        assert!(!values.passes(&assigned("A-2", "id-2")));
        assert!(!values.passes(&row_with("A-3", "s", "To Do")));
    }

    #[test]
    fn the_priority_and_status_pills_match_by_name() {
        let mut values = ValueFilters::default();
        values.toggle(Pill::Priority, priority("2", "High"));
        values.toggle(Pill::Status, ValueKey::Status("In Progress".to_string()));
        let mut high = row_with("A-1", "s", "In Progress");
        high.fields.priority = Some(Priority {
            id: "2".to_string(),
            name: "High".to_string(),
        });
        let mut low = high.clone();
        low.fields.priority = Some(Priority {
            id: "4".to_string(),
            name: "Low".to_string(),
        });

        assert!(values.passes(&high));
        assert!(!values.passes(&low));
        assert!(!values.passes(&row_with("A-2", "s", "In Progress")));
        assert!(!values.passes(&row_with("A-3", "s", "To Do")));
    }

    #[test]
    fn pills_combine_as_and() {
        let mut values = ValueFilters::default();
        values.tick_label("ui");
        values.toggle(Pill::Epic, epic("A-9", "Nine"));
        let mut both = under("A-1", "A-9");
        both.fields.labels = vec!["ui".to_string()];

        assert!(values.passes(&both));
        assert!(!values.passes(&under("A-2", "A-9")));
        assert!(!values.passes(&labelled("A-3", &["ui"])));
    }

    #[test]
    fn no_tick_writes_no_clause() {
        assert_eq!(ValueFilters::default().jql_clauses(), Vec::<String>::new());
    }

    #[test]
    fn every_pill_writes_its_clause_in_the_fixed_order_with_values_in_list_order() {
        let mut values = ValueFilters::default();
        values.toggle(Pill::Status, ValueKey::Status("To Do".to_string()));
        values.toggle(Pill::Status, ValueKey::Status("In Progress".to_string()));
        values.toggle(Pill::Priority, priority("3", "Medium"));
        values.toggle(Pill::Priority, priority("2", "High"));
        values.toggle(Pill::Assignee, ValueKey::None);
        values.toggle(Pill::Assignee, person("b", "Zed"));
        values.toggle(Pill::Assignee, person("a", "Ana"));
        values.tick_label("a\"b\\c");
        values.toggle(Pill::Label, ValueKey::None);
        values.toggle(Pill::Epic, ValueKey::None);
        values.toggle(Pill::Epic, epic("A-10", "Ten"));
        values.toggle(Pill::Epic, epic("A-9", "Nine"));

        assert_eq!(
            values.jql_clauses(),
            vec![
                "(parent in (A-9, A-10) OR parent is EMPTY)",
                "(labels in (\"a\\\"b\\\\c\") OR labels is EMPTY)",
                "(assignee in (\"a\", \"b\") OR assignee is EMPTY)",
                "priority in (\"High\", \"Medium\")",
                "status in (\"In Progress\", \"To Do\")",
            ]
        );
    }

    #[test]
    fn the_none_entry_alone_writes_is_empty() {
        let mut values = ValueFilters::default();
        values.toggle(Pill::Epic, ValueKey::None);
        values.toggle(Pill::Label, ValueKey::None);
        values.toggle(Pill::Assignee, ValueKey::None);

        assert_eq!(
            values.jql_clauses(),
            vec!["parent is EMPTY", "labels is EMPTY", "assignee is EMPTY"]
        );
    }

    #[test]
    fn labels_under_all_write_one_equality_each_and_none_when_nothing_is_ticked() {
        let mut values = ValueFilters::default();
        values.set_mode(LabelMode::All);

        assert_eq!(values.jql_clauses(), Vec::<String>::new());

        values.tick_label("urgent");
        values.tick_label("ui");

        assert_eq!(
            values.jql_clauses(),
            vec!["labels = \"ui\"", "labels = \"urgent\""]
        );
    }

    fn parent_with(category: Option<&str>) -> ParentRef {
        ParentRef {
            key: "A-9".to_string(),
            fields: Some(ParentFields {
                summary: "Nine".to_string(),
                status: Some(Status {
                    id: "1".to_string(),
                    name: "s".to_string(),
                    status_category: category.map(|key| StatusCategory {
                        key: key.to_string(),
                    }),
                }),
                issuetype: None,
            }),
        }
    }

    #[test]
    fn an_epic_group_is_done_only_for_the_done_category_and_unknown_without_a_status() {
        assert_eq!(
            EpicGroup::read(&parent_with(Some("done"))),
            Some(EpicGroup::Done)
        );
        for category in [Some("new"), Some("indeterminate"), Some("mystery"), None] {
            assert_eq!(
                EpicGroup::read(&parent_with(category)),
                Some(EpicGroup::Open)
            );
        }
        let bare = ParentRef {
            key: "A-9".to_string(),
            fields: None,
        };
        assert_eq!(EpicGroup::read(&bare), None);
        assert!(EpicGroup::Open < EpicGroup::Done);
    }

    #[test]
    fn passes_except_skips_only_the_named_pill() {
        let mut values = ValueFilters::default();
        values.toggle(Pill::Epic, epic("A-9", "Nine"));
        values.tick_label("ui");
        let row = labelled("A-1", &["ui"]);

        assert!(!values.passes_except(&row, None));
        assert!(values.passes_except(&row, Some(Pill::Epic)));
        assert!(!values.passes_except(&row, Some(Pill::Label)));
        assert!(values.passes_except(&under("A-2", "A-9"), Some(Pill::Label)));
        assert!(!values.passes_except(&under("A-3", "A-8"), Some(Pill::Label)));
    }

    #[test]
    fn set_search_keeps_blanks_flattens_line_breaks_and_drops_the_highlight() {
        let mut values = ValueFilters {
            highlight: Some("none".to_string()),
            ..ValueFilters::default()
        };

        values.set_search(" a\r\nb ");

        assert_eq!(values.search, " a  b ");
        assert_eq!(values.highlight, None);
    }

    #[test]
    fn opening_or_closing_a_list_ends_the_search_and_moves_its_revision() {
        let mut values = ValueFilters::default();
        values.open_list(Pill::Label);
        values.set_search("x");
        let opened = values.search_revision;

        values.close_list();

        assert_eq!(values.open, None);
        assert_eq!(values.search, "");
        assert!(values.search_revision > opened);
        let closed = values.search_revision;
        values.close_list();
        assert_eq!(values.search_revision, closed);
    }

    #[test]
    fn a_ticked_epics_group_is_forgotten_when_it_is_unticked_or_its_pill_is_cleared() {
        let mut values = ValueFilters::default();
        values.toggle(Pill::Epic, epic("A-9", "Nine"));
        values.toggle(Pill::Epic, epic("A-8", "Eight"));
        values
            .epic_groups
            .insert("A-9".to_string(), EpicGroup::Done);
        values
            .epic_groups
            .insert("A-8".to_string(), EpicGroup::Done);

        values.toggle(Pill::Epic, epic("A-9", "Nine"));
        assert_eq!(values.epic_groups.len(), 1);
        values.clear_pill(Pill::Epic);
        assert!(values.epic_groups.is_empty());
    }
}
