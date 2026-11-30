use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use jira_api::{IssueRow, Status, TypeStatuses};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    InProgress,
    ToDo,
    Unknown,
    Done,
}

impl Category {
    #[must_use]
    pub fn from_key(key: Option<&str>) -> Self {
        match key {
            Some("indeterminate") => Self::InProgress,
            Some("new") => Self::ToDo,
            Some("done") => Self::Done,
            _ => Self::Unknown,
        }
    }

    #[must_use]
    pub fn of(status: &Status) -> Self {
        Self::from_key(
            status
                .status_category
                .as_ref()
                .map(|category| category.key.as_str()),
        )
    }

    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Self::InProgress => "in-progress",
            Self::ToDo => "to-do",
            Self::Unknown => "unknown",
            Self::Done => "done",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatusBook {
    by_type: HashMap<(String, String), Category>,
    by_name: HashMap<String, Category>,
    names: HashMap<String, String>,
}

impl StatusBook {
    #[must_use]
    pub fn new(types: &[TypeStatuses]) -> Self {
        let mut book = Self::default();
        for issue_type in types {
            for status in &issue_type.statuses {
                let category = Category::of(status);
                book.by_type
                    .entry((issue_type.id.clone(), status.name.clone()))
                    .or_insert(category);
                book.by_name.entry(status.name.clone()).or_insert(category);
                book.names
                    .entry(status.id.clone())
                    .or_insert_with(|| status.name.clone());
            }
        }
        book
    }

    #[must_use]
    pub fn name_of(&self, status_id: &str) -> Option<&str> {
        self.names.get(status_id).map(String::as_str)
    }

    #[must_use]
    pub fn category(&self, type_id: &str, name: &str) -> Category {
        self.by_type
            .get(&(type_id.to_string(), name.to_string()))
            .or_else(|| self.by_name.get(name))
            .copied()
            .unwrap_or(Category::Unknown)
    }
}

#[must_use]
pub fn shown_keys(groups: Vec<Group<'_>>, collapsed: &HashSet<String>) -> Vec<String> {
    groups
        .into_iter()
        .filter(|group| !collapsed.contains(&group.id))
        .flat_map(|group| group.rows.into_iter().map(|row| row.key.clone()))
        .collect()
}

#[must_use]
pub fn epic_groups<'a>(
    open: impl IntoIterator<Item = &'a IssueRow>,
    done: impl IntoIterator<Item = &'a IssueRow>,
) -> Vec<Group<'a>> {
    let rows = open_then_done(open, done).map(|(row, from_done)| {
        let category = if from_done {
            Category::Done
        } else {
            Category::of(&row.fields.status)
        };
        (row, category)
    });
    let mut groups = group_rows(rows);
    for group in &mut groups {
        group
            .rows
            .sort_by_key(|row| Reverse(row.fields.updated_at()));
    }
    groups
}

pub(crate) fn open_then_done<'a>(
    open: impl IntoIterator<Item = &'a IssueRow>,
    done: impl IntoIterator<Item = &'a IssueRow>,
) -> impl Iterator<Item = (&'a IssueRow, bool)> {
    let open: Vec<&'a IssueRow> = open.into_iter().collect();
    let open_keys: HashSet<&'a str> = open.iter().map(|row| row.key.as_str()).collect();
    let done: Vec<&'a IssueRow> = done
        .into_iter()
        .filter(|row| !open_keys.contains(row.key.as_str()))
        .collect();
    open.into_iter()
        .map(|row| (row, false))
        .chain(done.into_iter().map(|row| (row, true)))
}

fn group_rows<'a>(rows: impl IntoIterator<Item = (&'a IssueRow, Category)>) -> Vec<Group<'a>> {
    let mut groups: Vec<Group<'a>> = Vec::new();
    let mut at: HashMap<(String, Category), usize> = HashMap::new();
    for (row, category) in rows {
        let name = row.fields.status.name.clone();
        let slot = *at.entry((name.clone(), category)).or_insert_with(|| {
            groups.push(Group {
                id: group_id(category, &name),
                name,
                category,
                rows: Vec::new(),
            });
            groups.len() - 1
        });
        groups[slot].rows.push(row);
    }
    groups.sort_by(|a, b| {
        a.category
            .cmp(&b.category)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    groups
}

pub struct Group<'a> {
    pub id: String,
    pub name: String,
    pub category: Category,
    pub rows: Vec<&'a IssueRow>,
}

#[must_use]
pub fn group_id(category: Category, name: &str) -> String {
    let mut slug = String::new();
    let mut dash = false;
    for ch in name.chars().flat_map(char::to_lowercase) {
        if ch.is_alphanumeric() {
            if dash && !slug.is_empty() {
                slug.push('-');
            }
            dash = false;
            slug.push(ch);
        } else {
            dash = true;
        }
    }
    format!("group-{}-{slug}", category.slug())
}

