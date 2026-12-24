#![allow(clippy::unwrap_used)]
#![cfg(feature = "fake")]

mod support;

use support::{
    cards, chain, failed, kanban_backlog, refused_by_name, scrum_backlog, section, site, sprint,
    sprint_cards, status_ids,
};

use jira_api::local_jira::{FakeJira, FakeSection};
use jira_api::world::World;
use jira_api::{
    BacklogSearch, BoardIssueQuery, IssueQuery, IssueRow, JiraApi, JiraError, PortScope,
    SectionQuery,
};

const EPIC: &str = "Claimant portal refresh";
const BROKEN: &str = "Jira could not run the search.";
const MESSAGE: &str = "Jira is reindexing this project.";
const OPEN: &str = "statusCategory != Done ORDER BY priority DESC, updated DESC";

const SECTIONS: [&str; 4] = [
    "large-section=CASE:Sprint 14:2300",
    "large-section=CASE:Sprint 15:1300",
    "large-section=CASE:Sprint 16:12",
    "large-section=CASE:Backlog:2100",
];

fn word(word: &str) -> Vec<String> {
    vec![format!("text ~ \"{word}*\"")]
}

fn summaries(rows: &[IssueRow]) -> Vec<String> {
    rows.iter().map(|row| row.fields.summary.clone()).collect()
}

fn site_with(base: &[&str], more: &[&str]) -> FakeJira {
    let all: Vec<&str> = base.iter().chain(more).copied().collect();
    site(&all)
}

fn searched(query: SectionQuery, clauses: Vec<String>) -> SectionQuery {
    query.with_clauses(clauses)
}

fn messages(error: &JiraError) -> Vec<String> {
    match error {
        JiraError::Status { messages, .. } => messages.clone(),
        other => panic!("not a refusal with a message: {other}"),
    }
}

#[tokio::test]
async fn a_filter_finds_the_matches_at_the_far_end_of_a_list() {
    let fake = site_with(
        &SECTIONS,
        &[
            "section-matches=CASE:Sprint 14:audit:40",
            "section-matches=CASE:Sprint 14:refund:1200",
            "section-matches=CASE:Backlog:audit:300",
        ],
    );

    let sprint_audit = section(&fake, &searched(sprint(14), word("audit"))).await;
    let sprint_refund = section(&fake, &searched(sprint(14), word("refund"))).await;
    let backlog_audit = section(&fake, &searched(scrum_backlog(), word("audit"))).await;
    let board_audit = chain_cards(&fake, 14, word("audit")).await;
    let unfiltered = section(&fake, &sprint(14)).await;

    assert_eq!(sprint_audit.len(), 40);
    assert_eq!(
        summaries(&sprint_audit).first().unwrap(),
        "Sprint 14 issue 2261 audit refund"
    );
    assert_eq!(sprint_refund.len(), 1200);
    assert_eq!(
        summaries(&sprint_refund).first().unwrap(),
        "Sprint 14 issue 1101 refund"
    );
    assert_eq!(backlog_audit.len(), 300);
    assert_eq!(summaries(&board_audit), summaries(&sprint_audit));
    assert_eq!(unfiltered.len(), 2300);
    let keys: std::collections::BTreeSet<_> = sprint_refund.iter().map(|row| &row.key).collect();
    assert_eq!(keys.len(), 1200);
}

async fn chain_cards(fake: &FakeJira, sprint: u64, clauses: Vec<String>) -> Vec<IssueRow> {
    let query = sprint_cards(fake, sprint).await.with_clauses(clauses);
    card_chain(fake, &query).await
}

async fn card_chain(fake: &FakeJira, query: &BoardIssueQuery) -> Vec<IssueRow> {
    support::follow(|token| async move { fake.board_issues_page(query, token.as_deref()).await })
        .await
}

