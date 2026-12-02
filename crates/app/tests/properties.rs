#![allow(clippy::unwrap_used)]

use gpui::{AssetSource as _, Bounds, Pixels, Role, TestAppContext, px};
use j4m_app::assets::{AppAssets, lock_icon};
use j4m_core::copy;
use jira_api::fake::world::MANAGER_ID;
use jira_api::fake::{Call, FakeJira};
use jira_api::parse_jira_time;
use serde_json::{Value, json};
use support::screen_fields::{with_app_people, with_date_times, with_texts};
use support::{
    Setup, TOKEN, Ui, assert_no_token, assert_toast_clears_at_four_seconds, created, none,
    open_case_3_with_its_read_refused, property_labels, screen_field, some,
};

mod support;

const BROWSE: &str = "https://acme-labs.atlassian.net/browse/";
const SIDEBAR: f32 = 240.;

fn criteria() -> Value {
    json!({
        "type": "doc",
        "version": 1,
        "content": [
            {"type": "heading", "attrs": {"level": 2}, "content": [{"type": "text", "text": "Goal"}]},
            {"type": "paragraph", "content": [
                {"type": "text", "text": "Show the "},
                {"type": "text", "text": "audit trail", "marks": [{"type": "strong"}]}
            ]},
            {"type": "bulletList", "content": [
                {"type": "listItem", "content": [
                    {"type": "paragraph", "content": [{"type": "text", "text": "first"}]}
                ]},
                {"type": "listItem", "content": [
                    {"type": "paragraph", "content": [{"type": "text", "text": "second"}]}
                ]}
            ]}
        ]
    })
}

fn rule_only() -> Value {
    json!({"type": "doc", "version": 1, "content": [{"type": "rule"}]})
}

struct Story {
    fake: FakeJira,
    key: String,
    criteria: String,
}

fn story_with(criteria_value: Option<Value>) -> Story {
    let fake = FakeJira::mockup_world();
    let like = "CASE-4";
    let criteria_id = screen_field(&fake, like, "Acceptance criteria");
    let reviewer = screen_field(&fake, like, "Reviewer");
    let points = screen_field(&fake, like, "Story Points");
    let epic = created(&fake, "CASE", "Epic", "Checkout revamp", &json!({}));
    let mut extra = json!({
        "parent": {"key": epic},
        "labels": ["j4m-edit-screen", "j4m-urgent"],
        reviewer: {"accountId": MANAGER_ID},
        points: 5,
    });
    if let Some(value) = criteria_value {
        extra[criteria_id.as_str()] = value;
    }
    let key = created(&fake, "CASE", "Story", "Show the trail", &extra);
    Story {
        fake,
        key,
        criteria: criteria_id,
    }
}

struct Bug {
    fake: FakeJira,
    key: String,
    cause: String,
}

fn bug_with(cause: Option<Value>) -> Bug {
    let fake = FakeJira::mockup_world();
    let id = screen_field(&fake, "CASE-5", "Root cause");
    let severity = screen_field(&fake, "CASE-5", "Severity");
    let mut extra = json!({ severity: {"value": "S2 Major"} });
    if let Some(value) = cause {
        extra[id.as_str()] = value;
    }
    let key = created(&fake, "CASE", "Bug", "Upload fails", &extra);
    Bug {
        fake,
        key,
        cause: id,
    }
}

fn backend_database() -> Value {
    json!({"value": "Backend", "child": {"value": "Database"}})
}

fn open_bug(cx: &mut TestAppContext, cause: Option<Value>) -> (Ui<'_>, Bug) {
    let bug = bug_with(cause);
    let mut ui = Ui::signed_in_with(cx, &bug.fake);
    ui.open_issue(&bug.key);
    (ui, bug)
}

#[gpui::test]
fn the_column_lists_status_then_the_leading_rows_then_the_filled_fields(cx: &mut TestAppContext) {
    let story = story_with(Some(criteria()));
    let mut ui = Ui::signed_in_with(cx, &story.fake);
    ui.open_issue(&story.key);
    let labels = property_labels(&mut ui);
    assert_eq!(
        labels,
        [
            "Status: To Do",
            "Priority: Medium",
            "Assignee: Unassigned",
            "Epic: CASE-9 Checkout revamp",
            "Sprint: Backlog",
            "Labels: j4m-edit-screen, j4m-urgent",
            "Reporter: Ana Ruiz",
            "Reviewer: Ana Ruiz",
            "Story Points: 5",
        ]
    );
    assert_eq!(ui.label("pane-status"), "To Do");
    assert_eq!(ui.label("prop-labels-chip-0"), "j4m-edit-screen");
    assert_eq!(ui.label("prop-labels-chip-1"), "j4m-urgent");
    assert!(!labels.iter().any(|label| label.contains("customfield")));
    ui.assert_unique_ids();
}

