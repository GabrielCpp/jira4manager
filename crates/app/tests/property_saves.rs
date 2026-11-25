#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use adf::from_markdown;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use gpui::{Role, TestAppContext};
use j4m_app::strings;
use j4m_core::copy;
use jira_api::JiraError;
use jira_api::fake::{Call, FakeJira, scenarios, status_400};
use serde_json::{Value, json};
use support::{
    EMAIL, LIST_SEARCH, TOKEN, Ui, assert_no_token, assert_toast_clears_at_four_seconds,
    edit_stored, line_input, list_labels, none, open_pill, open_property, pick_row, retype_line,
    reveal_empty_fields, save_line, screen_field, stored_field, tick_value, value_button,
};

mod support;

const KEY: &str = "CASE-2";
const OTHER: &str = "CASE-4";
const LINE: &str = "empty-fields";
const REFUSED: &str = "The fake refused this call with 400. (HTTP 400)";

type NodeText = (String, String, Option<String>);

fn world() -> FakeJira {
    let fake = FakeJira::mockup_world();
    scenarios::with_create_people(&fake);
    fake.with_world(|world| {
        world.add_person("acc-ana", "Ana");
        world.add_person("acc-ben", "Ben");
    });
    fake
}

fn add_epic(fake: &FakeJira, summary: &str) -> String {
    fake.with_world(|world| world.add_issue("CASE", "Epic", summary, "To Do", "Medium"))
}

fn age_by_two_hours(fake: &FakeJira, key: &str) {
    fake.with_world(|world| world.issue_mut(key).unwrap().updated = -7_200);
}

fn opened<'c>(cx: &'c mut TestAppContext, fake: &FakeJira, key: &str) -> Ui<'c> {
    let mut ui = Ui::signed_in_with(cx, fake);
    ui.advance(Duration::from_secs(3));
    ui.open_issue(key);
    ui
}

fn pick(ui: &mut Ui<'_>, field: &str, row: &str) {
    open_property(ui, field);
    pick_row(ui, row);
}

fn pick_token(ui: &mut Ui<'_>, token: &str) {
    ui.click(&format!("prop-list-option-{token}"));
}

fn pick_person(ui: &mut Ui<'_>, field: &str, typed: &str, account: &str) {
    open_property(ui, field);
    ui.type_text(typed);
    pick_token(ui, account);
}

fn value(ui: &mut Ui<'_>, field: &str) -> String {
    ui.label(&value_button(field))
}

fn assert_saving(ui: &mut Ui<'_>, field: &str, shown: &str) {
    let node = ui.node(&value_button(field));
    assert_eq!(node.label, copy::saving_label(shown));
    assert!(node.handler.is_none(), "{shown} can be pressed");
}

fn assert_settled(ui: &mut Ui<'_>, field: &str, shown: &str) {
    let node = ui.node(&value_button(field));
    assert_eq!(node.label, shown);
    assert!(node.handler.is_some(), "{shown} cannot be pressed");
}

fn marked(ui: &mut Ui<'_>, key: &str) -> bool {
    ui.has(&format!("issue-{key}-saving"))
}

fn assert_marked(ui: &mut Ui<'_>, key: &str) {
    for id in [format!("issue-{key}-saving"), "pane-saving".to_owned()] {
        let node = ui.node(&id);
        assert_eq!(node.role, Role::Status, "{id}");
        assert_eq!(node.label, strings::SAVING, "{id}");
    }
}

fn assert_unmarked(ui: &mut Ui<'_>, key: &str) {
    assert!(!marked(ui, key), "{key} still shows the mark");
    assert!(!ui.has("pane-saving"));
}

fn row_parts(ui: &mut Ui<'_>, key: &str) -> Vec<NodeText> {
    let prefix = format!("issue-{key}-");
    ui.nodes()
        .into_iter()
        .filter(|node| node.id.starts_with(&prefix))
        .map(|node| (node.id, node.label, node.tooltip))
        .collect()
}

fn row_labels(ui: &mut Ui<'_>, key: &str) -> Vec<String> {
    let prefix = format!("issue-{key}-label-");
    let filter = format!("{} ", strings::FILTER_BY_LABEL);
    ui.nodes()
        .into_iter()
        .filter(|node| node.id.starts_with(&prefix))
        .map(|node| node.label.trim_start_matches(&filter).to_owned())
        .collect()
}

fn row_text(ui: &mut Ui<'_>, key: &str, part: &str) -> String {
    ui.label(&format!("issue-{key}-{part}"))
}

fn row_assignee(ui: &mut Ui<'_>, key: &str) -> (String, Option<String>) {
    let node = ui.node(&format!("issue-{key}-assignee"));
    (node.label, node.tooltip)
}

fn person(initial: &str, name: &str) -> (String, Option<String>) {
    (initial.to_owned(), Some(name.to_owned()))
}

fn nobody() -> (String, Option<String>) {
    (copy::UNASSIGNED.to_owned(), None)
}

fn assert_no_toast(ui: &mut Ui<'_>) {
    assert!(!ui.has("message-dismiss"), "{:?}", ui.message());
}

fn toast(field: &str, reason: &str) -> String {
    format!("{KEY} {field} not saved: {reason}")
}

fn count(ui: &Ui<'_>, call: Call) -> usize {
    ui.rig.requests_of(call).len()
}

fn await_count(ui: &mut Ui<'_>, call: Call, wanted: usize) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while count(ui, call) < wanted && Instant::now() < deadline {
        ui.settle();
    }
    ui.settle();
    assert_eq!(count(ui, call), wanted, "{call:?}");
}

