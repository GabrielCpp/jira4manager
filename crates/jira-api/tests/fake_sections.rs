#![allow(clippy::unwrap_used)]
#![cfg(feature = "fake")]

mod support;

use support::site;

use std::collections::BTreeSet;

use jira_api::local_jira::{FakeJira, FakeSection};
use jira_api::scenario;
use jira_api::{
    BacklogSearch, BoardIssueQuery, CardList, IssueRow, JiraApi, JiraError, SearchPage,
    SectionList, SectionQuery,
};

const SECTIONS: [&str; 6] = [
    "large-section=CASE:Sprint 14:2300",
    "large-section=CASE:Sprint 15:1300",
    "large-section=CASE:Sprint 16:12",
    "large-section=CASE:Backlog:2100",
    "large-section=CASE1:Board:2300",
    "large-section=CASE1:Backlog:2100",
];

fn sprint(id: u64) -> SectionQuery {
    SectionQuery {
        list: SectionList::Sprint(id),
        project_key: "CASE".to_owned(),
    }
}

fn scrum_backlog() -> SectionQuery {
    SectionQuery {
        list: SectionList::Backlog(1),
        project_key: "CASE".to_owned(),
    }
}

fn kanban_backlog() -> SectionQuery {
    SectionQuery {
        list: SectionList::Kanban(2),
        project_key: "CASE1".to_owned(),
    }
}

async fn status_ids(fake: &FakeJira, board: u64, backlog: bool) -> Vec<String> {
    let columns = fake.board_configuration(board).await.unwrap().columns;
    columns
        .into_iter()
        .filter(|column| (column.name == "Backlog") == backlog)
        .flat_map(|column| column.status_ids)
        .collect()
}

async fn cards(fake: &FakeJira, board: u64) -> BoardIssueQuery {
    BoardIssueQuery {
        list: CardList::Board {
            board_id: board,
            sub_query: None,
        },
        status_ids: status_ids(fake, board, false).await,
    }
}

async fn sprint_cards(fake: &FakeJira, sprint: u64) -> BoardIssueQuery {
    let mut ids = status_ids(fake, 1, false).await;
    ids.extend(status_ids(fake, 1, true).await);
    BoardIssueQuery {
        list: CardList::Sprint {
            sprint_id: sprint,
            project_key: "CASE".to_owned(),
        },
        status_ids: ids,
    }
}

async fn follow<F, Fut>(mut ask: F) -> Vec<IssueRow>
where
    F: FnMut(Option<String>) -> Fut,
    Fut: Future<Output = Result<SearchPage, JiraError>>,
{
    let mut rows = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let page = ask(token.clone()).await.unwrap();
        rows.extend(page.issues);
        token = page.next_page_token;
        if token.is_none() {
            return rows;
        }
    }
}

async fn section(fake: &FakeJira, query: &SectionQuery) -> Vec<IssueRow> {
    follow(|token| async move { fake.section_page(query, token.as_deref()).await }).await
}

async fn page_of(
    fake: &FakeJira,
    query: &SectionQuery,
    token: Option<&str>,
) -> Result<SearchPage, JiraError> {
    fake.section_page(query, token).await
}

async fn token_of_page(fake: &FakeJira, query: &SectionQuery, number: usize) -> String {
    let mut token: Option<String> = None;
    for _ in 1..number {
        token = page_of(fake, query, token.as_deref())
            .await
            .unwrap()
            .next_page_token;
    }
    token.unwrap()
}

fn summaries(rows: &[IssueRow]) -> Vec<String> {
    rows.iter().map(|row| row.fields.summary.clone()).collect()
}

fn statuses(rows: &[IssueRow]) -> BTreeSet<String> {
    rows.iter()
        .map(|row| row.fields.status.name.clone())
        .collect()
}

#[tokio::test]
async fn each_section_holds_exactly_its_count_in_rank_order() {
    let fake = site(&SECTIONS);

    let held: [(Vec<IssueRow>, &str, usize); 6] = [
        (section(&fake, &sprint(14)).await, "Sprint 14", 2_300),
        (section(&fake, &sprint(15)).await, "Sprint 15", 1_300),
        (section(&fake, &sprint(16)).await, "Sprint 16", 12),
        (section(&fake, &scrum_backlog()).await, "Backlog", 2_100),
        (
            follow(|token| {
                let fake = &fake;
                async move {
                    let query = cards(fake, 2).await;
                    fake.board_issues_page(&query, token.as_deref()).await
                }
            })
            .await,
            "Board",
            2_300,
        ),
        (section(&fake, &kanban_backlog()).await, "Backlog", 2_100),
    ];

    for (rows, name, count) in held {
        let wanted: Vec<String> = (1..=count).map(|at| format!("{name} issue {at}")).collect();
        assert_eq!(summaries(&rows), wanted, "{name} {count}");
        let keys: BTreeSet<&str> = rows.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys.len(), count, "{name} {count}");
    }
}

