#![allow(clippy::unwrap_used)]
#![cfg(feature = "fake")]

mod support;

use axum::http::StatusCode;
use jira_api::local_jira::http::router;
use jira_api::local_jira::{Call, FakeJira, Refusal};
use jira_api::scenario::{self, CAROL_ACCOUNT, CAROL_DONE, CAROL_OPEN, LARGE_MATCH};
use jira_api::world::{MANAGER_ID, PHANTOM_ACCOUNT, World};
use jira_api::{AssignableIn, JiraApi};
use serde_json::Value;
use support::{account_ids, count, get_as_manager, keys};

const OPEN: &str = "project = CASE AND statusCategory != Done";
const ORDER: &str = "ORDER BY priority DESC, updated DESC";
const TIMEOUT: &str = "Jira did not answer in time.";
const SITE: [&str; 2] = [
    "large-project=CASE:2300:4400",
    "assignable-people=CASE:120:40",
];

fn site() -> FakeJira {
    let fake = FakeJira::mockup_world();
    for spec in SITE {
        scenario::apply(&fake, spec).unwrap();
    }
    fake
}

fn people_site() -> FakeJira {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "large-project=CASE:250:300").unwrap();
    scenario::apply(&fake, "assignable-people=CASE:120:40").unwrap();
    fake
}

fn refusal_text(refusal: &Refusal) -> String {
    refusal.body["errorMessages"][0]
        .as_str()
        .unwrap()
        .to_owned()
}

fn search_error(world: &mut World, jql: &str) -> Refusal {
    world.search(jql, None, &[], None).unwrap_err()
}

fn phantom_message() -> String {
    format!("The value '{PHANTOM_ACCOUNT}' does not exist for the field 'assignee'.")
}

fn people_uri(project: &str, start: u32) -> String {
    format!("/rest/api/3/user/assignable/search?project={project}&maxResults=50&startAt={start}")
}

#[test]
fn a_key_no_issue_holds_is_refused_whatever_sits_beside_it() {
    let mut world = World::mockup();
    let held = keys(&mut world, "project = CASE")[0].clone();

    for jql in [
        "project = CASE AND key = CASE-99999".to_owned(),
        "project = CASE AND (key = CASE-99999 OR text ~ \"CASE\\\\-99999*\")".to_owned(),
    ] {
        let refusal = search_error(&mut world, &jql);
        assert_eq!(refusal.status, 400, "{jql}");
        assert_eq!(
            refusal_text(&refusal),
            "An issue with key 'CASE-99999' does not exist for field 'key'.",
            "{jql}"
        );
    }
    let found = keys(
        &mut world,
        &format!("project = CASE AND (key = {held} OR text ~ \"nothing\")"),
    );
    assert_eq!(found, [held]);
}

#[test]
fn text_matches_whole_words_and_a_begun_last_word() {
    let mut world = World::mockup();
    let bug = world.add_issue(
        "CASE",
        "Bug",
        "Export timeout on the claims report",
        "To Do",
        "Medium",
    );
    let exporter = keys(&mut world, "project = CASE AND text ~ \"exporter\"");
    assert_eq!(exporter.len(), 1, "the seed holding the word exporter");
    let exporter = exporter[0].clone();
    let asked = |world: &mut World, text: &str| {
        keys(world, &format!("project = CASE AND text ~ \"{text}\""))
    };

    assert_eq!(
        asked(&mut world, "export time*"),
        std::slice::from_ref(&bug)
    );
    assert_eq!(
        keys(
            &mut world,
            "project = CASE AND text ~ \"export\" AND text ~ \"time*\""
        ),
        std::slice::from_ref(&bug)
    );
    let mut both = asked(&mut world, "export*");
    both.sort();
    let mut expected = [bug.clone(), exporter];
    expected.sort();
    assert_eq!(both, expected);
    assert_eq!(asked(&mut world, "export"), std::slice::from_ref(&bug));
    assert_eq!(asked(&mut world, "EXPORT TIMEOUT"), [bug]);
    assert_eq!(asked(&mut world, "port*"), Vec::<String>::new());
}

