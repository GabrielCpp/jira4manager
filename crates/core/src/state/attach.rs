use std::cmp::Ordering;

use jira_api::{IssueQuery, IssueRow, ParentRef};

use crate::state::filter_run::FilterRun;
use crate::state::filtered::Filtered;
use crate::state::issue_filter::IssueFilter;
use crate::state::kept_list::KeptList;
use crate::state::navigation::project_of;
use crate::state::paged_list::{PagedList, Phase, Reach};
use crate::state::pause::Pause;
use crate::state::search_text::SearchText;
use crate::state::value_filters::key_order;

pub const PRESS_ROWS: usize = 1000;

#[derive(Debug, Clone)]
pub enum CandidateTypes {
    Asking,
    Failed,
    Known(Vec<String>),
}

#[derive(Debug, Clone)]
pub struct AttachPicker {
    pub epic: String,
    pub project: String,
    pub opened: u64,
    pub serial: u64,
    pub types: CandidateTypes,
    pub list: Option<KeptList<Filtered<IssueQuery>>>,
    pub landed: u64,
    pub highlight: Option<String>,
    pub text: String,
    pub revision: u64,
    pub run: FilterRun,
    pub pause: Pause,
}

impl AttachPicker {
    #[must_use]
    pub fn open(epic: &str, project: &str, serial: u64) -> Self {
        Self {
            epic: epic.to_owned(),
            project: project.to_owned(),
            opened: serial,
            serial,
            types: CandidateTypes::Asking,
            list: None,
            landed: 0,
            highlight: None,
            text: String::new(),
            revision: 0,
            run: FilterRun::default(),
            pause: Pause::default(),
        }
    }

    #[must_use]
    pub fn sent(&self) -> IssueFilter {
        IssueFilter {
            text: SearchText::read(&self.text),
            ..IssueFilter::default()
        }
    }

    #[must_use]
    pub fn asked(&self) -> Option<Filtered<IssueQuery>> {
        let query = self.query()?;
        Some(Filtered::new(query, self.run.asked().clone()))
    }

    #[must_use]
    pub fn type_ids(&self) -> Option<&[String]> {
        match &self.types {
            CandidateTypes::Known(ids) => Some(ids),
            CandidateTypes::Asking | CandidateTypes::Failed => None,
        }
    }

    #[must_use]
    pub fn query(&self) -> Option<IssueQuery> {
        let ids = self.type_ids().filter(|ids| !ids.is_empty())?;
        Some(IssueQuery::new(
            &self.project,
            ids,
            jira_api::PortScope::Candidates,
        ))
    }