#[gpui::test]
fn the_leading_rows_show_their_empty_texts_and_are_not_counted(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let key = created(&fake, "CASE", "Story", "Bare story", &json!({}));
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue(&key);
    let labels = property_labels(&mut ui);
    assert_eq!(
        labels[..7],
        [
            "Status: To Do",
            "Priority: Medium",
            "Assignee: Unassigned",
            "Epic: None",
            "Sprint: Backlog",
            "Labels: None",
            "Reporter: Ana Ruiz",
        ]
    );
    assert_eq!(labels.len(), 7);
    assert_eq!(ui.label("empty-fields"), copy::empty_field_count(11));
}

#[gpui::test]
fn the_line_counts_reveals_and_hides_the_empty_fields_without_a_request(cx: &mut TestAppContext) {
    let story = story_with(Some(criteria()));
    let mut ui = Ui::signed_in_with(cx, &story.fake);
    ui.open_issue(&story.key);
    let before = ui.rig.jira.requests().len();
    assert_eq!(ui.label("empty-fields"), copy::empty_field_count(8));
    ui.click("empty-fields");
    assert_eq!(ui.label("empty-fields"), copy::HIDE_EMPTY_FIELDS);
    let labels = property_labels(&mut ui);
    assert_eq!(
        labels[9..],
        [
            "QA engineer: None",
            "Approvers: None",
            "Components: None",
            "Fix versions: None",
            "Due date: None",
            "Team: None",
            "Flagged: None",
        ]
    );
    ui.click("empty-fields");
    assert_eq!(ui.label("empty-fields"), copy::empty_field_count(8));
    assert_eq!(property_labels(&mut ui).len(), 9);
    assert_eq!(ui.rig.jira.requests().len(), before);
}

#[gpui::test]
fn a_story_with_every_field_filled_shows_no_empty_fields_line(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let points = screen_field(&fake, "CASE-4", "Story Points");
    let reviewer = screen_field(&fake, "CASE-4", "Reviewer");
    let qa = screen_field(&fake, "CASE-4", "QA engineer");
    let approvers = screen_field(&fake, "CASE-4", "Approvers");
    let criteria_id = screen_field(&fake, "CASE-4", "Acceptance criteria");
    let flagged = screen_field(&fake, "CASE-4", "Flagged");
    let key = created(
        &fake,
        "CASE",
        "Story",
        "Nearly full",
        &json!({
            points: 3,
            reviewer: {"accountId": MANAGER_ID},
            qa: {"accountId": MANAGER_ID},
            approvers: [{"accountId": MANAGER_ID}],
            "components": [{"id": "10300"}],
            "fixVersions": [{"id": "10400"}],
            "duedate": "2026-12-01",
            criteria_id: criteria(),
            "environment": criteria(),
            flagged: [{"value": "Impediment"}],
        }),
    );
    fake.with_world(|world| {
        world.issue_mut(&key).unwrap().extra.insert(
            "cf[Team]".to_owned(),
            json!({"id": "team-1", "name": "Platform"}),
        );
    });
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue(&key);
    assert!(!ui.has("empty-fields"), "{:?}", property_labels(&mut ui));
}

fn assert_one_button_on_the_paragraph(ui: &mut Ui<'_>, id: &str, body: &str) {
    let covered: Vec<String> = ui.within(id).into_iter().map(|node| node.id).collect();
    for part in ["heading", body] {
        assert!(covered.contains(&format!("{id}-{part}")), "{covered:?}");
    }
    assert_eq!(ui.ids_of(id, Role::Button), [format!("{id}-edit")]);
}

#[gpui::test]
fn a_paragraph_field_sits_under_the_description_and_never_in_the_column(cx: &mut TestAppContext) {
    let story = story_with(Some(criteria()));
    let mut ui = Ui::signed_in_with(cx, &story.fake);
    ui.open_issue(&story.key);
    let id = format!("paragraph-{}", story.criteria);
    assert_eq!(ui.label(&format!("{id}-heading")), "Acceptance criteria");
    for (at, text) in [
        (0, "Goal"),
        (1, "Show the audit trail"),
        (4, "first"),
        (6, "second"),
    ] {
        assert_eq!(ui.label(&format!("{id}-block-{at}")), text);
    }
    assert_eq!(ui.node(&format!("{id}-block-2")).role, Role::List);
    assert!(
        !property_labels(&mut ui)
            .iter()
            .any(|label| label.starts_with("Acceptance criteria"))
    );
    assert_one_button_on_the_paragraph(&mut ui, &id, "block-0");
}

