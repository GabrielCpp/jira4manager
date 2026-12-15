use std::cmp::Ordering;

use jira_api::IssueRow;

use super::backlog::is_done;
use super::fuzzy;
use super::navigation::project_of;
use super::search_text::SearchText;

pub const RECENT_ROWS: usize = 8;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Search {
    #[default]
    Idle,
    Waiting,
    InFlight {
        serial: u64,
    },
    Listed(Vec<IssueRow>),
    Failed(Option<u16>),
}

impl Search {
    #[must_use]
    pub fn busy(&self) -> bool {
        matches!(self, Self::Waiting | Self::InFlight { .. })
    }

    #[must_use]
    pub fn takes(&self, serial: u64) -> bool {
        matches!(self, Self::InFlight { serial: held } if *held == serial)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    InFlight { serial: u64 },
    Found(Box<IssueRow>),
    NotFound,
    Failed(Option<u16>),
}

#[must_use]
pub fn complete_key(text: &str) -> Option<String> {
    SearchText::read(text)?.key().map(str::to_owned)
}

fn number_of(key: &str) -> &str {
    let number = key.rsplit_once('-').map_or("", |(_, number)| number);
    number.trim_start_matches('0')
}

fn by_number(a: &str, b: &str) -> Ordering {
    let (a, b) = (number_of(a), number_of(b));
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

#[must_use]
pub fn key_order(a: &str, b: &str) -> Ordering {
    project_of(a)
        .cmp(&project_of(b))
        .then_with(|| by_number(a, b))
}

fn sorted<'a>(issues: &[&'a IssueRow]) -> Vec<&'a IssueRow> {
    let mut held = issues.to_vec();
    held.sort_by(|a, b| key_order(&a.key, &b.key));
    held
}

#[must_use]
pub fn ranked<'a>(text: &str, issues: &[&'a IssueRow]) -> Vec<&'a IssueRow> {
    let needle = text.trim();
    if needle.is_empty() {
        return Vec::new();
    }
    let upper = needle.to_ascii_uppercase();
    let held = sorted(issues);
    let mut found: Vec<&IssueRow> = held
        .iter()
        .copied()
        .filter(|row| row.key.eq_ignore_ascii_case(needle))
        .collect();
    let mut prefixed: Vec<&IssueRow> = held
        .iter()
        .copied()
        .filter(|row| row.key.to_ascii_uppercase().starts_with(&upper))
        .filter(|row| !row.key.eq_ignore_ascii_case(needle))
        .collect();
    prefixed.sort_by(|a, b| by_number(&a.key, &b.key));
    found.extend(prefixed);
    let mut summed: Vec<((usize, usize), &IssueRow)> = held
        .iter()
        .copied()
        .filter(|row| !found.iter().any(|taken| taken.key == row.key))
        .filter_map(|row| fuzzy::place(needle, &row.fields.summary).map(|spot| (spot, row)))
        .collect();
    summed.sort_by_key(|(spot, _)| *spot);
    found.extend(summed.into_iter().map(|(_, row)| row));
    let rest: Vec<&IssueRow> = issues
        .iter()
        .copied()
        .filter(|row| !found.iter().any(|taken| taken.key == row.key))
        .collect();
    found.extend(rest);
    found
}

