use std::collections::{HashMap, HashSet};

use jira_api::{IssueRow, ParentRef};

use crate::state::issues::{ISSUE_CAP, IssueList};
use crate::state::progress::{Tally, tally_of};
use crate::state::value_filters::key_order;

#[derive(Debug, Clone)]
pub enum CandidateRead {
    Loading,
    Listed {
        rows: Vec<IssueRow>,
        more: bool,
        type_ids: Vec<String>,
    },
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct AttachPicker {
    pub epic: String,
    pub project: String,
    pub opened: u64,
    pub serial: u64,
    pub read: CandidateRead,
    pub text: String,
    pub highlight: Option<String>,
}

impl AttachPicker {
    #[must_use]
    pub fn open(epic: &str, project: &str, serial: u64) -> Self {
        Self {
            epic: epic.to_owned(),
            project: project.to_owned(),
            opened: serial,
            serial,
            read: CandidateRead::Loading,
            text: String::new(),
            highlight: None,
        }
    }

    #[must_use]
    pub fn candidates(&self, pending: impl Fn(&str) -> bool) -> Vec<Candidate<'_>> {
        match &self.read {
            CandidateRead::Listed { rows, .. } => shown(rows, &self.epic, pending, &self.text),
            CandidateRead::Loading | CandidateRead::Failed(_) => Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Attach {
    pub project: String,
    pub epic: String,
    pub former: Option<ParentRef>,
    pub row: IssueRow,
    pub confirmed_at: Option<i64>,
}

#[derive(Debug, Clone, Copy)]
pub struct Candidate<'a> {
    pub row: &'a IssueRow,
    pub from: Option<&'a str>,
}

#[must_use]
pub fn offered<'a>(
    rows: &'a [IssueRow],
    epic: &str,
    pending: impl Fn(&str) -> bool,
) -> Vec<Candidate<'a>> {
    let mut candidates: Vec<Candidate<'a>> = rows
        .iter()
        .map(|row| Candidate {
            row,
            from: row.fields.parent.as_ref().map(|parent| parent.key.as_str()),
        })
        .filter(|candidate| candidate.from != Some(epic) && !pending(&candidate.row.key))
        .collect();
    candidates.sort_by(|left, right| {
        left.from
            .is_some()
            .cmp(&right.from.is_some())
            .then_with(|| key_order(&left.row.key, &right.row.key))
    });
    candidates
}

#[must_use]
pub fn shown<'a>(
    rows: &'a [IssueRow],
    epic: &str,
    pending: impl Fn(&str) -> bool,
    text: &str,
) -> Vec<Candidate<'a>> {
    let needle = text.to_lowercase();
    offered(rows, epic, pending)
        .into_iter()
        .filter(|candidate| matches(candidate.row, &needle))
        .collect()
}

fn matches(row: &IssueRow, needle: &str) -> bool {
    format!("{} {}", row.key, row.fields.summary)
        .to_lowercase()
        .contains(needle)
        || row
            .fields
            .labels
            .iter()
            .any(|label| label.to_lowercase().contains(needle))
}

#[must_use]
pub fn may_attach(row: &IssueRow, project: &str, type_ids: &[String]) -> bool {
    let standard = row
        .fields
        .issuetype
        .as_ref()
        .is_some_and(|kind| !kind.subtask && type_ids.contains(&kind.id));
    standard
        && row
            .key
            .rsplit_once('-')
            .is_some_and(|(held, _)| held == project)
}

#[derive(Debug)]
pub struct Gather {
    epic: String,
    excluded: HashSet<String>,
    seen: HashSet<String>,
    rows: Vec<IssueRow>,
}

impl Gather {
    #[must_use]
    pub fn new(epic: &str, excluded: &[String]) -> Self {
        Self {
            epic: epic.to_owned(),
            excluded: excluded.iter().cloned().collect(),
            seen: HashSet::new(),
            rows: Vec::new(),
        }
    }

    pub fn take(&mut self, page: Vec<IssueRow>) -> bool {
        for row in page {
            let own = row
                .fields
                .parent
                .as_ref()
                .is_some_and(|parent| parent.key == self.epic);
            if self.full() || own || self.excluded.contains(&row.key) {
                continue;
            }
            if self.seen.insert(row.key.clone()) {
                self.rows.push(row);
            }
        }
        self.full()
    }

    fn full(&self) -> bool {
        self.rows.len() > ISSUE_CAP
    }