#[gpui::test]
fn a_paragraph_field_sits_in_the_main_column_under_the_title(cx: &mut TestAppContext) {
    let story = story_with(Some(criteria()));
    let mut ui = Ui::signed_in_with(cx, &story.fake);
    ui.open_issue(&story.key);
    let id = format!("paragraph-{}", story.criteria);
    let main = ui.bounds("pane-main");
    let column = ui.bounds("pane-properties");
    let mut above = ui.bounds("pane-title").bottom();
    for part in ["heading", "block-0", "block-1", "block-2"] {
        let part = format!("{id}-{part}");
        let found = ui.bounds(&part);
        assert_between(&part, found, main);
        assert!(found.right() <= column.left(), "{part} at {found:?}");
        assert!(found.top() >= above, "{part} at {found:?} above {above:?}");
        above = found.bottom();
    }
}

#[gpui::test]
fn a_screen_with_no_paragraph_field_shows_no_paragraph_heading(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| {
        world.set_issue_screen(
            "CASE-3",
            &[
                "summary!",
                "issuetype!",
                "project!",
                "reporter!",
                "priority",
                "assignee",
                "parent",
                "cf[Sprint]",
                "labels",
                "components",
            ],
        );
    });
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-3");
    ui.click("empty-fields");
    some(property_labels(&mut ui));
    none(
        ui.nodes()
            .into_iter()
            .filter(|node| node.id.starts_with("paragraph-")),
    );
}

#[gpui::test]
fn an_empty_paragraph_is_hidden_counted_and_shown_as_empty_when_revealed(cx: &mut TestAppContext) {
    let story = story_with(Some(rule_only()));
    let mut ui = Ui::signed_in_with(cx, &story.fake);
    ui.open_issue(&story.key);
    let id = format!("paragraph-{}", story.criteria);
    assert!(!ui.has(&format!("{id}-heading")));
    assert_eq!(ui.label("empty-fields"), copy::empty_field_count(9));
    ui.click("empty-fields");
    assert_eq!(ui.label(&format!("{id}-heading")), "Acceptance criteria");
    assert_eq!(ui.label(&format!("{id}-empty")), copy::EMPTY_PARAGRAPH);
    assert_one_button_on_the_paragraph(&mut ui, &id, "empty");
    assert_eq!(
        ui.label(&format!("{id}-edit")),
        copy::add_label("Acceptance criteria")
    );
    ui.click("empty-fields");
    assert!(!ui.has(&format!("{id}-heading")));
}

#[gpui::test]
fn dates_and_times_read_in_the_managers_zone_against_the_current_year(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let task = stored(
        &fake,
        "Task",
        &[
            (
                "cf[Regions]",
                json!([{"value": "EMEA"}, {"value": "Nordics"}]),
            ),
            ("cf[Go-live]", json!("2025-12-31")),
            ("cf[Ticket ref]", json!("OPS-4412")),
            (
                "cf[Runbook]",
                json!("https://wiki.example.com/runbooks/cutover"),
            ),
            ("duedate", json!("2026-01-01")),
        ],
    );
    let id = |name: &str| format!("prop-{}", screen_field(&fake, &task, name));
    let rig = Setup::new().jira(&fake).start();
    let winter = parse_jira_time("2026-01-01T00:00:00.000+0000").unwrap();
    rig.clock.set_offsets(&[(0, 3_600), (winter, 7_200)]);
    let mut ui = with_date_times(
        rig,
        &[
            ("window-opens", "2026-11-26T23:30:00.000+0000"),
            ("window-closed", "2025-11-27T14:30:00.000+0000"),
        ],
    )
    .open(cx);
    ui.sign_in();
    ui.open_issue(&task);
    for (row, label) in [
        (id("Go-live"), "Go-live: Dec 31, 2025"),
        (id("Due date"), "Due date: Jan 1"),
        (id("Ticket ref"), "Ticket ref: OPS-4412"),
        (
            id("Runbook"),
            "Runbook: https://wiki.example.com/runbooks/cutover",
        ),
        (
            "prop-window-opens".to_owned(),
            "window-opens: Nov 27, 01:30",
        ),
        (
            "prop-window-closed".to_owned(),
            "window-closed: Nov 27, 2025, 15:30",
        ),
    ] {
        assert_eq!(ui.label(&row), label);
    }
    let regions = id("Regions");
    assert_eq!(ui.label(&format!("{regions}-chip-0")), "EMEA");
    assert_eq!(ui.label(&format!("{regions}-chip-1")), "Nordics");
}

#[gpui::test]
fn a_zero_is_a_value_and_is_not_counted_as_empty(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let story = stored(&fake, "Story", &[("cf[Story Points]", json!(0))]);
    let points = screen_field(&fake, &story, "Story Points");
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue(&story);
    assert_eq!(ui.label(&format!("prop-{points}")), "Story Points: 0");
    assert_eq!(ui.label("empty-fields"), copy::empty_field_count(10));
}