pub fn group<'a>(
    open: impl IntoIterator<Item = &'a IssueRow>,
    done: impl IntoIterator<Item = &'a IssueRow>,
    book: &StatusBook,
    unranked: impl Fn(&str) -> bool,
) -> Vec<Group<'a>> {
    let rows = open_then_done(open, done).map(|(row, from_done)| {
        let category = if from_done {
            Category::Done
        } else {
            let type_id = row
                .fields
                .issuetype
                .as_ref()
                .map_or("", |issue_type| issue_type.id.as_str());
            book.category(type_id, &row.fields.status.name)
        };
        (row, category)
    });
    let mut groups = group_rows(rows);
    for group in &mut groups {
        group.rows.sort_by_key(|row| unranked(&row.key));
    }
    groups
}

#[cfg(test)]
mod tests {
    use jira_api::{IssueType, Priority, Status, StatusCategory};

    use super::*;
    use crate::app_model::IssuesPage;
    use crate::state::issues::IssueList;
    use crate::test_rows::row_with;

    fn listed(name: &str, category: Option<&str>) -> Status {
        Status {
            id: name.to_string(),
            name: name.to_string(),
            status_category: category.map(|key| StatusCategory {
                key: key.to_string(),
            }),
        }
    }

    fn flow(id: &str, statuses: Vec<Status>) -> TypeStatuses {
        TypeStatuses {
            id: id.to_string(),
            name: format!("type {id}"),
            subtask: false,
            statuses,
        }
    }

    fn typed(mut row: IssueRow, type_id: &str) -> IssueRow {
        row.fields.issuetype = Some(IssueType {
            id: type_id.to_string(),
            name: format!("type {type_id}"),
            hierarchy_level: None,
            subtask: false,
        });
        row
    }

    fn prioritised(mut row: IssueRow, name: Option<&str>) -> IssueRow {
        row.fields.priority = name.map(|name| Priority {
            id: name.to_string(),
            name: name.to_string(),
        });
        row
    }

    fn names(groups: &[Group<'_>]) -> Vec<String> {
        groups.iter().map(|group| group.name.clone()).collect()
    }

    #[test]
    fn one_status_name_across_types_forms_one_group() {
        let book = StatusBook::new(&[
            flow(
                "1",
                vec![
                    listed("In Progress", Some("indeterminate")),
                    listed("Waiting", Some("indeterminate")),
                ],
            ),
            flow("2", vec![listed("In Progress", Some("indeterminate"))]),
        ]);
        let rows = vec![
            typed(row_with("A-1", "bug", "In Progress"), "1"),
            typed(row_with("A-2", "task", "In Progress"), "2"),
        ];
        let groups = group(&rows, &[], &book, |_| false);
        assert_eq!(names(&groups), vec!["In Progress"]);
        assert_eq!(groups[0].rows.len(), 2);
        assert_eq!(groups[0].id, "group-in-progress-in-progress");
    }

    #[test]
    fn the_icon_follows_the_category_and_not_the_name() {
        let book = StatusBook::new(&[flow("1", vec![listed("Done", Some("indeterminate"))])]);
        let rows = vec![
            typed(row_with("A-1", "one", "Done"), "1"),
            typed(row_with("A-2", "two", "To Do"), "1"),
        ];
        let groups = group(&rows, &[], &book, |_| false);
        assert_eq!(groups[0].name, "Done");
        assert_eq!(groups[0].category, Category::InProgress);
        assert_eq!(groups[0].id, "group-in-progress-done");
        assert_eq!(groups[1].category, Category::Unknown);
    }

    #[test]
    fn groups_order_by_category_then_name_ignoring_case() {
        let book = StatusBook::new(&[flow(
            "1",
            vec![
                listed("review", Some("indeterminate")),
                listed("In Progress", Some("indeterminate")),
                listed("To Do", Some("new")),
                listed("backlog", Some("new")),
                listed("Done", Some("done")),
            ],
        )]);
        let rows: Vec<IssueRow> = [
            "Done",
            "Blocked",
            "To Do",
            "backlog",
            "review",
            "In Progress",
        ]
        .iter()
        .enumerate()
        .map(|(at, status)| typed(row_with(&format!("A-{at}"), "s", status), "1"))
        .collect();
        let groups = group(&rows, &[], &book, |_| false);
        assert_eq!(
            names(&groups),
            vec![
                "In Progress",
                "review",
                "backlog",
                "To Do",
                "Blocked",
                "Done"
            ]
        );
        assert_eq!(groups[4].category, Category::Unknown);
    }

    #[test]
    fn a_status_missing_from_its_type_falls_back_to_the_name_then_unknown() {
        let book = StatusBook::new(&[
            flow("1", vec![listed("Review", Some("indeterminate"))]),
            flow("2", vec![]),
        ]);
        assert_eq!(book.category("2", "Review"), Category::InProgress);
        assert_eq!(book.category("2", "Nowhere"), Category::Unknown);
        assert_eq!(book.category("", "Review"), Category::InProgress);
    }

    #[test]
    fn a_status_id_names_the_status_the_project_lists() {
        let review = Status {
            id: "10".to_owned(),
            ..listed("Review", None)
        };
        let again = Status {
            id: "10".to_owned(),
            ..listed("Renamed", None)
        };
        let book = StatusBook::new(&[flow("1", vec![review]), flow("2", vec![again])]);

        assert_eq!(book.name_of("10"), Some("Review"));
        assert_eq!(book.name_of("11"), None);
    }

    #[test]
    fn a_status_with_no_category_is_unknown() {
        let book = StatusBook::new(&[flow("1", vec![listed("Open", None)])]);
        assert_eq!(book.category("1", "Open"), Category::Unknown);
    }

    #[test]
    fn jiras_order_is_kept_and_a_row_with_no_priority_goes_last() {
        let book = StatusBook::default();
        let rows = vec![
            prioritised(row_with("A-1", "high", "To Do"), Some("High")),
            prioritised(row_with("A-2", "low", "To Do"), Some("Low")),
            prioritised(row_with("A-3", "none", "To Do"), None),
            prioritised(row_with("A-4", "low again", "To Do"), Some("Low")),
        ];
        let mut list = IssueList::default();
        list.append(IssuesPage { rows, next: None }, 0);
        let groups = group(list.rows(), &[], &book, |key| list.listed_unranked(key));
        let keys: Vec<&str> = groups[0].rows.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys, vec!["A-1", "A-2", "A-4", "A-3"]);
    }

