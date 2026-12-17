use jira_api::IssueRow;

use crate::state::filter::is_standard;
use crate::state::groups::ListKind;
use crate::state::issue_filter::{IssueFilter, admits_picks_and_text, filter_clauses, keyless};
use crate::state::search_text::SearchText;
use crate::state::value_filters::{LabelMode, Pill};
pub use crate::state::value_filters::{Picks, ValueFilters, ValueKey};

const ORDER: &str = "ORDER BY priority DESC, updated DESC";
const NEWEST: &str = "ORDER BY updated DESC";
const RANK_ORDER: &str = "ORDER BY Rank ASC";
const DONE_OFF: &str = "statusCategory != Done";
const DONE_ON: &str = "(statusCategory != Done OR (statusCategory = Done AND updated >= -30d))";
const DONE_RECENT: &str = "statusCategory = Done AND updated >= -30d";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteQuery {
    pub project: String,
    pub text: SearchText,
}

impl PaletteQuery {
    #[must_use]
    pub fn read(project: &str, typed: &str) -> Option<Self> {
        Some(Self {
            project: project.to_owned(),
            text: SearchText::read(typed)?,
        })
    }

    #[must_use]
    pub fn jql(&self) -> String {
        format!(
            "project = {} AND {} {NEWEST}",
            self.project,
            self.text.clause()
        )
    }

