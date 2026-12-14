#![allow(clippy::unwrap_used)]
#![cfg(feature = "fake")]

mod support;

use jira_api::local_jira::{FakeJira, Refusal};
use jira_api::scenario::{self, PHANTOM_EPIC_NUMBER};
use jira_api::world::World;
use serde_json::{Value, json};
use support::{assert_no_key_twice, epic_type_id, keys, status_names};

const BOOK_SITE: [&str; 4] = [
    "large-project=CASE:2300:4400",
    "assignable-people=CASE:120:40",
    "picker-values=CASE",
    "phantom-epic=CASE:Ghost epic",
];
const OPEN_ORDER: &str =
    "project = CASE AND statusCategory != Done ORDER BY priority DESC, updated DESC";

fn book_site() -> FakeJira {
    let fake = FakeJira::mockup_world();
    for spec in BOOK_SITE {
        scenario::apply(&fake, spec).unwrap();
    }
    fake
}

fn sorted(mut found: Vec<String>) -> Vec<String> {
    found.sort();
    found
}

fn names(found: &[&str]) -> Vec<String> {
    sorted(found.iter().map(|name| (*name).to_owned()).collect())
}

fn search_error(world: &mut World, jql: &str) -> Refusal {
    world.search(jql, None, &[], None).unwrap_err()
}

fn message(refusal: &Refusal) -> String {
    refusal.body["errorMessages"][0]
        .as_str()
        .unwrap()
        .to_owned()
}

fn epics(world: &mut World, category: &str) -> Vec<String> {
    let id = epic_type_id(world);
    keys(
        world,
        &format!(
            "project = CASE AND issuetype in ({id}) AND statusCategory {category} ORDER BY key ASC"
        ),
    )
}

fn epic_world() -> (World, [String; 3], [String; 3]) {
    let mut world = World::mockup();
    world.remove_project_issues("CASE");
    let first = world.put_issue("CASE", "Epic", "Alpha", "To Do", "Medium", -60);
    let second = world.put_issue("CASE", "Epic", "Beta", "To Do", "Medium", -120);
    let childless = world.put_issue("CASE", "Epic", "Gamma", "To Do", "Medium", -180);
    let under_first = world.put_issue("CASE", "Task", "Under alpha", "To Do", "Low", -240);
    let under_second = world.put_issue("CASE", "Bug", "Under beta", "To Do", "Low", -300);
    let loose = world.put_issue("CASE", "Task", "Loose", "To Do", "Low", -360);
    world.issue_mut(&under_first).unwrap().parent = Some(first.clone());
    world.issue_mut(&under_second).unwrap().parent = Some(second.clone());
    (
        world,
        [first, second, childless],
        [under_first, under_second, loose],
    )
}

#[test]
fn an_epic_clause_finds_its_children_and_the_issues_with_no_parent() {
    let (mut world, [first, second, childless], [under_first, under_second, loose]) = epic_world();
    let ask = |world: &mut World, clause: &str| {
        sorted(keys(world, &format!("project = CASE AND {clause}")))
    };

    let one = ask(&mut world, &format!("parent in ({first})"));
    let both = ask(&mut world, &format!("parent in ({first}, {second})"));
    let none = ask(&mut world, "parent is EMPTY");
    let mixed = ask(
        &mut world,
        &format!("(parent in ({first}) OR parent is EMPTY)"),
    );

    assert_eq!(one, std::slice::from_ref(&under_first));
    assert_eq!(both, sorted(vec![under_first.clone(), under_second]));
    let roots = sorted(vec![
        first.clone(),
        second,
        childless.clone(),
        loose.clone(),
    ]);
    assert_eq!(none, roots);
    assert_eq!(mixed, sorted([roots, vec![under_first]].concat()));
}

#[test]
fn an_epic_with_no_child_gives_an_empty_last_page_and_not_a_refusal() {
    let (mut world, [_, _, childless], _) = epic_world();

    let page = world
        .search(
            &format!("project = CASE AND parent in ({childless})"),
            None,
            &[],
            None,
        )
        .unwrap();

    assert_eq!(page.body["issues"], json!([]));
    assert_eq!(page.body["isLast"], Value::Bool(true));
}