    #[test]
    fn done_rows_form_their_own_groups_after_the_open_ones() {
        let book = StatusBook::new(&[flow(
            "1",
            vec![listed("To Do", Some("new")), listed("Done", Some("done"))],
        )]);
        let open = vec![typed(row_with("A-1", "open", "To Do"), "1")];
        let done = vec![
            typed(row_with("A-2", "finished", "Done"), "1"),
            typed(row_with("A-3", "dropped", "Won't do"), "1"),
        ];
        let groups = group(&open, &done, &book, |_| false);
        assert_eq!(names(&groups), vec!["To Do", "Done", "Won't do"]);
        assert_eq!(groups[2].category, Category::Done);
        assert_eq!(groups[2].id, "group-done-won-t-do");
    }

    #[test]
    fn an_open_row_wins_over_a_done_row_with_the_same_key() {
        let book = StatusBook::default();
        let open = vec![row_with("A-1", "open", "To Do")];
        let done = vec![row_with("A-1", "open", "Done")];
        let groups = group(&open, &done, &book, |_| false);
        assert_eq!(names(&groups), vec!["To Do"]);
    }

    #[test]
    fn the_id_slug_collapses_runs_of_other_characters() {
        assert_eq!(
            group_id(Category::ToDo, "  Ready -- for QA! "),
            "group-to-do-ready-for-qa"
        );
        assert_eq!(
            group_id(Category::Unknown, "Blocked"),
            "group-unknown-blocked"
        );
    }

    fn epic(key: &str, name: &str, category: Option<&str>, updated: &str) -> IssueRow {
        let mut row = row_with(key, key, name);
        row.fields.status.status_category = category.map(|key| StatusCategory {
            key: key.to_string(),
        });
        row.fields.updated = updated.to_string();
        row
    }

    #[test]
    fn epic_groups_run_in_progress_to_do_unknown_done_and_newest_first() {
        let open = vec![
            epic("A-1", "To Do", Some("new"), "2026-11-20T09:00:00.000+0000"),
            epic("A-2", "Parked", None, "2026-11-20T09:00:00.000+0000"),
            epic(
                "A-3",
                "Odd",
                Some("mystery"),
                "2026-11-20T09:00:00.000+0000",
            ),
            epic(
                "A-4",
                "In Review",
                Some("indeterminate"),
                "2026-11-20T09:00:00.000+0000",
            ),
            epic("A-5", "To Do", Some("new"), "2026-11-21T09:00:00.000+0000"),
            epic("A-6", "To Do", Some("new"), ""),
            epic(
                "A-7",
                "In Progress",
                Some("indeterminate"),
                "2026-11-20T09:00:00.000+0000",
            ),
        ];
        let done = vec![epic(
            "A-8",
            "Done",
            Some("done"),
            "2026-11-22T09:00:00.000+0000",
        )];

        let groups = epic_groups(&open, &done);

        assert_eq!(
            names(&groups),
            ["In Progress", "In Review", "To Do", "Odd", "Parked", "Done"]
        );
        let to_do: Vec<&str> = groups[2].rows.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(to_do, ["A-5", "A-1", "A-6"]);
        assert_eq!(groups[3].category, Category::Unknown);
        assert_eq!(groups[4].category, Category::Unknown);
        assert_eq!(groups[5].category, Category::Done);
    }

    #[test]
    fn an_epic_of_the_done_list_is_done_and_one_still_open_is_listed_once() {
        let open = vec![epic("A-1", "To Do", Some("new"), "")];
        let done = vec![
            epic("A-1", "Done", Some("done"), ""),
            epic("A-2", "Closed", None, ""),
        ];

        let groups = epic_groups(&open, &done);

        assert_eq!(names(&groups), ["To Do", "Closed"]);
        assert_eq!(groups[1].category, Category::Done);
    }
}
