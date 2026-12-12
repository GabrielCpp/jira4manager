use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};

use jira_api::{IssueRow, Status};

use crate::state::groups::Category;
use crate::state::issue_list::ISSUE_CAP;
use crate::state::value_filters::key_order;

pub const PROGRESS_BATCH: usize = 100;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tally {
    pub done: usize,
    pub in_progress: usize,
    pub total: usize,
}

impl Tally {
    pub(crate) fn past_cap(self) -> bool {
        self.total > ISSUE_CAP
    }

    pub(crate) fn agree_with(&mut self, section: Self) {
        if !self.past_cap() {
            *self = section;
        }
    }

    pub(crate) fn add(&mut self, status: &Status) {
        self.total += 1;
        match Category::of(status) {
            Category::Done => self.done += 1,
            Category::InProgress => self.in_progress += 1,
            Category::ToDo | Category::Unknown => {}
        }
    }

    pub(crate) fn remove(&mut self, status: &Status) {
        self.total = self.total.saturating_sub(1);
        match Category::of(status) {
            Category::Done => self.done = self.done.saturating_sub(1),
            Category::InProgress => self.in_progress = self.in_progress.saturating_sub(1),
            Category::ToDo | Category::Unknown => {}
        }
    }
}

#[must_use]
pub fn tally_of(rows: &[IssueRow]) -> Tally {
    rows.iter().fold(Tally::default(), |mut counted, row| {
        counted.add(&row.fields.status);
        counted
    })
}

#[must_use]
pub fn tally(rows: &[IssueRow], keys: &[String]) -> HashMap<String, Tally> {
    let mut counted: HashMap<String, Tally> = keys
        .iter()
        .map(|key| (key.clone(), Tally::default()))
        .collect();
    let mut seen = HashSet::new();
    for row in rows {
        if !seen.insert(row.key.as_str()) {
            continue;
        }
        let Some(own) = row
            .fields
            .parent
            .as_ref()
            .and_then(|parent| counted.get_mut(&parent.key))
        else {
            continue;
        };
        own.add(&row.fields.status);
    }
    counted
}

#[must_use]
pub fn batches(keys: &[String]) -> Vec<Vec<String>> {
    keys.chunks(PROGRESS_BATCH)
        .map(<[String]>::to_vec)
        .collect()
}

pub fn order_children<R: Borrow<IssueRow>>(rows: &mut [R]) {
    rows.sort_by(|a, b| {
        let (a, b) = (a.borrow(), b.borrow());
        Category::of(&a.fields.status)
            .cmp(&Category::of(&b.fields.status))
            .then_with(|| key_order(&a.key, &b.key))
    });
}

#[cfg(test)]
mod tests {
    use jira_api::{ParentRef, StatusCategory};

    use super::*;
    use crate::test_rows::row_with;

    fn child(key: &str, parent: &str, category: Option<&str>) -> IssueRow {
        let mut row = row_with(key, key, "Any");
        row.fields.status.status_category = category.map(|key| StatusCategory {
            key: key.to_string(),
        });
        row.fields.parent = Some(ParentRef {
            key: parent.to_string(),
            fields: None,
        });
        row
    }

    fn keys(names: &[&str]) -> Vec<String> {
        names.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_tally_counts_done_and_in_progress_and_every_child_in_the_total() {
        let rows = vec![
            child("A-3", "A-1", Some("done")),
            child("A-4", "A-1", Some("indeterminate")),
            child("A-5", "A-1", Some("new")),
            child("A-6", "A-1", None),
            child("A-7", "A-1", Some("mystery")),
            child("A-8", "A-2", Some("done")),
            child("A-9", "A-99", Some("done")),
        ];

        let counted = tally(&rows, &keys(&["A-1", "A-2", "A-10"]));

        assert_eq!(
            counted["A-1"],
            Tally {
                done: 1,
                in_progress: 1,
                total: 5
            }
        );
        assert_eq!(
            counted["A-2"],
            Tally {
                done: 1,
                in_progress: 0,
                total: 1
            }
        );
        assert_eq!(counted["A-10"], Tally::default());
        assert_eq!(counted.len(), 3);
    }

    #[test]
    fn removing_a_child_takes_back_what_adding_it_counted() {
        let mut counted = Tally::default();
        let statuses: Vec<Status> = [Some("done"), Some("indeterminate"), Some("new"), None]
            .iter()
            .map(|category| child("A-3", "A-1", *category).fields.status)
            .collect();
        for status in &statuses {
            counted.add(status);
        }

        counted.remove(&statuses[0]);

        assert_eq!(
            counted,
            Tally {
                done: 0,
                in_progress: 1,
                total: 3
            }
        );
        for status in &statuses[1..] {
            counted.remove(status);
        }
        counted.remove(&statuses[1]);
        assert_eq!(counted, Tally::default());
    }

    #[test]
    fn a_child_read_twice_counts_once() {
        let rows = vec![
            child("A-3", "A-1", Some("done")),
            child("A-3", "A-1", Some("done")),
        ];

        assert_eq!(tally(&rows, &keys(&["A-1"]))["A-1"].total, 1);
    }

    #[test]
    fn batches_hold_at_most_a_hundred_keys_in_list_order() {
        let all: Vec<String> = (1..=230).map(|n| format!("A-{n}")).collect();

        let cut = batches(&all);

        assert_eq!(cut.iter().map(Vec::len).collect::<Vec<_>>(), [100, 100, 30]);
        assert_eq!(cut.concat(), all);
        assert_eq!(batches(&all[..100]).len(), 1);
        assert_eq!(batches(&all[..101]).len(), 2);
        assert_eq!(batches(&[]), Vec::<Vec<String>>::new());
    }

    fn ordered(children: &[(&str, Option<&str>)]) -> Vec<String> {
        let mut rows: Vec<IssueRow> = children
            .iter()
            .map(|(key, category)| child(key, "A-1", *category))
            .collect();
        order_children(&mut rows);
        rows.into_iter().map(|row| row.key).collect()
    }

    #[test]
    fn children_run_by_category_then_by_key_number() {
        let keys = ordered(&[
            ("CASE-12", Some("done")),
            ("CASE-11", None),
            ("CASE-10", Some("new")),
            ("CASE-9", Some("new")),
            ("CASE-8", Some("indeterminate")),
        ]);

        assert_eq!(keys, ["CASE-8", "CASE-9", "CASE-10", "CASE-11", "CASE-12"]);
    }

    #[test]
    fn a_key_with_no_number_orders_as_text_after_the_numbered_ones() {
        let keys = ordered(&[
            ("odd", Some("new")),
            ("CASE-2", Some("new")),
            ("alpha", Some("new")),
        ]);

        assert_eq!(keys, ["CASE-2", "alpha", "odd"]);
    }
}
