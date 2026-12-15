#![allow(clippy::unwrap_used)]
#![cfg(feature = "fake")]

mod support;

use support::{chain, failed, first_page_twice, site};

use jira_api::local_jira::FakeJira;
use jira_api::scenario;
use jira_api::{IssueQuery, IssueRow, JiraApi, PortScope, ROW_FIELDS};

const EPIC: &str = "Claimant portal refresh";
const AUDIT: &str = "Audit trail";

fn setting(count: usize) -> String {
    format!("large-candidates=CASE:{EPIC}:{count}")
}

fn standard_ids(fake: &FakeJira) -> Vec<String> {
    ["Bug", "Story", "Task"]
        .into_iter()
        .map(|name| fake.with_world(|world| world.type_id_of("CASE", name).unwrap()))
        .collect()
}

fn candidates(fake: &FakeJira) -> IssueQuery {
    IssueQuery::new("CASE", &standard_ids(fake), PortScope::Candidates)
}

fn epic_picker(fake: &FakeJira) -> IssueQuery {
    let epic = fake.with_world(|world| world.type_id_of("CASE", "Epic").unwrap());
    IssueQuery::new("CASE", &[epic], PortScope::OpenEpics)
}

fn number(row: &IssueRow) -> usize {
    row.fields
        .summary
        .strip_prefix("Candidate ")
        .unwrap()
        .parse()
        .unwrap()
}

#[tokio::test]
async fn the_candidates_are_the_count_asked_in_key_order() {
    let fake = site(&[&setting(2812)]);

    let rows = chain(&fake, &candidates(&fake)).await;

    assert_eq!(rows.len(), 2812);
    let numbers: Vec<usize> = rows.iter().map(number).collect();
    assert_eq!(numbers, (1..=2812).collect::<Vec<_>>());
    for row in &rows {
        let parent = row
            .fields
            .parent
            .as_ref()
            .and_then(|parent| parent.fields.as_ref())
            .map(|fields| fields.summary.as_str());
        let wanted = number(row).is_multiple_of(3).then_some(AUDIT);
        assert_eq!(parent, wanted, "{}", row.fields.summary);
    }
    let kinds: Vec<&str> = rows
        .iter()
        .take(4)
        .map(|row| row.fields.issuetype.as_ref().unwrap().name.as_str())
        .collect();
    assert_eq!(kinds, ["Bug", "Story", "Task", "Bug"]);
    assert!(rows.iter().all(|row| row.fields.status.name == "To Do"));
}

#[tokio::test]
async fn the_project_keeps_two_open_epics_and_the_candidates() {
    let fake = site(&[&setting(7)]);

    let epics = chain(&fake, &epic_picker(&fake)).await;

    let mut names: Vec<&str> = epics
        .iter()
        .map(|row| row.fields.summary.as_str())
        .collect();
    names.sort_unstable();
    assert_eq!(names, [AUDIT, EPIC]);
    let held = fake.with_world(|world| {
        world
            .issues
            .iter()
            .filter(|issue| issue.project == "CASE")
            .count()
    });
    assert_eq!(held, 9);
}

#[tokio::test]
async fn a_page_with_the_last_candidate_has_no_token() {
    for (count, pages) in [(0, 1), (7, 1), (1000, 10), (1001, 11)] {
        let fake = site(&[&setting(count)]);
        let query = candidates(&fake);
        let mut token: Option<String> = None;
        let mut seen = 0;
        let mut asked = 0;
        loop {
            let answer = fake.search_page(&query, token.as_deref()).await.unwrap();
            asked += 1;
            seen += answer.issues.len();
            token = answer.next_page_token;
            if token.is_none() {
                break;
            }
        }
        assert_eq!((seen, asked), (count, pages), "{count}");
    }
}

