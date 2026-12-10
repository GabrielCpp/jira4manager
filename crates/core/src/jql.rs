use jira_api::IssueRow;

use crate::state::filters::{is_standard, matches_text, needle_of};
use crate::state::groups::GroupKind;
use crate::state::value_filters::{LabelMode, Pill};
pub use crate::state::value_filters::{Picks, ValueFilters, ValueKey};

const ORDER: &str = "ORDER BY priority DESC, updated DESC";
const BOARD_ORDER: &str = "ORDER BY Rank ASC";
const DONE_OFF: &str = "statusCategory != Done";
const DONE_ON: &str = "(statusCategory != Done OR (statusCategory = Done AND updated >= -30d))";
const IN_PROGRESS: &str = "statusCategory = \"In Progress\"";
const TODO: &str = "statusCategory = \"To Do\"";
const DONE_RECENT: &str = "statusCategory = Done AND updated >= -30d";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListQuery {
    pub kind: GroupKind,
    pub project: String,
    pub type_ids: Vec<String>,
    pub text: Option<String>,
    pub picks: Picks,
}

impl ListQuery {
    #[must_use]
    pub fn of(
        kind: GroupKind,
        project: &str,
        scope_type_ids: &[String],
        chosen_type: Option<&str>,
        text: &str,
    ) -> Self {
        let type_ids = match chosen_type {
            Some(id) => vec![id.to_owned()],
            None => scope_type_ids.to_vec(),
        };
        let trimmed = text.trim();
        Self {
            kind,
            project: project.to_owned(),
            type_ids,
            text: (!trimmed.is_empty()).then(|| trimmed.to_owned()),
            picks: Picks::default(),
        }
    }

    #[must_use]
    pub fn with_picks(mut self, picks: Picks) -> Self {
        self.picks = picks;
        self
    }

    #[must_use]
    pub fn jql(&self) -> String {
        format!("{} {ORDER}", self.count_jql())
    }

    #[must_use]
    pub fn count_jql(&self) -> String {
        let category = match self.kind {
            GroupKind::InProgress => IN_PROGRESS,
            GroupKind::ToDo => TODO,
            GroupKind::Done => DONE_RECENT,
        };
        let mut clauses = vec![format!("project = {}", self.project), category.to_owned()];
        if !self.type_ids.is_empty() {
            clauses.push(format!("issuetype in ({})", self.type_ids.join(", ")));
        }
        clauses.extend(value_clauses(&self.picks));
        clauses.extend(
            self.text
                .as_deref()
                .map(|text| format!("text ~ {}", quote(text))),
        );
        clauses.join(" AND ")
    }

    #[must_use]
    pub fn counts(&self) -> bool {
        !self.type_ids.is_empty()
    }

    #[must_use]
    pub fn unfiltered(kind: GroupKind, project: &str, scope_type_ids: &[String]) -> Self {
        Self::of(kind, project, scope_type_ids, None, "")
    }

    #[must_use]
    pub fn is_unfiltered(&self, scope_type_ids: &[String]) -> bool {
        self.text.is_none() && self.type_ids == scope_type_ids && self.picks.is_empty()
    }

    #[must_use]
    pub fn admits(&self, row: &IssueRow) -> bool {
        let kind = row.fields.issuetype.as_ref();
        let typed = if self.type_ids.is_empty() {
            kind.is_none_or(is_standard)
        } else {
            kind.is_some_and(|kind| self.type_ids.contains(&kind.id))
        };
        typed
            && self.picks.passes(row)
            && matches_text(
                row,
                needle_of(self.text.as_deref().unwrap_or_default()).as_deref(),
            )
    }
}

#[must_use]
pub fn issues_echo(
    project: &str,
    type_name: Option<&str>,
    values: &ValueFilters,
    text: &str,
    show_done: bool,
) -> String {
    let mut clauses = vec![format!("project = {project}")];
    clauses.extend(narrowing_clauses(type_name, &values.picks(), text));
    clauses.push(if show_done { DONE_ON } else { DONE_OFF }.to_string());
    format!("{} {ORDER}", clauses.join(" AND "))
}

#[must_use]
pub fn board_echo(
    project: &str,
    scope: Option<&str>,
    type_name: Option<&str>,
    values: &ValueFilters,
    text: &str,
) -> String {
    let mut clauses = vec![format!("project = {project}")];
    clauses.extend(scope.map(str::to_owned));
    clauses.extend(narrowing_clauses(type_name, &values.picks(), text));
    format!("{} {BOARD_ORDER}", clauses.join(" AND "))
}

