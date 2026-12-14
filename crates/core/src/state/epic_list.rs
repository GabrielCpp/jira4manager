use std::collections::{HashMap, HashSet};

use jira_api::{IssueQuery, IssueRow, Status};

use crate::state::attach::AttachPicker;
use crate::state::groups::{Category, ListKind, group_id, open_then_done};
use crate::state::issue_list::{IssueList, RowPatch, ShowDone};
use crate::state::kept_list::KeptList;
use crate::state::paged_list::{Departure, PagedList};
use crate::state::progress::Tally;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeSet {
    Found(Vec<String>),
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowProgress {
    Loading,
    Counted(Tally),
    CutOff(Tally),
    Failed,
}

pub type EpicList = KeptList<IssueQuery>;

#[derive(Debug, Clone)]
pub struct EpicsMemory {
    pub types: TypeSet,
    kept: [Option<EpicList>; 2],
    parked: IssueList,
    pub owed: HashSet<String>,
    pub show_done: ShowDone,
    pub progress: HashMap<String, RowProgress>,
    pub collapsed: HashSet<String>,
}

impl EpicsMemory {
    #[must_use]
    pub fn new(types: TypeSet) -> Self {
        Self {
            types,
            kept: [None, None],
            parked: IssueList::default(),
            owed: HashSet::new(),
            show_done: ShowDone::Off,
            progress: HashMap::new(),
            collapsed: HashSet::new(),
        }
    }

    #[must_use]
    pub fn kept(&self, kind: ListKind) -> Option<&EpicList> {
        self.kept[kind.index()].as_ref()
    }

    pub fn kept_mut(&mut self, kind: ListKind) -> Option<&mut EpicList> {
        self.kept[kind.index()].as_mut()
    }

    pub fn slot(&mut self, kind: ListKind) -> &mut Option<EpicList> {
        &mut self.kept[kind.index()]
    }

    #[must_use]
    pub fn shown(&self, kind: ListKind) -> Option<&PagedList<IssueQuery>> {
        self.kept(kind).map(|kept| &kept.shown)
    }

    #[must_use]
    pub fn rows(&self, kind: ListKind) -> &[IssueRow] {
        self.shown(kind).map_or(&[], |list| list.rows.rows())
    }

    #[must_use]
    pub fn done_visible(&self) -> bool {
        self.show_done == ShowDone::On
    }

    #[must_use]
    pub fn done_rows(&self) -> &[IssueRow] {
        if self.done_visible() {
            self.rows(ListKind::Done)
        } else {
            &[]
        }
    }

    #[must_use]
    pub fn visible_kinds(&self) -> Vec<ListKind> {
        ListKind::ALL
            .into_iter()
            .filter(|kind| *kind == ListKind::Open || self.done_visible())
            .filter(|kind| self.kept(*kind).is_some())
            .collect()
    }

    fn lists_mut(&mut self) -> impl Iterator<Item = &mut IssueList> {
        self.kept
            .iter_mut()
            .flatten()
            .flat_map(KeptList::lists_mut)
            .map(|list| &mut list.rows)
            .chain(std::iter::once(&mut self.parked))
    }

    pub fn park_for_done(&mut self) {
        let parked: Vec<IssueRow> = self.parked.rows().to_vec();
        self.parked = IssueList::default();
        if let Some(kept) = self.kept_mut(ListKind::Done) {
            for row in parked {
                kept.append_local(&row, None);
            }
        }
    }

    pub fn insert_created(&mut self, row: IssueRow) {
        if self.types == TypeSet::None {
            return;
        }
        let status = &row.fields.status;
        self.collapsed
            .remove(&group_id(Category::of(status), &status.name));
        if !matches!(self.progress.get(&row.key), Some(RowProgress::Counted(_))) {
            self.progress
                .insert(row.key.clone(), RowProgress::Counted(Tally::default()));
        }
        let taken = self
            .kept_mut(ListKind::Open)
            .is_some_and(|kept| kept.append_local(&row, None));
        if !taken {
            self.parked.keep(row);
        }
    }

    pub fn set_saved(&mut self, key: &str, patch: &RowPatch) {
        for list in self.lists_mut() {
            list.set_saved(key, patch);
        }
        if let Some(status) = &patch.status {
            self.settle_status(key, status);
        }
    }

    fn settle_status(&mut self, key: &str, status: &Status) {
        if let Some(mut row) = self.held_row(key).cloned() {
            row.fields.status = status.clone();
            self.place(row);
        }
    }

    pub fn place(&mut self, row: IssueRow) {
        let target = ListKind::of(Category::of(&row.fields.status));
        let other = match target {
            ListKind::Open => ListKind::Done,
            ListKind::Done => ListKind::Open,
        };
        let departure = Departure::new(&row.fields.status, None);
        if let Some(kept) = self.kept_mut(other) {
            kept.drop_local(&row.key, &departure);
        }
        self.parked.remove(&row.key);
        match self.kept_mut(target) {
            Some(kept) => {
                kept.returned(&row.key);
                for list in kept.lists_mut() {
                    list.rows.remove(&row.key);
                }
                if !kept.append_local(&row, None) {
                    self.parked.keep(row);
                }
            }
            None => {
                self.parked.keep(row);
            }
        }
    }

    #[must_use]
    pub fn lists(&self, key: &str) -> bool {
        self.rows(ListKind::Open)
            .iter()
            .chain(self.done_rows())
            .any(|row| row.key == key)
    }

    #[must_use]
    pub fn held_row(&self, key: &str) -> Option<&IssueRow> {
        self.rows(ListKind::Open)
            .iter()
            .chain(self.rows(ListKind::Done))
            .chain(self.parked.rows())
            .find(|row| row.key == key)
    }

    #[must_use]
    pub fn listed_keys(&self) -> Vec<String> {
        open_then_done(self.rows(ListKind::Open), self.done_rows())
            .map(|(row, _)| row.key.clone())
            .collect()
    }

    #[must_use]
    pub fn progress_of(&self, key: &str) -> RowProgress {
        self.progress
            .get(key)
            .copied()
            .unwrap_or(RowProgress::Loading)
    }

    pub fn start_progress(&mut self, keys: &[String]) {
        for key in keys {
            if matches!(self.progress.get(key), Some(RowProgress::Failed)) {
                self.progress.remove(key);
            }
        }
    }

    pub fn count_progress(&mut self, counted: HashMap<String, Tally>) {
        for (key, tally) in counted {
            self.progress.insert(key, RowProgress::Counted(tally));
        }
    }

    pub fn cut_progress(&mut self, key: String, tally: Tally) {
        self.progress.insert(key, RowProgress::CutOff(tally));
    }

    #[must_use]
    pub fn fail_progress(&mut self, keys: &[String]) -> bool {
        let mut shown = false;
        for key in keys {
            let held = self
                .progress
                .entry(key.clone())
                .or_insert(RowProgress::Loading);
            if matches!(held, RowProgress::Loading | RowProgress::Failed) {
                *held = RowProgress::Failed;
                shown = true;
            }
        }
        shown
    }

    pub fn owe_progress(&mut self) {
        self.progress
            .retain(|_, held| matches!(held, RowProgress::Counted(_) | RowProgress::CutOff(_)));
        self.owed.extend(self.progress.keys().cloned());
    }

    pub fn take_owed(&mut self, key: &str) -> bool {
        self.owed.remove(key)
    }
}

#[derive(Debug, Clone)]
pub struct ProgressQuery {
    pub keys: Vec<String>,
    pub asked_alone: bool,
    pub asked: u64,
}

#[derive(Debug, Clone)]
pub struct Activity {
    pub refreshing: bool,
    pub failed_since_start: bool,
    pub running: HashMap<u64, ProgressQuery>,
    pub failed: Vec<Vec<String>>,
    pub failure: Option<String>,
    pub next_serial: u64,
}

impl Activity {
    #[must_use]
    pub fn reading() -> Self {
        Self {
            refreshing: true,
            failed_since_start: false,
            running: HashMap::new(),
            failed: Vec::new(),
            failure: None,
            next_serial: 0,
        }
    }

    #[must_use]
    pub fn busy(&self) -> bool {
        self.refreshing || !self.running.is_empty()
    }

    pub fn start_query(&mut self, keys: Vec<String>, asked: u64) -> u64 {
        let serial = self.take_serial();
        let query = ProgressQuery {
            asked_alone: keys.len() == 1,
            keys,
            asked,
        };
        self.running.insert(serial, query);
        serial
    }

    fn take_serial(&mut self) -> u64 {
        self.next_serial += 1;
        self.next_serial
    }

    pub fn forget_count(&mut self, key: &str) {
        for query in self.running.values_mut() {
            query.keys.retain(|held| held != key);
        }
    }

    #[must_use]
    pub fn counting(&self, key: &str) -> bool {
        self.running
            .values()
            .any(|query| query.keys.iter().any(|held| held == key))
    }
}

#[derive(Debug, Clone)]
pub enum EpicsState {
    FirstLoad,
    Failed,
    Shown(Activity),
}

#[derive(Debug, Clone)]
pub struct EpicsLoad {
    pub project: String,
    pub generation: u64,
    pub state: EpicsState,
}

#[derive(Debug, Clone)]
pub struct EpicPane {
    pub key: String,
    pub children: EpicList,
    pub picker: Option<AttachPicker>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_rows::{row_with, status};
    use jira_api::{PortScope, StatusCategory};

    fn listed(keys: &[&str], scope: PortScope) -> EpicList {
        let rows = keys.iter().map(|key| row_with(key, key, "To Do")).collect();
        let (mut kept, _) = EpicList::started(IssueQuery::new("A", &[], scope), 1);
        kept.shown.on_page(None, Ok((rows, None)));
        kept
    }

    fn memory() -> EpicsMemory {
        let mut memory = EpicsMemory::new(TypeSet::Found(vec!["1".to_string()]));
        memory.kept[0] = Some(listed(&["A-1", "A-2"], PortScope::OpenEpicRows));
        memory.kept[1] = Some(listed(&["A-2", "A-3"], PortScope::DoneEpicRows));
        memory
    }

    fn keys(names: &[&str]) -> Vec<String> {
        names.iter().map(ToString::to_string).collect()
    }

    fn held(memory: &EpicsMemory, kind: ListKind) -> Vec<String> {
        memory
            .rows(kind)
            .iter()
            .map(|row| row.key.clone())
            .collect()
    }

    fn moved(name: &str, category: &str, updated: &str) -> RowPatch {
        RowPatch {
            status: Some(Status {
                status_category: Some(StatusCategory {
                    key: category.to_string(),
                }),
                ..status(name)
            }),
            updated: Some(updated.to_string()),
            ..RowPatch::default()
        }
    }

    #[test]
    fn done_epics_are_listed_once_and_only_while_show_done_is_on() {
        let mut memory = memory();

        assert_eq!(memory.listed_keys(), keys(&["A-1", "A-2"]));
        memory.show_done = ShowDone::On;
        assert_eq!(memory.listed_keys(), keys(&["A-1", "A-2", "A-3"]));
        memory.show_done = ShowDone::Off;
        assert_eq!(memory.listed_keys(), keys(&["A-1", "A-2"]));
    }

    #[test]
    fn a_confirmed_edit_writes_the_row_in_whichever_list_holds_it() {
        let mut memory = memory();
        let patch = RowPatch {
            summary: Some("Intake revamp".to_string()),
            updated: Some("2026-11-27T10:00:00.000+0000".to_string()),
            ..RowPatch::default()
        };

        memory.set_saved("A-3", &patch);
        memory.set_saved("A-1", &patch);

        for key in ["A-1", "A-3"] {
            let row = memory.held_row(key).unwrap();
            assert_eq!(row.fields.summary, "Intake revamp", "{key}");
            assert_eq!(row.fields.updated, "2026-11-27T10:00:00.000+0000");
        }
        assert_eq!(memory.held_row("A-2").unwrap().fields.summary, "A-2");
    }

    #[test]
    fn a_settled_status_moves_the_row_between_the_lists_by_its_category() {
        let mut memory = memory();

        memory.set_saved("A-1", &moved("Done", "done", "later"));

        assert_eq!(held(&memory, ListKind::Open), keys(&["A-2"]));
        assert_eq!(held(&memory, ListKind::Done), keys(&["A-2", "A-3", "A-1"]));
        assert_eq!(memory.held_row("A-1").unwrap().fields.updated, "later");
        memory.set_saved("A-1", &moved("To Do", "new", "last"));
        assert_eq!(held(&memory, ListKind::Open), keys(&["A-2", "A-1"]));
        assert_eq!(held(&memory, ListKind::Done), keys(&["A-2", "A-3"]));
    }

    #[test]
    fn a_row_moved_to_done_while_no_done_list_exists_is_parked_and_joins_it_later() {
        let mut memory = memory();
        memory.kept[1] = None;

        memory.set_saved("A-1", &moved("Done", "done", "later"));

        assert_eq!(held(&memory, ListKind::Open), keys(&["A-2"]));
        assert!(memory.held_row("A-1").is_some());
        assert!(!memory.lists("A-1"));
        memory.kept[1] = Some(listed(&["A-3"], PortScope::DoneEpicRows));
        memory.show_done = ShowDone::On;
        memory.park_for_done();
        assert_eq!(held(&memory, ListKind::Done), keys(&["A-3", "A-1"]));
        assert!(memory.lists("A-1"));
    }

    #[test]
    fn a_page_that_still_lists_a_moved_row_in_its_old_list_does_not_bring_it_back() {
        let mut memory = EpicsMemory::new(TypeSet::Found(vec!["1".to_string()]));
        let (kept, _) = EpicList::started(IssueQuery::new("A", &[], PortScope::OpenEpicRows), 1);
        memory.kept[0] = Some(kept);
        memory.kept[0].as_mut().unwrap().shown.on_page(
            None,
            Ok((vec![row_with("A-1", "A-1", "To Do")], Some("t1".into()))),
        );

        memory.set_saved("A-1", &moved("Done", "done", "later"));
        memory.kept[0].as_mut().unwrap().shown.on_page(
            Some("t1"),
            Ok((vec![row_with("A-1", "A-1", "To Do")], None)),
        );

        assert_eq!(held(&memory, ListKind::Open), Vec::<String>::new());
    }

    #[test]
    fn a_failed_query_marks_the_rows_with_no_count_and_keeps_the_others() {
        let mut memory = memory();
        memory.count_progress(HashMap::from([("A-1".to_string(), Tally::default())]));

        let shown = memory.fail_progress(&keys(&["A-1", "A-2"]));

        assert!(shown);
        assert_eq!(
            memory.progress_of("A-1"),
            RowProgress::Counted(Tally::default())
        );
        assert_eq!(memory.progress_of("A-2"), RowProgress::Failed);
        assert!(!memory.fail_progress(&keys(&["A-1"])));
    }

    #[test]
    fn asking_again_returns_a_failed_row_to_its_loading_mark() {
        let mut memory = memory();
        let _ = memory.fail_progress(&keys(&["A-1"]));

        memory.start_progress(&keys(&["A-1"]));

        assert_eq!(memory.progress_of("A-1"), RowProgress::Loading);
    }

    #[test]
    fn a_new_read_owes_its_counts_and_forgets_unfinished_progress() {
        let mut memory = memory();
        let tally = Tally {
            done: 1,
            in_progress: 0,
            total: 3,
        };
        memory.count_progress(HashMap::from([("A-1".to_string(), tally)]));
        memory.cut_progress("A-2".to_string(), tally);
        memory
            .progress
            .insert("A-3".to_string(), RowProgress::Loading);
        memory
            .progress
            .insert("A-4".to_string(), RowProgress::Failed);

        memory.owe_progress();

        let mut kept: Vec<&String> = memory.progress.keys().collect();
        kept.sort();
        assert_eq!(kept, [&"A-1".to_string(), &"A-2".to_string()]);
        assert_eq!(memory.progress_of("A-2"), RowProgress::CutOff(tally));
        assert!(memory.take_owed("A-1"));
        assert!(!memory.take_owed("A-1"));
        assert!(memory.take_owed("A-2"));
    }
}
