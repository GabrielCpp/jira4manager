use std::collections::{HashMap, HashSet};

use jira_api::{IssueRow, Priority, TypeStatuses};

use crate::state::groups::Category;
use crate::state::read_list::ReadList;
use crate::state::value_filters::{Pill, ValueKey};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Plain,
    Done,
    Category(Category),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferedValue {
    pub key: ValueKey,
    pub mark: Mark,
}

impl OfferedValue {
    fn plain(key: ValueKey) -> Self {
        Self {
            key,
            mark: Mark::Plain,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueValues {
    epics: ReadList<OfferedValue>,
    labels: ReadList<OfferedValue>,
    priorities: ReadList<OfferedValue>,
    statuses: ReadList<OfferedValue>,
}

impl Default for IssueValues {
    fn default() -> Self {
        Self {
            epics: ReadList::Unread,
            labels: ReadList::Unread,
            priorities: ReadList::Unread,
            statuses: ReadList::Unread,
        }
    }
}

impl IssueValues {
    #[must_use]
    pub fn list(&self, pill: Pill) -> Option<&ReadList<OfferedValue>> {
        match pill {
            Pill::Epic => Some(&self.epics),
            Pill::Label => Some(&self.labels),
            Pill::Priority => Some(&self.priorities),
            Pill::Status => Some(&self.statuses),
            Pill::Assignee => None,
        }
    }

    pub fn list_mut(&mut self, pill: Pill) -> Option<&mut ReadList<OfferedValue>> {
        match pill {
            Pill::Epic => Some(&mut self.epics),
            Pill::Label => Some(&mut self.labels),
            Pill::Priority => Some(&mut self.priorities),
            Pill::Status => Some(&mut self.statuses),
            Pill::Assignee => None,
        }
    }

    pub fn lists_mut(&mut self) -> impl Iterator<Item = (Pill, &mut ReadList<OfferedValue>)> {
        [
            (Pill::Epic, &mut self.epics),
            (Pill::Label, &mut self.labels),
            (Pill::Priority, &mut self.priorities),
            (Pill::Status, &mut self.statuses),
        ]
        .into_iter()
    }

    #[must_use]
    pub fn may_hold_epic(&self, key: &str) -> bool {
        match &self.epics {
            ReadList::Ready { values, .. } => values.iter().any(
                |offered| matches!(&offered.key, ValueKey::Epic { key: own, .. } if own == key),
            ),
            ReadList::Loading { .. } => true,
            ReadList::Unread | ReadList::Failed { .. } => false,
        }
    }

    #[must_use]
    pub fn offered(&self, pill: Pill, ticked: &[ValueKey]) -> Vec<OfferedValue> {
        let Some(ReadList::Ready { values, .. }) = self.list(pill) else {
            return Vec::new();
        };
        let mut offered = Vec::new();
        let with_none = matches!(pill, Pill::Label) || (pill == Pill::Epic && !values.is_empty());
        if with_none {
            offered.push(OfferedValue::plain(ValueKey::None));
        }
        offered.extend(values.iter().cloned());
        for key in ticked {
            if !offered.iter().any(|known| known.key.token() == key.token()) {
                offered.push(OfferedValue::plain(key.clone()));
            }
        }
        offered
    }
}

fn once(found: Vec<OfferedValue>) -> Vec<OfferedValue> {
    let mut seen = HashSet::new();
    found
        .into_iter()
        .filter(|value| seen.insert(value.key.token()))
        .collect()
}

fn epic_of(row: IssueRow, mark: Mark) -> OfferedValue {
    OfferedValue {
        key: ValueKey::Epic {
            key: row.key,
            summary: row.fields.summary,
        },
        mark,
    }
}

#[must_use]
pub fn epics(open: Vec<IssueRow>, done: Vec<IssueRow>) -> Vec<OfferedValue> {
    let sorted = |rows: Vec<IssueRow>, mark: Mark| {
        let mut found: Vec<OfferedValue> = rows.into_iter().map(|row| epic_of(row, mark)).collect();
        found.sort_by(|left, right| left.key.order(&right.key));
        found
    };
    let mut all = sorted(open, Mark::Plain);
    all.extend(sorted(done, Mark::Done));
    once(all)
}

#[must_use]
pub fn labels(names: Vec<String>) -> Vec<OfferedValue> {
    let mut found: Vec<OfferedValue> = names
        .into_iter()
        .map(|name| OfferedValue::plain(ValueKey::Label(name)))
        .collect();
    found.sort_by(|left, right| left.key.order(&right.key));
    once(found)
}

#[must_use]
pub fn priorities(found: Vec<Priority>) -> Vec<OfferedValue> {
    once(
        found
            .into_iter()
            .map(|priority| {
                OfferedValue::plain(ValueKey::Priority {
                    id: priority.id,
                    name: priority.name,
                })
            })
            .collect(),
    )
}

fn category_rank(category: Category) -> u8 {
    match category {
        Category::ToDo => 0,
        Category::InProgress => 1,
        Category::Done => 2,
        Category::Unknown => 3,
    }
}

#[must_use]
pub fn statuses(types: &[TypeStatuses]) -> Vec<OfferedValue> {
    let mut first: HashMap<&str, Category> = HashMap::new();
    let mut names: Vec<&str> = Vec::new();
    for status in types.iter().flat_map(|kind| &kind.statuses) {
        if !first.contains_key(status.name.as_str()) {
            first.insert(&status.name, Category::of(status));
            names.push(&status.name);
        }
    }
    let mut found: Vec<(Category, &str)> =
        names.into_iter().map(|name| (first[name], name)).collect();
    found.sort_by(|(left, left_name), (right, right_name)| {
        category_rank(*left)
            .cmp(&category_rank(*right))
            .then_with(|| {
                ValueKey::Status((*left_name).to_owned())
                    .order(&ValueKey::Status((*right_name).to_owned()))
            })
    });
    found
        .into_iter()
        .map(|(category, name)| OfferedValue {
            key: ValueKey::Status(name.to_owned()),
            mark: Mark::Category(category),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use jira_api::{Status, StatusCategory};

    use super::*;
    use crate::test_rows::{epic, row_with};

    fn named(values: &[OfferedValue]) -> Vec<String> {
        values
            .iter()
            .map(|value| match &value.key {
                ValueKey::None => "none".to_owned(),
                ValueKey::Epic { key, summary } => format!("{key} {summary}"),
                ValueKey::Label(text) | ValueKey::Status(text) => text.clone(),
                ValueKey::Priority { name, .. } | ValueKey::Person { name, .. } => name.clone(),
            })
            .collect()
    }

    fn epic_row(key: &str, summary: &str) -> IssueRow {
        row_with(key, summary, "To Do")
    }

    fn status(name: &str, category: &str) -> Status {
        Status {
            id: name.to_owned(),
            name: name.to_owned(),
            status_category: Some(StatusCategory {
                key: category.to_owned(),
            }),
        }
    }

    fn kind(id: &str, statuses: Vec<Status>) -> TypeStatuses {
        TypeStatuses {
            id: id.to_owned(),
            name: id.to_owned(),
            subtask: false,
            statuses,
        }
    }

    fn ready(values: Vec<OfferedValue>) -> ReadList<OfferedValue> {
        let mut list = ReadList::Unread;
        list.start(1);
        list.arrived(1, values);
        list
    }

    #[test]
    fn open_epics_come_before_done_ones_each_by_summary_and_a_repeat_is_taken_once() {
        let found = epics(
            vec![
                epic_row("CASE-3", "beta"),
                epic_row("CASE-1", "Alpha"),
                epic_row("CASE-2", "alpha"),
            ],
            vec![epic_row("CASE-9", "Zed"), epic_row("CASE-1", "Alpha")],
        );

        assert_eq!(
            named(&found),
            ["CASE-1 Alpha", "CASE-2 alpha", "CASE-3 beta", "CASE-9 Zed"]
        );
        assert_eq!(found[0].mark, Mark::Plain);
        assert_eq!(found[3].mark, Mark::Done);
    }

    #[test]
    fn labels_sort_ignoring_case_and_come_once() {
        let found = labels(vec![
            "urgent".to_owned(),
            "Legacy".to_owned(),
            "urgent".to_owned(),
            "a\"b".to_owned(),
        ]);

        assert_eq!(named(&found), ["a\"b", "Legacy", "urgent"]);
    }

    #[test]
    fn priorities_keep_the_order_jira_gave_them() {
        let found = priorities(vec![
            Priority {
                id: "10".to_owned(),
                name: "Custom".to_owned(),
            },
            Priority {
                id: "2".to_owned(),
                name: "High".to_owned(),
            },
            Priority {
                id: "2".to_owned(),
                name: "High".to_owned(),
            },
        ]);

        assert_eq!(named(&found), ["Custom", "High"]);
    }

    #[test]
    fn each_status_comes_once_by_category_then_by_name() {
        let types = [
            kind(
                "1",
                vec![
                    status("Done", "done"),
                    status("To Do", "new"),
                    status("In Review", "indeterminate"),
                    status("Odd", "other"),
                ],
            ),
            kind(
                "2",
                vec![
                    status("Done", "done"),
                    status("Won't do", "done"),
                    status("Blocked", "indeterminate"),
                    status("In Progress", "indeterminate"),
                ],
            ),
        ];

        let found = statuses(&types);

        assert_eq!(
            named(&found),
            [
                "To Do",
                "Blocked",
                "In Progress",
                "In Review",
                "Done",
                "Won't do",
                "Odd"
            ]
        );
        assert_eq!(found[0].mark, Mark::Category(Category::ToDo));
        assert_eq!(found[6].mark, Mark::Category(Category::Unknown));
    }

    #[test]
    fn a_name_several_types_list_keeps_its_first_category() {
        let types = [
            kind("1", vec![status("Held", "indeterminate")]),
            kind("2", vec![status("Held", "done")]),
        ];

        assert_eq!(
            statuses(&types)[0].mark,
            Mark::Category(Category::InProgress)
        );
    }

    #[test]
    fn epic_and_label_lists_offer_the_none_value_first_and_the_others_do_not() {
        let mut values = IssueValues::default();
        *values.list_mut(Pill::Epic).unwrap() = ready(epics(vec![epic_row("CASE-1", "A")], vec![]));
        *values.list_mut(Pill::Label).unwrap() = ready(labels(vec!["x".to_owned()]));
        *values.list_mut(Pill::Priority).unwrap() = ready(priorities(vec![Priority {
            id: "1".to_owned(),
            name: "High".to_owned(),
        }]));

        assert_eq!(
            named(&values.offered(Pill::Epic, &[])),
            ["none", "CASE-1 A"]
        );
        assert_eq!(named(&values.offered(Pill::Label, &[])), ["none", "x"]);
        assert_eq!(named(&values.offered(Pill::Priority, &[])), ["High"]);
    }

    #[test]
    fn a_project_with_no_epic_offers_the_ticked_ones_alone() {
        let mut values = IssueValues::default();
        *values.list_mut(Pill::Epic).unwrap() = ready(Vec::new());

        assert_eq!(
            named(&values.offered(Pill::Epic, &[])),
            Vec::<String>::new()
        );
        assert_eq!(
            named(&values.offered(Pill::Epic, &[epic("CASE-7", "Gone")])),
            ["CASE-7 Gone"]
        );
    }

    #[test]
    fn a_ticked_value_the_list_lacks_follows_the_listed_ones() {
        let mut values = IssueValues::default();
        *values.list_mut(Pill::Label).unwrap() = ready(labels(vec!["a".to_owned()]));
        let gone = ValueKey::Label("zz".to_owned());
        let held = ValueKey::Label("a".to_owned());

        assert_eq!(
            named(&values.offered(Pill::Label, &[gone, held])),
            ["none", "a", "zz"]
        );
    }

    #[test]
    fn a_list_not_ready_offers_nothing_and_the_assignee_has_no_list() {
        let mut values = IssueValues::default();
        assert_eq!(
            named(&values.offered(Pill::Status, &[])),
            Vec::<String>::new()
        );
        values.list_mut(Pill::Status).unwrap().start(1);
        assert_eq!(
            named(&values.offered(Pill::Status, &[])),
            Vec::<String>::new()
        );
        assert!(values.list(Pill::Assignee).is_none());
    }
}
