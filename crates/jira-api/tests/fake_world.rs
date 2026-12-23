#![allow(clippy::unwrap_used)]
#![cfg(feature = "fake")]

mod support;

use std::time::Duration;

use jira_api::local_jira::{
    BacklogFault, BoardDef, Call, FakeJira, PageAsk, ScreenKind, descriptions, status_400,
};
use jira_api::scenario;
use jira_api::scenario::parent_of;
use jira_api::world::{SprintDef, World, plain_document};
use jira_api::{
    BacklogSearch, BoardIssueQuery, CardList, EPIC_ROW_FIELDS, IssueEdit, IssueQuery, JiraApi,
    JiraError, ListScope, PortScope, ROW_FIELDS, SectionList, SectionQuery, SprintStates,
};
use serde_json::{Value, json};

fn body(outcome: Result<jira_api::local_jira::Answer, jira_api::local_jira::Refusal>) -> Value {
    outcome.unwrap().body
}

fn keys(page: &Value) -> Vec<String> {
    page["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["key"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn projects_come_sorted_by_name_without_case() {
    let world = World::mockup();
    let page = body(world.search_projects(None, None, Some("name")));
    let names: Vec<&str> = page["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "Case Platform",
            "Case Portal",
            "Operations",
            "Squad Delivery"
        ]
    );
    assert_eq!(page["values"][1]["simplified"], json!(true));
    assert_eq!(page["isLast"], json!(true));
}

#[test]
fn projects_page_by_start_at() {
    let fake = FakeJira::mockup_world();
    scenario::with_projects(&fake, 150);
    let (first, second) = fake.with_world(|w| {
        (
            body(w.search_projects(Some(0), Some(100), Some("name"))),
            body(w.search_projects(Some(100), Some(100), Some("name"))),
        )
    });
    assert_eq!(first["values"].as_array().unwrap().len(), 100);
    assert_eq!(first["isLast"], json!(false));
    assert_eq!(second["values"].as_array().unwrap().len(), 50);
    assert_eq!(second["isLast"], json!(true));
    let lowered: Vec<String> = first["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap().to_lowercase())
        .collect();
    let mut sorted = lowered.clone();
    sorted.sort();
    assert_eq!(lowered, sorted);
}

#[test]
fn unknown_project_has_no_creatable_types() {
    let world = World::mockup();
    let refusal = world.creatable_types("NOPE", None, None).unwrap_err();
    assert_eq!(refusal.status, 404);
    assert_eq!(
        refusal.messages(),
        ["No project could be found with key 'NOPE'."]
    );
    let types = body(world.creatable_types("CASE", None, None));
    assert_eq!(
        support::type_names(&types),
        ["Bug", "Story", "Task", "Epic"]
    );
    assert_eq!(types["issueTypes"][3]["hierarchyLevel"], json!(1));
}

fn type_id(world: &World, project: &str, name: &str) -> String {
    let types = body(world.creatable_types(project, None, None));
    types["issueTypes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|kind| kind["name"] == json!(name))
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn screen_ids(page: &Value) -> Vec<String> {
    page["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(id_in)
        .collect()
}

fn id_in(field: &Value) -> String {
    field["fieldId"].as_str().unwrap().to_owned()
}

fn screen(world: &World, project: &str, name: &str) -> Vec<String> {
    let id = type_id(world, project, name);
    screen_ids(&body(world.create_fields(project, &id, None, Some(200))))
}

#[test]
fn the_create_screens_of_two_types_differ_and_a_second_read_answers_alike() {
    let world = World::mockup();
    let bug = screen(&world, "CASE", "Bug");
    let task = screen(&world, "CASE", "Task");
    let story = screen(&world, "CASE", "Story");
    assert_ne!(bug, task);
    assert_ne!(task, story);
    assert_eq!(bug[..4], ["summary", "issuetype", "project", "description"]);
    assert_eq!(bug, screen(&world, "CASE", "Bug"));
    assert_eq!(task, screen(&world, "CASE", "Task"));
}

#[test]
fn a_create_screen_read_in_windows_of_five_lists_every_field_once_in_order() {
    let world = World::mockup();
    let id = type_id(&world, "CASE", "Bug");
    let whole = screen(&world, "CASE", "Bug");
    let count = u32::try_from(whole.len()).unwrap();
    let mut joined = Vec::new();
    for start in (0..count).step_by(5) {
        let page = body(world.create_fields("CASE", &id, Some(start), Some(5)));
        assert_eq!(page["total"], json!(whole.len()));
        joined.extend(screen_ids(&page));
    }
    assert_eq!(joined, whole);
    let last = body(world.create_fields("CASE", &id, Some(count - 1), Some(5)));
    assert_eq!(screen_ids(&last), whole[whole.len() - 1..]);
    let past = body(world.create_fields("CASE", &id, Some(count), Some(5)));
    assert_eq!(screen_ids(&past), Vec::<String>::new());
    let single: Vec<String> = (0..3)
        .flat_map(|start| {
            screen_ids(&body(world.create_fields(
                "CASE",
                &id,
                Some(start),
                Some(1),
            )))
        })
        .collect();
    assert_eq!(single, whole[..3]);
}

#[test]
fn a_create_screen_page_of_201_is_refused() {
    let world = World::mockup();
    let id = type_id(&world, "CASE", "Task");
    let refusal = world
        .create_fields("CASE", &id, None, Some(201))
        .unwrap_err();
    assert_eq!(refusal.status, 400);
    assert_eq!(
        refusal.messages(),
        ["Parameter 'maxResults' must not exceed the limit '200'"]
    );
}

#[test]
fn open_search_orders_by_priority_then_newest() {
    let mut world = World::mockup();
    let page = body(world.search(
        "project = CASE AND issuetype in (Story, Task) AND statusCategory != Done ORDER BY priority DESC, updated DESC",
        Some(100),
        &["summary".to_owned(), "status".to_owned()],
        None,
    ));
    assert_eq!(
        keys(&page),
        ["CASE-2", "CASE-1", "CASE-7", "CASE-3", "CASE-4", "CASE-8"]
    );
    assert_eq!(page["isLast"], json!(true));
    assert!(page.get("nextPageToken").is_none());
}

#[test]
fn search_pages_by_token() {
    let fake = FakeJira::mockup_world();
    fake.with_world(|w| {
        for at in 1..=4 {
            let key = w.add_issue("CASE", "Task", &format!("Labelled {at}"), "To Do", "Medium");
            w.issue_mut(&key).unwrap().labels = vec!["j4m-first".to_owned()];
        }
    });
    let jql = "project = CASE AND labels = j4m-first AND statusCategory != Done";
    let first = fake.with_world(|w| body(w.search(jql, Some(2), &["summary".to_owned()], None)));
    assert_eq!(keys(&first).len(), 2);
    assert_eq!(first["isLast"], json!(false));
    let token = first["nextPageToken"].as_str().unwrap().to_owned();
    let second =
        fake.with_world(|w| body(w.search(jql, Some(2), &["summary".to_owned()], Some(&token))));
    assert_eq!(keys(&second).len(), 2);
    assert_eq!(second["isLast"], json!(true));
    let mut all = keys(&first);
    all.extend(keys(&second));
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 4);
}

#[test]
fn bad_searches_answer_400() {
    let mut world = World::mockup();
    let blank = world.search("  ", None, &[], None).unwrap_err();
    assert_eq!(blank.status, 400);
    assert_eq!(
        blank.messages(),
        [
            "Unbounded JQL queries are not allowed here. Please add a search restriction to your query."
        ]
    );
    let unknown = world
        .search("project = CASE AND colour = red", None, &[], None)
        .unwrap_err();
    assert_eq!(unknown.status, 400);
    assert_eq!(unknown.messages().len(), 1);
    let forged = world
        .search("project = CASE", None, &[], Some("forged"))
        .unwrap_err();
    assert_eq!(forged.status, 400);
    assert_eq!(
        forged.messages(),
        ["The provided next page token is invalid or expired."]
    );
}

#[test]
fn a_token_works_only_for_its_own_query() {
    let mut world = World::mockup();
    let first = body(world.search("project = CASE", Some(2), &[], None));
    let token = first["nextPageToken"].as_str().unwrap().to_owned();
    let other = world
        .search("project = OPS", Some(2), &[], Some(&token))
        .unwrap_err();
    assert_eq!(other.status, 400);
}

#[test]
fn transitions_skip_the_current_status_and_the_missing_pair() {
    let world = World::mockup();
    let from_review = body(world.transitions("CASE-4"));
    let names: Vec<&str> = from_review["transitions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["In Progress", "Done"]);
    let from_todo = body(world.transitions("CASE-1"));
    assert_eq!(from_todo["transitions"][0]["id"], json!("21"));
    assert_eq!(from_todo["transitions"][0]["hasScreen"], json!(false));
    assert_eq!(
        from_todo["transitions"][0]["to"]["name"],
        json!("In Progress")
    );
}

#[test]
fn running_a_transition_moves_the_issue_and_bumps_updated() {
    let mut world = World::mockup();
    let before = body(world.read_issue("CASE-1", Some("status,updated"), None));
    world.run_transition("CASE-1", "21").unwrap();
    let after = body(world.read_issue("CASE-1", Some("status,updated"), None));
    assert_eq!(after["fields"]["status"]["name"], json!("In Progress"));
    assert!(
        after["fields"]["updated"].as_str().unwrap()
            > before["fields"]["updated"].as_str().unwrap()
    );
    let refusal = world.run_transition("CASE-1", "21").unwrap_err();
    assert_eq!(refusal.status, 400);
    assert_eq!(
        refusal.messages(),
        ["Transition id '21' is not valid for this issue."]
    );
    let missing = world.run_transition("CASE-99", "21").unwrap_err();
    assert_eq!(missing.status, 404);
}

#[test]
fn the_missing_pair_is_not_valid() {
    let mut world = World::mockup();
    let refusal = world.run_transition("CASE-4", "0").unwrap_err();
    assert_eq!(
        refusal.messages(),
        ["Transition id '0' is not valid for this issue."]
    );
}

#[test]
fn a_transition_screen_refuses_with_resolution() {
    let fake = FakeJira::mockup_world();
    scenario::with_transition_screen(&fake);
    fake.with_world(|w| {
        let list = body(w.transitions("CASE-1"));
        assert_eq!(list["transitions"][2]["hasScreen"], json!(true));
        let refusal = w.run_transition("CASE-1", "41").unwrap_err();
        assert_eq!(refusal.status, 400);
        assert_eq!(
            refusal.body["errors"]["resolution"],
            json!("Resolution is required.")
        );
    });
}

#[test]
fn a_screen_kind_decides_what_the_offer_says_and_what_a_run_refuses() {
    for (kind, required, has_default, refuses) in [
        (ScreenKind::Required, true, false, true),
        (ScreenKind::RequiredPair, true, false, true),
        (ScreenKind::Optional, false, false, false),
        (ScreenKind::Defaulted, true, true, false),
    ] {
        let fake = FakeJira::mockup_world();
        fake.screen("Done", kind);
        fake.with_world(|w| {
            let list = body(w.transitions("CASE-1"));
            let done = list["transitions"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["to"]["name"] == json!("Done"))
                .unwrap()
                .clone();
            let field = &done["fields"]["resolution"];
            assert_eq!(done["hasScreen"], json!(true));
            assert_eq!(field["name"], json!("Resolution"));
            assert_eq!(field["required"], json!(required));
            assert_eq!(field["hasDefaultValue"], json!(has_default));
            let others = list["transitions"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|t| t["to"]["name"] != json!("Done"));
            for other in others {
                assert_eq!(other["hasScreen"], json!(false));
                assert!(
                    other["fields"]
                        .as_object()
                        .is_none_or(serde_json::Map::is_empty)
                );
            }
            let id = done["id"].as_str().unwrap().to_owned();
            assert_eq!(w.run_transition("CASE-1", &id).is_err(), refuses);
        });
    }
}

#[test]
fn reading_an_issue_returns_the_screen_and_the_book_fields() {
    let world = World::mockup();
    let read = body(world.read_issue("CASE-1", None, Some("names,schema")));
    let fields = read["fields"].as_object().unwrap();
    for name in [
        "summary",
        "status",
        "updated",
        "created",
        "reporter",
        "creator",
        "labels",
        "components",
    ] {
        assert!(fields.contains_key(name), "{name}");
    }
    assert_eq!(fields["description"]["type"], json!("doc"));
    assert!(fields["customfield_10000"].is_null());
    assert_eq!(read["names"]["customfield_10000"], json!("Sprint"));
    assert_eq!(read["schema"]["labels"]["items"], json!("string"));
    let missing = world.read_issue("CASE-99", None, None).unwrap_err();
    assert_eq!(
        missing.messages(),
        ["Issue does not exist or you do not have permission to see it."]
    );
}

#[test]
fn the_refusals_the_create_dialog_prevents_are_still_jiras_and_make_nothing() {
    let mut world = World::mockup();
    let refuse = |world: &mut World, project: &str, kind: &str, fields: serde_json::Value| {
        let mut all = json!({"project": {"key": project}, "issuetype": {"name": kind}});
        all.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        world.create_issue(&json!({ "fields": all })).unwrap_err()
    };
    let blanks = refuse(&mut world, "CASE", "Task", json!({"summary": "   "}));
    assert_eq!(
        blanks.body["errors"]["summary"],
        json!("You must specify a summary of the issue.")
    );
    let plain = refuse(
        &mut world,
        "CASE",
        "Task",
        json!({"summary": "x", "description": "Typed without a document"}),
    );
    assert_eq!(
        plain.body["errors"]["description"],
        json!("Operation value must be an Atlassian Document")
    );
    let service = refuse(&mut world, "OPS", "Bug", json!({"summary": "x"}));
    let errors = service.body["errors"].as_object().unwrap();
    assert!(
        errors
            .values()
            .any(|text| text == "Affected service is required.")
    );
}

#[test]
fn a_summary_past_255_characters_is_refused_under_summary_and_255_is_made() {
    let mut world = World::mockup();
    let create = |world: &mut World, count: usize| {
        world.create_issue(&json!({"fields": {"project": {"key": "CASE"}, "issuetype": {"name": "Task"}, "summary": "s".repeat(count)}}))
    };
    assert!(create(&mut world, 255).is_ok());
    for count in [256, 300] {
        let refused = create(&mut world, count).unwrap_err();
        assert_eq!(refused.status, 400);
        assert_eq!(
            refused.body["errors"]["summary"],
            json!("Summary must be less than 255 characters.")
        );
    }
}

fn kept(world: &World, key: &str) -> Value {
    body(world.read_issue(key, Some("summary,updated"), None))["fields"].clone()
}

#[test]
fn an_edit_keeps_a_summary_of_one_to_255_characters_as_sent() {
    let mut world = World::mockup();
    let titles = [
        "t".repeat(255),
        "\u{e9}".repeat(255),
        "x".to_owned(),
        "fix login".to_owned(),
        "Fix \"login\" & <sign-up>: caf\u{e9} \u{2713}".to_owned(),
    ];
    for title in titles {
        let answer = world
            .edit_issue("CASE-2", &json!({"fields": {"summary": title}}))
            .unwrap();
        assert_eq!(answer.status, 204);
        assert_eq!(kept(&world, "CASE-2")["summary"], json!(title));
    }
}

#[test]
fn an_edit_refuses_a_blank_or_too_long_summary_under_summary_and_changes_nothing() {
    let mut world = World::mockup();
    let before = kept(&world, "CASE-2");
    let cases = [
        ("t".repeat(256), "Summary must be less than 255 characters."),
        (String::new(), "You must specify a summary of the issue."),
        ("   ".to_owned(), "You must specify a summary of the issue."),
    ];
    for (title, message) in cases {
        let refused = world
            .edit_issue("CASE-2", &json!({"fields": {"summary": title}}))
            .unwrap_err();
        assert_eq!(refused.status, 400);
        assert_eq!(refused.body["errors"]["summary"], json!(message));
        assert_eq!(kept(&world, "CASE-2"), before);
    }
}

#[test]
fn an_issue_marked_without_summary_leaves_it_off_the_edit_screen_and_refuses_its_edit() {
    let mut world = World::mockup();
    world.screen_without_summary("CASE-3");
    let screen = body(world.read_issue("CASE-3", Some("*all"), Some("editmeta")));
    assert!(screen["editmeta"]["fields"]["summary"].is_null());
    assert!(screen["editmeta"]["fields"]["description"].is_object());
    let untouched = body(world.read_issue("CASE-2", Some("*all"), Some("editmeta")));
    assert!(untouched["editmeta"]["fields"]["summary"].is_object());

    let refused = world
        .edit_issue("CASE-3", &json!({"fields": {"summary": "New"}}))
        .unwrap_err();

    assert_eq!(
        refused.body["errors"]["summary"],
        json!("Field 'summary' cannot be set. It is not on the appropriate screen, or unknown.")
    );
}

#[tokio::test]
async fn the_edit_and_the_summary_read_are_recorded_apart_from_the_status_read() {
    let fake = FakeJira::mockup_world();
    let edit = jira_api::IssueEdit::summary("Recorded");

    fake.edit_issue("CASE-3", &edit).await.unwrap();
    let read = fake.read_summary("CASE-3").await.unwrap();
    fake.read_status("CASE-3").await.unwrap();

    assert_eq!(read.fields.summary.as_deref(), Some("Recorded"));
    let calls: Vec<(Call, String, String)> = fake
        .requests()
        .into_iter()
        .map(|seen| (seen.call, seen.target, seen.detail))
        .collect();
    assert_eq!(
        calls,
        [
            (
                Call::EditIssue,
                "CASE-3".to_owned(),
                r#"{"fields":{"summary":"Recorded"}}"#.to_owned()
            ),
            (Call::ReadSummary, "CASE-3".to_owned(), String::new()),
            (Call::ReadStatus, "CASE-3".to_owned(), String::new()),
        ]
    );
}

#[test]
fn create_checks_summary_then_screen_then_required() {
    let mut world = World::mockup();
    let blank = world
        .create_issue(&json!({"fields": {"project": {"key": "CASE"}, "issuetype": {"name": "Task"}, "summary": " "}}))
        .unwrap_err();
    assert_eq!(
        blank.body["errors"]["summary"],
        json!("You must specify a summary of the issue.")
    );
    let off = world
        .create_issue(&json!({"fields": {"project": {"key": "CASE1"}, "issuetype": {"name": "Task"}, "summary": "x", "priority": {"name": "High"}}}))
        .unwrap_err();
    assert_eq!(off.body["errorMessages"], json!([]));
    assert_eq!(
        off.body["errors"]["priority"],
        json!("Field 'priority' cannot be set. It is not on the appropriate screen, or unknown.")
    );
    let required = world
        .create_issue(&json!({"fields": {"project": {"key": "CASE"}, "issuetype": {"name": "Bug"}, "summary": "x"}}))
        .unwrap_err();
    assert_eq!(required.status, 400);
    assert_eq!(
        required.body["errors"]["customfield_10005"],
        json!("Severity is required.")
    );
    let created = world
        .create_issue(&json!({"fields": {"project": {"key": "CASE"}, "issuetype": {"name": "Task"}, "summary": "New thing", "labels": ["j4m-a"]}}))
        .unwrap();
    assert_eq!(created.status, 201);
    assert_eq!(created.body["key"], json!("CASE-9"));
    let read = body(world.read_issue("CASE-9", Some("priority,labels,status"), None));
    assert_eq!(read["fields"]["priority"]["name"], json!("Medium"));
    assert_eq!(read["fields"]["labels"], json!(["j4m-a"]));
    assert_eq!(read["fields"]["status"]["name"], json!("To Do"));
}

#[test]
fn edit_applies_fields_and_update_operations() {
    let (mut world, epic) = mockup_with_a_child_of_an_epic("CASE-1");
    let answer = world
        .edit_issue(
            "CASE-1",
            &json!({
                "fields": {"priority": {"id": "1"}, "summary": "Renamed"},
                "update": {"labels": [{"add": "j4m-x"}, {"add": "j4m-y"}], "parent": [{"set": {"none": true}}]},
            }),
        )
        .unwrap();
    assert_eq!(answer.status, 204);
    let read = body(world.read_issue(
        "CASE-1",
        Some("priority,labels,summary,parent,updated"),
        None,
    ));
    assert_eq!(read["fields"]["parent"]["key"], json!(epic));
    assert_eq!(read["fields"]["priority"]["name"], json!("Highest"));
    assert_eq!(read["fields"]["labels"], json!(["j4m-x", "j4m-y"]));
    assert_eq!(read["fields"]["summary"], json!("Renamed"));
    world
        .edit_issue(
            "CASE-1",
            &json!({"update": {"labels": [{"remove": "j4m-x"}]}}),
        )
        .unwrap();
    let again = body(world.read_issue("CASE-1", Some("labels"), None));
    assert_eq!(again["fields"]["labels"], json!(["j4m-y"]));
    let off = world
        .edit_issue("CASE-1", &json!({"fields": {"environment": "y"}}))
        .unwrap_err();
    assert_eq!(off.status, 400);
    let missing = world
        .edit_issue("CASE-99", &json!({"fields": {}}))
        .unwrap_err();
    assert_eq!(missing.status, 404);
    let bad = world.edit_issue("CASE-1", &json!([1])).unwrap_err();
    assert_eq!(
        bad.messages(),
        ["Invalid request payload. Refer to the REST API documentation and try again."]
    );
}

fn mockup_with_a_child_of_an_epic(child: &str) -> (World, String) {
    let mut world = World::mockup();
    let epic = world.add_issue("CASE", "Epic", "Case intake overhaul", "To Do", "Medium");
    let adopt = json!({"fields": {"parent": {"key": epic}}});
    world.edit_issue(child, &adopt).unwrap();
    (world, epic)
}

#[test]
fn a_parent_set_to_none_alone_is_answered_and_writes_nothing() {
    let (mut world, epic) = mockup_with_a_child_of_an_epic("CASE-1");
    let unset = json!({"update": {"parent": [{"set": {"none": true}}]}});
    for (key, parent) in [("CASE-1", json!(epic)), ("CASE-3", Value::Null)] {
        let before = body(world.read_issue(key, Some("parent,updated"), None));
        assert_eq!(before["fields"]["parent"]["key"], parent);

        assert_eq!(world.edit_issue(key, &unset).unwrap().status, 204);

        let after = body(world.read_issue(key, Some("parent,updated"), None));
        assert_eq!(after, before);
    }
}

#[test]
fn a_null_parent_field_clears_the_parent_and_writes_the_issue() {
    let (mut world, _) = mockup_with_a_child_of_an_epic("CASE-1");
    for key in ["CASE-1", "CASE-3"] {
        let before = body(world.read_issue(key, Some("updated"), None));

        let clear = json!({"fields": {"parent": null}});
        assert_eq!(world.edit_issue(key, &clear).unwrap().status, 204);

        let after = body(world.read_issue(key, Some("parent,updated"), None));
        assert_eq!(after["fields"]["parent"], Value::Null);
        assert!(after["fields"]["updated"].as_str() > before["fields"]["updated"].as_str());
    }
}

#[test]
fn the_removal_records_hold_an_epic_per_shape_in_both_styles() {
    let fake = FakeJira::mockup_world();

    let records = scenario::removal_records(&fake);

    for (project, kept) in [("CASE", &records.case), ("CASE1", &records.case1)] {
        let children = [
            kept.full_children.to_vec(),
            vec![kept.single_child.clone()],
            kept.pair_children.to_vec(),
        ];
        for (epic, children) in [&kept.full, &kept.single, &kept.pair]
            .into_iter()
            .zip(children)
        {
            for child in &children {
                assert!(child.starts_with(&format!("{project}-")), "{child}");
                assert_eq!(parent_of(&fake, child), Some(epic.clone()), "{child}");
                let read =
                    body(fake.with_world(|world| world.read_issue(child, Some("labels"), None)));
                assert_eq!(read["fields"]["labels"], json!(["j4m-remove"]), "{child}");
            }
        }
        let categories: Vec<Value> = kept
            .full_children
            .iter()
            .map(|child| {
                let read =
                    body(fake.with_world(|world| world.read_issue(child, Some("status"), None)));
                read["fields"]["status"]["statusCategory"]["key"].clone()
            })
            .collect();
        assert_eq!(
            categories,
            [
                json!("new"),
                json!("indeterminate"),
                json!("done"),
                json!("mystery"),
                Value::Null,
            ],
            "{project}"
        );
    }
}

#[tokio::test]
async fn an_ignored_edit_is_answered_and_keeps_the_parent_once() {
    let fake = FakeJira::mockup_world();
    let records = scenario::removal_records(&fake);
    let child = records.case.single_child.clone();
    let other = records.case.pair_children[0].clone();
    fake.ignore_next_on(Call::EditIssue, &child);

    fake.edit_issue(&other, &IssueEdit::clear_parent())
        .await
        .unwrap();
    fake.edit_issue(&child, &IssueEdit::clear_parent())
        .await
        .unwrap();

    assert_eq!(parent_of(&fake, &other), None);
    assert_eq!(parent_of(&fake, &child), Some(records.case.single.clone()));
    assert_eq!(fake.requests().len(), 2);
    fake.edit_issue(&child, &IssueEdit::clear_parent())
        .await
        .unwrap();
    assert_eq!(parent_of(&fake, &child), None);
}

#[test]
fn updated_advances_on_every_write() {
    let mut world = World::mockup();
    let mut last = String::new();
    for at in 0..3 {
        world
            .edit_issue(
                "CASE-3",
                &json!({"fields": {"summary": format!("Round {at}")}}),
            )
            .unwrap();
        let read = body(world.read_issue("CASE-3", Some("updated"), None));
        let stamp = read["fields"]["updated"].as_str().unwrap().to_owned();
        assert!(stamp > last);
        last = stamp;
    }
}

#[test]
fn boards_and_sprints_follow_the_book() {
    let world = World::mockup();
    let boards = body(world.boards(Some("CASE"), None, None));
    assert_eq!(boards["values"][0]["name"], json!("CASE board"));
    assert_eq!(boards["values"][0]["type"], json!("scrum"));
    let config = body(world.board_configuration("1"));
    assert_eq!(
        config["columnConfig"]["columns"].as_array().unwrap().len(),
        4
    );
    let sprints = body(world.board_sprints("1", Some("active,future"), None, None));
    assert_eq!(sprints["values"].as_array().unwrap().len(), 3);
    assert_eq!(
        world
            .board_sprints("2", None, None, None)
            .unwrap_err()
            .status,
        400
    );
    assert_eq!(world.board_configuration("9").unwrap_err().status, 404);
}

#[test]
fn scenarios_reshape_the_world() {
    let fake = FakeJira::mockup_world();
    scenario::with_open_issues(&fake, "CASE", 101);
    let first = fake.with_world(|w| {
        body(w.search(
            "project = CASE AND statusCategory != Done",
            Some(100),
            &["summary".to_owned()],
            None,
        ))
    });
    assert_eq!(keys(&first).len(), 100);
    assert_eq!(first["isLast"], json!(false));

    scenario::with_project_without_open_issues(&fake);
    let none = fake.with_world(|w| {
        body(w.search("project = CASE AND statusCategory != Done", None, &[], None))
    });
    assert_eq!(keys(&none), Vec::<String>::new());

    scenario::with_duplicate_transitions(&fake, "CASE-7");
    scenario::with_no_transitions(&fake, "CASE-8");
    fake.with_world(|w| {
        w.add_issue("CASE", "Task", "a", "To Do", "Low");
    });
    scenario::browses_nothing(&fake);
    let page = fake.with_world(|w| body(w.search_projects(None, None, None)));
    assert_eq!(
        page["values"].as_array().unwrap().as_slice(),
        Vec::<Value>::new()
    );
}

fn creatable(fake: &FakeJira, project: &str) -> Vec<Value> {
    let page = fake.with_world(|w| body(w.creatable_types(project, None, None)));
    page["issueTypes"].as_array().unwrap().clone()
}

fn first_key_of_type(fake: &FakeJira, type_name: &str) -> String {
    fake.with_world(|w| {
        w.issues
            .iter()
            .find(|i| i.issue_type == type_name)
            .unwrap()
            .key
            .clone()
    })
}

#[test]
fn a_subtask_type_is_offered_at_level_minus_one() {
    let fake = FakeJira::mockup_world();
    scenario::with_subtask(&fake, "CASE");
    let types = creatable(&fake, "CASE");
    let sub = types.iter().find(|t| t["name"] == "Sub-task").unwrap();
    assert_eq!(sub["hierarchyLevel"], json!(-1));
    assert_eq!(sub["subtask"], json!(true));
    assert_ne!(sub["id"], json!(""));
    let epic = types.iter().find(|t| t["name"] == "Epic").unwrap();
    assert_eq!(epic["subtask"], json!(false));
    let ids: Vec<String> = ["CASE", "CASE1", "OPS"]
        .iter()
        .flat_map(|key| creatable(&fake, key))
        .map(|t| t["id"].as_str().unwrap().to_owned())
        .collect();
    let mut unique = ids.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), ids.len());
}

#[test]
fn the_mockup_world_offers_no_subtask_type() {
    let fake = FakeJira::mockup_world();
    let names: Vec<String> = creatable(&fake, "CASE")
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names, ["Bug", "Story", "Task", "Epic"]);
}

#[test]
fn a_subtask_never_matches_the_standard_type_search() {
    let fake = FakeJira::mockup_world();
    scenario::with_subtask(&fake, "CASE");
    let standard: Vec<String> = creatable(&fake, "CASE")
        .iter()
        .filter(|t| t["hierarchyLevel"] == json!(0))
        .map(|t| t["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(standard.len(), 3);
    let sub_key = first_key_of_type(&fake, "Sub-task");
    let jql = format!(
        "project = CASE AND issuetype in ({}) AND statusCategory != Done",
        standard.join(", ")
    );
    let page = fake.with_world(|w| body(w.search(&jql, Some(100), &["summary".to_owned()], None)));
    assert!(!keys(&page).contains(&sub_key));
    assert_eq!(keys(&page).len(), 7);
    let issue = fake.with_world(|w| body(w.read_issue(&sub_key, Some("issuetype,parent"), None)));
    assert_eq!(issue["fields"]["issuetype"]["subtask"], json!(true));
    assert_eq!(issue["fields"]["issuetype"]["hierarchyLevel"], json!(-1));
    assert!(issue["fields"]["parent"]["key"].is_string());
}

#[test]
fn the_subtask_screen_is_listed_like_the_other_types() {
    let fake = FakeJira::mockup_world();
    scenario::with_subtask(&fake, "CASE");
    let types = creatable(&fake, "CASE");
    let id = types.iter().find(|t| t["name"] == "Sub-task").unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let fields = fake.with_world(|w| body(w.create_fields("CASE", &id, None, None)));
    let names: Vec<&str> = fields["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["fieldId"].as_str().unwrap())
        .collect();
    assert_eq!(&names[..3], ["summary", "issuetype", "project"]);
    assert!(names.contains(&"parent"));
}

#[test]
fn a_scenario_spec_reshapes_the_world() {
    let fake = FakeJira::mockup_world();
    for spec in [
        "open-issues=150",
        "subtask=CASE",
        "epic=CASE",
        "done-issue=CASE",
        "rich-description=CASE-1",
        "no-description=CASE-2",
        "duplicate-transitions=CASE-3",
        "no-transitions=CASE-4",
        "project-without-open-issues=OPS",
        "transition-screen",
    ] {
        scenario::apply(&fake, spec).unwrap();
    }
    let (open, ops, standard, epic, done) = fake.with_world(|w| {
        let fields = ["summary".to_owned()];
        (
            body(w.search(
                "project = CASE AND issuetype in (Story, Task) AND statusCategory != Done",
                Some(100),
                &fields,
                None,
            )),
            body(w.search("project = OPS AND statusCategory != Done", None, &[], None)),
            body(w.search(
                "project = CASE AND issuetype = Sub-task",
                None,
                &fields,
                None,
            )),
            body(w.search("project = CASE AND issuetype = Epic", None, &fields, None)),
            body(w.search(
                "project = CASE AND statusCategory = Done",
                None,
                &fields,
                None,
            )),
        )
    });
    assert_eq!(keys(&open).len(), 100);
    assert_eq!(open["isLast"], json!(false));
    assert_eq!(keys(&ops), Vec::<String>::new());
    assert_eq!(keys(&standard).len(), 1);
    assert_eq!(keys(&epic).len(), 1);
    assert_eq!(keys(&done).len(), 1);
    let (rich, none, dupes, empty, screen) = fake.with_world(|w| {
        (
            body(w.read_issue("CASE-1", Some("description"), None)),
            body(w.read_issue("CASE-2", Some("description"), None)),
            body(w.transitions("CASE-3")),
            body(w.transitions("CASE-4")),
            w.transition_screen.clone().map(|screen| screen.target),
        )
    });
    assert_eq!(rich["fields"]["description"], scenario::rich_document());
    assert!(none["fields"]["description"].is_null());
    assert_eq!(dupes["transitions"].as_array().unwrap().len(), 3);
    assert_eq!(
        empty["transitions"].as_array().unwrap().as_slice(),
        Vec::<Value>::new()
    );
    assert_eq!(screen.as_deref(), Some("Done"));
}

#[test]
fn project_and_account_scenarios_apply_by_name() {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "projects=120").unwrap();
    let page = fake.with_world(|w| body(w.search_projects(Some(0), Some(100), None)));
    assert_eq!(page["isLast"], json!(false));
    scenario::apply(&fake, "browses-nothing").unwrap();
    let page = fake.with_world(|w| body(w.search_projects(None, None, None)));
    assert_eq!(
        page["values"].as_array().unwrap().as_slice(),
        Vec::<Value>::new()
    );
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "transition-screen=Review").unwrap();
    assert_eq!(
        fake.with_world(|w| w.transition_screen.clone().map(|screen| screen.target))
            .as_deref(),
        Some("Review")
    );
}

#[test]
fn a_description_scenario_serves_the_book_document_it_names() {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "description-panel-table-image=CASE-3").unwrap();
    let read = fake.with_world(|w| body(w.read_issue("CASE-3", Some("description"), None)));
    let expected: Value = serde_json::from_str(include_str!(
        "../fixtures/jira/descriptions/panel_table_image.json"
    ))
    .unwrap();
    assert_eq!(read["fields"]["description"], expected);
}

#[test]
fn every_named_description_parses_and_has_a_scenario() {
    for name in descriptions::NAMES {
        let document = descriptions::document(name).unwrap();
        assert_eq!(document["type"], json!("doc"), "{name}");
        let fake = FakeJira::mockup_world();
        let spec = format!("description-{}=CASE-3", name.replace('_', "-"));
        scenario::apply(&fake, &spec).unwrap();
        let read = fake.with_world(|w| body(w.read_issue("CASE-3", Some("description"), None)));
        assert_eq!(read["fields"]["description"], document, "{name}");
    }
    assert!(descriptions::document("no_such_case").is_none());
}

#[test]
fn a_bad_scenario_spec_is_rejected_with_a_reason() {
    let fake = FakeJira::mockup_world();
    let cases = [
        ("nonsense", "unknown scenario"),
        ("open-issues", "needs"),
        ("open-issues=many", "number"),
        ("browses-nothing=1", "takes no"),
        ("subtask=NOPE", "project"),
        ("rich-description=CASE-999", "issue"),
        ("no-transitions=NOPE-1", "issue"),
        ("description-no-such-case=CASE-3", "unknown scenario"),
        ("description-mixed=CASE-999", "issue"),
        ("description-mixed", "needs"),
        ("move-limited", "needs"),
        ("move-fail=Sprint 99", "sprint or backlog"),
    ];
    for (spec, needle) in cases {
        let error = scenario::apply(&fake, spec).unwrap_err();
        assert!(error.contains(needle), "{spec}: {error}");
        assert!(
            error.contains(spec.split('=').next().unwrap()),
            "{spec}: {error}"
        );
    }
    assert_eq!(fake.with_world(|w| w.issues.len()), 10);
}

#[test]
fn the_rich_document_holds_every_named_node() {
    fn collect(value: &Value, types: &mut Vec<String>) {
        if let Some(kind) = value["type"].as_str() {
            types.push(kind.to_owned());
        }
        for child in value["content"].as_array().into_iter().flatten() {
            collect(child, types);
        }
        for mark in value["marks"].as_array().into_iter().flatten() {
            collect(mark, types);
        }
    }
    let mut types = Vec::new();
    collect(&scenario::rich_document(), &mut types);
    for node in [
        "paragraph",
        "heading",
        "bulletList",
        "orderedList",
        "listItem",
        "codeBlock",
        "hardBreak",
        "text",
        "strong",
        "em",
        "code",
        "strike",
        "link",
        "mention",
        "emoji",
        "inlineCard",
        "status",
        "date",
        "table",
        "panel",
        "blockquote",
        "mediaSingle",
        "rule",
    ] {
        assert!(types.iter().any(|t| t == node), "missing {node}");
    }
    let levels: Vec<i64> = scenario::rich_document()["content"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["type"] == "heading")
        .map(|n| n["attrs"]["level"].as_i64().unwrap())
        .collect();
    assert_eq!(levels, [1, 2, 3, 4, 5, 6]);
}

#[test]
fn duplicate_and_empty_transition_lists() {
    let fake = FakeJira::mockup_world();
    scenario::with_duplicate_transitions(&fake, "CASE-1");
    scenario::with_no_transitions(&fake, "CASE-3");
    let (dupes, empty) =
        fake.with_world(|w| (body(w.transitions("CASE-1")), body(w.transitions("CASE-3"))));
    let ids: Vec<&str> = dupes["transitions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["21", "31", "41"]);
    assert_eq!(
        empty["transitions"].as_array().unwrap().as_slice(),
        Vec::<Value>::new()
    );
}

#[test]
fn descriptions_can_be_set_and_cleared() {
    let fake = FakeJira::mockup_world();
    let doc = json!({"type": "doc", "version": 1, "content": []});
    scenario::with_rich_description(&fake, "CASE-2", doc.clone());
    scenario::with_no_description(&fake, "CASE-1");
    let (rich, none) = fake.with_world(|w| {
        (
            body(w.read_issue("CASE-2", Some("description"), None)),
            body(w.read_issue("CASE-1", Some("description"), None)),
        )
    });
    assert_eq!(rich["fields"]["description"], doc);
    assert!(none["fields"]["description"].is_null());
}

#[tokio::test]
async fn the_port_reads_the_world() {
    let fake = FakeJira::mockup_world();
    let me = fake.myself().await.unwrap();
    assert_eq!(me.display_name, "Ana Ruiz");
    let projects = fake.projects_page(0).await.unwrap();
    assert_eq!(projects.values.len(), 4);
    let types = fake.creatable_types("CASE").await.unwrap();
    assert_eq!(types.len(), 4);
    let ids: Vec<String> = types
        .iter()
        .filter(|t| t.name == "Story" || t.name == "Task")
        .map(|t| t.id.clone())
        .collect();
    let page = fake
        .search_page(&support::issues_query("CASE", &ids, ListScope::Open), None)
        .await
        .unwrap();
    assert_eq!(page.issues.len(), 3);
    assert_eq!(page.issues[0].key, "CASE-2");
    let detail = fake.read_issue("CASE-1").await.unwrap();
    assert!(detail.fields.description.is_some());
    let transitions = fake.transitions("CASE-1").await.unwrap();
    fake.run_transition("CASE-1", &transitions[0].id)
        .await
        .unwrap();
    let status = fake.read_status("CASE-1").await.unwrap();
    assert_eq!(status.fields.status.name, "In Progress");
}

#[tokio::test]
async fn refusals_record_and_apply_once() {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::Transitions, 500);
    let first = fake.transitions("CASE-1").await.unwrap_err();
    assert_eq!(first.status_code(), Some(500));
    assert!(fake.transitions("CASE-1").await.is_ok());
    fake.refuse_next_on(Call::RunTransition, "CASE-3", 400);
    let other = fake.run_transition("CASE-1", "21").await;
    assert!(other.is_ok());
    let refused = fake.run_transition("CASE-3", "21").await.unwrap_err();
    assert_eq!(refused.status_code(), Some(400));
    let recorded = fake.requests();
    assert_eq!(recorded.len(), 4);
    assert_eq!(recorded[0].call, Call::Transitions);
    assert_eq!(recorded[0].target, "CASE-1");
    assert_eq!(recorded[3].detail, "21");
}

#[tokio::test]
async fn a_scripted_failure_reaches_a_transition_and_leaves_the_issue_where_it_was() {
    let fake = FakeJira::mockup_world();
    let before = fake.read_status("CASE-1").await.unwrap();
    let offered = fake.transitions("CASE-1").await.unwrap();
    let refused = status_400(&[], &[("resolution", "Resolution is required.")]);
    fake.fail_next(Call::RunTransition, refused.clone());

    let first = fake.run_transition("CASE-1", &offered[0].id).await;

    assert_eq!(first.unwrap_err(), refused);
    assert_eq!(fake.read_status("CASE-1").await.unwrap(), before);
    assert!(fake.run_transition("CASE-1", &offered[0].id).await.is_ok());
}

#[tokio::test]
async fn fail_next_fails_one_call_with_the_given_error_then_answers() {
    let fake = FakeJira::mockup_world();
    fake.fail_next(Call::Myself, JiraError::NoSuchHost);
    fake.fail_next(Call::Myself, JiraError::Unreachable);

    assert_eq!(fake.myself().await.unwrap_err(), JiraError::NoSuchHost);
    assert_eq!(fake.myself().await.unwrap_err(), JiraError::Unreachable);
    assert!(fake.myself().await.is_ok());
    assert_eq!(fake.requests().len(), 3);
}

#[tokio::test]
async fn fail_next_waits_for_its_own_call() {
    let fake = FakeJira::mockup_world();
    fake.fail_next(Call::Transitions, JiraError::Unreachable);

    assert!(fake.myself().await.is_ok());
    assert_eq!(
        fake.transitions("CASE-1").await.unwrap_err(),
        JiraError::Unreachable
    );
}

#[tokio::test]
async fn revoke_answers_401_until_restore() {
    let fake = FakeJira::mockup_world();
    fake.revoke();
    let error = fake.myself().await.unwrap_err();
    assert_eq!(error, JiraError::status(401, Vec::new()));
    fake.restore();
    assert!(fake.myself().await.is_ok());
}

#[tokio::test]
async fn refuse_writes_applies_to_transitions_only_when_writing() {
    let fake = FakeJira::mockup_world();
    fake.refuse_writes(503);
    assert!(fake.transitions("CASE-1").await.is_ok());
    let error = fake.run_transition("CASE-1", "21").await.unwrap_err();
    assert_eq!(error.status_code(), Some(503));
    fake.accept_writes();
    assert!(fake.run_transition("CASE-1", "21").await.is_ok());
}

#[tokio::test]
async fn a_held_call_waits_for_release() {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::Transitions);
    let other = fake.clone();
    let mut task = tokio::spawn(async move { other.transitions("CASE-1").await });
    let waited = tokio::time::timeout(Duration::from_millis(50), &mut task).await;
    assert!(waited.is_err());
    held.release();
    let answer = tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap();
    assert!(answer.is_ok());
}

