use std::collections::{HashMap, HashSet};

use jira_api::{
    IssueRow, IssueType, Myself, ParentFields, ParentRef, Priority, Status, parse_jira_time,
};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::state::groups::Category;
use crate::state::groups::{StatusBook, id_rank};
use crate::state::issues_group::IssuesGroups;

pub const ISSUE_CAP: usize = 1000;
pub const PRIORITY_ID: &str = "priority";
pub const ASSIGNEE_ID: &str = "assignee";

#[must_use]
pub fn capped_count(capped: bool, rows: impl FnOnce() -> usize) -> usize {
    if capped { ISSUE_CAP } else { rows() }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IssueList {
    rows: Vec<IssueRow>,
    keys: HashSet<String>,
    unranked: HashSet<String>,
}

#[derive(Debug, Clone, Default)]
pub struct PriorityOrder {
    jira: Vec<String>,
    shown: Vec<Vec<String>>,
}

impl PriorityOrder {
    #[must_use]
    pub fn learn<'a, L>(jira: &[String], lists: impl IntoIterator<Item = L>) -> Self
    where
        L: IntoIterator<Item = &'a IssueRow>,
    {
        let shown = lists
            .into_iter()
            .map(|rows| {
                let mut seen: Vec<String> = Vec::new();
                for priority in rows
                    .into_iter()
                    .filter_map(|row| row.fields.priority.as_ref())
                {
                    if !seen.contains(&priority.id) {
                        seen.push(priority.id.clone());
                    }
                }
                seen
            })
            .filter(|seen| !seen.is_empty())
            .collect();
        Self {
            jira: jira.to_vec(),
            shown,
        }
    }

    #[must_use]
    pub fn above(&self, held: Option<&Priority>, row: Option<&Priority>) -> bool {
        let (held, row) = match (held, row) {
            (None, _) => return false,
            (Some(_), None) => return true,
            (Some(held), Some(row)) => (held.id.as_str(), row.id.as_str()),
        };
        if held == row {
            return false;
        }
        let ranked_in = |seen: &[String]| {
            let held_at = seen.iter().position(|id| id == held)?;
            let row_at = seen.iter().position(|id| id == row)?;
            Some(held_at < row_at)
        };
        let both =
            ranked_in(&self.jira).or_else(|| self.shown.iter().find_map(|seen| ranked_in(seen)));
        let extended = || {
            self.shown.iter().find_map(|seen| {
                let held_at = seen.iter().position(|id| id == held)?;
                let slot = seen
                    .iter()
                    .rposition(|id| id_rank(id) < id_rank(row))
                    .map_or(0, |at| at + 1);
                Some(held_at < slot)
            })
        };
        both.or_else(extended)
            .unwrap_or_else(|| id_rank(held) < id_rank(row))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Appended<N> {
    Next(N),
    Complete,
    Capped,
}

impl IssueList {
    pub fn append_rows<N>(
        &mut self,
        rows: Vec<IssueRow>,
        next: Option<N>,
        taken: usize,
    ) -> Appended<N> {
        let mut dropped = false;
        for row in rows {
            if self.keys.contains(&row.key) {
                continue;
            }
            if taken + self.rows.len() >= ISSUE_CAP {
                dropped = true;
                continue;
            }
            self.keys.insert(row.key.clone());
            self.push(row);
        }
        match next {
            Some(next) if taken + self.rows.len() < ISSUE_CAP => Appended::Next(next),
            Some(_) => Appended::Capped,
            None if dropped => Appended::Capped,
            None => Appended::Complete,
        }
    }

    #[must_use]
    pub fn rows(&self) -> &[IssueRow] {
        &self.rows
    }

    #[must_use]
    pub fn into_rows(self) -> Vec<IssueRow> {
        self.rows
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn remove(&mut self, key: &str) -> Option<IssueRow> {
        if !self.keys.remove(key) {
            return None;
        }
        self.unranked.remove(key);
        let at = self.rows.iter().position(|row| row.key == key)?;
        Some(self.rows.remove(at))
    }

    pub fn retain(&mut self, mut stays: impl FnMut(&IssueRow) -> bool) {
        let (keys, unranked) = (&mut self.keys, &mut self.unranked);
        self.rows.retain(|row| {
            let stays = stays(row);
            if !stays {
                keys.remove(&row.key);
                unranked.remove(&row.key);
            }
            stays
        });
    }

    pub fn put_at(&mut self, at: usize, row: IssueRow) {
        let at = at.min(self.rows.len());
        if self.keep(row) {
            self.rows[at..].rotate_right(1);
        }
    }

    pub fn place(&mut self, row: IssueRow, order: &PriorityOrder) -> bool {
        let priority = row.fields.priority.as_ref();
        let at = self
            .rows
            .iter()
            .position(|held| !order.above(held.fields.priority.as_ref(), priority))
            .unwrap_or(self.rows.len());
        if self.keys.contains(&row.key) {
            return false;
        }
        self.put_at(at, row);
        true
    }

    pub fn keep(&mut self, row: IssueRow) -> bool {
        if !self.keys.insert(row.key.clone()) {
            return false;
        }
        self.push(row);
        true
    }

    #[must_use]
    pub fn listed_unranked(&self, key: &str) -> bool {
        self.unranked.contains(key)
    }

    fn push(&mut self, row: IssueRow) {
        if row.fields.priority.is_none() {
            self.unranked.insert(row.key.clone());
        }
        self.rows.push(row);
    }

    pub fn set_status(&mut self, issue_key: &str, status: &Status) {
        for row in self.rows_of(issue_key) {
            row.fields.status = status.clone();
        }
    }

    pub fn set_saved(&mut self, issue_key: &str, patch: &RowPatch) {
        for row in self.rows_of(issue_key) {
            patch.write_row(row);
        }
        self.set_parent(issue_key, patch.summary.as_deref(), patch.status.as_ref());
    }

    pub fn set_parent(&mut self, parent: &str, summary: Option<&str>, status: Option<&Status>) {
        for row in &mut self.rows {
            write_parent(row.fields.parent.as_mut(), parent, summary, status);
        }
    }

    fn rows_of<'a>(&'a mut self, issue_key: &'a str) -> impl Iterator<Item = &'a mut IssueRow> {
        self.rows.iter_mut().filter(move |row| row.key == issue_key)
    }
}

pub trait PageSink {
    fn take(&mut self, rows: Vec<IssueRow>, next: Option<String>) -> Appended<String>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowValue {
    Priority(Option<Priority>),
    Assignee(Option<Myself>),
    Parent(Option<ParentRef>),
    Labels(Vec<String>),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RowPatch {
    pub summary: Option<String>,
    pub status: Option<Status>,
    pub updated: Option<String>,
    pub values: Vec<RowValue>,
}

pub(crate) fn write_parent(
    held: Option<&mut ParentRef>,
    parent: &str,
    summary: Option<&str>,
    status: Option<&Status>,
) {
    let Some(held) = held.filter(|held| held.key == parent) else {
        return;
    };
    if summary.is_none() && status.is_none() {
        return;
    }
    let fields = held.fields.get_or_insert_with(ParentFields::default);
    if let Some(summary) = summary {
        summary.clone_into(&mut fields.summary);
    }
    if let Some(status) = status {
        fields.status = Some(status.clone());
    }
}

fn rename_epic(epics: &mut HashMap<String, String>, key: &str, patch: &RowPatch) {
    if let Some(summary) = &patch.summary
        && let Some(held) = epics.get_mut(key)
    {
        summary.clone_into(held);
    }
}

pub(crate) fn read_as<T: DeserializeOwned>(value: &Value) -> Option<T> {
    T::deserialize(value).ok()
}

impl RowValue {
    #[must_use]
    pub fn of(field: &str, value: &Value) -> Option<Self> {
        Some(match field {
            PRIORITY_ID => Self::Priority(read_as(value)),
            ASSIGNEE_ID => Self::Assignee(read_as(value)),
            "parent" => Self::Parent(read_as(value)),
            "labels" => Self::Labels(read_as(value).unwrap_or_default()),
            _ => return None,
        })
    }

    pub fn write_row(&self, row: &mut IssueRow) {
        let fields = &mut row.fields;
        match self {
            Self::Priority(priority) => fields.priority.clone_from(priority),
            Self::Assignee(assignee) => fields.assignee.clone_from(assignee),
            Self::Parent(parent) => fields.parent.clone_from(parent),
            Self::Labels(labels) => fields.labels.clone_from(labels),
        }
    }
}

impl RowPatch {
    pub fn merge(&mut self, later: &Self) {
        let later = later.clone();
        self.summary = later.summary.or(self.summary.take());
        self.status = later.status.or(self.status.take());
        self.updated = later.updated.max(self.updated.take());
        self.values.extend(later.values);
    }

    pub fn write_row(&self, row: &mut IssueRow) {
        if let Some(summary) = &self.summary {
            row.fields.summary.clone_from(summary);
        }
        if let Some(status) = &self.status {
            row.fields.status = status.clone();
        }
        if let Some(updated) = &self.updated {
            row.fields.updated.clone_from(updated);
        }
        for value in &self.values {
            value.write_row(row);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShowDone {
    Off,
    Pending,
    On,
}

#[derive(Debug, Clone)]
pub struct ProjectMemory {
    pub statuses: StatusBook,
    pub epics: HashMap<String, String>,
    pub types: Option<Vec<IssueType>>,
    pub groups: IssuesGroups,
    pub collapsed: HashSet<String>,
    pub show_done: ShowDone,
    pub epic_types: Option<Vec<String>>,
}

impl ProjectMemory {
    #[must_use]
    pub fn new(
        statuses: StatusBook,
        epics: HashMap<String, String>,
        types: Option<Vec<IssueType>>,
    ) -> Self {
        Self {
            statuses,
            epics,
            types,
            groups: IssuesGroups::default(),
            collapsed: HashSet::new(),
            show_done: ShowDone::Off,
            epic_types: None,
        }
    }

    #[must_use]
    pub fn shows_skeleton(&self) -> bool {
        self.groups
            .iter()
            .all(|group| group.shown.rows.is_empty() && group.shown.in_first_run())
    }

    pub fn category_of(&self, row: &IssueRow) -> Category {
        let type_id = row
            .fields
            .issuetype
            .as_ref()
            .map_or("", |kind| kind.id.as_str());
        self.statuses
            .category_of_status(type_id, &row.fields.status)
    }

    pub fn set_status(&mut self, issue_key: &str, status: &Status, at: Option<i64>) {
        let type_id = self
            .groups
            .rows()
            .find(|row| row.key == issue_key)
            .and_then(|row| row.fields.issuetype.as_ref())
            .map(|kind| kind.id.clone())
            .unwrap_or_default();
        let category = self.statuses.category_of_status(&type_id, status);
        self.groups.move_row(issue_key, status, category, at);
    }

    pub fn offer_parked(&mut self, issue_key: &str, patch: &RowPatch, seen: Option<i64>) {
        self.groups.offer_parked(issue_key, patch, seen);
    }

    pub fn patch_parked(&mut self, issue_key: &str, patch: &RowPatch) {
        if let Some(row) = self.groups.parked_row(issue_key) {
            patch.write_row(row);
        }
    }

    pub fn set_saved(&mut self, issue_key: &str, patch: &RowPatch) {
        if let Some(status) = &patch.status {
            let at = patch.updated.as_deref().and_then(parse_jira_time);
            self.set_status(issue_key, status, at);
        }
        for list in self.groups.lists_mut() {
            list.set_saved(issue_key, patch);
        }
        self.patch_parked(issue_key, patch);
        rename_epic(&mut self.epics, issue_key, patch);
    }
}

#[derive(Debug, Clone, Default)]
pub struct Listing {
    pub reading: bool,
    pub banner: Option<String>,
}

impl Listing {
    #[must_use]
    pub fn fresh() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn remembered() -> Self {
        Self {
            reading: true,
            banner: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum IssuesState {
    Skeleton,
    Failed(String),
    Listing(Box<Listing>),
}

#[derive(Debug, Clone)]
pub struct IssuesLoad {
    pub project: String,
    pub generation: u64,
    pub state: IssuesState,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::groups::GroupKind;
    use crate::test_rows::row_with;

    fn row(key: &str, summary: &str) -> IssueRow {
        row_with(key, summary, "To Do")
    }

    fn next() -> String {
        "t".to_owned()
    }

    struct Page {
        rows: Vec<IssueRow>,
        next: Option<String>,
    }

    fn page(keys: &[String], more: bool) -> Page {
        Page {
            rows: keys.iter().map(|key| row(key, key)).collect(),
            next: more.then(next),
        }
    }

    fn append(list: &mut IssueList, page: Page, taken: usize) -> Appended<String> {
        list.append_rows(page.rows, page.next, taken)
    }

    fn keys(from: usize, to: usize) -> Vec<String> {
        (from..to).map(|n| format!("ACME-{n}")).collect()
    }

    fn held(list: &IssueList) -> Vec<String> {
        list.rows().iter().map(|row| row.key.clone()).collect()
    }

    #[test]
    fn an_empty_page_with_a_token_asks_for_the_next() {
        let mut list = IssueList::default();

        assert_eq!(
            append(&mut list, page(&[], true), 0),
            Appended::Next(next())
        );
        assert_eq!(list.rows().len(), 0);
    }

    #[test]
    fn a_full_page_with_a_token_asks_for_the_next() {
        let mut list = IssueList::default();

        assert_eq!(
            append(&mut list, page(&keys(1, 101), true), 0),
            Appended::Next(next())
        );
        assert_eq!(list.rows().len(), 100);
    }

    #[test]
    fn a_local_row_goes_above_the_first_row_of_its_priority_or_lower() {
        let mut list = IssueList::default();
        let ranked = |key: &str, id: Option<&str>| {
            let mut row = row(key, key);
            row.fields.priority = id.map(|id| Priority {
                id: id.to_owned(),
                name: id.to_owned(),
            });
            row
        };
        for row in [
            ranked("A-1", Some("1")),
            ranked("A-2", Some("3")),
            ranked("A-3", None),
        ] {
            list.keep(row);
        }

        let order = PriorityOrder::default();
        assert!(list.place(ranked("A-4", Some("3")), &order));
        assert!(list.place(ranked("A-5", None), &order));
        assert!(!list.place(ranked("A-1", Some("5")), &order));

        assert_eq!(held(&list), ["A-1", "A-4", "A-2", "A-5", "A-3"]);
    }

    #[test]
    fn a_page_without_a_token_completes() {
        let mut list = IssueList::default();

        assert_eq!(
            append(&mut list, page(&keys(1, 101), false), 0),
            Appended::Complete
        );
        assert_eq!(list.rows().len(), 100);
    }

    #[test]
    fn exactly_the_cap_with_no_token_completes() {
        let mut list = IssueList::default();

        assert_eq!(
            append(&mut list, page(&keys(1, 1001), false), 0),
            Appended::Complete
        );
        assert_eq!(list.rows().len(), ISSUE_CAP);
    }

    #[test]
    fn exactly_the_cap_with_a_token_is_capped_and_asks_for_nothing() {
        let mut list = IssueList::default();

        assert_eq!(
            append(&mut list, page(&keys(1, 1001), true), 0),
            Appended::Capped
        );
        assert_eq!(list.rows().len(), ISSUE_CAP);
    }

    #[test]
    fn rows_past_the_cap_are_dropped_and_the_list_is_capped() {
        let mut list = IssueList::default();
        let _ = append(&mut list, page(&keys(1, 951), true), 0);

        let outcome = append(&mut list, page(&keys(951, 1051), false), 0);

        assert_eq!(outcome, Appended::Capped);
        assert_eq!(held(&list), keys(1, 1001));
    }

    #[test]
    fn rows_already_taken_by_another_list_count_against_the_cap() {
        let mut list = IssueList::default();

        let outcome = append(&mut list, page(&keys(1, 101), true), 950);

        assert_eq!(outcome, Appended::Capped);
        assert_eq!(held(&list), keys(1, 51));
    }

    #[test]
    fn a_page_of_only_repeats_with_a_token_adds_nothing_and_asks_for_the_next() {
        let mut list = IssueList::default();
        let _ = append(&mut list, page(&keys(1, 4), true), 0);

        let outcome = append(&mut list, page(&keys(1, 4), true), 0);

        assert_eq!(outcome, Appended::Next(next()));
        assert_eq!(held(&list), keys(1, 4));
    }

    #[test]
    fn repeats_of_held_rows_at_the_cap_do_not_cap_a_finished_list() {
        let mut list = IssueList::default();
        let _ = append(&mut list, page(&keys(1, 1001), true), 0);

        assert_eq!(
            append(&mut list, page(&keys(1, 11), false), 0),
            Appended::Complete
        );
        assert_eq!(list.rows().len(), ISSUE_CAP);
    }

    #[test]
    fn a_repeated_key_keeps_its_first_position_and_fields() {
        let mut list = IssueList::default();
        let first = Page {
            rows: vec![row("ACME-1", "first"), row("ACME-2", "two")],
            next: Some(next()),
        };
        let second = Page {
            rows: vec![row("ACME-3", "three"), row("ACME-1", "second")],
            next: None,
        };

        let _ = append(&mut list, first, 0);
        let _ = append(&mut list, second, 0);

        assert_eq!(held(&list), ["ACME-1", "ACME-2", "ACME-3"]);
        assert_eq!(list.rows()[0].fields.summary, "first");
    }

    #[test]
    fn a_key_repeated_inside_one_page_keeps_its_first_fields() {
        let mut list = IssueList::default();
        let page = Page {
            rows: vec![row("ACME-1", "first"), row("ACME-1", "second")],
            next: None,
        };

        let _ = append(&mut list, page, 0);

        assert_eq!(list.rows().len(), 1);
        assert_eq!(list.rows()[0].fields.summary, "first");
    }

    fn moved(status: &str, category: &str) -> RowPatch {
        RowPatch {
            status: Some(Status {
                id: status.to_owned(),
                name: status.to_owned(),
                status_category: Some(jira_api::StatusCategory {
                    key: category.to_owned(),
                }),
            }),
            ..RowPatch::default()
        }
    }

    fn listed_as(kind: GroupKind, text: &str) -> crate::jql::ListQuery {
        crate::jql::ListQuery::of(kind, "ACME", &[], None, text)
    }

    fn feed(
        memory: &mut ProjectMemory,
        kind: GroupKind,
        generation: u64,
        rows: Vec<IssueRow>,
        next: Option<&str>,
    ) {
        let page = (Ok((rows, next.map(str::to_owned))), false);
        memory.groups.on_page(kind, (generation, None), page, false);
    }

    fn open_cut_off(
        memory: &mut ProjectMemory,
        kind: GroupKind,
        generation: u64,
        rows: Vec<IssueRow>,
    ) {
        let (group, _) = crate::state::issues_group::IssuesGroup::start(
            listed_as(kind, ""),
            Vec::new(),
            generation,
            None,
        );
        memory.groups.set(kind, Some(group));
        feed(memory, kind, generation, rows, Some("t1"));
        for n in 1..10 {
            let next = format!("t{}", n + 1);
            let page = (Ok((Vec::new(), Some(next))), false);
            let asked = format!("t{n}");
            memory
                .groups
                .on_page(kind, (generation, Some(&asked)), page, false);
        }
    }

    fn pick(memory: &mut ProjectMemory, kind: GroupKind, generation: u64, rows: Vec<IssueRow>) {
        let mut ticked = crate::state::value_filters::ValueFilters::default();
        ticked.tick_label("ui");
        let query = listed_as(kind, "").with_picks(ticked.picks());
        memory
            .groups
            .get_mut(kind)
            .unwrap()
            .filter(query, generation, false);
        feed(memory, kind, generation, rows, None);
    }

    fn hidden(memory: &ProjectMemory) -> Vec<(String, Vec<String>)> {
        memory
            .groups
            .unlisted_rows()
            .map(|row| (row.key.clone(), row.fields.labels.clone()))
            .collect()
    }

    fn labelled(key: &str, label: &str) -> IssueRow {
        let mut row = row(key, key);
        row.fields.labels = vec![label.to_owned()];
        row
    }

    fn kept(key: &str, labels: &[&str]) -> (String, Vec<String>) {
        let labels = labels.iter().map(|&label| label.to_owned()).collect();
        (key.to_owned(), labels)
    }

    fn empty_memory() -> ProjectMemory {
        ProjectMemory::new(StatusBook::default(), HashMap::new(), None)
    }

    #[test]
    fn an_edit_in_the_app_reaches_a_row_the_picks_hide() {
        let mut memory = empty_memory();
        let listed = vec![row("ACME-1", "first"), row("ACME-2", "second")];
        open_cut_off(&mut memory, GroupKind::ToDo, 1, listed);
        pick(
            &mut memory,
            GroupKind::ToDo,
            2,
            vec![row("ACME-2", "second")],
        );

        memory.set_saved(
            "ACME-1",
            &RowPatch {
                values: vec![RowValue::Labels(vec!["new".to_owned()])],
                ..RowPatch::default()
            },
        );
        assert_eq!(hidden(&memory), [kept("ACME-1", &["new"])]);
        memory.set_saved("ACME-1", &moved("Done", "done"));

        assert_eq!(hidden(&memory), []);
    }

    #[test]
    fn a_hidden_row_moved_in_the_app_stays_offered_by_its_new_group() {
        let mut memory = empty_memory();
        let listed = vec![labelled("ACME-1", "only")];
        open_cut_off(&mut memory, GroupKind::ToDo, 1, listed);
        open_cut_off(&mut memory, GroupKind::InProgress, 2, Vec::new());
        pick(
            &mut memory,
            GroupKind::ToDo,
            3,
            vec![row("ACME-2", "second")],
        );
        pick(&mut memory, GroupKind::InProgress, 4, Vec::new());

        memory.set_saved("ACME-1", &moved("In Progress", "indeterminate"));

        assert_eq!(hidden(&memory), [kept("ACME-1", &["only"])]);
    }

    #[test]
    fn two_hidden_reads_of_one_epic_come_oldest_first() {
        let mut memory = empty_memory();
        let child = |key: &str, title: &str| {
            let mut row = row(key, key);
            row.fields.parent = Some(jira_api::ParentRef {
                key: "ACME-9".to_owned(),
                fields: Some(jira_api::ParentFields {
                    summary: title.to_owned(),
                    ..jira_api::ParentFields::default()
                }),
            });
            row
        };
        open_cut_off(
            &mut memory,
            GroupKind::ToDo,
            1,
            vec![child("ACME-1", "Old")],
        );
        let search = listed_as(GroupKind::ToDo, "x");
        memory
            .groups
            .get_mut(GroupKind::ToDo)
            .unwrap()
            .filter(search, 2, false);
        let found = vec![child("ACME-2", "New")];
        feed(&mut memory, GroupKind::ToDo, 2, found, None);
        pick(
            &mut memory,
            GroupKind::ToDo,
            3,
            vec![row("ACME-3", "third")],
        );

        let titles: Vec<String> = memory
            .groups
            .unlisted_rows()
            .filter_map(|row| row.fields.parent.as_ref()?.fields.as_ref())
            .map(|fields| fields.summary.clone())
            .collect();
        assert_eq!(titles, ["Old", "New"]);
    }

    #[test]
    fn a_key_read_by_two_groups_is_held_once_as_last_read() {
        let mut memory = empty_memory();
        let before = vec![labelled("ACME-1", "before")];
        open_cut_off(&mut memory, GroupKind::InProgress, 1, before);
        let after = vec![labelled("ACME-1", "after")];
        open_cut_off(&mut memory, GroupKind::ToDo, 2, after);

        pick(
            &mut memory,
            GroupKind::InProgress,
            3,
            vec![row("ACME-2", "second")],
        );
        pick(&mut memory, GroupKind::ToDo, 4, Vec::new());

        assert_eq!(hidden(&memory), [kept("ACME-1", &["after"])]);
    }

    #[test]
    fn a_row_edited_while_in_hidden_done_returns_with_the_edit() {
        let mut memory = ProjectMemory::new(StatusBook::default(), HashMap::new(), None);
        let query = crate::jql::ListQuery::of(GroupKind::ToDo, "ACME", &[], None, "");
        let (mut group, _) =
            crate::state::issues_group::IssuesGroup::start(query, Vec::new(), 1, None);
        group.on_page(1, None, Ok((vec![row("ACME-1", "first")], None)));
        memory.groups.set(GroupKind::ToDo, Some(group));

        memory.set_saved("ACME-1", &moved("Done", "done"));
        memory.set_saved(
            "ACME-1",
            &RowPatch {
                summary: Some("renamed".to_owned()),
                ..RowPatch::default()
            },
        );
        memory.set_saved("ACME-1", &moved("To Do", "new"));

        let rows: Vec<(&str, &str)> = memory
            .groups
            .rows()
            .map(|row| (row.key.as_str(), row.fields.summary.as_str()))
            .collect();
        assert_eq!(rows, [("ACME-1", "renamed")]);
    }

    #[test]
    fn a_confirmed_summary_renames_the_cached_epic_in_a_memory_and_its_refresh() {
        let mut memory = ProjectMemory::new(
            StatusBook::default(),
            HashMap::from([("ACME-9".to_owned(), "Old".to_owned())]),
            None,
        );
        let patch = RowPatch {
            summary: Some("New".to_owned()),
            ..RowPatch::default()
        };

        memory.set_saved("ACME-9", &patch);

        assert_eq!(memory.epics.get("ACME-9").map(String::as_str), Some("New"));
    }
}