#[tokio::test]
async fn a_kanban_board_filters_its_cards_and_its_backlog_with_the_clauses_alone() {
    let fake = site_with(
        &[
            "large-section=CASE1:Board:2300",
            "large-section=CASE1:Backlog:2100",
        ],
        &[
            "section-matches=CASE1:Board:audit:30",
            "section-matches=CASE1:Backlog:audit:25",
            "section-type=CASE1:Backlog:Bug:60",
        ],
    );

    let whole = section(&fake, &kanban_backlog()).await;
    let audit = section(&fake, &searched(kanban_backlog(), word("audit"))).await;
    let bugs = section(
        &fake,
        &searched(kanban_backlog(), vec!["issuetype = \"Bug\"".to_owned()]),
    )
    .await;
    let query = cards(&fake, 2).await.with_clauses(word("audit"));
    let board = card_chain(&fake, &query).await;

    assert_eq!(whole.len(), 2100);
    assert_eq!(audit.len(), 25);
    assert_eq!(bugs.len(), 60);
    assert_eq!(board.len(), 30);
}

#[tokio::test]
async fn the_fallback_search_keeps_the_saved_filter_and_the_clauses() {
    let fake = site_with(
        &[
            "large-section=CASE1:Backlog:1300",
            "backlog-400=CASE1 board",
        ],
        &["section-matches=CASE1:Backlog:audit:25"],
    );
    let ids = status_ids(&fake, 2, true).await;
    let filter = fake.filter_jql("10001").await.unwrap_or_default();
    let search = BacklogSearch::new(&filter, &ids).with_clauses(&word("audit"));

    assert!(
        search
            .jql
            .contains("AND text ~ \"audit*\" ORDER BY Rank ASC")
    );
    assert_eq!(search.jql.matches("ORDER BY").count(), 1);
    let rows = support::follow(|token| {
        let (fake, search) = (&fake, &search);
        async move { fake.backlog_search_page(search, token.as_deref()).await }
    })
    .await;
    assert_eq!(rows.len(), 25);
}

#[tokio::test]
async fn a_type_setting_leaves_its_type_at_the_end_of_the_list() {
    let fake = site_with(
        &SECTIONS,
        &[
            "section-type=CASE:Sprint 14:Bug:40",
            "section-matches=CASE:Sprint 14:audit:10",
        ],
    );
    let bugs = vec!["issuetype = \"Bug\"".to_owned()];
    let both = vec![bugs[0].clone(), word("audit")[0].clone()];

    let only_bugs = section(&fake, &searched(sprint(14), bugs)).await;
    let bugs_with_audit = section(&fake, &searched(sprint(14), both)).await;

    assert_eq!(only_bugs.len(), 40);
    assert_eq!(bugs_with_audit.len(), 10);
}

#[tokio::test]
async fn the_candidates_search_takes_a_text() {
    let fake = site(&[
        &format!("large-candidates=CASE:{EPIC}:2812"),
        "section-matches=CASE:Candidates:audit:30",
        "section-matches=CASE:Candidates:refund:1200",
    ]);
    let ids: Vec<String> = ["Bug", "Story", "Task"]
        .into_iter()
        .map(|name| fake.with_world(|world| world.type_id_of("CASE", name).unwrap()))
        .collect();
    let query =
        |clauses| IssueQuery::new("CASE", &ids, PortScope::Candidates).with_clauses(clauses);

    let audit = chain(&fake, &query(word("audit"))).await;
    let refund = chain(&fake, &query(word("refund"))).await;
    let all = chain(&fake, &query(Vec::new())).await;

    assert_eq!(audit.len(), 30);
    assert_eq!(
        summaries(&audit).first().unwrap(),
        "Candidate 2783 audit refund"
    );
    assert_eq!(refund.len(), 1200);
    assert_eq!(all.len(), 2812);
    assert_eq!(summaries(&all).first().unwrap(), "Candidate 1");
}

