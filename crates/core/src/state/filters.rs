use std::collections::HashSet;

use jira_api::{IssueRow, IssueType, ParentType};

use super::value_filters::{LabelMode, Pill, ValueFilters, ValueKey, quote};
use crate::copy;
use crate::snapshot::TypeChip;

pub const EPIC_LEVEL: i32 = 1;
pub const EPIC_PARENT: ParentType = ParentType {
    hierarchy_level: Some(EPIC_LEVEL),
};
const ORDER: &str = "ORDER BY priority DESC, updated DESC";
const BOARD_ORDER: &str = "ORDER BY Rank ASC";
const DONE_OFF: &str = "statusCategory != Done";
const DONE_ON: &str = "(statusCategory != Done OR (statusCategory = Done AND updated >= -30d))";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filters {
    pub type_id: Option<String>,
    pub text: String,
    pub values: ValueFilters,
    pub revision: u64,
    pub pinned: HashSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    type_id: Option<String>,
    text: String,
    values: ([Vec<ValueKey>; 5], LabelMode),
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

fn narrowing_clauses(type_name: Option<&str>, values: &ValueFilters, text: &str) -> Vec<String> {
    let mut clauses = vec![match type_name {
        None => "issuetype in standardIssueTypes()".to_string(),
        Some(name) => format!("issuetype = {}", quote(name)),
    }];
    clauses.extend(values.jql_clauses());
    let trimmed = text.trim();
    if !trimmed.is_empty() {
        clauses.push(format!("text ~ {}", quote(trimmed)));
    }
    clauses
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
        self.type_id.is_some() || !self.text.trim().is_empty() || self.values.active()
    }

    pub fn reset(&mut self) {
        self.type_id = None;
        self.text.clear();
        self.values.reset();
        self.revision += 1;
        self.pinned.clear();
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

    #[must_use]
    pub fn lists(&self, row: &IssueRow, needle: Option<&str>) -> bool {
        self.pinned.contains(&row.key) || self.matches_with(row, needle)
    }

    #[must_use]
    pub fn selection(&self) -> Selection {
        Selection {
            type_id: self.type_id.clone(),
            text: self.text.clone(),
            values: self.values.selection(),
        }
    }

    #[must_use]
    pub fn matches_except(
        &self,
        row: &IssueRow,
        needle: Option<&str>,
        except: Option<Pill>,
    ) -> bool {
        if let Some(id) = &self.type_id {
            let own = row.fields.issuetype.as_ref().map(|kind| kind.id.as_str());
            if own != Some(id.as_str()) {
                return false;
            }
        }
        if !self.values.passes_except(row, except) {
            return false;
        }
        match needle {
            Some(needle) => {
                contains_needle(&row.key, needle) || contains_needle(&row.fields.summary, needle)
            }
            None => true,
        }
    }

    #[must_use]
    pub fn jql(
        project: &str,
        type_name: Option<&str>,
        values: &ValueFilters,
        text: &str,
        show_done: bool,
    ) -> String {
        let mut clauses = vec![format!("project = {project}")];
        clauses.extend(narrowing_clauses(type_name, values, text));
        clauses.push(if show_done { DONE_ON } else { DONE_OFF }.to_string());
        format!("{} {ORDER}", clauses.join(" AND "))
    }

    #[must_use]
    pub fn board_jql(
        project: &str,
        scope: Option<&str>,
        type_name: Option<&str>,
        values: &ValueFilters,
        text: &str,
    ) -> String {
        let mut clauses = vec![format!("project = {project}")];
        clauses.extend(scope.map(str::to_owned));
        clauses.extend(narrowing_clauses(type_name, values, text));
        format!("{} {BOARD_ORDER}", clauses.join(" AND "))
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

    fn done_clause(on: bool) -> &'static str {
        if on { DONE_ON } else { DONE_OFF }
    }

    #[test]
    fn the_echo_matches_the_storys_examples() {
        let tail = " ORDER BY priority DESC, updated DESC";
        let cases = [
            (
                None,
                "",
                false,
                "project = CASE AND issuetype in standardIssueTypes() AND statusCategory != Done",
            ),
            (
                Some("Bug"),
                "",
                false,
                "project = CASE AND issuetype = \"Bug\" AND statusCategory != Done",
            ),
            (
                Some("Bug"),
                "login",
                false,
                "project = CASE AND issuetype = \"Bug\" AND text ~ \"login\" AND statusCategory != Done",
            ),
            (
                None,
                "  login  ",
                false,
                "project = CASE AND issuetype in standardIssueTypes() AND text ~ \"login\" AND statusCategory != Done",
            ),
            (
                None,
                "   ",
                false,
                "project = CASE AND issuetype in standardIssueTypes() AND statusCategory != Done",
            ),
            (
                None,
                "",
                true,
                "project = CASE AND issuetype in standardIssueTypes() AND (statusCategory != Done OR (statusCategory = Done AND updated >= -30d))",
            ),
            (
                Some("Bug"),
                "login",
                true,
                "project = CASE AND issuetype = \"Bug\" AND text ~ \"login\" AND (statusCategory != Done OR (statusCategory = Done AND updated >= -30d))",
            ),
            (
                Some("Service Request"),
                "say \"hi\"",
                false,
                "project = CASE AND issuetype = \"Service Request\" AND text ~ \"say \\\"hi\\\"\" AND statusCategory != Done",
            ),
        ];

        for (name, text, show_done, head) in cases {
            assert_eq!(
                Filters::jql("CASE", name, &ValueFilters::default(), text, show_done),
                format!("{head}{tail}")
            );
            assert!(head.contains(done_clause(show_done)));
        }
    }

    #[test]
    fn a_board_echo_orders_the_scope_before_the_narrowing_and_ends_by_rank() {
        let mut values = ValueFilters::default();
        values.tick_label("intake");
        let scope = "(sprint in openSprints() OR (sprint is EMPTY AND statusCategory != Done))";

        assert_eq!(
            Filters::board_jql("CASE", Some(scope), Some("Bug"), &values, ""),
            "project = CASE AND (sprint in openSprints() OR (sprint is EMPTY AND statusCategory != Done)) AND issuetype = \"Bug\" AND labels in (\"intake\") ORDER BY Rank ASC"
        );
        assert_eq!(
            Filters::board_jql(
                "CASE1",
                Some("status in (\"Backlog\")"),
                None,
                &ValueFilters::default(),
                " say \"hi\" "
            ),
            "project = CASE1 AND status in (\"Backlog\") AND issuetype in standardIssueTypes() AND text ~ \"say \\\"hi\\\"\" ORDER BY Rank ASC"
        );
        assert_eq!(
            Filters::board_jql("CASE1", None, Some("Bug"), &ValueFilters::default(), ""),
            "project = CASE1 AND issuetype = \"Bug\" ORDER BY Rank ASC"
        );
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

    #[test]
    fn the_value_clauses_follow_the_type_and_come_before_the_text() {
        let mut values = ValueFilters::default();
        values.toggle(Pill::Status, ValueKey::Status("In Progress".to_string()));
        values.set_mode(crate::state::value_filters::LabelMode::All);
        values.tick_label("ui");
        values.tick_label("urgent");

        assert_eq!(
            Filters::jql("CASE", Some("Bug"), &values, "x", false),
            "project = CASE AND issuetype = \"Bug\" AND labels = \"ui\" AND labels = \"urgent\" AND status in (\"In Progress\") AND text ~ \"x\" AND statusCategory != Done ORDER BY priority DESC, updated DESC"
        );
    }

    #[test]
    fn the_echo_writes_each_backslash_twice_before_escaping_quotes() {
        assert_eq!(
            Filters::jql("CASE", None, &ValueFilters::default(), "a\\b", false),
            "project = CASE AND issuetype in standardIssueTypes() AND text ~ \"a\\\\b\" AND statusCategory != Done ORDER BY priority DESC, updated DESC"
        );
    }

    #[test]
    fn a_type_name_with_a_quote_or_a_backslash_is_escaped_like_the_text() {
        assert_eq!(
            Filters::jql(
                "CASE",
                Some("Odd \"one\" a\\b"),
                &ValueFilters::default(),
                "",
                false
            ),
            "project = CASE AND issuetype = \"Odd \\\"one\\\" a\\\\b\" AND statusCategory != Done ORDER BY priority DESC, updated DESC"
        );
    }

    #[test]
    fn a_type_name_with_a_jql_reserved_character_is_quoted() {
        for name in ["Bug/Fix", "Sub,task", "Q&A", "Idea (new)", "Bug"] {
            assert_eq!(
                Filters::jql("CASE", Some(name), &ValueFilters::default(), "", false),
                format!(
                    "project = CASE AND issuetype = \"{name}\" AND statusCategory != Done ORDER BY priority DESC, updated DESC"
                ),
                "{name}"
            );
        }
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
}
