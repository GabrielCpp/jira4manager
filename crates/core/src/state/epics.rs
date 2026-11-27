use std::collections::{HashMap, HashSet};

use jira_api::{IssueRow, Status};

use crate::state::attach::AttachPicker;
use crate::state::groups::{Category, group_id, open_then_done};
use crate::state::issues::{IssueList, RowPatch, ShowDone};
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
    Unavailable,
    Failed,
}

#[derive(Debug, Clone)]
pub struct EpicsMemory {
    pub types: TypeSet,
    pub open: IssueList,
    pub open_capped: bool,
    pub done: IssueList,
    pub done_capped: bool,
    pub done_loaded: bool,
    pub show_done: ShowDone,
    pub progress: HashMap<String, RowProgress>,
    pub collapsed: HashSet<String>,
}

impl EpicsMemory {
    #[must_use]
    pub fn new(types: TypeSet) -> Self {
        Self {
            types,
            open: IssueList::default(),
            open_capped: false,
            done: IssueList::default(),
            done_capped: false,
            done_loaded: false,
            show_done: ShowDone::Off,
            progress: HashMap::new(),
            collapsed: HashSet::new(),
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
        self.open.insert_created(row);
    }

    pub fn set_saved(&mut self, key: &str, patch: &RowPatch) {
        self.open.set_saved(key, patch);
        self.done.set_saved(key, patch);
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
        self.open.remove(&row.key);
        self.done.remove(&row.key);
        let list = if Category::of(&row.fields.status) == Category::Done {
            &mut self.done
        } else {
            &mut self.open
        };
        list.insert_created(row);
    }

    #[must_use]
    pub fn lists(&self, key: &str) -> bool {
        self.open
            .rows()
            .iter()
            .chain(self.done_rows())
            .any(|row| row.key == key)
    }

    #[must_use]
    pub fn held_row(&self, key: &str) -> Option<&IssueRow> {
        self.open
            .rows()
            .iter()
            .chain(self.done.rows())
            .find(|row| row.key == key)
    }

    #[must_use]
    pub fn done_rows(&self) -> &[IssueRow] {
        if self.show_done == ShowDone::Off {
            &[]
        } else {
            self.done.rows()
        }
    }

    #[must_use]
    pub fn listed_keys(&self) -> Vec<String> {
        open_then_done(self.open.rows(), self.done_rows())
            .map(|(row, _)| row.key.clone())
            .collect()
    }

    #[must_use]
    pub fn progress_of(&self, key: &str) -> RowProgress {
        match self.progress.get(key) {
            Some(RowProgress::Counted(counted)) if counted.past_cap() => RowProgress::Unavailable,
            Some(held) => *held,
            None => RowProgress::Loading,
        }
    }

    #[must_use]
    pub fn capped(&self) -> bool {
        self.open_capped || (self.show_done != ShowDone::Off && self.done_capped)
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

    pub fn forget_unfinished_progress(&mut self) {
        self.progress
            .retain(|_, held| matches!(held, RowProgress::Counted(_) | RowProgress::Unavailable));
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DoneRead {
    Idle,
    Loading,
    Failed(String),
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
    pub done: DoneRead,
    pub running: HashMap<u64, ProgressQuery>,
    pub failed: Vec<Vec<String>>,
    pub failure: Option<String>,
    pub next_serial: u64,
    pub awaited_done: u64,
    pub done_asked: u64,
    pub owes_open: bool,
}

impl Activity {
    #[must_use]
    pub fn reading() -> Self {
        Self {
            refreshing: true,
            failed_since_start: false,
            done: DoneRead::Idle,
            running: HashMap::new(),
            failed: Vec::new(),
            failure: None,
            next_serial: 0,
            awaited_done: 0,
            done_asked: 0,
            owes_open: false,
        }
    }

    #[must_use]
    pub fn busy(&self) -> bool {
        self.refreshing || self.done == DoneRead::Loading || !self.running.is_empty()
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

    pub fn start_done_read(&mut self, asked: u64) -> u64 {
        self.done_asked = asked;
        self.awaited_done = self.take_serial();
        self.awaited_done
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
    Failed(String),
    Shown(Activity),
}

#[derive(Debug, Clone)]
pub struct EpicsLoad {
    pub project: String,
    pub generation: u64,
    pub state: EpicsState,
}

#[derive(Debug, Clone)]
pub enum Children {
    Loading,
    Failed(String),
    Listed { list: IssueList, capped: bool },
}

#[derive(Debug, Clone)]
pub struct EpicPane {
    pub key: String,
    pub generation: u64,
    pub asked: u64,
    pub children: Children,
    pub rereading: bool,
    pub held: Vec<IssueRow>,
    pub picker: Option<AttachPicker>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_model::IssuesPage;
    use crate::test_rows::{row_with, status};
    use jira_api::StatusCategory;

    fn listed(keys: &[&str]) -> IssueList {
        let mut list = IssueList::default();
        let _ = list.append(
            IssuesPage {
                rows: keys.iter().map(|key| row_with(key, key, "To Do")).collect(),
                next: None,
            },
            0,
        );
        list
    }

    fn memory() -> EpicsMemory {
        let mut memory = EpicsMemory::new(TypeSet::Found(vec!["1".to_string()]));
        memory.open = listed(&["A-1", "A-2"]);
        memory.done = listed(&["A-2", "A-3"]);
        memory
    }

    fn keys(names: &[&str]) -> Vec<String> {
        names.iter().map(ToString::to_string).collect()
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
        let open_keys = |memory: &EpicsMemory| -> Vec<String> {
            memory
                .open
                .rows()
                .iter()
                .map(|row| row.key.clone())
                .collect()
        };
        let done_keys = |memory: &EpicsMemory| -> Vec<String> {
            memory
                .done
                .rows()
                .iter()
                .map(|row| row.key.clone())
                .collect()
        };

        let moved = |name: &str, category: &str, updated: &str| RowPatch {
            status: Some(Status {
                status_category: Some(StatusCategory {
                    key: category.to_string(),
                }),
                ..status(name)
            }),
            updated: Some(updated.to_string()),
            ..RowPatch::default()
        };

        memory.set_saved("A-1", &moved("Done", "done", "later"));

        assert_eq!(open_keys(&memory), keys(&["A-2"]));
        assert_eq!(done_keys(&memory), keys(&["A-2", "A-3", "A-1"]));
        assert_eq!(memory.held_row("A-1").unwrap().fields.updated, "later");
        memory.set_saved("A-1", &moved("To Do", "new", "last"));
        assert_eq!(open_keys(&memory), keys(&["A-2", "A-1"]));
        assert_eq!(done_keys(&memory), keys(&["A-2", "A-3"]));
    }

    #[test]
    fn the_cap_counts_the_done_list_only_while_it_is_shown() {
        let mut memory = memory();
        memory.done_capped = true;

        assert!(!memory.capped());
        memory.show_done = ShowDone::On;
        assert!(memory.capped());
        memory.show_done = ShowDone::Off;
        memory.open_capped = true;
        assert!(memory.capped());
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
    fn a_new_read_forgets_unfinished_progress_and_keeps_results() {
        let mut memory = memory();
        memory
            .progress
            .insert("A-1".to_string(), RowProgress::Unavailable);
        memory
            .progress
            .insert("A-2".to_string(), RowProgress::Loading);
        memory
            .progress
            .insert("A-3".to_string(), RowProgress::Failed);

        memory.forget_unfinished_progress();

        assert_eq!(
            memory.progress.keys().collect::<Vec<_>>(),
            [&"A-1".to_string()]
        );
    }
}