#[test]
fn an_underscore_splits_a_word_and_a_backslash_star_is_a_whole_word() {
    let mut world = World::mockup();
    let key = world.add_issue("CASE", "Task", "Read intake_form fields", "To Do", "Low");

    let split = keys(
        &mut world,
        "project = CASE AND text ~ \"form intake fields\"",
    );
    let escaped = keys(&mut world, "project = CASE AND text ~ \"fields\\\\*\"");
    let begun = keys(&mut world, "project = CASE AND text ~ \"field*\"");

    assert_eq!(split, std::slice::from_ref(&key));
    assert_eq!(escaped, std::slice::from_ref(&key));
    assert_eq!(begun, [key]);
}

#[test]
fn quotes_operators_and_a_key_parse_as_jira_takes_them() {
    let mut world = World::mockup();
    let times = world.add_issue("CASE", "Task", "Export times for claims", "To Do", "Low");
    let bracket = world.add_issue("CASE", "Task", "A (bright) idea", "To Do", "Low");
    let named = world.add_issue(
        "CASE",
        "Task",
        "Follow-up to CASE-812: raise it",
        "To Do",
        "Low",
    );
    let held = world.add_issue("CASE", "Task", "Unrelated holder", "To Do", "Low");
    world.renumber(&held, "CASE-812");

    let quoted = keys(&mut world, r#"project = CASE AND text ~ "export \"times*""#);
    let operator = keys(&mut world, r#"project = CASE AND text ~ "a\\(b*""#);
    let by_key = keys(
        &mut world,
        r#"project = CASE AND (key = CASE-812 OR text ~ "CASE\\-812*")"#,
    );

    assert_eq!(quoted, [times]);
    assert_eq!(operator, [bracket]);
    let mut by_key = by_key;
    by_key.sort();
    let mut expected = [named, "CASE-812".to_owned()];
    expected.sort();
    assert_eq!(by_key, expected);
}

#[test]
fn a_group_that_mixes_key_and_assignee_is_still_refused() {
    let mut world = World::mockup();

    let refusal = search_error(
        &mut world,
        "project = CASE AND (key = CASE-1 OR assignee in (\"x\"))",
    );

    assert_eq!(refusal.status, 400);
    assert!(refusal_text(&refusal).contains("OR only between clauses of one field"));
}

#[test]
fn an_account_jira_never_held_is_refused_by_name() {
    let mut world = World::mockup();
    world.add_person("acc-idle", "Idle Person");
    let message = phantom_message();

    for jql in [
        "project = CASE AND assignee in (\"phantom-account\")".to_owned(),
        format!("project = CASE AND assignee in (\"phantom-account\", \"{MANAGER_ID}\")"),
        "project = CASE AND (assignee in (\"phantom-account\") OR assignee is EMPTY)".to_owned(),
    ] {
        let refusal = search_error(&mut world, &jql);
        assert_eq!(refusal.status, 400, "{jql}");
        assert_eq!(refusal_text(&refusal), message, "{jql}");
    }
    let idle = world
        .search(
            "project = CASE AND assignee in (\"acc-idle\")",
            None,
            &[],
            None,
        )
        .unwrap();
    assert_eq!(idle.body["issues"].as_array().unwrap().len(), 0);
    assert_eq!(idle.body["isLast"], Value::Bool(true));
}

#[test]
fn an_account_an_issue_holds_or_the_fake_names_is_known() {
    let mut world = World::mockup();

    for account in [
        MANAGER_ID,
        jira_api::world::RILEY_ID,
        jira_api::local_jira::SAM_ID,
    ] {
        let jql = format!("project = CASE AND assignee in (\"{account}\")");
        assert!(world.search(&jql, None, &[], None).is_ok(), "{account}");
    }
    let held = world.add_issue("CASE", "Task", "Held by a stranger", "To Do", "Low");
    world.issue_mut(&held).unwrap().assignee = Some("stranger-1".to_owned());
    assert_eq!(
        keys(
            &mut world,
            "project = CASE AND assignee in (\"stranger-1\")"
        ),
        [held]
    );
}

#[tokio::test]
async fn the_people_come_page_by_page_each_once() {
    let fake = people_site();
    let app = router(fake);
    let mut pages = Vec::new();

    for start in [0, 40, 80, 120, 121, 500] {
        let (status, body) = get_as_manager(&app, &people_uri("CASE", start)).await;
        assert_eq!(status, StatusCode::OK, "start {start}");
        pages.push(account_ids(&body));
    }

    let sizes: Vec<usize> = pages.iter().map(Vec::len).collect();
    assert_eq!(sizes, [40, 40, 40, 1, 0, 0]);
    let listed: Vec<String> = pages.concat();
    let mut once = listed.clone();
    once.sort();
    once.dedup();
    assert_eq!(once.len(), 121);
    assert_eq!(listed.first().map(String::as_str), Some(MANAGER_ID));
    assert_eq!(listed.last().map(String::as_str), Some(CAROL_ACCOUNT));
}

#[tokio::test]
async fn a_smaller_page_than_the_cap_is_honoured() {
    let app = router(people_site());

    let (_, body) = get_as_manager(
        &app,
        "/rest/api/3/user/assignable/search?project=CASE&maxResults=10&startAt=5",
    )
    .await;

    assert_eq!(account_ids(&body).len(), 10);
}

#[tokio::test]
async fn the_in_process_fake_logs_a_start_past_the_first_page() {
    let fake = people_site();

    let first = fake
        .assignable_people(AssignableIn::Project("CASE"), None, 0)
        .await
        .unwrap();
    let second = fake
        .assignable_people(AssignableIn::Project("CASE"), Some("member"), 40)
        .await
        .unwrap();
    let third = fake
        .assignable_people(AssignableIn::Project("CASE"), None, 80)
        .await
        .unwrap();

    assert_eq!((first.len(), second.len(), third.len()), (40, 40, 40));
    let logged: Vec<String> = fake
        .requests()
        .into_iter()
        .filter(|seen| seen.call == Call::AssignablePeople)
        .map(|seen| seen.detail)
        .collect();
    assert_eq!(logged, ["", "member startAt=40", "startAt=80"]);
}

#[test]
fn the_large_site_holds_what_the_book_reads() {
    let fake = site();
    fake.with_world(|world| {
        let export = keys(
            world,
            &format!("project = CASE AND text ~ \"export*\" {ORDER}"),
        );
        assert_eq!(export, ["CASE-2610", "CASE-812"]);
        let bug = world.issue("CASE-812").unwrap();
        assert_eq!(bug.summary, LARGE_MATCH);
        assert_eq!(bug.assignee.as_deref(), Some(MANAGER_ID));
        let story = world.issue("CASE-2610").unwrap();
        assert_eq!(
            (story.status.as_str(), story.priority.as_deref(), &story.assignee),
            ("To Do", Some("Highest"), &None)
        );
        assert_eq!(
            story.summary,
            "Follow-up to CASE-812: raise the export row limit"
        );

        let ordered = keys(world, &format!("{OPEN} {ORDER}"));
        let carol_open = keys(
            world,
            &format!("{OPEN} AND assignee in (\"{CAROL_ACCOUNT}\")"),
        );
        assert_eq!(carol_open.len(), 1);
        let at = ordered.iter().position(|key| *key == carol_open[0]).unwrap();
        assert!(at >= 1_000, "Carol's open issue is at {at}");
        assert_eq!(world.issue(&carol_open[0]).unwrap().summary, CAROL_OPEN);
        let carol_done = keys(
            world,
            &format!(
                "project = CASE AND statusCategory = Done AND updated >= -30d AND assignee in (\"{CAROL_ACCOUNT}\")"
            ),
        );
        assert_eq!(carol_done.len(), 1);
        assert_eq!(world.issue(&carol_done[0]).unwrap().summary, CAROL_DONE);

        let unassigned = count(world, &format!("{OPEN} AND assignee is EMPTY"));
        assert!(
            (2_001..=3_000).contains(&unassigned),
            "{unassigned} unassigned open issues"
        );
        let open = count(world, OPEN);
        assert!((2_001..=3_000).contains(&open), "{open} open issues");

        let mut all: Vec<String> = world.issues.iter().map(|issue| issue.key.clone()).collect();
        let held = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), held, "a key is held twice");
        let last = world
            .issues
            .iter()
            .filter_map(|issue| issue.key.strip_prefix("CASE-")?.parse::<u32>().ok())
            .max()
            .unwrap();
        let next = world.add_issue("CASE", "Task", "Later", "To Do", "Low");
        let number: u32 = next.strip_prefix("CASE-").unwrap().parse().unwrap();
        assert!(number > last, "{next} follows {last}");
    });
}