fn edit_targets(ui: &Ui<'_>) -> Vec<(String, Value)> {
    ui.rig
        .requests_of(Call::EditIssue)
        .into_iter()
        .map(|request| {
            (
                request.target,
                serde_json::from_str(&request.detail).unwrap(),
            )
        })
        .collect()
}

fn shown_fields(ui: &mut Ui<'_>, fields: &[&str]) -> Vec<String> {
    ui.ids_of("properties", Role::ListItem)
        .into_iter()
        .filter_map(|id| id.strip_prefix("prop-").map(str::to_owned))
        .filter(|id| fields.contains(&id.as_str()))
        .collect()
}

fn pane_nodes(ui: &mut Ui<'_>) -> Vec<(String, String)> {
    ui.within("issue-pane")
        .into_iter()
        .map(|node| (node.id, node.label))
        .collect()
}

fn sign_in_again(ui: &mut Ui<'_>) {
    ui.rig.jira.restore();
    ui.sign_in();
    ui.advance(Duration::from_secs(3));
}

#[gpui::test]
fn the_saving_mark_stays_with_its_issue_until_the_save_ends(cx: &mut TestAppContext) {
    let fake = world();
    let held = fake.hold_on(Call::EditIssue, KEY);
    let mut ui = opened(cx, &fake, KEY);

    pick(&mut ui, "priority", "Low");

    assert_marked(&mut ui, KEY);
    ui.click("pane-close");
    assert!(marked(&mut ui, KEY));
    ui.open_issue(OTHER);
    assert!(marked(&mut ui, KEY));
    assert_unmarked(&mut ui, OTHER);
    assert_settled(&mut ui, "priority", "Priority: Low");
    ui.open_issue(KEY);
    assert_marked(&mut ui, KEY);
    assert_saving(&mut ui, "priority", "Priority: Low");
    ui.assert_unique_ids();
    ui.open_issue(OTHER);

    held.release();
    ui.settle();

    assert_unmarked(&mut ui, KEY);
    assert_unmarked(&mut ui, OTHER);
    ui.open_issue(KEY);
    assert_unmarked(&mut ui, KEY);
    assert_settled(&mut ui, "priority", "Priority: Low");
}

#[gpui::test]
fn a_confirm_shows_the_set_jira_kept_and_no_toast(cx: &mut TestAppContext) {
    let fake = world();
    edit_stored(&fake, OTHER, &json!({"fields": {"labels": ["bug"]}}));
    let read = fake.hold_on(Call::ReadContent, KEY);
    let mut ui = opened(cx, &fake, KEY);

    pick(&mut ui, "labels", "bug");

    assert_saving(&mut ui, "labels", "Labels: bug");
    assert_marked(&mut ui, KEY);
    edit_stored(
        &fake,
        KEY,
        &json!({"update": {"labels": [{"add": "theirs"}]}}),
    );
    read.release();
    ui.settle();

    let reads = ui.rig.requests_of(Call::ReadContent);
    assert_eq!(reads.len(), 1);
    assert_eq!(
        (reads[0].target.as_str(), reads[0].detail.as_str()),
        (KEY, "labels")
    );
    assert_settled(&mut ui, "labels", "Labels: bug, theirs");
    assert_eq!(row_labels(&mut ui, KEY), ["bug", "theirs"]);
    assert_unmarked(&mut ui, KEY);
    assert!(!ui.has("prop-labels-note"));
    assert_no_toast(&mut ui);
}

#[gpui::test]
fn a_failed_read_back_keeps_the_sent_value_with_a_note_until_the_property_or_issue_opens(
    cx: &mut TestAppContext,
) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);
    for (error, sent, reopen_list) in [
        (JiraError::status(503, Vec::new()), "Low", true),
        (JiraError::Unreachable, "Medium", false),
    ] {
        fake.fail_next(Call::ReadContent, error);

        pick(&mut ui, "priority", sent);

        assert_settled(&mut ui, "priority", &format!("Priority: {sent}"));
        assert_eq!(row_text(&mut ui, KEY, "priority"), sent);
        assert_eq!(row_text(&mut ui, KEY, "age"), "now");
        assert_unmarked(&mut ui, KEY);
        assert_no_toast(&mut ui);
        let note = ui.node("prop-priority-note");
        assert_eq!(note.role, Role::Status);
        assert_eq!(note.label, copy::REREAD);
        ui.assert_unique_ids();

        pick_person(&mut ui, "assignee", "", "acc-omar");
        pick_person(&mut ui, "assignee", "", "acc-ben");
        ui.advance(Duration::from_secs(4));
        assert!(ui.has("prop-priority-note"));
        assert!(!ui.has("prop-assignee-note"));

        if reopen_list {
            open_property(&mut ui, "priority");
            assert!(ui.has(LIST_SEARCH));
        } else {
            ui.click("pane-close");
            ui.open_issue(KEY);
        }
        assert!(!ui.has("prop-priority-note"), "{sent}");
        if reopen_list {
            ui.press("escape");
        }
    }
}

