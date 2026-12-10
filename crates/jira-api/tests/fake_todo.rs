#![allow(clippy::unwrap_used)]
#![cfg(feature = "fake")]

mod support;

use support::{count, keys};

use std::time::Duration;

use jira_api::fake::scenarios::{
    self, LARGE_MATCH, LARGE_MATCH_AT, LARGE_OPEN, LARGE_RETRY, LARGE_STALL, LARGE_TOTAL,
    large_project, large_todo,
};
use jira_api::fake::world::{MANAGER_ID, World};
use jira_api::fake::{Call, FakeGroup, FakeJira, ListFault, Refusal};
use jira_api::{JiraApi, JiraError, ROW_FIELDS, SearchPage};
use serde_json::Value;

const TODO: &str =
    "project = LARGE AND statusCategory = \"To Do\" ORDER BY priority DESC, updated DESC";
const TODO_TEXT: &str = "project = LARGE AND statusCategory = \"To Do\" AND text ~ \"export\" ORDER BY priority DESC, updated DESC";

fn messages(refusal: &Refusal) -> (u16, Vec<String>) {
    (refusal.status, refusal.messages())
}

fn failed(code: u16, message: &str) -> JiraError {
    JiraError::Status {
        code,
        messages: vec![message.to_owned()],
        fields: vec![],
    }
}

fn small_large() -> FakeJira {
    let fake = FakeJira::mockup_world();
    large_project(&fake, "LARGE", scenarios::LargeShape::new(250, 300));
    fake
}

async fn todo_page(
    fake: &FakeJira,
    jql: &str,
    token: Option<&str>,
) -> Result<SearchPage, JiraError> {
    fake.search_jql(jql, &ROW_FIELDS, token).await
}

async fn second_token(fake: &FakeJira, jql: &str) -> String {
    todo_page(fake, jql, None)
        .await
        .unwrap()
        .next_page_token
        .unwrap()
}