    #[must_use]
    pub fn finish(mut self) -> (Vec<IssueRow>, bool) {
        let more = self.full();
        self.rows.truncate(ISSUE_CAP);
        (self.rows, more)
    }
}

pub fn settle_children(
    epic: &str,
    list: &mut IssueList,
    capped: bool,
    attaches: &HashMap<String, Attach>,
) {
    for (key, attach) in attaches {
        list.remove(key);
        if attach.epic == epic && !capped && list.len() < ISSUE_CAP {
            list.insert_created(attach.row.clone());
        }
    }
}

#[must_use]
pub fn section_count(epic: &str, list: &IssueList, attaches: &HashMap<String, Attach>) -> Tally {
    let mut counted = tally_of(list.rows());
    for (key, attach) in attaches {
        if attach.epic == epic && !list.rows().iter().any(|row| row.key == *key) {
            counted.add(&attach.row.fields.status);
        }
    }
    counted
}

pub fn settle_progress(list: &mut IssueList, keys: &[String], attaches: &HashMap<String, Attach>) {
    for (key, attach) in attaches {
        list.remove(key);
        if keys.contains(&attach.epic) {
            list.insert_created(attach.row.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use jira_api::{IssueType, ParentRef};

    use super::*;
    use crate::app_model::IssuesPage;
    use crate::test_rows::row_with;

    fn row(key: &str, parent: Option<&str>) -> IssueRow {
        let mut row = row_with(key, &format!("Summary of {key}"), "To Do");
        row.fields.parent = parent.map(|key| ParentRef {
            key: key.to_owned(),
            fields: None,
        });
        row
    }

    fn keys(candidates: &[Candidate<'_>]) -> Vec<String> {
        candidates
            .iter()
            .map(|candidate| candidate.row.key.clone())
            .collect()
    }

    fn none(_: &str) -> bool {
        false
    }

    #[test]
    fn loose_issues_lead_and_each_group_runs_by_the_number_after_the_dash() {
        let rows = [
            row("CASE-31", Some("CASE-90")),
            row("CASE-10", None),
            row("CASE-4", Some("OPS-1")),
            row("CASE-9", None),
            row("CASE-2", None),
            row("CASE-7", Some("CASE-1")),
        ];

        let listed = offered(&rows, "CASE-1", none);

        assert_eq!(
            keys(&listed),
            ["CASE-2", "CASE-9", "CASE-10", "CASE-4", "CASE-31"]
        );
        let from: Vec<Option<&str>> = listed.iter().map(|candidate| candidate.from).collect();
        assert_eq!(from, [None, None, None, Some("OPS-1"), Some("CASE-90")]);
    }

    #[test]
    fn an_issue_with_a_parent_write_in_flight_is_not_offered() {
        let rows = [row("CASE-2", None), row("CASE-3", None)];

        let listed = offered(&rows, "CASE-1", |key| key == "CASE-2");

        assert_eq!(keys(&listed), ["CASE-3"]);
    }

    #[test]
    fn the_text_matches_the_key_and_summary_or_one_label_in_any_case() {
        let mut labelled = row("CASE-8", None);
        labelled.fields.labels = vec!["Intake".to_owned(), "Audit".to_owned()];
        let rows = [row("CASE-12", None), labelled];
        for (text, expected) in [
            ("", vec!["CASE-8", "CASE-12"]),
            ("case-12", vec!["CASE-12"]),
            ("SUMMARY OF CASE-8", vec!["CASE-8"]),
            ("CASE-12 summary", vec!["CASE-12"]),
            ("audit", vec!["CASE-8"]),
            ("intake audit", vec![]),
            ("  case-12", vec![]),
            ("zzz", vec![]),
        ] {
            let listed = shown(&rows, "CASE-1", none, text);
            assert_eq!(keys(&listed), expected, "{text:?}");
        }
    }

    #[test]
    fn only_a_standard_type_of_this_project_may_be_attached() {
        let ids = vec!["1".to_owned()];
        let standard = row("CASE-2", None);
        let mut subtask = row("CASE-3", None);
        subtask.fields.issuetype = Some(IssueType {
            id: "1".to_owned(),
            name: "Sub-task".to_owned(),
            hierarchy_level: Some(-1),
            subtask: true,
        });
        let mut epic = row("CASE-4", None);
        epic.fields.issuetype = Some(IssueType {
            id: "9".to_owned(),
            name: "Task".to_owned(),
            hierarchy_level: Some(1),
            subtask: false,
        });
        let mut untyped = row("CASE-5", None);
        untyped.fields.issuetype = None;

        assert!(may_attach(&standard, "CASE", &ids));
        assert!(!may_attach(&subtask, "CASE", &ids));
        assert!(!may_attach(&epic, "CASE", &ids));
        assert!(!may_attach(&untyped, "CASE", &ids));
        assert!(!may_attach(&row("OPS-2", None), "CASE", &ids));
        assert!(!may_attach(&row("CASE1-2", None), "CASE", &ids));
    }

    fn loose(from: usize, count: usize) -> Vec<IssueRow> {
        (from..from + count)
            .map(|at| row(&format!("CASE-{at}"), None))
            .collect()
    }

    #[test]
    fn the_gathering_counts_candidates_and_never_the_epics_own_or_the_excluded() {
        for (count, full, more, kept) in [
            (999, false, false, 999),
            (1000, false, false, 1000),
            (1001, true, true, 1000),
            (1200, true, true, 1000),
        ] {
            let excluded = vec!["CASE-5000".to_owned()];
            let mut gather = Gather::new("CASE-1", &excluded);
            let mut page = vec![row("CASE-5000", None), row("CASE-5001", Some("CASE-1"))];
            page.extend(loose(10, count));

            assert_eq!(gather.take(page), full, "{count}");
            let (rows, has_more) = gather.finish();

            assert_eq!(rows.len(), kept, "{count}");
            assert_eq!(has_more, more, "{count}");
            assert!(rows.iter().all(|row| row.key != "CASE-5000"));
            assert!(rows.iter().all(|row| row.key != "CASE-5001"));
        }
    }

    #[test]
    fn a_candidate_of_a_later_page_counts_once_and_stops_the_read_at_the_extra_one() {
        let mut gather = Gather::new("CASE-1", &[]);

        assert!(!gather.take(loose(10, 600)));
        assert!(!gather.take(loose(309, 600)));
        assert!(gather.take(loose(909, 103)));

        let (rows, more) = gather.finish();
        assert_eq!(rows.len(), 1000);
        assert!(more);
    }

    fn attach(epic: &str, key: &str) -> HashMap<String, Attach> {
        HashMap::from([(
            key.to_owned(),
            Attach {
                project: "CASE".to_owned(),
                epic: epic.to_owned(),
                former: None,
                row: row(key, Some(epic)),
                confirmed_at: None,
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

    #[test]
    fn a_children_answer_shows_the_attached_issue_once_in_its_new_epic() {
        let pending = attach("CASE-1", "CASE-31");
        let under = |epic: &str| Some(epic.to_owned());
        let mut target = listed(vec![row("CASE-2", Some("CASE-1"))]);
        let mut target_with_it = listed(vec![row("CASE-31", Some("CASE-1"))]);
        let mut source = listed(vec![row("CASE-31", Some("CASE-90"))]);

        for list in [&mut target, &mut target_with_it] {
            settle_children("CASE-1", list, false, &pending);
            settle_children("CASE-1", list, false, &pending);
        }
        settle_children("CASE-90", &mut source, false, &pending);

        assert_eq!(
            parents(&target),
            [
                ("CASE-2".to_owned(), under("CASE-1")),
                ("CASE-31".to_owned(), under("CASE-1")),
            ]
        );
        assert_eq!(
            parents(&target_with_it),
            [("CASE-31".to_owned(), under("CASE-1"))]
        );
        assert_eq!(parents(&source), []);
        let mut capped = listed(Vec::new());
        settle_children("CASE-1", &mut capped, true, &pending);
        assert_eq!(parents(&capped), []);
    }

    #[test]
    fn a_progress_answer_counts_the_attached_issue_under_its_target_alone() {
        let pending = attach("CASE-1", "CASE-31");
        let asked = vec!["CASE-1".to_owned(), "CASE-90".to_owned()];
        let mut with_old = listed(vec![row("CASE-31", Some("CASE-90"))]);
        let mut without = listed(Vec::new());
        let mut unasked = listed(vec![row("CASE-31", Some("CASE-90"))]);

        settle_progress(&mut with_old, &asked, &pending);
        settle_progress(&mut without, &asked, &pending);
        settle_progress(&mut unasked, &asked[1..], &pending);

        let target = [("CASE-31".to_owned(), Some("CASE-1".to_owned()))];
        assert_eq!(parents(&with_old), target);
        assert_eq!(parents(&without), target);
        assert_eq!(parents(&unasked), []);
    }
}