#[gpui::test]
fn a_read_back_that_fails_while_the_pane_is_elsewhere_leaves_no_note(cx: &mut TestAppContext) {
    let fake = world();
    let read = fake.hold_on(Call::ReadContent, KEY);
    fake.fail_next(Call::ReadContent, JiraError::Unreachable);
    let mut ui = opened(cx, &fake, KEY);
    pick(&mut ui, "priority", "Low");
    ui.open_issue(OTHER);

    read.release();
    ui.settle();

    assert!(!ui.has("prop-priority-note"));
    assert_eq!(row_text(&mut ui, KEY, "priority"), "Low");
    assert!(!marked(&mut ui, KEY));
    assert_no_toast(&mut ui);
    ui.open_issue(KEY);
    assert!(!ui.has("prop-priority-note"));
    assert_settled(&mut ui, "priority", "Priority: Low");
}

#[gpui::test]
fn a_saving_property_is_locked_while_other_properties_and_issues_save(cx: &mut TestAppContext) {
    let fake = world();
    let low = json!({"fields": {"priority": {"id": "4"}}});
    let held = fake.hold_where(Call::EditIssue, &low.to_string());
    let mut ui = opened(cx, &fake, KEY);
    pick(&mut ui, "priority", "Low");

    ui.pointer_click_id(&value_button("priority"));
    assert!(!ui.has(LIST_SEARCH));
    ui.press("p");
    assert!(!ui.has(LIST_SEARCH));
    ui.press("a");
    assert!(ui.has(LIST_SEARCH));
    pick_token(&mut ui, "acc-omar");
    assert_settled(&mut ui, "assignee", "Assignee: Omar Haddad");
    assert_saving(&mut ui, "priority", "Priority: Low");
    assert_marked(&mut ui, KEY);
    ui.open_issue(OTHER);
    pick(&mut ui, "priority", "Medium");

    assert_settled(&mut ui, "priority", "Priority: Medium");
    let targets: Vec<String> = edit_targets(&ui).into_iter().map(|(key, _)| key).collect();
    assert_eq!(targets, [KEY, KEY, OTHER]);
    assert_eq!(
        stored_field(&fake, KEY, "assignee")["accountId"],
        "acc-omar"
    );
    assert_eq!(stored_field(&fake, OTHER, "priority")["name"], "Medium");
    held.release();
    ui.settle();
    assert!(!marked(&mut ui, KEY));
}

#[gpui::test]
fn one_refusal_restores_only_its_own_property(cx: &mut TestAppContext) {
    let fake = world();
    edit_stored(
        &fake,
        KEY,
        &json!({"fields": {"assignee": {"accountId": "acc-ben"}}}),
    );
    let priority = json!({"fields": {"priority": {"id": "4"}}}).to_string();
    let assignee = json!({"fields": {"assignee": {"accountId": "acc-omar"}}}).to_string();
    let priority_held = fake.hold_where(Call::EditIssue, &priority);
    let assignee_held = fake.hold_where(Call::EditIssue, &assignee);
    fake.fail_where(Call::EditIssue, &assignee, status_400(&["No."], &[]));
    let mut ui = opened(cx, &fake, KEY);
    pick(&mut ui, "priority", "Low");
    pick_person(&mut ui, "assignee", "", "acc-omar");
    assert_eq!(row_assignee(&mut ui, KEY), person("O", "Omar Haddad"));

    priority_held.release();
    ui.settle();

    assert_settled(&mut ui, "priority", "Priority: Low");
    assert_saving(&mut ui, "assignee", "Assignee: Omar Haddad");
    assert_marked(&mut ui, KEY);
    assignee_held.release();
    ui.settle();

    assert_settled(&mut ui, "priority", "Priority: Low");
    assert_settled(&mut ui, "assignee", "Assignee: Ben");
    assert_eq!(row_text(&mut ui, KEY, "priority"), "Low");
    assert_eq!(row_assignee(&mut ui, KEY), person("B", "Ben"));
    assert_unmarked(&mut ui, KEY);
    assert_eq!(ui.message(), Some(toast("Assignee", "No. (HTTP 400)")));
}

#[gpui::test]
fn a_refusal_never_touches_the_issue_the_manager_moved_to(cx: &mut TestAppContext) {
    let fake = world();
    let held = fake.hold_on(Call::EditIssue, KEY);
    fake.refuse_next_on(Call::EditIssue, KEY, 400);
    let mut ui = opened(cx, &fake, KEY);
    pick_person(&mut ui, "assignee", "", "acc-omar");
    ui.open_issue(OTHER);
    let pane = pane_nodes(&mut ui);
    let other_row = row_parts(&mut ui, OTHER);
    assert_eq!(row_assignee(&mut ui, KEY), person("O", "Omar Haddad"));

    held.release();
    ui.settle();

    assert_eq!(ui.pane_key().as_deref(), Some(OTHER));
    assert_eq!(pane_nodes(&mut ui), pane);
    assert_eq!(row_parts(&mut ui, OTHER), other_row);
    assert_eq!(row_assignee(&mut ui, KEY), nobody());
    assert!(!marked(&mut ui, KEY));
    assert_eq!(ui.message(), Some(toast("Assignee", REFUSED)));
}

fn two_empty_fields(fake: &FakeJira) -> [String; 3] {
    let [reviewer, qa, approvers, points, criteria] = [
        "Reviewer",
        "QA engineer",
        "Approvers",
        "Story Points",
        "Acceptance criteria",
    ]
    .map(|name| screen_field(fake, KEY, name));
    edit_stored(
        fake,
        KEY,
        &json!({"fields": {
            approvers: [{"accountId": "acc-ana"}],
            points.clone(): 5,
            "components": [{"name": "Intake"}],
            "fixVersions": [{"name": "2026.12"}],
            "duedate": "2026-12-15",
            criteria: from_markdown("Done when seen").unwrap(),
        }}),
    );
    [reviewer, qa, points]
}

