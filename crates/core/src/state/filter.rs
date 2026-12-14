use jira_api::{IssueRow, IssueType, ParentType};

use super::issue_filter::IssueFilter;
use super::search_text::SearchText;
use super::value_filters::{Pill, ValueFilters};
use crate::copy;
use crate::snapshot::TypeChip;

pub const EPIC_LEVEL: i32 = 1;
pub const EPIC_PARENT: ParentType = ParentType {
    hierarchy_level: Some(EPIC_LEVEL),
};
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filters {
    pub type_id: Option<String>,
    pub type_ids: Vec<String>,
    pub types_open: bool,
    pub text: String,
    pub values: ValueFilters,
    pub revision: u64,
}

#[must_use]
pub fn type_chips<'a>(
    offered: impl IntoIterator<Item = &'a IssueType>,
    chosen: Option<&str>,
) -> Vec<TypeChip> {
    let all = TypeChip {
        id: None,
        name: copy::ALL_TYPES.to_string(),
        letter: "A".to_string(),
        selected: chosen.is_none(),
    };
    let typed = offered.into_iter().map(|kind| TypeChip {
        id: Some(kind.id.clone()),
        name: kind.name.clone(),
        letter: kind
            .name
            .chars()
            .next()
            .map(|first| first.to_uppercase().collect())
            .unwrap_or_default(),
        selected: chosen == Some(kind.id.as_str()),
    });
    std::iter::once(all).chain(typed).collect()
}

#[must_use]
pub(crate) fn needle_of(text: &str) -> Option<String> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_lowercase())
}

#[must_use]
pub(crate) fn contains_needle(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(needle)
}

#[must_use]
pub fn epic_type_ids(types: &[IssueType]) -> Vec<String> {
    levelled_epic_type_ids(types, None)
}

#[must_use]
pub fn lacks_levels(creatable: &[IssueType]) -> bool {
    creatable.iter().any(|kind| kind.hierarchy_level.is_none())
}

#[must_use]
pub fn levelled_types(
    creatable: &[IssueType],
    levels: Option<&[IssueType]>,
    level: i32,
) -> Vec<IssueType> {
    creatable
        .iter()
        .filter(|kind| {
            kind.hierarchy_level.or_else(|| {
                levels?
                    .iter()
                    .find(|known| known.id == kind.id)?
                    .hierarchy_level
            }) == Some(level)
        })
        .cloned()
        .collect()
}

#[must_use]
pub fn levelled_epic_types(
    creatable: &[IssueType],
    levels: Option<&[IssueType]>,
) -> Vec<IssueType> {
    levelled_types(creatable, levels, EPIC_LEVEL)
}

#[must_use]
pub fn levelled_epic_type_ids(
    creatable: &[IssueType],
    levels: Option<&[IssueType]>,
) -> Vec<String> {
    levelled_epic_types(creatable, levels)
        .into_iter()
        .map(|kind| kind.id)
        .collect()
}

#[must_use]
pub fn is_epic_type(kind: &IssueType) -> bool {
    match kind.hierarchy_level {
        Some(level) => level == EPIC_LEVEL,
        None => kind.name == "Epic",
    }
}

#[must_use]
pub fn is_standard(kind: &IssueType) -> bool {
    !kind.subtask
        && match kind.hierarchy_level {
            Some(level) => level == 0,
            None => kind.name != "Epic",
        }
}

impl Filters {
    #[must_use]
    pub fn active(&self) -> bool {
        self.type_id.is_some()
            || !self.type_ids.is_empty()
            || !self.text.trim().is_empty()
            || self.values.active()
    }

    #[must_use]
    pub fn sent(&self) -> IssueFilter {
        IssueFilter {
            types: self.type_ids.clone(),
            text: SearchText::read(&self.text),
            people: self.values.picks(),
        }
    }

    pub fn reset(&mut self) {
        self.clear_except_text();
        self.text.clear();
        self.revision += 1;
    }

    pub fn clear_except_text(&mut self) {
        self.type_id = None;
        self.type_ids.clear();
        self.types_open = false;
        self.values.reset();
    }

    #[must_use]
    pub fn needle(&self) -> Option<String> {
        needle_of(&self.text)
    }

    #[cfg(test)]
    #[must_use]
    pub fn matches(&self, row: &IssueRow) -> bool {
        self.matches_with(row, self.needle().as_deref())
    }

    #[must_use]
    pub fn matches_with(&self, row: &IssueRow, needle: Option<&str>) -> bool {
        self.matches_except(row, needle, None)
    }

    fn matches_type(&self, row: &IssueRow) -> bool {
        self.type_id.as_ref().is_none_or(|id| {
            row.fields.issuetype.as_ref().map(|kind| kind.id.as_str()) == Some(id.as_str())
        })
    }

    pub fn tick_type(&mut self, id: &str, offered: &[IssueType]) {
        if let Some(at) = self.type_ids.iter().position(|ticked| ticked == id) {
            self.type_ids.remove(at);
            return;
        }
        if offered.iter().any(|kind| kind.id == id) {
            self.type_ids.push(id.to_owned());
            self.type_ids.sort_by_key(|ticked| {
                offered
                    .iter()
                    .position(|kind| &kind.id == ticked)
                    .unwrap_or(usize::MAX)
            });
        }
    }