#[tokio::test]
async fn a_section_answers_its_last_page_with_no_token() {
    let fake = site(&["large-section=CASE:Sprint 14:200"]);
    let query = sprint(14);

    let first = page_of(&fake, &query, None).await.unwrap();
    let last = page_of(&fake, &query, first.next_page_token.as_deref())
        .await
        .unwrap();

    assert_eq!(first.issues.len(), 100);
    assert!(first.next_page_token.is_some());
    assert_eq!(last.issues.len(), 100);
    assert!(last.next_page_token.is_none());
}

#[tokio::test]
async fn the_statuses_of_a_section_are_the_ones_its_list_asks() {
    let fake = site(&SECTIONS);

    let sprint_rows = section(&fake, &sprint(14)).await;
    let board = follow(|token| {
        let fake = &fake;
        async move {
            let query = cards(fake, 2).await;
            fake.board_issues_page(&query, token.as_deref()).await
        }
    })
    .await;
    let scrum = section(&fake, &scrum_backlog()).await;
    let kanban = section(&fake, &kanban_backlog()).await;

    let sprint_names: BTreeSet<String> = ["To Do", "In Progress", "In Review", "Done"]
        .map(str::to_owned)
        .into();
    assert_eq!(statuses(&sprint_rows), sprint_names);
    assert!(statuses(&board).len() >= 3);
    assert!(!statuses(&board).contains("Backlog"));
    assert!(!statuses(&scrum).contains("Done"));
    assert!(!statuses(&kanban).contains("Done"));
    assert_eq!(statuses(&kanban), BTreeSet::from(["Backlog".to_owned()]));
}

#[tokio::test]
async fn a_scrum_board_reads_its_cards_from_the_first_active_sprint() {
    let fake = site(&SECTIONS);
    let query = sprint_cards(&fake, 14).await;

    let rows = follow(|token| {
        let (fake, query) = (&fake, &query);
        async move { fake.board_issues_page(query, token.as_deref()).await }
    })
    .await;

    assert_eq!(rows.len(), 2_300);
}

#[tokio::test]
async fn the_numbered_page_fails_once_in_all() {
    let fake = site(&[
        "large-section=CASE:Sprint 14:2300",
        "section-page-fail=CASE:Sprint 14:12",
    ]);
    let query = sprint(14);
    let twelfth = token_of_page(&fake, &query, 12).await;

    let failed = page_of(&fake, &query, Some(&twelfth)).await.unwrap_err();
    let again = page_of(&fake, &query, Some(&twelfth)).await.unwrap();
    let other = token_of_page(&fake, &query, 12).await;
    let second_chain = page_of(&fake, &query, Some(&other)).await.unwrap();

    assert_eq!(failed.status_code(), Some(500));
    assert_eq!(again.issues.len(), 100);
    assert_eq!(second_chain.issues.len(), 100);
}

#[tokio::test]
async fn the_board_and_the_section_of_one_sprint_share_the_fault() {
    let fake = site(&[
        "large-section=CASE:Sprint 14:300",
        "section-page-fail=CASE:Sprint 14:1",
    ]);
    let query = sprint_cards(&fake, 14).await;

    let first = fake.board_issues_page(&query, None).await.unwrap_err();
    let section_page = page_of(&fake, &sprint(14), None).await.unwrap();

    assert_eq!(first.status_code(), Some(500));
    assert_eq!(section_page.issues.len(), 100);
}

#[tokio::test]
async fn page_one_fails_the_first_ask_alone() {
    let fake = site(&[
        "large-section=CASE:Backlog:300",
        "section-page-fail=CASE:Backlog:1",
    ]);
    let query = scrum_backlog();

    let failed = page_of(&fake, &query, None).await.unwrap_err();
    let next = page_of(&fake, &query, None).await.unwrap();

    assert_eq!(failed.status_code(), Some(500));
    assert_eq!(next.issues.len(), 100);
}

