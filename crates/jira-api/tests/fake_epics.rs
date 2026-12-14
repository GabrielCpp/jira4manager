#![allow(clippy::unwrap_used)]
#![cfg(feature = "fake")]

use jira_api::local_jira::{FakeGroup, FakeJira};
use jira_api::scenario;
use jira_api::{IssueQuery, IssueRow, JiraApi, JiraError, PortScope, ROW_FIELDS, SearchPage};

const LARGE: [&str; 2] = [
    "large-epics=CASE:2300:2100",
    "large-epic=CASE:Intake form v3:1300:412:538",
];
const INTAKE: &str = "Intake form v3";

fn site(specs: &[&str]) -> FakeJira {
    let fake = FakeJira::mockup_world();
    for spec in specs {
        scenario::apply(&fake, spec).unwrap();
    }
    fake
}

fn type_ids(fake: &FakeJira) -> Vec<String> {
    vec![fake.with_world(|world| world.type_id_of("CASE", "Epic").unwrap())]
}

fn rows_query(fake: &FakeJira, scope: PortScope) -> IssueQuery {
    IssueQuery::new("CASE", &type_ids(fake), scope)
}

fn under(epic: &str, scope: PortScope) -> IssueQuery {
    IssueQuery::under("CASE", &[epic.to_owned()], scope)
}

async fn page(
    fake: &FakeJira,
    query: &IssueQuery,
    token: Option<&str>,
) -> Result<SearchPage, JiraError> {
    fake.search_page(query, token).await
}

async fn chain(fake: &FakeJira, query: &IssueQuery) -> Vec<IssueRow> {
    let mut rows = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let answer = page(fake, query, token.as_deref()).await.unwrap();
        rows.extend(answer.issues);
        token = answer.next_page_token;
        if token.is_none() {
            return rows;
        }
    }
}

async fn token_of_page(fake: &FakeJira, query: &IssueQuery, number: usize) -> String {
    let mut token: Option<String> = None;
    for _ in 1..number {
        token = page(fake, query, token.as_deref())
            .await
            .unwrap()
            .next_page_token;
    }
    token.unwrap()
}

fn category(row: &IssueRow) -> String {
    row.fields
        .status
        .status_category
        .as_ref()
        .map(|held| held.key.clone())
        .unwrap_or_default()
}

fn done_in(rows: &[IssueRow]) -> usize {
    rows.iter().filter(|row| category(row) == "done").count()
}

fn failed(error: &JiraError) -> Option<u16> {
    error.status_code()
}

async fn intake(fake: &FakeJira) -> String {
    let first = page(fake, &rows_query(fake, PortScope::OpenEpicRows), None)
        .await
        .unwrap();
    assert_eq!(first.issues[0].fields.summary, INTAKE);
    first.issues[0].key.clone()
}

#[tokio::test]
async fn large_epics_fill_the_open_and_the_done_lists_by_token() {
    let fake = site(&LARGE);

    let open = chain(&fake, &rows_query(&fake, PortScope::OpenEpicRows)).await;
    let done = chain(&fake, &rows_query(&fake, PortScope::DoneEpicRows)).await;

    assert_eq!(open.len(), 2_301);
    assert_eq!(done.len(), 2_100);
    assert_eq!(open[0].fields.summary, INTAKE);
    assert_eq!(open[1].fields.summary, "Open epic 1");
    assert_eq!(done[0].fields.summary, "Done epic 1");
    let mut keys: Vec<&str> = open
        .iter()
        .chain(&done)
        .map(|row| row.key.as_str())
        .collect();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), 4_401);
}

#[tokio::test]
async fn the_first_thousand_children_hold_the_same_done_count_in_both_orders() {
    let fake = site(&LARGE);
    let epic = intake(&fake).await;

    let children = chain(&fake, &under(&epic, PortScope::Children)).await;
    let counted = chain(&fake, &under(&epic, PortScope::Progress)).await;

    for rows in [&children, &counted] {
        assert_eq!(rows.len(), 1_300);
        assert_eq!(done_in(&rows[..1_000]), 412);
        assert_eq!(done_in(rows), 538);
        assert!(rows.iter().all(|row| category(row) != "indeterminate"));
    }
}

#[tokio::test]
async fn the_numbered_page_fails_once_for_each_chain() {
    let fake = site(&LARGE);
    let epic = intake(&fake).await;
    for setting in [
        "open-epics-page-fail=CASE:12",
        "done-epics-page-fail=CASE:12",
        "children-page-fail=CASE:12",
    ] {
        scenario::apply(&fake, setting).unwrap();
    }
    for query in [
        rows_query(&fake, PortScope::OpenEpicRows),
        rows_query(&fake, PortScope::DoneEpicRows),
        under(&epic, PortScope::Children),
    ] {
        let first = token_of_page(&fake, &query, 12).await;
        let refused = page(&fake, &query, Some(&first)).await.unwrap_err();
        let again = page(&fake, &query, Some(&first)).await.unwrap();
        let second = token_of_page(&fake, &query, 12).await;
        let refused_again = page(&fake, &query, Some(&second)).await.unwrap_err();

        assert_eq!(failed(&refused), Some(500));
        assert_eq!(again.issues.len(), 100);
        assert_ne!(first, second);
        assert_eq!(failed(&refused_again), Some(500));
    }
}

