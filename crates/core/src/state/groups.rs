use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use jira_api::{IssueRow, Status, TypeStatuses};

use crate::copy;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GroupKind {
    InProgress,
    ToDo,
    Done,
}

impl GroupKind {
    pub const ALL: [Self; 3] = [Self::InProgress, Self::ToDo, Self::Done];

    #[must_use]
    pub fn category(self) -> Category {
        match self {
            Self::InProgress => Category::InProgress,
            Self::ToDo => Category::ToDo,
            Self::Done => Category::Done,
        }
    }

    #[must_use]
    pub fn of(category: Category) -> Option<Self> {
        match category {
            Category::InProgress => Some(Self::InProgress),
            Category::ToDo => Some(Self::ToDo),
            Category::Done => Some(Self::Done),
            Category::Unknown => None,
        }
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::InProgress => copy::IN_PROGRESS_GROUP,
            Self::ToDo => copy::TODO_GROUP,
            Self::Done => copy::DONE_GROUP,
        }
    }

    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Self::InProgress => "progress",
            Self::ToDo => "todo",
            Self::Done => "done",
        }
    }

    #[must_use]
    pub fn id(self) -> String {
        group_id(self.category(), self.name())
    }

    #[must_use]
    pub fn index(self) -> usize {
        match self {
            Self::InProgress => 0,
            Self::ToDo => 1,
            Self::Done => 2,
        }
    }
}

#[must_use]
pub fn id_rank(id: &str) -> u64 {
    id.parse().unwrap_or(u64::MAX)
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
    pub fn category_of_status(&self, type_id: &str, status: &Status) -> Category {
        match Category::of(status) {
            Category::Unknown => self.category(type_id, &status.name),
            known => known,
        }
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

#[cfg(test)]
mod tests {
    use jira_api::{Status, StatusCategory};

    use super::*;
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

    fn names(groups: &[Group<'_>]) -> Vec<String> {
        groups.iter().map(|group| group.name.clone()).collect()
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
    fn a_status_reads_its_own_category_first_then_the_book_of_its_type() {
        let book = StatusBook::new(&[flow("1", vec![listed("Review", Some("indeterminate"))])]);

        assert_eq!(
            book.category_of_status("1", &listed("Review", Some("done"))),
            Category::Done
        );
        assert_eq!(
            book.category_of_status("1", &listed("Review", None)),
            Category::InProgress
        );
        assert_eq!(
            book.category_of_status("1", &listed("Nowhere", None)),
            Category::Unknown
        );
    }

    #[test]
    fn a_status_with_no_category_is_unknown() {
        let book = StatusBook::new(&[flow("1", vec![listed("Open", None)])]);
        assert_eq!(book.category("1", "Open"), Category::Unknown);
    }

    #[test]
    fn each_kind_names_its_category_slug_and_header_id_in_screen_order() {
        let read: Vec<_> = GroupKind::ALL
            .iter()
            .map(|kind| (kind.category(), kind.slug(), kind.id(), kind.index()))
            .collect();
        assert_eq!(
            read,
            [
                (
                    Category::InProgress,
                    "progress",
                    "group-in-progress-in-progress".to_string(),
                    0
                ),
                (Category::ToDo, "todo", "group-to-do-to-do".to_string(), 1),
                (Category::Done, "done", "group-done-done".to_string(), 2),
            ]
        );
        assert_eq!(GroupKind::of(Category::Unknown), None);
        assert_eq!(GroupKind::of(Category::Done), Some(GroupKind::Done));
    }

    #[test]
    fn an_id_ranks_by_its_number_and_a_word_ranks_last() {
        assert!(id_rank("1") < id_rank("3"));
        assert!(id_rank("3") < id_rank("10"));
        assert_eq!(id_rank("High"), u64::MAX);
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
