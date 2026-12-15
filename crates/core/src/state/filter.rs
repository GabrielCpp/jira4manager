use jira_api::{IssueType, ParentType};

use super::issue_filter::IssueFilter;
use super::search_text::SearchText;
use super::value_filters::ValueFilters;

pub const EPIC_LEVEL: i32 = 1;
pub const EPIC_PARENT: ParentType = ParentType {
    hierarchy_level: Some(EPIC_LEVEL),
};
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filters {
    pub type_ids: Vec<String>,
    pub types_open: bool,
    pub text: String,
    pub values: ValueFilters,
    pub revision: u64,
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
        !self.type_ids.is_empty() || !self.text.trim().is_empty() || self.values.active()
    }

    #[must_use]
    pub fn sent(&self) -> IssueFilter {
        IssueFilter {
            types: self.type_ids.clone(),
            text: SearchText::read(&self.text),
            picks: self.values.picks(),
        }
    }

    pub fn reset(&mut self) {
        self.clear_except_text();
        self.text.clear();
        self.revision += 1;
    }

    pub fn clear_except_text(&mut self) {
        self.type_ids.clear();
        self.types_open = false;
        self.values.reset();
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

    fn kind(subtask: bool, level: Option<i32>) -> IssueType {
        IssueType {
            id: "9".to_string(),
            name: "Incident".to_string(),
            hierarchy_level: level,
            subtask,
        }
    }

    fn with_text(text: &str) -> Filters {
        Filters {
            text: text.to_string(),
            ..Filters::default()
        }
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
    fn a_filter_is_active_for_a_type_or_for_text_with_a_character() {
        assert!(!Filters::default().active());
        assert!(with_text(" x ").active());
        assert!(
            Filters {
                type_ids: vec!["1".to_string()],
                ..Filters::default()
            }
            .active()
        );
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
        assert!(!sent.picks.is_empty());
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
            type_ids: vec!["1".to_string()],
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

        assert_eq!(filters.type_ids, Vec::<String>::new());
        assert_eq!(filters.text, "");
        assert_eq!(filters.revision, 5);
        assert!(!filters.values.active());
        assert_eq!(filters.values.open, None);
        assert!(filters.values.search_revision > search_revision);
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