#[tokio::test]
async fn a_parent_write_leaves_the_next_page_as_it_was() {
    let fake = site(&[&setting(2812)]);
    let query = candidates(&fake);
    let mut token: Option<String> = None;
    for _ in 0..10 {
        let answer = fake.search_page(&query, token.as_deref()).await.unwrap();
        token = answer.next_page_token;
    }
    let epic = fake.with_world(|world| {
        world
            .issues
            .iter()
            .find(|i| i.summary == EPIC)
            .unwrap()
            .key
            .clone()
    });
    fake.with_world(|world| {
        world
            .issues
            .iter_mut()
            .find(|issue| issue.summary == "Candidate 3")
            .unwrap()
            .parent = Some(epic);
    });

    let next = fake.search_page(&query, token.as_deref()).await.unwrap();

    let numbers: Vec<usize> = next.issues.iter().map(number).collect();
    assert_eq!(numbers.first(), Some(&1001));
    assert_eq!(numbers.last(), Some(&1100));
}

#[tokio::test]
async fn each_numbered_page_fails_once_in_a_chain() {
    let fake = site(&[
        &setting(2812),
        "candidates-page-fail=CASE:12",
        "candidates-page-fail=CASE:22",
    ]);
    let query = candidates(&fake);
    let mut token: Option<String> = None;
    let mut answers = Vec::new();
    for _ in 1..=11 {
        token = fake
            .search_page(&query, token.as_deref())
            .await
            .unwrap()
            .next_page_token;
    }
    for _ in 0..2 {
        answers.push(fake.search_page(&query, token.as_deref()).await);
    }
    token = answers[1].as_ref().unwrap().next_page_token.clone();
    for _ in 13..=21 {
        token = fake
            .search_page(&query, token.as_deref())
            .await
            .unwrap()
            .next_page_token;
    }
    for _ in 0..2 {
        answers.push(fake.search_page(&query, token.as_deref()).await);
    }

    let shape: Vec<Option<u16>> = answers
        .iter()
        .map(|answer| answer.as_ref().err().and_then(failed))
        .collect();
    assert_eq!(shape, [Some(500), None, Some(500), None]);
}

#[tokio::test]
async fn page_one_fails_the_first_ask_alone() {
    let fake = site(&[&setting(300), "candidates-page-fail=CASE:1"]);
    let query = candidates(&fake);

    assert_eq!(first_page_twice(&fake, &query).await, (Some(500), 100));
}

#[tokio::test]
async fn a_fault_meets_the_candidates_search_alone() {
    let fake = site(&[&setting(300), "candidates-page-fail=CASE:1"]);
    let epic = fake.with_world(|world| {
        world
            .issues
            .iter()
            .find(|i| i.summary == EPIC)
            .unwrap()
            .key
            .clone()
    });

    let open = fake
        .search_jql(
            "project = CASE AND statusCategory != Done ORDER BY priority DESC, updated DESC",
            &ROW_FIELDS,
            None,
        )
        .await;
    let done = fake
        .search_jql(
            "project = CASE AND statusCategory = Done AND updated >= -30d ORDER BY priority DESC, updated DESC",
            &ROW_FIELDS,
            None,
        )
        .await;
    let picker = fake.search_page(&epic_picker(&fake), None).await;
    let rows = {
        let epics = fake.with_world(|world| world.type_id_of("CASE", "Epic").unwrap());
        let query = IssueQuery::new("CASE", &[epics], PortScope::OpenEpicRows);
        fake.search_page(&query, None).await
    };
    let children = fake
        .search_page(
            &IssueQuery::under("CASE", &[epic], PortScope::Children),
            None,
        )
        .await;
    let candidate = fake.search_page(&candidates(&fake), None).await;

    for answer in [open, done] {
        assert!(answer.is_ok());
    }
    for answer in [picker, rows, children] {
        assert!(answer.is_ok());
    }
    assert_eq!(failed(&candidate.unwrap_err()), Some(500));
}

#[test]
fn each_setting_is_refused_by_name() {
    let fake = FakeJira::mockup_world();
    for spec in [
        "large-candidates=NOPE:Epic:3",
        "large-candidates=CASE:Epic",
        "large-candidates=CASE::3",
        "large-candidates=CASE:Epic:many",
        "large-candidates",
        "candidates-page-fail=CASE:0",
        "candidates-page-fail=CASE:x",
        "candidates-page-fail=NOPE:1",
        "candidates-page-fail=CASE",
    ] {
        let error = scenario::apply(&fake, spec).unwrap_err();
        let name = spec.split('=').next().unwrap();
        assert!(error.contains(name), "{spec}: {error}");
    }
}