#[test]
fn text_matches_every_word_of_the_summary_in_any_case_and_nothing_else() {
    let mut world = World::mockup();

    let both = keys(
        &mut world,
        "project = CASE AND text ~ \"UPLOAD attachments\"",
    );
    let part = keys(&mut world, "project = CASE AND text ~ \"attach\"");
    let one_missing = keys(
        &mut world,
        "project = CASE AND text ~ \"attachments vanish\"",
    );
    let described = keys(&mut world, "project = CASE AND text ~ \"reported\"");
    let escaped = keys(&mut world, r#"project = CASE AND text ~ "\"intake\" form""#);

    assert_eq!(both, ["CASE-5"]);
    assert_eq!(part, Vec::<String>::new());
    assert_eq!(one_missing, Vec::<String>::new());
    assert_eq!(described, Vec::<String>::new());
    assert_eq!(escaped, ["CASE-8"]);
}

#[test]
fn assignee_priority_sprint_and_key_narrow_a_search() {
    let fake = FakeJira::mockup_world();
    scenarios::in_sprint(&fake, "CASE-3", 14);
    fake.with_world(|world| {
        let assigned = keys(
            world,
            &format!("project = CASE AND assignee = {MANAGER_ID}"),
        );
        let unassigned = count(world, "project = CASE AND assignee is EMPTY");
        let high = keys(world, "project = CASE AND priority = high");
        let high_by_id = keys(world, "project = CASE AND priority = 2");
        let ends = keys(world, "project = CASE AND priority in (Highest, 5)");
        let sprint = keys(world, "project = CASE AND sprint = 14");
        let key = keys(world, "project = CASE AND key = case-4");

        assert_eq!(assigned, ["CASE-1"]);
        assert_eq!(unassigned, 7);
        assert_eq!(high, ["CASE-1", "CASE-5"]);
        assert_eq!(high_by_id, high);
        assert_eq!(ends, ["CASE-2", "CASE-8"]);
        assert_eq!(sprint, ["CASE-3"]);
        assert_eq!(key, ["CASE-4"]);
    });
}

#[test]
fn the_count_answers_what_the_search_finds_and_refuses_what_it_refuses() {
    let mut world = World::mockup();
    for jql in [
        "project = CASE",
        "project = CASE AND statusCategory = \"To Do\"",
        "project = CASE AND statusCategory = \"To Do\" AND text ~ intake",
        "project = CASE AND priority != Low AND issuetype = Task",
    ] {
        let found = keys(&mut world, jql).len() as u64;
        assert_eq!(count(&world, jql), found, "{jql}");
        assert!(found > 0, "{jql}");
    }

    let searched = world
        .search("project = CASE AND summary ~ intake", None, &[], None)
        .unwrap_err();
    let counted = world
        .count("project = CASE AND summary ~ intake")
        .unwrap_err();

    let expected = (
        400,
        vec!["The fake Jira takes no clause on 'summary'.".to_owned()],
    );
    assert_eq!(messages(&searched), expected);
    assert_eq!(messages(&counted), expected);
}

#[tokio::test]
async fn an_in_process_count_is_logged_as_a_count_of_its_project() {
    let fake = FakeJira::mockup_world();
    fake.clear_requests();

    let counted = fake
        .count_issues("project = CASE AND statusCategory = \"To Do\"")
        .await
        .unwrap();

    assert_eq!(counted, 4);
    assert_eq!(
        support::calls_and_targets(&fake),
        [(Call::CountIssues, "CASE".to_owned())]
    );
}

#[tokio::test]
async fn an_unterminated_quote_in_a_text_is_refused_by_a_search_and_a_count_with_jiras_message() {
    let fake = small_large();
    let quoted = "project = LARGE AND statusCategory = \"To Do\" AND text ~ \"export \\\"timeout\" ORDER BY priority DESC, updated DESC";
    let message = "Error in the JQL Query: The quoted string is not terminated.";

    let searched = todo_page(&fake, quoted, None).await.unwrap_err();
    let counted = fake.count_issues(quoted).await.unwrap_err();

    assert_eq!(searched, failed(400, message));
    assert_eq!(counted, failed(400, message));
    assert!(todo_page(&fake, TODO_TEXT, None).await.is_ok());
}

#[tokio::test]
async fn a_failing_page_fails_on_its_number_alone() {
    let fake = small_large();
    fake.list_fault(ListFault::PageFails {
        group: FakeGroup::ToDo,
        project: "LARGE".to_owned(),
        page: 2,
    });

    let token = second_token(&fake, TODO).await;
    let second = todo_page(&fake, TODO, Some(&token)).await.unwrap_err();
    let other_page_two = {
        let jql = "project = LARGE ORDER BY key ASC";
        let token = fake.search_jql(jql, &ROW_FIELDS, None).await.unwrap();
        fake.search_jql(jql, &ROW_FIELDS, token.next_page_token.as_deref())
            .await
    };

    assert_eq!(second, failed(500, "The page could not be read."));
    assert!(other_page_two.is_ok());
    fake.clear_list_faults();
    assert!(todo_page(&fake, TODO, Some(&token)).await.is_ok());
}

#[tokio::test]
async fn a_failing_count_fails_on_a_to_do_count_of_its_project_alone() {
    let fake = small_large();
    fake.list_fault(ListFault::CountFails {
        group: FakeGroup::ToDo,
        project: "LARGE".to_owned(),
    });

    let todo = fake
        .count_issues("project = LARGE AND statusCategory = \"To Do\"")
        .await;
    let whole = fake.count_issues("project = LARGE").await;
    let other = fake
        .count_issues("project = CASE AND statusCategory = \"To Do\"")
        .await;

    assert_eq!(todo, Err(failed(500, "The count could not be read.")));
    assert_eq!(whole, Ok(300));
    assert_eq!(other, Ok(4));
}

#[tokio::test]
async fn a_limit_answers_429_with_its_wait_the_times_it_was_given() {
    let fake = small_large();
    fake.list_fault(ListFault::Limited {
        group: FakeGroup::ToDo,
        project: "LARGE".to_owned(),
        seconds: 20,
        text_only: false,
        times: Some(2),
    });

    let first = todo_page(&fake, TODO, None).await.unwrap_err();
    let other = todo_page(&fake, "project = CASE AND statusCategory = \"To Do\"", None).await;
    let second = todo_page(&fake, TODO, None).await.unwrap_err();
    let third = todo_page(&fake, TODO, None).await;

    assert_eq!(first, JiraError::rate_limited(Some(20)));
    assert!(other.is_ok());
    assert_eq!(second, JiraError::rate_limited(Some(20)));
    assert_eq!(third.unwrap().issues.len(), 100);
}

#[tokio::test]
async fn a_text_limit_answers_429_on_a_text_search_alone() {
    let fake = small_large();
    scenarios::apply(&fake, "todo-text-limited=LARGE:7").unwrap();

    let plain = todo_page(&fake, TODO, None).await;
    let narrowed = todo_page(&fake, TODO_TEXT, None).await.unwrap_err();

    assert!(plain.is_ok());
    assert_eq!(narrowed, JiraError::rate_limited(Some(7)));
}

#[tokio::test]
async fn a_move_fault_429_still_carries_no_wait() {
    let fake = FakeJira::mockup_world();
    scenarios::apply(&fake, "move-limited=Sprint 16").unwrap();

    let error = fake.move_to_sprint(16, &["CASE-1".to_owned()]).await;

    assert_eq!(error, Err(JiraError::rate_limited(None)));
}

#[tokio::test(start_paused = true)]
async fn a_delay_slows_a_to_do_page_with_a_token_or_a_text_clause_alone() {
    let fake = small_large();
    scenarios::apply(&fake, "todo-delay=LARGE:5000").unwrap();
    let wait = Duration::from_secs(5);

    let started = tokio::time::Instant::now();
    let token = second_token(&fake, TODO).await;
    let first = started.elapsed();
    let paging = tokio::time::Instant::now();
    todo_page(&fake, TODO, Some(&token)).await.unwrap();
    let paged = paging.elapsed();
    let narrowing = tokio::time::Instant::now();
    todo_page(&fake, TODO_TEXT, None).await.unwrap();
    let narrowed = narrowing.elapsed();

    assert_eq!(first, Duration::ZERO);
    assert!(paged >= wait, "{paged:?}");
    assert!(narrowed >= wait, "{narrowed:?}");
}

#[tokio::test(start_paused = true)]
async fn a_delay_slows_a_refused_to_do_search_like_an_answered_one() {
    let fake = small_large();
    scenarios::apply(&fake, "todo-delay=LARGE:5000").unwrap();
    let quoted = "project = LARGE AND statusCategory = \"To Do\" AND text ~ \"export \\\"timeout\" ORDER BY priority DESC, updated DESC";
    let wait = Duration::from_secs(5);

    let started = tokio::time::Instant::now();
    let refused = todo_page(&fake, quoted, None).await.unwrap_err();
    let waited = started.elapsed();

    assert_eq!(
        refused,
        failed(
            400,
            "Error in the JQL Query: The quoted string is not terminated."
        )
    );
    assert!(waited >= wait, "{waited:?}");
}

#[tokio::test(start_paused = true)]
async fn a_held_to_do_page_waits_for_release_and_the_others_pass() {
    let fake = small_large();
    let held = fake.hold_todo_page("LARGE", 2);
    let token = second_token(&fake, TODO).await;
    fake.clear_requests();
    let other = fake.clone();
    let page_token = token.clone();
    let mut task = tokio::spawn(async move { todo_page(&other, TODO, Some(&page_token)).await });

    let waited = tokio::time::timeout(Duration::from_secs(60), &mut task).await;
    let logged: Vec<(Call, Option<String>)> = fake
        .requests()
        .into_iter()
        .map(|r| (r.call, r.token))
        .collect();
    held.release();
    let answer = task.await.unwrap();

    assert!(waited.is_err());
    assert_eq!(logged, [(Call::SearchToDo, Some(token))]);
    assert_eq!(answer.unwrap().issues.len(), 99);
}

#[test]
fn the_large_project_splits_its_issues_across_the_three_categories() {
    let fake = FakeJira::mockup_world();
    large_project(
        &fake,
        "LARGE",
        scenarios::LargeShape::new(LARGE_OPEN, LARGE_TOTAL),
    );
    scenarios::apply(&fake, "large-project=LARGE2:1500").unwrap();

    fake.with_world(|world| {
        let in_category = |key: &str, category: &str| {
            count(
                world,
                &format!("project = {key} AND statusCategory = \"{category}\""),
            )
        };
        assert_eq!(in_category("LARGE", "To Do"), 3_980);
        assert_eq!(in_category("LARGE", "In Progress"), 1_020);
        assert_eq!(in_category("LARGE", "Done"), 45_000);
        assert_eq!(in_category("LARGE2", "To Do"), 1_194);
        assert_eq!(in_category("LARGE2", "In Progress"), 306);
        assert_eq!(in_category("LARGE2", "Done"), 48_500);
        assert_eq!(count(world, "project = CASE"), 8);
    });
}

#[test]
fn the_large_project_lists_its_to_do_in_index_order_with_the_match_at_1500() {
    let fake = FakeJira::mockup_world();
    large_project(
        &fake,
        "LARGE",
        scenarios::LargeShape::new(LARGE_OPEN, LARGE_TOTAL),
    );

    fake.with_world(|world| {
        let listed = keys(world, TODO);
        let indexed: Vec<String> = (1..=large_todo(LARGE_OPEN))
            .map(|n| format!("LARGE-{n}"))
            .collect();
        let matched = &listed[LARGE_MATCH_AT - 1];
        let issue = world.issue(matched).unwrap();

        assert_eq!(listed, indexed);
        assert_eq!(
            (issue.summary.as_str(), issue.issue_type.as_str()),
            (LARGE_MATCH, "Bug")
        );
        assert_eq!(keys(world, TODO_TEXT), [matched.as_str()]);
        let gateway_todo = "project = LARGE AND statusCategory = \"To Do\" AND text ~ gateway";
        assert_eq!(count(world, gateway_todo), 0);
        let gateway: Vec<String> = keys(world, "project = LARGE AND text ~ gateway")
            .iter()
            .map(|key| world.issue(key).unwrap().summary.clone())
            .collect();
        assert_eq!(gateway, [LARGE_STALL, LARGE_RETRY]);
    });
}

const PROGRESS: &str =
    "project = LARGE AND statusCategory = \"In Progress\" ORDER BY priority DESC, updated DESC";
const DONE_RECENT: &str = "project = LARGE AND statusCategory = Done AND updated >= -30d ORDER BY priority DESC, updated DESC";

#[test]
fn the_large_in_progress_group_mixes_in_review_in_index_order_with_the_retry_past_a_thousand() {
    let fake = FakeJira::mockup_world();
    large_project(
        &fake,
        "LARGE",
        scenarios::LargeShape::new(LARGE_OPEN, LARGE_TOTAL),
    );

    fake.with_world(|world| {
        let listed = keys(world, PROGRESS);
        let first = large_todo(LARGE_OPEN) + 1;
        let indexed: Vec<String> = (first..=LARGE_OPEN).map(|n| format!("LARGE-{n}")).collect();
        let summary = |at: usize| world.issue(&listed[at - 1]).unwrap().summary.clone();
        let in_review = listed
            .iter()
            .filter(|key| world.issue(key).unwrap().status == "In Review")
            .count();

        assert_eq!(listed, indexed);
        assert_eq!(summary(scenarios::LARGE_STALL_AT), LARGE_STALL);
        assert_eq!(summary(scenarios::LARGE_RETRY_AT), LARGE_RETRY);
        assert_eq!(in_review, 1_020 / 4);
    });
}

#[test]
fn the_large_done_group_holds_its_recent_issues_alone() {
    let fake = FakeJira::mockup_world();
    large_project(
        &fake,
        "LARGE",
        scenarios::LargeShape::new(LARGE_OPEN, LARGE_TOTAL),
    );
    scenarios::apply(&fake, "large-project=WIDE:7000:7100:4500:30").unwrap();

    fake.with_world(|world| {
        let wide = |category: &str| {
            count(
                world,
                &format!("project = WIDE AND statusCategory = \"{category}\""),
            )
        };
        assert_eq!(count(world, DONE_RECENT), scenarios::LARGE_RECENT as u64);
        assert_eq!(wide("In Progress"), 4_500);
        assert_eq!(wide("To Do"), 2_500);
        assert_eq!(
            count(
                world,
                "project = WIDE AND statusCategory = Done AND updated >= -30d"
            ),
            30
        );
    });
}

#[tokio::test]
async fn each_group_fault_meets_only_its_own_group() {
    let fake = FakeJira::mockup_world();
    large_project(&fake, "LARGE", scenarios::LargeShape::new(500, 700));
    for spec in [
        "progress-page-fail=LARGE:2",
        "progress-count-fail=LARGE",
        "done-page-fail=LARGE:1",
    ] {
        scenarios::apply(&fake, spec).unwrap();
    }
    let todo =
        "project = LARGE AND statusCategory = \"To Do\" ORDER BY priority DESC, updated DESC";

    let progress = fake.search_jql(PROGRESS, &ROW_FIELDS, None).await.unwrap();
    let token = progress.next_page_token.clone();
    let second = fake
        .search_jql(PROGRESS, &ROW_FIELDS, token.as_deref())
        .await;
    let counted = fake
        .count_issues(PROGRESS.trim_end_matches(" ORDER BY priority DESC, updated DESC"))
        .await;
    let done = fake.search_jql(DONE_RECENT, &ROW_FIELDS, None).await;
    let untouched = fake.search_jql(todo, &ROW_FIELDS, None).await;

    assert!(token.is_some());
    assert_eq!(
        second.err().and_then(|error| error.status_code()),
        Some(500)
    );
    assert_eq!(
        counted.err().and_then(|error| error.status_code()),
        Some(500)
    );
    assert_eq!(done.err().and_then(|error| error.status_code()), Some(500));
    assert!(untouched.is_ok());
}

#[test]
fn a_small_large_project_puts_the_match_on_its_last_to_do() {
    let fake = FakeJira::mockup_world();
    large_project(&fake, "LARGE", scenarios::LargeShape::new(100, 120));

    fake.with_world(|world| {
        let listed = keys(world, TODO);
        assert_eq!(listed.len(), 80);
        assert_eq!(keys(world, TODO_TEXT), [listed[79].clone()]);
    });
}

#[test]
fn the_large_project_answers_the_statuses_and_types_of_case() {
    let fake = FakeJira::mockup_world();
    large_project(&fake, "LARGE", scenarios::LargeShape::new(10, 20));

    fake.with_world(|world| {
        let types = world.creatable_types("LARGE", None, None).unwrap().body;
        let names = support::type_names(&types);
        let statuses = world.project_statuses("LARGE").unwrap().body;
        let categories = support::status_names(world, "LARGE", 0);
        let case = world.project_statuses("CASE").unwrap().body;

        assert_eq!(names, ["Bug", "Story", "Task", "Epic"]);
        assert!(categories.contains(&("To Do".to_owned(), "new".to_owned())));
        assert!(categories.contains(&("In Progress".to_owned(), "indeterminate".to_owned())));
        assert!(categories.contains(&("Done".to_owned(), "done".to_owned())));
        assert_eq!(
            statuses[0]["statuses"].as_array().unwrap().len(),
            case[0]["statuses"].as_array().unwrap().len()
        );
        assert_ne!(statuses[0]["id"], Value::Null);
    });
    assert!(FakeJira::mockup_world().with_world(|world| world.project("LARGE").is_none()));
}

#[test]
fn the_to_do_settings_name_what_they_need() {
    let fake = FakeJira::mockup_world();
    for (spec, needle) in [
        ("large-project", "needs an argument"),
        (
            "large-project=",
            "needs <project>[:<open>[:<total>[:<progress>[:<recent>]]]]",
        ),
        ("large-project=LARGE:many", "needs a number"),
        (
            "large-project=LARGE:1:2:3:4:5",
            "needs <project>[:<open>[:<total>[:<progress>[:<recent>]]]]",
        ),
        ("todo-page-fail=LARGE", "needs <project>:<page>"),
        ("todo-page-fail=LARGE:two", "needs a number"),
        ("todo-count-fail", "needs an argument"),
        ("todo-count-fail=LARGE:2", "needs <project>"),
        ("todo-limited=LARGE", "needs <project>:<seconds>"),
        ("todo-text-limited=:20", "needs <project>:<seconds>"),
        ("todo-delay=LARGE", "needs <project>:<millis>"),
        ("progress-page-fail=LARGE", "needs <project>:<page>"),
        ("done-count-fail=LARGE:2", "needs <project>"),
    ] {
        let error = scenarios::apply(&fake, spec).unwrap_err();
        assert!(error.contains(needle), "{spec}: {error}");
    }
    assert!(fake.with_world(|world| world.project("LARGE").is_none()));
}

#[test]
fn the_whole_project_gives_sam_rivera_twelve_open_tasks_and_one_summary_nobody_shares() {
    let fake = FakeJira::mockup_world();
    scenarios::apply(&fake, "whole-project=WHOLE").unwrap();

    fake.with_world(|world| {
        let of = |clauses: &str| {
            count(
                world,
                &format!("project = WHOLE AND issuetype in (Bug, Story, Task) AND {clauses}"),
            )
        };
        let sam = format!("assignee in (\"{}\")", jira_api::fake::SAM_ID);
        let progress = "statusCategory = \"In Progress\"";
        let todo = "statusCategory = \"To Do\"";

        assert_eq!(of(progress) + of(todo), 300);
        assert_eq!(of(progress), 40);
        assert_eq!(of(&format!("{progress} AND issuetype = Task AND {sam}")), 3);
        assert_eq!(of(&format!("{todo} AND issuetype = Task AND {sam}")), 9);
        assert!(of(&format!("{todo} AND issuetype = Story AND {sam}")) > 0);
        assert_eq!(of("statusCategory != Done AND text ~ \"claims\""), 1);
        assert_eq!(
            of(&format!(
                "statusCategory != Done AND text ~ \"claims\" AND issuetype = Task AND {sam}"
            )),
            0
        );
        assert!(of("statusCategory = Done AND updated >= -30d") > 0);
    });
}