fn label_world() -> (World, [String; 4]) {
    let mut world = World::mockup();
    world.remove_project_issues("CASE");
    let mut add = |summary: &str, labels: &[&str]| {
        let key = world.put_issue("CASE", "Task", summary, "To Do", "Low", -60);
        world.issue_mut(&key).unwrap().labels = labels.iter().map(|l| (*l).to_owned()).collect();
        key
    };
    let a = add("Only a", &["a"]);
    let b = add("Only b", &["b"]);
    let both = add("Both", &["a", "b"]);
    let none = add("None", &[]);
    (world, [a, b, both, none])
}

#[test]
fn each_label_clause_finds_the_issues_its_match_names() {
    let (mut world, [a, b, both, none]) = label_world();
    let ask = |world: &mut World, clause: &str| {
        sorted(keys(world, &format!("project = CASE AND {clause}")))
    };

    let any = ask(&mut world, "labels in (\"a\", \"b\")");
    let all = ask(&mut world, "labels = \"a\" AND labels = \"b\"");
    let empty = ask(&mut world, "labels is EMPTY");
    let any_or_none = ask(&mut world, "(labels in (\"a\", \"b\") OR labels is EMPTY)");

    assert_eq!(any, sorted(vec![a.clone(), b.clone(), both.clone()]));
    assert_eq!(all, std::slice::from_ref(&both));
    assert_eq!(empty, std::slice::from_ref(&none));
    assert_eq!(any_or_none, sorted(vec![a, b, both, none]));
}

#[test]
fn all_labels_or_no_label_finds_the_holders_of_both_and_those_with_none_with_or_without_inner_parentheses()
 {
    let (mut world, [a, b, both, none]) = label_world();
    let bare = "(labels = \"a\" AND labels = \"b\" OR labels is EMPTY)";
    let wrapped = "((labels = \"a\" AND labels = \"b\") OR labels is EMPTY)";

    for clause in [bare, wrapped] {
        let found = sorted(keys(&mut world, &format!("project = CASE AND {clause}")));

        assert_eq!(found, sorted(vec![both.clone(), none.clone()]), "{clause}");
        assert!(!found.contains(&a) && !found.contains(&b), "{clause}");
    }
}

#[test]
fn an_epic_no_issue_holds_is_refused_by_key_whatever_sits_beside_it() {
    let (mut world, [first, ..], _) = epic_world();
    let message_for = "An issue with key 'CASE-9999' does not exist for field 'parent'.";

    for clause in [
        "parent in (CASE-9999)".to_owned(),
        format!("parent in ({first}, CASE-9999)"),
        "(parent in (CASE-9999) OR parent is EMPTY)".to_owned(),
    ] {
        let jql = format!("project = CASE AND {clause}");
        let refusal = search_error(&mut world, &jql);
        assert_eq!(refusal.status, 400, "{jql}");
        assert_eq!(message(&refusal), message_for, "{jql}");
    }
}

#[test]
fn a_priority_the_site_never_offered_is_refused_by_name_and_a_held_one_is_not() {
    let (mut world, ..) = epic_world();
    let message_for = "The value 'Trivial' does not exist for the field 'priority'.";

    for clause in [
        "priority in (\"Trivial\")",
        "priority in (\"High\", \"Trivial\")",
        "(priority in (\"Trivial\") OR priority is EMPTY)",
    ] {
        let jql = format!("project = CASE AND {clause}");
        let refusal = search_error(&mut world, &jql);
        assert_eq!(refusal.status, 400, "{jql}");
        assert_eq!(message(&refusal), message_for, "{jql}");
    }
    assert!(
        world
            .search(
                "project = CASE AND priority in (\"High\", \"Low\")",
                None,
                &[],
                None
            )
            .is_ok()
    );
}

#[test]
fn a_status_no_workflow_and_no_issue_holds_is_refused_by_name() {
    let (mut world, ..) = epic_world();
    let message_for = "The value 'Blocked' does not exist for the field 'status'.";

    for clause in [
        "status in (\"Blocked\")",
        "status in (\"To Do\", \"Blocked\")",
        "(status in (\"Blocked\") OR status in (\"Done\"))",
    ] {
        let jql = format!("project = CASE AND {clause}");
        let refusal = search_error(&mut world, &jql);
        assert_eq!(refusal.status, 400, "{jql}");
        assert_eq!(message(&refusal), message_for, "{jql}");
    }
    assert!(
        world
            .search("project = CASE AND status in (\"To Do\")", None, &[], None)
            .is_ok()
    );
}

