use std::collections::HashMap;

use jira_api::{IssueContent, IssueRow, JiraError, ParentRef};
use serde_json::Value;

use crate::snapshot::ChildFocus;
use crate::state::detail::PARENT_ID;
use crate::state::issues::{ISSUE_CAP, IssueList, RowPatch, RowValue};
use crate::state::progress::{Tally, tally_of};
use crate::state::title_save::Kept;

#[derive(Debug, Clone)]
pub struct ParentMove {
    pub project: String,
    pub to: Option<String>,
    pub former: Option<ParentRef>,
    pub row: IssueRow,
    pub confirmed_at: Option<i64>,
    pub focus_put: Option<ChildFocus>,
}

impl ParentMove {
    fn arrives_in(&self, epic: &str) -> bool {
        self.to.as_deref() == Some(epic)
    }

    #[must_use]
    pub fn touches(&self, epic: &str) -> bool {
        self.arrives_in(epic)
            || self
                .former
                .as_ref()
                .is_some_and(|former| former.key == epic)
    }
}

pub fn settle_children(
    epic: &str,
    list: &mut IssueList,
    capped: bool,
    moves: &HashMap<String, ParentMove>,
) {
    for (key, moving) in moves {
        list.remove(key);
        if moving.arrives_in(epic) && !capped && list.len() < ISSUE_CAP {
            list.insert_created(moving.row.clone());
        }
    }
}

#[must_use]
pub fn section_count(epic: &str, list: &IssueList, moves: &HashMap<String, ParentMove>) -> Tally {
    let mut counted = tally_of(list.rows());
    for (key, moving) in moves {
        if moving.arrives_in(epic) && !list.rows().iter().any(|row| row.key == *key) {
            counted.add(&moving.row.fields.status);
        }
    }
    counted
}

pub fn settle_progress(list: &mut IssueList, keys: &[String], moves: &HashMap<String, ParentMove>) {
    for (key, moving) in moves {
        list.remove(key);
        if keys.iter().any(|asked| moving.arrives_in(asked)) {
            list.insert_created(moving.row.clone());
        }
    }
}

fn parent_since(ends: &[Kept], asked: u64) -> Option<RowValue> {
    Kept::merged_since(ends, asked)?
        .values
        .into_iter()
        .rev()
        .find(|value| matches!(value, RowValue::Parent(_)))
}

pub fn replay_children(
    epic: &str,
    list: &mut IssueList,
    kept: &HashMap<String, Vec<Kept>>,
    asked: u64,
) {
    for (key, ends) in kept {
        if let Some(RowValue::Parent(parent)) = parent_since(ends, asked)
            && parent.is_none_or(|parent| parent.key != epic)
        {
            list.remove(key);
        }
    }
}

pub fn replay_progress(list: &mut IssueList, kept: &HashMap<String, Vec<Kept>>, asked: u64) {
    for (key, ends) in kept {
        if let Some(value) = parent_since(ends, asked) {
            let patch = RowPatch {
                values: vec![value],
                ..RowPatch::default()
            };
            list.set_saved(key, &patch);
        }
    }
}

