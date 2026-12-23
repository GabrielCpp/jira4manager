#![allow(clippy::unwrap_used)]
#![cfg(feature = "fake")]

mod support;

use support::{count, keys};

use jira_api::local_jira::{FakeGroup, FakeJira, ListFault, PageAnswer};
use jira_api::scenario::{
    self, LARGE_MATCH, LARGE_MATCH_AT, LARGE_OPEN, LARGE_RETRY, LARGE_STALL, LARGE_TOTAL,
    large_project, large_todo,
};
use jira_api::world::{MANAGER_ID, World};
use jira_api::{JiraApi, JiraError, ROW_FIELDS, SearchPage};
use serde_json::Value;

const TODO: &str =
    "project = LARGE AND statusCategory = \"To Do\" ORDER BY priority DESC, updated DESC";
const TODO_TEXT: &str = "project = LARGE AND statusCategory = \"To Do\" AND text ~ \"export\" ORDER BY priority DESC, updated DESC";

fn failed(code: u16, message: &str) -> JiraError {
    JiraError::Status {
        code,
        messages: vec![message.to_owned()],
        fields: vec![],
    }
}

fn small_large() -> FakeJira {
    let fake = FakeJira::mockup_world();
    large_project(&fake, "LARGE", scenario::LargeShape::new(250, 300));
    fake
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
    let begun = keys(&mut world, "project = CASE AND text ~ \"attach*\"");
    let described = keys(&mut world, "project = CASE AND text ~ \"reported\"");
    let escaped = keys(&mut world, r#"project = CASE AND text ~ "\"intake\" form""#);

    assert_eq!(both, ["CASE-5"]);
    assert_eq!(part, Vec::<String>::new());
    assert_eq!(begun, ["CASE-5"]);
    assert_eq!(one_missing, Vec::<String>::new());
    assert_eq!(described, Vec::<String>::new());
    assert_eq!(escaped, ["CASE-8"]);
}

#[test]
fn assignee_priority_sprint_and_key_narrow_a_search() {
    let fake = FakeJira::mockup_world();
    scenario::in_sprint(&fake, "CASE-3", 14);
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

#[tokio::test]
async fn a_move_fault_429_still_carries_no_wait() {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "move-limited=Sprint 16").unwrap();

    let error = fake.move_to_sprint(16, &["CASE-1".to_owned()]).await;

    assert_eq!(error, Err(JiraError::rate_limited(None)));
}

#[test]
fn the_large_project_splits_its_issues_across_the_three_categories() {
    let fake = FakeJira::mockup_world();
    large_project(
        &fake,
        "LARGE",
        scenario::LargeShape::new(LARGE_OPEN, LARGE_TOTAL),
    );
    scenario::apply(&fake, "large-project=LARGE2:1500").unwrap();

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
        scenario::LargeShape::new(LARGE_OPEN, LARGE_TOTAL),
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
        scenario::LargeShape::new(LARGE_OPEN, LARGE_TOTAL),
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
        assert_eq!(summary(scenario::LARGE_STALL_AT), LARGE_STALL);
        assert_eq!(summary(scenario::LARGE_RETRY_AT), LARGE_RETRY);
        assert_eq!(in_review, 1_020 / 4);
    });
}