#[tokio::test]
async fn a_fault_meets_its_own_list_alone() {
    let fake = site(&[
        "large-section=CASE:Sprint 14:200",
        "large-section=CASE:Sprint 15:200",
        "large-section=CASE1:Board:200",
        "large-section=CASE1:Backlog:200",
        "section-page-fail=CASE1:Backlog:1",
        "section-page-fail=CASE:Sprint 14:1",
    ]);

    let board = cards(&fake, 2).await;
    let board_page = fake.board_issues_page(&board, None).await.unwrap();
    let other = page_of(&fake, &sprint(15), None).await.unwrap();
    let epics = fake
        .search_page(
            &jira_api::IssueQuery::new("CASE", &[], jira_api::PortScope::OpenEpicRows),
            None,
        )
        .await;

    assert_eq!(board_page.issues.len(), 100);
    assert_eq!(other.issues.len(), 100);
    assert!(epics.is_ok());
    assert_eq!(
        page_of(&fake, &kanban_backlog(), None)
            .await
            .unwrap_err()
            .status_code(),
        Some(500)
    );
}

#[tokio::test]
async fn the_fallback_search_meets_the_sections_fault() {
    let fake = site(&[
        "backlog-400=CASE1 board",
        "large-section=CASE1:Backlog:1300",
        "section-page-fail=CASE1:Backlog:1",
    ]);
    let ids = status_ids(&fake, 2, true).await;
    let filter = fake.filter_jql("10001").await;
    let search = BacklogSearch::new(&filter.unwrap_or_default(), &ids);

    let refused = page_of(&fake, &kanban_backlog(), None).await.unwrap_err();
    let failed = fake.backlog_search_page(&search, None).await.unwrap_err();
    let first = fake.backlog_search_page(&search, None).await.unwrap();

    assert_eq!(refused.status_code(), Some(400));
    assert_eq!(failed.status_code(), Some(500));
    assert_eq!(first.issues.len(), 100);
}

#[tokio::test]
async fn the_filter_of_one_board_cannot_be_read() {
    let fake = site(&["filter-read-fails=CASE1 board"]);
    let read = |id: &'static str| {
        let fake = &fake;
        async move { fake.filter_jql(id).await }
    };
    for _ in 0..3 {
        assert_eq!(
            read("10001").await.unwrap_err().status_code(),
            Some(500),
            "a filter of the board"
        );
    }
    assert!(read("10000").await.is_ok());
}

#[test]
fn each_setting_is_refused_by_name() {
    let fake = FakeJira::mockup_world();
    for spec in [
        "large-section=NOPE:Sprint 14:3",
        "large-section=CASE:Sprint 99:3",
        "large-section=CASE:Sprint 14",
        "large-section=CASE:Sprint 14:many",
        "large-section",
        "section-page-fail=CASE:Sprint 14:0",
        "section-page-fail=CASE:Sprint 14:x",
        "section-page-fail=NOPE:Backlog:1",
        "section-page-fail=CASE:Nowhere:1",
        "filter-read-fails=No such board",
        "filter-read-fails",
    ] {
        let error = scenario::apply(&fake, spec).unwrap_err();
        let name = spec.split('=').next().unwrap();
        assert!(
            error.contains(name) || error.contains("no board"),
            "{spec}: {error}"
        );
    }
}

#[tokio::test]
async fn a_count_of_nought_leaves_the_section_empty() {
    let fake = site(&[
        "large-section=CASE:Sprint 16:0",
        "large-section=CASE:Backlog:0",
    ]);

    assert_eq!(section(&fake, &sprint(16)).await.len(), 0);
    assert_eq!(section(&fake, &scrum_backlog()).await.len(), 0);
}

#[tokio::test]
async fn a_section_fault_leaves_the_group_faults_alone() {
    let fake = site(&["section-page-fail=CASE:Sprint 14:1"]);
    let query = jira_api::IssueQuery::new("CASE", &[], jira_api::PortScope::OpenEpicRows);

    assert!(fake.search_page(&query, None).await.is_ok());
}

async fn second_token(fake: &FakeJira, query: &SectionQuery) -> String {
    page_of(fake, query, None)
        .await
        .unwrap()
        .next_page_token
        .unwrap()
}

#[tokio::test]
async fn a_held_section_page_waits_for_its_release_and_no_other_page_does() {
    let fake = site(&["large-section=CASE:Sprint 14:300"]);
    let query = sprint(14);
    let held = fake.hold_section_page(FakeSection::Sprint(14), 2);
    let second = second_token(&fake, &query).await;
    let asked = second.clone();
    let waiting = {
        let (fake, query) = (fake.clone(), query.clone());
        tokio::spawn(async move { page_of(&fake, &query, Some(&asked)).await })
    };
    while !fake
        .requests()
        .iter()
        .any(|sent| sent.token.as_deref() == Some(second.as_str()))
    {
        tokio::task::yield_now().await;
    }

    let first = page_of(&fake, &query, None).await.unwrap();

    assert!(!waiting.is_finished());
    assert_eq!(first.issues.len(), 100);
    held.release();
    assert_eq!(waiting.await.unwrap().unwrap().issues.len(), 100);
}