    #[must_use]
    pub fn matches_except(
        &self,
        row: &IssueRow,
        needle: Option<&str>,
        except: Option<Pill>,
    ) -> bool {
        self.matches_type(row)
            && self.values.passes_except(row, except)
            && matches_text(row, needle)
    }
}

pub(crate) fn matches_text(row: &IssueRow, needle: Option<&str>) -> bool {
    needle.is_none_or(|needle| {
        contains_needle(&row.key, needle) || contains_needle(&row.fields.summary, needle)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_type_is_judged_by_its_level_never_by_its_name() {
        let kind = |id: &str, name: &str, level: Option<i32>| IssueType {
            id: id.to_owned(),
            name: name.to_owned(),
            hierarchy_level: level,
            subtask: false,
        };
        let creatable = [
            kind("1", "Epic", Some(0)),
            kind("2", "Saga", Some(1)),
            kind("3", "Initiative", None),
            kind("4", "Chore", None),
        ];
        let levels = [
            kind("3", "Initiative", Some(1)),
            kind("4", "Chore", Some(0)),
        ];
        let names = |level| {
            levelled_types(&creatable, Some(&levels), level)
                .into_iter()
                .map(|kind| kind.name)
                .collect::<Vec<_>>()
        };

        assert_eq!(names(0), ["Epic", "Chore"]);
        assert_eq!(names(1), ["Saga", "Initiative"]);
    }
    use crate::state::value_filters::{Pill, ValueKey};
    use crate::test_rows::row_with;

    fn kind(subtask: bool, level: Option<i32>) -> IssueType {
        IssueType {
            id: "9".to_string(),
            name: "Incident".to_string(),
            hierarchy_level: level,
            subtask,
        }
    }

    fn typed(mut row: IssueRow, id: &str) -> IssueRow {
        row.fields.issuetype = Some(IssueType {
            id: id.to_string(),
            name: id.to_string(),
            hierarchy_level: Some(0),
            subtask: false,
        });
        row
    }

    fn with_text(text: &str) -> Filters {
        Filters {
            text: text.to_string(),
            ..Filters::default()
        }
    }

    fn shown(filters: &Filters, rows: &[IssueRow]) -> Vec<String> {
        rows.iter()
            .filter(|row| filters.matches(row))
            .map(|row| row.key.clone())
            .collect()
    }

    fn case_rows() -> Vec<IssueRow> {
        vec![
            row_with("CASE-1", "Login fails", "To Do"),
            row_with("CASE-12", "Export", "To Do"),
            row_with("CASE-2", "Case study", "To Do"),
            row_with("CASE-3", "Other", "To Do"),
        ]
    }

    #[test]
    fn a_standard_type_is_level_zero_or_unleveled_and_not_a_subtask() {
        assert!(is_standard(&kind(false, Some(0))));
        assert!(is_standard(&kind(false, None)));
        assert!(!is_standard(&kind(false, Some(1))));
        assert!(!is_standard(&kind(true, Some(-1))));
        assert!(!is_standard(&kind(true, Some(0))));
        assert!(!is_standard(&kind(true, None)));
    }

    #[test]
    fn the_text_matches_key_and_summary_ignoring_case_and_surrounding_blanks() {
        let rows = case_rows();

        for text in ["case-1", "CASE-1", "  case-1  "] {
            assert_eq!(shown(&with_text(text), &rows), ["CASE-1", "CASE-12"]);
        }
        assert_eq!(shown(&with_text("login"), &rows), ["CASE-1"]);
        assert_eq!(shown(&with_text("study"), &rows), ["CASE-2"]);
    }

    #[test]
    fn the_text_reads_the_key_and_the_summary_apart() {
        let rows = vec![row_with("CASE-1", "2 fails", "To Do")];

        assert_eq!(shown(&with_text("1 2"), &rows).len(), 0);
    }

    #[test]
    fn blank_only_text_is_no_filter_and_keeps_every_row() {
        let rows = case_rows();
        let blank = with_text("   ");

        assert!(!blank.active());
        assert_eq!(shown(&blank, &rows).len(), 4);
    }

    #[test]
    fn a_filter_is_active_for_a_type_or_for_text_with_a_character() {
        assert!(!Filters::default().active());
        assert!(with_text(" x ").active());
        assert!(
            Filters {
                type_id: Some("1".to_string()),
                ..Filters::default()
            }
            .active()
        );
    }

    #[test]
    fn the_type_matches_the_rows_own_type_id_and_ands_with_the_text() {
        let rows = vec![
            typed(row_with("CASE-1", "Login", "To Do"), "10"),
            typed(row_with("CASE-2", "Login", "To Do"), "11"),
            typed(row_with("CASE-3", "Other", "To Do"), "10"),
        ];
        let both = Filters {
            type_id: Some("10".to_string()),
            text: "login".to_string(),
            revision: 0,
            values: ValueFilters::default(),
            ..Filters::default()
        };

        assert_eq!(shown(&both, &rows), ["CASE-1"]);
        let mut untyped = row_with("CASE-4", "Login", "To Do");
        untyped.fields.issuetype = None;
        assert!(!both.matches(&untyped));
    }

    #[test]
    fn the_case_fold_follows_unicode() {
        let rows = vec![row_with("CASE-1", "Été", "To Do")];

        assert_eq!(shown(&with_text("ÉTÉ"), &rows), ["CASE-1"]);
    }

    #[test]
    fn what_is_sent_holds_the_types_the_text_clause_and_the_people() {
        let mut filters = Filters {
            type_ids: vec!["2".to_owned()],
            text: " export ".to_owned(),
            ..Filters::default()
        };
        filters.values.toggle(Pill::Assignee, ValueKey::None);

        let sent = filters.sent();

        assert_eq!(sent.types, ["2"]);
        assert_eq!(sent.text, SearchText::read("export "));
        assert!(!sent.people.is_empty());
        assert!(
            Filters {
                text: "\"".to_owned(),
                ..Filters::default()
            }
            .sent()
            .is_empty()
        );
    }

    #[test]
    fn reset_clears_both_filters_and_moves_the_revision() {
        let mut filters = Filters {
            type_id: Some("1".to_string()),
            text: "x".to_string(),
            values: ValueFilters::default(),
            revision: 4,
            ..Filters::default()
        };
        filters
            .values
            .toggle(Pill::Status, ValueKey::Status("To Do".to_string()));
        filters.values.open_list(Pill::Status);
        let search_revision = filters.values.search_revision;

        filters.reset();

        assert_eq!(filters.type_id, None);
        assert_eq!(filters.text, "");
        assert_eq!(filters.revision, 5);
        assert!(!filters.values.active());
        assert_eq!(filters.values.open, None);
        assert!(filters.values.search_revision > search_revision);
    }

    #[test]
    fn the_chips_lead_with_all_types_and_select_the_chosen_one() {
        let offered = [named("1", "bug", Some(0)), named("2", "Story", Some(0))];

        let chips = type_chips(&offered, Some("2"));

        let shown: Vec<(&str, &str, bool)> = chips
            .iter()
            .map(|chip| (chip.name.as_str(), chip.letter.as_str(), chip.selected))
            .collect();
        assert_eq!(
            shown,
            [
                ("All types", "A", false),
                ("bug", "B", false),
                ("Story", "S", true)
            ]
        );
        assert!(type_chips(&offered, None)[0].selected);
    }

    #[test]
    fn a_ticked_value_makes_the_filters_active_and_narrows_the_rows() {
        let mut filters = Filters::default();
        filters.values.tick_label("ui");
        let mut labelled = row_with("CASE-1", "a", "To Do");
        labelled.fields.labels = vec!["ui".to_string()];
        let rows = vec![labelled, row_with("CASE-2", "b", "To Do")];

        assert!(filters.active());
        assert_eq!(shown(&filters, &rows), ["CASE-1"]);
    }

    fn named(id: &str, name: &str, level: Option<i32>) -> IssueType {
        IssueType {
            id: id.to_string(),
            name: name.to_string(),
            hierarchy_level: level,
            subtask: false,
        }
    }

    #[test]
    fn the_epic_types_follow_the_level_and_never_the_name() {
        let creatable = vec![
            named("1", "Epic", Some(0)),
            named("2", "Initiative", Some(1)),
            named("3", "Saga", Some(1)),
        ];

        assert_eq!(levelled_epic_type_ids(&creatable, None), ["2", "3"]);
        assert!(!lacks_levels(&creatable));
    }

    #[test]
    fn a_type_with_no_level_takes_the_level_of_its_id_in_the_project_types() {
        let creatable = vec![
            named("1", "Task", None),
            named("2", "Saga", None),
            named("3", "Absent", None),
            named("4", "Own", Some(0)),
        ];
        let levels = vec![
            named("1", "Task", Some(0)),
            named("2", "Saga", Some(1)),
            named("4", "Own", Some(1)),
            named("9", "Cannot create", Some(1)),
        ];

        assert!(lacks_levels(&creatable));
        assert_eq!(levelled_epic_type_ids(&creatable, Some(&levels)), ["2"]);
        assert_eq!(
            levelled_epic_type_ids(&creatable, None),
            Vec::<String>::new()
        );
    }

    #[test]
    fn ticking_a_type_toggles_it_and_keeps_the_offered_order() {
        let kind = |id: &str| IssueType {
            id: id.to_owned(),
            name: format!("Type {id}"),
            hierarchy_level: Some(0),
            subtask: false,
        };
        let offered = [kind("3"), kind("1"), kind("2")];
        let mut filters = Filters::default();

        filters.tick_type("2", &offered);
        filters.tick_type("3", &offered);
        assert_eq!(filters.type_ids, ["3", "2"]);
        assert!(filters.active());

        filters.tick_type("2", &offered);
        assert_eq!(filters.type_ids, ["3"]);

        filters.tick_type("9", &offered);
        assert_eq!(filters.type_ids, ["3"]);

        filters.reset();
        assert!(!filters.active());
    }
}