#[gpui::test]
fn the_locked_field_carries_the_lock_and_a_supported_row_does_not(cx: &mut TestAppContext) {
    let (mut ui, bug) = open_bug(cx, Some(backend_database()));
    let lock = format!("prop-{}-lock", bug.cause);
    assert_eq!(
        ui.label(&lock),
        copy::locked_label("Root cause", "Backend > Database")
    );
    let buttons = ui.ids_of("properties", Role::Button);
    assert_eq!(buttons, [lock, "empty-fields".to_owned()]);
    ui.assert_unique_ids();
}

#[gpui::test]
fn a_narrow_window_keeps_the_close_button_and_the_whole_column_in_view(cx: &mut TestAppContext) {
    let (mut ui, _bug) = open_bug(cx, Some(backend_database()));
    ui.resize(1100., 720.);
    for selector in ["pane-close", "pane-properties"] {
        let found = ui.bounds(selector);
        assert!(
            found.left() >= px(0.) && found.right() <= px(1100.),
            "{selector} at {found:?}"
        );
    }
    let pane = ui.bounds("issue-pane").left();
    let list = pane - px(SIDEBAR);
    assert!(list >= px(360.), "the issue list is {list:?} wide");
    for selector in ["issues-indicator", "issues-filters"] {
        let found = ui.bounds(selector);
        assert!(found.right() <= pane, "{selector} at {found:?}");
    }
}

#[gpui::test]
fn the_pane_keeps_the_whole_locked_value_at_1280(cx: &mut TestAppContext) {
    let (mut ui, bug) = open_bug(cx, Some(backend_database()));
    let lock = format!("prop-{}-lock", bug.cause);
    let whole = ui.bounds(&lock).size.width;
    ui.resize(1280., 800.);
    let pane = ui.bounds("issue-pane");
    assert_eq!(pane.right(), px(1280.));
    let column = ui.bounds("pane-properties");
    let value = ui.bounds(&lock);
    assert_eq!(value.size.width, whole);
    assert!(value.right() <= column.right(), "{value:?} past {column:?}");
}

#[gpui::test]
fn the_open_pane_leaves_every_title_in_the_list_readable(cx: &mut TestAppContext) {
    let (mut ui, _bug) = open_bug(cx, Some(backend_database()));
    for (width, height, readable) in [(1000., 720., 60.), (1280., 800., 60.), (1600., 800., 130.)] {
        ui.resize(width, height);
        let rows = ui.rows();
        let mut measured = 0;
        for key in rows {
            let selector: &'static str = Box::leak(format!("issue-{key}-summary").into_boxed_str());
            let Some(title) = ui.cx.debug_bounds(selector) else {
                continue;
            };
            let assignee = ui.bounds(&format!("issue-{key}-assignee"));
            assert!(
                title.size.width >= px(readable),
                "{key} at {width}: title {title:?}"
            );
            assert!(
                assignee.right() <= ui.bounds("issue-pane").left(),
                "{key} at {width}: assignee {assignee:?}"
            );
            measured += 1;
        }
        assert!(measured > 3, "{measured} rows measured at {width}");
    }
}

#[gpui::test]
fn a_wide_window_keeps_status_and_type_beside_the_open_pane(cx: &mut TestAppContext) {
    let (mut ui, bug) = open_bug(cx, Some(backend_database()));
    ui.resize(1920., 1080.);
    assert!(ui.has(&format!("issue-{}-type", bug.key)));
    assert_eq!(ui.bounds("issue-pane").size.width, px(660.));
    ui.resize(1280., 800.);
    assert!(!ui.has(&format!("issue-{}-type", bug.key)));
    ui.press("escape");
    assert!(ui.has(&format!("issue-{}-type", bug.key)));
}

fn long(word: &str) -> String {
    format!("{}{}", word.repeat(30), format!(" {word}").repeat(30))
}

fn unbroken(word: &str) -> String {
    word.repeat(40)
}

fn stored(fake: &FakeJira, kind: &str, values: &[(&str, Value)]) -> String {
    fake.with_world(|world| {
        let key = world.add_issue("CASE", kind, "Long values", "To Do", "Medium");
        let issue = world.issue_mut(&key).unwrap();
        for (label, value) in values {
            issue.extra.insert((*label).to_owned(), value.clone());
        }
        key
    })
}

fn long_values() -> (FakeJira, [String; 3]) {
    let fake = FakeJira::mockup_world();
    let status = unbroken("Waiting");
    let person = |word: &str| json!({"accountId": word, "displayName": long(word)});
    let named = |word: &str| json!([{"name": unbroken(word)}, {"name": long(word)}]);
    let options = |word: &str| json!([{"value": unbroken(word)}, {"value": long(word)}]);
    let bug = stored(
        &fake,
        "Bug",
        &[
            ("components", named("Intake")),
            ("fixVersions", named("2026")),
            ("versions", named("2027")),
            ("cf[Severity]", json!({"value": unbroken("Severe")})),
            ("cf[Reviewer]", person("Reviewer")),
            ("cf[Root cause]", json!({"value": long("Backend")})),
        ],
    );
    let story = stored(
        &fake,
        "Story",
        &[("cf[Approvers]", json!([person("Ana"), person("Dana")]))],
    );
    let task = stored(&fake, "Task", &[("cf[Regions]", options("Nordics"))]);
    fake.with_world(|world| {
        world.add_status("CASE", &status, "new");
        world.add_person("long-person", &long("Assignee"));
        let issue = world.issue_mut(&bug).unwrap();
        issue.status = status;
        issue.assignee = Some("long-person".to_owned());
        issue.labels = vec![unbroken("label"), long("label")];
    });
    (fake, [bug, story, task])
}