#[gpui::test]
fn a_filled_field_leaves_the_revealed_group_on_confirm_and_the_line_counts_down(
    cx: &mut TestAppContext,
) {
    let fake = world();
    let [reviewer, qa, points] = two_empty_fields(&fake);
    let held = fake.hold_on(Call::EditIssue, KEY);
    let mut ui = opened(cx, &fake, KEY);
    let fields = [reviewer.as_str(), qa.as_str(), points.as_str()];
    assert_eq!(ui.label(LINE), copy::empty_field_count(2));

    pick_person(&mut ui, &reviewer, "omar", "acc-omar");

    assert_saving(&mut ui, &reviewer, "Reviewer: Omar Haddad");
    assert_eq!(
        shown_fields(&mut ui, &fields),
        [points.clone(), reviewer.clone(), qa.clone()]
    );
    ui.click(LINE);
    assert_eq!(ui.label(LINE), copy::empty_field_count(2));
    assert_eq!(
        shown_fields(&mut ui, &fields),
        [points.clone(), reviewer.clone()]
    );

    held.release();
    ui.settle();

    assert_eq!(ui.label(LINE), copy::empty_field_count(1));
    assert_eq!(
        shown_fields(&mut ui, &fields),
        [reviewer.clone(), points.clone()]
    );
    assert_settled(&mut ui, &reviewer, "Reviewer: Omar Haddad");

    pick_person(&mut ui, &qa, "omar", "acc-omar");

    assert_settled(&mut ui, &qa, "QA engineer: Omar Haddad");
    assert!(!ui.has(LINE));
    assert_eq!(
        shown_fields(&mut ui, &fields),
        [reviewer.clone(), qa.clone(), points.clone()]
    );
    pick(&mut ui, &qa, "None");
    assert_eq!(ui.label(LINE), copy::HIDE_EMPTY_FIELDS);
    assert_eq!(
        shown_fields(&mut ui, &fields),
        [reviewer, points, qa.clone()]
    );
}

#[gpui::test]
fn a_cleared_field_goes_back_under_the_line_once_confirmed(cx: &mut TestAppContext) {
    let fake = world();
    let [reviewer, _, points] = two_empty_fields(&fake);
    let held = fake.hold_on(Call::EditIssue, KEY);
    let mut ui = opened(cx, &fake, KEY);
    let fields = ["duedate", points.as_str(), reviewer.as_str()];
    ui.click(&value_button("duedate"));
    retype_line(&mut ui, "");
    ui.press("enter");

    assert_saving(&mut ui, "duedate", "Due date: None");
    assert_eq!(ui.label(LINE), copy::empty_field_count(2));
    assert_eq!(
        shown_fields(&mut ui, &fields),
        [points.clone(), "duedate".to_owned()]
    );
    held.release();
    ui.settle();

    assert_eq!(ui.label(LINE), copy::empty_field_count(3));
    assert_eq!(shown_fields(&mut ui, &fields), [points.as_str()]);

    ui.click(LINE);
    save_line(&mut ui, &points, "");

    assert_eq!(ui.label(LINE), copy::HIDE_EMPTY_FIELDS);
    assert_settled(&mut ui, &points, "Story Points: None");
    assert_eq!(
        shown_fields(&mut ui, &fields),
        [reviewer.clone(), points.clone(), "duedate".to_owned()]
    );
    ui.click(LINE);
    assert_eq!(ui.label(LINE), copy::empty_field_count(4));
    none(shown_fields(&mut ui, &fields));
}

#[gpui::test]
fn a_refused_tick_leaves_the_empty_field_and_the_count_as_before(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);
    let line = ui.label(LINE);
    reveal_empty_fields(&mut ui);
    let before = ui.ids_of("properties", Role::ListItem);
    fake.refuse_next_on(Call::EditIssue, KEY, 400);

    pick(&mut ui, "components", "Audit");

    assert_eq!(count(&ui, Call::EditIssue), 1);
    assert_eq!(ui.message(), Some(toast("Components", REFUSED)));
    assert_settled(&mut ui, "components", "Components: None");
    ui.press("escape");
    assert_eq!(ui.ids_of("properties", Role::ListItem), before);
    ui.click(LINE);
    assert_eq!(ui.label(LINE), line);
    assert!(!ui.has("prop-components"));
}

#[gpui::test]
fn hiding_empty_fields_keeps_an_open_or_saving_field_in_sight_until_its_edit_ends(
    cx: &mut TestAppContext,
) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);
    let line = ui.label(LINE);
    let held = fake.hold_on(Call::EditIssue, KEY);
    fake.refuse_next_on(Call::EditIssue, KEY, 400);
    pick(&mut ui, "components", "Audit");

    ui.click(LINE);

    assert_eq!(ui.label(LINE), line);
    assert_saving(&mut ui, "components", "Components: Audit");
    ui.press("escape");
    assert!(!ui.has(LIST_SEARCH));
    assert!(ui.has("prop-components"));
    assert!(!ui.has("prop-duedate"));

    held.release();
    ui.settle();

    assert!(!ui.has("prop-components"));
    assert_eq!(ui.label(LINE), line);

    open_property(&mut ui, "components");
    ui.click(LINE);
    assert!(ui.has(LIST_SEARCH));
    assert!(ui.has("prop-components"));
    assert!(!ui.has("prop-duedate"));
    ui.press("escape");
    assert!(!ui.has("prop-components"));
    assert_eq!(ui.label(LINE), line);
}