#[must_use]
pub fn value_clauses(values: &Picks) -> Vec<String> {
    let mut clauses = Vec::new();
    clauses.extend(epic_clause(values));
    clauses.extend(label_clauses(values));
    clauses.extend(assignee_clause(values));
    clauses.extend(priority_clause(values));
    clauses.extend(status_clause(values));
    clauses
}

#[must_use]
pub fn status_in(names: &[&str]) -> Option<String> {
    let quoted: Vec<String> = names.iter().map(|name| quote(name)).collect();
    (!quoted.is_empty()).then(|| format!("status in ({})", quoted.join(", ")))
}

fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn narrowing_clauses(type_name: Option<&str>, values: &Picks, text: &str) -> Vec<String> {
    let mut clauses = vec![match type_name {
        None => "issuetype in standardIssueTypes()".to_string(),
        Some(name) => format!("issuetype = {}", quote(name)),
    }];
    clauses.extend(value_clauses(values));
    let trimmed = text.trim();
    if !trimmed.is_empty() {
        clauses.push(format!("text ~ {}", quote(trimmed)));
    }
    clauses
}

fn either(listed: Option<String>, empty: Option<String>) -> Option<String> {
    match (listed, empty) {
        (Some(listed), Some(empty)) => Some(format!("({listed} OR {empty})")),
        (Some(only), None) | (None, Some(only)) => Some(only),
        (None, None) => None,
    }
}

fn epic_clause(values: &Picks) -> Option<String> {
    let keys: Vec<&str> = values
        .ticked(Pill::Epic)
        .iter()
        .filter_map(|key| match key {
            ValueKey::Epic { key, .. } => Some(key.as_str()),
            _ => None,
        })
        .collect();
    let listed = (!keys.is_empty()).then(|| format!("parent in ({})", keys.join(", ")));
    let none = values
        .ticked(Pill::Epic)
        .contains(&ValueKey::None)
        .then(|| "parent is EMPTY".to_string());
    either(listed, none)
}

fn label_clauses(values: &Picks) -> Vec<String> {
    let labels: Vec<String> = values
        .ticked(Pill::Label)
        .iter()
        .filter_map(|key| match key {
            ValueKey::Label(text) => Some(quote(text)),
            _ => None,
        })
        .collect();
    match values.label_mode() {
        LabelMode::All => labels
            .iter()
            .map(|label| format!("labels = {label}"))
            .collect(),
        LabelMode::Any => {
            let listed = (!labels.is_empty()).then(|| format!("labels in ({})", labels.join(", ")));
            let none = values
                .ticked(Pill::Label)
                .contains(&ValueKey::None)
                .then(|| "labels is EMPTY".to_string());
            either(listed, none).into_iter().collect()
        }
    }
}

fn assignee_clause(values: &Picks) -> Option<String> {
    let ids: Vec<String> = values
        .ticked(Pill::Assignee)
        .iter()
        .filter_map(|key| match key {
            ValueKey::Person { account_id, .. } => Some(quote(account_id)),
            _ => None,
        })
        .collect();
    let listed = (!ids.is_empty()).then(|| format!("assignee in ({})", ids.join(", ")));
    let none = values
        .ticked(Pill::Assignee)
        .contains(&ValueKey::None)
        .then(|| "assignee is EMPTY".to_string());
    either(listed, none)
}

fn priority_clause(values: &Picks) -> Option<String> {
    let names: Vec<String> = values
        .ticked(Pill::Priority)
        .iter()
        .filter_map(|key| match key {
            ValueKey::Priority { name, .. } => Some(quote(name)),
            _ => None,
        })
        .collect();
    (!names.is_empty()).then(|| format!("priority in ({})", names.join(", ")))
}