fn assert_inside_the_column(ui: &mut Ui<'_>) {
    let column = ui.bounds("pane-properties");
    let found: Vec<String> = ui
        .within("properties")
        .into_iter()
        .map(|node| node.id)
        .filter(|id| id != "properties")
        .collect();
    some(&found);
    for id in &found {
        assert_between(id, ui.bounds(id), column);
        let value: &'static str = Box::leak(format!("{id}-value").into_boxed_str());
        if let Some(value_bounds) = ui.cx.debug_bounds(value) {
            assert_between(value, value_bounds, column);
        }
    }
}

fn assert_between(id: &str, inner: Bounds<Pixels>, outer: Bounds<Pixels>) {
    assert!(
        inner.left() >= outer.left() && inner.right() <= outer.right(),
        "{id} at {inner:?} leaves {outer:?}"
    );
}

#[gpui::test]
fn a_long_value_of_every_shape_stays_inside_the_column(cx: &mut TestAppContext) {
    let (fake, keys) = long_values();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.resize(1100., 4000.);
    for key in keys {
        ui.open_issue(&key);
        assert_inside_the_column(&mut ui);
    }
}

const PARAGRAPH_LINES: usize = 1_000;

fn lines(count: usize) -> Value {
    let content: Vec<Value> = (0..count)
        .map(|at| {
            json!({"type": "paragraph", "content": [{"type": "text", "text": format!("Line {at}")}]})
        })
        .collect();
    json!({"type": "doc", "version": 1, "content": content})
}

fn full_screens(ticket: &str) -> (FakeJira, [String; 2]) {
    let fake = FakeJira::mockup_world();
    let manager = json!({"accountId": MANAGER_ID, "displayName": "Ana Ruiz"});
    let named = json!([{"name": "Intake"}]);
    let sprint = json!([{"id": 1, "name": "Sprint 15", "state": "active"}]);
    let team = json!({"id": "team-1", "name": "Platform"});
    let flagged = json!([{"value": "Impediment"}]);
    let environment = criteria();
    let task = stored(
        &fake,
        "Task",
        &[
            ("cf[Reviewer]", manager.clone()),
            ("cf[Sprint]", sprint.clone()),
            ("components", named.clone()),
            ("duedate", json!("2026-12-01")),
            ("cf[Regions]", json!([{"value": "EMEA"}])),
            ("cf[Go-live]", json!("2026-12-31")),
            ("cf[Ticket ref]", json!(ticket)),
            ("cf[Runbook]", json!("https://wiki.example.com/runbooks")),
            ("cf[Team]", team.clone()),
            ("cf[Flagged]", flagged.clone()),
            ("environment", environment.clone()),
        ],
    );
    let story = stored(
        &fake,
        "Story",
        &[
            ("cf[Reviewer]", manager.clone()),
            ("cf[QA engineer]", manager.clone()),
            ("cf[Approvers]", json!([manager])),
            ("cf[Story Points]", json!(5)),
            ("cf[Sprint]", sprint),
            ("components", named.clone()),
            ("fixVersions", named),
            ("duedate", json!("2026-12-01")),
            ("cf[Acceptance criteria]", lines(PARAGRAPH_LINES)),
            ("cf[Team]", team),
            ("cf[Flagged]", flagged),
            ("environment", environment),
        ],
    );
    fake.with_world(|world| {
        let epic = world.add_issue("CASE", "Epic", "Intake", "To Do", "Medium");
        for key in [&task, &story] {
            let issue = world.issue_mut(key).unwrap();
            issue.assignee = Some(MANAGER_ID.to_owned());
            issue.parent = Some(epic.clone());
            issue.labels = vec!["j4m-full".into()];
        }
    });
    (fake, [task, story])
}

fn assert_j_moves_from(ui: &mut Ui<'_>, key: &str) {
    ui.press("j");
    let moved = ui.selected_rows();
    assert_eq!(moved.len(), 1);
    assert_ne!(moved[0], key);
    assert_eq!(ui.pane_key().as_ref(), moved.first());
}