    #[must_use]
    pub fn candidates(&self, pending: impl Fn(&str) -> bool) -> Vec<Candidate<'_>> {
        let Some(list) = &self.list else {
            return Vec::new();
        };
        let mut found: Vec<Candidate<'_>> = list
            .shown
            .rows
            .rows()
            .iter()
            .filter(|row| !pending(&row.key))
            .map(|row| Candidate {
                row,
                from: from_epic(row),
            })
            .collect();
        found.sort_by(|left, right| key_order(&left.row.key, &right.row.key));
        found
    }

    pub fn land_restart(&mut self) -> bool {
        let Some(list) = &mut self.list else {
            return false;
        };
        if !list.restart.as_ref().is_some_and(first_page_in) || !list.land() {
            return false;
        }
        self.landed += 1;
        self.highlight = None;
        true
    }

    pub fn return_row(&mut self, row: &IssueRow) {
        let Some(list) = &mut self.list else {
            return;
        };
        for page in list.lists_mut() {
            if !page.first_landed
                || !page.query.filter.admits(row, true)
                || page.rows.rows().iter().any(|held| held.key == row.key)
            {
                continue;
            }
            let before_last = page
                .rows
                .rows()
                .iter()
                .map(|held| held.key.as_str())
                .max_by(|left, right| key_order(left, right))
                .is_none_or(|last| key_order(&row.key, last) == Ordering::Less);
            if page.is_whole() || before_last {
                page.take_placed(row.clone(), None);
            }
        }
    }

    pub fn drop_row(&mut self, key: &str) {
        if let Some(list) = &mut self.list {
            list.remove_row(key);
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Candidate<'a> {
    pub row: &'a IssueRow,
    pub from: Option<&'a str>,
}

fn from_epic(row: &IssueRow) -> Option<&str> {
    let parent = row.fields.parent.as_ref()?;
    let named = parent
        .fields
        .as_ref()
        .map(|fields| fields.summary.as_str())
        .filter(|summary| !summary.is_empty());
    Some(named.unwrap_or(parent.key.as_str()))
}

#[must_use]
pub fn sift(
    rows: Vec<IssueRow>,
    epic: &str,
    written_since: impl Fn(&str) -> Option<Option<ParentRef>>,
    writing: impl Fn(&str) -> bool,
) -> Vec<IssueRow> {
    rows.into_iter()
        .filter_map(|mut row| {
            if let Some(parent) = written_since(&row.key) {
                row.fields.parent = parent;
            }
            let own = row
                .fields
                .parent
                .as_ref()
                .is_some_and(|parent| parent.key == epic);
            (!own && !writing(&row.key)).then_some(row)
        })
        .collect()
}

#[must_use]
pub fn first_page_in(list: &PagedList<Filtered<IssueQuery>>) -> bool {
    !list.rows.is_empty() || matches!(list.phase, Phase::Whole | Phase::CutOff { .. })
}

#[must_use]
pub fn press_reach() -> Reach {
    Reach::Rows(PRESS_ROWS)
}

#[must_use]
pub fn may_attach(row: &IssueRow, project: &str, type_ids: &[String]) -> bool {
    let standard = row
        .fields
        .issuetype
        .as_ref()
        .is_some_and(|kind| !kind.subtask && type_ids.contains(&kind.id));
    standard && project_of(&row.key) == Some(project)
}

#[cfg(test)]
mod tests {
    use jira_api::IssueType;

    use super::*;
    use crate::test_rows::row_under;

    fn keys(candidates: &[Candidate<'_>]) -> Vec<String> {
        candidates
            .iter()
            .map(|candidate| candidate.row.key.clone())
            .collect()
    }

    fn none(_: &str) -> bool {
        false
    }

    fn picker_with(rows: Vec<IssueRow>, next: Option<&str>) -> AttachPicker {
        let mut picker = AttachPicker::open("CASE-1", "CASE", 1);
        let query = IssueQuery::new("CASE", &["1".to_owned()], jira_api::PortScope::Candidates);
        let (mut list, _) = KeptList::started_with(
            Filtered::new(query, IssueFilter::default()),
            2,
            press_reach(),
        );
        list.shown
            .on_page(None, Ok((rows, next.map(str::to_owned))));
        picker.list = Some(list);
        picker
    }

    #[test]
    fn candidates_run_in_one_list_by_the_number_after_the_dash() {
        let picker = picker_with(
            vec![
                row_under("CASE-31", Some("CASE-90")),
                row_under("CASE-10", None),
                row_under("CASE-4", Some("OPS-1")),
                row_under("CASE-9", None),
                row_under("CASE-2", None),
            ],
            None,
        );

        let listed = picker.candidates(none);

        assert_eq!(
            keys(&listed),
            ["CASE-2", "CASE-4", "CASE-9", "CASE-10", "CASE-31"]
        );
        let from: Vec<Option<&str>> = listed.iter().map(|candidate| candidate.from).collect();
        assert_eq!(from[1], Some("OPS-1"));
        assert_eq!(from[0], None);
    }

    #[test]
    fn an_issue_with_a_parent_write_in_flight_is_not_offered() {
        let picker = picker_with(
            vec![row_under("CASE-2", None), row_under("CASE-3", None)],
            None,
        );

        let listed = picker.candidates(|key| key == "CASE-2");

        assert_eq!(keys(&listed), ["CASE-3"]);
    }

    #[test]
    fn a_sifted_page_drops_the_epics_own_and_the_writing_and_applies_a_later_parent() {
        let rows = vec![
            row_under("CASE-2", Some("CASE-1")),
            row_under("CASE-3", None),
            row_under("CASE-4", None),
            row_under("CASE-5", Some("CASE-9")),
        ];
        let written = |key: &str| match key {
            "CASE-4" => Some(Some(crate::test_rows::parent_ref("CASE-1"))),
            "CASE-5" => Some(None),
            _ => None,
        };

        let kept = sift(rows, "CASE-1", written, |key| key == "CASE-3");

        let names: Vec<&str> = kept.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(names, ["CASE-5"]);
        assert!(kept[0].fields.parent.is_none());
    }

    #[test]
    fn a_returned_row_comes_back_only_where_it_sorts_before_the_last_loaded() {
        let mut picker = picker_with(
            vec![row_under("CASE-2", None), row_under("CASE-8", None)],
            Some("t"),
        );
        let early = row_under("CASE-5", None);
        let late = row_under("CASE-9", None);

        picker.return_row(&early);
        picker.return_row(&late);

        assert_eq!(
            keys(&picker.candidates(none)),
            ["CASE-2", "CASE-5", "CASE-8"]
        );
        let mut whole = picker_with(vec![row_under("CASE-2", None)], None);
        whole.return_row(&late);
        assert_eq!(keys(&whole.candidates(none)), ["CASE-2", "CASE-9"]);
    }

    fn filtered_picker(text: &str, answered: &str, rows: Vec<IssueRow>) -> AttachPicker {
        let mut picker = picker_with(rows, None);
        let query = IssueQuery::new("CASE", &["1".to_owned()], jira_api::PortScope::Candidates);
        let filter = IssueFilter {
            text: SearchText::read(answered),
            ..IssueFilter::default()
        };
        if let Some(list) = &mut picker.list {
            list.shown.query = Filtered::new(query, filter);
        }
        picker.text = text.to_owned();
        picker
    }

    #[test]
    fn a_returned_row_is_judged_by_the_filter_of_each_page_not_by_the_typed_text() {
        let stands = row_under("CASE-5", None);
        let mut unfiltered = filtered_picker("audit", "", vec![row_under("CASE-2", None)]);
        unfiltered.return_row(&stands);
        assert_eq!(keys(&unfiltered.candidates(none)), ["CASE-2", "CASE-5"]);

        let mut matching = filtered_picker("", "Summary", vec![row_under("CASE-2", None)]);
        matching.return_row(&stands);
        assert_eq!(keys(&matching.candidates(none)), ["CASE-2", "CASE-5"]);

        let mut narrow = filtered_picker("", "CASE-2", vec![row_under("CASE-2", None)]);
        narrow.return_row(&stands);
        assert_eq!(keys(&narrow.candidates(none)), ["CASE-2"]);
    }

    #[test]
    fn only_a_standard_type_of_this_project_may_be_attached() {
        let ids = vec!["1".to_owned()];
        let standard = row_under("CASE-2", None);
        let mut subtask = row_under("CASE-3", None);
        subtask.fields.issuetype = Some(IssueType {
            id: "1".to_owned(),
            name: "Sub-task".to_owned(),
            hierarchy_level: Some(-1),
            subtask: true,
        });
        let mut epic = row_under("CASE-4", None);
        epic.fields.issuetype = Some(IssueType {
            id: "9".to_owned(),
            name: "Task".to_owned(),
            hierarchy_level: Some(1),
            subtask: false,
        });
        let mut untyped = row_under("CASE-5", None);
        untyped.fields.issuetype = None;

        assert!(may_attach(&standard, "CASE", &ids));
        assert!(!may_attach(&subtask, "CASE", &ids));
        assert!(!may_attach(&epic, "CASE", &ids));
        assert!(!may_attach(&untyped, "CASE", &ids));
        assert!(!may_attach(&row_under("OPS-2", None), "CASE", &ids));
        assert!(!may_attach(&row_under("CASE1-2", None), "CASE", &ids));
    }
}
