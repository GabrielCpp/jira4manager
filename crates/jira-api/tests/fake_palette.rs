#![allow(clippy::unwrap_used)]
#![cfg(feature = "fake")]

mod support;

use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario::{self, add_issue, set_status};
use jira_api::{
    GO_TO_ISSUE_LIMIT, IssueQuery, JiraApi, JiraError, LOOKUP_FIELDS, PAGE_SIZE, PortScope,
    ROW_FIELDS,
};
use support::site;

const NEWEST: &str = "ORDER BY updated DESC";

async fn palette(fake: &FakeJira, jql: &str) -> Result<jira_api::SearchPage, JiraError> {
    fake.search_jql(jql, &LOOKUP_FIELDS, GO_TO_ISSUE_LIMIT, None)
        .await
}

fn status_of(error: &JiraError) -> Option<u16> {
    error.status_code()
}

#[tokio::test]
async fn the_palette_search_lists_the_twenty_newest_matches_in_any_status_with_their_project() {
    let fake = site(&[]);
    let mut keys = Vec::new();
    for at in 1..=21 {
        keys.push(add_issue(
            &fake,
            "CASE",
            "Task",
            &format!("Claims sweep of queue {at:02}"),
            "To Do",
        ));
    }
    set_status(&fake, &keys[10], "Done");
    fake.clear_requests();

    let page = palette(
        &fake,
        &format!("project = CASE AND text ~ \"swe*\" {NEWEST}"),
    )
    .await
    .unwrap();

    assert_eq!(page.issues.len(), 20);
    assert!(page.next_page_token.is_some());
    assert!(!page.issues.iter().any(|row| row.key == keys[0]));
    assert!(page.issues.iter().any(|row| row.key == keys[10]));
    assert!(
        page.issues
            .iter()
            .all(|row| row.fields.project.as_ref().is_some_and(|p| p.key == "CASE"))
    );
    assert_eq!(keys.last(), page.issues.first().map(|row| &row.key));
    let calls: Vec<Call> = fake.requests().iter().map(|r| r.call).collect();
    assert_eq!(calls, [Call::SearchPalette]);
}

#[tokio::test]
async fn a_list_search_with_the_row_fields_is_no_palette_search() {
    let fake = site(&[]);
    fake.clear_requests();

    fake.search_jql(
        &format!("project = CASE AND text ~ \"a*\" {NEWEST}"),
        &ROW_FIELDS,
        PAGE_SIZE,
        None,
    )
    .await
    .unwrap();

    let calls: Vec<Call> = fake.requests().iter().map(|r| r.call).collect();
    assert!(!calls.contains(&Call::SearchPalette));
    assert!(Call::ALL.contains(&Call::SearchPalette));
}

#[tokio::test]
async fn a_palette_fault_fails_one_search_and_no_list() {
    let fake = site(&["palette-search-fail=CASE:export"]);
    add_issue(
        &fake,
        "CASE",
        "Bug",
        "Export timeout on the claims report",
        "To Do",
    );
    let word = "project = CASE AND text ~ \"export\" AND text ~ \"tim*\"";

    let list = fake
        .search_jql(&format!("{word} {NEWEST}"), &ROW_FIELDS, PAGE_SIZE, None)
        .await;
    let candidates = fake
        .search_page(&IssueQuery::new("CASE", &[], PortScope::Candidates), None)
        .await;
    let first = palette(&fake, &format!("{word} {NEWEST}")).await;
    let second = palette(&fake, &format!("{word} {NEWEST}")).await;

    assert!(list.is_ok());
    assert!(candidates.is_ok());
    assert_eq!(status_of(&first.unwrap_err()), Some(500));
    assert_eq!(second.unwrap().issues.len(), 1);
}

#[tokio::test]
async fn a_fault_waits_for_its_word_its_project_and_a_known_key() {
    let fake = site(&["palette-search-fail=CASE:export"]);

    let other_word = palette(
        &fake,
        &format!("project = CASE AND text ~ \"payroll*\" {NEWEST}"),
    )
    .await;
    let other_project = palette(
        &fake,
        &format!("project = OPS AND text ~ \"export*\" {NEWEST}"),
    )
    .await;
    let unknown_key = palette(
        &fake,
        &format!("project = CASE AND (key = CASE-999999 OR text ~ \"export*\") {NEWEST}"),
    )
    .await;
    let armed = palette(
        &fake,
        &format!("project = CASE AND text ~ \"export*\" {NEWEST}"),
    )
    .await;

    assert!(other_word.is_ok());
    assert!(other_project.is_ok());
    assert_eq!(status_of(&unknown_key.unwrap_err()), Some(400));
    assert_eq!(status_of(&armed.unwrap_err()), Some(500));
}

#[test]
fn a_palette_setting_without_its_parts_is_refused_by_name() {
    let fake = site(&[]);
    for bad in [
        "palette-search-fail",
        "palette-search-fail=CASE",
        "palette-search-fail=NOPE:export",
        "palette-search-fail=CASE:two words",
    ] {
        let error = scenario::apply(&fake, bad).unwrap_err();
        assert!(error.contains("palette-search-fail"), "{bad}: {error}");
    }
}