#[gpui::test]
fn full_screens_with_very_long_values_stay_inside_the_pane(cx: &mut TestAppContext) {
    let ticket = "OPS-4412 ".repeat(222) + "OP";
    assert_eq!(ticket.len(), 2_000);
    let (fake, [task, story]) = full_screens(&ticket);
    let ticket_id = screen_field(&fake, &task, "Ticket ref");
    let criteria_id = screen_field(&fake, &story, "Acceptance criteria");
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.resize(1280., 800.);

    ui.open_issue(&task);
    ui.await_has(&format!("prop-{ticket_id}"));
    assert!(!ui.has("empty-fields"), "{:?}", property_labels(&mut ui));
    assert_eq!(property_labels(&mut ui).len(), 16);
    assert_eq!(
        ui.label(&format!("prop-{ticket_id}")),
        copy::property_label("Ticket ref", &ticket)
    );
    assert_inside_the_column(&mut ui);
    let value = ui.bounds(&format!("prop-{ticket_id}-value"));
    assert_between("Ticket ref", value, ui.bounds("pane-properties"));
    assert_j_moves_from(&mut ui, &task);

    ui.open_issue(&story);
    ui.await_has(&format!("paragraph-{criteria_id}-block-0"));
    assert!(!ui.has("empty-fields"), "{:?}", property_labels(&mut ui));
    assert_eq!(property_labels(&mut ui).len(), 16);
    for at in 0..PARAGRAPH_LINES {
        let line = format!("paragraph-{criteria_id}-block-{at}");
        assert_eq!(ui.label(&line), format!("Line {at}"));
    }
    assert_inside_the_column(&mut ui);
    assert_j_moves_from(&mut ui, &story);
}

#[gpui::test]
fn eighty_fields_a_long_value_and_a_long_paragraph_stay_inside_the_pane(cx: &mut TestAppContext) {
    let long_text = "OPS-4412 ".repeat(222) + "OP";
    let texts: Vec<(String, String)> = (0..80)
        .map(|at| {
            let text = if at == 40 {
                long_text.clone()
            } else {
                format!("Value {at}")
            };
            (format!("customfield_9{at:04}"), text)
        })
        .collect();
    let (fake, [_, story]) = full_screens("OPS-1");
    let criteria_id = screen_field(&fake, &story, "Acceptance criteria");
    let rig = Setup::new().jira(&fake).start();
    let mut ui = with_texts(rig, &texts).open(cx);
    ui.sign_in();
    ui.resize(1280., 800.);
    ui.open_issue(&story);
    ui.await_has("prop-customfield_90079");
    assert_eq!(property_labels(&mut ui).len(), 16 + 80);
    assert_eq!(
        ui.label("prop-customfield_90040"),
        copy::property_label("customfield_90040", &long_text)
    );
    let last = format!("paragraph-{criteria_id}-block-{}", PARAGRAPH_LINES - 1);
    assert_eq!(ui.label(&last), format!("Line {}", PARAGRAPH_LINES - 1));
    assert_inside_the_column(&mut ui);
    assert_j_moves_from(&mut ui, &story);
}

#[gpui::test]
fn the_locked_value_carries_a_lock_mark_the_app_can_load(cx: &mut TestAppContext) {
    let mark = lock_icon();
    let bytes = AppAssets.load(&mark).unwrap();
    some(bytes.iter().flat_map(|bytes| bytes.iter()));
    let (mut ui, bug) = open_bug(cx, Some(backend_database()));
    let lock = ui.node(&format!("prop-{}-lock", bug.cause));
    assert_eq!(lock.mark, Some(mark.to_string()));
}

#[gpui::test]
fn the_lock_opens_the_issue_in_the_browser_and_keeps_the_pane(cx: &mut TestAppContext) {
    let (mut ui, bug) = open_bug(cx, Some(backend_database()));
    let lock = format!("prop-{}-lock", bug.cause);
    let url = format!("{BROWSE}{}", bug.key);
    ui.click("empty-fields");
    ui.click(&lock);
    assert_eq!(ui.opened_urls(), std::slice::from_ref(&url));
    assert_eq!(ui.pane_key().as_deref(), Some(bug.key.as_str()));
    assert_eq!(ui.label("empty-fields"), copy::HIDE_EMPTY_FIELDS);
    ui.tab_to(&lock);
    ui.activate("enter");
    ui.activate("space");
    assert_eq!(ui.opened_urls(), [url.clone(), url.clone(), url]);
    assert!(!ui.has("message-dismiss"));
}

