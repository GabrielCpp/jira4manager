use std::collections::{HashMap, HashSet};

use jira_api::{IssueRow, IssueType, Myself, ParentFields, ParentRef, Priority, Scope, Status};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::app_model::{IssuesPage, PageRequest};
use crate::state::groups::StatusBook;

pub const ISSUE_CAP: usize = 1000;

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Appended<N = PageRequest> {
    Next(N),
    Complete,
    Capped,
}

impl IssueList {
    pub fn append(&mut self, page: IssuesPage, taken: usize) -> Appended {
        self.append_rows(page.rows, page.next, taken)
    }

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
    Sprints(Vec<u64>),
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
            "priority" => Self::Priority(read_as(value)),
            "assignee" => Self::Assignee(read_as(value)),
            "parent" => Self::Parent(read_as(value)),
            "labels" => Self::Labels(read_as(value).unwrap_or_default()),
            _ => return None,
        })
    }

    #[must_use]
    pub fn sprints(value: &Value) -> Self {
        let ids = value
            .as_array()
            .into_iter()
            .flatten()
            .filter(|sprint| sprint.get("state").and_then(Value::as_str) != Some("closed"))
            .filter_map(|sprint| sprint.get("id")?.as_u64())
            .collect();
        Self::Sprints(ids)
    }

    pub fn write_row(&self, row: &mut IssueRow) {
        let fields = &mut row.fields;
        match self {
            Self::Priority(priority) => fields.priority.clone_from(priority),
            Self::Assignee(assignee) => fields.assignee.clone_from(assignee),
            Self::Parent(parent) => fields.parent.clone_from(parent),
            Self::Labels(labels) => fields.labels.clone_from(labels),
            Self::Sprints(_) => {}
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
pub enum Paging {
    Fetching,
    Complete,
    Capped,
}

impl Paging {
    #[must_use]
    pub fn resting(capped: bool) -> Self {
        if capped { Self::Capped } else { Self::Complete }
    }

    #[must_use]
    pub fn of(appended: &Appended) -> Self {
        match appended {
            Appended::Next(_) => Self::Fetching,
            Appended::Complete => Self::Complete,
            Appended::Capped => Self::Capped,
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
    pub open: IssueList,
    pub open_capped: bool,
    pub done: IssueList,
    pub done_capped: bool,
    pub collapsed: HashSet<String>,
    pub show_done: ShowDone,
    pub done_loaded: bool,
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
            open: IssueList::default(),
            open_capped: false,
            done: IssueList::default(),
            done_capped: false,
            collapsed: HashSet::new(),
            show_done: ShowDone::Off,
            epic_types: None,
            done_loaded: false,
        }
    }

    #[must_use]
    pub fn type_ids(&self) -> Vec<String> {
        self.types
            .iter()
            .flatten()
            .map(|kind| kind.id.clone())
            .collect()
    }

    pub fn set_status(&mut self, issue_key: &str, status: &Status) {
        self.open.set_status(issue_key, status);
        self.done.set_status(issue_key, status);
    }

    pub fn set_saved(&mut self, issue_key: &str, patch: &RowPatch) {
        self.open.set_saved(issue_key, patch);
        self.done.set_saved(issue_key, patch);
        rename_epic(&mut self.epics, issue_key, patch);
    }

    #[must_use]
    pub fn listed_unranked(&self, key: &str) -> bool {
        let list = if self.open.keys.contains(key) {
            &self.open
        } else {
            &self.done
        };
        list.listed_unranked(key)
    }
}

#[derive(Debug, Clone)]
pub struct Refresh {
    pub list: IssueList,
    pub statuses: StatusBook,
    pub epics: HashMap<String, String>,
    pub types: Option<Vec<IssueType>>,
    pub created: Vec<IssueRow>,
}

impl Refresh {
    #[must_use]
    pub fn starting(memory: &ProjectMemory) -> Self {
        Self {
            list: IssueList::default(),
            statuses: memory.statuses.clone(),
            epics: memory.epics.clone(),
            types: memory.types.clone(),
            created: Vec::new(),
        }
    }

    pub fn set_saved(&mut self, issue_key: &str, patch: &RowPatch) {
        self.list.set_saved(issue_key, patch);
        for row in &mut self.created {
            if row.key == issue_key {
                patch.write_row(row);
            }
            write_parent(
                row.fields.parent.as_mut(),
                issue_key,
                patch.summary.as_deref(),
                patch.status.as_ref(),
            );
        }
        rename_epic(&mut self.epics, issue_key, patch);
    }

    #[must_use]
    pub fn finish(
        mut self,
    ) -> (
        IssueList,
        StatusBook,
        HashMap<String, String>,
        Option<Vec<IssueType>>,
    ) {
        for row in self.created {
            self.list.keep(row);
        }
        (self.list, self.statuses, self.epics, self.types)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Banner {
    Refresh(String),
    Done(String),
    Page { text: String, resume: PageRequest },
}

#[derive(Debug, Clone)]
pub struct Listing {
    pub open_paging: Paging,
    pub done_paging: Paging,
    pub done_waiting: bool,
    pub refresh: Option<Refresh>,
    pub done_refresh: Option<IssueList>,
    pub banner: Option<Banner>,
}

impl Listing {
    pub fn clear_done_banner(&mut self) {
        if matches!(&self.banner, Some(Banner::Done(_)))
            || matches!(
                &self.banner,
                Some(Banner::Page { resume, .. }) if resume.query.scope == Scope::DoneRecent
            )
        {
            self.banner = None;
        }
    }

    #[must_use]
    pub fn fresh() -> Self {
        Self {
            open_paging: Paging::Fetching,
            done_paging: Paging::Complete,
            done_waiting: false,
            refresh: None,
            done_refresh: None,
            banner: None,
        }
    }

    #[must_use]
    pub fn remembered(memory: &ProjectMemory) -> Self {
        Self {
            open_paging: Paging::resting(memory.open_capped),
            done_paging: Paging::resting(memory.done_capped),
            done_waiting: false,
            refresh: Some(Refresh::starting(memory)),
            done_refresh: None,
            banner: None,
        }
    }

    #[must_use]
    pub fn open_busy(&self) -> bool {
        self.open_paging == Paging::Fetching || self.refresh.is_some()
    }

    #[must_use]
    pub fn done_busy(&self) -> bool {
        self.done_paging == Paging::Fetching || self.done_refresh.is_some()
    }

    #[must_use]
    pub fn is_skeleton(&self, memory: &ProjectMemory) -> bool {
        memory.open.is_empty() && self.open_paging == Paging::Fetching && self.refresh.is_none()
    }
}

#[derive(Debug, Clone)]
pub enum IssuesState {
    Skeleton,
    Failed(String),
    Listing(Box<Listing>),
}

impl IssuesState {
    pub fn set_saved(&mut self, issue_key: &str, patch: &RowPatch) {
        let listing = match self {
            Self::Skeleton | Self::Failed(_) => return,
            Self::Listing(listing) => listing,
        };
        if let Some(refresh) = listing.refresh.as_mut() {
            refresh.set_saved(issue_key, patch);
        }
        if let Some(list) = listing.done_refresh.as_mut() {
            list.set_saved(issue_key, patch);
        }
    }
}

#[derive(Debug, Clone)]
pub struct IssuesLoad {
    pub project: String,
    pub generation: u64,
    pub state: IssuesState,
}

#[cfg(test)]
mod tests {
    use jira_api::{IssueQuery, Scope};

    use super::*;
    use crate::test_rows::{row_with, status};

    fn row(key: &str, summary: &str) -> IssueRow {
        row_with(key, summary, "To Do")
    }

    #[test]
    fn a_sprint_value_keeps_the_open_sprint_ids_and_none_for_a_cleared_one() {
        let held = serde_json::json!([
            {"id": 13, "state": "closed"},
            {"id": 14, "state": "active"},
            {"id": 15, "name": "Sprint 15"}
        ]);

        assert_eq!(RowValue::sprints(&held), RowValue::Sprints(vec![14, 15]));
        assert_eq!(
            RowValue::sprints(&serde_json::Value::Null),
            RowValue::Sprints(Vec::new())
        );
    }

    fn next() -> PageRequest {
        PageRequest {
            query: IssueQuery::new("ACME", &["10001".to_string()], Scope::Open),
            token: Some("t".to_string()),
        }
    }

    fn page(keys: &[String], more: bool) -> IssuesPage {
        IssuesPage {
            rows: keys.iter().map(|key| row(key, key)).collect(),
            next: more.then(next),
        }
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

        assert_eq!(list.append(page(&[], true), 0), Appended::Next(next()));
        assert_eq!(list.rows().len(), 0);
    }

    #[test]
    fn a_full_page_with_a_token_asks_for_the_next() {
        let mut list = IssueList::default();

        assert_eq!(
            list.append(page(&keys(1, 101), true), 0),
            Appended::Next(next())
        );
        assert_eq!(list.rows().len(), 100);
    }

    #[test]
    fn a_page_without_a_token_completes() {
        let mut list = IssueList::default();

        assert_eq!(
            list.append(page(&keys(1, 101), false), 0),
            Appended::Complete
        );
        assert_eq!(list.rows().len(), 100);
    }

    #[test]
    fn exactly_the_cap_with_no_token_completes() {
        let mut list = IssueList::default();

        assert_eq!(
            list.append(page(&keys(1, 1001), false), 0),
            Appended::Complete
        );
        assert_eq!(list.rows().len(), ISSUE_CAP);
    }

    #[test]
    fn exactly_the_cap_with_a_token_is_capped_and_asks_for_nothing() {
        let mut list = IssueList::default();

        assert_eq!(list.append(page(&keys(1, 1001), true), 0), Appended::Capped);
        assert_eq!(list.rows().len(), ISSUE_CAP);
    }

    #[test]
    fn rows_past_the_cap_are_dropped_and_the_list_is_capped() {
        let mut list = IssueList::default();
        let _ = list.append(page(&keys(1, 951), true), 0);

        let outcome = list.append(page(&keys(951, 1051), false), 0);

        assert_eq!(outcome, Appended::Capped);
        assert_eq!(held(&list), keys(1, 1001));
    }

    #[test]
    fn rows_already_taken_by_another_list_count_against_the_cap() {
        let mut list = IssueList::default();

        let outcome = list.append(page(&keys(1, 101), true), 950);

        assert_eq!(outcome, Appended::Capped);
        assert_eq!(held(&list), keys(1, 51));
    }

    #[test]
    fn a_page_of_only_repeats_with_a_token_adds_nothing_and_asks_for_the_next() {
        let mut list = IssueList::default();
        let _ = list.append(page(&keys(1, 4), true), 0);

        let outcome = list.append(page(&keys(1, 4), true), 0);

        assert_eq!(outcome, Appended::Next(next()));
        assert_eq!(held(&list), keys(1, 4));
    }

    #[test]
    fn repeats_of_held_rows_at_the_cap_do_not_cap_a_finished_list() {
        let mut list = IssueList::default();
        let _ = list.append(page(&keys(1, 1001), true), 0);

        assert_eq!(
            list.append(page(&keys(1, 11), false), 0),
            Appended::Complete
        );
        assert_eq!(list.rows().len(), ISSUE_CAP);
    }

    #[test]
    fn a_repeated_key_keeps_its_first_position_and_fields() {
        let mut list = IssueList::default();
        let first = IssuesPage {
            rows: vec![row("ACME-1", "first"), row("ACME-2", "two")],
            next: Some(next()),
        };
        let second = IssuesPage {
            rows: vec![row("ACME-3", "three"), row("ACME-1", "second")],
            next: None,
        };

        let _ = list.append(first, 0);
        let _ = list.append(second, 0);

        assert_eq!(held(&list), ["ACME-1", "ACME-2", "ACME-3"]);
        assert_eq!(list.rows()[0].fields.summary, "first");
    }

    #[test]
    fn a_key_repeated_inside_one_page_keeps_its_first_fields() {
        let mut list = IssueList::default();
        let page = IssuesPage {
            rows: vec![row("ACME-1", "first"), row("ACME-1", "second")],
            next: None,
        };

        let _ = list.append(page, 0);

        assert_eq!(list.rows().len(), 1);
        assert_eq!(list.rows()[0].fields.summary, "first");
    }

    #[test]
    fn a_confirmed_summary_renames_the_cached_epic_in_a_memory_and_its_refresh() {
        let mut memory = ProjectMemory::new(
            StatusBook::default(),
            HashMap::from([("ACME-9".to_owned(), "Old".to_owned())]),
            None,
        );
        let mut refresh = Refresh::starting(&memory);
        let patch = RowPatch {
            summary: Some("New".to_owned()),
            ..RowPatch::default()
        };

        memory.set_saved("ACME-9", &patch);
        refresh.set_saved("ACME-9", &patch);

        for epics in [memory.epics, refresh.epics] {
            assert_eq!(epics.get("ACME-9").map(String::as_str), Some("New"));
        }
    }

    #[test]
    fn memory_set_status_changes_the_open_and_the_done_copy() {
        let mut memory = ProjectMemory::new(StatusBook::default(), HashMap::new(), None);
        let _ = memory.open.append(page(&keys(1, 3), false), 0);
        let _ = memory.done.append(page(&keys(3, 5), false), 0);
        let moved = status("Done");

        memory.set_status("ACME-2", &moved);
        memory.set_status("ACME-4", &moved);

        assert_eq!(memory.open.rows()[1].fields.status.name, "Done");
        assert_eq!(memory.open.rows()[0].fields.status.name, "To Do");
        assert_eq!(memory.done.rows()[1].fields.status.name, "Done");
    }

    #[test]
    fn a_remembered_listing_starts_a_refresh_and_rests_where_the_memory_did() {
        let mut memory = ProjectMemory::new(StatusBook::default(), HashMap::new(), None);
        memory.open_capped = true;

        let listing = Listing::remembered(&memory);

        assert_eq!(listing.open_paging, Paging::Capped);
        assert_eq!(listing.done_paging, Paging::Complete);
        assert!(listing.refresh.is_some());
        assert!(listing.open_busy());
        assert!(!listing.done_busy());
    }
}