#[gpui::test]
fn hiding_empty_fields_cancels_an_open_empty_input(cx: &mut TestAppContext) {
    let fake = world();
    let points = screen_field(&fake, KEY, "Story Points");
    let mut ui = opened(cx, &fake, KEY);
    open_property(&mut ui, &points);
    ui.type_text("8");

    ui.pointer_click(LINE);

    assert!(!ui.has(&line_input(&points)));
    assert!(!ui.has(&format!("prop-{points}")));
    assert_eq!(count(&ui, Call::EditIssue), 0);
}

fn group_of_in_progress(ui: &mut Ui<'_>) -> String {
    ui.groups()
        .into_iter()
        .find(|id| ui.label(id).starts_with("In Progress, "))
        .unwrap()
}

#[gpui::test]
fn a_reassigned_row_keeps_its_place_until_the_filter_changes(cx: &mut TestAppContext) {
    let fake = world();
    for key in [KEY, "CASE-8"] {
        edit_stored(
            &fake,
            key,
            &json!({"fields": {"assignee": {"accountId": "acc-ana"}}}),
        );
    }
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.advance(Duration::from_secs(3));
    open_pill(&mut ui, "assignee");
    tick_value(&mut ui, "assignee", "Ana");
    ui.press("escape");
    let group = group_of_in_progress(&mut ui);
    let placed = ui.rows_in(&group);
    assert_eq!(placed.len(), 2, "{placed:?}");
    ui.open_issue(KEY);
    assert_eq!(row_assignee(&mut ui, KEY), person("A", "Ana"));

    pick_person(&mut ui, "assignee", "", "acc-ben");

    assert_unmarked(&mut ui, KEY);
    assert_eq!(row_assignee(&mut ui, KEY), person("B", "Ben"));
    assert_eq!(ui.rows_in(&group), placed);
    assert_eq!(ui.rows(), placed);

    ui.filter_typing("CASE");

    assert_eq!(ui.rows(), ["CASE-8"]);
}

#[gpui::test]
fn a_row_shows_two_labels_and_loses_its_epic_and_assignee(cx: &mut TestAppContext) {
    let fake = world();
    let epic = add_epic(&fake, "Audit trail");
    edit_stored(
        &fake,
        KEY,
        &json!({"fields": {
            "labels": ["alpha", "beta", "gamma"],
            "parent": {"key": epic},
            "assignee": {"accountId": "acc-omar"},
        }}),
    );
    let mut ui = opened(cx, &fake, KEY);
    assert_eq!(row_text(&mut ui, KEY, "epic"), "Audit trail");

    pick(&mut ui, "parent", copy::NO_EPIC);
    pick(&mut ui, "assignee", copy::UNASSIGNED);

    assert_eq!(count(&ui, Call::EditIssue), 2);
    assert_eq!(row_labels(&mut ui, KEY), ["alpha", "beta"]);
    assert_eq!(value(&mut ui, "labels"), "Labels: alpha, beta, gamma");
    assert!(!ui.has(&format!("issue-{KEY}-epic")));
    assert_eq!(value(&mut ui, "parent"), "Epic: None");
    assert_eq!(row_assignee(&mut ui, KEY), nobody());
    assert_eq!(value(&mut ui, "assignee"), "Assignee: Unassigned");
    assert_unmarked(&mut ui, KEY);
}