#[gpui::test]
fn the_people_fields_of_an_app_are_locked_and_open_the_browser(cx: &mut TestAppContext) {
    let bug = bug_with(Some(backend_database()));
    let rig = Setup::new().jira(&bug.fake).start();
    let person = |name: &str| json!({"accountId": name, "displayName": name});
    let mut ui = with_app_people(
        rig,
        ("approver", person("Ana Ruiz")),
        ("participants", json!([person("Ben Ito"), person("Cy Roy")])),
    )
    .open(cx);
    ui.sign_in();
    ui.open_issue(&bug.key);
    for (id, value) in [
        ("approver", "Ana Ruiz"),
        ("participants", "Ben Ito, Cy Roy"),
    ] {
        let lock = format!("prop-{id}-lock");
        assert_eq!(ui.label(&lock), copy::locked_label(id, value));
        ui.click(&lock);
    }
    let url = format!("{BROWSE}{}", bug.key);
    assert_eq!(ui.opened_urls(), [url.clone(), url]);
}

#[gpui::test]
fn an_empty_locked_field_is_revealed_with_none_and_its_lock(cx: &mut TestAppContext) {
    let (mut ui, bug) = open_bug(cx, None);
    let lock = format!("prop-{}-lock", bug.cause);
    assert!(!ui.has(&lock));
    ui.click("empty-fields");
    assert_eq!(ui.label(&lock), copy::locked_label("Root cause", "None"));
    ui.click(&lock);
    assert_eq!(ui.opened_urls(), [format!("{BROWSE}{}", bug.key)]);
}

#[gpui::test]
fn a_browser_that_cannot_open_shows_the_toast_from_the_lock(cx: &mut TestAppContext) {
    let (mut ui, bug) = open_bug(cx, Some(backend_database()));
    ui.rig.opener.refuse(true);
    ui.tab_to(&format!("prop-{}-lock", bug.cause));
    ui.activate("enter");
    let url = format!("{BROWSE}{}", bug.key);
    ui.settle();
    assert_eq!(ui.label("message"), copy::browser_failed(&url));
    assert_toast_clears_at_four_seconds(&mut ui, "issue-pane");
}

#[gpui::test]
fn a_supported_row_is_a_tab_stop_and_tabbing_adds_no_request(cx: &mut TestAppContext) {
    let story = story_with(Some(criteria()));
    let mut ui = Ui::signed_in_with(cx, &story.fake);
    ui.open_issue(&story.key);
    let before = ui.rig.jira.requests().len();
    let stops: Vec<String> = ui.tab_stops(80).into_iter().flatten().collect();
    for id in ["priority", "assignee", "parent", "labels"] {
        assert!(stops.contains(&format!("prop-{id}-value")), "{id}");
    }
    assert!(stops.contains(&"empty-fields".to_owned()));
    assert!(stops.contains(&format!("paragraph-{}-edit", story.criteria)));
    for read_only in ["prop-status-value", "prop-reporter-value"] {
        assert!(!stops.contains(&read_only.to_owned()), "{read_only}");
    }
    assert_eq!(ui.opened_urls(), Vec::<String>::new());
    assert_eq!(ui.rig.jira.requests().len(), before);
}

#[gpui::test]
fn a_click_on_a_supported_field_opens_its_picker_and_writes_nothing(cx: &mut TestAppContext) {
    let story = story_with(Some(criteria()));
    let mut ui = Ui::signed_in_with(cx, &story.fake);
    ui.open_issue(&story.key);
    ui.rig.opener.refuse(true);
    let writes = ui.writes();
    let message = ui.message();
    for target in ["prop-priority-value", "prop-labels-chip-0"] {
        ui.pointer_click_id(target);
        assert!(ui.has("prop-list-search"), "{target}");
        ui.press("escape");
        assert!(!ui.has("prop-list-search"), "{target}");
    }
    ui.pointer_click_id(&format!("paragraph-{}-block-0", story.criteria));
    assert!(!ui.has("prop-list-search"));
    assert_eq!(ui.rig.opener.attempts(), Vec::<String>::new());
    assert_eq!(ui.message(), message);
    assert!(!ui.has("message-dismiss"));
    assert_eq!(ui.writes(), writes);
}

#[gpui::test]
fn fields_outside_the_edit_screen_never_show(cx: &mut TestAppContext) {
    let (mut ui, _bug) = open_bug(cx, Some(backend_database()));
    ui.click("empty-fields");
    for label in property_labels(&mut ui) {
        for hidden in ["Creator", "Created", "Updated"] {
            assert!(!label.starts_with(hidden), "{label}");
        }
    }
}

#[gpui::test]
fn nothing_shows_while_the_read_is_pending_or_failed(cx: &mut TestAppContext) {
    let (fake, mut ui) = open_case_3_with_its_read_refused(cx);
    assert!(ui.has("pane-error"));
    none(property_labels(&mut ui));
    assert!(!ui.has("empty-fields"));
    let held = fake.hold(Call::ReadIssue);
    ui.click("pane-retry");
    assert!(!ui.has("properties"));
    assert!(!ui.has("empty-fields"));
    held.release();
    ui.settle();
    some(property_labels(&mut ui));
    assert_eq!(
        ui.label("empty-fields"),
        copy::empty_field_count(count_in(&mut ui))
    );
}