#[test]
fn a_status_or_priority_made_of_digits_is_an_id_and_is_not_judged() {
    let (mut world, ..) = epic_world();

    for clause in [
        "status in (10003)",
        "priority in (99)",
        "status in (\"10003\")",
    ] {
        let jql = format!("project = CASE AND {clause}");
        assert!(world.search(&jql, None, &[], None).is_ok(), "{jql}");
    }
}

#[test]
fn a_value_asked_to_be_left_out_is_not_judged() {
    let (mut world, ..) = epic_world();

    for clause in [
        "parent not in (CASE-9999)",
        "priority not in (\"Trivial\")",
        "status not in (\"Blocked\")",
    ] {
        let jql = format!("project = CASE AND {clause}");
        assert!(world.search(&jql, None, &[], None).is_ok(), "{jql}");
    }
}

#[test]
fn a_phantom_epic_is_listed_as_an_open_epic_and_refused_as_a_parent() {
    let (mut world, [first, ..], _) = epic_world();
    let ghost = world.add_phantom_epic("CASE", "Ghost epic", PHANTOM_EPIC_NUMBER);

    let listed = epics(&mut world, "!= Done");
    let refusal = search_error(
        &mut world,
        &format!("project = CASE AND parent in ({ghost})"),
    );

    assert_eq!(ghost, format!("CASE-{PHANTOM_EPIC_NUMBER}"));
    assert!(listed.contains(&ghost), "{listed:?}");
    assert!(listed.contains(&first));
    assert_eq!(refusal.status, 400);
    assert_eq!(
        message(&refusal),
        format!("An issue with key '{ghost}' does not exist for field 'parent'.")
    );
}