type RowCheck = fn(&mut Ui<'_>);

#[gpui::test]
fn the_row_shows_the_picked_value_while_saving_and_restores_it_on_refusal(cx: &mut TestAppContext) {
    let fake = world();
    let epic = add_epic(&fake, "Audit trail");
    edit_stored(&fake, KEY, &json!({"fields": {"labels": ["bug"]}}));
    edit_stored(
        &fake,
        OTHER,
        &json!({"fields": {
            "labels": ["triaged"],
            "parent": {"key": epic},
            "assignee": {"accountId": "acc-omar"},
        }}),
    );
    age_by_two_hours(&fake, OTHER);
    let mut ui = opened(cx, &fake, OTHER);
    let cases: [(&str, &str, RowCheck); 4] = [
        ("priority", "High", |ui| {
            assert_eq!(row_text(ui, OTHER, "priority"), "High");
        }),
        ("assignee", "Ben, acc-ben", |ui| {
            assert_eq!(row_assignee(ui, OTHER), person("B", "Ben"));
        }),
        ("labels", "bug", |ui| {
            assert_eq!(row_labels(ui, OTHER), ["triaged", "bug"]);
        }),
        ("parent", copy::NO_EPIC, |ui| {
            assert!(!ui.has(&format!("issue-{OTHER}-epic")));
        }),
    ];
    for (field, picked, pending) in cases {
        let before = row_parts(&mut ui, OTHER);
        let pane = value(&mut ui, field);
        assert_eq!(row_text(&mut ui, OTHER, "age"), "2h", "{field}");
        let held = fake.hold_on(Call::EditIssue, OTHER);
        fake.refuse_next_on(Call::EditIssue, OTHER, 400);

        pick(&mut ui, field, picked);

        pending(&mut ui);
        assert!(marked(&mut ui, OTHER), "{field}");
        assert_eq!(row_text(&mut ui, OTHER, "age"), "2h", "{field}");
        assert_ne!(value(&mut ui, field), pane, "{field}");
        held.release();
        ui.settle();

        assert_eq!(row_parts(&mut ui, OTHER), before, "{field}");
        assert_eq!(value(&mut ui, field), pane, "{field}");
        let name = pane.split(':').next().unwrap();
        assert_eq!(
            ui.message(),
            Some(format!("{OTHER} {name} not saved: {REFUSED}"))
        );
        ui.click("message-dismiss");
        if ui.has(LIST_SEARCH) {
            ui.press("escape");
        }
    }
}

fn reviewed(fake: &FakeJira) -> String {
    let reviewer = screen_field(fake, KEY, "Reviewer");
    edit_stored(
        fake,
        KEY,
        &json!({"fields": {reviewer.clone(): {"accountId": "acc-ben"}}}),
    );
    reviewer
}

#[gpui::test]
fn a_400_toast_joins_jiras_messages_with_the_edited_fields_first(cx: &mut TestAppContext) {
    let fake = world();
    let reviewer = reviewed(&fake);
    let mut ui = opened(cx, &fake, KEY);
    let own = (reviewer.as_str(), "Ana cannot review.");
    let other = ("duedate", "Pick a later day.");
    let cases = [
        (status_400(&[], &[own]), "Ana cannot review.".to_owned()),
        (
            status_400(&["The issue is frozen."], &[other, own]),
            "Ana cannot review.; The issue is frozen.; duedate: Pick a later day.".to_owned(),
        ),
        (
            status_400(&["The issue is frozen.", "Ask an admin."], &[]),
            "The issue is frozen.; Ask an admin.".to_owned(),
        ),
        (
            status_400(&[], &[other]),
            "duedate: Pick a later day.".to_owned(),
        ),
    ];
    for (error, message) in cases {
        fake.fail_next(Call::EditIssue, error);

        pick_person(&mut ui, &reviewer, "ana", "acc-ana");

        assert_eq!(
            ui.message(),
            Some(toast("Reviewer", &format!("{message} (HTTP 400)")))
        );
        assert_eq!(ui.node("message").role, Role::Alert);
        assert_settled(&mut ui, &reviewer, "Reviewer: Ben");
        assert_unmarked(&mut ui, KEY);
    }
}

#[gpui::test]
fn a_person_the_field_refuses_gives_way_to_the_previous_person(cx: &mut TestAppContext) {
    let fake = world();
    let reviewer = reviewed(&fake);
    let held = fake.hold_on(Call::EditIssue, KEY);
    fake.fail_next(
        Call::EditIssue,
        status_400(&[], &[(&reviewer, "Omar Haddad cannot be a reviewer.")]),
    );
    let mut ui = opened(cx, &fake, KEY);
    pick_person(&mut ui, &reviewer, "omar", "acc-omar");
    assert_saving(&mut ui, &reviewer, "Reviewer: Omar Haddad");

    held.release();
    ui.settle();

    assert_settled(&mut ui, &reviewer, "Reviewer: Ben");
    assert_eq!(
        ui.message(),
        Some(toast(
            "Reviewer",
            "Omar Haddad cannot be a reviewer. (HTTP 400)"
        ))
    );
    assert_eq!(
        stored_field(&fake, KEY, &reviewer)["accountId"],
        json!("acc-ben")
    );
}

fn assert_priority_refused(ui: &mut Ui<'_>, reason: &str) {
    assert_eq!(ui.message(), Some(toast("Priority", reason)));
    assert_settled(ui, "priority", "Priority: Highest");
    assert_eq!(row_text(ui, KEY, "priority"), "Highest");
    assert_unmarked(ui, KEY);
    assert!(!ui.has("prop-priority-note"));
    ui.click("message-dismiss");
}

#[gpui::test]
fn a_403_or_404_restores_the_priority_and_quotes_jira(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);
    for (code, message) in [
        (403, "You may not edit this issue."),
        (
            404,
            "Issue does not exist or you do not have permission to see it.",
        ),
    ] {
        fake.fail_next(
            Call::EditIssue,
            JiraError::status(code, vec![message.to_owned()]),
        );

        pick(&mut ui, "priority", "Low");

        assert_priority_refused(&mut ui, &format!("{message} (HTTP {code})"));
    }
    assert_eq!(count(&ui, Call::ReadContent), 0);
}

#[gpui::test]
fn an_unreadable_answer_names_the_status_and_no_answer_says_so(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);
    let plain = |line: &str| JiraError::Plain {
        code: 500,
        line: line.to_owned(),
    };
    let answered = "Jira answered 500.";
    let silent = "no response from Jira.";
    for (error, reason) in [
        (Some(plain("")), answered),
        (Some(plain("<html><body>Oops</body></html>")), answered),
        (Some(plain("Internal Server Error")), answered),
        (Some(JiraError::status(500, Vec::new())), answered),
        (Some(JiraError::Unreachable), silent),
        (None, silent),
    ] {
        let held = error.is_none().then(|| fake.hold_on(Call::EditIssue, KEY));
        if let Some(error) = error {
            fake.fail_next(Call::EditIssue, error);
        }

        pick(&mut ui, "priority", "Low");
        if held.is_some() {
            assert_saving(&mut ui, "priority", "Priority: Low");
            ui.advance(copy::NO_ANSWER_TIME);
            ui.await_has("message-dismiss");
        }

        assert_priority_refused(&mut ui, reason);
        drop(held);
    }
}