#[test]
fn only_the_bug_and_the_follow_up_hold_the_word_export_on_the_large_site() {
    let fake = site();
    fake.with_world(|world| {
        let word = keys(world, "project = CASE AND text ~ \"export\"");
        let begun = keys(world, "project = CASE AND text ~ \"export*\"");

        assert_eq!(word.len(), 2);
        assert_eq!(begun.len(), 2);
        let unassigned = keys(
            world,
            "project = CASE AND assignee is EMPTY AND text ~ \"export\"",
        );
        assert_eq!(unassigned, ["CASE-2610"]);
        assert!(
            world
                .issues
                .iter()
                .filter(|issue| issue.project == "CASE")
                .all(|issue| issue.summary != "Remove the legacy exporter")
        );
    });
}

#[test]
fn the_people_setting_without_a_large_project_is_refused_by_name() {
    let fake = FakeJira::mockup_world();

    let error = scenario::apply(&fake, "assignable-people=CASE:120:40").unwrap_err();

    assert!(error.contains("large-project"), "{error}");
    assert!(!fake.with_world(|world| world.people.contains_key(CAROL_ACCOUNT)));
}

#[test]
fn a_people_setting_names_what_it_needs() {
    let fake = people_site();

    for spec in [
        "assignable-people=CASE:120",
        "assignable-people=NOPE:1:1",
        "phantom-person=CASE",
        "people-page-fail=CASE:x",
    ] {
        assert!(scenario::apply(&fake, spec).is_err(), "{spec}");
    }
}