fn status_clause(values: &Picks) -> Option<String> {
    let names: Vec<&str> = values
        .ticked(Pill::Status)
        .iter()
        .filter_map(|key| match key {
            ValueKey::Status(name) => Some(name.as_str()),
            _ => None,
        })
        .collect();
    status_in(&names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_rows::{epic, person, priority};

    fn scope() -> Vec<String> {
        vec!["10001".to_string(), "10002".to_string()]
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
                issues_echo("CASE", name, &ValueFilters::default(), text, show_done),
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
            board_echo("CASE", Some(scope), Some("Bug"), &values, ""),
            "project = CASE AND (sprint in openSprints() OR (sprint is EMPTY AND statusCategory != Done)) AND issuetype = \"Bug\" AND labels in (\"intake\") ORDER BY Rank ASC"
        );
        assert_eq!(
            board_echo(
                "CASE1",
                Some("status in (\"Backlog\")"),
                None,
                &ValueFilters::default(),
                " say \"hi\" "
            ),
            "project = CASE1 AND status in (\"Backlog\") AND issuetype in standardIssueTypes() AND text ~ \"say \\\"hi\\\"\" ORDER BY Rank ASC"
        );
        assert_eq!(
            board_echo("CASE1", None, Some("Bug"), &ValueFilters::default(), ""),
            "project = CASE1 AND issuetype = \"Bug\" ORDER BY Rank ASC"
        );
    }

    #[test]
    fn the_value_clauses_follow_the_type_and_come_before_the_text() {
        let mut values = ValueFilters::default();
        values.toggle(Pill::Status, ValueKey::Status("In Progress".to_string()));
        values.set_mode(LabelMode::All);
        values.tick_label("ui");
        values.tick_label("urgent");

        assert_eq!(
            issues_echo("CASE", Some("Bug"), &values, "x", false),
            "project = CASE AND issuetype = \"Bug\" AND labels = \"ui\" AND labels = \"urgent\" AND status in (\"In Progress\") AND text ~ \"x\" AND statusCategory != Done ORDER BY priority DESC, updated DESC"
        );
    }

    #[test]
    fn the_echo_writes_each_backslash_twice_before_escaping_quotes() {
        assert_eq!(
            issues_echo("CASE", None, &ValueFilters::default(), "a\\b", false),
            "project = CASE AND issuetype in standardIssueTypes() AND text ~ \"a\\\\b\" AND statusCategory != Done ORDER BY priority DESC, updated DESC"
        );
    }

    #[test]
    fn a_type_name_with_a_quote_or_a_backslash_is_escaped_like_the_text() {
        assert_eq!(
            issues_echo(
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
                issues_echo("CASE", Some(name), &ValueFilters::default(), "", false),
                format!(
                    "project = CASE AND issuetype = \"{name}\" AND statusCategory != Done ORDER BY priority DESC, updated DESC"
                ),
                "{name}"
            );
        }
    }

    #[test]
    fn a_status_clause_quotes_and_escapes_each_name_and_is_absent_with_none() {
        assert_eq!(
            status_in(&["To Do", "Say \"go\"", "a\\b"]).as_deref(),
            Some("status in (\"To Do\", \"Say \\\"go\\\"\", \"a\\\\b\")")
        );
        assert_eq!(status_in(&[]), None);
    }

    fn every_pick() -> ValueFilters {
        let mut values = ValueFilters::default();
        values.toggle(Pill::Status, ValueKey::Status("To Do".to_string()));
        values.toggle(Pill::Status, ValueKey::Status("In Progress".to_string()));
        values.toggle(Pill::Priority, priority("3", "Medium"));
        values.toggle(Pill::Priority, priority("2", "High"));
        values.toggle(Pill::Assignee, ValueKey::None);
        values.toggle(Pill::Assignee, person("b", "Zed"));
        values.toggle(Pill::Assignee, person("a", "Ana"));
        values.tick_label("a\"b\\c");
        values.toggle(Pill::Label, ValueKey::None);
        values.toggle(Pill::Epic, ValueKey::None);
        values.toggle(Pill::Epic, epic("A-10", "Ten"));
        values.toggle(Pill::Epic, epic("A-9", "Nine"));
        values
    }

    #[test]
    fn no_tick_writes_no_clause() {
        assert_eq!(value_clauses(&Picks::default()), Vec::<String>::new());
    }

    #[test]
    fn every_pill_writes_its_clause_in_the_fixed_order_with_values_in_list_order() {
        let values = every_pick();

        assert_eq!(
            value_clauses(&values.picks()),
            vec![
                "(parent in (A-9, A-10) OR parent is EMPTY)",
                "(labels in (\"a\\\"b\\\\c\") OR labels is EMPTY)",
                "(assignee in (\"a\", \"b\") OR assignee is EMPTY)",
                "priority in (\"High\", \"Medium\")",
                "status in (\"In Progress\", \"To Do\")",
            ]
        );
    }

    #[test]
    fn the_none_entry_alone_writes_is_empty() {
        let mut values = ValueFilters::default();
        values.toggle(Pill::Epic, ValueKey::None);
        values.toggle(Pill::Label, ValueKey::None);
        values.toggle(Pill::Assignee, ValueKey::None);

        assert_eq!(
            value_clauses(&values.picks()),
            vec!["parent is EMPTY", "labels is EMPTY", "assignee is EMPTY"]
        );
    }

    #[test]
    fn labels_under_all_write_one_equality_each_and_none_when_nothing_is_ticked() {
        let mut values = ValueFilters::default();
        values.set_mode(LabelMode::All);

        assert_eq!(value_clauses(&values.picks()), Vec::<String>::new());

        values.tick_label("urgent");
        values.tick_label("ui");

        assert_eq!(
            value_clauses(&values.picks()),
            vec!["labels = \"ui\"", "labels = \"urgent\""]
        );
    }

    #[test]
    fn a_todo_list_query_takes_the_chosen_type_and_the_trimmed_text() {
        let query = ListQuery::of(
            GroupKind::ToDo,
            "CASE",
            &scope(),
            Some("10001"),
            "  export timeout ",
        );

        assert_eq!(
            query.jql(),
            "project = CASE AND statusCategory = \"To Do\" AND issuetype in (10001) AND text ~ \"export timeout\" ORDER BY priority DESC, updated DESC"
        );
    }

    #[test]
    fn a_todo_list_query_without_a_chosen_type_lists_every_scope_type() {
        let query = ListQuery::of(GroupKind::ToDo, "CASE", &scope(), None, "");

        assert_eq!(query.type_ids, scope());
        assert_eq!(
            query.jql(),
            "project = CASE AND statusCategory = \"To Do\" AND issuetype in (10001, 10002) ORDER BY priority DESC, updated DESC"
        );
    }

    #[test]
    fn blank_text_writes_no_text_clause() {
        let query = ListQuery::of(GroupKind::ToDo, "CASE", &scope(), None, "  \t ");

        assert_eq!(query.text, None);
        assert!(!query.jql().contains("text ~"));
    }

    #[test]
    fn a_list_query_with_no_type_ids_leaves_the_type_clause_out_and_counts_nothing() {
        let query = ListQuery::of(GroupKind::ToDo, "CASE", &[], None, "");

        assert_eq!(
            query.jql(),
            "project = CASE AND statusCategory = \"To Do\" ORDER BY priority DESC, updated DESC"
        );
        assert!(!query.counts());
        assert!(ListQuery::of(GroupKind::ToDo, "CASE", &scope(), None, "").counts());
    }

    #[test]
    fn each_group_searches_its_category_the_done_one_over_the_last_thirty_days() {
        let jql = |kind| ListQuery::of(kind, "CASE", &scope(), None, "export").jql();
        let count = |kind| ListQuery::of(kind, "CASE", &[], None, "").count_jql();

        assert_eq!(
            jql(GroupKind::InProgress),
            "project = CASE AND statusCategory = \"In Progress\" AND issuetype in (10001, 10002) AND text ~ \"export\" ORDER BY priority DESC, updated DESC"
        );
        assert_eq!(
            jql(GroupKind::Done),
            "project = CASE AND statusCategory = Done AND updated >= -30d AND issuetype in (10001, 10002) AND text ~ \"export\" ORDER BY priority DESC, updated DESC"
        );
        assert_eq!(
            count(GroupKind::InProgress),
            "project = CASE AND statusCategory = \"In Progress\""
        );
        assert_eq!(
            count(GroupKind::Done),
            "project = CASE AND statusCategory = Done AND updated >= -30d"
        );
    }

    #[test]
    fn a_list_query_admits_a_row_of_its_types_whose_key_or_summary_holds_its_text() {
        let typed = ListQuery::of(GroupKind::ToDo, "CASE", &["1".to_owned()], None, "Export");
        let other_type = ListQuery::of(GroupKind::ToDo, "CASE", &["2".to_owned()], None, "");
        let standard = ListQuery::of(GroupKind::ToDo, "CASE", &[], None, "");
        let row = crate::test_rows::row_with("CASE-7", "export timeout", "To Do");
        let mut sub_task = row.clone();
        if let Some(kind) = sub_task.fields.issuetype.as_mut() {
            kind.subtask = true;
        }

        assert!(typed.admits(&row));
        assert!(
            !ListQuery::of(GroupKind::ToDo, "CASE", &["1".to_owned()], None, "gateway")
                .admits(&row)
        );
        assert!(!other_type.admits(&row));
        assert!(standard.admits(&row));
        assert!(!standard.admits(&sub_task));
    }

    #[test]
    fn a_quote_in_the_list_text_is_escaped() {
        let query = ListQuery::of(
            GroupKind::ToDo,
            "CASE",
            &scope(),
            None,
            "export \"timeout\"",
        );

        assert!(
            query.jql().contains("text ~ \"export \\\"timeout\\\"\""),
            "{}",
            query.jql()
        );
    }

    #[test]
    fn a_backslash_in_the_list_text_is_written_twice_before_quotes_are_escaped() {
        let query = ListQuery::of(GroupKind::ToDo, "CASE", &scope(), None, "a\\\"b");

        assert!(
            query.jql().contains("text ~ \"a\\\\\\\"b\""),
            "{}",
            query.jql()
        );
    }

    #[test]
    fn a_key_looking_text_goes_as_a_text_clause_alone() {
        let query = ListQuery::of(GroupKind::ToDo, "CASE", &scope(), None, "CASE-812");

        assert_eq!(
            query.count_jql(),
            "project = CASE AND statusCategory = \"To Do\" AND issuetype in (10001, 10002) AND text ~ \"CASE-812\""
        );
    }

    #[test]
    fn the_count_query_is_the_list_query_without_its_order() {
        let query = ListQuery::of(GroupKind::ToDo, "CASE", &scope(), Some("10002"), "x");

        assert!(!query.count_jql().contains("ORDER BY"));
        assert_eq!(
            query.jql(),
            format!("{} ORDER BY priority DESC, updated DESC", query.count_jql())
        );
    }

    #[test]
    fn a_list_query_is_unfiltered_only_with_no_text_and_every_scope_type() {
        assert!(ListQuery::unfiltered(GroupKind::ToDo, "CASE", &scope()).is_unfiltered(&scope()));
        assert!(
            ListQuery::of(GroupKind::ToDo, "CASE", &scope(), None, " ").is_unfiltered(&scope())
        );
        assert!(
            !ListQuery::of(GroupKind::ToDo, "CASE", &scope(), None, "x").is_unfiltered(&scope())
        );
        assert!(
            !ListQuery::of(GroupKind::ToDo, "CASE", &scope(), Some("10001"), "")
                .is_unfiltered(&scope())
        );
    }

    #[test]
    fn a_list_query_carries_every_picker_clause_between_the_type_and_the_text() {
        let query = ListQuery::of(GroupKind::ToDo, "CASE", &scope(), Some("10001"), " x ")
            .with_picks(every_pick().picks());

        assert_eq!(
            query.jql(),
            "project = CASE AND statusCategory = \"To Do\" AND issuetype in (10001) AND (parent in (A-9, A-10) OR parent is EMPTY) AND (labels in (\"a\\\"b\\\\c\") OR labels is EMPTY) AND (assignee in (\"a\", \"b\") OR assignee is EMPTY) AND priority in (\"High\", \"Medium\") AND status in (\"In Progress\", \"To Do\") AND text ~ \"x\" ORDER BY priority DESC, updated DESC"
        );
        assert!(!query.count_jql().contains("ORDER BY"));
    }

    #[test]
    fn the_done_query_keeps_its_window_before_the_picks() {
        let mut values = ValueFilters::default();
        values.toggle(Pill::Priority, priority("2", "High"));
        let query =
            ListQuery::of(GroupKind::Done, "CASE", &scope(), None, "").with_picks(values.picks());

        assert_eq!(
            query.count_jql(),
            "project = CASE AND statusCategory = Done AND updated >= -30d AND issuetype in (10001, 10002) AND priority in (\"High\")"
        );
    }

    #[test]
    fn a_query_with_a_pick_is_not_unfiltered_and_admits_only_rows_that_pass_it() {
        let mut values = ValueFilters::default();
        values.tick_label("ui");
        let query =
            ListQuery::of(GroupKind::ToDo, "CASE", &scope(), None, "").with_picks(values.picks());
        let mut labelled = crate::test_rows::row_with("CASE-1", "s", "To Do");
        labelled.fields.labels = vec!["ui".to_owned()];
        labelled.fields.issuetype = Some(jira_api::IssueType {
            id: "10001".to_owned(),
            name: "Bug".to_owned(),
            hierarchy_level: Some(0),
            subtask: false,
        });
        let mut other = labelled.clone();
        other.fields.labels = Vec::new();

        assert!(!query.is_unfiltered(&scope()));
        assert!(query.admits(&labelled));
        assert!(!query.admits(&other));
    }

    #[test]
    fn the_tooltip_echo_and_the_list_query_write_the_same_picker_clauses() {
        let values = every_pick();
        let echo = issues_echo("CASE", None, &values, "", false);
        let query =
            ListQuery::of(GroupKind::ToDo, "CASE", &scope(), None, "").with_picks(values.picks());

        for clause in value_clauses(&values.picks()) {
            assert!(echo.contains(&clause), "{clause}");
            assert!(query.jql().contains(&clause), "{clause}");
        }
    }
}
