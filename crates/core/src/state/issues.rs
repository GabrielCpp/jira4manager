use std::collections::{HashMap, HashSet};

use jira_api::{IssueRow, Status};

use crate::app_model::{IssuesPage, NextPage};

pub const ISSUE_CAP: usize = 1000;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IssueList {
    rows: Vec<IssueRow>,
    keys: HashSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Appended {
    Next(NextPage),
    Complete,
    Capped,
}

impl IssueList {
    pub fn append(&mut self, page: IssuesPage) -> Appended {
        let mut dropped = false;
        for row in page.rows {
            if self.keys.contains(&row.key) {
                continue;
            }
            if self.rows.len() >= ISSUE_CAP {
                dropped = true;
                continue;
            }
            self.keys.insert(row.key.clone());
            self.rows.push(row);
        }
        match page.next {
            Some(next) if self.rows.len() < ISSUE_CAP => Appended::Next(next),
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
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn set_status(&mut self, issue_key: &str, status: &Status) {
        for row in self.rows.iter_mut().filter(|row| row.key == issue_key) {
            row.fields.status = status.clone();
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Paging {
    Fetching,
    Complete,
    Capped,
    Failed(String),
}

#[derive(Debug, Clone)]
pub enum IssuesState {
    Loading,
    Rows { list: IssueList, paging: Paging },
    Failed(String),
    Cleared,
}

#[derive(Debug, Clone)]
pub struct IssuesLoad {
    pub project: String,
    pub generation: u64,
    pub shown: Option<u64>,
    pub state: IssuesState,
}

#[derive(Debug, Default)]
pub struct IssueCache {
    lists: HashMap<String, (u64, IssueList)>,
}

impl IssueCache {
    pub fn remember(&mut self, project: &str, generation: u64, list: &IssueList) {
        self.lists
            .insert(project.to_string(), (generation, list.clone()));
    }

    #[must_use]
    pub fn earlier(&self, project: &str) -> Option<(u64, &IssueList)> {
        self.lists
            .get(project)
            .map(|(generation, list)| (*generation, list))
    }

    pub fn set_status(&mut self, issue_key: &str, status: &Status) {
        for (_, list) in self.lists.values_mut() {
            list.set_status(issue_key, status);
        }
    }

    pub fn clear(&mut self) {
        self.lists.clear();
    }
}

#[cfg(test)]
mod tests {
    use jira_api::OpenIssuesQuery;

    use super::*;
    use crate::test_rows::{row_with, status};

    fn row(key: &str, summary: &str) -> IssueRow {
        row_with(key, summary, "To Do")
    }

    fn next() -> NextPage {
        NextPage {
            query: OpenIssuesQuery {
                project_key: "ACME".to_string(),
                type_ids: vec!["10001".to_string()],
            },
            token: "t".to_string(),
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

        assert_eq!(list.append(page(&[], true)), Appended::Next(next()));
        assert_eq!(list.rows().len(), 0);
    }

    #[test]
    fn a_full_page_with_a_token_asks_for_the_next() {
        let mut list = IssueList::default();

        assert_eq!(
            list.append(page(&keys(1, 101), true)),
            Appended::Next(next())
        );
        assert_eq!(list.rows().len(), 100);
    }

    #[test]
    fn a_page_without_a_token_completes() {
        let mut list = IssueList::default();

        assert_eq!(list.append(page(&keys(1, 101), false)), Appended::Complete);
        assert_eq!(list.rows().len(), 100);
    }

    #[test]
    fn exactly_the_cap_with_no_token_completes() {
        let mut list = IssueList::default();

        assert_eq!(list.append(page(&keys(1, 1001), false)), Appended::Complete);
        assert_eq!(list.rows().len(), ISSUE_CAP);
    }

    #[test]
    fn exactly_the_cap_with_a_token_is_capped_and_asks_for_nothing() {
        let mut list = IssueList::default();

        assert_eq!(list.append(page(&keys(1, 1001), true)), Appended::Capped);
        assert_eq!(list.rows().len(), ISSUE_CAP);
    }

    #[test]
    fn rows_past_the_cap_are_dropped_and_the_list_is_capped() {
        let mut list = IssueList::default();
        let _ = list.append(page(&keys(1, 951), true));

        let outcome = list.append(page(&keys(951, 1051), false));

        assert_eq!(outcome, Appended::Capped);
        assert_eq!(held(&list), keys(1, 1001));
    }

    #[test]
    fn a_page_of_only_repeats_with_a_token_adds_nothing_and_asks_for_the_next() {
        let mut list = IssueList::default();
        let _ = list.append(page(&keys(1, 4), true));

        let outcome = list.append(page(&keys(1, 4), true));

        assert_eq!(outcome, Appended::Next(next()));
        assert_eq!(held(&list), keys(1, 4));
    }

    #[test]
    fn repeats_of_held_rows_at_the_cap_do_not_cap_a_finished_list() {
        let mut list = IssueList::default();
        let _ = list.append(page(&keys(1, 1001), true));

        assert_eq!(list.append(page(&keys(1, 11), false)), Appended::Complete);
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

        let _ = list.append(first);
        let _ = list.append(second);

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

        let _ = list.append(page);

        assert_eq!(list.rows().len(), 1);
        assert_eq!(list.rows()[0].fields.summary, "first");
    }

    #[test]
    fn set_status_changes_the_held_row_and_the_cache_copy() {
        let mut list = IssueList::default();
        let _ = list.append(page(&keys(1, 3), false));
        let done = status("Done");
        let mut cache = IssueCache::default();
        cache.remember("ACME", 1, &list);

        cache.set_status("ACME-2", &done);
        list.set_status("ACME-2", &done);

        let cached = cache.earlier("ACME").map(|(_, held)| held.clone());
        assert_eq!(cached, Some(list.clone()));
        assert_eq!(list.rows()[1].fields.status.name, "Done");
        assert_eq!(list.rows()[0].fields.status.name, "To Do");
    }
}