#[test]
fn the_large_done_group_holds_its_recent_issues_alone() {
    let fake = FakeJira::mockup_world();
    large_project(
        &fake,
        "LARGE",
        scenario::LargeShape::new(LARGE_OPEN, LARGE_TOTAL),
    );
    scenario::apply(&fake, "large-project=WIDE:7000:7100:4500:30").unwrap();

    fake.with_world(|world| {
        let wide = |category: &str| {
            count(
                world,
                &format!("project = WIDE AND statusCategory = \"{category}\""),
            )
        };
        assert_eq!(count(world, DONE_RECENT), scenario::LARGE_RECENT as u64);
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

#[test]
fn a_small_large_project_puts_the_match_on_its_last_to_do() {
    let fake = FakeJira::mockup_world();
    large_project(&fake, "LARGE", scenario::LargeShape::new(100, 120));

    fake.with_world(|world| {
        let listed = keys(world, TODO);
        assert_eq!(listed.len(), 80);
        assert_eq!(keys(world, TODO_TEXT), [listed[79].clone()]);
    });
}

#[test]
fn the_large_project_answers_the_statuses_and_types_of_case() {
    let fake = FakeJira::mockup_world();
    large_project(&fake, "LARGE", scenario::LargeShape::new(10, 20));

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
fn the_whole_project_gives_sam_rivera_twelve_open_tasks_and_one_summary_nobody_shares() {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "whole-project=WHOLE").unwrap();

    fake.with_world(|world| {
        let of = |clauses: &str| {
            count(
                world,
                &format!("project = WHOLE AND issuetype in (Bug, Story, Task) AND {clauses}"),
            )
        };
        let sam = format!("assignee in (\"{}\")", jira_api::local_jira::SAM_ID);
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

const OPEN: &str =
    "project = LARGE AND statusCategory != Done ORDER BY priority DESC, updated DESC";

async fn open_page(fake: &FakeJira, token: Option<&str>) -> Result<SearchPage, JiraError> {
    fake.search_jql(OPEN, &ROW_FIELDS, jira_api::PAGE_SIZE, token)
        .await
}

async fn token_of_page_twelve(fake: &FakeJira) -> String {
    let mut token = None;
    for _ in 1..12 {
        token = open_page(fake, token.as_deref())
            .await
            .unwrap()
            .next_page_token;
    }
    token.unwrap()
}

#[tokio::test]
async fn an_open_page_fails_once_for_each_token_and_a_new_chain_fails_its_own_page_again() {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "large-project=LARGE:1500:1600").unwrap();
    scenario::apply(&fake, "open-page-fail=LARGE:12").unwrap();

    let first_token = token_of_page_twelve(&fake).await;
    let refused = open_page(&fake, Some(&first_token)).await.unwrap_err();
    let again = open_page(&fake, Some(&first_token)).await.unwrap();
    let second_token = token_of_page_twelve(&fake).await;
    let refused_again = open_page(&fake, Some(&second_token)).await.unwrap_err();

    assert_eq!(refused, failed(500, "The page could not be read."));
    assert_eq!(again.issues.len(), 100);
    assert_ne!(first_token, second_token);
    assert_eq!(refused_again, failed(500, "The page could not be read."));
}

#[tokio::test]
async fn a_chosen_page_signs_out_waits_or_reads_as_nothing_once_and_then_answers() {
    let mut read = Vec::new();
    for kind in ["signed-out", "limited", "unreadable"] {
        let fake = small_large();
        scenario::apply(&fake, &format!("open-page-{kind}=LARGE:2")).unwrap();
        let first = open_page(&fake, None).await.unwrap();
        let token = first.next_page_token;
        let refused = open_page(&fake, token.as_deref()).await.unwrap_err();
        let after = open_page(&fake, token.as_deref()).await.unwrap();
        assert_eq!(after.issues.len(), 100, "{kind}");
        read.push((
            refused.status_code(),
            matches!(refused, JiraError::Decode(_)),
        ));
    }

    assert_eq!(
        read,
        [(Some(401), false), (Some(429), false), (None, true),]
    );
}

#[tokio::test]
async fn an_empty_page_hands_a_token_to_the_rows_it_held_back_and_the_next_fault_meets_that_token()
{
    let fake = small_large();
    scenario::apply(&fake, "open-page-empty=LARGE:1").unwrap();
    let plain = open_page(&small_large(), None).await.unwrap();
    let empty = open_page(&fake, None).await.unwrap();
    let rows = open_page(&fake, empty.next_page_token.as_deref())
        .await
        .unwrap();
    let keys = |page: &SearchPage| {
        page.issues
            .iter()
            .map(|i| i.key.clone())
            .collect::<Vec<_>>()
    };

    let failing = small_large();
    scenario::apply(&failing, "open-page-empty=LARGE:1").unwrap();
    scenario::apply(&failing, "open-page-fail=LARGE:1").unwrap();
    let before = open_page(&failing, None).await.unwrap();
    let refused = open_page(&failing, before.next_page_token.as_deref())
        .await
        .unwrap_err();

    assert_eq!((empty.issues.len(), empty.is_last), (0, Some(false)));
    assert_eq!(keys(&rows), keys(&plain));
    assert_eq!(before.issues.len(), 0);
    assert_eq!(refused, failed(500, "The page could not be read."));
}

#[test]
fn a_first_delay_holds_the_first_search_of_its_project_and_no_other() {
    let fake = small_large();
    scenario::apply(&fake, "open-first-delay=LARGE:31000").unwrap();

    let waits = fake.with_world(|world| {
        let mut wait = |text: &str| {
            let searched = world.group_search(text, None).unwrap();
            world.group_delay(&searched)
        };
        [wait(&OPEN.replace("LARGE", "CASE")), wait(OPEN), wait(OPEN)]
    });

    assert_eq!(waits, [None, Some(31_000), None]);
}

#[tokio::test]
async fn a_page_fault_is_met_once_each_time_it_was_added() {
    let fault = ListFault::PageAnswers {
        group: FakeGroup::Open,
        project: "LARGE".to_owned(),
        page: 1,
        answer: PageAnswer::Failed,
    };
    let mut answers = Vec::new();
    for added in [1, 2] {
        let fake = small_large();
        for _ in 0..added {
            fake.list_fault(fault.clone());
        }
        let mut statuses = Vec::new();
        for _ in 0..3 {
            let answer = open_page(&fake, None).await;
            statuses.push(answer.err().and_then(|error| error.status_code()));
        }
        answers.push(statuses);
    }

    assert_eq!(answers[0], [Some(500), None, None]);
    assert_eq!(answers[1], [Some(500), Some(500), None]);
}

#[test]
fn an_emptied_type_answers_an_empty_last_page_and_leaves_the_unfiltered_list_whole() {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "large-project=CASE:3300:5400").unwrap();
    let story = fake.with_world(|world| world.type_id_of("CASE", "Story").unwrap());
    let open = format!(
        "project = CASE AND issuetype in ({story}) AND statusCategory != Done ORDER BY priority DESC, updated DESC"
    );
    let done = format!(
        "project = CASE AND issuetype in ({story}) AND statusCategory = Done AND updated >= -30d ORDER BY priority DESC, updated DESC"
    );
    let whole = "project = CASE AND statusCategory != Done ORDER BY priority DESC, updated DESC";
    let before = fake.with_world(|world| (keys(world, &open).len(), keys(world, &done).len()));

    scenario::apply(&fake, "empty-type=CASE:Story").unwrap();

    let (open_page, done_page, remaining) = fake.with_world(|world| {
        (
            world.search(&open, Some(100), &[], None).unwrap().body,
            world.search(&done, Some(100), &[], None).unwrap().body,
            keys(world, whole).len(),
        )
    });
    assert!(before.0 > 0 && before.1 > 0, "{before:?}");
    for page in [open_page, done_page] {
        assert_eq!(page["issues"], serde_json::json!([]));
        assert_eq!(page["isLast"], serde_json::json!(true));
    }
    assert!(remaining > 2000, "{remaining}");
}

#[test]
fn the_open_and_type_settings_refuse_a_bad_project_a_bad_type_and_no_argument_by_name() {
    let fake = FakeJira::mockup_world();
    let creatable = fake.with_world(|world| world.creatable_types("CASE", None, None));
    for (name, bad_project, bad_type) in [
        ("open-page-fail", "NOPE:12", "CASE:two"),
        ("open-page-empty", "NOPE:12", "CASE:0"),
        ("open-first-delay", "NOPE:12", "CASE:soon"),
        ("open-delay", "NOPE:100", "CASE:soon"),
        ("open-limited", "NOPE:5", "CASE:soon"),
        ("phantom-type", "NOPE:Spike", "CASE:Bug"),
        ("filter-failed", "NOPE:Bug", "CASE:Nonesuch"),
        ("filter-limited", "NOPE:Bug", "CASE:Nonesuch"),
        ("empty-type", "NOPE:Bug", "CASE:Nonesuch"),
    ] {
        for spec in [
            name.to_owned(),
            format!("{name}={bad_project}"),
            format!("{name}={bad_type}"),
        ] {
            let error = scenario::apply(&fake, &spec).unwrap_err();
            assert!(error.contains(name), "{spec}: {error}");
        }
    }
    assert_eq!(
        fake.with_world(|world| world.creatable_types("CASE", None, None)),
        creatable
    );
}