fn count_in(ui: &mut Ui<'_>) -> usize {
    ui.label("empty-fields")
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

#[gpui::test]
fn a_reopened_pane_reads_again_and_starts_collapsed(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-3");
    for (close, reads) in [("escape", 2), ("pane-close", 3)] {
        ui.click("empty-fields");
        assert_eq!(ui.label("empty-fields"), copy::HIDE_EMPTY_FIELDS);
        if close == "escape" {
            ui.press(close);
        } else {
            ui.click(close);
        }
        assert!(!ui.has("issue-pane"));
        ui.open_issue("CASE-3");
        assert_eq!(ui.read_keys(), vec!["CASE-3"; reads]);
        assert_eq!(ui.label("empty-fields"), copy::empty_field_count(10));
    }
}

#[gpui::test]
fn a_move_while_the_next_read_is_held_shows_no_properties_then_collapsed_rows(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-1");
    assert_eq!(ui.label("empty-fields"), copy::empty_field_count(10));
    ui.click("empty-fields");
    assert_eq!(property_labels(&mut ui).len(), 16);
    let held = fake.hold(Call::ReadIssue);
    ui.press("j");
    assert_eq!(ui.pane_key().as_deref(), Some("CASE-5"));
    for gone in ["properties", "empty-fields"] {
        assert!(!ui.has(gone), "{gone}");
    }
    none(
        ui.nodes()
            .into_iter()
            .filter(|node| node.id.starts_with("prop-") || node.id.starts_with("paragraph-")),
    );
    held.release();
    ui.settle();
    assert_eq!(ui.label("empty-fields"), copy::empty_field_count(10));
    assert_eq!(property_labels(&mut ui).len(), 7);
    none(
        ui.nodes()
            .into_iter()
            .filter(|node| node.id.starts_with("paragraph-")),
    );
}

#[gpui::test]
fn each_issue_draws_its_own_rows_after_its_own_read(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    let first = fake.hold(Call::ReadIssue);
    ui.open_issue("CASE-3");
    assert!(!ui.has("properties"));
    first.release();
    ui.settle();
    let labels = property_labels(&mut ui);
    assert_eq!(labels[0], "Status: To Do");
    ui.open_issue("CASE-4");
    assert_eq!(property_labels(&mut ui)[0], "Status: In Review");
}

#[gpui::test]
fn the_walk_from_the_row_to_the_lock_reads_once_and_writes_nothing(cx: &mut TestAppContext) {
    let bug = bug_with(Some(backend_database()));
    let mut ui = Ui::signed_in_with(cx, &bug.fake);
    bug.fake.clear_requests();
    ui.open_issue(&bug.key);
    ui.tab_to("empty-fields");
    ui.activate("enter");
    assert_eq!(ui.label("empty-fields"), copy::HIDE_EMPTY_FIELDS);
    ui.tab_to(&format!("prop-{}-lock", bug.cause));
    ui.activate("enter");
    assert_eq!(ui.opened_urls(), [format!("{BROWSE}{}", bug.key)]);
    assert_eq!(ui.rig.requests_of(Call::ReadIssue).len(), 1);
    for request in ui.rig.jira.requests() {
        assert!(
            matches!(
                request.call,
                Call::ReadIssue | Call::Transitions | Call::IssueComments
            ),
            "{:?}",
            request.call
        );
    }
}

#[gpui::test]
fn every_row_the_line_and_the_headings_are_reachable_by_role(cx: &mut TestAppContext) {
    let bug = bug_with(Some(backend_database()));
    let id = screen_field(&bug.fake, "CASE-5", "Environment");
    let mut ui = Ui::signed_in_with(cx, &bug.fake);
    ui.open_issue(&bug.key);
    ui.click("empty-fields");
    let rows = ui.ids_of("properties", Role::ListItem);
    some(rows.iter().filter(|row| row.starts_with("prop-")));
    assert!(rows.iter().all(|row| row.starts_with("prop-")));
    assert!(ui.has(&format!("paragraph-{id}-heading")));
    ui.assert_unique_ids();
    let tabs = ui.tab_stops(80);
    assert!(tabs.contains(&Some("empty-fields".to_owned())));
    assert!(tabs.contains(&Some(format!("prop-{}-lock", bug.cause))));
}

#[gpui::test]
fn the_token_appears_nowhere_in_the_properties(cx: &mut TestAppContext) {
    let (mut ui, bug) = open_bug(cx, Some(backend_database()));
    ui.click("empty-fields");
    ui.rig.opener.refuse(true);
    ui.click(&format!("prop-{}-lock", bug.cause));
    assert_no_token(&mut ui);
    assert!(
        ui.opened_urls()
            .iter()
            .chain(ui.rig.opener.attempts().iter())
            .all(|url| !url.contains(TOKEN))
    );
}