#[test]
fn the_large_site_holds_what_the_book_reads() {
    let fake = book_site();
    fake.with_world(|world| {
        assert_eq!(
            epics(world, "!= Done"),
            [
                "CASE-9001",
                "CASE-9002",
                "CASE-9003",
                "CASE-9005",
                "CASE-9099"
            ]
        );
        assert_eq!(epics(world, "= Done"), ["CASE-9004"]);

        let labels = world.labels(None, None).unwrap().body;
        assert_eq!(
            labels["values"],
            json!(["customer-facing", "legacy", "urgent"])
        );

        let priorities = world.priorities(None, None).unwrap().body;
        let held: Vec<&str> = priorities["values"]
            .as_array()
            .unwrap()
            .iter()
            .map(|priority| priority["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            held,
            ["Highest", "High", "Medium", "Low", "Lowest", "Trivial"]
        );

        let statuses: Vec<String> = status_names(world, "CASE", 0)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert!(statuses.contains(&"Blocked".to_owned()), "{statuses:?}");
        assert!(statuses.contains(&"Won't do".to_owned()), "{statuses:?}");
        let by_category = status_names(world, "CASE", 0);
        assert!(by_category.contains(&("Blocked".to_owned(), "indeterminate".to_owned())));
        assert!(by_category.contains(&("Won't do".to_owned(), "done".to_owned())));

        assert_eq!(
            keys(world, "project = CASE AND status in (\"Blocked\")"),
            ["CASE-9012"]
        );
    });
}

#[test]
fn the_book_issues_sit_under_their_epics_with_their_labels_and_priorities() {
    let fake = book_site();
    fake.with_world(|world| {
        let table = [
            (
                "CASE-9011",
                Some("CASE-9001"),
                "Lowest",
                names(&["customer-facing", "urgent"]),
            ),
            ("CASE-9012", Some("CASE-9002"), "Lowest", names(&["urgent"])),
            ("CASE-9013", Some("CASE-9004"), "Medium", names(&["legacy"])),
            (
                "CASE-9014",
                Some("CASE-9003"),
                "Lowest",
                names(&["customer-facing"]),
            ),
        ];
        for (key, parent, priority, labels) in table {
            let issue = world.issue(key).unwrap();
            assert_eq!(issue.parent.as_deref(), parent, "{key}");
            assert_eq!(issue.priority.as_deref(), Some(priority), "{key}");
            assert_eq!(sorted(issue.labels.clone()), labels, "{key}");
        }
        let sitewide = world
            .issues
            .iter()
            .filter(|issue| !issue.labels.is_empty())
            .count();
        assert_eq!(sitewide, 4);
        assert_eq!(world.issue("CASE-9013").unwrap().status, "Done");
    });
}

#[test]
fn the_open_book_issues_come_after_the_first_thousand_of_jiras_order() {
    let fake = book_site();
    fake.with_world(|world| {
        let ordered = keys(world, OPEN_ORDER);

        for key in ["CASE-9011", "CASE-9012", "CASE-9014"] {
            let at = ordered.iter().position(|held| held == key).unwrap();
            assert!(at >= 1_000, "{key} is at {at}");
        }
    });
}

#[test]
fn the_book_site_gives_no_key_twice() {
    let fake = book_site();
    fake.with_world(|world| {
        assert_no_key_twice(world);
    });
}

#[test]
fn the_picker_values_setting_without_a_large_project_is_refused_by_name() {
    let fake = FakeJira::mockup_world();
    let held = fake.with_world(|world| world.issues.len());

    let error = scenario::apply(&fake, "picker-values=CASE").unwrap_err();

    assert!(error.contains("large-project"), "{error}");
    assert_eq!(fake.with_world(|world| world.issues.len()), held);
    assert!(fake.with_world(|world| world.issue("CASE-9001").is_none()));
}

#[test]
fn a_picker_setting_names_what_it_needs() {
    let fake = FakeJira::mockup_world();

    for spec in [
        "phantom-epic=CASE",
        "epics-read-fail=CASE",
        "labels-read-fail=CASE:x",
        "priorities-read-fail=NOPE:1",
        "statuses-read-fail=CASE:",
    ] {
        assert!(scenario::apply(&fake, spec).is_err(), "{spec}");
    }
}

#[test]
fn the_standard_site_offers_five_priorities_and_refuses_the_sixth() {
    let mut world = World::mockup();

    let page = world.priorities(None, None).unwrap().body;
    let edit = world
        .edit_issue(
            "CASE-3",
            &json!({"fields": {"priority": {"name": "Trivial"}}}),
        )
        .unwrap_err();
    let by_id = world
        .edit_issue("CASE-3", &json!({"fields": {"priority": {"id": "6"}}}))
        .unwrap_err();

    assert_eq!(page["total"], json!(5));
    assert_eq!(page["values"].as_array().unwrap().len(), 5);
    assert_eq!(page["values"][4]["name"], json!("Lowest"));
    assert_eq!(
        edit.body["errors"]["priority"],
        json!("The priority selected is invalid.")
    );
    assert_eq!(by_id.status, 400);
}

#[test]
fn the_standard_create_screen_offers_five_priorities() {
    let world = World::mockup();
    let types = world.creatable_types("CASE", None, None).unwrap().body;
    let task = types["issueTypes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|kind| kind["name"] == "Task")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let screen = world
        .create_fields("CASE", &task, None, Some(200))
        .unwrap()
        .body;

    let priority = screen["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|field| field["fieldId"] == "priority")
        .unwrap();
    let offered: Vec<&str> = priority["allowedValues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value["name"].as_str().unwrap())
        .collect();
    assert_eq!(offered, ["Highest", "High", "Medium", "Low", "Lowest"]);
}

#[test]
fn the_label_list_is_as_it_was_on_the_standard_site() {
    let mut world = World::mockup();
    world.issue_mut("CASE-1").unwrap().labels = vec!["beta".to_owned(), "alpha".to_owned()];
    world.issue_mut("CASE-2").unwrap().labels = vec!["gamma".to_owned()];

    let all = world.labels(None, None).unwrap().body;
    let rest = world.labels(Some(1), Some(5)).unwrap().body;

    assert_eq!(all["values"], json!(["alpha", "beta", "gamma"]));
    assert_eq!(all["isLast"], json!(true));
    assert_eq!(rest["values"], json!(["beta", "gamma"]));
}