pub fn read_parent(read: &IssueContent) -> Result<Option<ParentRef>, JiraError> {
    match read.fields.get(PARENT_ID) {
        None | Some(Value::Null) => Ok(None),
        Some(held) => serde_json::from_value(held.clone())
            .map(Some)
            .map_err(|error| JiraError::Decode(error.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::app_model::IssuesPage;
    use crate::test_rows::{parent_ref, row_under};

    fn moving(to: Option<&str>, former: &str, key: &str) -> HashMap<String, ParentMove> {
        HashMap::from([(
            key.to_owned(),
            ParentMove {
                project: "CASE".to_owned(),
                to: to.map(str::to_owned),
                former: Some(parent_ref(former)),
                row: row_under(key, to),
                confirmed_at: None,
                focus_put: None,
            },
        )])
    }

    fn listed(rows: Vec<IssueRow>) -> IssueList {
        let mut list = IssueList::default();
        let _ = list.append(IssuesPage { rows, next: None }, 0);
        list
    }

    fn parents(list: &IssueList) -> Vec<(String, Option<String>)> {
        let mut held: Vec<(String, Option<String>)> = list
            .rows()
            .iter()
            .map(|row| {
                (
                    row.key.clone(),
                    row.fields.parent.as_ref().map(|parent| parent.key.clone()),
                )
            })
            .collect();
        held.sort();
        held
    }

    fn held(key: &str, epic: &str) -> (String, Option<String>) {
        (key.to_owned(), Some(epic.to_owned()))
    }

    #[test]
    fn a_children_answer_shows_the_attached_issue_once_in_its_new_epic() {
        let pending = moving(Some("CASE-1"), "CASE-90", "CASE-31");
        let mut target = listed(vec![row_under("CASE-2", Some("CASE-1"))]);
        let mut target_with_it = listed(vec![row_under("CASE-31", Some("CASE-1"))]);
        let mut source = listed(vec![row_under("CASE-31", Some("CASE-90"))]);

        for list in [&mut target, &mut target_with_it] {
            settle_children("CASE-1", list, false, &pending);
            settle_children("CASE-1", list, false, &pending);
        }
        settle_children("CASE-90", &mut source, false, &pending);

        assert_eq!(
            parents(&target),
            [held("CASE-2", "CASE-1"), held("CASE-31", "CASE-1"),]
        );
        assert_eq!(parents(&target_with_it), [held("CASE-31", "CASE-1")]);
        assert_eq!(parents(&source), []);
        let mut capped = listed(Vec::new());
        settle_children("CASE-1", &mut capped, true, &pending);
        assert_eq!(parents(&capped), []);
    }

    #[test]
    fn a_progress_answer_counts_the_attached_issue_under_its_target_alone() {
        let pending = moving(Some("CASE-1"), "CASE-90", "CASE-31");
        let asked = vec!["CASE-1".to_owned(), "CASE-90".to_owned()];
        let mut with_old = listed(vec![row_under("CASE-31", Some("CASE-90"))]);
        let mut without = listed(Vec::new());
        let mut unasked = listed(vec![row_under("CASE-31", Some("CASE-90"))]);

        settle_progress(&mut with_old, &asked, &pending);
        settle_progress(&mut without, &asked, &pending);
        settle_progress(&mut unasked, &asked[1..], &pending);

        let target = [held("CASE-31", "CASE-1")];
        assert_eq!(parents(&with_old), target);
        assert_eq!(parents(&without), target);
        assert_eq!(parents(&unasked), []);
    }

    #[test]
    fn a_removal_in_flight_leaves_the_issue_out_of_every_answer_and_count() {
        let pending = moving(None, "CASE-1", "CASE-31");
        let answered = vec![
            row_under("CASE-2", Some("CASE-1")),
            row_under("CASE-31", Some("CASE-1")),
        ];
        let mut section = listed(answered.clone());
        let mut capped = listed(answered.clone());
        let mut progress = listed(answered);

        settle_children("CASE-1", &mut section, false, &pending);
        settle_children("CASE-1", &mut capped, true, &pending);
        settle_progress(&mut progress, &["CASE-1".to_owned()], &pending);

        for list in [&section, &capped, &progress] {
            assert_eq!(parents(list), [held("CASE-2", "CASE-1")]);
        }
        assert_eq!(section_count("CASE-1", &section, &pending).total, 1);
        assert!(pending["CASE-31"].touches("CASE-1"));
        assert!(!pending["CASE-31"].touches("CASE-90"));
    }

    fn kept(key: &str, parent: Option<&str>, after: u64) -> HashMap<String, Vec<Kept>> {
        HashMap::from([(
            key.to_owned(),
            vec![Kept {
                patch: RowPatch {
                    values: vec![RowValue::Parent(parent.map(parent_ref))],
                    ..RowPatch::default()
                },
                after,
            }],
        )])
    }

    #[test]
    fn an_end_after_the_ask_replays_the_parent_on_a_late_answer() {
        for (parent, asked, in_section, counted_under) in [
            (None, 5, false, None),
            (None, 6, true, Some("CASE-1")),
            (Some("CASE-90"), 5, false, Some("CASE-90")),
            (Some("CASE-1"), 5, true, Some("CASE-1")),
        ] {
            let ends = kept("CASE-31", parent, 5);
            let mut section = listed(vec![row_under("CASE-31", None)]);
            let mut progress = listed(vec![row_under("CASE-31", Some("CASE-1"))]);

            replay_children("CASE-1", &mut section, &ends, asked);
            replay_progress(&mut progress, &ends, asked);

            assert_eq!(!section.is_empty(), in_section, "{parent:?} {asked}");
            assert_eq!(
                parents(&progress),
                [("CASE-31".to_owned(), counted_under.map(str::to_owned))],
                "{parent:?} {asked}"
            );
        }
    }

    #[test]
    fn an_end_that_keeps_no_parent_leaves_a_late_answer_as_jira_sent_it() {
        let ends = HashMap::from([(
            "CASE-31".to_owned(),
            vec![Kept {
                patch: RowPatch {
                    summary: Some("Renamed".to_owned()),
                    ..RowPatch::default()
                },
                after: 9,
            }],
        )]);
        let mut section = listed(vec![row_under("CASE-31", None)]);

        replay_children("CASE-1", &mut section, &ends, 1);

        assert_eq!(section.len(), 1);
    }

    fn read(fields: &serde_json::Value) -> IssueContent {
        serde_json::from_value(json!({"key": "CASE-31", "fields": fields})).unwrap()
    }

    #[test]
    fn the_read_back_names_no_parent_an_epic_or_an_unreadable_answer() {
        for fields in [json!({}), json!({"parent": null})] {
            assert_eq!(read_parent(&read(&fields)), Ok(None));
        }
        let named = read_parent(&read(&json!({"parent": {"key": "CASE-1"}}))).unwrap();
        assert_eq!(named.map(|parent| parent.key).as_deref(), Some("CASE-1"));
        assert!(matches!(
            read_parent(&read(&json!({"parent": "CASE-1"}))),
            Err(JiraError::Decode(_))
        ));
    }
}