#[tokio::test]
async fn the_second_page_of_the_people_fails_once_for_each_sign_in() {
    let fake = people_site();
    scenario::apply(&fake, "people-page-fail=CASE:2").unwrap();
    let app = router(fake);
    let pages = |starts: &'static [u32]| {
        let app = app.clone();
        async move {
            let mut answers = Vec::new();
            for start in starts {
                let (status, body) = get_as_manager(&app, &people_uri("CASE", *start)).await;
                answers.push((status, body));
            }
            answers
        }
    };

    let unsigned = pages(&[40]).await;
    get_as_manager(&app, "/rest/api/3/myself").await;
    let first = pages(&[0, 40, 40, 80, 120]).await;
    get_as_manager(&app, "/rest/api/3/myself").await;
    let inside = pages(&[79]).await;
    get_as_manager(&app, "/rest/api/3/myself").await;
    let after = pages(&[80, 40]).await;

    assert_eq!(unsigned[0].0, StatusCode::OK);
    let statuses: Vec<StatusCode> = first.iter().map(|(status, _)| *status).collect();
    assert_eq!(
        statuses,
        [
            StatusCode::OK,
            StatusCode::SERVICE_UNAVAILABLE,
            StatusCode::OK,
            StatusCode::OK,
            StatusCode::OK
        ]
    );
    assert_eq!(first[1].1["errorMessages"][0], TIMEOUT);
    assert_eq!(account_ids(&first[2].1).len(), 40);
    assert_eq!(inside[0].0, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(after[0].0, StatusCode::OK);
    assert_eq!(after[1].0, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn the_first_page_never_arms_a_failure_of_the_second() {
    let fake = people_site();
    scenario::apply(&fake, "people-page-fail=CASE:2").unwrap();
    let app = router(fake);

    get_as_manager(&app, "/rest/api/3/myself").await;
    let (status, _) = get_as_manager(&app, &people_uri("CASE", 0)).await;
    let (project, _) = get_as_manager(&app, &people_uri("OPS", 40)).await;

    assert_eq!((status, project), (StatusCode::OK, StatusCode::OK));
}

#[tokio::test]
async fn a_phantom_person_is_listed_before_carol_and_refused_in_a_search() {
    let fake = people_site();
    scenario::apply(&fake, "phantom-person=CASE:Dev Null").unwrap();
    let app = router(fake.clone());
    let mut listed = Vec::new();
    for start in [0, 40, 80, 120] {
        let (_, body) = get_as_manager(&app, &people_uri("CASE", start)).await;
        listed.extend(body.as_array().unwrap().clone());
    }

    let ids: Vec<&str> = listed
        .iter()
        .map(|person| person["accountId"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 122);
    assert_eq!(ids[ids.len() - 1], CAROL_ACCOUNT);
    assert_eq!(ids[ids.len() - 2], PHANTOM_ACCOUNT);
    let name = listed[listed.len() - 2]["displayName"].as_str().unwrap();
    assert_eq!(name, "Dev Null");
    let refusal = fake.with_world(|world| {
        search_error(
            world,
            &format!("project = CASE AND assignee in (\"{PHANTOM_ACCOUNT}\")"),
        )
    });
    assert_eq!(refusal.status, 400);
    assert_eq!(refusal_text(&refusal), phantom_message());
}

#[test]
fn a_phantom_person_in_a_project_with_no_list_is_one_of_the_people_held() {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "phantom-person=OPS:Dev Null").unwrap();

    let listed = fake.with_world(|world| world.assignable_people("OPS", None).unwrap().body);

    let ids = account_ids(&listed);
    assert!(ids.contains(&PHANTOM_ACCOUNT.to_owned()));
    assert!(ids.contains(&MANAGER_ID.to_owned()));
    assert_ne!(ids.last().map(String::as_str), Some(PHANTOM_ACCOUNT));
}

#[tokio::test]
async fn the_other_people_lists_are_as_they_were() {
    let fake = people_site();
    let app = router(fake.clone());
    let held: Vec<String> = fake.with_world(|world| world.people.keys().cloned().collect());

    let (_, by_project) = get_as_manager(
        &app,
        "/rest/api/3/user/assignable/search?project=OPS&maxResults=500",
    )
    .await;
    let (_, by_issue) = get_as_manager(
        &app,
        "/rest/api/3/user/assignable/search?issueKey=OPS-1&maxResults=500",
    )
    .await;
    let (_, typed) = get_as_manager(
        &app,
        "/rest/api/3/user/assignable/search?project=OPS&query=ruiz",
    )
    .await;
    let (_, search) = get_as_manager(&app, "/rest/api/3/user/search?query=carol").await;

    assert_eq!(account_ids(&by_project), held);
    assert_eq!(account_ids(&by_issue), held);
    assert_eq!(account_ids(&typed), [MANAGER_ID]);
    assert_eq!(account_ids(&search), [CAROL_ACCOUNT]);
}

#[test]
fn a_renumbered_issue_swaps_keys_with_the_holder_and_the_counter_never_falls() {
    let mut world = World::mockup();
    let moved = world.add_issue("CASE", "Task", "Mover", "To Do", "Low");
    let moved_id = world.issue(&moved).unwrap().id;
    let holder_id = world.issue("CASE-3").unwrap().id;

    world.renumber(&moved, "CASE-3");

    assert_eq!(world.issue("CASE-3").unwrap().id, moved_id);
    assert_eq!(world.issue(&moved).unwrap().id, holder_id);
    world.renumber("CASE-3", "CASE-500");
    assert!(world.issue("CASE-500").is_some());
    assert_eq!(
        world.add_issue("CASE", "Task", "Next", "To Do", "Low"),
        "CASE-501"
    );
    world.renumber("CASE-501", "CASE-7");
    assert_eq!(
        world.add_issue("CASE", "Task", "After", "To Do", "Low"),
        "CASE-502"
    );
}

#[test]
fn a_type_emptied_before_the_people_stays_empty() {
    let fake = FakeJira::mockup_world();
    for spec in [
        "large-project=CASE:2300:4400",
        "empty-type=CASE:Story",
        "assignable-people=CASE:120:40",
    ] {
        scenario::apply(&fake, spec).unwrap();
    }

    let stories = fake.with_world(|world| {
        world
            .issues
            .iter()
            .filter(|issue| issue.project == "CASE" && issue.issue_type == "Story")
            .count()
    });

    assert_eq!(stories, 0);
}

#[tokio::test]
async fn a_project_with_no_list_of_its_own_pages_the_one_person_it_holds() {
    let fake = FakeJira::mockup_world();
    let app = router(fake.clone());
    let uri = |start: u32, max: u32| {
        format!("/rest/api/3/user/assignable/search?project=CASE&maxResults={max}&startAt={start}")
    };

    let (_, first) = get_as_manager(&app, &uri(0, 50)).await;
    let (_, one) = get_as_manager(&app, &uri(0, 1)).await;
    let (_, next) = get_as_manager(&app, &uri(1, 1)).await;
    let (_, past) = get_as_manager(&app, &uri(50, 50)).await;

    assert_eq!(account_ids(&first), [MANAGER_ID]);
    assert_eq!(account_ids(&one), [MANAGER_ID]);
    assert_eq!(account_ids(&next).len(), 0);
    assert_eq!(account_ids(&past).len(), 0);
}