#[gpui::test]
fn a_401_on_the_edit_or_the_read_back_shows_sign_in_with_no_toast(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);
    for (call, sent, kept) in [
        (Call::EditIssue, "Low", "Highest"),
        (Call::ReadContent, "Medium", "Medium"),
    ] {
        fake.fail_next(call, JiraError::status(401, Vec::new()));

        pick(&mut ui, "priority", sent);

        assert!(ui.has("sign-in-form"), "{call:?}");
        assert_eq!(ui.label("sign-in-error"), copy::TOKEN_STOPPED);
        assert!(ui.node("token").invalid);
        assert!(!ui.has("issue-pane"));
        assert!(!ui.has(&value_button("priority")));
        assert!(!marked(&mut ui, KEY));
        assert_no_toast(&mut ui);
        assert_eq!(ui.message(), None);

        sign_in_again(&mut ui);
        ui.open_issue(KEY);
        assert_settled(&mut ui, "priority", &format!("Priority: {kept}"));
        assert_eq!(row_text(&mut ui, KEY, "priority"), kept);
        assert_unmarked(&mut ui, KEY);
    }
}

#[gpui::test]
fn the_toast_lasts_four_seconds_under_hover_and_focus(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);
    for focus in [false, true] {
        fake.refuse_next_on(Call::EditIssue, KEY, 400);
        pick(&mut ui, "priority", "Low");
        if focus {
            ui.focus_node("message-dismiss");
        } else {
            ui.hover("message");
        }

        assert_toast_clears_at_four_seconds(&mut ui);
    }
}

#[gpui::test]
fn dismiss_clears_a_property_toast_at_once(cx: &mut TestAppContext) {
    let fake = world();
    fake.refuse_next_on(Call::EditIssue, KEY, 400);
    let mut ui = opened(cx, &fake, KEY);
    pick(&mut ui, "priority", "Low");
    assert_eq!(ui.message(), Some(toast("Priority", REFUSED)));
    let dismiss = ui.node("message-dismiss");
    assert_eq!(dismiss.role, Role::Button);
    assert_eq!(dismiss.label, strings::DISMISS);
    ui.assert_unique_ids();

    ui.pointer_click("message-dismiss");

    assert!(!ui.has("message-dismiss"));
    assert_eq!(ui.message(), None);
}

fn rate_limit(fake: &FakeJira, call: Call, times: usize) {
    for _ in 0..times {
        fake.fail_next(
            call,
            JiraError::RateLimited {
                retry_after: Some(2),
            },
        );
    }
}

fn assert_retry_waits(ui: &mut Ui<'_>, call: Call, sent: usize, seconds: u64, shown: &str) {
    ui.advance(Duration::from_millis(seconds * 1000 - 1));
    assert_eq!(count(ui, call), sent, "sent before {seconds} seconds");
    assert_saving(ui, "priority", shown);
    assert_marked(ui, KEY);
    assert_no_toast(ui);
    ui.advance(Duration::from_millis(1001));
    await_count(ui, call, sent + 1);
}

#[gpui::test]
fn a_429_edit_is_retried_after_growing_waits_and_never_a_fifth_time(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);
    rate_limit(&fake, Call::EditIssue, 3);

    pick(&mut ui, "priority", "Low");
    for (sent, seconds) in [(1, 2), (2, 2), (3, 4)] {
        assert_retry_waits(&mut ui, Call::EditIssue, sent, seconds, "Priority: Low");
    }

    assert_settled(&mut ui, "priority", "Priority: Low");
    assert_unmarked(&mut ui, KEY);
    assert_no_toast(&mut ui);
    assert_eq!(
        ui.edit_bodies(),
        vec![json!({"fields": {"priority": {"id": "4"}}}); 4]
    );

    rate_limit(&fake, Call::EditIssue, 4);
    pick(&mut ui, "priority", "High");
    for (sent, seconds) in [(5, 2), (6, 2), (7, 4)] {
        assert_retry_waits(&mut ui, Call::EditIssue, sent, seconds, "Priority: High");
    }

    assert_eq!(ui.message(), Some(toast("Priority", "Jira answered 429.")));
    assert_settled(&mut ui, "priority", "Priority: Low");
    assert_eq!(row_text(&mut ui, KEY, "priority"), "Low");
    assert_unmarked(&mut ui, KEY);
    ui.advance(Duration::from_secs(60));
    assert_eq!(count(&ui, Call::EditIssue), 8);
}

#[gpui::test]
fn a_429_read_back_is_retried_and_confirms(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);
    rate_limit(&fake, Call::ReadContent, 1);

    pick(&mut ui, "priority", "Low");
    assert_retry_waits(&mut ui, Call::ReadContent, 1, 2, "Priority: Low");

    assert_settled(&mut ui, "priority", "Priority: Low");
    assert_unmarked(&mut ui, KEY);
    assert!(!ui.has("prop-priority-note"));
    assert_no_toast(&mut ui);
    assert_eq!(count(&ui, Call::EditIssue), 1);
}