#[must_use]
pub fn recent<'a>(issues: &[&'a IssueRow]) -> Vec<&'a IssueRow> {
    let mut open: Vec<&IssueRow> = sorted(issues)
        .into_iter()
        .filter(|row| !is_done(row))
        .collect();
    open.sort_by_key(|row| std::cmp::Reverse(row.fields.updated_at()));
    open.truncate(RECENT_ROWS);
    open
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_rows::row_with;

    fn row(key: &str, summary: &str) -> IssueRow {
        row_with(key, summary, "To Do")
    }

    fn keys(found: &[&IssueRow]) -> Vec<String> {
        found.iter().map(|row| row.key.clone()).collect()
    }

    fn held(rows: &[IssueRow]) -> Vec<&IssueRow> {
        rows.iter().collect()
    }

    #[test]
    fn a_complete_key_is_letters_digits_and_underscores_a_hyphen_and_digits() {
        for (text, key) in [
            ("A-1", "A-1"),
            ("CASE-812", "CASE-812"),
            ("case-812", "CASE-812"),
            ("CASE1-5", "CASE1-5"),
            ("MY_KEY-5", "MY_KEY-5"),
            ("CASE-0812", "CASE-0812"),
            ("CASE-99999999999999999999", "CASE-99999999999999999999"),
            ("CASE-812 ", "CASE-812"),
            ("  case-7", "CASE-7"),
        ] {
            assert_eq!(complete_key(text).as_deref(), Some(key), "{text:?}");
        }
    }

    #[test]
    fn a_text_that_breaks_the_pattern_at_any_bound_is_not_a_complete_key() {
        for text in [
            "",
            " ",
            "CASE-",
            "-812",
            "CASE-812a",
            "CASE--8",
            "CASE 812",
            "CASE-8-1",
            "CAŚE-1",
            "812",
            "CASE",
            "-",
            "2026-11",
            "1-2",
            "_A-1",
        ] {
            assert_eq!(complete_key(text), None, "{text:?}");
        }
    }

    #[test]
    fn the_exact_key_comes_first_in_any_case_then_prefixes_by_number_then_summaries() {
        let rows = [
            row("CASE-120", "Other"),
            row("CASE-12", "Unrelated"),
            row("CASE-125", "Other"),
            row("CASE-3", "Fix case-12 handling"),
        ];
        assert_eq!(
            keys(&ranked("case-12", &held(&rows))),
            ["CASE-12", "CASE-120", "CASE-125", "CASE-3"]
        );
    }

    #[test]
    fn summaries_rank_by_first_hit_then_tightness_and_ties_by_project_then_number() {
        let rows = [
            row("B-1", "checkout timeout"),
            row("A-10", "checkout timeout"),
            row("A-9", "checkout timeout"),
            row("A-1", "A checkout and a timeout"),
            row("A-2", "No match"),
        ];
        assert_eq!(
            keys(&ranked("checkout timeout", &held(&rows))),
            ["A-9", "A-10", "B-1", "A-1", "A-2"]
        );
    }

    #[test]
    fn an_answer_is_ordered_whole_and_the_issues_no_rule_names_follow_in_jiras_order() {
        let rows = [
            row("CASE-1790", "Rename case-81 archive jobs"),
            row("CASE-9", "Unrelated words"),
            row("CASE-812", "Export"),
            row("CASE-81", "Archive"),
            row("CASE-810", "Attachment"),
            row("CASE-4", "Other words"),
        ];
        assert_eq!(
            keys(&ranked("case-81", &held(&rows))),
            [
                "CASE-81",
                "CASE-810",
                "CASE-812",
                "CASE-1790",
                "CASE-9",
                "CASE-4"
            ]
        );
        let described = [row("A-2", "Nothing here"), row("A-1", "Export")];
        assert_eq!(
            keys(&ranked("export \"timeout", &held(&described))),
            ["A-2", "A-1"]
        );
    }

    #[test]
    fn a_search_is_busy_while_it_waits_or_is_out_and_takes_only_its_own_serial() {
        assert!(!Search::Idle.busy());
        assert!(Search::Waiting.busy());
        assert!(Search::InFlight { serial: 3 }.busy());
        assert!(!Search::Listed(Vec::new()).busy());
        assert!(!Search::Failed(None).busy());
        assert!(Search::InFlight { serial: 3 }.takes(3));
        assert!(!Search::InFlight { serial: 3 }.takes(4));
        assert!(!Search::Waiting.takes(3));
    }

    #[test]
    fn a_digits_only_text_never_matches_a_key() {
        let rows = [row("CASE-812", "Other"), row("CASE-1", "Ticket 812 here")];
        assert_eq!(keys(&ranked("812", &held(&rows))), ["CASE-1", "CASE-812"]);
    }

    #[test]
    fn a_blank_text_ranks_nothing_and_an_accent_is_compared_as_a_character() {
        let rows = [row("A-1", "Café menu"), row("A-2", "Cafe menu")];
        assert_eq!(ranked("  ", &held(&rows)), Vec::<&IssueRow>::new());
        assert_eq!(keys(&ranked("café", &held(&rows))), ["A-1", "A-2"]);
    }

    #[test]
    fn the_empty_box_lists_eight_open_issues_newest_change_first() {
        let mut rows: Vec<IssueRow> = (1..=10).map(|n| row(&format!("A-{n}"), "x")).collect();
        for (n, row) in rows.iter_mut().enumerate() {
            row.fields.updated = format!("2026-11-{:02}T10:00:00.000+0000", n + 1);
        }
        rows[9].fields.status = jira_api::Status {
            id: "3".to_owned(),
            name: "Done".to_owned(),
            status_category: Some(jira_api::StatusCategory {
                key: "done".to_owned(),
            }),
        };
        let listed = keys(&recent(&held(&rows)));
        assert_eq!(listed.len(), RECENT_ROWS);
        assert_eq!(listed[0], "A-9");
        assert!(!listed.contains(&"A-10".to_owned()));
    }

    #[test]
    fn keys_order_by_project_then_by_number_past_every_integer() {
        assert_eq!(key_order("A-9", "A-10"), Ordering::Less);
        assert_eq!(key_order("A-0010", "A-9"), Ordering::Greater);
        assert_eq!(
            key_order("A-99999999999999999999", "A-100000000000000000000"),
            Ordering::Less
        );
        assert_eq!(key_order("A-5", "B-1"), Ordering::Less);
    }
}