#[tokio::test]
async fn a_dropped_hold_never_answers() {
    let fake = FakeJira::mockup_world();
    let held = fake.hold_on(Call::Myself, "");
    drop(held);
    let other = fake.clone();
    let mut task = tokio::spawn(async move { other.myself().await });
    let waited = tokio::time::timeout(Duration::from_millis(100), &mut task).await;
    assert!(waited.is_err());
    task.abort();
}

#[tokio::test(start_paused = true)]
async fn delay_postpones_the_answer() {
    let fake = FakeJira::mockup_world();
    fake.delay(Duration::from_secs(10));
    let started = tokio::time::Instant::now();
    fake.myself().await.unwrap();
    assert!(started.elapsed() >= Duration::from_secs(10));
}

#[tokio::test(start_paused = true)]
async fn a_delay_over_thirty_seconds_never_answers() {
    let fake = FakeJira::mockup_world();
    fake.delay(Duration::from_secs(31));
    let waited = tokio::time::timeout(Duration::from_secs(3_600), fake.myself()).await;
    assert!(waited.is_err());
}

fn reviewing(fake: &FakeJira, project: &str) {
    fake.with_world(|world| {
        for issue in &mut world.issues {
            if issue.project == project && matches!(issue.status.as_str(), "To Do" | "Backlog") {
                "In Review".clone_into(&mut issue.status);
            }
        }
    });
}