#[gpui::test]
fn every_edit_request_carries_the_changed_property_alone(cx: &mut TestAppContext) {
    let fake = world();
    let epic = add_epic(&fake, "Audit trail");
    let reviewer = screen_field(&fake, KEY, "Reviewer");
    let points = screen_field(&fake, KEY, "Story Points");
    edit_stored(&fake, OTHER, &json!({"fields": {"labels": ["bug"]}}));
    edit_stored(
        &fake,
        KEY,
        &json!({"fields": {
            "labels": ["triaged"],
            "components": [{"name": "Intake"}],
            "parent": {"key": epic},
        }}),
    );
    scenarios::with_rich_description(&fake, KEY, from_markdown("Untouched words").unwrap());
    let description = stored_field(&fake, KEY, "description");
    let mut ui = opened(cx, &fake, KEY);

    pick(&mut ui, "priority", "Low");
    pick_person(&mut ui, "assignee", "", "acc-omar");
    pick_person(&mut ui, &reviewer, "ana", "acc-ana");
    save_line(&mut ui, &points, "8");
    pick(&mut ui, "components", "Audit");
    pick_row(&mut ui, "Intake");
    ui.press("escape");
    pick(&mut ui, "labels", "bug");
    pick_row(&mut ui, "triaged");
    ui.press("escape");
    pick(&mut ui, "assignee", copy::UNASSIGNED);
    pick(&mut ui, &reviewer, copy::NONE);
    save_line(&mut ui, &points, "");
    pick(&mut ui, "parent", copy::NO_EPIC);

    assert_eq!(
        ui.edit_bodies(),
        [
            json!({"fields": {"priority": {"id": "4"}}}),
            json!({"fields": {"assignee": {"accountId": "acc-omar"}}}),
            json!({"fields": {reviewer.as_str(): {"accountId": "acc-ana"}}}),
            json!({"fields": {points.as_str(): 8}}),
            json!({"fields": {"components": [{"id": "10300"}, {"id": "10302"}]}}),
            json!({"fields": {"components": [{"id": "10302"}]}}),
            json!({"update": {"labels": [{"add": "bug"}]}}),
            json!({"update": {"labels": [{"remove": "triaged"}]}}),
            json!({"fields": {"assignee": null}}),
            json!({"fields": {reviewer.as_str(): null}}),
            json!({"fields": {points.as_str(): null}}),
            json!({"update": {"parent": [{"set": {"none": true}}]}}),
        ]
    );
    assert_eq!(count(&ui, Call::RunTransition), 0);
    assert_eq!(stored_field(&fake, KEY, "description"), description);
    assert_no_toast(&mut ui);
}

#[gpui::test]
fn a_failed_edit_is_not_sent_again_by_reopening_refreshing_or_signing_in(cx: &mut TestAppContext) {
    let fake = world();
    fake.refuse_next_on(Call::EditIssue, KEY, 400);
    let mut ui = opened(cx, &fake, KEY);
    pick(&mut ui, "priority", "Low");
    assert_eq!(count(&ui, Call::EditIssue), 1);

    ui.click("pane-close");
    ui.open_issue(KEY);
    let searches = count(&ui, Call::Search);
    ui.click("project-OPS");
    ui.click("project-CASE");
    ui.advance(Duration::from_secs(60));
    assert!(count(&ui, Call::Search) > searches);
    fake.revoke();
    ui.open_issue(KEY);
    assert!(ui.has("sign-in-form"));
    sign_in_again(&mut ui);
    ui.open_issue(KEY);
    ui.advance(Duration::from_secs(60));
    assert_settled(&mut ui, "priority", "Priority: Highest");

    let mut ui = ui.relaunch().open(cx);
    ui.open_issue(KEY);
    ui.advance(Duration::from_secs(60));

    assert_settled(&mut ui, "priority", "Priority: Highest");
    assert_eq!(count(&ui, Call::EditIssue), 1);
}

#[gpui::test]
fn the_token_shows_in_no_node_on_a_refused_failed_or_revoked_property_edit(
    cx: &mut TestAppContext,
) {
    let fake = world();
    let basic = STANDARD.encode(format!("{EMAIL}:{TOKEN}"));
    let mut ui = opened(cx, &fake, KEY);
    let assert_hidden = |ui: &mut Ui<'_>| {
        assert_no_token(ui);
        none(ui.nodes().into_iter().filter(|node| {
            node.label.contains(&basic)
                || node
                    .tooltip
                    .as_ref()
                    .is_some_and(|tip| tip.contains(&basic))
        }));
    };
    fake.refuse_next_on(Call::EditIssue, KEY, 400);
    pick(&mut ui, "priority", "Low");
    assert_eq!(ui.message(), Some(toast("Priority", REFUSED)));
    assert_hidden(&mut ui);

    fake.fail_next(Call::EditIssue, JiraError::Unreachable);
    pick(&mut ui, "priority", "Low");
    assert_eq!(
        ui.message(),
        Some(toast("Priority", "no response from Jira."))
    );
    assert_hidden(&mut ui);

    open_property(&mut ui, "priority");
    fake.revoke();
    pick_row(&mut ui, "Low");
    assert!(ui.has("sign-in-form"));
    assert_eq!(count(&ui, Call::EditIssue), 3);
    assert_hidden(&mut ui);
}

#[gpui::test]
fn the_window_takes_input_while_an_edit_is_pending(cx: &mut TestAppContext) {
    let fake = world();
    let held = fake.hold_on(Call::EditIssue, KEY);
    let mut ui = opened(cx, &fake, KEY);
    pick(&mut ui, "priority", "Low");
    let highlighted = ui.selected_rows();

    ui.press("a");
    ui.type_text("dana");
    assert_eq!(ui.search_value(), "dana");
    assert_eq!(list_labels(&mut ui).len(), 2);
    ui.press("escape");
    ui.press("j");
    assert_ne!(ui.selected_rows(), highlighted);
    ui.press("enter");
    let next = ui.pane_key().unwrap();
    assert_ne!(next, KEY);
    ui.press("escape");
    assert!(!ui.has("issue-pane"));
    ui.filter_typing("audit");
    assert_eq!(ui.rows(), [KEY]);
    assert!(marked(&mut ui, KEY));
    assert_eq!(count(&ui, Call::EditIssue), 1);

    held.release();
    ui.settle();
    assert!(!marked(&mut ui, KEY));
}
