#![allow(clippy::unwrap_used)]
#![cfg(feature = "fake")]

mod support;

use jira_api::fake::world::{MANAGER_ID, RILEY_ID, World};
use support::{count, keys};

const ORDER: &str = "ORDER BY priority DESC, updated DESC";
const TODO: &str = "statusCategory = \"To Do\"";
const PROGRESS: &str = "statusCategory = \"In Progress\"";
const DONE: &str = "statusCategory = Done AND updated >= -30d";
const GROUPS: [(&str, &str); 3] = [("to do", TODO), ("in progress", PROGRESS), ("done", DONE)];

struct Row {
    key: String,
    group: &'static str,
    parent: Option<&'static str>,
    assignee: Option<&'static str>,
    labels: &'static [&'static str],
    priority: &'static str,
    status: &'static str,
}

struct Pick {
    parent: Option<usize>,
    assignee: Option<&'static str>,
    labels: &'static [&'static str],
    priority: &'static str,
    kind: &'static str,
    status: &'static str,
    group: &'static str,
    age: i64,
}

type Case = (&'static str, fn(&Row) -> bool);

const DAY: i64 = 86_400;

const PICKS: [Pick; 8] = [
    Pick {
        parent: Some(0),
        assignee: Some(MANAGER_ID),
        labels: &["a", "b"],
        priority: "High",
        kind: "Bug",
        status: "To Do",
        group: "to do",
        age: 10,
    },
    Pick {
        parent: None,
        assignee: None,
        labels: &["a"],
        priority: "Low",
        kind: "Task",
        status: "To Do",
        group: "to do",
        age: 20,
    },
    Pick {
        parent: Some(1),
        assignee: Some(RILEY_ID),
        labels: &["c"],
        priority: "Medium",
        kind: "Story",
        status: "To Do",
        group: "to do",
        age: 30,
    },
    Pick {
        parent: Some(0),
        assignee: Some(MANAGER_ID),
        labels: &[],
        priority: "High",
        kind: "Bug",
        status: "In Progress",
        group: "in progress",
        age: 40,
    },
    Pick {
        parent: None,
        assignee: None,
        labels: &["b"],
        priority: "Highest",
        kind: "Task",
        status: "In Review",
        group: "in progress",
        age: 50,
    },
    Pick {
        parent: Some(1),
        assignee: Some(MANAGER_ID),
        labels: &["a", "b"],
        priority: "Medium",
        kind: "Bug",
        status: "Done",
        group: "done",
        age: 60,
    },
    Pick {
        parent: Some(0),
        assignee: Some(MANAGER_ID),
        labels: &["a"],
        priority: "Low",
        kind: "Story",
        status: "Done",
        group: "done",
        age: 70,
    },
    Pick {
        parent: None,
        assignee: Some(RILEY_ID),
        labels: &["c"],
        priority: "High",
        kind: "Bug",
        status: "To Do",
        group: "to do",
        age: 5,
    },
];

fn world() -> (World, Vec<Row>, [String; 2]) {
    let mut world = World::mockup();
    world.remove_project_issues("CASE");
    let epics = [
        world.put_issue("CASE", "Epic", "Intake form v3", "To Do", "Medium", -60),
        world.put_issue("CASE", "Epic", "Audit trail", "To Do", "Medium", -120),
    ];
    let mut rows = Vec::new();
    for pick in &PICKS {
        let age = if pick.status == "Done" && pick.age == 70 {
            -40 * DAY
        } else {
            -pick.age * 60
        };
        let key = world.put_issue("CASE", pick.kind, "Issue", pick.status, pick.priority, age);
        let issue = world.issue_mut(&key).unwrap();
        issue.parent = pick.parent.map(|at| epics[at].clone());
        issue.assignee = pick.assignee.map(str::to_owned);
        issue.labels = pick
            .labels
            .iter()
            .map(|label| (*label).to_owned())
            .collect();
        let outside_window = pick.status == "Done" && pick.age == 70;
        rows.push(Row {
            key,
            group: if outside_window { "old" } else { pick.group },
            parent: pick.parent.map(|at| if at == 0 { "E1" } else { "E2" }),
            assignee: pick.assignee,
            labels: pick.labels,
            priority: pick.priority,
            status: pick.status,
        });
    }
    (world, rows, epics)
}

fn jql(group: &str, clauses: &[String], order: bool) -> String {
    let mut parts = vec![
        "project = CASE".to_owned(),
        group.to_owned(),
        "issuetype in (Bug, Story, Task)".to_owned(),
    ];
    parts.extend(clauses.iter().cloned());
    let head = parts.join(" AND ");
    if order {
        format!("{head} {ORDER}")
    } else {
        head
    }
}

fn counted(world: &World, jql: &str) -> usize {
    usize::try_from(count(world, jql)).unwrap()
}

fn refusal(world: &mut World, jql: &str) -> String {
    world
        .search(jql, Some(5), &[], None)
        .unwrap_err()
        .messages()
        .join(" ")
}

fn expect(
    world: &mut World,
    rows: &[Row],
    epics: &[String; 2],
    clause: &str,
    holds: impl Fn(&Row) -> bool,
) {
    let clause = clause
        .replace("E1", &epics[0])
        .replace("E2", &epics[1])
        .replace("MANAGER", MANAGER_ID)
        .replace("RILEY", RILEY_ID);
    for (name, group) in GROUPS {
        let mut want: Vec<String> = rows
            .iter()
            .filter(|row| row.group == name && holds(row))
            .map(|row| row.key.clone())
            .collect();
        want.sort();
        let mut found = keys(world, &jql(group, std::slice::from_ref(&clause), true));
        found.sort();
        assert_eq!(found, want, "{name}: {clause}");
        let total = counted(world, &jql(group, std::slice::from_ref(&clause), false));
        assert_eq!(total, want.len(), "count {name}: {clause}");
    }
}

#[test]
fn the_single_valued_pickers_read_in_any_none_and_either_the_way_jira_does() {
    let (mut world, rows, epics) = world();
    let cases: [Case; 12] = [
        ("parent in (E1)", |r| r.parent == Some("E1")),
        ("parent is EMPTY", |r| r.parent.is_none()),
        ("(parent in (E1) OR parent is EMPTY)", |r| {
            r.parent.is_none() || r.parent == Some("E1")
        }),
        ("parent in (E1, E2)", |r| r.parent.is_some()),
        ("assignee in (\"MANAGER\")", |r| {
            r.assignee == Some(MANAGER_ID)
        }),
        ("assignee is EMPTY", |r| r.assignee.is_none()),
        ("(assignee in (\"MANAGER\") OR assignee is EMPTY)", |r| {
            r.assignee.is_none() || r.assignee == Some(MANAGER_ID)
        }),
        ("assignee in (\"MANAGER\", \"RILEY\")", |r| {
            r.assignee.is_some()
        }),
        ("priority in (\"High\", \"Highest\")", |r| {
            r.priority == "High" || r.priority == "Highest"
        }),
        ("priority in (\"Medium\")", |r| r.priority == "Medium"),
        ("status in (\"In Progress\", \"In Review\")", |r| {
            r.status == "In Progress" || r.status == "In Review"
        }),
        ("status in (\"Done\")", |r| r.status == "Done"),
    ];

    for (clause, holds) in cases {
        expect(&mut world, &rows, &epics, clause, holds);
    }
}

#[test]
fn the_label_picker_reads_any_all_and_none_the_way_jira_does() {
    let (mut world, rows, epics) = world();
    let has = |row: &Row, label: &str| row.labels.contains(&label);

    expect(&mut world, &rows, &epics, "labels in (\"a\", \"b\")", |r| {
        r.labels.iter().any(|l| *l == "a" || *l == "b")
    });
    expect(
        &mut world,
        &rows,
        &epics,
        "labels = \"a\" AND labels = \"b\"",
        |r| has(r, "a") && has(r, "b"),
    );
    expect(&mut world, &rows, &epics, "labels is EMPTY", |r| {
        r.labels.is_empty()
    });
    expect(
        &mut world,
        &rows,
        &epics,
        "(labels in (\"a\", \"b\") OR labels is EMPTY)",
        |r| r.labels.is_empty() || has(r, "a") || has(r, "b"),
    );
}

#[test]
fn the_pickers_narrow_each_other_and_the_text() {
    let (mut world, rows, epics) = world();

    expect(
        &mut world,
        &rows,
        &epics,
        "assignee in (\"MANAGER\") AND priority in (\"High\") AND labels in (\"a\")",
        |r| r.assignee == Some(MANAGER_ID) && r.priority == "High" && has_label(r, "a"),
    );
    expect(
        &mut world,
        &rows,
        &epics,
        "(parent in (E2) OR parent is EMPTY) AND assignee is EMPTY AND text ~ \"issue\"",
        |r| r.parent != Some("E1") && r.assignee.is_none(),
    );
}

fn has_label(row: &Row, label: &str) -> bool {
    row.labels.contains(&label)
}

#[test]
fn a_value_no_issue_carries_answers_an_empty_page_that_counts_zero() {
    let (mut world, rows, epics) = world();

    expect(
        &mut world,
        &rows,
        &epics,
        "priority in (\"Lowest\")",
        |_| false,
    );
    expect(&mut world, &rows, &epics, "status in (\"Done\")", |r| {
        r.status == "Done"
    });
}

#[test]
fn the_done_window_holds_under_every_clause() {
    let (mut world, rows, epics) = world();
    let old = rows.iter().find(|row| row.group == "old").unwrap();

    let found = keys(
        &mut world,
        &jql(DONE, &[format!("parent in ({})", epics[0])], true),
    );

    assert!(!found.contains(&old.key));
}

#[test]
fn a_pick_keeps_priority_then_the_most_recent_update() {
    let (mut world, rows, _) = world();
    let todo: Vec<&Row> = rows.iter().filter(|row| row.group == "to do").collect();
    let rank = |priority: &str| {
        ["Highest", "High", "Medium", "Low", "Lowest"]
            .iter()
            .position(|name| *name == priority)
            .unwrap()
    };
    let mut want: Vec<(usize, i64, String)> = todo
        .iter()
        .zip(PICKS.iter().filter(|pick| pick.group == "to do"))
        .map(|(row, pick)| (rank(row.priority), pick.age, row.key.clone()))
        .collect();
    want.sort();

    let found = keys(&mut world, &jql(TODO, &[], true));

    assert_eq!(
        found,
        want.into_iter().map(|(_, _, key)| key).collect::<Vec<_>>()
    );
}

#[test]
fn an_or_outside_one_field_in_parentheses_is_refused_by_search_and_count() {
    let (mut world, _, _) = world();
    let message =
        "Error in the JQL Query: The fake Jira takes OR only between clauses of one field.";

    for clause in [
        "(parent in (CASE-1) OR labels is EMPTY)",
        "parent is EMPTY OR labels is EMPTY",
        "(parent in (CASE-1) OR (parent is EMPTY))",
    ] {
        let text = jql(TODO, &[clause.to_owned()], true);
        assert_eq!(refusal(&mut world, &text), message, "{clause}");
        assert!(world.count(&text).is_err(), "{clause}");
    }
    assert!(
        refusal(
            &mut world,
            &jql(TODO, &["summary ~ \"export\"".to_owned()], true)
        )
        .contains("summary")
    );
}

#[test]
#[should_panic(expected = "400")]
fn a_refused_query_never_reads_as_a_search_with_no_matches() {
    let (mut world, _, _) = world();

    keys(&mut world, "project = CASE AND summary ~ \"export\"");
}