fn open_query(fake: &FakeJira) -> IssueQuery {
    scenario::with_open_issues(fake, "CASE", 250);
    reviewing(fake, "CASE");
    let ids: Vec<String> = fake.with_world(|world| {
        body(world.creatable_types("CASE", None, None))["issueTypes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|kind| kind["id"].as_str().unwrap().to_owned())
            .collect()
    });
    support::issues_query("CASE", &ids, ListScope::Open)
}

#[tokio::test]
async fn search_page_pages_by_token_and_logs_each_token_it_was_given() {
    let fake = FakeJira::mockup_world();
    let query = open_query(&fake);

    let first = fake.search_page(&query, None).await.unwrap();
    let token = first.next_page_token.clone().unwrap();
    let second = fake.search_page(&query, Some(&token)).await.unwrap();
    let replay = fake.search_page(&query, Some(&token)).await.unwrap();

    assert_eq!(first.issues.len(), 100);
    assert!(first.continues());
    assert_eq!(second.issues, replay.issues);
    assert_ne!(first.issues[0].key, second.issues[0].key);
    let tokens: Vec<Option<String>> = fake.requests().into_iter().map(|r| r.token).collect();
    assert_eq!(tokens, [None, Some(token.clone()), Some(token)]);
}

#[tokio::test]
async fn answer_next_search_serves_the_scripted_pages_in_order_then_the_world() {
    let fake = FakeJira::mockup_world();
    let query = open_query(&fake);
    fake.answer_next_search(&["CASE-1", "CASE-2"], Some(false), Some("script-1"));
    fake.answer_next_search(&["CASE-2"], None, None);

    let first = fake.search_page(&query, None).await.unwrap();
    let second = fake.search_page(&query, Some("script-1")).await.unwrap();
    let third = fake.search_page(&query, None).await.unwrap();

    let keys_of = |page: &jira_api::SearchPage| -> Vec<String> {
        page.issues.iter().map(|row| row.key.clone()).collect()
    };
    assert_eq!(keys_of(&first), ["CASE-1", "CASE-2"]);
    assert_eq!(first.is_last, Some(false));
    assert_eq!(first.next_page_token.as_deref(), Some("script-1"));
    assert_eq!(keys_of(&second), ["CASE-2"]);
    assert!(!second.continues());
    assert_eq!(third.issues.len(), 100);
}

#[tokio::test]
async fn a_scripted_page_still_waits_on_failures_and_holds() {
    let fake = FakeJira::mockup_world();
    let query = open_query(&fake);
    fake.answer_next_search(&["CASE-1"], Some(true), None);
    fake.fail_next(Call::Search, JiraError::rate_limited(Some(3)));

    let refused = fake.search_page(&query, None).await.unwrap_err();
    let served = fake.search_page(&query, None).await.unwrap();

    assert_eq!(refused, JiraError::rate_limited(Some(3)));
    assert_eq!(served.issues[0].key, "CASE-1");
    assert_eq!(fake.requests().len(), 2);
}

#[tokio::test]
async fn a_refused_search_with_status_429_is_a_rate_limit_without_a_wait() {
    let fake = FakeJira::mockup_world();
    let query = open_query(&fake);
    fake.refuse_next(Call::Search, 429);

    let error = fake.search_page(&query, None).await.unwrap_err();

    assert_eq!(error, JiraError::rate_limited(None));
}

#[test]
fn the_statuses_read_matches_the_checked_in_fixture() {
    let mut world = World::mockup();
    let fixture: Value = serde_json::from_str(
        &std::fs::read_to_string(format!(
            "{}/fixtures/jira/configuration/project-statuses-categories.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap(),
    )
    .unwrap();

    assert_eq!(body(world.project_statuses("CASE")), fixture);
}

#[test]
fn the_statuses_read_has_one_entry_per_type_and_leaves_sub_tasks_out_until_enabled() {
    let mut world = World::mockup();
    let names = |world: &mut World| -> Vec<String> {
        body(world.project_statuses("CASE"))
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect()
    };

    assert_eq!(names(&mut world), ["Bug", "Story", "Task", "Epic"]);
    world.subtasks = true;
    assert_eq!(
        names(&mut world),
        ["Bug", "Story", "Task", "Epic", "Sub-task"]
    );
}

#[test]
fn the_statuses_read_of_an_unknown_project_is_a_404() {
    let refusal = World::mockup().project_statuses("NOPE").unwrap_err();

    assert_eq!(refusal.status, 404);
}

#[test]
fn an_added_status_is_listed_and_a_hidden_one_is_not_but_both_keep_their_issues() {
    let fake = FakeJira::mockup_world();
    scenario::with_wont_do(&fake, "CASE");
    scenario::with_unlisted_status(&fake, "CASE", "Blocked");

    fake.with_world(|world| {
        let listed = support::status_names(world, "CASE", 0);
        assert!(listed.contains(&("Won't do".to_owned(), "done".to_owned())));
        assert!(!listed.iter().any(|(name, _)| name == "Blocked"));
        let on_issues: Vec<_> = world.issues.iter().map(|i| i.status.as_str()).collect();
        assert!(on_issues.contains(&"Blocked"));
        assert!(on_issues.contains(&"Won't do"));
    });
}

#[tokio::test]
async fn a_hidden_status_still_counts_as_open_and_a_wont_do_as_done() {
    let fake = FakeJira::mockup_world();
    scenario::with_open_issues(&fake, "CASE", 1);
    scenario::with_unlisted_status(&fake, "CASE", "Blocked");
    scenario::with_wont_do(&fake, "CASE");
    let ids = fake.with_world(|world| {
        body(world.creatable_types("CASE", None, None))["issueTypes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|t| t["hierarchyLevel"] == 0)
            .map(|t| t["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    });
    let query = |scope| support::issues_query("CASE", &ids, scope);

    let open = fake
        .search_page(&query(ListScope::Open), None)
        .await
        .unwrap();
    let done = fake
        .search_page(&query(ListScope::DoneRecent), None)
        .await
        .unwrap();

    let statuses = |page: &jira_api::SearchPage| -> Vec<String> {
        page.issues
            .iter()
            .map(|i| i.fields.status.name.clone())
            .collect()
    };
    assert!(statuses(&open).contains(&"Blocked".to_owned()));
    assert_eq!(statuses(&done), ["Won't do"]);
}

#[tokio::test]
async fn a_priorityless_issue_sorts_after_every_prioritised_one() {
    let fake = FakeJira::mockup_world();
    scenario::with_open_issues(&fake, "CASE", 3);
    scenario::with_priorityless_issue(&fake, "CASE");
    reviewing(&fake, "CASE");
    let ids = fake.with_world(|world| {
        body(world.creatable_types("CASE", None, None))["issueTypes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|t| t["hierarchyLevel"] == 0)
            .map(|t| t["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    });

    let page = fake
        .search_page(&support::issues_query("CASE", &ids, ListScope::Open), None)
        .await
        .unwrap();

    let last = page.issues.last().unwrap();
    assert_eq!(last.fields.summary, "Triage the inbox");
    assert!(last.fields.priority.is_none());
    assert!(page.issues[..3].iter().all(|i| i.fields.priority.is_some()));
}

#[tokio::test]
async fn an_epic_search_returns_only_the_summary_and_status_fields() {
    let fake = FakeJira::mockup_world();
    scenario::with_epic(&fake, "CASE");
    let epic_id = fake.with_world(|world| {
        body(world.creatable_types("CASE", None, None))["issueTypes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["hierarchyLevel"] == 1)
            .map(|t| t["id"].as_str().unwrap().to_owned())
            .unwrap()
    });

    let page = fake
        .search_page(&IssueQuery::new("CASE", &[epic_id], PortScope::Epics), None)
        .await
        .unwrap();

    assert_eq!(page.issues.len(), 1);
    assert_eq!(page.issues[0].fields.summary, "Case intake overhaul");
    assert!(page.issues[0].fields.priority.is_none());
}

#[tokio::test]
async fn the_value_mix_seeds_two_people_with_one_name_epics_and_a_priorityless_issue() {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "value-mix=CASE").unwrap();
    reviewing(&fake, "CASE");
    let ids = fake.with_world(|world| {
        body(world.creatable_types("CASE", None, None))["issueTypes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|t| t["hierarchyLevel"] == 0)
            .map(|t| t["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    });

    let page = fake
        .search_page(&support::issues_query("CASE", &ids, ListScope::Open), None)
        .await
        .unwrap();

    let people: std::collections::BTreeSet<(String, String)> = page
        .issues
        .iter()
        .filter_map(|row| row.fields.assignee.as_ref())
        .map(|person| (person.account_id.clone(), person.display_name.clone()))
        .collect();
    assert!(people.contains(&("acc-dana-1".to_string(), "Dana Lee".to_string())));
    assert!(people.contains(&("acc-dana-2".to_string(), "Dana Lee".to_string())));
    assert!(people.contains(&("acc-omar".to_string(), "Omar Haddad".to_string())));
    assert!(page.issues.iter().any(|row| row.fields.priority.is_none()));
    assert!(page.issues.iter().any(|row| row.fields.assignee.is_none()));
    assert!(
        page.issues
            .iter()
            .any(|row| row.fields.labels.iter().any(|l| l == "a\"b\\c"))
    );
    let summaries: Vec<String> = page
        .issues
        .iter()
        .filter_map(|row| row.fields.parent.as_ref())
        .filter_map(|parent| parent.fields.as_ref())
        .map(|fields| fields.summary.clone())
        .collect();
    assert!(summaries.contains(&"Alpha launch".to_string()));
    assert!(summaries.contains(&String::new()));
}

fn creating(summary: &str) -> jira_api::NewIssue {
    jira_api::NewIssue {
        project_key: "CASE".to_owned(),
        type_id: String::new(),
        summary: summary.to_owned(),
        description: None,
        values: Vec::new(),
    }
}

async fn task_id(fake: &FakeJira, project: &str) -> String {
    fake.creatable_types(project)
        .await
        .unwrap()
        .into_iter()
        .find(|kind| kind.name == "Task")
        .unwrap()
        .id
}

#[tokio::test]
async fn the_port_reads_a_create_screen_in_order_and_the_first_board() {
    let fake = FakeJira::new(World::mockup());
    let id = task_id(&fake, "CASE").await;

    let fields = fake.create_fields("CASE", &id).await.unwrap();
    let boards = fake.project_boards("CASE1", 0).await.unwrap().values;

    assert_eq!(fields[0].field_id, "summary");
    assert!(fields.iter().any(|f| f.field_id == "description"));
    assert_eq!(boards[0].kind, "kanban");
    let case = fake.project_boards("CASE", 0).await.unwrap().values;
    assert_eq!(case[0].kind, "scrum");
    let calls: Vec<Call> = fake.requests().iter().map(|r| r.call).collect();
    assert!(calls.contains(&Call::CreateFields) && calls.contains(&Call::Boards));
}

#[tokio::test]
async fn the_port_creates_one_issue_in_the_first_status_and_logs_the_call() {
    let fake = FakeJira::new(World::mockup());
    let mut issue = creating("Fix login");
    issue.type_id = task_id(&fake, "CASE").await;

    let created = fake.create_issue(&issue).await.unwrap();

    let read = fake.read_issue(&created.key).await.unwrap();
    assert_eq!(read.fields.summary, "Fix login");
    assert_eq!(read.fields.status.name, "To Do");
    let logged = fake
        .requests()
        .into_iter()
        .filter(|r| r.call == Call::CreateIssue)
        .count();
    assert_eq!(logged, 1);
}

#[tokio::test]
async fn the_port_refuses_a_blank_summary_under_its_field_id_and_makes_nothing() {
    let fake = FakeJira::new(World::mockup());
    let mut issue = creating("   ");
    issue.type_id = task_id(&fake, "CASE").await;

    let error = fake.create_issue(&issue).await.unwrap_err();

    let JiraError::Status {
        code: 400, fields, ..
    } = error
    else {
        panic!("expected a 400");
    };
    assert_eq!(fields[0].id, "summary");
}

fn screen_fields(world: &World, project: &str, type_name: &str) -> Vec<Value> {
    let id = type_id(world, project, type_name);
    body(world.create_fields(project, &id, None, Some(200)))["fields"]
        .as_array()
        .unwrap()
        .clone()
}

fn field_named(world: &World, project: &str, type_name: &str, name: &str) -> Value {
    screen_fields(world, project, type_name)
        .into_iter()
        .find(|field| field["name"] == json!(name))
        .unwrap_or_else(|| panic!("{project} {type_name} has no {name}"))
}

fn id_of(world: &World, project: &str, type_name: &str, name: &str) -> String {
    id_in(&field_named(world, project, type_name, name))
}

const EXTRA_NAMES: [&str; 8] = [
    "Attachment",
    "Linked Issues",
    "Comment",
    "Restrict to",
    "Environment",
    "Team",
    "Flagged",
    "Rank",
];

fn with_extras(own: &[&str]) -> Vec<String> {
    own.iter()
        .copied()
        .chain(EXTRA_NAMES.into_iter().filter(|name| !own.contains(name)))
        .map(str::to_owned)
        .collect()
}

fn names_after(world: &World, project: &str, type_name: &str, name: &str) -> Vec<String> {
    let names: Vec<String> = screen_fields(world, project, type_name)
        .iter()
        .map(|field| field["name"].as_str().unwrap().to_owned())
        .collect();
    let at = names.iter().position(|n| n == name).unwrap();
    names[at + 1..].to_vec()
}

fn values_of(field: &Value) -> Vec<(String, String)> {
    field["allowedValues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let label = entry.get("value").or_else(|| entry.get("name")).unwrap();
            (
                entry["id"].as_str().unwrap().to_owned(),
                label.as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(id, label)| ((*id).to_owned(), (*label).to_owned()))
        .collect()
}

fn create(
    world: &mut World,
    project: &str,
    type_name: &str,
    summary: &str,
    fields: &[(&str, Value)],
) -> Result<Value, jira_api::local_jira::Refusal> {
    let mut sent = json!({
        "project": {"key": project},
        "issuetype": {"id": type_id(world, project, type_name)},
        "summary": summary,
    });
    for (name, value) in fields {
        let id = if matches!(
            *name,
            "duedate" | "priority" | "description" | "environment" | "parent"
        ) || name.starts_with("customfield_")
        {
            (*name).to_owned()
        } else {
            id_of(world, project, type_name, name)
        };
        sent[id] = value.clone();
    }
    world
        .create_issue(&json!({"fields": sent}))
        .map(|answer| answer.body)
}

fn created_key(
    world: &mut World,
    project: &str,
    type_name: &str,
    fields: &[(&str, Value)],
) -> String {
    let made = create(world, project, type_name, "A summary", fields).unwrap();
    made["key"].as_str().unwrap().to_owned()
}

fn read_fields(world: &World, key: &str) -> Value {
    body(world.read_issue(key, None, None))["fields"].clone()
}

fn document(heading: &str, items: &[&str]) -> Value {
    json!({
        "type": "doc",
        "version": 1,
        "content": [
            {"type": "heading", "attrs": {"level": 2}, "content": [{"type": "text", "text": heading}]},
            {"type": "bulletList", "content": items.iter().map(|item| json!({
                "type": "listItem",
                "content": [{"type": "paragraph", "content": [{"type": "text", "text": item}]}],
            })).collect::<Vec<_>>()},
        ],
    })
}

fn refused_with(
    world: &mut World,
    project: &str,
    type_name: &str,
    fields: &[(&str, Value)],
    field: &str,
    text: &str,
) {
    let before = world.issues.len();

    let refusal = create(world, project, type_name, "A summary", fields).unwrap_err();

    assert_eq!(refusal.status, 400);
    assert_eq!(refusal.messages(), Vec::<String>::new());
    assert_eq!(refusal.fields(), [(field.to_owned(), text.to_owned())]);
    assert_eq!(world.issues.len(), before);
}

#[test]
fn the_new_fields_follow_the_existing_ones_so_no_earlier_id_moves() {
    let world = World::mockup();

    assert_eq!(
        id_of(&world, "CASE", "Bug", "Severity"),
        "customfield_10005"
    );
    assert_eq!(
        id_of(&world, "CASE1", "Bug", "Browsers"),
        "customfield_10010"
    );
    let new_ids: Vec<String> = ["Regions", "Go-live", "Ticket ref", "Runbook"]
        .iter()
        .map(|name| id_of(&world, "CASE", "Task", name))
        .collect();
    assert_eq!(
        new_ids,
        [
            "customfield_10011",
            "customfield_10013",
            "customfield_10014",
            "customfield_10015"
        ]
    );
    assert_eq!(
        id_of(&world, "OPS", "Epic", "Escalation"),
        "customfield_10012"
    );
}

#[test]
fn each_new_field_carries_the_schema_of_its_kind() {
    let world = World::mockup();
    let cft = "com.atlassian.jira.plugin.system.customfieldtypes:";
    let table = [
        (
            "CASE",
            "Task",
            "Regions",
            "array",
            Some("option"),
            "multiselect",
        ),
        ("OPS", "Epic", "Escalation", "option", None, "radiobuttons"),
        ("CASE", "Task", "Go-live", "date", None, "datepicker"),
        ("CASE", "Task", "Ticket ref", "string", None, "textfield"),
        ("CASE", "Task", "Runbook", "string", None, "url"),
    ];
    for (project, type_name, name, ty, items, custom) in table {
        let field = field_named(&world, project, type_name, name);

        assert_eq!(field["schema"]["type"], json!(ty), "{name}");
        assert_eq!(
            field["schema"].get("items"),
            items.map(|i| json!(i)).as_ref()
        );
        assert_eq!(field["schema"]["custom"], json!(format!("{cft}{custom}")));
        assert_eq!(
            field["operations"],
            if name == "Regions" {
                json!(["add", "set", "remove"])
            } else {
                json!(["set"])
            }
        );
    }
}

#[test]
fn the_task_the_ops_story_and_the_ops_epic_screens_gain_their_fields_after_due_date() {
    let world = World::mockup();

    assert_eq!(
        names_after(&world, "CASE", "Task", "Due date"),
        with_extras(&["Regions", "Go-live", "Ticket ref", "Runbook"])
    );
    assert_eq!(
        names_after(&world, "OPS", "Story", "Due date"),
        with_extras(&["Escalation", "Regions"])
    );
    assert_eq!(
        names_after(&world, "OPS", "Epic", "Due date"),
        with_extras(&["Escalation"])
    );
    assert_eq!(
        names_after(&world, "CASE1", "Epic", "Due date"),
        with_extras(&[])
    );
    assert_eq!(
        names_after(&world, "OPS", "Task", "Due date"),
        with_extras(&[])
    );
    assert_eq!(
        names_after(&world, "CASE", "Epic", "Due date"),
        with_extras(&[])
    );
}

#[test]
fn the_ops_epic_requires_escalation_and_no_other_new_field_is_required() {
    let world = World::mockup();

    assert_eq!(
        field_named(&world, "OPS", "Epic", "Escalation")["required"],
        json!(true)
    );
    for (project, type_name, name) in [
        ("OPS", "Story", "Escalation"),
        ("OPS", "Story", "Regions"),
        ("CASE", "Task", "Regions"),
        ("CASE", "Task", "Go-live"),
        ("CASE", "Task", "Ticket ref"),
        ("CASE", "Task", "Runbook"),
    ] {
        assert_eq!(
            field_named(&world, project, type_name, name)["required"],
            json!(false),
            "{type_name} {name}"
        );
    }
}

#[test]
fn the_case_bug_screen_gains_only_affects_versions_and_the_portal_epic_has_no_priority() {
    let world = World::mockup();

    assert_eq!(screen(&world, "CASE", "Bug").len(), 25);
    assert_eq!(
        names_after(&world, "CASE", "Bug", "Fix versions")[0],
        "Affects versions"
    );
    assert_eq!(
        names_after(&world, "CASE1", "Epic", "Description"),
        with_extras(&["Reporter", "Assignee", "Labels", "Due date"])
    );
}

#[test]
fn regions_and_escalation_offer_their_values_in_the_books_order() {
    let world = World::mockup();

    assert_eq!(
        values_of(&field_named(&world, "CASE", "Task", "Regions")),
        pairs(&[
            ("10700", "EMEA"),
            ("10701", "APAC"),
            ("10702", "Americas"),
            ("10703", "Nordics")
        ])
    );
    assert_eq!(
        values_of(&field_named(&world, "OPS", "Story", "Escalation")),
        pairs(&[
            ("10800", "Routine"),
            ("10801", "Urgent"),
            ("10802", "Critical")
        ])
    );
    assert_eq!(
        values_of(&field_named(&world, "OPS", "Story", "Regions")),
        values_of(&field_named(&world, "CASE", "Task", "Regions"))
    );
}

#[test]
fn priority_starts_at_medium_on_case_and_ops_screens_and_at_nothing_on_the_portal() {
    let world = World::mockup();
    let medium = json!({"id": "3", "name": "Medium"});

    for (project, type_name) in [
        ("CASE", "Story"),
        ("CASE", "Bug"),
        ("CASE", "Task"),
        ("CASE", "Epic"),
        ("OPS", "Story"),
        ("OPS", "Bug"),
        ("OPS", "Epic"),
    ] {
        let priority = field_named(&world, project, type_name, "Priority");

        assert_eq!(
            priority["hasDefaultValue"],
            json!(true),
            "{project} {type_name}"
        );
        assert_eq!(priority["defaultValue"], medium, "{project} {type_name}");
    }
    for type_name in ["Story", "Bug", "Task", "Epic"] {
        assert!(
            screen_fields(&world, "CASE1", type_name)
                .iter()
                .all(|field| field["name"] != json!("Priority")),
            "CASE1 {type_name}"
        );
    }
}

#[test]
fn escalation_starts_at_routine_on_the_ops_story_and_at_nothing_on_the_ops_epic() {
    let world = World::mockup();

    let story = field_named(&world, "OPS", "Story", "Escalation");
    let epic = field_named(&world, "OPS", "Epic", "Escalation");

    assert_eq!(story["hasDefaultValue"], json!(true));
    assert_eq!(
        story["defaultValue"],
        json!({"id": "10800", "value": "Routine"})
    );
    assert_eq!(epic["hasDefaultValue"], json!(false));
    assert_eq!(epic.get("defaultValue"), None);
}

#[test]
fn no_field_but_priority_and_the_ops_story_escalation_has_a_default() {
    let world = World::mockup();

    for (project, type_name) in [
        ("CASE", "Story"),
        ("CASE", "Bug"),
        ("CASE", "Task"),
        ("CASE1", "Bug"),
        ("OPS", "Story"),
        ("OPS", "Epic"),
    ] {
        for field in screen_fields(&world, project, type_name) {
            let name = field["name"].as_str().unwrap();
            let defaulted =
                name == "Priority" || (project, type_name, name) == ("OPS", "Story", "Escalation");

            assert_eq!(
                field["hasDefaultValue"],
                json!(defaulted || name == "Reporter"),
                "{project} {type_name} {name}"
            );
            assert_eq!(field.get("defaultValue").is_some(), defaulted);
        }
    }
}

#[test]
fn a_story_reads_back_its_priority_points_due_date_and_acceptance_criteria_as_sent() {
    let mut world = World::mockup();
    let criteria = document("Done when", &["Reviewers see cases in age order"]);

    let key = created_key(
        &mut world,
        "CASE",
        "Story",
        &[
            ("priority", json!({"id": "2"})),
            ("Story Points", json!(8)),
            ("duedate", json!("2026-12-01")),
            ("Acceptance criteria", criteria.clone()),
        ],
    );

    let fields = read_fields(&world, &key);
    assert_eq!(fields["priority"], json!({"id": "2", "name": "High"}));
    assert_eq!(fields["customfield_10001"], json!(8));
    assert_eq!(fields["duedate"], json!("2026-12-01"));
    assert_eq!(fields["customfield_10006"], criteria);
    let named = body(world.read_issue(&key, Some("priority,duedate,customfield_10001"), None));
    assert_eq!(named["fields"]["customfield_10001"], json!(8));
    assert_eq!(named["fields"]["priority"]["name"], json!("High"));
}

#[test]
fn a_story_sent_without_a_priority_reads_back_medium_and_no_other_value() {
    let mut world = World::mockup();

    let key = created_key(&mut world, "CASE", "Story", &[]);

    let fields = read_fields(&world, &key);
    assert_eq!(fields["priority"], json!({"id": "3", "name": "Medium"}));
    assert_eq!(fields["customfield_10001"], Value::Null);
    assert_eq!(fields["duedate"], Value::Null);
    assert_eq!(fields["customfield_10006"], Value::Null);
}

#[test]
fn story_points_keep_a_negative_number_and_a_fraction_as_sent() {
    let mut world = World::mockup();

    let negative = created_key(&mut world, "CASE", "Story", &[("Story Points", json!(-7))]);
    let fraction = created_key(&mut world, "CASE", "Story", &[("Story Points", json!(0.5))]);
    let zero = created_key(&mut world, "CASE", "Story", &[("Story Points", json!(0))]);

    assert_eq!(
        read_fields(&world, &negative)["customfield_10001"],
        json!(-7)
    );
    assert_eq!(
        read_fields(&world, &fraction)["customfield_10001"],
        json!(0.5)
    );
    assert_eq!(read_fields(&world, &zero)["customfield_10001"], json!(0));
}

#[test]
fn a_paragraph_holding_a_table_reads_back_as_the_document_sent_and_a_leap_day_is_a_due_date() {
    let mut world = World::mockup();
    let table = plain_document("| Role | Sees |\n| --- | --- |\n| Reviewer | Queue |");

    let key = created_key(
        &mut world,
        "CASE",
        "Story",
        &[
            ("Acceptance criteria", table.clone()),
            ("duedate", json!("2024-02-29")),
        ],
    );

    let fields = read_fields(&world, &key);
    assert_eq!(fields["customfield_10006"], table);
    assert_eq!(fields["duedate"], json!("2024-02-29"));
}

#[test]
fn a_bug_reads_back_its_severity_priority_and_environment_document() {
    let mut world = World::mockup();
    let environment = plain_document("Safari 17 on macOS 14");

    let key = created_key(
        &mut world,
        "CASE",
        "Bug",
        &[
            ("priority", json!({"id": "1"})),
            ("Severity", json!({"value": "S3 Minor"})),
            ("environment", environment.clone()),
        ],
    );

    let fields = read_fields(&world, &key);
    assert_eq!(fields["priority"]["name"], json!("Highest"));
    assert_eq!(fields["customfield_10005"], json!({"value": "S3 Minor"}));
    assert_eq!(fields["environment"], environment);
}

#[test]
fn a_task_reads_back_regions_go_live_ticket_ref_and_runbook_as_sent() {
    let mut world = World::mockup();

    let key = created_key(
        &mut world,
        "CASE",
        "Task",
        &[
            ("priority", json!({"id": "4"})),
            ("Regions", json!([{"value": "EMEA"}, {"value": "Nordics"}])),
            ("Go-live", json!("2026-12-15")),
            ("Ticket ref", json!("OPS-4412")),
            (
                "Runbook",
                json!("https://wiki.example.com/runbooks/cutover"),
            ),
        ],
    );

    let fields = read_fields(&world, &key);
    assert_eq!(fields["priority"]["name"], json!("Low"));
    assert_eq!(
        fields["customfield_10011"],
        json!([{"value": "EMEA"}, {"value": "Nordics"}])
    );
    assert_eq!(fields["customfield_10013"], json!("2026-12-15"));
    assert_eq!(fields["customfield_10014"], json!("OPS-4412"));
    assert_eq!(
        fields["customfield_10015"],
        json!("https://wiki.example.com/runbooks/cutover")
    );
}

#[test]
fn a_task_left_bare_reads_the_new_fields_back_empty() {
    let mut world = World::mockup();

    let key = created_key(&mut world, "CASE", "Task", &[]);

    let fields = read_fields(&world, &key);
    for id in [
        "customfield_10011",
        "customfield_10013",
        "customfield_10014",
        "customfield_10015",
    ] {
        assert_eq!(fields[id], Value::Null, "{id}");
    }
}

#[test]
fn a_portal_bug_keeps_its_browsers_and_a_portal_story_its_fractional_estimate() {
    let mut world = World::mockup();

    let bug = created_key(
        &mut world,
        "CASE1",
        "Bug",
        &[
            (
                "Browsers",
                json!([{"value": "Chrome"}, {"value": "Safari"}]),
            ),
            ("duedate", json!("2026-12-05")),
            ("environment", plain_document("iOS 17")),
        ],
    );
    let story = created_key(
        &mut world,
        "CASE1",
        "Story",
        &[("Story point estimate", json!(3.25))],
    );

    let fields = read_fields(&world, &bug);
    assert_eq!(
        fields["customfield_10010"],
        json!([{"value": "Chrome"}, {"value": "Safari"}])
    );
    assert_eq!(fields["duedate"], json!("2026-12-05"));
    assert_eq!(fields["environment"], plain_document("iOS 17"));
    let story_fields = read_fields(&world, &story);
    assert_eq!(story_fields["customfield_10009"], json!(3.25));
}

#[test]
fn a_portal_story_reads_no_priority_whatever_the_create_does() {
    let mut world = World::mockup();

    let key = created_key(&mut world, "CASE1", "Story", &[]);

    assert_eq!(read_fields(&world, &key)["priority"], Value::Null);
}

#[test]
fn an_ops_story_reads_back_its_escalation_and_regions_and_an_ops_epic_its_escalation() {
    let mut world = World::mockup();

    let story = created_key(
        &mut world,
        "OPS",
        "Story",
        &[
            ("priority", json!({"id": "3"})),
            ("Escalation", json!({"value": "Urgent"})),
            ("Regions", json!([{"value": "APAC"}])),
        ],
    );
    let epic = created_key(
        &mut world,
        "OPS",
        "Epic",
        &[("Escalation", json!({"value": "Critical"}))],
    );

    let fields = read_fields(&world, &story);
    assert_eq!(fields["customfield_10012"], json!({"value": "Urgent"}));
    assert_eq!(fields["customfield_10011"], json!([{"value": "APAC"}]));
    assert_eq!(
        read_fields(&world, &epic)["customfield_10012"],
        json!({"value": "Critical"})
    );
}

#[test]
fn an_option_sent_by_id_reads_back_as_its_value_alone() {
    let mut world = World::mockup();

    let key = created_key(
        &mut world,
        "OPS",
        "Story",
        &[
            ("Escalation", json!({"id": "10801"})),
            ("Regions", json!([{"id": "10702"}, {"id": "10700"}])),
        ],
    );

    let fields = read_fields(&world, &key);
    assert_eq!(fields["customfield_10012"], json!({"value": "Urgent"}));
    assert_eq!(
        fields["customfield_10011"],
        json!([{"value": "Americas"}, {"value": "EMEA"}])
    );
}

#[test]
fn an_option_the_screen_does_not_offer_is_refused_under_its_field_id() {
    let mut world = World::mockup();

    refused_with(
        &mut world,
        "OPS",
        "Story",
        &[("Escalation", json!({"value": "Whenever"}))],
        "customfield_10012",
        "The option is not valid.",
    );
}

#[test]
fn the_ops_epic_still_needs_its_escalation() {
    let mut world = World::mockup();

    refused_with(
        &mut world,
        "OPS",
        "Epic",
        &[],
        "customfield_10012",
        "Escalation is required.",
    );
}

#[test]
fn a_plain_string_in_acceptance_criteria_or_environment_is_refused_under_its_field_id() {
    let mut world = World::mockup();
    let text = "Operation value must be an Atlassian Document";

    refused_with(
        &mut world,
        "CASE",
        "Story",
        &[(
            "Acceptance criteria",
            json!("Reviewers see cases in age order"),
        )],
        "customfield_10006",
        text,
    );
    refused_with(
        &mut world,
        "CASE",
        "Bug",
        &[
            ("Severity", json!({"value": "S2 Major"})),
            ("environment", json!("Edge 120")),
        ],
        "environment",
        text,
    );
    refused_with(
        &mut world,
        "CASE",
        "Task",
        &[("description", json!("plain"))],
        "description",
        text,
    );
}

#[test]
fn an_impossible_due_date_or_go_live_date_is_refused_under_its_field_id_with_the_text_sent() {
    let mut world = World::mockup();

    for text in ["2023-02-29", "2026-13-01", "12/01/2026", "20261201"] {
        refused_with(
            &mut world,
            "CASE",
            "Story",
            &[("duedate", json!(text))],
            "duedate",
            &format!("Error parsing date string: {text}"),
        );
        refused_with(
            &mut world,
            "CASE",
            "Task",
            &[("Go-live", json!(text))],
            "customfield_10013",
            &format!("Error parsing date string: {text}"),
        );
    }
}

#[test]
fn a_leap_day_a_year_end_and_a_year_start_are_dates_but_a_century_non_leap_day_is_not() {
    let mut world = World::mockup();

    for text in ["2024-02-29", "2000-02-29", "2026-12-31", "2026-01-01"] {
        let key = created_key(&mut world, "CASE", "Task", &[("Go-live", json!(text))]);

        assert_eq!(read_fields(&world, &key)["customfield_10013"], json!(text));
    }
    for text in [
        "1900-02-29",
        "2026-04-31",
        "2026-00-10",
        "2026-01-00",
        "2026-1-01",
        "2026-01-011",
    ] {
        refused_with(
            &mut world,
            "CASE",
            "Task",
            &[("Go-live", json!(text))],
            "customfield_10013",
            &format!("Error parsing date string: {text}"),
        );
    }
}

#[test]
fn a_date_refusal_names_the_paragraph_first_when_both_are_wrong() {
    let mut world = World::mockup();

    refused_with(
        &mut world,
        "CASE",
        "Story",
        &[
            ("duedate", json!("2023-02-29")),
            ("Acceptance criteria", json!("plain")),
        ],
        "customfield_10006",
        "Operation value must be an Atlassian Document",
    );
}

#[test]
fn a_summary_or_a_screen_refusal_comes_before_the_value_refusals() {
    let mut world = World::mockup();
    let before = world.issues.len();

    let blank = create(
        &mut world,
        "CASE",
        "Story",
        " ",
        &[("duedate", json!("2023-02-29"))],
    )
    .unwrap_err();
    let off = create(
        &mut world,
        "CASE",
        "Bug",
        "A summary",
        &[
            ("Severity", json!({"value": "S2 Major"})),
            ("customfield_10011", json!([{"value": "APAC"}])),
            ("environment", json!("plain")),
        ],
    )
    .unwrap_err();

    assert_eq!(blank.fields()[0].0, "summary");
    assert_eq!(
        off.fields(),
        [(
            "customfield_10011".to_owned(),
            "Field 'customfield_10011' cannot be set. It is not on the appropriate screen, or unknown."
                .to_owned()
        )]
    );
    assert_eq!(world.issues.len(), before);
}

#[test]
fn a_paragraph_or_date_refusal_comes_before_a_missing_required_field() {
    let mut world = World::mockup();
    let before = world.issues.len();

    let paragraph = create(
        &mut world,
        "CASE",
        "Bug",
        "A summary",
        &[("environment", json!("plain"))],
    )
    .unwrap_err();
    let date = create(
        &mut world,
        "OPS",
        "Epic",
        "A summary",
        &[("duedate", json!("2023-02-29"))],
    )
    .unwrap_err();

    assert_eq!(
        paragraph.fields(),
        [(
            "environment".to_owned(),
            "Operation value must be an Atlassian Document".to_owned()
        )]
    );
    assert_eq!(date.fields()[0].0, "duedate");
    assert_eq!(world.issues.len(), before);
}

#[test]
fn regions_sent_on_a_bug_is_refused_as_off_screen_and_makes_nothing() {
    let mut world = World::mockup();
    let regions = id_of(&world, "CASE", "Task", "Regions");

    refused_with(
        &mut world,
        "CASE",
        "Bug",
        &[
            ("Severity", json!({"value": "S2 Major"})),
            (&regions, json!([{"value": "APAC"}])),
        ],
        &regions,
        &format!(
            "Field '{regions}' cannot be set. It is not on the appropriate screen, or unknown."
        ),
    );
}

#[test]
fn every_valid_create_makes_exactly_one_issue_and_a_refused_one_makes_none() {
    let mut world = World::mockup();
    let start = world.issues.len();

    let first = created_key(
        &mut world,
        "CASE",
        "Story",
        &[("duedate", json!("2026-12-01"))],
    );
    let second = created_key(
        &mut world,
        "CASE",
        "Story",
        &[("duedate", json!("2026-12-01"))],
    );
    refused_with(
        &mut world,
        "CASE",
        "Story",
        &[("duedate", json!("2023-02-29"))],
        "duedate",
        "Error parsing date string: 2023-02-29",
    );
    refused_with(
        &mut world,
        "CASE",
        "Story",
        &[("duedate", json!("2023-02-29"))],
        "duedate",
        "Error parsing date string: 2023-02-29",
    );
    let third = created_key(
        &mut world,
        "CASE",
        "Story",
        &[("duedate", json!("2026-12-31"))],
    );

    assert_eq!(world.issues.len(), start + 3);
    assert_ne!(first, second);
    assert_eq!(read_fields(&world, &first)["duedate"], json!("2026-12-01"));
    assert_eq!(read_fields(&world, &third)["duedate"], json!("2026-12-31"));
}

#[test]
fn an_earlier_issue_reads_back_unchanged_after_later_creates() {
    let mut world = World::mockup();
    let first = created_key(&mut world, "CASE", "Story", &[("Story Points", json!(-7))]);
    let before = read_fields(&world, &first);

    created_key(&mut world, "CASE", "Story", &[("Story Points", json!(-7))]);
    created_key(
        &mut world,
        "CASE",
        "Task",
        &[("Go-live", json!("2026-12-15"))],
    );

    assert_eq!(read_fields(&world, &first), before);
}

#[test]
fn the_read_names_and_schema_of_a_new_field_come_with_the_expand() {
    let mut world = World::mockup();
    let key = created_key(
        &mut world,
        "CASE",
        "Task",
        &[("Ticket ref", json!("OPS-1"))],
    );

    let read = body(world.read_issue(&key, Some("customfield_10014"), Some("names,schema")));

    assert_eq!(read["names"]["customfield_10014"], json!("Ticket ref"));
    assert_eq!(read["schema"]["customfield_10014"]["type"], json!("string"));
}

#[test]
fn the_people_and_reference_fields_sit_where_the_book_puts_them() {
    let world = World::mockup();
    let cft = "com.atlassian.jira.plugin.system.customfieldtypes:";

    let approvers = field_named(&world, "CASE", "Story", "Approvers");
    assert_eq!(approvers["schema"]["type"], json!("array"));
    assert_eq!(approvers["schema"]["items"], json!("user"));
    assert_eq!(
        approvers["schema"]["custom"],
        json!(format!("{cft}multiuserpicker"))
    );
    assert_eq!(
        names_after(&world, "CASE", "Story", "QA engineer")[0],
        "Approvers"
    );
    let affects = field_named(&world, "CASE", "Bug", "Affects versions");
    assert_eq!(affects["schema"]["system"], json!("versions"));
    assert_eq!(
        values_of(&affects),
        pairs(&[("10400", "2026.12"), ("10401", "2027.01")])
    );
    for name in ["Components", "Fix versions", "Affects versions"] {
        assert!(
            screen_fields(&world, "CASE1", "Story")
                .iter()
                .all(|field| field["name"] != json!(name)),
            "{name}"
        );
    }
    assert!(
        screen_fields(&world, "CASE", "Task")
            .iter()
            .all(|field| field["name"] != json!("Fix versions"))
    );
}

#[test]
fn a_create_keeps_every_person_label_reference_and_sprint_it_was_sent() {
    let mut world = World::mockup();
    let epic = created_key(&mut world, "CASE", "Epic", &[]);
    let manager = jira_api::world::MANAGER_ID;

    let key = created_key(
        &mut world,
        "CASE",
        "Story",
        &[
            ("Assignee", json!({"accountId": manager})),
            ("Reviewer", json!({"accountId": manager})),
            ("Approvers", json!([{"accountId": manager}])),
            ("Labels", json!(["bug", "j4m-new"])),
            ("Components", json!([{"id": "10300"}, {"id": "10302"}])),
            ("Fix versions", json!([{"id": "10400"}])),
            ("Parent", json!({"key": epic})),
            ("Sprint", json!(15)),
        ],
    );
    let fields = read_fields(&world, &key);

    assert_eq!(fields["assignee"]["accountId"], json!(manager));
    assert_eq!(
        fields["assignee"]["emailAddress"],
        json!(jira_api::world::MANAGER_EMAIL)
    );
    let reviewer = &fields[id_of(&world, "CASE", "Story", "Reviewer")];
    assert_eq!(reviewer["displayName"], json!("Ana Ruiz"));
    let approvers = &fields[id_of(&world, "CASE", "Story", "Approvers")];
    assert_eq!(approvers[0]["accountId"], json!(manager));
    assert_eq!(fields["labels"], json!(["bug", "j4m-new"]));
    assert_eq!(fields["components"][1]["name"], json!("Audit"));
    assert_eq!(fields["fixVersions"][0]["name"], json!("2026.12"));
    assert_eq!(fields["parent"]["key"], json!(epic));
    let sprint = &fields[id_of(&world, "CASE", "Story", "Sprint")];
    assert_eq!(sprint[0]["name"], json!("Sprint 15"));
}

#[test]
fn a_null_person_and_an_empty_set_store_nobody() {
    let mut world = World::mockup();
    let key = created_key(
        &mut world,
        "CASE",
        "Story",
        &[
            ("Assignee", Value::Null),
            ("Reviewer", Value::Null),
            ("Approvers", json!([])),
        ],
    );
    let fields = read_fields(&world, &key);

    assert_eq!(fields["assignee"], Value::Null);
    assert_eq!(
        fields[id_of(&world, "CASE", "Story", "Reviewer")],
        Value::Null
    );
    assert_eq!(
        fields[id_of(&world, "CASE", "Story", "Approvers")],
        json!([])
    );
    let bare = created_key(&mut world, "CASE", "Story", &[]);
    assert_eq!(read_fields(&world, &bare)["assignee"], Value::Null);
}

#[test]
fn a_sprint_a_component_or_a_version_the_screen_lacks_is_refused_under_its_id() {
    let mut world = World::mockup();
    let sprint_id = id_of(&world, "CASE", "Story", "Sprint");
    let before = world.issues.len();
    for _ in 0..2 {
        let refusal = create(
            &mut world,
            "CASE",
            "Epic",
            "A summary",
            &[(sprint_id.as_str(), json!(15))],
        );
        let refusal = refusal.unwrap_err();
        assert_eq!(refusal.status, 400);
        assert_eq!(refusal.fields()[0].0, sprint_id);
    }
    let refusal = world
        .create_issue(&json!({"fields": {
            "project": {"key": "CASE1"},
            "issuetype": {"id": type_id(&world, "CASE1", "Task")},
            "summary": "A summary",
            "components": [{"id": "10300"}],
        }}))
        .unwrap_err();
    assert_eq!(refusal.status, 400);
    assert_eq!(
        refusal.fields(),
        [(
            "components".to_owned(),
            "Field 'components' cannot be set. It is not on the appropriate screen, or unknown."
                .to_owned()
        )]
    );
    assert_eq!(world.issues.len(), before);
}

#[test]
fn the_label_read_lists_a_label_once_a_create_carries_it_and_pages_by_start_and_size() {
    let mut world = World::mockup();
    assert_eq!(body(world.labels(None, None))["values"], json!([]));

    created_key(
        &mut world,
        "CASE",
        "Task",
        &[("Labels", json!(["j4m-fresh", "Bug"]))],
    );
    created_key(
        &mut world,
        "CASE",
        "Task",
        &[("Labels", json!(["j4m-fresh"]))],
    );

    let whole = body(world.labels(None, None));
    assert_eq!(whole["values"], json!(["Bug", "j4m-fresh"]));
    assert_eq!(whole["isLast"], json!(true));
    assert_eq!(whole["total"], json!(2));
    let first = body(world.labels(Some(0), Some(1)));
    assert_eq!(first["values"], json!(["Bug"]));
    assert_eq!(first["maxResults"], json!(1));
    assert_eq!(first["isLast"], json!(false));
    let second = body(world.labels(Some(1), Some(1)));
    assert_eq!(second["values"], json!(["j4m-fresh"]));
    assert_eq!(second["isLast"], json!(true));
    let past = body(world.labels(Some(5), None));
    assert_eq!(past["values"], json!([]));
    assert_eq!(past["isLast"], json!(true));
}

#[test]
fn the_people_reads_narrow_by_text_and_the_site_read_needs_text() {
    let world = World::mockup();
    let everyone = body(world.assignable_people("CASE", None));
    assert_eq!(
        support::account_ids(&everyone),
        [jira_api::world::MANAGER_ID]
    );
    assert_eq!(
        support::account_ids(&body(world.assignable_people("CASE", Some("ruiz")))),
        [jira_api::world::MANAGER_ID]
    );
    assert_eq!(
        support::account_ids(&body(
            world.assignable_people("CASE", Some("zzz-nobody-has-this-name"))
        )),
        Vec::<String>::new()
    );
    assert_eq!(
        world.assignable_people("NOPE", None).unwrap_err().status,
        404
    );
    let refusal = world.find_people(None).unwrap_err();
    assert_eq!(refusal.status, 400);
    assert_eq!(
        refusal.messages(),
        ["One of the following query parameters must be provided: query, accountId, property."]
    );
    assert_eq!(
        support::account_ids(&body(world.find_people(Some("ana")))),
        [jira_api::world::MANAGER_ID]
    );
}

#[tokio::test]
async fn the_create_people_scenario_lists_two_people_of_one_name_apart() {
    let fake = FakeJira::mockup_world();
    scenario::with_create_people(&fake);

    let found = fake.find_people("dana").await.unwrap();

    assert_eq!(found.len(), 2);
    assert_eq!(found[0].second_line(), "dana.lee@example.com");
    assert_eq!(found[1].second_line(), "acc-dana");
    assert_eq!(found[0].display_name, found[1].display_name);
}

#[tokio::test]
async fn the_port_reads_labels_sprints_and_open_epics() {
    let fake = FakeJira::mockup_world();
    scenario::with_epic(&fake, "CASE");
    scenario::with_done_issue(&fake, "CASE");

    let sprints = fake
        .board_sprints(1, SprintStates::ActiveAndFuture, 0)
        .await
        .unwrap();
    let names: Vec<(&str, &str)> = sprints
        .values
        .iter()
        .map(|sprint| (sprint.name.as_str(), sprint.state.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            ("Sprint 14", "active"),
            ("Sprint 15", "future"),
            ("Sprint 16", "future")
        ]
    );
    let refusal = fake
        .board_sprints(2, SprintStates::ActiveAndFuture, 0)
        .await
        .unwrap_err();
    assert!(matches!(refusal, JiraError::Status { code: 400, .. }));
    let types = fake.creatable_types("CASE").await.unwrap();
    let epic = types.iter().find(|kind| kind.name == "Epic").unwrap();
    let query = IssueQuery::new("CASE", std::slice::from_ref(&epic.id), PortScope::OpenEpics);
    let page = fake.search_page(&query, None).await.unwrap();
    assert!(
        page.issues
            .iter()
            .all(|row| row.fields.status.name != "Done")
    );
    let keys: Vec<&str> = page.issues.iter().map(|row| row.key.as_str()).collect();
    let mut sorted = keys.clone();
    sorted.sort_by_key(|key| key.rsplit('-').next().unwrap().parse::<u32>().unwrap());
    assert_eq!(keys, sorted);
    assert!(
        fake.requests()
            .iter()
            .any(|call| call.call == Call::SearchOpenEpics)
    );
    assert_eq!(
        fake.labels_page(0).await.unwrap().values,
        Vec::<String>::new()
    );
}

#[tokio::test]
async fn the_done_epics_search_finds_a_done_epic_older_than_thirty_days_and_is_logged_on_its_own() {
    let fake = FakeJira::mockup_world();
    let (old, open) = fake.with_world(|world| {
        let long_ago = world.now() - 40 * 86_400;
        (
            world.put_issue(
                "CASE",
                "Epic",
                "Abandoned import",
                "Done",
                "Medium",
                long_ago,
            ),
            world.put_issue("CASE", "Epic", "Still open", "To Do", "Medium", long_ago),
        )
    });
    let types = fake.creatable_types("CASE").await.unwrap();
    let epic = types.iter().find(|kind| kind.name == "Epic").unwrap();
    let query = IssueQuery::new("CASE", std::slice::from_ref(&epic.id), PortScope::DoneEpics);
    fake.clear_requests();

    let page = fake.search_page(&query, None).await.unwrap();

    let found: Vec<&str> = page.issues.iter().map(|row| row.key.as_str()).collect();
    assert!(found.contains(&old.as_str()), "{found:?}");
    assert!(!found.contains(&open.as_str()), "{found:?}");
    assert!(
        page.issues
            .iter()
            .all(|row| row.fields.status.name == "Done")
    );
    let calls: Vec<Call> = fake.requests().iter().map(|seen| seen.call).collect();
    assert_eq!(calls, [Call::SearchDoneEpics]);
}

#[tokio::test]
async fn open_epics_come_by_project_then_number_not_by_text() {
    let fake = FakeJira::mockup_world();
    scenario::with_epic(&fake, "CASE");
    scenario::with_epic(&fake, "CASE");
    let types = fake.creatable_types("CASE").await.unwrap();
    let epic = types.iter().find(|kind| kind.name == "Epic").unwrap();
    let query = IssueQuery::new("CASE", std::slice::from_ref(&epic.id), PortScope::OpenEpics);

    let page = fake.search_page(&query, None).await.unwrap();

    let keys: Vec<&str> = page.issues.iter().map(|row| row.key.as_str()).collect();
    assert_eq!(keys, ["CASE-9", "CASE-10"]);
}

#[test]
fn an_issues_sprint_field_carries_what_jira_gives_it_and_the_board_list_keeps_its_own() {
    let mut world = World::mockup();
    let active = created_key(&mut world, "CASE", "Story", &[("Sprint", json!(14))]);
    let future = created_key(&mut world, "CASE", "Story", &[("Sprint", json!(15))]);
    let sprint_id = id_of(&world, "CASE", "Story", "Sprint");

    let on_active = read_fields(&world, &active)[&sprint_id][0].clone();
    let on_future = read_fields(&world, &future)[&sprint_id][0].clone();

    assert_eq!(on_active["boardId"], json!(1));
    assert!(on_active.get("originBoardId").is_none());
    assert_eq!(on_active["state"], json!("active"));
    assert!(on_active["startDate"].is_string() && on_active["endDate"].is_string());
    assert_eq!(on_future["boardId"], json!(1));
    assert!(on_future.get("originBoardId").is_none());
    assert!(on_future.get("startDate").is_none());
    assert_eq!(on_future["goal"], json!("Audit trail, first slice"));
    let listed = body(world.board_sprints("1", Some("active,future"), None, None));
    assert_eq!(listed["values"][0]["originBoardId"], json!(1));
    assert!(listed["values"][0].get("boardId").is_none());
    assert!(listed["values"][0]["startDate"].is_string());
}

#[test]
fn assignable_people_resolve_the_project_from_an_issue_and_refuse_one_nobody_holds() {
    let mut world = World::mockup();
    let everyone = support::account_ids(&body(world.assignable_people("CASE", None)));

    let by_issue = support::account_ids(&body(world.assignable_for(
        None,
        Some("CASE-1"),
        None,
        None,
        None,
    )));
    let both = support::account_ids(&body(world.assignable_for(
        Some("OPS"),
        Some("CASE-1"),
        None,
        None,
        None,
    )));
    let spaced = support::account_ids(&body(world.assignable_for(
        Some(" CASE "),
        None,
        None,
        None,
        None,
    )));

    assert_eq!(by_issue, everyone);
    assert_eq!(both, everyone);
    assert_eq!(spaced, everyone);
    for refusal in [
        world.assignable_for(None, Some("NOPE-1"), None, None, None),
        world.assignable_for(Some("CASE"), Some("NOPE-1"), None, None, None),
    ] {
        let refusal = refusal.unwrap_err();
        assert_eq!(refusal.status, 404);
        assert!(
            refusal
                .body
                .to_string()
                .contains("Issue does not exist or you do not have permission to see it.")
        );
    }
    let neither = world
        .assignable_for(None, None, None, None, None)
        .unwrap_err();
    assert_eq!(neither.status, 404);
}

fn under(epic: &str) -> [(&str, Value); 1] {
    [("parent", json!({"key": epic}))]
}

#[test]
fn a_child_of_every_standard_type_names_its_epic_in_both_project_styles() {
    let mut world = World::mockup();
    let case = world.add_issue("CASE", "Epic", "Intake form v3", "To Do", "Medium");
    let portal = world.add_issue("CASE1", "Epic", "Portal sign-in", "To Do", "Medium");
    for (project, epic, kinds) in [
        ("CASE", &case, &["Task", "Story"][..]),
        ("CASE1", &portal, &["Story", "Task", "Bug"][..]),
    ] {
        for kind in kinds {
            let key = created_key(&mut world, project, kind, &under(epic));
            let fields = read_fields(&world, &key);
            assert_eq!(fields["parent"]["key"], json!(epic), "{kind}");
        }
        let page = body(world.search(
            &format!("project = {project} AND parent = {epic}"),
            Some(50),
            &["summary".to_owned()],
            None,
        ));
        assert_eq!(keys(&page).len(), kinds.len(), "{project}");
    }
}

#[test]
fn a_child_of_a_done_epic_is_stored_with_that_parent_and_listed_under_it() {
    let mut world = World::mockup();
    let epic = world.add_issue("CASE", "Epic", "Retire the fax intake", "Done", "Low");

    let key = created_key(&mut world, "CASE", "Story", &under(&epic));

    let parent = &read_fields(&world, &key)["parent"];
    assert_eq!(parent["key"], json!(epic));
    assert_eq!(
        parent["fields"]["status"]["statusCategory"]["key"],
        json!("done")
    );
    let page = body(world.search(
        &format!("project = CASE AND parent = {epic}"),
        Some(50),
        &["summary".to_owned()],
        None,
    ));
    assert_eq!(keys(&page), [key]);
}

#[test]
fn an_epic_naming_a_parent_is_refused_under_parent_and_makes_nothing() {
    let mut world = World::mockup();
    let case = world.add_issue("CASE", "Epic", "Intake form v3", "To Do", "Medium");
    let portal = world.add_issue("CASE1", "Epic", "Portal sign-in", "To Do", "Medium");
    for (project, epic) in [("CASE", &case), ("CASE1", &portal)] {
        refused_with(
            &mut world,
            project,
            "Epic",
            &under(epic),
            "parent",
            "Field 'parent' cannot be set. It is not on the appropriate screen, or unknown.",
        );
    }
}

fn edit_meta(world: &World, key: &str, fields: &str) -> Value {
    body(world.read_issue(key, Some(fields), Some("names,schema,editmeta")))["editmeta"].clone()
}

const EDIT_SCREENS: [(&str, &str, &str); 11] = [
    (
        "CASE",
        "Bug",
        "Severity,Priority,Assignee,Reviewer,QA engineer,Parent,Sprint,Labels,Components,\
         Fix versions,Affects versions,Environment,Root cause",
    ),
    (
        "CASE",
        "Story",
        "Priority,Assignee,Reviewer,QA engineer,Approvers,Story Points,Parent,Sprint,Labels,\
         Components,Fix versions,Due date,Acceptance criteria",
    ),
    (
        "CASE",
        "Task",
        "Priority,Assignee,Reviewer,Parent,Sprint,Labels,Components,Due date,Regions,Go-live,\
         Ticket ref,Runbook",
    ),
    (
        "CASE",
        "Epic",
        "Priority,Assignee,Labels,Components,Fix versions,Due date",
    ),
    (
        "CASE1",
        "Bug",
        "Assignee,Browsers,Parent,Labels,Due date,Environment",
    ),
    (
        "CASE1",
        "Story",
        "Assignee,Designer,Story point estimate,Parent,Labels,Due date",
    ),
    (
        "CASE1",
        "Task",
        "Assignee,Story point estimate,Parent,Labels,Due date",
    ),
    ("CASE1", "Epic", "Assignee,Labels,Due date"),
    (
        "OPS",
        "Story",
        "Priority,Assignee,Parent,Labels,Components,Due date,Escalation,Regions",
    ),
    (
        "OPS",
        "Task",
        "Priority,Assignee,Parent,Labels,Components,Due date",
    ),
    (
        "OPS",
        "Epic",
        "Priority,Assignee,Labels,Due date,Escalation",
    ),
];

#[test]
fn the_edit_screen_of_each_type_lists_summary_description_and_its_own_fields() {
    let mut world = World::mockup();
    for (project, kind, names) in EDIT_SCREENS {
        let required = match (project, kind) {
            ("OPS", "Epic") => vec![("Escalation", json!({"value": "Critical"}))],
            ("CASE", "Bug") => vec![("Severity", json!({"value": "S2 Major"}))],
            _ => vec![],
        };
        let key = created_key(&mut world, project, kind, &required);
        let own: Vec<&str> = names.split(',').collect();
        let mut expected = vec!["summary".to_owned(), "description".to_owned()];
        expected.extend(
            with_extras(&own)
                .iter()
                .map(|name| id_of(&world, project, kind, name)),
        );
        expected.insert(2, id_of(&world, project, kind, "Reporter"));
        let whole = edit_meta(&world, &key, "*all");
        let fields = whole["fields"].as_object().unwrap();
        let ids: Vec<&String> = fields.keys().collect();
        assert_eq!(ids, expected.iter().collect::<Vec<_>>(), "{project} {kind}");
        for forbidden in ["status", "issuetype", "project"] {
            assert!(!fields.contains_key(forbidden), "{project} {kind}");
        }
        for (id, entry) in fields {
            assert_eq!(entry["key"], json!(id), "{project} {kind}");
        }
        let listed = edit_meta(&world, &key, "summary,status");
        assert_eq!(listed.to_string(), whole.to_string(), "{project} {kind}");
    }
}

#[test]
fn the_edit_screen_fields_carry_name_schema_requirement_and_allowed_values() {
    let world = World::mockup();
    let read = body(world.read_issue("CASE-1", None, Some("editmeta")));
    let fields = &read["editmeta"]["fields"];
    let priority = &fields["priority"];
    assert_eq!(priority["key"], json!("priority"));
    assert_eq!(priority["name"], json!("Priority"));
    assert_eq!(priority["operations"], json!(["set"]));
    assert_eq!(
        fields["labels"]["operations"],
        json!(["add", "set", "remove"])
    );
    assert_eq!(priority["schema"]["system"], json!("priority"));
    assert_eq!(priority["required"], json!(false));
    assert_eq!(priority["allowedValues"][1]["name"], json!("High"));
    assert_eq!(fields["summary"]["required"], json!(true));
    assert!(fields["priority"].get("fieldId").is_none());
    assert!(fields["priority"].get("hasDefaultValue").is_none());
}

#[test]
fn a_read_without_the_expand_holds_no_edit_screen() {
    let world = World::mockup();
    let plain = body(world.read_issue("CASE-1", None, Some("names,schema")));
    assert!(plain.get("editmeta").is_none());
    let listed = body(world.read_issue("CASE-1", Some("summary,status"), Some("editmeta")));
    assert!(listed["editmeta"]["fields"]["summary"].is_object());
    assert!(listed["fields"].get("priority").is_none());
}

#[test]
fn a_cascading_select_keeps_its_child_when_one_is_chosen() {
    let mut world = World::mockup();
    let root = id_of(&world, "CASE", "Bug", "Root cause");
    let severity = ("Severity", json!({"value": "S2 Major"}));
    let bug = |world: &mut World, cause: Option<Value>| {
        let mut fields = vec![severity.clone()];
        fields.extend(cause.map(|cause| ("Root cause", cause)));
        created_key(world, "CASE", "Bug", &fields)
    };
    let deep = bug(
        &mut world,
        Some(json!({"value": "Backend", "child": {"value": "Database"}})),
    );
    let shallow = bug(&mut world, Some(json!({"value": "Frontend"})));
    let none = bug(&mut world, None);
    let read = |key: &str| {
        body(world.read_issue(key, Some("*all"), None))["fields"][root.as_str()].clone()
    };
    assert_eq!(
        read(&deep),
        json!({"value": "Backend", "child": {"value": "Database"}})
    );
    assert_eq!(read(&shallow), json!({"value": "Frontend"}));
    assert_eq!(read(&none), Value::Null);
    let childless = ("Root cause", json!({"value": "Backend", "child": {}}));
    let refused = create(&mut world, "CASE", "Bug", "x", &[severity, childless]).unwrap_err();
    assert_eq!(refused.status, 400);
}

#[test]
fn an_edit_refuses_a_string_under_a_paragraph_field_and_keeps_a_document_or_null() {
    let mut world = World::mockup();
    let criteria = id_of(&world, "CASE", "Story", "Acceptance criteria");
    for (key, field) in [
        ("CASE-2", "description"),
        ("CASE-2", criteria.as_str()),
        ("CASE-5", "environment"),
    ] {
        let read = |world: &World| {
            body(world.read_issue(key, Some(&format!("{field},updated")), None))["fields"].clone()
        };
        let before = read(&world);
        for text in ["text", "", "   "] {
            let refused = world
                .edit_issue(key, &json!({"fields": {field: text}}))
                .unwrap_err();

            assert_eq!(refused.status, 400, "{field} {text:?}");
            assert_eq!(
                refused.body["errors"][field],
                json!("Operation value must be an Atlassian Document")
            );
            assert_eq!(read(&world), before);
        }
        let document = descriptions::document("with_a_panel").unwrap();
        for sent in [document, Value::Null] {
            world
                .edit_issue(key, &json!({"fields": {field: sent}}))
                .unwrap();

            assert_eq!(read(&world)[field], sent, "{field}");
        }
    }
}

#[tokio::test]
async fn the_content_read_answers_the_field_and_updated_and_is_recorded_with_its_field() {
    let fake = FakeJira::mockup_world();
    let criteria = fake.with_world(|w| id_of(w, "CASE", "Story", "Acceptance criteria"));
    let document = descriptions::document("criteria").unwrap();
    scenario::with_rich_field(&fake, "CASE-2", &criteria, &document);

    let read = fake.read_content("CASE-2", &[&criteria]).await.unwrap();

    assert_eq!(read.key, "CASE-2");
    assert_eq!(read.fields[&criteria], document);
    assert!(read.fields.contains_key("updated"));
    let seen: Vec<(Call, String, String)> = fake
        .requests()
        .into_iter()
        .map(|seen| (seen.call, seen.target, seen.detail))
        .collect();
    assert_eq!(seen, [(Call::ReadContent, "CASE-2".to_owned(), criteria)]);
}

const CLOSED: u32 = 13;

fn sprint_world() -> (World, String, String) {
    let mut world = World::mockup();
    world.add_sprint(SprintDef::new(CLOSED, "Sprint 13", "closed"));
    let key = created_key(
        &mut world,
        "CASE",
        "Story",
        &[("Sprint", json!([CLOSED, 14]))],
    );
    let sprint = id_of(&world, "CASE", "Story", "Sprint");
    (world, key, sprint)
}

fn sprint_ids(world: &World, key: &str, field: &str) -> Vec<u64> {
    read_fields(world, key)[field]
        .as_array()
        .map_or_default(|list| list.iter().map(|s| s["id"].as_u64().unwrap()).collect())
}

fn payload(keys: &[&str]) -> Value {
    json!({ "issues": keys })
}

#[test]
fn a_set_move_fault_refuses_its_destination_after_every_other_check_and_moves_nothing() {
    let (mut world, key, sprint) = sprint_world();
    world.set_move_fault("Sprint 16", Some(429));
    world.set_move_fault("Sprint 15", Some(500));
    world.set_move_fault("backlog", Some(429));
    let too_many: Vec<&str> = std::iter::repeat_n(key.as_str(), 51).collect();
    let before = read_fields(&world, &key);

    let limited = world.move_to_sprint("16", &payload(&[&key])).unwrap_err();
    let failed = world.move_to_sprint("15", &payload(&[&key])).unwrap_err();
    let backlog = world.move_to_backlog(&payload(&[&key])).unwrap_err();
    let batch = world.move_to_sprint("15", &payload(&too_many)).unwrap_err();
    let gone = world
        .move_to_sprint("15", &payload(&["CASE-999999"]))
        .unwrap_err();
    let unknown = world
        .move_to_sprint("999999", &payload(&[&key]))
        .unwrap_err();

    assert_eq!(
        (limited.status, limited.messages()),
        (429, vec!["The move was rate limited.".to_owned()])
    );
    assert_eq!(
        (failed.status, failed.messages()),
        (500, vec!["The issues could not be moved.".to_owned()])
    );
    assert_eq!(backlog.status, 429);
    assert_eq!((batch.status, gone.status, unknown.status), (400, 404, 404));
    assert_eq!(read_fields(&world, &key), before);
    assert_eq!(sprint_ids(&world, &key, &sprint), [13, 14]);
    let accepted = world.move_to_sprint("14", &payload(&[&key])).unwrap();
    assert_eq!(accepted.status, 204);

    world.set_move_fault("Sprint 16", None);
    let cleared = world.move_to_sprint("16", &payload(&[&key])).unwrap();
    assert_eq!(cleared.status, 204);
}

#[test]
fn a_move_into_a_sprint_keeps_closed_ones_replaces_the_current_one_and_writes_the_issue() {
    let (mut world, key, sprint) = sprint_world();
    let before = read_fields(&world, &key);

    let answer = world.move_to_sprint("15", &payload(&[&key])).unwrap();

    assert_eq!(answer.status, 204);
    assert_eq!(sprint_ids(&world, &key, &sprint), [13, 15]);
    let after = read_fields(&world, &key);
    assert_ne!(after["updated"], before["updated"]);
    for field in [
        "summary", "status", "priority", "labels", "assignee", "parent",
    ] {
        assert_eq!(after[field], before[field], "{field}");
    }
}

#[test]
fn a_move_to_the_backlog_keeps_only_closed_sprints_and_removes_an_emptied_field() {
    let (mut world, key, sprint) = sprint_world();
    let current = created_key(&mut world, "CASE", "Story", &[("Sprint", json!(15))]);

    world.move_to_backlog(&payload(&[&key, &current])).unwrap();

    assert_eq!(sprint_ids(&world, &key, &sprint), [13]);
    assert_eq!(read_fields(&world, &current)[&sprint], Value::Null);
}

#[test]
fn a_move_that_changes_nothing_is_answered_and_leaves_updated_alone() {
    let (mut world, key, _) = sprint_world();
    let backlog = created_key(&mut world, "CASE", "Story", &[]);
    let before = (read_fields(&world, &key), read_fields(&world, &backlog));

    let same = world.move_to_sprint("14", &payload(&[&key])).unwrap();
    let already = world.move_to_backlog(&payload(&[&backlog])).unwrap();

    assert_eq!((same.status, already.status), (204, 204));
    assert_eq!(
        (read_fields(&world, &key), read_fields(&world, &backlog)),
        before
    );
}

#[test]
fn a_refused_move_names_what_is_missing_and_moves_nothing() {
    let (mut world, key, sprint) = sprint_world();
    let too_many: Vec<&str> = std::iter::repeat_n(key.as_str(), 51).collect();

    let missing = world
        .move_to_sprint("999999", &payload(&[&key]))
        .unwrap_err();
    let worded = world
        .move_to_sprint("Sprint-14", &payload(&[&key]))
        .unwrap_err();
    let gone = world
        .move_to_sprint("15", &payload(&[&key, "CASE-999999"]))
        .unwrap_err();
    let gone_back = world
        .move_to_backlog(&payload(&[&key, "CASE-999999"]))
        .unwrap_err();
    let batch = world.move_to_sprint("15", &payload(&too_many)).unwrap_err();
    let batch_back = world.move_to_backlog(&payload(&too_many)).unwrap_err();
    let shapeless = world
        .move_to_backlog(&json!({"issues": "CASE-1"}))
        .unwrap_err();

    assert_eq!(missing.status, 404);
    assert_eq!(
        missing.messages(),
        ["Sprint with id 999999 does not exist."]
    );
    assert_eq!(worded.status, 404);
    assert_eq!(
        worded.messages(),
        ["Sprint does not exist or you do not have permission to see it."]
    );
    assert_eq!(
        batch.messages(),
        ["Cannot move more than 50 issues at once."]
    );
    assert_eq!((gone.status, gone_back.status), (404, 404));
    assert_eq!(
        (batch.status, batch_back.status, shapeless.status),
        (400, 400, 400)
    );
    assert_eq!(sprint_ids(&world, &key, &sprint), [13, 14]);
}

#[test]
fn a_sprint_list_holds_its_issues_in_rank_order_and_pages_by_token() {
    let mut world = World::mockup();
    let made: Vec<String> = (0..3)
        .map(|_| {
            created_key(
                &mut world,
                "CASE",
                "Story",
                &[("Labels", json!(["ranked"]))],
            )
        })
        .collect();
    for key in made.iter().rev() {
        world.move_to_sprint("16", &payload(&[key])).unwrap();
    }
    let fields = ["summary".to_owned()];
    let jql = Some("labels = ranked");

    let all = body(world.sprint_issues(
        "16",
        &PageAsk {
            text: jql,
            fields: &fields,
            ..PageAsk::default()
        },
    ));
    let first = body(world.sprint_issues(
        "16",
        &PageAsk {
            text: jql,
            max_results: Some(2),
            fields: &fields,
            ..PageAsk::default()
        },
    ));
    let token = first["nextPageToken"].as_str().unwrap().to_owned();
    let rest = body(world.sprint_issues(
        "16",
        &PageAsk {
            text: jql,
            max_results: Some(2),
            fields: &fields,
            token: Some(&token),
        },
    ));
    let other = body(world.sprint_issues(
        "15",
        &PageAsk {
            text: jql,
            fields: &fields,
            ..PageAsk::default()
        },
    ));

    assert_eq!(keys(&all), made);
    assert_eq!(keys(&first), made[..2]);
    assert_eq!(keys(&rest), made[2..]);
    assert_eq!(rest["isLast"], json!(true));
    assert_eq!(keys(&other), Vec::<String>::new());
    for unknown in ["999999", "not-an-id"] {
        let refusal = world
            .sprint_issues(
                unknown,
                &PageAsk {
                    text: jql,
                    fields: &fields,
                    ..PageAsk::default()
                },
            )
            .unwrap_err();
        assert_eq!(refusal.status, 404);
        assert_eq!(
            refusal.messages(),
            [format!("Sprint with id {unknown} does not exist.")]
        );
    }
    assert_eq!(
        world
            .sprint_issues(
                "16",
                &PageAsk {
                    max_results: Some(2),
                    fields: &fields,
                    token: Some(&token),
                    ..PageAsk::default()
                }
            )
            .unwrap_err()
            .status,
        400
    );
}

#[test]
fn a_sprint_list_pages_and_filters_by_the_boards_own_sprints() {
    let mut world = World::mockup();
    for id in 20..80 {
        world.add_sprint(SprintDef::new(id, &format!("Sprint {id}"), "future"));
    }
    world.page_sprints(50);

    let first = body(world.board_sprints("1", Some("active,future"), Some(0), None));
    let second = body(world.board_sprints("1", Some("active,future"), Some(50), None));

    assert_eq!(first["values"].as_array().unwrap().len(), 50);
    assert_eq!(first["isLast"], json!(false));
    assert_eq!(second["values"].as_array().unwrap().len(), 13);
    assert_eq!(second["isLast"], json!(true));
}

#[test]
fn a_required_sprint_shows_as_required_on_the_edit_screen() {
    let (mut world, key, sprint) = sprint_world();
    let required = |world: &World| {
        body(world.read_issue(&key, None, Some("editmeta")))["editmeta"]["fields"][&sprint]
            ["required"]
            .clone()
    };
    assert_eq!(required(&world), json!(false));

    world.require_on_edit("CASE", "Story", "cf[Sprint]");

    assert_eq!(required(&world), json!(true));
}

#[tokio::test]
async fn the_port_moves_are_recorded_and_can_be_refused() {
    let fake = FakeJira::mockup_world();
    let keys = vec!["CASE-1".to_owned()];

    fake.move_to_sprint(15, &keys).await.unwrap();
    fake.move_to_backlog(&keys).await.unwrap();
    fake.refuse_next(Call::MoveToSprint, 403);
    let refused = fake.move_to_sprint(15, &keys).await.unwrap_err();
    fake.revoke();
    let revoked = fake.move_to_backlog(&keys).await.unwrap_err();

    assert_eq!(refused.status_code(), Some(403));
    assert_eq!(revoked.status_code(), Some(401));
    let seen: Vec<(Call, String, String)> = fake
        .requests()
        .into_iter()
        .map(|call| (call.call, call.target, call.detail))
        .collect();
    assert_eq!(
        seen[0],
        (
            Call::MoveToSprint,
            "CASE-1".to_owned(),
            r#"15 {"issues":["CASE-1"]}"#.to_owned()
        )
    );
    assert_eq!(
        seen[1],
        (
            Call::MoveToBacklog,
            "CASE-1".to_owned(),
            r#"{"issues":["CASE-1"]}"#.to_owned()
        )
    );
}

#[tokio::test]
async fn a_renamed_level_one_type_shows_its_name_and_keeps_its_id() {
    let fake = FakeJira::mockup_world();
    let epic = scenario::saga_project(&fake);

    let types = fake.creatable_types("CASE1").await.unwrap();
    let saga = types.iter().find(|t| t.hierarchy_level == Some(1)).unwrap();
    let rows = fake
        .search_page(
            &IssueQuery::new(
                "CASE1",
                std::slice::from_ref(&saga.id),
                PortScope::OpenEpicRows,
            ),
            None,
        )
        .await
        .unwrap();

    assert_eq!(saga.name, "Saga");
    let mut keys: Vec<String> = rows.issues.into_iter().map(|row| row.key).collect();
    keys.sort();
    let mut expected = vec![epic.open, epic.with_children];
    expected.sort();
    assert_eq!(keys, expected);
}

#[tokio::test]
async fn unlevelled_creatable_types_keep_their_levels_in_the_project_types() {
    let fake = FakeJira::mockup_world();
    scenario::unlevelled_types(&fake, "CASE");

    let creatable = fake.creatable_types("CASE").await.unwrap();
    let levels = fake.project_issue_types("10000").await.unwrap();

    assert!(creatable.iter().all(|t| t.hierarchy_level.is_none()));
    assert_eq!(
        levels
            .iter()
            .filter(|t| t.hierarchy_level == Some(1))
            .count(),
        1
    );
}

#[tokio::test]
async fn a_withheld_level_one_type_is_still_a_type_of_the_project() {
    let fake = FakeJira::mockup_world();
    scenario::no_epic_type(&fake, "CASE");

    let creatable = fake.creatable_types("CASE").await.unwrap();
    let all = fake.project_issue_types("10000").await.unwrap();

    assert!(creatable.iter().all(|t| t.hierarchy_level != Some(1)));
    assert!(all.iter().any(|t| t.hierarchy_level == Some(1)));
}

#[tokio::test]
async fn the_epic_scenario_counts_a_foreign_child_out_of_its_project() {
    let fake = FakeJira::mockup_world();
    let epics = scenario::epics_in_case(&fake);
    let query = IssueQuery::under(
        "CASE",
        std::slice::from_ref(&epics.with_children),
        PortScope::Progress,
    );

    let page = fake.search_page(&query, None).await.unwrap();

    let mut keys: Vec<String> = page.issues.iter().map(|row| row.key.clone()).collect();
    keys.sort();
    let mut expected = epics.children.to_vec();
    expected.sort();
    assert_eq!(keys, expected);
    assert!(page.issues.iter().all(|row| {
        row.fields.parent.as_ref().map(|p| p.key.as_str()) == Some(epics.with_children.as_str())
    }));
}

#[tokio::test]
async fn a_forgotten_issue_answers_the_missing_issue_and_leaves_every_search() {
    let fake = FakeJira::mockup_world();
    let keys = scenario::navigation_records(&fake).case;
    let (epic, gone, kept) = (&keys.with_children, &keys.children[0], &keys.children[1]);

    scenario::forget_issue(&fake, gone);
    let under = IssueQuery::under("CASE", std::slice::from_ref(epic), PortScope::Children);
    let listed = fake.search_page(&under, None).await.unwrap();
    assert!(listed.issues.iter().all(|row| &row.key != gone));
    assert!(listed.issues.iter().any(|row| &row.key == kept));

    scenario::forget_issue(&fake, epic);
    let refusal = fake.with_world(|world| world.read_issue(epic, None, None).unwrap_err());
    assert_eq!(refusal.status, 404);
    assert_eq!(
        refusal.messages(),
        ["Issue does not exist or you do not have permission to see it."]
    );
    fake.with_world(|world| {
        assert_eq!(world.issue(kept).unwrap().parent.as_ref(), Some(epic));
    });
}

fn required_ids(world: &World, project: &str, type_name: &str) -> Vec<String> {
    screen_fields(world, project, type_name)
        .iter()
        .filter(|field| field["required"] == json!(true))
        .map(id_in)
        .collect()
}

#[test]
fn the_epic_create_records_serve_epic_name_by_its_schema_and_each_screen_of_the_story() {
    let fake = FakeJira::mockup_world();
    let records = scenario::epic_create_records(&fake);
    let name = records.epic_name_field.as_str();

    let required = fake.with_world(|w| screen_fields(w, "EPN", "Epic"));
    let named = required
        .iter()
        .find(|field| field["fieldId"] == json!(name))
        .unwrap();
    assert_eq!(named["required"], json!(true));
    assert_eq!(
        named["schema"]["custom"],
        json!("com.pyxis.greenhopper.jira:gh-epic-label")
    );
    let optional = fake.with_world(|w| screen(w, "EPO", "Epic"));
    assert!(optional.contains(&name.to_owned()));
    assert!(!fake.with_world(|w| required_ids(w, "EPO", "Epic").contains(&name.to_owned())));
    for project in ["CASE", "CASE1"] {
        let ids = fake.with_world(|w| screen(w, project, "Epic"));
        assert!(!ids.contains(&name.to_owned()));
    }
    let without = fake.with_world(|w| screen(w, "EPD", "Epic"));
    assert!(!without.contains(&"description".to_owned()));
    assert!(without.contains(&"priority".to_owned()));
    assert_eq!(
        fake.with_world(|w| screen(w, "EPR", "Epic")),
        [
            "summary",
            "issuetype",
            "project",
            "description",
            "reporter",
            "duedate",
            "priority",
            "labels"
        ]
    );
    assert_eq!(
        fake.with_world(|w| required_ids(w, "EPR", "Epic")),
        ["summary", "issuetype", "project", "reporter", "duedate"]
    );
    let ops = fake.with_world(|w| required_ids(w, "OPS", "Epic"));
    assert!(ops.contains(&records.affected_service_field));
}

#[tokio::test]
async fn the_attach_records_hold_every_kind_of_candidate_and_the_rest_in_both_styles() {
    let fake = FakeJira::mockup_world();
    let records = scenario::attach_records(&fake);

    for (project, held) in [("CASE", &records.case), ("CASE1", &records.case1)] {
        let types = fake.creatable_types(project).await.unwrap();
        let standard: Vec<String> = types
            .iter()
            .filter(|kind| kind.hierarchy_level == Some(0) && !kind.subtask)
            .map(|kind| kind.id.clone())
            .collect();
        let query = IssueQuery::new(project, &standard, PortScope::Candidates);
        fake.clear_requests();

        let page = fake.search_page(&query, None).await.unwrap();

        let seen: Vec<Call> = fake.requests().into_iter().map(|seen| seen.call).collect();
        assert_eq!(seen, [Call::SearchCandidates]);
        let keys: Vec<&str> = page.issues.iter().map(|row| row.key.as_str()).collect();
        let mut open: Vec<&str> = held
            .first_children
            .iter()
            .take(2)
            .chain(&held.second_children)
            .chain(&held.loose)
            .chain([&held.unknown_category, &held.missing_category])
            .map(String::as_str)
            .collect();
        open.sort_by_key(|key| key.rsplit('-').next().unwrap().parse::<u32>().unwrap());
        assert_eq!(keys, open, "{project}");
        let category = |key: &str| {
            page.issues
                .iter()
                .find(|row| row.key == key)
                .unwrap()
                .fields
                .status
                .status_category
                .as_ref()
                .map(|category| category.key.clone())
        };
        assert_eq!(category(&held.unknown_category).as_deref(), Some("mystery"));
        assert_eq!(category(&held.missing_category), None);
    }
    let creatable = fake.creatable_types("ATN").await.unwrap();
    let ids: Vec<String> = creatable
        .iter()
        .filter(|kind| kind.hierarchy_level == Some(0))
        .map(|kind| kind.id.clone())
        .collect();
    let page = fake
        .search_page(&IssueQuery::new("ATN", &ids, PortScope::Candidates), None)
        .await
        .unwrap();
    assert_eq!(page.issues.len(), 1);
    assert_eq!(page.issues[0].key, records.nothing_child);
}

#[test]
fn the_loose_tasks_scenario_adds_open_tasks_and_removes_nothing() {
    let fake = FakeJira::mockup_world();
    let before = fake.with_world(|w| w.issues.len());

    scenario::apply(&fake, "loose-tasks=CASE:1200").unwrap();

    assert_eq!(fake.with_world(|w| w.issues.len()), before + 1200);
    assert!(scenario::apply(&fake, "loose-tasks=CASE").is_err());
    assert!(scenario::apply(&fake, "attach").is_ok());
}

#[test]
fn the_child_create_records_drop_parent_from_some_screens_and_require_it_on_another() {
    let fake = FakeJira::mockup_world();
    let records = scenario::child_create_records(&fake);
    let holds = |project: &str, type_name: &str| {
        fake.with_world(|w| screen(w, project, type_name))
            .contains(&"parent".to_owned())
    };

    assert!(!holds("CHP", "Bug"));
    assert!(holds("CHP", "Story"));
    assert!(holds("CHP", "Task"));
    for type_name in ["Bug", "Story", "Task"] {
        assert!(!holds("CHN", type_name), "{type_name}");
    }
    assert!(
        fake.with_world(|w| required_ids(w, "CHR", "Story"))
            .contains(&"parent".to_owned())
    );
    assert!(
        !fake
            .with_world(|w| required_ids(w, "CHP", "Story"))
            .contains(&"parent".to_owned())
    );
    for epic in [
        &records.partly_epic,
        &records.nowhere_epic,
        &records.required_epic,
    ] {
        let children = fake.with_world(|w| {
            w.issues
                .iter()
                .filter(|issue| issue.parent.as_deref() == Some(epic.as_str()))
                .count()
        });
        assert_eq!(children, 0, "{epic}");
    }
}

#[tokio::test]
async fn a_row_read_for_the_issue_row_fields_answers_the_parent_and_type() {
    let fake = FakeJira::mockup_world();
    fake.clear_requests();

    let row = fake.read_row("CASE-3", &ROW_FIELDS).await.unwrap();

    assert!(row.fields.issuetype.is_some(), "{row:?}");
    let seen: Vec<Call> = fake.requests().into_iter().map(|seen| seen.call).collect();
    assert_eq!(seen, [Call::ReadRow]);
}

fn edit_screen_ids(world: &World, key: &str) -> Vec<String> {
    let read = body(world.read_issue(key, Some("*all"), Some("editmeta")));
    read["editmeta"]["fields"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect()
}

fn offered_targets(world: &World, key: &str) -> Vec<String> {
    offered(world, key)
        .iter()
        .map(|offer| offer["to"]["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn an_issues_own_edit_screen_lists_its_fields_and_refuses_the_others() {
    let mut world = World::mockup();
    let shared = edit_screen_ids(&world, "CASE-2");
    world.set_issue_screen("CASE-1", &["summary!", "duedate"]);

    assert_eq!(edit_screen_ids(&world, "CASE-1"), ["summary", "duedate"]);
    assert_eq!(edit_screen_ids(&world, "CASE-2"), shared);
    let refusal = world
        .edit_issue("CASE-1", &json!({"fields": {"labels": ["a"]}}))
        .unwrap_err();
    assert_eq!(refusal.status, 400);
    assert!(refusal.body["errors"]["labels"].is_string(), "{refusal:?}");
    world
        .edit_issue("CASE-1", &json!({"fields": {"duedate": "2026-12-18"}}))
        .unwrap();
    let kept = body(world.read_issue("CASE-1", Some("*all"), None));
    assert_eq!(kept["fields"]["duedate"], json!("2026-12-18"));
}

#[test]
fn an_issues_own_flow_offers_only_the_moves_from_its_status() {
    let mut world = World::mockup();
    world.set_issue_flow("CASE-1", &scenario::CHAIN);
    let ids: Vec<(String, String)> = body(world.transitions("CASE-2"))["transitions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|offer| {
            (
                offer["to"]["name"].as_str().unwrap().to_owned(),
                offer["id"].as_str().unwrap().to_owned(),
            )
        })
        .collect();

    assert_eq!(offered_targets(&world, "CASE-1"), ["In Progress"]);
    let done = ids.iter().find(|(name, _)| name == "Done").unwrap();
    let refusal = world.run_transition("CASE-1", &done.1).unwrap_err();
    assert_eq!(refusal.status, 400);
    world.run_transition("CASE-1", "21").unwrap();
    assert_eq!(offered_targets(&world, "CASE-1"), ["Done"]);
    world.run_transition("CASE-1", &done.1).unwrap();
    assert_eq!(offered_targets(&world, "CASE-1"), ["In Progress"]);
}

#[test]
fn the_pair_screen_asks_resolution_then_fix_versions() {
    let fake = FakeJira::mockup_world();
    fake.screen("Done", ScreenKind::RequiredPair);
    let list = fake.with_world(|w| body(w.transitions("CASE-1")));
    let done = list["transitions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["to"]["name"] == json!("Done"))
        .unwrap()
        .clone();
    let names: Vec<&str> = done["fields"]
        .as_object()
        .unwrap()
        .values()
        .map(|field| field["name"].as_str().unwrap())
        .collect();

    assert_eq!(names, ["Resolution", "Fix versions"]);
    assert_eq!(done["fields"]["fixVersions"]["required"], json!(true));
    assert_eq!(
        done["fields"]["fixVersions"]["hasDefaultValue"],
        json!(false)
    );
}

#[test]
fn the_epic_edit_records_hold_the_storys_screens_and_values_in_both_projects() {
    let fake = FakeJira::mockup_world();
    let records = scenario::epic_edit_records(&fake);
    fake.with_world(|world| {
        for project in [&records.case, &records.case1] {
            let ids = |key: &str| edit_screen_ids(world, key);
            let held = |key: &str| body(world.read_issue(key, Some("*all"), Some("names")));
            let named = |key: &str| -> Vec<String> {
                let read = body(world.read_issue(key, Some("*all"), Some("editmeta")));
                read["editmeta"]["fields"]
                    .as_object()
                    .unwrap()
                    .values()
                    .map(|field| field["name"].as_str().unwrap().to_owned())
                    .collect()
            };
            assert_eq!(
                named(&project.full),
                [
                    "Summary",
                    "Description",
                    "Reporter",
                    "Priority",
                    "Assignee",
                    "Labels",
                    "Acceptance criteria",
                    "Environment",
                    "Due date",
                    "Reviewer",
                ]
            );
            assert_eq!(
                ids(&project.lean),
                ["summary", "description", "reporter", "duedate"]
            );
            assert_eq!(
                named(&project.valued),
                [
                    "Summary",
                    "Description",
                    "Reporter",
                    "Priority",
                    "Assignee",
                    "Labels",
                    "Due date",
                    "Story Points",
                ]
            );
            let valued = held(&project.valued);
            assert_eq!(valued["fields"]["duedate"], json!("2026-12-18"));
            assert_eq!(held(&project.bare)["fields"]["description"], Value::Null);
            assert_eq!(
                Some(held(&project.locked)["fields"]["description"].clone()),
                descriptions::document("panel_table_image")
            );
            let cascade = held(&project.cascade);
            assert!(
                cascade["fields"]
                    .as_object()
                    .unwrap()
                    .values()
                    .any(|value| value["child"]["value"] == json!("Handover")),
                "{cascade}"
            );
            let sprinted = held(&project.sprinted);
            assert!(
                sprinted["fields"]
                    .as_object()
                    .unwrap()
                    .values()
                    .any(|value| value[0]["id"] == json!(14)),
                "{sprinted}"
            );
            let child = held(&project.child);
            assert_eq!(child["fields"]["parent"]["key"], json!(project.full));
            assert_eq!(offered_targets(world, &project.chain), ["In Progress"]);
        }
        let saga = body(world.read_issue(&records.case1.plain, Some("issuetype"), None));
        assert_eq!(saga["fields"]["issuetype"]["name"], json!("Saga"));
    });
}

#[test]
fn the_served_ops_epic_screen_stays_without_the_added_record() {
    let served = FakeJira::mockup_world();
    let recorded = FakeJira::mockup_world();
    let records = scenario::epic_create_records(&recorded);

    let plain = served.with_world(|w| screen(w, "OPS", "Epic"));
    let added = recorded.with_world(|w| screen(w, "OPS", "Epic"));

    assert!(!plain.contains(&records.affected_service_field));
    assert!(added.contains(&records.affected_service_field));
}

#[test]
fn an_epic_without_a_required_epic_name_is_refused_under_its_id() {
    let fake = FakeJira::mockup_world();
    let records = scenario::epic_create_records(&fake);
    let make = |extra: Option<(&str, &str)>| {
        let mut fields =
            json!({"project": {"key": "EPN"}, "issuetype": {"name": "Epic"}, "summary": "Named"});
        if let Some((id, value)) = extra {
            fields[id] = json!(value);
        }
        fake.with_world(|w| w.create_issue(&json!({ "fields": fields })))
    };

    let refusal = make(None).unwrap_err();

    assert_eq!(refusal.status, 400);
    assert_eq!(refusal.fields()[0].0, records.epic_name_field);
    assert_eq!(
        make(Some((&records.epic_name_field, "Named")))
            .unwrap()
            .status,
        201
    );
}

#[test]
fn a_saga_named_project_lists_a_level_one_saga_with_the_portal_epic_fields() {
    let fake = FakeJira::mockup_world();
    scenario::saga_named(&fake);

    let types = fake.with_world(|w| body(w.creatable_types("CASE1", None, None)));
    let level_one: Vec<&str> = types["issueTypes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|kind| kind["hierarchyLevel"] == json!(1))
        .map(|kind| kind["name"].as_str().unwrap())
        .collect();
    assert_eq!(level_one, ["Saga"]);
    assert_eq!(
        fake.with_world(|w| screen(w, "CASE1", "Saga"))[4..8],
        ["reporter", "assignee", "labels", "duedate"]
    );
}

#[test]
fn the_epic_create_scenario_applies_by_name() {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "epic-create").unwrap();

    assert_eq!(fake.with_world(|w| screen(w, "EPR", "Epic")).len(), 8);
}

#[tokio::test]
async fn a_lost_create_makes_the_issue_and_answers_unreachable_once() {
    let fake = FakeJira::mockup_world();
    let mut issue = creating("Made then dropped");
    issue.type_id = task_id(&fake, "CASE").await;
    let before = fake.with_world(|w| w.issues.len());
    fake.lose_next(Call::CreateIssue);

    let error = fake.create_issue(&issue).await.unwrap_err();

    assert_eq!(error, JiraError::Unreachable);
    assert_eq!(fake.with_world(|w| w.issues.len()), before + 1);
    assert!(fake.create_issue(&issue).await.is_ok());
    assert_eq!(fake.with_world(|w| w.issues.len()), before + 2);
}

#[tokio::test]
async fn a_row_read_is_its_own_call_with_the_fields_it_asked_for() {
    let fake = FakeJira::mockup_world();
    fake.clear_requests();

    let row = fake.read_row("CASE-1", &EPIC_ROW_FIELDS).await.unwrap();

    assert_eq!(row.key, "CASE-1");
    assert_eq!(row.fields.status.name, "To Do");
    assert_ne!(row.fields.updated, "");
    let seen: Vec<(Call, String)> = fake
        .requests()
        .into_iter()
        .map(|seen| (seen.call, seen.detail))
        .collect();
    assert_eq!(
        seen,
        [(Call::ReadRow, "summary,status,assignee,updated".to_owned())]
    );
}

fn status_ids(world: &World, board: &str, names: &[&str]) -> Vec<String> {
    let configuration = body(world.board_configuration(board));
    let columns = configuration["columnConfig"]["columns"].as_array().unwrap();
    names
        .iter()
        .flat_map(|name| {
            columns
                .iter()
                .find(|column| column["name"] == json!(name))
                .unwrap()["statuses"]
                .as_array()
                .unwrap()
                .iter()
                .map(|status| status["id"].as_str().unwrap().to_owned())
        })
        .collect()
}

fn board_list(world: &mut World, board: &str, jql: &str, size: u32, token: Option<&str>) -> Value {
    body(world.board_issues(
        board,
        &PageAsk {
            text: Some(jql),
            max_results: Some(size),
            fields: &["summary".to_owned()],
            token,
        },
    ))
}

fn statuses_clause(world: &World, board: &str, names: &[&str]) -> String {
    format!("status in ({})", status_ids(world, board, names).join(", "))
}

#[test]
fn a_board_lists_its_statuses_in_rank_order_whatever_the_priority_or_key() {
    let fake = FakeJira::mockup_world();
    scenario::board_rank(&fake);
    fake.with_world(|world| {
        let jql = statuses_clause(world, "2", &["To Do"]);
        assert_eq!(
            keys(&board_list(world, "2", &jql, 100, None)),
            ["CASE1-1", "CASE1-2", "CASE1-3"]
        );

        world.rank_before("CASE1-3", "CASE1-1");

        assert_eq!(
            keys(&board_list(world, "2", &jql, 100, None)),
            ["CASE1-3", "CASE1-1", "CASE1-2"]
        );
    });
}

#[test]
fn a_board_list_narrows_by_status_ids_and_by_parent() {
    let mut world = World::mockup();
    let epic = world.add_issue("CASE1", "Epic", "Portal", "Backlog", "Medium");
    let doing = world.add_issue("CASE1", "Task", "Doing", "In Progress", "Medium");
    let under = world.add_issue("CASE1", "Task", "Under", "To Do", "Medium");
    world.issue_mut(&under).unwrap().parent = Some(epic.clone());

    let in_progress = statuses_clause(&world, "2", &["In Progress"]);
    let visible = statuses_clause(&world, "2", &["To Do", "In Progress", "Done"]);
    let one_column = board_list(&mut world, "2", &in_progress, 100, None);
    let under_epic = board_list(
        &mut world,
        "2",
        &format!("{visible} AND parent = {epic}"),
        100,
        None,
    );
    let unasked = body(world.board_issues(
        "2",
        &PageAsk {
            ..PageAsk::default()
        },
    ));

    assert_eq!(keys(&one_column), std::slice::from_ref(&doing));
    assert_eq!(keys(&under_epic), std::slice::from_ref(&under));
    assert_eq!(keys(&unasked), [doing, under]);
}

#[test]
fn a_board_list_pages_by_token_and_refuses_a_token_it_never_gave() {
    let mut world = World::mockup();
    for at in 1..=3 {
        world.add_issue("OPS", "Task", &format!("Page {at}"), "To Do", "Medium");
    }
    let jql = statuses_clause(&world, "3", &["To Do"]);

    let first = board_list(&mut world, "3", &jql, 2, None);
    let token = first["nextPageToken"].as_str().unwrap().to_owned();
    let second = board_list(&mut world, "3", &jql, 2, Some(&token));
    let foreign = world
        .board_issues(
            "3",
            &PageAsk {
                text: Some(&jql),
                max_results: Some(2),
                token: Some("not-a-page-token"),
                ..PageAsk::default()
            },
        )
        .unwrap_err();
    let other_jql = world
        .board_issues(
            "3",
            &PageAsk {
                text: Some("status in (1)"),
                max_results: Some(2),
                token: Some(&token),
                ..PageAsk::default()
            },
        )
        .unwrap_err();

    assert_eq!(keys(&first), ["OPS-1", "OPS-2"]);
    assert_eq!(first["isLast"], json!(false));
    assert_eq!(keys(&second), ["OPS-3", "OPS-4"]);
    assert_eq!(second["isLast"], json!(true));
    assert!(second.get("nextPageToken").is_none());
    assert_eq!(foreign.status, 400);
    assert_eq!(other_jql.status, 400);
}

#[test]
fn an_unknown_board_refuses_its_list_and_configuration_with_404() {
    let mut world = World::mockup();

    let list = world
        .board_issues(
            "77",
            &PageAsk {
                ..PageAsk::default()
            },
        )
        .unwrap_err();
    let configuration = world.board_configuration("77").unwrap_err();

    assert_eq!(list.status, 404);
    assert_eq!(configuration.status, 404);
}

#[test]
fn set_boards_lists_none_several_or_a_scrum_board_first() {
    let mut world = World::mockup();

    world.set_boards("CASE1", Vec::new());
    let none = body(world.boards(Some("CASE1"), None, None));
    world.set_boards(
        "CASE1",
        vec![
            BoardDef::new(40, "Sprints", "scrum", &[("To Do", &["To Do"])]),
            BoardDef::new(41, "Flow", "simple", &[("To Do", &["To Do"])]),
        ],
    );
    let two = body(world.boards(Some("CASE1"), None, None));

    assert_eq!(none["values"], json!([]));
    assert_eq!(
        two["values"],
        json!([
            {"id": 40, "name": "Sprints", "type": "scrum"},
            {"id": 41, "name": "Flow", "type": "simple"},
        ])
    );
    assert_eq!(
        world.board_def(41).map(|board| board.kind),
        Some("simple".to_owned())
    );
    assert_eq!(
        world
            .board_sprints("41", None, None, None)
            .unwrap_err()
            .status,
        400
    );
    assert!(world.board_sprints("40", None, None, None).is_ok());
    assert_eq!(world.board_configuration("2").unwrap_err().status, 404);
}

#[test]
fn a_set_board_holds_columns_with_several_statuses_or_none_and_its_sub_query() {
    let mut world = World::mockup();
    let mut board = BoardDef::new(
        50,
        "Mixed",
        "kanban",
        &[
            ("Backlog", &[]),
            ("Active", &["To Do", "In Progress"]),
            ("Empty", &[]),
        ],
    );
    board.sub_query = Some("labels != hidden".to_owned());
    world.set_boards("OPS", vec![board]);

    let configuration = body(world.board_configuration("50"));

    let columns = configuration["columnConfig"]["columns"].as_array().unwrap();
    assert_eq!(columns[0]["statuses"], json!([]));
    assert_eq!(columns[1]["statuses"].as_array().unwrap().len(), 2);
    assert_eq!(columns[2]["statuses"], json!([]));
    assert_eq!(
        configuration["subQuery"]["query"],
        json!("labels != hidden")
    );
}

#[test]
fn the_board_list_ignores_the_sub_filter_as_jira_does_unless_the_jql_asks_it() {
    let mut world = World::mockup();
    let hidden = world.add_issue("OPS", "Task", "Hidden", "To Do", "Medium");
    world.issue_mut(&hidden).unwrap().labels = vec!["hidden".to_owned()];
    let mut board = BoardDef::new(3, "OPS board", "kanban", &[("To Do", &["To Do"])]);
    board.sub_query = Some("labels != hidden".to_owned());
    world.set_boards("OPS", vec![board]);
    let statuses = statuses_clause(&world, "3", &["To Do"]);

    let plain = board_list(&mut world, "3", &statuses, 100, None);
    let asked = board_list(
        &mut world,
        "3",
        &format!("{statuses} AND (labels != hidden)"),
        100,
        None,
    );

    assert_eq!(keys(&plain), ["OPS-1".to_owned(), hidden]);
    assert_eq!(keys(&asked), ["OPS-1"]);
}

#[test]
fn the_cap_scenario_ranks_ops_1250_issues_in_key_order() {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "board-cap").unwrap();
    fake.with_world(|world| {
        let jql = statuses_clause(world, "3", &["To Do"]);
        let listed = keys(&board_list(world, "3", &jql, 5_000, None));
        assert_eq!(listed.len(), 1_250);
        assert_eq!(listed[0], "OPS-1");
        assert_eq!(listed[999], "OPS-1000");
        assert_eq!(listed[1_249], "OPS-1250");
    });
}

#[tokio::test]
async fn the_port_reads_a_board_configuration_and_its_list() {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "board-rank").unwrap();

    let configuration = fake.board_configuration(2).await.unwrap();
    let query = BoardIssueQuery {
        clauses: Vec::new(),
        list: CardList::Board {
            board_id: 2,
            sub_query: configuration.sub_query,
        },
        status_ids: configuration.columns[1].status_ids.clone(),
    };
    let page = fake.board_issues_page(&query, None).await.unwrap();

    let listed: Vec<&str> = page.issues.iter().map(|row| row.key.as_str()).collect();
    assert_eq!(listed, ["CASE1-1", "CASE1-2", "CASE1-3"]);
    assert_eq!(page.issues[0].fields.priority.as_ref().unwrap().name, "Low");
    let calls: Vec<(Call, String)> = fake
        .requests()
        .into_iter()
        .map(|request| (request.call, request.detail))
        .collect();
    assert_eq!(
        calls,
        [
            (Call::BoardConfiguration, String::new()),
            (Call::BoardIssues, query.jql()),
        ]
    );
}

fn sprint_list(world: &mut World, jql: &str, size: u32, token: Option<&str>) -> Value {
    body(world.sprint_issues(
        "14",
        &PageAsk {
            text: Some(jql),
            max_results: Some(size),
            fields: &["summary".to_owned()],
            token,
        },
    ))
}

fn case_clause(world: &World) -> String {
    format!(
        "project = CASE AND {}",
        statuses_clause(world, "1", &["To Do", "In Progress", "In Review", "Done"])
    )
}

#[test]
fn a_sprint_list_keeps_rank_order_against_creation_order() {
    let fake = FakeJira::mockup_world();
    let mix = scenario::sprint_mix(&fake, None);
    fake.with_world(|world| {
        let jql = case_clause(world);
        assert_eq!(keys(&sprint_list(world, &jql, 100, None)), mix.keys[..5]);

        world.rank_before(&mix.keys[2], &mix.keys[0]);

        assert_eq!(
            keys(&sprint_list(world, &jql, 100, None))[..3],
            [
                mix.keys[2].clone(),
                mix.keys[0].clone(),
                mix.keys[1].clone()
            ]
        );
    });
}

#[test]
fn a_sprint_list_narrows_by_project_and_status_and_leaves_out_other_sprints() {
    let fake = FakeJira::mockup_world();
    let mix = scenario::sprint_mix(&fake, None);
    let foreign = scenario::add_issue(&fake, "OPS", "Task", "Borrowed", "To Do");
    scenario::in_sprint(&fake, &foreign, 14);
    fake.with_world(|world| {
        let jql = case_clause(world);
        let to_do = format!(
            "project = CASE AND {}",
            statuses_clause(world, "1", &["To Do"])
        );

        assert_eq!(keys(&sprint_list(world, &jql, 100, None)), mix.keys[..5]);
        assert_eq!(keys(&sprint_list(world, &to_do, 100, None)), mix.keys[..3]);
    });
}

#[test]
fn a_sprint_list_pages_by_token_and_refuses_a_token_it_never_gave() {
    let fake = FakeJira::mockup_world();
    let made = scenario::sprint_cap(&fake, 3);
    fake.with_world(|world| {
        let jql = case_clause(world);
        let first = sprint_list(world, &jql, 2, None);
        let token = first["nextPageToken"].as_str().unwrap().to_owned();
        let second = sprint_list(world, &jql, 2, Some(&token));
        let foreign = world
            .sprint_issues(
                "14",
                &PageAsk {
                    text: Some(&jql),
                    max_results: Some(2),
                    token: Some("not-a-page-token"),
                    ..PageAsk::default()
                },
            )
            .unwrap_err();

        assert_eq!(keys(&first), made[..2]);
        assert_eq!(keys(&second), made[2..]);
        assert_eq!(second["isLast"], json!(true));
        assert_eq!(foreign.status, 400);
    });
}

#[test]
fn two_active_sprints_list_in_the_order_the_sprints_stand_in() {
    let fake = FakeJira::mockup_world();
    scenario::set_sprint(&fake, 15, "active", Some("2027-01-01T12:00:00.000Z"));
    fake.with_world(|world| {
        let listed = body(world.board_sprints("1", Some("active"), Some(0), None));
        let ids: Vec<u64> = listed["values"]
            .as_array()
            .unwrap()
            .iter()
            .map(|sprint| sprint["id"].as_u64().unwrap())
            .collect();

        assert_eq!(ids, [14, 15]);
        assert_eq!(
            listed["values"][1]["endDate"],
            json!("2027-01-01T12:00:00.000Z")
        );
    });
}

#[tokio::test]
async fn the_port_reads_a_sprint_list_under_its_own_call() {
    let fake = FakeJira::mockup_world();
    let mix = scenario::sprint_mix(&fake, None);
    let configuration = fake.board_configuration(1).await.unwrap();
    let query = BoardIssueQuery {
        clauses: Vec::new(),
        list: CardList::Sprint {
            sprint_id: 14,
            project_key: "CASE".to_owned(),
        },
        status_ids: configuration.columns[0].status_ids.clone(),
    };

    let sprints = fake
        .board_sprints(1, SprintStates::Active, 0)
        .await
        .unwrap();
    let page = fake.board_issues_page(&query, None).await.unwrap();

    assert_eq!(sprints.values.len(), 1);
    let listed: Vec<&str> = page.issues.iter().map(|row| row.key.as_str()).collect();
    assert_eq!(listed, mix.keys[..3]);
    assert_eq!(page.issues[0].fields.parent.as_ref().unwrap().key, mix.epic);
    let calls: Vec<(Call, String)> = fake
        .requests()
        .into_iter()
        .skip(1)
        .map(|request| (request.call, request.detail))
        .collect();
    assert_eq!(
        calls,
        [
            (Call::Sprints, "state=active&startAt=0".to_owned()),
            (Call::SprintIssues, query.jql()),
        ]
    );
}

fn board_names(page: &Value) -> Vec<(u64, String, String)> {
    page["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|board| {
            (
                board["id"].as_u64().unwrap(),
                board["name"].as_str().unwrap().to_owned(),
                board["type"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn squad_board(id: u64, name: &str, kind: &str) -> (u64, String, String) {
    (id, name.to_owned(), kind.to_owned())
}

#[test]
fn multi_lists_its_three_boards_in_order_whole_and_by_page() {
    let world = World::mockup();
    let expected = [
        squad_board(4, "MULTI scrum", "scrum"),
        squad_board(5, "MULTI flow", "kanban"),
        squad_board(6, "MULTI lite", "kanban"),
    ];

    let whole = body(world.boards(Some("MULTI"), None, None));
    assert_eq!(board_names(&whole), expected);
    assert_eq!(whole["isLast"], json!(true));
    assert_eq!(whole["total"], json!(3));

    for (start, board) in (0_u32..).zip(&expected) {
        let page = body(world.boards(Some("MULTI"), Some(start), Some(1)));
        assert_eq!(board_names(&page), std::slice::from_ref(board));
        assert_eq!(page["startAt"], json!(start));
        assert_eq!(page["maxResults"], json!(1));
        assert_eq!(page["isLast"], json!(start == 2), "start {start}");
    }

    let past = body(world.boards(Some("MULTI"), Some(3), Some(1)));
    assert_eq!(past["values"], json!([]));
    assert_eq!(past["isLast"], json!(true));

    let two = body(world.boards(Some("MULTI"), Some(0), Some(2)));
    assert_eq!(two["isLast"], json!(false));
    let rest = body(world.boards(Some("MULTI"), Some(2), Some(2)));
    assert_eq!(board_names(&rest), expected[2..]);
}

#[test]
fn a_page_size_setting_pages_a_board_list_the_client_did_not_size() {
    let mut world = World::mockup();
    world.page_boards(1);

    let first = body(world.boards(Some("MULTI"), None, None));

    assert_eq!(first["values"].as_array().unwrap().len(), 1);
    assert_eq!(first["isLast"], json!(false));
}

#[test]
fn each_squad_board_holds_its_own_columns_in_order() {
    let world = World::mockup();
    let columns = |id: &str| -> Vec<(String, usize)> {
        body(world.board_configuration(id))["columnConfig"]["columns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|column| {
                (
                    column["name"].as_str().unwrap().to_owned(),
                    column["statuses"].as_array().unwrap().len(),
                )
            })
            .collect()
    };
    let named = |pairs: &[(&str, usize)]| -> Vec<(String, usize)> {
        pairs
            .iter()
            .map(|(name, count)| ((*name).to_owned(), *count))
            .collect()
    };

    assert_eq!(
        columns("4"),
        named(&[("To Do", 1), ("In Progress", 1), ("Done", 1)])
    );
    assert_eq!(
        columns("5"),
        named(&[
            ("Backlog", 1),
            ("Selected", 1),
            ("Doing", 1),
            ("Shipped", 1)
        ])
    );
    assert_eq!(columns("6"), named(&[("Queue", 2), ("Closed", 1)]));
}

#[test]
fn each_board_names_its_own_filter() {
    let world = World::mockup();

    let filters: Vec<String> = ["1", "4", "5", "6"]
        .iter()
        .map(|id| {
            body(world.board_configuration(id))["filter"]["id"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();

    assert_eq!(filters, ["10000", "10020", "20005", "20006"]);
}

#[test]
fn only_the_scrum_board_of_multi_has_a_dated_active_sprint() {
    let world = World::mockup();

    let active = body(world.board_sprints("4", Some("active"), Some(0), None));

    assert_eq!(active["values"][0]["name"], json!("MULTI Sprint 1"));
    assert!(active["values"][0]["startDate"].is_string());
    assert!(active["values"][0]["endDate"].is_string());
    assert_eq!(active["values"].as_array().unwrap().len(), 1);
    for kanban in ["5", "6"] {
        assert_eq!(
            world
                .board_sprints(kanban, Some("active"), Some(0), None)
                .unwrap_err()
                .status,
            400
        );
    }
}

#[test]
fn each_squad_board_draws_its_own_cards_over_one_set_of_tasks() {
    let fake = FakeJira::mockup_world();
    let mix = scenario::multi_mix(&fake);
    let summaries = ["summary".to_owned()];
    let listed = |board: &str| {
        keys(&fake.with_world(|w| {
            body(w.board_issues(
                board,
                &PageAsk {
                    fields: &summaries,
                    ..PageAsk::default()
                },
            ))
        }))
    };
    let sprint = fake.with_world(|w| {
        keys(&body(w.sprint_issues(
            "101",
            &PageAsk {
                fields: &summaries,
                ..PageAsk::default()
            },
        )))
    });

    assert_eq!(
        sprint,
        [mix.ready.clone(), mix.doing.clone(), mix.shipped.clone()]
    );
    assert_eq!(
        listed("5"),
        [
            mix.ready.clone(),
            mix.doing.clone(),
            mix.shipped.clone(),
            mix.loose.clone()
        ]
    );
    assert_eq!(listed("6"), [mix.queued, mix.ready, mix.shipped]);
}

#[tokio::test]
async fn multi_offers_a_task_and_an_epic_and_starts_a_task_in_to_do() {
    let fake = FakeJira::mockup_world();
    let types: Vec<String> = fake
        .creatable_types("MULTI")
        .await
        .unwrap()
        .into_iter()
        .map(|kind| kind.name)
        .collect();
    let key = fake.with_world(|w| w.add_issue("MULTI", "Task", "New", "To Do", "Medium"));
    let (initial, projects) = fake.with_world(|w| {
        (
            w.initial_status("MULTI"),
            body(w.search_projects(None, None, Some("name"))),
        )
    });

    assert_eq!(types, ["Task", "Epic"]);
    assert_eq!(initial, "To Do");
    assert_eq!(projects["values"][3]["key"], json!("MULTI"));
    assert_eq!(key, "MULTI-1");
}

#[test]
fn the_squad_settings_close_the_sprint_break_a_board_and_break_the_list() {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "multi-no-sprint").unwrap();
    scenario::apply(&fake, "board-unreadable=MULTI lite").unwrap();
    scenario::apply(&fake, "board-list-fails=MULTI").unwrap();

    fake.with_world(|w| {
        let active = body(w.board_sprints("4", Some("active"), Some(0), None));
        assert_eq!(active["values"], json!([]));
        assert_eq!(w.board_configuration("6").unwrap_err().status, 404);
        assert!(w.board_configuration("5").is_ok());
        assert_eq!(w.boards(Some("MULTI"), None, None).unwrap_err().status, 500);
        assert!(w.boards(Some("CASE"), None, None).is_ok());
    });

    scenario::board_unreadable(&fake, "MULTI lite", false).unwrap();
    scenario::board_list_fails(&fake, "MULTI", false);
    fake.with_world(|w| {
        assert!(w.board_configuration("6").is_ok());
        assert!(w.boards(Some("MULTI"), None, None).is_ok());
    });
}

#[test]
fn the_sprint_settings_state_sprints_boards_ages_and_people() {
    let fake = FakeJira::mockup_world();
    for spec in [
        "sprint=14:Sprint 14:active:-:2027-12-11:-",
        "sprint=17:Sprint 17:active:2026-11-16:-:",
        "in-sprint=CASE-1:17",
        "assigned=CASE-1:Ana Ruiz",
        "updated-ago=CASE-1:7500",
        "no-board=OPS",
    ] {
        scenario::apply(&fake, spec).unwrap();
    }

    fake.with_world(|w| {
        let active = body(w.board_sprints("1", Some("active"), None, None));
        let listed = &active["values"];
        assert_eq!(listed[0]["endDate"], json!("2027-12-11T00:30:00.000Z"));
        assert_eq!(listed[0].get("startDate"), None);
        assert_eq!(listed[0].get("goal"), None);
        assert_eq!(listed[1]["name"], json!("Sprint 17"));
        assert_eq!(listed[1]["goal"], json!(""));
        assert!(w.issue("CASE-1").unwrap().assignee.is_some());
        assert_eq!(body(w.boards(Some("OPS"), None, None))["values"], json!([]));
    });
}

#[test]
fn an_unmapped_sprint_issue_has_a_status_no_column_holds() {
    let fake = FakeJira::mockup_world();
    for spec in [
        "board-filter",
        "large-section=CASE:Sprint 14:0",
        "sprint-unmapped",
    ] {
        scenario::apply(&fake, spec).unwrap();
    }

    fake.with_world(|w| {
        let columns = body(w.board_configuration("1"))["columnConfig"]["columns"].clone();
        let named: Vec<_> = columns
            .as_array()
            .unwrap()
            .iter()
            .map(|each| each["name"].clone())
            .collect();
        assert!(!named.contains(&json!("Blocked")), "{named:?}");
        assert_eq!(w.issue("CASE-13").unwrap().summary, "Waiting on the vendor");
    });
}

#[test]
fn a_scenario_that_names_an_unknown_board_or_project_is_rejected() {
    let fake = FakeJira::mockup_world();
    for (spec, needle) in [
        ("board-unreadable=Nowhere", "no board"),
        ("board-unreadable", "needs"),
        ("board-list-fails=NOPE", "project"),
        ("multi-no-sprint=1", "takes no"),
        ("sprint-unmapped=CASE", "takes no"),
        ("sprint=14:Sprint 14", "needs"),
        ("sprint=14:Sprint 14:open:-:-:-", "bad state"),
        ("sprint=14:Sprint 14:active:-:soon:-", "bad day"),
        ("in-sprint=CASE-1:99", "no sprint"),
        ("assigned=CASE-1:Nobody", "no person"),
        ("sprints-refused=Nowhere:500", "no board"),
        ("configuration-refused=CASE board:200", "bad status"),
        ("updated-ago=CASE-1:old", "bad seconds"),
        ("myself-refused=200", "bad status"),
        ("projects-refused", "needs"),
        ("open-page-waits=CASE:2:-", "needs"),
        ("open-page-ends=CASE:2:soon", "needs"),
        ("edit-keeps-date=NOPE-1", "NOPE-1"),
        ("issue-read-refused=NOPE-1:500", "NOPE-1"),
        ("projects-delay", "needs"),
        ("offers-delay=NOPE-1:500", "NOPE-1"),
        ("issue-edit-delay=NOPE-1:500", "NOPE-1"),
    ] {
        let error = scenario::apply(&fake, spec).unwrap_err();
        assert!(error.contains(needle), "{spec}: {error}");
    }
}

fn listed(world: &mut World, board: &str, jql: &str, size: u32, token: Option<&str>) -> Value {
    body(world.board_backlog(
        board,
        &PageAsk {
            text: Some(jql),
            max_results: Some(size),
            fields: &["summary".to_owned()],
            token,
        },
    ))
}

#[test]
fn a_backlog_list_holds_the_unplanned_open_issues_of_the_boards_project_in_rank_order() {
    let fake = FakeJira::mockup_world();
    let mix = scenario::backlog_mix(&fake);
    fake.with_world(|world| world.add_sprint(SprintDef::new(CLOSED, "Sprint 13", "closed")));
    let closed_only = scenario::add_issue(&fake, "CASE", "Task", "Left behind", "To Do");
    scenario::in_sprint(&fake, &closed_only, CLOSED);
    let foreign = scenario::add_issue(&fake, "OPS", "Task", "Borrowed", "To Do");
    fake.with_world(|world| {
        let all = listed(world, "1", "project = CASE", 100, None);

        assert_eq!(
            keys(&all),
            [
                mix.epic.clone(),
                mix.keys[6].clone(),
                mix.subtask.clone(),
                closed_only.clone(),
            ]
        );
        assert_eq!(all["isLast"], json!(true));
        let everywhere = listed(world, "1", "statusCategory != Done", 100, None);
        assert!(!keys(&everywhere).contains(&foreign));

        world.rank_before(&closed_only, &mix.epic);

        assert_eq!(
            keys(&listed(world, "1", "project = CASE", 100, None))[0],
            closed_only
        );
    });
}

#[test]
fn a_backlog_list_pages_by_token_and_refuses_a_foreign_token_and_board() {
    let fake = FakeJira::mockup_world();
    let mix = scenario::backlog_mix(&fake);
    fake.with_world(|world| {
        let first = listed(world, "1", "project = CASE", 2, None);
        let token = first["nextPageToken"].as_str().unwrap().to_owned();
        let rest = listed(world, "1", "project = CASE", 2, Some(&token));

        assert_eq!(keys(&first), [mix.epic.clone(), mix.keys[6].clone()]);
        assert_eq!(first["isLast"], json!(false));
        assert_eq!(keys(&rest), std::slice::from_ref(&mix.subtask));
        assert_eq!(rest["isLast"], json!(true));
        for (board, jql, token, status) in [
            ("1", "project = CASE", "not-a-page-token", 400),
            ("1", "project = OPS", token.as_str(), 400),
            ("99", "project = CASE", token.as_str(), 404),
        ] {
            let refusal = world
                .board_backlog(
                    board,
                    &PageAsk {
                        text: Some(jql),
                        max_results: Some(2),
                        token: Some(token),
                        ..PageAsk::default()
                    },
                )
                .unwrap_err();
            assert_eq!(refusal.status, status, "{board} {jql} {token}");
        }
    });
}

#[test]
fn a_kanban_backlog_list_holds_the_backlog_columns_statuses() {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "board-rank").unwrap();
    let waiting = scenario::add_issue(&fake, "CASE1", "Task", "Not yet planned", "Backlog");
    fake.with_world(|world| {
        let listed = keys(&listed(world, "2", "project = CASE1", 100, None));

        assert!(listed.contains(&waiting), "{listed:?}");
        assert!(!listed.contains(&"CASE1-1".to_owned()), "{listed:?}");
    });
}

#[test]
fn a_sprint_list_pages_by_the_max_results_the_call_asks() {
    let world = World::mockup();

    let second = body(world.board_sprints("1", Some("active,future"), Some(1), Some(1)));
    let past = body(world.board_sprints("1", Some("active,future"), Some(3), Some(1)));

    assert_eq!(second["values"].as_array().unwrap().len(), 1);
    assert_eq!(second["values"][0]["name"], json!("Sprint 15"));
    assert_eq!(second["isLast"], json!(false));
    assert_eq!(second["maxResults"], json!(1));
    assert_eq!(past["values"], json!([]));
    assert_eq!(past["isLast"], json!(true));
}

#[tokio::test]
async fn the_port_reads_each_section_list_under_its_own_call() {
    let fake = FakeJira::mockup_world();
    let mix = scenario::backlog_mix(&fake);
    let section = |list| SectionQuery {
        clauses: Vec::new(),
        list,
        project_key: "CASE".to_owned(),
    };

    let sprint = fake
        .section_page(&section(SectionList::Sprint(15)), None)
        .await
        .unwrap();
    let backlog = fake
        .section_page(&section(SectionList::Backlog(1)), None)
        .await
        .unwrap();

    let listed = |page: &jira_api::SearchPage| -> Vec<String> {
        page.issues.iter().map(|row| row.key.clone()).collect()
    };
    assert_eq!(listed(&sprint), [mix.keys[5].clone(), mix.working.clone()]);
    assert_eq!(
        listed(&backlog),
        [mix.epic.clone(), mix.keys[6].clone(), mix.subtask.clone()]
    );
    assert_ne!(sprint.issues[0].fields.updated, "");
    let calls: Vec<(Call, String, String)> = fake
        .requests()
        .into_iter()
        .map(|request| (request.call, request.target, request.detail))
        .collect();
    assert_eq!(
        calls,
        [
            (
                Call::SprintIssues,
                "15".to_owned(),
                "project = CASE".to_owned()
            ),
            (
                Call::BoardBacklog,
                "1".to_owned(),
                "project = CASE".to_owned()
            ),
        ]
    );
}

#[test]
fn the_backlog_mix_seeds_the_story_fixtures() {
    let fake = FakeJira::mockup_world();
    let mix = scenario::backlog_mix(&fake);
    let year = scenario::fake_year();
    fake.with_world(|world| {
        let sprints = body(world.board_sprints("1", Some("active,future"), None, None));
        let dated: Vec<(Value, Value, Value, Value)> = sprints["values"]
            .as_array()
            .unwrap()
            .iter()
            .map(|sprint| {
                (
                    sprint["state"].clone(),
                    sprint["startDate"].clone(),
                    sprint["endDate"].clone(),
                    sprint["goal"].clone(),
                )
            })
            .collect();
        let noon = |month, day| json!(scenario::utc_noon(year, month, day));
        assert_eq!(
            dated,
            [
                (
                    json!("active"),
                    noon(11, 14),
                    noon(11, 28),
                    json!("Intake v2 on staging")
                ),
                (
                    json!("future"),
                    noon(11, 30),
                    noon(12, 12),
                    json!("Audit trail, first slice")
                ),
                (json!("future"), Value::Null, Value::Null, Value::Null),
            ]
        );
        let updated = |key: &str| world.issue(key).unwrap().updated;
        assert_eq!(updated(&mix.keys[0]), -3 * 86_400);
        assert_eq!(world.now() - updated(&mix.keys[1]), 30);
        let level = |key: &str| {
            let rows = body(world.read_issue(key, Some("issuetype"), None));
            rows["fields"]["issuetype"]["hierarchyLevel"].clone()
        };
        assert_eq!(level(&mix.epic), json!(1));
        assert_eq!(level(&mix.subtask), json!(-1));
        assert_eq!(
            world.issue(&mix.subtask).unwrap().parent.as_ref(),
            Some(&mix.keys[2])
        );
        assert_eq!(world.issue(&mix.retired).unwrap().status, "Done");
    });
}

const NO_BACKLOG: &str = "The board does not support a backlog.";
const NO_READ: &str = "The backlog could not be read.";
const NO_FILTER: &str = "The selected filter is not available to you, perhaps it has been deleted or had its permissions changed.";

fn backlog_keys(world: &mut World, board: &str) -> Vec<String> {
    let ask = PageAsk {
        fields: &["summary".to_owned()],
        ..PageAsk::default()
    };
    keys(&body(world.board_backlog(board, &ask)))
}

fn searched(world: &mut World, jql: &str) -> Vec<String> {
    keys(&body(world.search(
        jql,
        None,
        &["summary".to_owned()],
        None,
    )))
}

fn status_id(world: &World, board: &str, column: &str) -> Vec<String> {
    let configuration = body(world.board_configuration(board));
    let columns = configuration["columnConfig"]["columns"].as_array().unwrap();
    let found = columns.iter().find(|held| held["name"] == json!(column));
    found.unwrap()["statuses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|status| status["id"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn each_boards_filter_reads_back_with_its_projects_rank_query_and_no_other_id_does() {
    let world = World::mockup();
    for (board, name, project) in [
        ("1", "CASE board", "CASE"),
        ("2", "CASE1 board", "CASE1"),
        ("4", "MULTI scrum", "MULTI"),
        ("5", "MULTI flow", "MULTI"),
        ("6", "MULTI lite", "MULTI"),
    ] {
        let configuration = body(world.board_configuration(board));
        let id = configuration["filter"]["id"].as_str().unwrap();

        let filter = body(world.read_filter(id));

        assert_eq!(filter["id"], json!(id));
        assert_eq!(filter["name"], json!(format!("Filter for {name}")));
        assert_eq!(
            filter["jql"],
            json!(format!("project = {project} ORDER BY Rank ASC"))
        );
    }
    for id in ["999", "abc"] {
        let refusal = world.read_filter(id).unwrap_err();
        assert_eq!(refusal.status, 400, "{id}");
        assert_eq!(refusal.messages(), [NO_FILTER]);
    }
}

#[test]
fn a_rank_change_moves_the_issue_in_the_backlog_list_and_in_a_ranked_search() {
    let fake = FakeJira::mockup_world();
    let rank = scenario::kanban_rank(&fake);
    fake.with_world(|world| {
        let waiting = status_id(world, "2", "Backlog").join(", ");
        let jql = format!("project = CASE1 AND status in ({waiting}) ORDER BY Rank ASC");
        assert_eq!(
            backlog_keys(world, "2"),
            [rank.low.clone(), rank.highest.clone(), rank.medium.clone()]
        );

        let answer = world
            .rank_issues(&json!({"issues": [rank.medium], "rankBeforeIssue": rank.low}))
            .unwrap();

        let moved = [rank.medium.clone(), rank.low.clone(), rank.highest.clone()];
        assert_eq!(answer.status, 204);
        assert_eq!(backlog_keys(world, "2"), moved);
        assert_eq!(searched(world, &jql), moved);
        let mut reversed = moved.to_vec();
        reversed.reverse();
        assert_eq!(searched(world, &jql.replace("ASC", "DESC")), reversed);
        assert_eq!(
            searched(world, &jql.replace("Rank", "created")),
            [rank.low.clone(), rank.highest.clone(), rank.medium.clone()]
        );
    });
}

#[test]
fn a_rank_change_without_issues_or_a_target_is_refused_and_moves_nothing() {
    let fake = FakeJira::mockup_world();
    let rank = scenario::kanban_rank(&fake);
    fake.with_world(|world| {
        let many = vec![rank.medium.clone(); 51];
        for (status, payload) in [
            (400, json!({"rankBeforeIssue": rank.low})),
            (400, json!({"issues": [rank.medium]})),
            (
                400,
                json!({"issues": rank.medium, "rankBeforeIssue": rank.low}),
            ),
            (400, json!({"issues": [7], "rankBeforeIssue": rank.low})),
            (400, json!({"issues": many, "rankBeforeIssue": rank.low})),
            (
                404,
                json!({"issues": [rank.medium], "rankBeforeIssue": "CASE1-999"}),
            ),
            (
                404,
                json!({"issues": ["CASE1-999"], "rankBeforeIssue": rank.low}),
            ),
            (
                404,
                json!({"issues": [rank.medium, "CASE1-999"], "rankBeforeIssue": rank.low}),
            ),
        ] {
            let refusal = world.rank_issues(&payload).unwrap_err();
            assert_eq!(refusal.status, status, "{payload}");
        }
        assert_eq!(
            backlog_keys(world, "2"),
            [rank.low.clone(), rank.highest.clone(), rank.medium.clone()]
        );
    });
}

#[test]
fn an_issue_ranked_before_itself_keeps_its_place() {
    let fake = FakeJira::mockup_world();
    let rank = scenario::kanban_rank(&fake);
    fake.with_world(|world| {
        let payload = json!({"issues": [rank.highest], "rankBeforeIssue": rank.highest});
        assert_eq!(world.rank_issues(&payload).unwrap().status, 204);
        assert_eq!(
            backlog_keys(world, "2"),
            [rank.low.clone(), rank.highest.clone(), rank.medium.clone()]
        );
    });
}

#[test]
fn a_backlog_fault_answers_every_list_request_after_the_ones_it_lets_through() {
    for (status, message) in [(400, NO_BACKLOG), (500, NO_READ)] {
        let fake = FakeJira::mockup_world();
        scenario::fault_backlog(
            &fake,
            "CASE1 board",
            Some(BacklogFault { status, after: 1 }),
        )
        .unwrap();
        fake.with_world(|world| {
            let ask = PageAsk {
                token: Some("not-a-page-token"),
                ..PageAsk::default()
            };
            assert_eq!(
                world
                    .board_backlog("2", &PageAsk::default())
                    .unwrap()
                    .status,
                200
            );
            for _ in 0..2 {
                let refusal = world.board_backlog("2", &PageAsk::default()).unwrap_err();
                assert_eq!(refusal.status, status);
                assert_eq!(refusal.messages(), [message]);
            }
            assert_eq!(world.board_backlog("2", &ask).unwrap_err().status, status);
            assert_eq!(world.board_backlog("99", &ask).unwrap_err().status, 404);
            assert!(world.board_backlog("1", &PageAsk::default()).is_ok());
        });

        scenario::fault_backlog(&fake, "CASE1 board", None).unwrap();

        fake.with_world(|world| {
            assert!(world.board_backlog("2", &PageAsk::default()).is_ok());
        });
    }
}

#[test]
fn the_backlog_settings_refuse_and_fail_the_named_boards_list() {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "backlog-400=CASE1 board").unwrap();
    scenario::apply(&fake, "backlog-fail=MULTI flow").unwrap();

    fake.with_world(|world| {
        let ask = PageAsk::default();
        let refused = world.board_backlog("2", &ask).unwrap_err();
        let failed = world.board_backlog("5", &ask).unwrap_err();
        assert_eq!(
            (refused.status, refused.messages()),
            (400, vec![NO_BACKLOG.to_owned()])
        );
        assert_eq!(
            (failed.status, failed.messages()),
            (500, vec![NO_READ.to_owned()])
        );
    });
    for (spec, needle) in [
        ("backlog-400=Nowhere", "no board"),
        ("backlog-fail=Nowhere", "no board"),
        ("backlog-400", "needs"),
        ("backlog-fail", "needs"),
    ] {
        let error = scenario::apply(&fake, spec).unwrap_err();
        assert!(error.contains(needle), "{spec}: {error}");
    }
}

#[tokio::test]
async fn the_port_reads_the_filter_and_the_fallback_search_under_their_calls() {
    let fake = FakeJira::mockup_world();
    let rank = scenario::kanban_rank(&fake);
    let statuses = fake.with_world(|world| status_id(world, "2", "Backlog"));

    let listed = fake
        .section_page(
            &SectionQuery {
                clauses: Vec::new(),
                list: SectionList::Kanban(2),
                project_key: "CASE1".to_owned(),
            },
            None,
        )
        .await
        .unwrap();
    let filter = fake.filter_jql("10001").await.unwrap();
    let search = BacklogSearch::new(&filter, &statuses);
    let found = fake.backlog_search_page(&search, None).await.unwrap();

    let of = |page: &jira_api::SearchPage| -> Vec<String> {
        page.issues.iter().map(|row| row.key.clone()).collect()
    };
    let expected = [rank.low, rank.highest, rank.medium];
    assert_eq!(of(&listed), expected);
    assert_eq!(of(&found), expected);
    assert_ne!(found.issues[0].fields.updated, "");
    let calls: Vec<(Call, String, String)> = fake
        .requests()
        .into_iter()
        .map(|request| (request.call, request.target, request.detail))
        .collect();
    assert_eq!(
        calls,
        [
            (Call::BoardBacklog, "2".to_owned(), String::new()),
            (Call::Filter, "10001".to_owned(), "10001".to_owned()),
            (Call::Search, "CASE1".to_owned(), search.jql.clone()),
        ]
    );
}

#[test]
fn the_kanban_rank_seed_ranks_three_waiting_issues_and_starts_a_fourth() {
    let fake = FakeJira::mockup_world();

    let rank = scenario::kanban_rank(&fake);

    assert_eq!(
        [&rank.low, &rank.highest, &rank.medium, &rank.started],
        ["CASE1-51", "CASE1-52", "CASE1-53", "CASE1-54"]
    );
    fake.with_world(|world| {
        let held: Vec<(String, String, Option<String>)> = world
            .issues
            .iter()
            .filter(|issue| issue.project == "CASE1")
            .map(|issue| {
                (
                    issue.key.clone(),
                    issue.status.clone(),
                    issue.priority.clone(),
                )
            })
            .collect();
        let issue = |key: &str, status: &str| (key.to_owned(), status.to_owned(), None::<String>);
        assert_eq!(
            held,
            [
                issue("CASE1-51", "Backlog"),
                issue("CASE1-52", "Backlog"),
                issue("CASE1-53", "Backlog"),
                issue("CASE1-54", "To Do"),
            ]
        );
    });
}

#[test]
fn the_empty_and_cap_seeds_leave_none_and_1250_waiting_in_key_order() {
    let empty = FakeJira::mockup_world();
    scenario::kanban_empty(&empty);
    empty.with_world(|world| assert_eq!(backlog_keys(world, "2"), Vec::<String>::new()));

    let capped = FakeJira::mockup_world();
    scenario::kanban_cap(&capped);

    capped.with_world(|world| {
        let waiting: Vec<&str> = world
            .issues
            .iter()
            .filter(|issue| issue.project == "CASE1" && issue.status == "Backlog")
            .map(|issue| issue.key.as_str())
            .collect();
        let expected: Vec<String> = (101..=1350).map(|n| format!("CASE1-{n}")).collect();
        assert_eq!(waiting, expected);
    });
}

#[test]
fn the_kanban_shapes_seed_holds_each_backlog_column_and_age() {
    let fake = FakeJira::mockup_world();

    let shapes = scenario::kanban_shapes(&fake);

    fake.with_world(|world| {
        let kind = |board: u32| body(world.board_configuration(&board.to_string()))["type"].clone();
        assert_eq!(kind(shapes.simple), json!("simple"));
        assert_eq!(
            status_id(world, &shapes.iced.to_string(), "Backlog").len(),
            2
        );
        assert_eq!(
            status_id(world, &shapes.bare.to_string(), "Backlog"),
            Vec::<String>::new()
        );
        let waiting = backlog_keys(world, &shapes.simple.to_string());
        for key in [&shapes.epic, &shapes.subtask] {
            assert!(waiting.contains(key), "{key}");
        }
        assert!(backlog_keys(world, &shapes.iced.to_string()).contains(&shapes.frozen));
        let held = |key: &str| world.issue(key).unwrap().clone();
        assert_eq!(held(&shapes.epic).issue_type, "Epic");
        assert_eq!(held(&shapes.subtask).issue_type, "Sub-task");
        assert_eq!(held(&shapes.frozen).status, "Icebox");
        let ages: Vec<i64> = shapes
            .aged
            .iter()
            .map(|(key, _)| world.now() - held(key).updated)
            .collect();
        let asked: Vec<i64> = shapes.aged.iter().map(|(_, age)| *age).collect();
        assert_eq!(ages, asked);
        assert_eq!(
            asked,
            [0, 59, 60, 3_599, 3_600, 86_399, 86_400, 400 * 86_400, -10]
        );
    });
}

type Row<'a> = (&'a str, &'a str, Option<&'a str>, Vec<&'a str>);

fn filter_rows<'a>(world: &'a World, project: &str, wanted: &[&str]) -> Vec<Row<'a>> {
    wanted
        .iter()
        .map(|key| {
            let issue = world
                .issues
                .iter()
                .find(|issue| issue.key == *key && issue.project == project)
                .unwrap();
            (
                issue.issue_type.as_str(),
                issue.status.as_str(),
                issue.parent.as_deref(),
                issue.labels.iter().map(String::as_str).collect(),
            )
        })
        .collect()
}

#[test]
fn the_filter_mix_labels_the_working_bug_and_adds_a_childless_epic() {
    let fake = FakeJira::mockup_world();

    let mix = scenario::filter_mix(&fake);

    fake.with_world(|world| {
        let labelled: Vec<(&str, Vec<&str>)> = world
            .issues
            .iter()
            .filter(|issue| issue.project == "CASE" && !issue.labels.is_empty())
            .map(|issue| {
                (
                    issue.key.as_str(),
                    issue.labels.iter().map(String::as_str).collect(),
                )
            })
            .collect();
        assert_eq!(
            labelled,
            [
                (mix.backlog.keys[0].as_str(), vec!["intake", "audit"]),
                (mix.backlog.working.as_str(), vec!["urgent"]),
            ]
        );
        let childless = filter_rows(world, "CASE", &[mix.audit.as_str()]);
        assert_eq!(childless, [("Epic", "To Do", None, vec![])]);
        assert!(
            world
                .issues
                .iter()
                .all(|issue| issue.parent.as_deref() != Some(mix.audit.as_str()))
        );
    });
}

#[test]
fn the_kanban_filter_mix_types_two_bugs_and_labels_two_intake_tasks() {
    let fake = FakeJira::mockup_world();

    let mix = scenario::kanban_filter_mix(&fake);

    assert_eq!(mix.board, ["CASE1-1", "CASE1-2", "CASE1-3", "CASE1-54"]);
    assert_eq!(mix.backlog, ["CASE1-51", "CASE1-52", "CASE1-53"]);
    fake.with_world(|world| {
        let held: Vec<&str> = world
            .issues
            .iter()
            .filter(|issue| issue.project == "CASE1")
            .map(|issue| issue.key.as_str())
            .collect();
        let wanted: Vec<&str> = mix
            .board
            .iter()
            .chain(&mix.backlog)
            .map(String::as_str)
            .collect();
        assert_eq!(held.len(), wanted.len());
        let to_do = |kind, labels: &[&'static str]| (kind, "To Do", None, labels.to_vec());
        let waiting = |kind, labels: &[&'static str]| (kind, "Backlog", None, labels.to_vec());
        assert_eq!(
            filter_rows(world, "CASE1", &wanted),
            [
                to_do("Task", &[]),
                to_do("Bug", &[]),
                to_do("Task", &["intake"]),
                to_do("Task", &[]),
                waiting("Task", &[]),
                waiting("Bug", &[]),
                waiting("Task", &["intake"]),
            ]
        );
    });
}

#[test]
fn the_filter_cap_makes_the_first_hundred_keys_of_each_run_bugs() {
    let fake = FakeJira::mockup_world();

    assert_eq!(scenario::apply(&fake, "filter-cap"), Ok(()));

    fake.with_world(|world| {
        let bugs = |project: &str, status: &str| -> Vec<&str> {
            world
                .issues
                .iter()
                .filter(|issue| {
                    issue.project == project && issue.status == status && issue.issue_type == "Bug"
                })
                .map(|issue| issue.key.as_str())
                .collect()
        };
        let sprint: Vec<&str> = bugs("CASE", "To Do")
            .into_iter()
            .filter(|key| key.len() == "CASE-1001".len())
            .collect();
        assert_eq!(sprint.len(), 100);
        assert_eq!((sprint[0], sprint[99]), ("CASE-1001", "CASE-1100"));
        let waiting = bugs("CASE1", "Backlog");
        assert_eq!(waiting.len(), 100);
        assert_eq!((waiting[0], waiting[99]), ("CASE1-101", "CASE1-200"));
    });
}

#[test]
fn the_filter_scenarios_are_reachable_by_name() {
    for name in ["board-filter", "kanban-filter", "filter-cap"] {
        let fake = FakeJira::mockup_world();
        assert_eq!(scenario::apply(&fake, name), Ok(()), "{name}");
        assert!(scenario::apply(&fake, &format!("{name}=CASE")).is_err());
    }
}

fn offered(world: &World, key: &str) -> Vec<Value> {
    body(world.transitions(key))["transitions"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn a_closed_route_is_not_offered_and_its_write_is_refused() {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "closed-route=OPS:Done:To Do").unwrap();
    scenario::apply(&fake, "done-issue=OPS").unwrap();
    fake.with_world(|w| {
        let done = w
            .issues
            .iter()
            .find(|issue| issue.project == "OPS" && issue.status == "Done")
            .unwrap()
            .key
            .clone();

        assert_eq!(offered_targets(w, &done), ["In Progress"]);
        let refusal = w.run_transition(&done, "11").unwrap_err();

        assert_eq!(refusal.status, 400);
        assert_eq!(
            refusal.messages(),
            ["Transition id '11' is not valid for this issue."]
        );
        assert_eq!(w.issue(&done).unwrap().status, "Done");
        w.issue_mut(&done).unwrap().status = "In Progress".to_owned();
        assert_eq!(offered_targets(w, &done), ["To Do", "Done"]);
    });
}

#[test]
fn a_closed_route_setting_needs_a_project_a_from_and_a_to() {
    let fake = FakeJira::mockup_world();
    for spec in [
        "closed-route",
        "closed-route=OPS:Done",
        "closed-route=NONE:Done:To Do",
        "required-pair-screen=NONE",
        "blocked-column=NONE",
    ] {
        assert!(scenario::apply(&fake, spec).is_err(), "{spec}");
    }
}

#[test]
fn a_pair_screen_guards_every_move_into_done_of_its_project_alone() {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "required-pair-screen=OPS").unwrap();
    fake.with_world(|w| {
        let offers = offered(w, "OPS-1");
        let done = offers
            .iter()
            .find(|offer| offer["to"]["name"] == json!("Done"))
            .unwrap();
        let names: Vec<&str> = done["fields"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();

        assert_eq!(names, ["resolution", "fixVersions"]);
        for field in done["fields"].as_object().unwrap().values() {
            assert_eq!(field["required"], json!(true));
            assert_eq!(field["hasDefaultValue"], json!(false));
        }
        assert!(
            offers
                .iter()
                .filter(|offer| offer["to"]["name"] != json!("Done"))
                .all(|offer| offer["hasScreen"] == json!(false))
        );
        let portal = offered(w, "CASE1-1");
        assert!(
            portal
                .iter()
                .all(|offer| offer["hasScreen"] == json!(false))
        );
        let status = w.issue("OPS-1").unwrap().status.clone();
        let refusal = w
            .run_transition("OPS-1", done["id"].as_str().unwrap())
            .unwrap_err();
        assert_eq!(refusal.status, 400);
        assert_eq!(
            refusal.body["errors"],
            json!({"resolution": "Resolution is required."})
        );
        assert_eq!(w.issue("OPS-1").unwrap().status, status);
    });
}

#[test]
fn a_blocked_column_maps_blocked_first_and_offers_no_move_into_it() {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "blocked-column=OPS").unwrap();
    fake.with_world(|w| {
        let board = w.board_id_named("OPS board").unwrap().to_string();
        let configuration = body(w.board_configuration(&board));
        let columns: Vec<(String, Vec<String>)> = configuration["columnConfig"]["columns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|column| {
                (
                    column["name"].as_str().unwrap().to_owned(),
                    column["statuses"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|status| status["id"].as_str().unwrap().to_owned())
                        .collect(),
                )
            })
            .collect();

        assert_eq!(
            columns,
            [
                ("To Do".to_owned(), vec!["20020".to_owned()]),
                (
                    "In Progress".to_owned(),
                    vec!["20023".to_owned(), "20021".to_owned()]
                ),
                ("Done".to_owned(), vec!["20022".to_owned()]),
            ]
        );
        let statuses = body(w.project_statuses("OPS")).to_string();
        assert!(statuses.contains("\"Blocked\""));
        assert!(!offered_targets(w, "OPS-1").contains(&"Blocked".to_owned()));
    });
}

#[test]
fn the_card_move_rank_seed_ranks_three_cards_with_the_second_in_progress() {
    let fake = FakeJira::mockup_world();
    let keys = scenario::card_move_rank(&fake);

    assert_eq!(keys, ["CASE1-1", "CASE1-2", "CASE1-3"]);
    fake.with_world(|w| {
        let held: Vec<(&str, &str)> = w
            .issues
            .iter()
            .filter(|issue| issue.project == "CASE1")
            .map(|issue| (issue.key.as_str(), issue.status.as_str()))
            .collect();
        assert_eq!(
            held,
            [
                ("CASE1-1", "To Do"),
                ("CASE1-2", "In Progress"),
                ("CASE1-3", "To Do"),
            ]
        );
    });
}

#[test]
fn the_case_bug_create_screen_holds_the_fields_the_sandbox_sends() {
    let world = World::mockup();

    let reporter = field_named(&world, "CASE", "Bug", "Reporter");
    assert_eq!(reporter["required"], json!(true));
    assert_eq!(reporter["hasDefaultValue"], json!(true));
    assert_eq!(reporter.get("defaultValue"), None);
    assert_eq!(reporter["schema"]["system"], json!("reporter"));
    let issue_type = field_named(&world, "CASE", "Bug", "Issue Type");
    assert_eq!(issue_type["required"], json!(true));
    assert_eq!(issue_type["operations"], json!([]));
    let priority = field_named(&world, "CASE", "Bug", "Priority");
    assert_eq!(priority["hasDefaultValue"], json!(true));
    assert_eq!(priority["required"], json!(false));
    for name in EXTRA_NAMES {
        let field = field_named(&world, "CASE", "Bug", name);
        assert_eq!(field["required"], json!(false), "{name}");
    }
    let team = field_named(&world, "CASE", "Bug", "Team");
    assert_eq!(
        team["schema"]["custom"],
        json!("com.atlassian.jira.plugin.system.customfieldtypes:atlassian-team")
    );
    let flagged = field_named(&world, "CASE", "Bug", "Flagged");
    assert_eq!(values_of(&flagged).len(), 1);
    assert_eq!(values_of(&flagged)[0].1, "Impediment");
    let rank = field_named(&world, "CASE", "Bug", "Rank");
    assert_eq!(
        rank["schema"]["custom"],
        json!("com.pyxis.greenhopper.jira:gh-lexo-rank")
    );
    for project in ["CASE", "CASE1", "OPS"] {
        for type_name in ["Bug", "Story", "Task", "Epic"] {
            let reporter = field_named(&world, project, type_name, "Reporter");
            assert_eq!(reporter["required"], json!(true), "{project} {type_name}");
        }
    }
}

#[test]
fn a_create_names_its_reporter_else_the_creator_and_never_clears_it() {
    let mut world = World::mockup();
    world.add_person("acc-second", "Second Person");

    let unnamed = created_key(&mut world, "CASE", "Task", &[]);
    let named = created_key(
        &mut world,
        "CASE",
        "Task",
        &[("Reporter", json!({"accountId": "acc-second"}))],
    );

    let creator = jira_api::world::MANAGER_ID;
    assert_eq!(
        read_fields(&world, &unnamed)["reporter"]["accountId"],
        json!(creator)
    );
    assert_eq!(
        read_fields(&world, &named)["reporter"]["accountId"],
        json!("acc-second")
    );
    let cleared = create(
        &mut world,
        "CASE",
        "Task",
        "x",
        &[("Reporter", Value::Null)],
    );
    assert_eq!(
        cleared.unwrap_err().body["errors"]["reporter"],
        json!("Reporter is required.")
    );
}

#[test]
fn a_bug_made_without_severity_is_refused_under_severity_and_never_names_reporter() {
    let mut world = World::mockup();
    let before = world.issues.len();

    let refusal = create(&mut world, "CASE", "Bug", "x", &[]).unwrap_err();

    assert_eq!(refusal.body["errorMessages"], json!([]));
    let errors = refusal.body["errors"].as_object().unwrap();
    assert_eq!(errors.len(), 1);
    assert_eq!(
        errors[&id_of(&world, "CASE", "Bug", "Severity")],
        json!("Severity is required.")
    );
    assert_eq!(world.issues.len(), before);
}

#[test]
fn a_team_managed_project_holds_no_priority_and_refuses_one_on_create_and_edit() {
    let mut world = World::mockup();
    let before = world.issues.len();
    let off =
        json!("Field 'priority' cannot be set. It is not on the appropriate screen, or unknown.");

    for type_name in ["Bug", "Story", "Task", "Epic"] {
        let names: Vec<String> = screen_fields(&world, "CASE1", type_name)
            .iter()
            .map(|field| field["name"].as_str().unwrap().to_owned())
            .collect();
        for gone in ["Priority", "Components", "Fix versions", "Affects versions"] {
            assert!(!names.iter().any(|name| name == gone), "{type_name} {gone}");
        }
    }
    let created = create(
        &mut world,
        "CASE1",
        "Task",
        "x",
        &[("priority", json!({"name": "High"}))],
    )
    .unwrap_err();
    assert_eq!(created.status, 400);
    assert_eq!(created.body["errorMessages"], json!([]));
    assert_eq!(created.body["errors"]["priority"], off);
    assert_eq!(world.issues.len(), before);
    let edited = world
        .edit_issue(
            "CASE1-1",
            &json!({"fields": {"priority": {"name": "High"}}}),
        )
        .unwrap_err();
    assert_eq!(edited.body["errors"]["priority"], off);
    let read = read_fields(&world, "CASE1-1");
    assert_eq!(read["priority"], Value::Null);
    let all = body(world.read_issue("CASE1-1", Some("*all"), None))["fields"].clone();
    for gone in ["priority", "components", "fixVersions", "versions"] {
        assert!(all.get(gone).is_none(), "{gone}");
    }
}

#[test]
fn the_detail_read_answers_the_sandbox_values_of_the_new_screen_fields() {
    let world = World::mockup();
    let team = id_of(&world, "CASE", "Task", "Team");
    let flagged = id_of(&world, "CASE", "Task", "Flagged");
    let rank = id_of(&world, "CASE", "Task", "Rank");

    let fields = body(world.read_issue("CASE-1", Some("*all"), None))["fields"].clone();

    assert_eq!(fields["attachment"], json!([]));
    assert_eq!(fields["issuelinks"], json!([]));
    assert_eq!(fields["comment"]["total"], json!(0));
    assert_eq!(
        fields["issuerestriction"],
        json!({"issuerestrictions": {}, "shouldDisplay": true})
    );
    assert_eq!(fields[&team], Value::Null);
    assert_eq!(fields[&flagged], Value::Null);
    assert!(fields[&rank].as_str().unwrap().starts_with("0|i"));
    assert_eq!(
        fields["reporter"]["accountId"],
        json!(jira_api::world::MANAGER_ID)
    );
}

#[test]
fn every_status_carries_its_category_key_id_and_english_name() {
    let world = World::mockup();
    let expected = [
        ("To Do", "new", 2, "To Do"),
        ("In Progress", "indeterminate", 4, "In Progress"),
        ("Done", "done", 3, "Done"),
    ];

    for (status, key, id, name) in expected {
        let key_of = world
            .issues
            .iter()
            .find(|issue| issue.project == "CASE" && issue.status == status)
            .unwrap()
            .key
            .clone();
        let read = body(world.read_issue(&key_of, Some("status"), None));
        let category = &read["fields"]["status"]["statusCategory"];
        assert_eq!(category["key"], json!(key), "{status}");
        assert_eq!(category["id"], json!(id), "{status}");
        assert_eq!(category["name"], json!(name), "{status}");
    }
    let transitions = body(world.transitions("CASE-1"));
    for transition in transitions["transitions"].as_array().unwrap() {
        assert!(transition["to"]["statusCategory"]["id"].is_number());
        assert!(transition["to"]["statusCategory"]["name"].is_string());
    }
}

fn comment_texts(page: &Value) -> Vec<String> {
    page["comments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|comment| {
            comment["body"]["content"][0]["content"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .to_owned()
        })
        .collect()
}

fn commented(count: usize) -> FakeJira {
    let fake = FakeJira::mockup_world();
    scenario::with_comments(&fake, "CASE-2", count);
    fake
}

#[test]
fn an_issue_with_no_comment_answers_a_total_of_zero_and_an_empty_page() {
    let world = World::mockup();
    let page = body(world.issue_comments("CASE-2", Some(0), Some(100), Some("created")));
    assert_eq!(page["total"], json!(0));
    assert_eq!(page["startAt"], json!(0));
    assert_eq!(page["comments"], json!([]));
}

#[test]
fn comment_pages_by_offset_and_size_over_three_and_over_a_hundred() {
    let three = commented(3);
    let read = |start, size| {
        three.with_world(|w| body(w.issue_comments("CASE-2", start, size, Some("created"))))
    };
    assert_eq!(
        comment_texts(&read(Some(0), Some(100))),
        ["Comment 1", "Comment 2", "Comment 3"]
    );
    assert_eq!(comment_texts(&read(Some(0), Some(1))), ["Comment 1"]);
    assert_eq!(comment_texts(&read(Some(1), Some(1))), ["Comment 2"]);
    assert_eq!(
        comment_texts(&read(Some(0), Some(3))),
        ["Comment 1", "Comment 2", "Comment 3"]
    );
    assert_eq!(
        comment_texts(&read(Some(0), Some(4))),
        ["Comment 1", "Comment 2", "Comment 3"]
    );
    assert_eq!(comment_texts(&read(Some(2), Some(2))), ["Comment 3"]);
    assert_eq!(read(Some(3), Some(100))["comments"], json!([]));
    assert_eq!(read(Some(3), Some(100))["total"], json!(3));
    assert_eq!(read(Some(10), Some(100))["comments"], json!([]));
    assert_eq!(read(Some(10), Some(100))["total"], json!(3));
    assert_eq!(read(None, None)["maxResults"], json!(5000));

    let many = commented(101);
    let page = |start| {
        many.with_world(|w| {
            body(w.issue_comments("CASE-2", Some(start), Some(100), Some("created")))
        })
    };
    let (first, second) = (page(0), page(100));
    assert_eq!(
        (first["total"].clone(), second["total"].clone()),
        (json!(101), json!(101))
    );
    assert_eq!(first["comments"].as_array().unwrap().len(), 100);
    assert_eq!(comment_texts(&second), ["Comment 101"]);
    assert_eq!(comment_texts(&first)[99], "Comment 100");
}

#[test]
fn a_comment_carries_its_id_author_times_and_the_body_as_stored() {
    let fake = FakeJira::mockup_world();
    let page =
        fake.with_world(|w| body(w.issue_comments("CASE-1", Some(0), Some(100), Some("created"))));
    let comments = page["comments"].as_array().unwrap();
    assert_eq!(comments.len(), 3);
    assert_eq!(comments[0]["author"]["displayName"], json!("Riley Quinn"));
    assert_eq!(comments[2]["author"]["displayName"], json!("Ana Ruiz"));
    assert_ne!(comments[0]["created"], comments[0]["updated"]);
    assert_eq!(comments[1]["created"], comments[1]["updated"]);
    assert_eq!(comments[1]["body"]["content"][1]["type"], json!("table"));
    let ids: Vec<&str> = comments.iter().map(|c| c["id"].as_str().unwrap()).collect();
    assert!(ids.iter().all(|id| id.chars().all(|c| c.is_ascii_digit())));
    let again =
        fake.with_world(|w| body(w.issue_comments("CASE-1", Some(0), Some(100), Some("created"))));
    assert_eq!(again, page);
}

#[test]
fn a_write_adds_one_last_and_an_edit_keeps_the_place_and_moves_updated() {
    let fake = commented(2);
    let (written, edited, page) = fake.with_world(|w| {
        let doc = plain_document("Third.");
        let written = w.write_comment("CASE-2", &json!({"body": doc})).unwrap();
        let first_id = w.issue("CASE-2").unwrap().comments[0].id.to_string();
        let before = body(w.issue_comments("CASE-2", Some(0), Some(100), Some("created")));
        let edit = w
            .edit_comment(
                "CASE-2",
                &first_id,
                &json!({"body": plain_document("First, again.")}),
            )
            .unwrap();
        let after = body(w.issue_comments("CASE-2", Some(0), Some(100), Some("created")));
        (
            (written.status, written.body),
            (edit.status, before, after),
            first_id,
        )
    });
    assert_eq!(written.0, 201);
    assert_eq!(edited.0, 200);
    let (before, after) = (&edited.1, &edited.2);
    assert_eq!(after["total"], json!(3));
    assert_eq!(
        comment_texts(after),
        ["First, again.", "Comment 2", "Third."]
    );
    assert_eq!(after["comments"][0]["id"], json!(page));
    assert_eq!(
        after["comments"][0]["created"],
        before["comments"][0]["created"]
    );
    assert!(after["comments"][0]["updated"].as_str() > before["comments"][0]["updated"].as_str());
    assert_eq!(
        after["comments"][2]["created"],
        after["comments"][2]["updated"]
    );
}

#[test]
fn comment_calls_refuse_a_missing_issue_a_missing_body_a_missing_comment_and_a_strange_order() {
    let fake = commented(1);
    fake.with_world(|w| {
        let gone = w
            .issue_comments("CASE-999", Some(0), Some(100), Some("created"))
            .unwrap_err();
        assert_eq!(gone.status, 404);
        assert!(gone.messages()[0].contains("Issue does not exist"));
        assert_eq!(
            w.write_comment("CASE-999", &json!({"body": plain_document("x")}))
                .unwrap_err()
                .status,
            404
        );
        assert_eq!(
            w.write_comment("CASE-2", &json!({})).unwrap_err().status,
            400
        );
        assert_eq!(
            w.edit_comment("CASE-2", "1", &json!({"body": plain_document("x")}))
                .unwrap_err()
                .status,
            404
        );
        assert_eq!(
            w.issue_comments("CASE-2", None, None, Some("-created"))
                .unwrap_err()
                .status,
            400
        );
        assert!(
            w.issue_comments("CASE-2", None, None, Some(" Created "))
                .is_ok()
        );
        w.delete_issue("CASE-2").unwrap();
        assert_eq!(
            w.issue_comments("CASE-2", None, None, None)
                .unwrap_err()
                .status,
            404
        );
    });
}

#[tokio::test]
async fn the_port_reads_a_comment_page_and_can_hold_or_fail_one_page_by_its_offset() {
    let fake = commented(101);
    let first = fake.comments_page("CASE-2", 0).await.unwrap();
    let second = fake.comments_page("CASE-2", 100).await.unwrap();
    assert_eq!(
        (first.comments.len(), second.comments.len(), second.total),
        (100, 1, 101)
    );
    fake.fail_where(Call::IssueComments, "startAt=100", status_400(&["no"], &[]));
    assert!(fake.comments_page("CASE-2", 0).await.is_ok());
    assert!(fake.comments_page("CASE-2", 100).await.is_err());
    let log = fake.requests();
    assert!(
        log.iter()
            .all(|r| r.call == Call::IssueComments && r.target == "CASE-2")
    );
    assert_eq!(
        log.iter()
            .map(|r| r.detail.clone())
            .collect::<Vec<_>>()
            .last()
            .unwrap(),
        "startAt=100"
    );
}

#[test]
fn the_comment_mix_holds_every_class_of_row_and_the_seeds_name_only_fictional_people() {
    let fake = FakeJira::mockup_world();
    let ids = scenario::comment_mix(&fake, "CASE-3");
    assert_eq!(ids.len(), 8);
    let page = fake.with_world(|w| body(w.issue_comments("CASE-3", None, None, Some("created"))));
    let comments = page["comments"].as_array().unwrap();
    assert!(comments[5].get("author").is_none());
    assert_eq!(comments[6]["author"]["displayName"], json!(""));
    assert_eq!(comments[7]["body"]["content"], json!([]));
    let seeded = fake.with_world(|w| body(w.issue_comments("CASE-1", None, None, None)));
    let text = seeded.to_string();
    assert!(text.contains("fake-riley-0001") && text.contains("Ana Ruiz"));
    assert!(!text.contains("atlassian.net"));
}