#[tokio::test]
async fn page_one_fails_once_and_the_next_ask_answers() {
    let fake = site(&LARGE);
    scenario::apply(&fake, "open-epics-page-fail=CASE:1").unwrap();
    let query = rows_query(&fake, PortScope::OpenEpicRows);

    let refused = page(&fake, &query, None).await.unwrap_err();
    let answered = page(&fake, &query, None).await.unwrap();

    assert_eq!(failed(&refused), Some(500));
    assert_eq!(answered.issues.len(), 100);
}

#[tokio::test]
async fn a_fault_meets_its_own_search_alone() {
    let fake = site(&LARGE);
    let epic = intake(&fake).await;
    for setting in [
        "open-epics-page-fail=CASE:1",
        "done-epics-page-fail=CASE:1",
        "children-page-fail=CASE:1",
    ] {
        scenario::apply(&fake, setting).unwrap();
    }

    let progress = page(&fake, &under(&epic, PortScope::Progress), None).await;
    let issues_open = fake
        .search_jql(
            "project = CASE AND statusCategory != Done ORDER BY priority DESC, updated DESC",
            &ROW_FIELDS,
            None,
        )
        .await;
    let issues_done = fake
        .search_jql(
            "project = CASE AND statusCategory = Done AND updated >= -30d ORDER BY priority DESC, updated DESC",
            &ROW_FIELDS,
            None,
        )
        .await;
    let picker = page(&fake, &rows_query(&fake, PortScope::OpenEpics), None).await;
    let done_picker = page(&fake, &rows_query(&fake, PortScope::DoneEpics), None).await;
    let rows = page(&fake, &rows_query(&fake, PortScope::OpenEpicRows), None).await;
    let done = page(&fake, &rows_query(&fake, PortScope::DoneEpicRows), None).await;
    let children = page(&fake, &under(&epic, PortScope::Children), None).await;

    for answer in [progress, issues_open, issues_done, picker, done_picker] {
        assert!(answer.is_ok());
    }
    for answer in [rows, done, children] {
        assert_eq!(failed(&answer.unwrap_err()), Some(500));
    }
}

#[tokio::test]
async fn a_fault_on_the_open_epics_leaves_the_done_epics_alone() {
    let fake = site(&LARGE);
    scenario::apply(&fake, "open-epics-page-fail=CASE:1").unwrap();

    let done = page(&fake, &rows_query(&fake, PortScope::DoneEpicRows), None).await;

    assert!(done.is_ok());
}

#[tokio::test]
async fn a_held_page_is_found_by_its_list() {
    let fake = site(&LARGE);
    let held = fake.hold_group_page(FakeGroup::OpenEpics, "CASE", 1);
    let query = rows_query(&fake, PortScope::OpenEpicRows);
    let asked = {
        let fake = fake.clone();
        tokio::spawn(async move { fake.search_page(&query, None).await })
    };
    let done = page(&fake, &rows_query(&fake, PortScope::DoneEpicRows), None).await;

    assert!(done.is_ok());
    tokio::task::yield_now().await;
    assert!(!asked.is_finished());
    held.release();
    assert!(asked.await.unwrap().is_ok());
}

#[tokio::test]
async fn the_small_site_holds_four_open_epics_two_done_ones_and_twelve_children() {
    let fake = site(&["large-epics=CASE:3:2", "large-epic=CASE:Audit trail:12:9:9"]);

    let open = chain(&fake, &rows_query(&fake, PortScope::OpenEpicRows)).await;
    let done = chain(&fake, &rows_query(&fake, PortScope::DoneEpicRows)).await;
    let children = chain(&fake, &under(&open[0].key, PortScope::Children)).await;

    assert_eq!((open.len(), done.len()), (4, 2));
    assert_eq!(open[0].fields.summary, "Audit trail");
    assert_eq!((children.len(), done_in(&children)), (12, 9));
    let statuses: Vec<&str> = children
        .iter()
        .map(|row| row.fields.status.name.as_str())
        .collect();
    assert!(statuses.iter().all(|name| ["To Do", "Done"].contains(name)));
}

#[test]
fn each_setting_is_refused_by_name() {
    let fake = FakeJira::mockup_world();
    for (name, bad) in [
        (
            "large-epics",
            vec!["", "NOPE:3:2", "CASE:3", "CASE:three:2", "CASE:3:2:1"],
        ),
        (
            "large-epic",
            vec![
                "",
                "NOPE:Audit:12:9:9",
                "CASE:Audit:12:9",
                "CASE:Audit:many:9:9",
                "CASE::12:9:9",
                "CASE:Audit:12:9:8",
                "CASE:Audit:12:13:13",
                "CASE:Audit:12:9:13",
                "CASE:Audit:12:2:9",
                "CASE:Audit:1300:600:538",
                "CASE:Audit:1300:412:1299",
            ],
        ),
        ("open-epics-page-fail", vec!["", "NOPE:12", "CASE:two"]),
        ("done-epics-page-fail", vec!["NOPE:12", "CASE:two"]),
        ("children-page-fail", vec!["NOPE:12", "CASE:two"]),
    ] {
        let spec = name.to_owned();
        let error = scenario::apply(&fake, &spec).unwrap_err();
        assert!(error.contains(name), "{spec}: {error}");
        for text in bad {
            let spec = format!("{name}={text}");
            let error = scenario::apply(&fake, &spec).unwrap_err();
            assert!(error.contains(name), "{spec}: {error}");
        }
    }
}