#[tokio::test]
async fn a_refused_word_meets_one_list_alone_every_time() {
    let fake = site_with(
        &SECTIONS,
        &[
            &format!("large-candidates=CASE:{EPIC}:300"),
            &format!("section-filter-refused=CASE:Sprint 14:broken:{BROKEN}"),
            &format!("section-filter-refused=CASE:Candidates:broken:{BROKEN}"),
        ],
    );
    let ids = vec![fake.with_world(|world| world.type_id_of("CASE", "Task").unwrap())];
    let candidates =
        |clauses| IssueQuery::new("CASE", &ids, PortScope::Candidates).with_clauses(clauses);

    for _ in 0..2 {
        let refused = fake
            .section_page(&searched(sprint(14), word("broken")), None)
            .await
            .unwrap_err();
        assert_eq!(failed(&refused), Some(400));
        assert_eq!(messages(&refused), vec![BROKEN.to_owned()]);
        let candidate = fake
            .search_page(&candidates(word("broken")), None)
            .await
            .unwrap_err();
        assert_eq!(messages(&candidate), vec![BROKEN.to_owned()]);
    }
    let both = vec!["(key = CASE-1 OR text ~ \"broken*\")".to_owned()];
    let keyed = fake
        .section_page(&searched(sprint(14), both), None)
        .await
        .unwrap_err();
    assert_eq!(failed(&keyed), Some(400));
    for ok in [word("other"), word("brokenly"), Vec::new()] {
        assert!(
            fake.section_page(&searched(sprint(14), ok.clone()), None)
                .await
                .is_ok()
        );
        assert!(fake.search_page(&candidates(ok), None).await.is_ok());
    }
    assert!(
        fake.section_page(&searched(sprint(15), word("broken")), None)
            .await
            .is_ok()
    );
    assert!(
        fake.section_page(&searched(scrum_backlog(), word("broken")), None)
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn a_limited_word_answers_429_every_time() {
    let fake = site_with(&SECTIONS, &["section-filter-limited=CASE:Sprint 14:slow"]);

    for _ in 0..5 {
        let error = fake
            .section_page(&searched(sprint(14), word("slow")), None)
            .await
            .unwrap_err();
        assert_eq!(failed(&error), Some(429));
    }
    assert!(fake.section_page(&sprint(14), None).await.is_ok());
}

#[tokio::test]
async fn an_unknown_value_is_refused_on_every_list_and_only_candidates_count_as_candidates() {
    let fake = site_with(
        &SECTIONS,
        &[
            &format!("large-candidates=CASE:{EPIC}:300"),
            "candidates-page-fail=CASE:1",
        ],
    );
    let phantom = vec!["priority in (\"Phantom\")".to_owned()];

    let sprint_error = fake
        .section_page(&searched(sprint(14), phantom.clone()), None)
        .await
        .unwrap_err();
    let backlog_error = fake
        .section_page(&searched(scrum_backlog(), phantom.clone()), None)
        .await
        .unwrap_err();
    let board_error = fake
        .board_issues_page(&sprint_cards(&fake, 14).await.with_clauses(phantom), None)
        .await
        .unwrap_err();

    for error in [&sprint_error, &backlog_error, &board_error] {
        assert_eq!(
            messages(error),
            vec!["The value 'Phantom' does not exist for the field 'priority'.".to_owned()]
        );
    }
    let key = fake
        .search_jql(
            "project = CASE AND text ~ \"candidate*\" ORDER BY priority DESC, updated DESC",
            &jira_api::ROW_FIELDS,
            jira_api::PAGE_SIZE,
            None,
        )
        .await;
    let keyed = fake
        .search_jql(
            "project = CASE AND (key = CASE-1 OR text ~ \"x\") ORDER BY key ASC",
            &jira_api::ROW_FIELDS,
            jira_api::PAGE_SIZE,
            None,
        )
        .await;
    assert!(key.is_ok());
    assert!(keyed.is_ok());
}

#[test]
fn each_setting_is_refused_by_name() {
    let fake = FakeJira::mockup_world();
    refused_by_name(
        &fake,
        &[
            "section-matches=NOPE:Sprint 14:audit:3",
            "section-matches=CASE:Nowhere:audit:3",
            "section-matches=CASE:Sprint 14:audit",
            "section-matches=CASE:Sprint 14::3",
            "section-matches=CASE:Sprint 14:two words:3",
            "section-matches=CASE:Sprint 14:audit:many",
            "section-matches=CASE:Sprint 14:audit:99999",
            "section-type=CASE:Sprint 14:Nonsense:3",
            "section-type=CASE:Sprint 14:Bug",
            "section-filter-refused=CASE:Sprint 14:broken",
            "section-filter-refused=CASE:Sprint 14:two words:message",
            "section-filter-limited=CASE:Sprint 14",
            "section-filter-limited=NOPE:Sprint 14:slow",
            "section-matches",
        ],
    );
    assert_eq!(
        FakeSection::Sprint(14),
        fake.with_world(|world| world.section_named("CASE", "Sprint 14").unwrap())
    );
}

fn open(world: &mut World, more: &str) -> Vec<String> {
    let ids: Vec<String> = ["Bug", "Story", "Task"]
        .iter()
        .map(|name| world.type_id_of("CASE", name).unwrap())
        .collect();
    let types = ids.join(", ");
    world
        .matching_keys(&format!(
            "project = CASE AND issuetype in ({types}) {more} AND {OPEN}"
        ))
        .unwrap()
}

#[test]
fn a_person_holds_as_many_open_bugs_as_asked_on_both_sides_of_the_first_thousand() {
    let fake = site(&[
        "large-project=CASE:4303:4400",
        "assignable-people=CASE:3:40",
        "person-bugs=CASE:Bob Stone:37",
    ]);
    fake.with_world(|world| {
        let all = open(world, "");
        let bobs = open(world, "AND assignee in (\"bob-stone\")");
        let bug = world.type_id_of("CASE", "Bug").unwrap();

        assert_eq!(all.len(), 4312);
        assert_eq!(bobs.len(), 37);
        assert!(bobs.iter().all(|key| {
            world.type_id_of("CASE", &world.issue(key).unwrap().issue_type) == Some(bug.clone())
        }));
        let places: Vec<usize> = bobs
            .iter()
            .map(|key| all.iter().position(|held| held == key).unwrap())
            .collect();
        assert!(places.iter().any(|at| *at < 1_000));
        assert!(places.iter().any(|at| *at >= 1_000));
        let people = world.assignable_people("CASE", Some("Bob")).unwrap();
        assert_eq!(people.body[0]["displayName"], "Bob Stone");
    });
}

#[test]
fn a_refused_word_meets_the_open_list_once() {
    let fake = site(&[
        "large-project=CASE:1200:1200",
        &format!("list-filter-refused=CASE:invoices:{MESSAGE}"),
    ]);
    fake.with_world(|world| {
        let text = |word: &str| {
            format!("project = CASE AND statusCategory != Done AND text ~ \"{word}*\" ORDER BY priority DESC, updated DESC")
        };
        world.search(&text("invoice"), None, &[], None).unwrap();
        let refused = world.search(&text("invoices"), None, &[], None).unwrap_err();
        assert_eq!(refused.messages(), vec![MESSAGE.to_owned()]);
        world.search(&text("invoices"), None, &[], None).unwrap();
    });
}

#[test]
fn a_list_narrowed_to_a_person_waits_and_no_other_does() {
    let fake = site(&[
        "large-project=CASE:1200:1200",
        "assignable-people=CASE:3:40",
        "person-bugs=CASE:Bob Stone:37",
        "person-delay=CASE:Bob Stone:6000",
    ]);
    fake.with_world(|world| {
        let mut waits = |more: &str| {
            let list = format!("project = CASE AND {OPEN}")
                .replace("AND statusC", &format!("{more} AND statusC"));
            let searched = world.group_search(&list, None).unwrap();
            world.group_delay(&searched)
        };
        assert_eq!(waits("AND (assignee in (\"bob-stone\"))"), Some(6_000));
        assert_eq!(waits("AND (assignee in (\"carol-diaz\"))"), None);
        assert_eq!(waits(""), None);
    });
}

#[test]
fn a_setting_that_cannot_hold_is_refused_by_name() {
    let fake = site(&["large-project=CASE:1200:1200"]);
    refused_by_name(
        &fake,
        &[
            "person-bugs=NOPE:Bob Stone:3",
            "person-bugs=CASE:Bob Stone",
            "person-bugs=CASE:Bob Stone:0",
            "person-bugs=CASE:Bob Stone:5000",
            "person-delay=CASE:Bob Stone:6000",
            "person-delay=CASE:Riley Chen:soon",
            "list-filter-refused=CASE:invoices",
            "list-filter-refused=CASE:two words:message",
        ],
    );
}