    #[must_use]
    pub fn without_key(&self) -> Option<Self> {
        Some(Self {
            project: self.project.clone(),
            text: keyless(Some(&self.text))?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListQuery {
    pub kind: ListKind,
    pub project: String,
    pub type_ids: Vec<String>,
    pub text: Option<SearchText>,
    pub picks: Picks,
}

impl ListQuery {
    #[must_use]
    pub fn of(
        kind: ListKind,
        project: &str,
        scope_type_ids: &[String],
        filter: &IssueFilter,
    ) -> Self {
        let type_ids = if filter.types.is_empty() {
            scope_type_ids.to_vec()
        } else {
            filter.types.clone()
        };
        Self {
            kind,
            project: project.to_owned(),
            type_ids,
            text: filter.text.clone(),
            picks: filter.picks.clone(),
        }
    }

    #[must_use]
    pub fn jql(&self) -> String {
        let category = match self.kind {
            ListKind::Open => DONE_OFF,
            ListKind::Done => DONE_RECENT,
        };
        let mut clauses = vec![format!("project = {}", self.project), category.to_owned()];
        clauses.extend(filter_clauses(
            &self.type_ids,
            &self.picks,
            self.text.as_ref(),
        ));
        format!("{} {ORDER}", clauses.join(" AND "))
    }

    #[must_use]
    pub fn without_key(&self) -> Option<Self> {
        let mut query = self.clone();
        query.text = Some(keyless(self.text.as_ref())?);
        Some(query)
    }

    #[must_use]
    pub fn admits(&self, row: &IssueRow, judge_text: bool) -> bool {
        let kind = row.fields.issuetype.as_ref();
        let typed = if self.type_ids.is_empty() {
            kind.is_none_or(is_standard)
        } else {
            kind.is_some_and(|kind| self.type_ids.contains(&kind.id))
        };
        typed && admits_picks_and_text(&self.picks, self.text.as_ref(), row, judge_text)
    }
}

#[must_use]
pub fn issues_echo(
    project: &str,
    type_names: &[&str],
    show_done: bool,
    filter: &IssueFilter,
) -> String {
    let mut clauses = vec![format!("project = {project}")];
    clauses.push(type_clause(type_names));
    clauses.extend(value_clauses(&filter.picks));
    clauses.extend(filter.text.as_ref().map(SearchText::clause));
    clauses.push(if show_done { DONE_ON } else { DONE_OFF }.to_string());
    format!("{} {ORDER}", clauses.join(" AND "))
}

fn type_clause(type_names: &[&str]) -> String {
    match type_names {
        [] => "issuetype in standardIssueTypes()".to_string(),
        [name] => format!("issuetype = {}", quote(name)),
        names => format!(
            "issuetype in ({})",
            names
                .iter()
                .map(|name| quote(name))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

#[must_use]
pub fn board_echo(
    project: &str,
    scope: Option<&str>,
    type_names: &[&str],
    filter: &IssueFilter,
) -> String {
    let mut clauses = vec![format!("project = {project}")];
    clauses.extend(scope.map(str::to_owned));
    clauses.push(type_clause(type_names));
    clauses.extend(value_clauses(&filter.picks));
    clauses.extend(filter.text.as_ref().map(SearchText::clause));
    format!("{} {RANK_ORDER}", clauses.join(" AND "))
}

#[must_use]
pub fn ranked_epics(project: &str, type_ids: &[String]) -> String {
    format!(
        "project = {project} AND issuetype in ({}) {RANK_ORDER}",
        type_ids.join(", ")
    )
}

#[must_use]
pub fn by_keys(keys: &[String]) -> String {
    format!("key in ({}) ORDER BY key ASC", keys.join(", "))
}

#[must_use]
pub fn value_clauses(values: &Picks) -> Vec<String> {
    let mut clauses = Vec::new();
    clauses.extend(epic_clause(values));
    clauses.extend(label_clause(values));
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

fn label_clause(values: &Picks) -> Option<String> {
    let labels: Vec<String> = values
        .ticked(Pill::Label)
        .iter()
        .filter_map(|key| match key {
            ValueKey::Label(text) => Some(quote(text)),
            _ => None,
        })
        .collect();
    let none = values
        .ticked(Pill::Label)
        .contains(&ValueKey::None)
        .then(|| "labels is EMPTY".to_string());
    let listed = if labels.is_empty() {
        None
    } else if values.label_mode() == LabelMode::All && labels.len() > 1 {
        let all = labels
            .iter()
            .map(|label| format!("labels = {label}"))
            .collect::<Vec<_>>()
            .join(" AND ");
        Some(if none.is_some() {
            format!("({all})")
        } else {
            all
        })
    } else {
        Some(format!("labels in ({})", labels.join(", ")))
    };
    either(listed, none)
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

    fn palette_jql(typed: &str) -> Option<String> {
        PaletteQuery::read("CASE", typed).map(|query| query.jql())
    }

    #[test]
    fn a_read_by_keys_lists_each_key_in_key_order() {
        let keys = vec!["CASE-2".to_owned(), "OPS-7".to_owned()];

        assert_eq!(by_keys(&keys), "key in (CASE-2, OPS-7) ORDER BY key ASC");
    }

    #[test]
    fn the_palettes_query_is_written_from_the_text_and_has_no_status_or_age() {
        assert_eq!(
            palette_jql("export tim").as_deref(),
            Some("project = CASE AND text ~ \"export\" AND text ~ \"tim*\" ORDER BY updated DESC")
        );
        assert_eq!(
            palette_jql("export tim ").as_deref(),
            Some("project = CASE AND text ~ \"export\" AND text ~ \"tim\" ORDER BY updated DESC")
        );
        assert_eq!(
            palette_jql("case-812").as_deref(),
            Some(
                "project = CASE AND (key = CASE-812 OR text ~ \"case\\\\-812*\") ORDER BY updated DESC"
            )
        );
        assert_eq!(
            PaletteQuery::read("CASE", "case-812")
                .unwrap()
                .without_key()
                .map(|query| query.jql())
                .as_deref(),
            Some("project = CASE AND text ~ \"case\\\\-812*\" ORDER BY updated DESC")
        );
        assert!(
            PaletteQuery::read("CASE", "export")
                .unwrap()
                .without_key()
                .is_none()
        );
        assert!(palette_jql("café").unwrap().contains("text ~ \"café*\""));
        assert!(
            palette_jql("export \"times")
                .unwrap()
                .contains("text ~ \"\\\"times*\"")
        );
        assert!(palette_jql("CASE-8a").is_some());
        for blank in ["\"", "\\", "(", "-", "   ", ""] {
            assert_eq!(palette_jql(blank), None, "{blank:?}");
        }
    }

    fn done_clause(on: bool) -> &'static str {
        if on { DONE_ON } else { DONE_OFF }
    }

    #[test]
    fn the_echo_names_the_ticked_types_and_the_done_window() {
        let tail = " ORDER BY priority DESC, updated DESC";
        let cases: [(&[&str], bool, &str); 5] = [
            (
                &[],
                false,
                "project = CASE AND issuetype in standardIssueTypes() AND statusCategory != Done",
            ),
            (
                &["Bug"],
                false,
                "project = CASE AND issuetype = \"Bug\" AND statusCategory != Done",
            ),
            (
                &["Bug", "Task"],
                false,
                "project = CASE AND issuetype in (\"Bug\", \"Task\") AND statusCategory != Done",
            ),
            (
                &[],
                true,
                "project = CASE AND issuetype in standardIssueTypes() AND (statusCategory != Done OR (statusCategory = Done AND updated >= -30d))",
            ),
            (
                &["Service Request"],
                false,
                "project = CASE AND issuetype = \"Service Request\" AND statusCategory != Done",
            ),
        ];

        for (names, show_done, head) in cases {
            assert_eq!(
                issues_echo("CASE", names, show_done, &IssueFilter::default()),
                format!("{head}{tail}")
            );
            assert!(head.contains(done_clause(show_done)));
        }
    }

    #[test]
    fn a_board_echo_orders_the_scope_before_the_narrowing_and_ends_by_rank() {
        let mut values = ValueFilters::default();
        values.tick_label("intake");
        let filter = IssueFilter {
            picks: values.picks(),
            ..IssueFilter::default()
        };
        let scope = "(sprint in openSprints() OR (sprint is EMPTY AND statusCategory != Done))";

        assert_eq!(
            board_echo("CASE", Some(scope), &["Bug"], &filter),
            "project = CASE AND (sprint in openSprints() OR (sprint is EMPTY AND statusCategory != Done)) AND issuetype = \"Bug\" AND labels in (\"intake\") ORDER BY Rank ASC"
        );
        assert_eq!(
            board_echo(
                "CASE1",
                Some("status in (\"Backlog\")"),
                &[],
                &IssueFilter {
                    text: SearchText::read(" say \"hi\" "),
                    ..IssueFilter::default()
                }
            ),
            "project = CASE1 AND status in (\"Backlog\") AND issuetype in standardIssueTypes() AND text ~ \"say\" AND text ~ \"\\\"hi\\\"\" ORDER BY Rank ASC"
        );
        assert_eq!(
            board_echo("CASE1", None, &["Bug"], &IssueFilter::default()),
            "project = CASE1 AND issuetype = \"Bug\" ORDER BY Rank ASC"
        );
    }

    #[test]
    fn the_copy_asks_for_the_epics_in_rank_order() {
        assert_eq!(
            ranked_epics("CASE", &scope()),
            "project = CASE AND issuetype in (10001, 10002) ORDER BY Rank ASC"
        );
    }

    #[test]
    fn a_type_name_with_a_quote_or_a_backslash_is_escaped_like_the_text() {
        assert_eq!(
            issues_echo(
                "CASE",
                &["Odd \"one\" a\\b"],
                false,
                &IssueFilter::default()
            ),
            "project = CASE AND issuetype = \"Odd \\\"one\\\" a\\\\b\" AND statusCategory != Done ORDER BY priority DESC, updated DESC"
        );
    }

    #[test]
    fn a_type_name_with_a_jql_reserved_character_is_quoted() {
        for name in ["Bug/Fix", "Sub,task", "Q&A", "Idea (new)", "Bug"] {
            assert_eq!(
                issues_echo("CASE", &[name], false, &IssueFilter::default()),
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

    fn label_clause_of(labels: &[&str], none: bool, mode: LabelMode) -> Vec<String> {
        let mut values = ValueFilters::default();
        for label in labels {
            values.tick_label(label);
        }
        if none {
            values.toggle(Pill::Label, ValueKey::None);
        }
        values.set_mode(mode);
        value_clauses(&values.picks())
    }

    #[test]
    fn labels_under_all_write_one_equality_each_from_two_labels_up_and_nothing_when_none_is_ticked()
    {
        assert_eq!(
            label_clause_of(&[], false, LabelMode::All),
            Vec::<String>::new()
        );
        assert_eq!(
            label_clause_of(&["urgent", "ui"], false, LabelMode::All),
            vec!["labels = \"ui\" AND labels = \"urgent\""]
        );
    }

    #[test]
    fn each_label_pick_writes_the_clause_of_the_plan_table_under_both_matches() {
        let cases: [(&[&str], bool, LabelMode, &str); 9] = [
            (&["urgent"], false, LabelMode::Any, "labels in (\"urgent\")"),
            (&["urgent"], false, LabelMode::All, "labels in (\"urgent\")"),
            (&[], true, LabelMode::Any, "labels is EMPTY"),
            (&[], true, LabelMode::All, "labels is EMPTY"),
            (
                &["customer-facing", "urgent"],
                false,
                LabelMode::Any,
                "labels in (\"customer-facing\", \"urgent\")",
            ),
            (
                &["customer-facing", "urgent"],
                false,
                LabelMode::All,
                "labels = \"customer-facing\" AND labels = \"urgent\"",
            ),
            (
                &["customer-facing", "urgent"],
                true,
                LabelMode::Any,
                "(labels in (\"customer-facing\", \"urgent\") OR labels is EMPTY)",
            ),
            (
                &["customer-facing", "urgent"],
                true,
                LabelMode::All,
                "((labels = \"customer-facing\" AND labels = \"urgent\") OR labels is EMPTY)",
            ),
            (
                &["urgent"],
                true,
                LabelMode::All,
                "(labels in (\"urgent\") OR labels is EMPTY)",
            ),
        ];

        for (labels, none, mode, clause) in cases {
            assert_eq!(label_clause_of(labels, none, mode), vec![clause]);
        }
    }

    #[test]
    fn a_label_with_a_quote_and_a_backslash_is_escaped_in_its_clause() {
        assert_eq!(
            label_clause_of(&["a\"b\\c"], false, LabelMode::Any),
            vec!["labels in (\"a\\\"b\\\\c\")"]
        );
    }

    fn filter(types: &[&str], text: &str) -> IssueFilter {
        IssueFilter {
            types: types.iter().map(|id| (*id).to_owned()).collect(),
            text: SearchText::read(text),
            picks: Picks::default(),
        }
    }

    #[test]
    fn an_open_list_query_takes_the_ticked_types_and_the_text_clause() {
        let query = ListQuery::of(
            ListKind::Open,
            "CASE",
            &scope(),
            &filter(&["10001"], "  export timeout "),
        );

        assert_eq!(
            query.jql(),
            "project = CASE AND statusCategory != Done AND issuetype in (10001) AND text ~ \"export\" AND text ~ \"timeout\" ORDER BY priority DESC, updated DESC"
        );
    }

    #[test]
    fn a_text_ending_in_a_space_writes_no_wildcard() {
        let query = ListQuery::of(ListKind::Open, "CASE", &[], &filter(&[], "export "));

        assert!(
            query.jql().contains("text ~ \"export\" "),
            "{}",
            query.jql()
        );
    }

    #[test]
    fn ticked_types_join_in_the_order_given() {
        let query = ListQuery::of(
            ListKind::Open,
            "CASE",
            &scope(),
            &filter(&["10001", "10002"], ""),
        );

        assert_eq!(
            query.jql(),
            "project = CASE AND statusCategory != Done AND issuetype in (10001, 10002) ORDER BY priority DESC, updated DESC"
        );
    }

    #[test]
    fn an_open_list_query_without_a_tick_lists_every_scope_type() {
        let query = ListQuery::of(ListKind::Open, "CASE", &scope(), &filter(&[], ""));

        assert_eq!(query.type_ids, scope());
        assert_eq!(
            query.jql(),
            "project = CASE AND statusCategory != Done AND issuetype in (10001, 10002) ORDER BY priority DESC, updated DESC"
        );
    }

    #[test]
    fn a_list_query_with_no_type_ids_leaves_the_type_clause_out() {
        let query = ListQuery::of(ListKind::Open, "CASE", &[], &filter(&[], ""));

        assert_eq!(
            query.jql(),
            "project = CASE AND statusCategory != Done ORDER BY priority DESC, updated DESC"
        );
    }

    #[test]
    fn the_done_list_searches_the_last_thirty_days() {
        let query = ListQuery::of(ListKind::Done, "CASE", &scope(), &filter(&[], ""));

        assert_eq!(
            query.jql(),
            "project = CASE AND statusCategory = Done AND updated >= -30d AND issuetype in (10001, 10002) ORDER BY priority DESC, updated DESC"
        );
    }

    #[test]
    fn blank_text_and_a_lone_quote_write_no_text_clause() {
        for typed in ["  \t ", "\"", ""] {
            let query = ListQuery::of(ListKind::Open, "CASE", &scope(), &filter(&[], typed));

            assert_eq!(query.text, None);
            assert!(!query.jql().contains("text ~"));
        }
    }

    #[test]
    fn a_list_query_admits_a_row_of_its_types_and_judges_the_text_when_asked() {
        let typed = ListQuery::of(ListKind::Open, "CASE", &[], &filter(&["1"], "Export"));
        let other_type = ListQuery::of(ListKind::Open, "CASE", &[], &filter(&["2"], ""));
        let standard = ListQuery::of(ListKind::Open, "CASE", &[], &filter(&[], ""));
        let row = crate::test_rows::row_with("CASE-7", "export timeout", "To Do");
        let mut sub_task = row.clone();
        if let Some(kind) = sub_task.fields.issuetype.as_mut() {
            kind.subtask = true;
        }
        let gateway = ListQuery::of(ListKind::Open, "CASE", &[], &filter(&["1"], "gateway"));

        assert!(typed.admits(&row, true));
        assert!(!gateway.admits(&row, true));
        assert!(gateway.admits(&row, false));
        assert!(!other_type.admits(&row, true));
        assert!(standard.admits(&row, true));
        assert!(!standard.admits(&sub_task, true));
    }

    #[test]
    fn a_quote_in_the_list_text_is_escaped() {
        let query = ListQuery::of(
            ListKind::Open,
            "CASE",
            &scope(),
            &filter(&[], "export \"timeout\""),
        );

        assert!(
            query
                .jql()
                .contains("text ~ \"export\" AND text ~ \"\\\"timeout\\\"*\""),
            "{}",
            query.jql()
        );
    }

    #[test]
    fn a_list_query_carries_every_picker_clause_between_the_type_and_the_text() {
        let query = ListQuery::of(
            ListKind::Open,
            "CASE",
            &scope(),
            &IssueFilter {
                types: vec!["10001".to_owned()],
                text: SearchText::read(" x"),
                picks: every_pick().picks(),
            },
        );

        assert_eq!(
            query.jql(),
            "project = CASE AND statusCategory != Done AND issuetype in (10001) AND (parent in (A-9, A-10) OR parent is EMPTY) AND (labels in (\"a\\\"b\\\\c\") OR labels is EMPTY) AND (assignee in (\"a\", \"b\") OR assignee is EMPTY) AND priority in (\"High\", \"Medium\") AND status in (\"In Progress\", \"To Do\") AND text ~ \"x*\" ORDER BY priority DESC, updated DESC"
        );
    }

    #[test]
    fn a_query_with_a_pick_admits_only_rows_that_pass_it() {
        let mut values = ValueFilters::default();
        values.tick_label("ui");
        let query = ListQuery::of(
            ListKind::Open,
            "CASE",
            &scope(),
            &IssueFilter {
                picks: values.picks(),
                ..IssueFilter::default()
            },
        );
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

        assert!(query.admits(&labelled, true));
        assert!(!query.admits(&other, true));
    }

    #[test]
    fn the_echo_adds_the_people_and_the_text_of_the_answer() {
        let mut people = ValueFilters::default();
        people.toggle(Pill::Assignee, ValueKey::None);
        let answered = IssueFilter {
            types: Vec::new(),
            text: SearchText::read("export"),
            picks: people.picks(),
        };

        assert_eq!(
            issues_echo("CASE", &[], false, &answered),
            "project = CASE AND issuetype in standardIssueTypes() AND assignee is EMPTY AND text ~ \"export*\" AND statusCategory != Done ORDER BY priority DESC, updated DESC"
        );
    }
}
