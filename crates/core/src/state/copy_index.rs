use std::collections::{BTreeMap, HashMap};

use crate::state::copy_file::IndexLine;
use crate::state::navigation::project_of;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankedList {
    pub project: String,
    pub type_ids: Vec<String>,
    pub keys: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    key: String,
    title: String,
    first: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyIndex {
    entries: Vec<Entry>,
    type_ids: BTreeMap<String, Vec<String>>,
    version: u64,
    ranks: Option<(u64, Vec<String>)>,
    reading: Option<u64>,
    due: bool,
    settled: Option<Vec<IndexLine>>,
    turned_on: bool,
}

impl CopyIndex {
    #[must_use]
    pub fn new(turned_on: bool) -> Self {
        Self {
            entries: Vec::new(),
            type_ids: BTreeMap::new(),
            version: 0,
            ranks: None,
            reading: None,
            due: turned_on,
            settled: None,
            turned_on,
        }
    }

    pub fn learn_types(&mut self, project: &str, ids: &[String]) {
        let held = self.type_ids.entry(project.to_owned()).or_default();
        for id in ids {
            if !held.contains(id) {
                held.push(id.clone());
            }
        }
    }

    pub fn retitle(&mut self, key: &str, title: &str) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.key == key)
            && entry.title != title
        {
            title.clone_into(&mut entry.title);
            self.due = true;
        }
    }

    pub fn note_epic(&mut self, key: &str, title: &str, from_epics_view: bool) {
        self.retitle(key, title);
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.key == key) {
            if from_epics_view && !entry.first {
                entry.first = true;
                self.version += 1;
                self.due = true;
            }
        } else {
            self.entries.push(Entry {
                key: key.to_owned(),
                title: title.to_owned(),
                first: from_epics_view,
            });
            self.version += 1;
            self.due = true;
        }
    }

    pub fn forget(&mut self, key: &str) {
        self.entries.retain(|entry| entry.key != key);
    }

    pub fn epics_view_answered(&mut self) {
        self.version += 1;
        self.due = true;
    }

    pub fn owe(&mut self) {
        self.due = true;
    }

    #[must_use]
    pub fn is_first_write(&self) -> bool {
        self.settled.is_none()
    }

    pub fn ranking(&mut self) -> Option<Vec<RankedList>> {
        if self.entries.len() < 2 || self.reading.is_some() || self.has_current_ranks() {
            return None;
        }
        let mut lists: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for entry in &self.entries {
            if let Some(project) = project_of(&entry.key)
                && self.type_ids.contains_key(project)
            {
                lists.entry(project).or_default().push(entry.key.clone());
            }
        }
        let lists: Vec<RankedList> = lists
            .into_iter()
            .filter(|(_, keys)| keys.len() > 1)
            .map(|(project, keys)| RankedList {
                project: project.to_owned(),
                type_ids: self.type_ids.get(project).cloned().unwrap_or_default(),
                keys,
            })
            .collect();
        if lists.is_empty() {
            self.ranks = Some((self.version, Vec::new()));
            return None;
        }
        self.reading = Some(self.version);
        Some(lists)
    }

    pub fn ranked(&mut self, ranks: Option<Vec<String>>) -> bool {
        let Some(asked) = self.reading.take() else {
            return false;
        };
        let failed = ranks.is_none();
        let ranks = ranks.unwrap_or_else(|| self.ranks.take().map_or_else(Vec::new, |held| held.1));
        self.ranks = Some((asked, ranks));
        failed && self.turned_on && self.settled.is_none()
    }

    fn has_current_ranks(&self) -> bool {
        matches!(&self.ranks, Some((version, _)) if *version == self.version)
    }

    #[must_use]
    pub fn ready(&self) -> bool {
        self.entries.len() < 2 || self.has_current_ranks()
    }

    #[must_use]
    pub fn lines(&self) -> Vec<IndexLine> {
        let position: HashMap<&str, usize> = self
            .ranks
            .iter()
            .flat_map(|(_, keys)| keys.iter())
            .enumerate()
            .map(|(at, key)| (key.as_str(), at))
            .collect();
        let mut lines = Vec::new();
        for first in [true, false] {
            let mut group: Vec<&Entry> = self
                .entries
                .iter()
                .filter(|entry| entry.first == first)
                .collect();
            group.sort_by_key(|entry| {
                position
                    .get(entry.key.as_str())
                    .copied()
                    .unwrap_or(usize::MAX)
            });
            lines.extend(group.into_iter().map(|entry| IndexLine {
                key: entry.key.clone(),
                title: entry.title.clone(),
            }));
        }
        lines
    }

    pub fn next_write(&mut self) -> Option<Vec<IndexLine>> {
        if !self.due || !self.ready() {
            return None;
        }
        let lines = self.lines();
        if self.settled.as_ref() == Some(&lines) {
            self.due = false;
            return None;
        }
        Some(lines)
    }

    pub fn settle(&mut self, lines: Vec<IndexLine>) {
        self.settled = Some(lines);
        self.due = false;
    }

    #[must_use]
    pub fn is_due(&self) -> bool {
        self.due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(lines: &[IndexLine]) -> Vec<&str> {
        lines.iter().map(|line| line.key.as_str()).collect()
    }

    fn typed() -> CopyIndex {
        let mut index = CopyIndex::new(true);
        index.learn_types("CASE", &["10000".to_owned()]);
        index
    }

    #[test]
    fn an_index_waits_for_the_ranks_and_keeps_unranked_keys_last() {
        let mut index = typed();
        for key in ["CASE-1", "CASE-2", "CASE-3"] {
            index.note_epic(key, key, true);
        }
        assert!(!index.ready());

        let lists = index.ranking().unwrap();
        assert_eq!(lists.len(), 1);
        assert_eq!(lists[0].keys, ["CASE-1", "CASE-2", "CASE-3"]);
        assert_eq!(index.ranking(), None);
        assert!(!index.ranked(Some(vec!["CASE-3".to_owned(), "CASE-2".to_owned()])));

        assert!(index.ready());
        assert_eq!(keys(&index.lines()), ["CASE-3", "CASE-2", "CASE-1"]);
    }

    #[test]
    fn the_epics_views_epics_come_before_the_others_each_in_rank_order() {
        let mut index = typed();
        index.note_epic("CASE-1", "One", false);
        index.note_epic("CASE-2", "Two", true);
        index.note_epic("CASE-3", "Three", true);
        index.note_epic("CASE-4", "Four", false);
        index.ranking().unwrap();
        index.ranked(Some(
            ["CASE-4", "CASE-3", "CASE-2", "CASE-1"]
                .map(str::to_owned)
                .into(),
        ));

        assert_eq!(
            keys(&index.lines()),
            ["CASE-3", "CASE-2", "CASE-4", "CASE-1"]
        );

        index.note_epic("CASE-4", "Four", true);
        assert_eq!(
            keys(&index.lines()),
            ["CASE-4", "CASE-3", "CASE-2", "CASE-1"]
        );
    }

    #[test]
    fn fewer_than_two_epics_need_no_rank_read() {
        let mut index = typed();
        assert!(index.ready());
        index.note_epic("CASE-1", "One", true);

        assert!(index.ready());
        assert_eq!(index.ranking(), None);
    }

    #[test]
    fn an_epic_that_joins_during_a_read_asks_for_a_second_read() {
        let mut index = typed();
        index.note_epic("CASE-1", "One", true);
        index.note_epic("CASE-2", "Two", true);
        index.ranking().unwrap();
        index.note_epic("CASE-3", "Three", true);

        assert_eq!(index.ranking(), None);
        index.ranked(Some(["CASE-2", "CASE-1"].map(str::to_owned).into()));
        assert!(!index.ready());
        let again = index.ranking().unwrap();
        assert_eq!(again[0].keys, ["CASE-1", "CASE-2", "CASE-3"]);
        index.ranked(Some(
            ["CASE-3", "CASE-2", "CASE-1"].map(str::to_owned).into(),
        ));

        assert!(index.ready());
        assert_eq!(keys(&index.lines()), ["CASE-3", "CASE-2", "CASE-1"]);
    }

    #[test]
    fn a_failed_read_leaves_the_epics_unranked_and_toasts_only_the_first_index() {
        let mut index = typed();
        index.note_epic("CASE-2", "Two", true);
        index.note_epic("CASE-1", "One", true);
        index.ranking().unwrap();

        assert!(index.ranked(None));
        assert!(index.ready());
        assert_eq!(keys(&index.lines()), ["CASE-2", "CASE-1"]);

        index.settle(index.lines());
        index.note_epic("CASE-3", "Three", true);
        index.ranking().unwrap();
        assert!(!index.ranked(None));
    }

    #[test]
    fn a_project_with_no_type_is_not_read_and_its_epics_are_unranked() {
        let mut index = CopyIndex::new(true);
        index.note_epic("CASE-2", "Two", true);
        index.note_epic("CASE-1", "One", true);

        assert_eq!(index.ranking(), None);
        assert!(index.ready());
        assert_eq!(keys(&index.lines()), ["CASE-2", "CASE-1"]);
    }

    #[test]
    fn a_settled_index_is_sent_again_only_when_its_lines_differ() {
        let mut index = CopyIndex::new(true);
        assert_eq!(index.next_write(), Some(Vec::new()));
        index.settle(Vec::new());
        assert!(!index.is_due());

        index.owe();
        assert_eq!(index.next_write(), None);
        assert!(!index.is_due());

        index.note_epic("CASE-1", "One", true);
        let lines = index.next_write().unwrap();
        assert_eq!(keys(&lines), ["CASE-1"]);
        index.settle(lines);
        index.note_epic("CASE-1", "One again", false);
        assert!(index.is_due());
        assert_eq!(index.next_write().unwrap()[0].title, "One again");
    }

    #[test]
    fn an_index_that_a_launch_has_not_written_is_not_due_until_asked() {
        let mut index = CopyIndex::new(false);

        assert!(!index.is_due());
        assert!(index.is_first_write());
        assert_eq!(index.next_write(), None);
        index.owe();
        assert_eq!(index.next_write(), Some(Vec::new()));
    }

    #[test]
    fn a_failed_rank_read_keeps_the_order_already_read() {
        let mut index = typed();
        index.note_epic("CASE-1", "One", true);
        index.note_epic("CASE-2", "Two", true);
        index.ranking().unwrap();
        index.ranked(Some(vec!["CASE-2".to_owned(), "CASE-1".to_owned()]));
        let lines = index.next_write().unwrap();
        index.settle(lines);

        index.epics_view_answered();
        index.ranking().unwrap();

        assert!(!index.ranked(None));
        assert_eq!(keys(&index.lines()), ["CASE-2", "CASE-1"]);
        assert_eq!(index.next_write(), None);
    }
}
