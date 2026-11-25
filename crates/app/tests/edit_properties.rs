#![allow(clippy::unwrap_used)]

use gpui::{ClipboardItem, Role, TestAppContext};
use gpui_component::theme::ThemeMode;
use j4m_app::strings;
use j4m_core::{Intent, copy};
use jira_api::fake::{Call, FakeJira, scenarios};
use jira_api::{AllowedValue, EditField, FieldSchema};
use serde_json::{Value, json};
use support::screen_fields::{ScreenChanges, signed_in_with_screen, without_edit_field};
use support::{
    LIST_SEARCH, Setup, THEMES, Ui, created, edit_stored, line_input, list_labels, list_rows, none,
    open_property, pick_row, retype_line, reveal_empty_fields, save_line, screen_field,
    stored_field, theme, value_button,
};

mod support;

const OPTIONS: &str = "prop-list-options";
const OMAR: &str = "Omar Haddad, omar@example.com";
const DANA: &str = "Dana Lee, dana.lee@example.com";
const LEADS: [(&str, &str, &str); 4] = [
    ("a", "assignee", "Assignee"),
    ("p", "priority", "Priority"),
    ("e", "parent", "Epic"),
    ("l", "labels", "Labels"),
];

fn reporter() -> (EditField, Value) {
    let field = EditField {
        id: "reporter".to_owned(),
        name: "Reporter".to_owned(),
        schema: FieldSchema {
            system: Some("reporter".to_owned()),
            kind: Some("user".to_owned()),
            ..FieldSchema::default()
        },
        operations: vec!["set".to_owned()],
        ..EditField::default()
    };
    let held = json!({"accountId": "acc-omar", "displayName": "Omar Haddad"});
    (field, held)
}

fn set_stored(fake: &FakeJira, key: &str, field: &str, value: &Value) {
    edit_stored(fake, key, &json!({"fields": {field: value}}));
}

fn world_with_choices() -> (FakeJira, String) {
    let fake = FakeJira::mockup_world();
    scenarios::with_create_people(&fake);
    set_stored(&fake, "CASE-4", "labels", &json!(["bug", "triaged"]));
    let epic = created(&fake, "CASE", "Epic", "Checkout revamp", &json!({}));
    (fake, epic)
}

fn assert_no_picker(ui: &mut Ui<'_>, context: &str) {
    assert!(!ui.has(LIST_SEARCH), "{context}: a picker opened");
    assert!(!ui.has(OPTIONS), "{context}: a list shows");
}

fn highlighted(ui: &mut Ui<'_>) -> String {
    let id = ui.node(OPTIONS).active_descendant.unwrap();
    ui.label(&id)
}

fn message_under(field: &str) -> String {
    format!("prop-{field}-invalid")
}

#[gpui::test]
fn five_properties_change_one_per_request_and_read_the_same_on_reopen(cx: &mut TestAppContext) {
    let (fake, _) = world_with_choices();
    let reviewer = screen_field(&fake, "CASE-2", "Reviewer");
    let points = screen_field(&fake, "CASE-2", "Story Points");
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-2");

    open_property(&mut ui, "priority");
    pick_row(&mut ui, "High");
    assert_eq!(ui.label("prop-priority"), "Priority: High");
    open_property(&mut ui, "assignee");
    pick_row(&mut ui, OMAR);
    assert_eq!(ui.label("prop-assignee"), "Assignee: Omar Haddad");
    open_property(&mut ui, "labels");
    pick_row(&mut ui, "triaged");
    ui.press("escape");
    assert_eq!(ui.label("prop-labels"), "Labels: triaged");
    open_property(&mut ui, &reviewer);
    ui.type_text("dana");
    pick_row(&mut ui, DANA);
    assert_eq!(ui.label(&format!("prop-{reviewer}")), "Reviewer: Dana Lee");
    save_line(&mut ui, &points, "8");
    assert_eq!(ui.label(&format!("prop-{points}")), "Story Points: 8");

    let sent = [
        json!({"fields": {"priority": {"id": "2"}}}),
        json!({"fields": {"assignee": {"accountId": "acc-omar"}}}),
        json!({"update": {"labels": [{"add": "triaged"}]}}),
        json!({"fields": {reviewer.as_str(): {"accountId": "acc-dana-1"}}}),
        json!({"fields": {points.as_str(): 8}}),
    ];
    assert_eq!(ui.edit_bodies(), sent);
    assert!(
        ui.rig
            .requests_of(Call::EditIssue)
            .iter()
            .all(|request| request.target == "CASE-2")
    );

    ui.click("pane-close");
    assert!(!ui.has("prop-priority"));
    ui.open_issue("CASE-2");

    for (id, label) in [
        ("priority", "Priority: High".to_owned()),
        ("assignee", "Assignee: Omar Haddad".to_owned()),
        ("labels", "Labels: triaged".to_owned()),
        (reviewer.as_str(), "Reviewer: Dana Lee".to_owned()),
        (points.as_str(), "Story Points: 8".to_owned()),
    ] {
        assert_eq!(ui.label(&format!("prop-{id}")), label);
    }
    assert_eq!(stored_field(&fake, "CASE-2", "priority")["name"], "High");
    assert_eq!(
        stored_field(&fake, "CASE-2", "assignee")["accountId"],
        "acc-omar"
    );
    assert_eq!(stored_field(&fake, "CASE-2", "labels"), json!(["triaged"]));
    assert_eq!(
        stored_field(&fake, "CASE-2", &reviewer)["accountId"],
        "acc-dana-1"
    );
    assert_eq!(stored_field(&fake, "CASE-2", &points), 8);
    assert_eq!(ui.edit_bodies().len(), sent.len());
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Control {
    People,
    ManyPeople,
    OneChoice,
    Radio,
    Several,
    Line,
}

fn assert_list_control(ui: &mut Ui<'_>, name: &str, control: Control) {
    assert_eq!(ui.node(LIST_SEARCH).role, Role::TextInput, "{name}");
    assert_eq!(ui.label(LIST_SEARCH), copy::list_search_label(name));
    assert_eq!(ui.focused_id().as_deref(), Some(LIST_SEARCH), "{name}");
    if matches!(control, Control::People | Control::ManyPeople) {
        ui.type_text("a");
    }
    let (group, row, multi) = match control {
        Control::People | Control::OneChoice => (Role::ListBox, Role::ListBoxOption, false),
        Control::Radio => (Role::RadioGroup, Role::RadioButton, false),
        Control::ManyPeople | Control::Several => (Role::ListBox, Role::CheckBox, true),
        Control::Line => panic!("{name} is no list"),
    };
    let options = ui.node(OPTIONS);
    assert_eq!(options.role, group, "{name}");
    assert_eq!(options.multiselectable, multi, "{name}");
    let rows = list_rows(ui);
    assert!(!rows.is_empty(), "{name} lists nothing");
    for node in rows {
        assert_eq!(node.role, row, "{name} {}", node.label);
    }
}

fn assert_control(ui: &mut Ui<'_>, field: &str, name: &str, control: Control) {
    reveal_empty_fields(ui);
    let value = value_button(field);
    let role = if control == Control::Line {
        Role::Button
    } else {
        Role::ComboBox
    };
    assert_eq!(ui.node(&value).role, role, "{name}");
    ui.click(&value);
    if control == Control::Line {
        let input = ui.node(&line_input(field));
        assert_eq!(input.role, Role::TextInput, "{name}");
        assert_eq!(input.label, name);
        assert_eq!(ui.focused_id(), Some(line_input(field)), "{name}");
        assert_no_picker(ui, name);
    } else {
        assert!(!ui.has(&line_input(field)), "{name}");
        assert_list_control(ui, name, control);
    }
    ui.press("escape");
    assert_no_picker(ui, name);
    assert!(!ui.has(&line_input(field)), "{name}");
}

fn switch_project_and_open(ui: &mut Ui<'_>, project: &str, key: &str) {
    ui.click(&format!("project-{project}"));
    ui.open_issue(key);
}

#[gpui::test]
fn every_supported_kind_opens_the_control_that_fits_it(cx: &mut TestAppContext) {
    let (fake, _) = world_with_choices();
    let radio_story = created(&fake, "OPS", "Story", "Escalate", &json!({}));
    let browser_bug = created(&fake, "CASE1", "Bug", "Menu breaks", &json!({}));
    let story: Vec<(&str, &str, Control)> = vec![
        ("priority", "Priority", Control::OneChoice),
        ("assignee", "Assignee", Control::People),
        ("parent", "Epic", Control::OneChoice),
        ("labels", "Labels", Control::Several),
        ("Reviewer", "Reviewer", Control::People),
        ("QA engineer", "QA engineer", Control::People),
        ("Approvers", "Approvers", Control::ManyPeople),
        ("Story Points", "Story Points", Control::Line),
        ("components", "Components", Control::Several),
        ("fixVersions", "Fix versions", Control::Several),
        ("duedate", "Due date", Control::Line),
    ];
    let task = vec![
        ("Regions", "Regions", Control::Several),
        ("Go-live", "Go-live", Control::Line),
        ("Ticket ref", "Ticket ref", Control::Line),
        ("Runbook", "Runbook", Control::Line),
    ];
    let bug = vec![("Severity", "Severity", Control::OneChoice)];
    let radio = vec![("Escalation", "Escalation", Control::Radio)];
    let checkbox = vec![("Browsers", "Browsers", Control::Several)];
    let mut ui = Ui::signed_in_with(cx, &fake);
    for (project, key, fields) in [
        ("CASE", "CASE-2", story),
        ("CASE", "CASE-3", task),
        ("CASE", "CASE-5", bug),
        ("OPS", radio_story.as_str(), radio),
        ("CASE1", browser_bug.as_str(), checkbox),
    ] {
        switch_project_and_open(&mut ui, project, key);
        for (field, name, control) in fields {
            let id = if field.starts_with(char::is_uppercase) {
                screen_field(&fake, key, field)
            } else {
                field.to_owned()
            };
            assert_control(&mut ui, &id, name, control);
        }
        ui.click("pane-close");
    }
    assert_eq!(ui.writes(), 0);
}

#[gpui::test]
fn reporter_sprint_and_status_offer_no_field_control(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let sprint = screen_field(&fake, "CASE-2", "Sprint");
    let changes = ScreenChanges {
        added: vec![reporter()],
        ..ScreenChanges::default()
    };
    let mut ui = signed_in_with_screen(cx, &fake, changes);
    ui.open_issue("CASE-2");
    reveal_empty_fields(&mut ui);

    for (id, label) in [
        ("reporter", "Reporter: Omar Haddad".to_owned()),
        (sprint.as_str(), "Sprint: Backlog".to_owned()),
        ("status", "Status: In Progress".to_owned()),
    ] {
        let row = format!("prop-{id}");
        assert_eq!(ui.label(&row), label);
        assert!(ui.node(&row).handler.is_none(), "{id}");
        assert!(!ui.has(&value_button(id)), "{id}");
        let pressable: Vec<String> = ui
            .within(&row)
            .into_iter()
            .filter(|node| node.handler.is_some())
            .map(|node| node.id)
            .collect();
        assert!(pressable.is_empty(), "{pressable:?}");
    }
    assert!(ui.node("pane-status").handler.is_none());
    assert!(ui.has(&value_button("priority")));
}

#[gpui::test]
fn a_list_holds_the_edit_screens_allowed_values_and_reads_nothing(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let severity = screen_field(&fake, "CASE-5", "Severity");
    let choices = [("1", "Cosmetic"), ("2", "Degraded"), ("3", "Outage")]
        .map(|(id, value)| AllowedValue {
            id: id.to_owned(),
            name: None,
            value: Some(value.to_owned()),
        })
        .to_vec();
    let changes = ScreenChanges {
        choices: vec![(severity.clone(), choices)],
        ..ScreenChanges::default()
    };
    let mut ui = signed_in_with_screen(cx, &fake, changes);
    ui.open_issue("CASE-5");
    reveal_empty_fields(&mut ui);
    let sent = fake.requests().len();

    ui.click(&value_button(&severity));

    assert_eq!(list_labels(&mut ui), ["Cosmetic", "Degraded", "Outage"]);
    assert!(!ui.has("prop-list-loading"));
    ui.type_text("out");
    assert_eq!(list_labels(&mut ui), ["Outage"]);
    assert_eq!(fake.requests().len(), sent);
}

#[gpui::test]
fn each_lead_shortcut_opens_its_picker_and_esc_closes_it_unchanged(cx: &mut TestAppContext) {
    let (fake, _) = world_with_choices();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-2");
    for (key, field, name) in LEADS {
        let before = stored_field(&fake, "CASE-2", field);
        let shown = ui.label(&format!("prop-{field}"));

        ui.press(key);

        assert_eq!(ui.focused_id().as_deref(), Some(LIST_SEARCH), "{key}");
        assert_eq!(ui.label(LIST_SEARCH), copy::list_search_label(name));
        assert_eq!(ui.search_value(), "", "{key}");
        let first = highlighted(&mut ui);
        ui.press("down");
        let second = highlighted(&mut ui);
        assert_ne!(first, second, "{key}");
        ui.press("up");
        assert_eq!(highlighted(&mut ui), first, "{key}");
        ui.press("down");

        ui.press("escape");

        assert_no_picker(&mut ui, key);
        assert_eq!(ui.focused_id(), Some(value_button(field)), "{key}");
        assert_eq!(ui.pane_key().as_deref(), Some("CASE-2"), "{key}");
        assert_eq!(ui.label(&format!("prop-{field}")), shown);
        assert_eq!(stored_field(&fake, "CASE-2", field), before);
        assert_eq!(ui.writes(), 0, "{key}");
    }
    ui.press("escape");
    assert!(!ui.has("issue-pane"));
}

#[gpui::test]
fn enter_picks_the_highlighted_row_of_each_lead_picker(cx: &mut TestAppContext) {
    let (fake, epic) = world_with_choices();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-2");
    let picks = [
        ("a", "assignee", "Ana Ruiz, ana.ruiz@acme-labs.test"),
        ("p", "priority", "High"),
        ("e", "parent", "Checkout revamp"),
        ("l", "labels", "triaged"),
    ];
    for (at, (key, field, row)) in picks.into_iter().enumerate() {
        ui.press(key);
        ui.press("down");
        let chosen = highlighted(&mut ui);
        assert!(chosen.contains(row), "{key}: {chosen}");

        ui.press("enter");

        assert_eq!(ui.writes(), at + 1, "{key}");
        if field == "labels" {
            assert_eq!(ui.focused_id().as_deref(), Some(LIST_SEARCH));
            ui.press("escape");
        }
        assert_no_picker(&mut ui, key);
        assert_eq!(ui.focused_id(), Some(value_button(field)), "{key}");
    }
    assert_eq!(stored_field(&fake, "CASE-2", "priority")["name"], "High");
    assert_eq!(
        stored_field(&fake, "CASE-2", "assignee")["displayName"],
        "Ana Ruiz"
    );
    assert_eq!(
        stored_field(&fake, "CASE-2", "parent")["key"],
        epic.as_str()
    );
    assert_eq!(stored_field(&fake, "CASE-2", "labels"), json!(["triaged"]));
}

fn press_leads(ui: &mut Ui<'_>) {
    ui.press("a p e l");
}

#[gpui::test]
fn shortcuts_open_nothing_with_no_pane_or_a_failed_one(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    let sent = fake.requests().len();

    press_leads(&mut ui);

    assert!(!ui.has("issue-pane"));
    assert_no_picker(&mut ui, "no pane");
    assert_eq!(fake.requests().len(), sent);

    fake.refuse_next(Call::ReadIssue, 404);
    ui.open_issue("CASE-2");
    assert!(ui.has("pane-error"));
    let sent = fake.requests().len();

    press_leads(&mut ui);

    assert_no_picker(&mut ui, "failed pane");
    assert_eq!(fake.requests().len(), sent);
}

#[gpui::test]
fn shortcuts_open_nothing_while_the_pane_loads_or_after_it_has(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold_on(Call::ReadIssue, "CASE-2");
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-2");
    assert!(!ui.has("properties"));
    let sent = fake.requests().len();

    press_leads(&mut ui);

    assert_no_picker(&mut ui, "loading pane");
    assert_eq!(fake.requests().len(), sent);
    held.release();
    ui.settle();
    assert!(ui.has("properties"));
    assert_no_picker(&mut ui, "loaded after the keys");
    assert_eq!(fake.requests().len(), sent);
}

type Focus = fn(&mut Ui<'_>, &str);
type Text = fn(&mut Ui<'_>) -> String;

#[gpui::test]
fn shortcut_letters_type_into_whatever_text_field_holds_focus(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let points = screen_field(&fake, "CASE-2", "Story Points");
    let mut ui = Ui::signed_in_with(cx, &fake);
    let fields: [(&str, Focus, Text); 5] = [
        (
            "title",
            |ui, _| ui.click("pane-title"),
            |ui| ui.title_value(),
        ),
        ("line input", open_property, |ui| ui.line_value()),
        (
            "editor",
            |ui, _| ui.open_editor("description"),
            |ui| ui.editor_text(),
        ),
        (
            "create dialog",
            |ui, _| {
                ui.press("c");
                ui.await_has("create-submit");
            },
            |ui| ui.create_summary_value(),
        ),
        ("filter", |ui, _| ui.focus_filter(), |ui| ui.filter_value()),
    ];
    for (name, focus, text) in fields {
        ui.open_issue("CASE-2");
        focus(&mut ui, &points);
        let before = text(&mut ui);
        let sent = fake.requests().len();

        ui.type_text("apel");

        let after = text(&mut ui);
        assert_eq!(after.len(), before.len() + 4, "{name}: {after}");
        assert!(after.contains("apel"), "{name}: {after}");
        assert_no_picker(&mut ui, name);
        assert_eq!(fake.requests().len(), sent, "{name}");
        ui.press("escape");
        if ui.has("pane-close") {
            ui.click("pane-close");
        }
    }
}

#[gpui::test]
fn shortcut_letters_type_into_an_open_pickers_search(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-2");
    ui.press("p");
    let sent = fake.requests().len();

    ui.type_text("apel");

    assert_eq!(ui.search_value(), "apel");
    assert_eq!(ui.label(LIST_SEARCH), copy::list_search_label("Priority"));
    assert_eq!(ui.focused_id().as_deref(), Some(LIST_SEARCH));
    assert_eq!(fake.requests().len(), sent);
}

#[gpui::test]
fn a_lead_letter_with_ctrl_or_alt_is_no_shortcut(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-2");
    let sent = fake.requests().len();
    for (key, ..) in LEADS {
        for modifier in ["ctrl", "alt"] {
            let chord = format!("{modifier}-{key}");

            ui.press(&chord);

            assert_no_picker(&mut ui, &chord);
        }
    }
    assert_eq!(fake.requests().len(), sent);
    ui.press("p");
    assert!(ui.has(LIST_SEARCH));
}

#[gpui::test]
fn an_epic_issue_has_no_epic_control_and_e_opens_nothing(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let epic = created(&fake, "CASE", "Epic", "Checkout revamp", &json!({}));
    fake.answer_next_search(&[&epic], Some(true), None);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue(&epic);
    assert_eq!(ui.pane_key(), Some(epic));
    reveal_empty_fields(&mut ui);
    assert!(ui.has(&value_button("priority")));
    assert!(!ui.has("prop-parent"));
    assert!(!ui.has(&value_button("parent")));
    let sent = fake.requests().len();

    ui.press("e");

    assert_no_picker(&mut ui, "e on an Epic");
    assert_eq!(fake.requests().len(), sent);
}

#[gpui::test]
fn a_shortcut_for_a_property_off_the_edit_screen_opens_nothing(cx: &mut TestAppContext) {
    for (key, field, _) in LEADS {
        let fake = FakeJira::mockup_world();
        let rig = without_edit_field(Setup::new().jira(&fake).start(), field);
        let mut ui = rig.open(cx);
        ui.sign_in();
        ui.open_issue("CASE-2");
        assert!(ui.has("properties"), "{field}");
        assert!(!ui.has(&value_button(field)), "{field}");
        let sent = fake.requests().len();

        ui.press(key);

        assert_no_picker(&mut ui, field);
        assert_eq!(fake.requests().len(), sent, "{field}");
        ui.cx.update(|window, _| window.remove_window());
    }
}

#[gpui::test]
fn a_locked_field_offers_only_the_browser(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let cause = screen_field(&fake, "CASE-5", "Root cause");
    set_stored(&fake, "CASE-5", &cause, &json!({"value": "Backend"}));
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-5");
    reveal_empty_fields(&mut ui);
    assert!(!ui.has(&value_button(&cause)));
    assert!(!ui.has(&line_input(&cause)));

    ui.click(&format!("prop-{cause}-lock"));

    assert_no_picker(&mut ui, "locked");
    assert!(!ui.has(&line_input(&cause)));
    assert_eq!(
        ui.opened_urls(),
        ["https://acme-labs.atlassian.net/browse/CASE-5"]
    );
    assert_eq!(ui.writes(), 0);
}

fn story_with_points(points: i64) -> (FakeJira, String) {
    let fake = FakeJira::mockup_world();
    let id = screen_field(&fake, "CASE-2", "Story Points");
    set_stored(&fake, "CASE-2", &id, &json!(points));
    (fake, id)
}

#[gpui::test]
fn a_click_enter_or_space_opens_the_input_on_the_value_with_the_caret_at_the_end(
    cx: &mut TestAppContext,
) {
    let (fake, points) = story_with_points(5);
    let value = value_button(&points);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-2");
    for opener in ["click", "enter", "space"] {
        if opener == "click" {
            ui.pointer_click_id(&value);
        } else {
            ui.tab_to(&value);
            ui.activate(opener);
        }

        assert_eq!(ui.focused_id(), Some(line_input(&points)), "{opener}");
        assert_eq!(ui.line_value(), "5", "{opener}");
        ui.type_text("0");
        assert_eq!(ui.line_value(), "50", "{opener}");
        ui.press("escape");
        assert!(!ui.has(&line_input(&points)), "{opener}");
        assert_eq!(ui.focused_id(), Some(value.clone()), "{opener}");
    }
    assert_eq!(ui.writes(), 0);
}

#[gpui::test]
fn enter_on_a_changed_number_closes_the_input_and_sends_it_once(cx: &mut TestAppContext) {
    let (fake, points) = story_with_points(5);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-2");

    save_line(&mut ui, &points, "8");

    assert!(!ui.has(&line_input(&points)));
    assert_eq!(ui.edit_bodies(), [json!({"fields": {points.as_str(): 8}})]);
    assert_eq!(ui.label(&format!("prop-{points}")), "Story Points: 8");
    assert_eq!(ui.focused_id(), Some(value_button(&points)));
}

#[gpui::test]
fn leaving_the_input_any_way_drops_the_text_and_sends_nothing(cx: &mut TestAppContext) {
    let (fake, points) = story_with_points(5);
    let input = line_input(&points);
    let value = value_button(&points);
    let mut ui = Ui::signed_in_with(cx, &fake);
    for leave in [
        "escape",
        "click elsewhere",
        "tab",
        "shift-tab",
        "another row",
        "close",
        "another control",
    ] {
        ui.open_issue("CASE-2");
        open_property(&mut ui, &points);
        retype_line(&mut ui, "9");
        assert_eq!(ui.line_value(), "9", "{leave}");

        match leave {
            "click elsewhere" => ui.pointer_click_corner("pane-main"),
            "another row" => ui.pointer_click("issue-CASE-4"),
            "close" => ui.pointer_click("pane-close"),
            "another control" => ui.pointer_click_id(&value_button("priority")),
            key => ui.press(key),
        }

        assert!(!ui.has(&input), "{leave}");
        assert_eq!(ui.writes(), 0, "{leave}");
        assert!(!ui.has("message-dismiss"), "{leave}");
        match leave {
            "another row" => assert_eq!(ui.pane_key().as_deref(), Some("CASE-4")),
            "close" => assert!(!ui.has("issue-pane")),
            "another control" => assert!(ui.has(LIST_SEARCH)),
            _ => assert_eq!(ui.pane_key().as_deref(), Some("CASE-2"), "{leave}"),
        }
        if ui.has("pane-close") {
            ui.click("pane-close");
        }
        ui.open_issue("CASE-2");
        assert!(!ui.has(&input), "{leave}");
        ui.click(&value);
        assert_eq!(ui.line_value(), "5", "{leave}");
        ui.press("escape");
        ui.click("pane-close");
    }
    assert_eq!(stored_field(&fake, "CASE-2", &points), 5);
}

#[gpui::test]
fn the_input_stays_open_while_another_desktop_window_has_focus(cx: &mut TestAppContext) {
    let (fake, points) = story_with_points(5);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-2");
    open_property(&mut ui, &points);
    retype_line(&mut ui, "9");

    ui.cx.update(|window, _| window.activate_window());
    ui.settle();
    assert!(ui.cx.update(|window, _| window.is_window_active()));

    ui.cx.deactivate_window();
    ui.settle();

    assert!(!ui.cx.update(|window, _| window.is_window_active()));
    assert!(ui.has(&line_input(&points)));
    assert_eq!(ui.line_value(), "9");
    assert_eq!(ui.writes(), 0);
}

#[derive(Debug)]
enum AtEnter {
    Unchanged,
    Sends(Value),
    Invalid(String),
}

fn invalid(message: &str) -> AtEnter {
    AtEnter::Invalid(message.to_owned())
}

fn assert_at_enter(
    ui: &mut Ui<'_>,
    fake: &FakeJira,
    (key, field): (&str, &str),
    (held, typed, expected): (&Value, &str, &AtEnter),
) {
    let context = format!("{field} held {held} typed {typed:?}: {expected:?}");
    set_stored(fake, key, field, held);
    if ui.has("pane-close") {
        ui.click("pane-close");
    }
    ui.open_issue(key);
    open_property(ui, field);
    retype_line(ui, typed);
    assert_eq!(ui.line_value(), typed, "{context}");
    let before = ui.writes();

    ui.press("enter");

    let open = ui.has(&line_input(field));
    let message = message_under(field);
    match expected {
        AtEnter::Unchanged => {
            assert!(!open, "{context}");
            assert_eq!(ui.writes(), before, "{context}");
        }
        AtEnter::Sends(sent) => {
            assert!(!open, "{context}");
            assert_eq!(ui.writes(), before + 1, "{context}");
            assert_eq!(
                ui.edit_bodies().last(),
                Some(&json!({"fields": {field: sent}})),
                "{context}"
            );
        }
        AtEnter::Invalid(text) => {
            assert!(open, "{context}");
            assert_eq!(&ui.label(&message), text, "{context}");
            assert_eq!(ui.writes(), before, "{context}");
            ui.press("escape");
        }
    }
}

fn assert_table(cx: &mut TestAppContext, key: &str, name: &str, cases: &[(Value, &str, AtEnter)]) {
    let fake = FakeJira::mockup_world();
    let field = screen_field(&fake, key, name);
    let field = if name == "Due date" {
        "duedate".to_owned()
    } else {
        field
    };
    let mut ui = Ui::signed_in_with(cx, &fake);
    for (held, typed, expected) in cases {
        assert_at_enter(&mut ui, &fake, (key, &field), (held, typed, expected));
    }
}

#[gpui::test]
fn the_number_input_follows_the_text_table(cx: &mut TestAppContext) {
    use AtEnter::{Sends, Unchanged};
    let five = json!(5);
    let none = Value::Null;
    let huge = "9".repeat(400);
    let mut cases = vec![
        (five.clone(), "5", Unchanged),
        (five.clone(), " 5 ", Unchanged),
        (five.clone(), "5.0", Unchanged),
        (json!(7), "007", Unchanged),
        (five.clone(), "8", Sends(json!(8))),
        (five.clone(), "-7", Sends(json!(-7))),
        (five.clone(), "0.5", Sends(json!(0.5))),
        (five.clone(), "0", Sends(json!(0))),
        (none.clone(), "007", Sends(json!(7))),
        (none.clone(), "0", Sends(json!(0))),
        (five.clone(), " 8 ", Sends(json!(8))),
        (five.clone(), "", Sends(Value::Null)),
        (five.clone(), "   ", Sends(Value::Null)),
        (none.clone(), "", Unchanged),
        (none, "   ", Unchanged),
    ];
    for typed in [
        "+5", ".5", "5.", "1e5", "NaN", "inf", "1,5", "1 000", "abc", "-", &huge,
    ] {
        cases.push((five.clone(), typed, invalid(copy::ENTER_A_NUMBER)));
    }
    assert_table(cx, "CASE-2", "Story Points", &cases);
}

#[gpui::test]
fn the_date_input_follows_the_text_table(cx: &mut TestAppContext) {
    use AtEnter::{Sends, Unchanged};
    let held = json!("2026-11-25");
    let none = Value::Null;
    let mut cases = vec![
        (held.clone(), "2026-11-25", Unchanged),
        (held.clone(), "  2026-11-25  ", Unchanged),
        (held.clone(), "2026-12-15", Sends(json!("2026-12-15"))),
        (held.clone(), " 2026-12-15 ", Sends(json!("2026-12-15"))),
        (none.clone(), "2024-02-29", Sends(json!("2024-02-29"))),
        (held.clone(), "", Sends(Value::Null)),
        (held.clone(), "   ", Sends(Value::Null)),
        (none.clone(), "", Unchanged),
        (none, "   ", Unchanged),
    ];
    for typed in [
        "2023-02-29",
        "2026-13-01",
        "2026-1-5",
        "15/12/2026",
        "tomorrow",
    ] {
        cases.push((held.clone(), typed, invalid(copy::ENTER_A_DATE)));
    }
    assert_table(cx, "CASE-2", "Due date", &cases);
}

#[gpui::test]
fn the_text_input_follows_the_text_table(cx: &mut TestAppContext) {
    use AtEnter::{Sends, Unchanged};
    let held = json!("Ops 1");
    let none = Value::Null;
    let long = "x".repeat(256);
    let cases = [
        (held.clone(), "Ops 1", Unchanged),
        (none.clone(), "", Unchanged),
        (none, "   ", Unchanged),
        (held.clone(), " Ops 1", Sends(json!(" Ops 1"))),
        (held.clone(), "Ops 1 ", Sends(json!("Ops 1 "))),
        (held.clone(), "ops 1", Sends(json!("ops 1"))),
        (held.clone(), long.as_str(), Sends(json!(long))),
        (held.clone(), "", Sends(Value::Null)),
        (held, "   ", Sends(Value::Null)),
    ];
    assert_table(cx, "CASE-3", "Ticket ref", &cases);
}

#[gpui::test]
fn the_web_address_input_follows_the_text_table(cx: &mut TestAppContext) {
    use AtEnter::{Sends, Unchanged};
    let held = json!("https://a.test/run");
    let none = Value::Null;
    let mut cases = vec![
        (held.clone(), "https://a.test/run", Unchanged),
        (held.clone(), "  https://a.test/run ", Unchanged),
        (held.clone(), "http://b.test", Sends(json!("http://b.test"))),
        (
            held.clone(),
            "  https://b.test  ",
            Sends(json!("https://b.test")),
        ),
        (held.clone(), "http://", Sends(json!("http://"))),
        (held.clone(), "", Sends(Value::Null)),
        (held.clone(), "   ", Sends(Value::Null)),
        (none.clone(), "", Unchanged),
        (none, "   ", Unchanged),
    ];
    for typed in [
        "www.example.com",
        "ftp://x",
        "mailto:a@b.c",
        "HTTP://X",
        "http:/x",
    ] {
        cases.push((held.clone(), typed, invalid(copy::ENTER_A_WEB_ADDRESS)));
    }
    assert_table(cx, "CASE-3", "Runbook", &cases);
}

#[gpui::test]
fn a_required_input_refuses_blanks_over_a_value_and_closes_over_none(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let fields = [
        ("CASE-2", "Story Points", json!(3)),
        ("CASE-2", "Due date", json!("2026-11-25")),
        ("CASE-3", "Ticket ref", json!("Ops 1")),
        ("CASE-3", "Runbook", json!("https://a.test")),
    ]
    .map(|(key, name, held)| {
        let id = if name == "Due date" {
            "duedate".to_owned()
        } else {
            screen_field(&fake, key, name)
        };
        (key, name, id, held)
    });
    let changes = ScreenChanges {
        required: fields
            .iter()
            .map(|(_, _, id, _)| (id.clone(), true))
            .collect(),
        ..ScreenChanges::default()
    };
    let mut ui = signed_in_with_screen(cx, &fake, changes);
    for (key, name, id, held) in &fields {
        let refused = AtEnter::Invalid(copy::field_required(name));
        for (held, typed, expected) in [
            (held, "", &refused),
            (held, "   ", &refused),
            (&Value::Null, "", &AtEnter::Unchanged),
            (&Value::Null, "   ", &AtEnter::Unchanged),
        ] {
            assert_at_enter(&mut ui, &fake, (key, id), (held, typed, expected));
        }
    }
    assert_eq!(ui.writes(), 0);
}

#[gpui::test]
fn pasted_text_loses_its_line_breaks_in_the_line_input(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let reference = screen_field(&fake, "CASE-3", "Ticket ref");
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-3");
    open_property(&mut ui, &reference);
    retype_line(&mut ui, "");
    ui.cx
        .write_to_clipboard(ClipboardItem::new_string("Ops\r\n-12\nurgent\r".to_owned()));

    ui.press("ctrl-v");

    assert_eq!(ui.line_value(), "Ops-12urgent");
    assert_eq!(ui.writes(), 0);
    ui.press("enter");
    assert_eq!(
        ui.edit_bodies(),
        [json!({"fields": {reference.as_str(): "Ops-12urgent"}})]
    );
}

#[gpui::test]
fn an_invalid_entry_stays_open_with_its_message_until_the_text_changes(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let points = screen_field(&fake, "CASE-2", "Story Points");
    let runbook = screen_field(&fake, "CASE-3", "Runbook");
    let mut ui = Ui::signed_in_with(cx, &fake);
    for (key, field, typed, message) in [
        ("CASE-2", points.as_str(), "1e5", copy::ENTER_A_NUMBER),
        ("CASE-2", "duedate", "2023-02-29", copy::ENTER_A_DATE),
        (
            "CASE-3",
            runbook.as_str(),
            "www.example.com",
            copy::ENTER_A_WEB_ADDRESS,
        ),
    ] {
        let input = line_input(field);
        let under = message_under(field);
        ui.open_issue(key);
        open_property(&mut ui, field);
        assert!(!ui.node(&input).invalid, "{typed}");
        assert!(!ui.has(&under), "{typed}");
        retype_line(&mut ui, typed);

        for _ in 0..2 {
            ui.press("enter");

            assert_eq!(ui.line_value(), typed);
            assert_eq!(ui.focused_id(), Some(input.clone()), "{typed}");
            assert!(ui.node(&input).invalid, "{typed}");
            let note = ui.node(&under);
            assert_eq!(note.role, Role::Alert, "{typed}");
            assert_eq!(note.label, message);
            assert!(ui.bounds(&under).top() >= ui.bounds(&input).bottom());
        }

        ui.type_text("0");
        assert!(!ui.has(&under), "{typed}");
        assert!(!ui.node(&input).invalid, "{typed}");
        assert_eq!(ui.line_value(), format!("{typed}0"));

        retype_line(&mut ui, typed);
        ui.press("enter");
        assert!(ui.has(&under), "{typed}");
        ui.press("escape");
        assert!(!ui.has(&input), "{typed}");
        assert!(!ui.has(&under), "{typed}");
        open_property(&mut ui, field);
        assert!(!ui.has(&under), "{typed}");

        retype_line(&mut ui, typed);
        ui.press("enter");
        ui.pointer_click_corner("pane-main");
        assert!(!ui.has(&input), "{typed}");
        assert!(!ui.has(&under), "{typed}");
        ui.click("pane-close");
    }
    assert_eq!(ui.writes(), 0);
    assert!(!ui.has("message-dismiss"));
}

#[gpui::test]
fn emptying_a_required_number_is_refused_in_place(cx: &mut TestAppContext) {
    let (fake, points) = story_with_points(3);
    let changes = ScreenChanges {
        required: vec![(points.clone(), true)],
        ..ScreenChanges::default()
    };
    let mut ui = signed_in_with_screen(cx, &fake, changes);
    ui.open_issue("CASE-2");

    save_line(&mut ui, &points, "");

    assert_eq!(ui.line_value(), "");
    assert!(ui.node(&line_input(&points)).invalid);
    let note = ui.node(&message_under(&points));
    assert_eq!(note.role, Role::Alert);
    assert_eq!(note.label, "Story Points is required");
    assert_eq!(ui.writes(), 0);
    assert!(!ui.has("message-dismiss"));
    assert_eq!(stored_field(&fake, "CASE-2", &points), 3);
    ui.press("escape");
    assert_eq!(ui.label(&format!("prop-{points}")), "Story Points: 3");
}

#[gpui::test]
fn s_reaches_the_status_picker_during_a_save_and_status_moves_by_transition(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold_on(Call::EditIssue, "CASE-4");
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-4");
    ui.press("p");
    ui.press("down enter");
    assert!(ui.has("issue-CASE-4-saving"));
    assert_eq!(ui.focused_id(), Some(value_button("priority")));

    ui.press("s");

    assert_eq!(ui.focused_id().as_deref(), Some("status-options"));
    assert_no_picker(&mut ui, "s");
    assert_eq!(ui.option_names(), ["In Progress", "Done"]);
    ui.press("tab");
    let first = ui.options().remove(0);
    assert_eq!(ui.focused_id(), Some(first.id));
    ui.activate("enter");

    let transitions = ui.rig.requests_of(Call::RunTransition);
    assert_eq!(transitions.len(), 1);
    assert_eq!(transitions[0].target, "CASE-4");
    assert_eq!(ui.label("pane-status"), "In Progress");
    assert_eq!(
        ui.edit_bodies(),
        [json!({"fields": {"priority": {"id": "5"}}})]
    );
    held.release();
    ui.settle();
    assert_eq!(
        stored_field(&fake, "CASE-4", "status")["name"],
        "In Progress"
    );
    assert_eq!(ui.edit_bodies().len(), 1);
}

fn assert_keys_reach_the_list(ui: &mut Ui<'_>, context: &str) {
    assert!(!ui.has("issue-pane"), "{context}");
    let before = ui.selected_rows();
    ui.press("j");
    let after = ui.selected_rows();
    assert_ne!(after, before, "{context}: j moved nothing");
    ui.press("enter");
    assert_eq!(ui.pane_key(), after.first().cloned(), "{context}");
}

#[gpui::test]
fn s_then_esc_closes_the_pane_and_the_list_keeps_the_keyboard(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-4");

    ui.press("s");
    assert_eq!(ui.focused_id().as_deref(), Some("status-options"));
    ui.press("escape");

    assert_keys_reach_the_list(&mut ui, "s then esc");
}

#[gpui::test]
fn s_does_nothing_on_a_failed_pane(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    fake.refuse_next(Call::ReadIssue, 404);
    ui.open_issue("CASE-4");
    assert!(ui.has("pane-error"));
    let focus = ui.focused_id();

    ui.press("s");

    assert_eq!(ui.focused_id(), focus);
    ui.press("escape");
    assert_keys_reach_the_list(&mut ui, "s on a failed pane");

    fake.refuse_next(Call::ReadIssue, 404);
    ui.open_issue("CASE-4");
    assert!(ui.has("pane-error"));
    ui.press("s c");
    assert!(ui.has("create-dialog"));
}

#[gpui::test]
fn s_does_nothing_on_a_loading_pane_before_or_after_its_read_answers(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold_on(Call::ReadIssue, "CASE-2");
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-2");
    assert!(!ui.has("properties"));
    let focus = ui.focused_id();

    ui.press("s");
    assert_eq!(ui.focused_id(), focus);
    held.release();
    ui.settle();

    assert!(ui.has("properties"));
    assert_eq!(ui.focused_id(), focus);

    let held = fake.hold_on(Call::ReadIssue, "CASE-4");
    ui.open_issue("CASE-4");
    ui.press("s escape");
    assert_keys_reach_the_list(&mut ui, "s on a loading pane");
    held.release();
    ui.settle();
}

#[derive(Clone, Copy, Debug)]
enum Holding {
    List,
    Option,
}

#[derive(Clone, Copy, Debug)]
enum Leaving {
    Closed,
    Reloading,
    Failed,
}

#[gpui::test]
fn a_status_list_that_leaves_the_screen_hands_the_keyboard_to_the_list(cx: &mut TestAppContext) {
    for holding in [Holding::List, Holding::Option] {
        for leaving in [Leaving::Closed, Leaving::Reloading, Leaving::Failed] {
            let at = format!("{holding:?} {leaving:?}");
            let fake = FakeJira::mockup_world();
            let mut ui = Ui::signed_in_with(cx, &fake);
            ui.open_issue("CASE-4");
            ui.press("s");
            if matches!(holding, Holding::Option) {
                ui.press("tab");
                let first = ui.options().remove(0);
                assert_eq!(ui.focused_id(), Some(first.id), "{at}");
            }
            let held = match leaving {
                Leaving::Closed => {
                    ui.click("pane-close");
                    None
                }
                Leaving::Reloading | Leaving::Failed => {
                    if matches!(leaving, Leaving::Failed) {
                        fake.refuse_next(Call::ReadIssue, 404);
                    }
                    let held = matches!(leaving, Leaving::Reloading)
                        .then(|| fake.hold_on(Call::ReadIssue, "CASE-2"));
                    ui.rig.handle.send(Intent::SelectIssue {
                        key: "CASE-2".to_owned(),
                    });
                    ui.settle();
                    held
                }
            };
            assert!(!ui.has("status-options"), "{at}");

            if ui.has("issue-pane") {
                ui.press("escape");
            }
            assert_keys_reach_the_list(&mut ui, &at);
            if let Some(held) = held {
                held.release();
                ui.settle();
            }
        }
    }
}

#[gpui::test]
fn the_keyboard_stays_on_the_status_picker_when_its_focused_control_leaves(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-4");
    ui.press("s tab");
    ui.activate("enter");
    assert_eq!(ui.rig.requests_of(Call::RunTransition).len(), 1);
    assert_eq!(ui.focused_id().as_deref(), Some("status-options"));

    fake.refuse_next(Call::Transitions, 500);
    ui.open_issue("CASE-2");
    assert!(ui.has("status-error"));
    ui.tab_to("status-retry");
    ui.activate("enter");
    assert!(!ui.has("status-error"));
    assert_eq!(ui.focused_id().as_deref(), Some("status-options"));

    ui.press("escape");
    assert_keys_reach_the_list(&mut ui, "after the status picker changed");
}

#[derive(Clone, Copy, Debug)]
enum Closing {
    List,
    Input,
}

impl Closing {
    fn open(self, ui: &mut Ui<'_>, points: &str) -> Intent {
        match self {
            Self::List => {
                open_property(ui, "priority");
                Intent::ClosePropertyControl
            }
            Self::Input => {
                open_property(ui, points);
                Intent::CancelProperty {
                    key: "CASE-2".to_owned(),
                    field: points.to_owned(),
                }
            }
        }
    }

    fn value(self, points: &str) -> String {
        match self {
            Self::List => value_button("priority"),
            Self::Input => value_button(points),
        }
    }
}

#[gpui::test]
fn a_closed_control_leaves_the_keyboard_with_whatever_claimed_it_before_a_draw(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let points = screen_field(&fake, "CASE-2", "Story Points");
    let key = || "CASE-2".to_owned();
    let claims = [
        (
            "pane-title-field",
            Intent::StartTitleEdit { key: key() },
            Intent::CancelTitleEdit { key: key() },
        ),
        (
            "description-editor-field",
            Intent::StartContentEdit {
                key: key(),
                field: "description".to_owned(),
            },
            Intent::CancelContentEdit {
                key: key(),
                field: "description".to_owned(),
            },
        ),
        ("create-summary", Intent::OpenCreate, Intent::CloseCreate),
    ];
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-2");
    for closing in [Closing::List, Closing::Input] {
        for (claimant, claim, release) in claims.clone() {
            let at = format!("{closing:?} then {claimant}");
            let close = closing.open(&mut ui, &points);

            ui.apply_before_a_draw([close, claim]);

            assert!(ui.has(claimant), "{at}");
            assert_eq!(ui.focused_id().as_deref(), Some(claimant), "{at}");
            ui.rig.handle.send(release);
            ui.settle();
            assert!(!ui.has(claimant), "{at}");
        }
    }
    none(ui.edit_bodies());
}

#[gpui::test]
fn a_closed_control_gets_the_keyboard_back_when_nothing_else_claims_it_before_a_draw(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let points = screen_field(&fake, "CASE-2", "Story Points");
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-2");
    for closing in [Closing::List, Closing::Input] {
        let close = closing.open(&mut ui, &points);

        ui.apply_before_a_draw([close, Intent::ToggleShowDone]);

        assert_eq!(ui.focused_id(), Some(closing.value(&points)), "{closing:?}");
    }
}

fn assert_nodes(ui: &mut Ui<'_>, expected: &[(&str, Role, Option<&str>)]) {
    ui.assert_unique_ids();
    for (id, role, label) in expected {
        let node = ui.node(id);
        assert_eq!(node.role, *role, "{id}");
        assert!(!node.label.trim().is_empty(), "{id} has no label");
        if let Some(label) = label {
            assert_eq!(node.label, *label, "{id}");
        }
    }
    for node in ui.nodes() {
        if node.id.starts_with("prop") {
            assert!(!node.label.trim().is_empty(), "{} has no label", node.id);
        }
    }
}

fn assert_every_new_node_is_described(cx: &mut TestAppContext, mode: ThemeMode) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    theme(&mut ui, mode);
    ui.open_issue("CASE-2");
    assert_nodes(&mut ui, &[("empty-fields", Role::Button, None)]);

    assert_the_list_nodes_are_described(&mut ui, &fake);
    assert_the_input_nodes_are_described(&mut ui, &fake);
    assert_the_save_nodes_are_described(&mut ui, &fake);
}

fn assert_the_list_nodes_are_described(ui: &mut Ui<'_>, fake: &FakeJira) {
    let reviewer = screen_field(fake, "CASE-2", "Reviewer");
    let value = value_button(&reviewer);
    open_property(ui, &reviewer);
    assert_nodes(
        ui,
        &[
            (&value, Role::ComboBox, Some("Reviewer: None")),
            (LIST_SEARCH, Role::TextInput, Some("Search Reviewer")),
            (
                "prop-list-nothing",
                Role::Status,
                Some(copy::TYPE_TO_SEARCH_PEOPLE),
            ),
        ],
    );
    ui.type_text("zzzz");
    assert_nodes(
        ui,
        &[("prop-list-nothing", Role::Status, Some(copy::NO_MATCHES))],
    );
    fake.refuse_next(Call::People, 500);
    ui.type_text("a");
    assert_nodes(
        ui,
        &[
            ("prop-list-error", Role::Alert, None),
            ("prop-list-retry", Role::Button, Some(strings::TRY_AGAIN)),
        ],
    );
    ui.press("escape");

    let held = fake.hold(Call::People);
    open_property(ui, &reviewer);
    ui.type_text("a");
    assert_nodes(
        ui,
        &[("prop-list-loading", Role::Status, Some(copy::LOADING))],
    );
    held.release();
    ui.settle();
    ui.press("escape");

    ui.press("p");
    let rows = list_rows(ui);
    assert_eq!(rows.len(), 5);
    let ids: Vec<(&str, Role, Option<&str>)> = rows
        .iter()
        .map(|row| (row.id.as_str(), Role::ListBoxOption, None))
        .collect();
    assert_nodes(ui, &ids);
    assert_nodes(
        ui,
        &[
            (OPTIONS, Role::ListBox, Some("Priority")),
            (LIST_SEARCH, Role::TextInput, Some("Search Priority")),
            ("prop-list-hint", Role::Note, Some(copy::ENTER_CHOOSES)),
        ],
    );
    ui.press("escape");
}

fn assert_the_input_nodes_are_described(ui: &mut Ui<'_>, fake: &FakeJira) {
    let points = screen_field(fake, "CASE-2", "Story Points");
    save_line(ui, &points, "abc");
    assert_nodes(
        ui,
        &[
            (&line_input(&points), Role::TextInput, Some("Story Points")),
            (
                &message_under(&points),
                Role::Alert,
                Some(copy::ENTER_A_NUMBER),
            ),
        ],
    );
    ui.press("escape");
}

fn assert_the_save_nodes_are_described(ui: &mut Ui<'_>, fake: &FakeJira) {
    fake.refuse_next(Call::ReadContent, 503);
    ui.press("p");
    pick_row(ui, "High");
    assert_nodes(
        ui,
        &[("prop-priority-note", Role::Status, Some(copy::REREAD))],
    );

    fake.refuse_next(Call::EditIssue, 400);
    ui.press("p");
    pick_row(ui, "Low");
    assert!(
        ui.message()
            .unwrap()
            .starts_with("CASE-2 Priority not saved: ")
    );
    assert_nodes(
        ui,
        &[
            ("message", Role::Alert, None),
            ("message-dismiss", Role::Button, Some(strings::DISMISS)),
        ],
    );

    let held = fake.hold(Call::EditIssue);
    ui.press("p");
    pick_row(ui, "Medium");
    assert_nodes(
        ui,
        &[
            ("pane-saving", Role::Status, Some(strings::SAVING)),
            ("issue-CASE-2-saving", Role::Status, Some(strings::SAVING)),
            (
                &value_button("priority"),
                Role::Button,
                Some("Priority: Medium, saving"),
            ),
        ],
    );
    assert!(ui.node(&value_button("priority")).handler.is_none());
    held.release();
    ui.settle();
    assert!(!ui.has("pane-saving"));
}

#[gpui::test]
fn every_new_node_has_a_role_a_label_and_a_unique_id_in_light(cx: &mut TestAppContext) {
    assert_every_new_node_is_described(cx, THEMES[0]);
}

#[gpui::test]
fn every_new_node_has_a_role_a_label_and_a_unique_id_in_dark(cx: &mut TestAppContext) {
    assert_every_new_node_is_described(cx, THEMES[1]);
}

enum Keyed {
    Picks(&'static str, &'static str),
    Ticks(&'static str, &'static str),
    Types(&'static str),
}

fn gist(value: &Value) -> Value {
    match value {
        Value::Array(list) => list.iter().map(gist).collect(),
        Value::Object(map) => ["displayName", "name", "value", "key"]
            .iter()
            .find_map(|member| map.get(*member).cloned())
            .unwrap_or_else(|| value.clone()),
        other => other.clone(),
    }
}

fn open_by_keyboard(ui: &mut Ui<'_>, field: &str, opener: &'static str) {
    let value = value_button(field);
    if ui.focused_id().as_deref() != Some(value.as_str()) {
        ui.tab_to(&value);
    }
    ui.activate(opener);
}

fn edit_by_keyboard(
    ui: &mut Ui<'_>,
    (key, field): (&str, &str),
    opener: &'static str,
    keyed: &Keyed,
) {
    open_by_keyboard(ui, field, opener);
    match keyed {
        Keyed::Picks(typed, keys) | Keyed::Ticks(typed, keys) => {
            assert_eq!(ui.focused_id().as_deref(), Some(LIST_SEARCH), "{field}");
            if !typed.is_empty() {
                ui.type_text(typed);
            }
            let before = ui.writes();
            ui.press(keys);
            assert_eq!(ui.writes(), before + 1, "{key} {field}");
            if matches!(keyed, Keyed::Ticks(..)) {
                assert_eq!(ui.focused_id().as_deref(), Some(LIST_SEARCH), "{field}");
                ui.press("escape");
            }
        }
        Keyed::Types(text) => {
            assert_eq!(ui.focused_id(), Some(line_input(field)), "{field}");
            let before = ui.writes();
            retype_line(ui, text);
            ui.press("enter");
            assert_eq!(ui.writes(), before + 1, "{key} {field}");
        }
    }
    assert_no_picker(ui, field);
    assert!(!ui.has(&line_input(field)), "{field}");
    assert_eq!(ui.focused_id(), Some(value_button(field)), "{key} {field}");
}

fn open_issue_by_keyboard(ui: &mut Ui<'_>, project: &str, key: &str) {
    if ui.current_projects() != [project] {
        ui.tab_to(&format!("project-{project}"));
        ui.activate("enter");
    }
    ui.tab_to(&format!("issue-{key}"));
    ui.activate("enter");
    assert_eq!(ui.pane_key().as_deref(), Some(key));
    if ui.has("empty-fields") {
        ui.tab_to("empty-fields");
        ui.activate("enter");
        assert_eq!(ui.node("empty-fields").expanded, Some(true));
    }
}

fn assert_keyboard_alone_edits_every_property(cx: &mut TestAppContext, mode: ThemeMode) {
    use Keyed::{Picks, Ticks, Types};
    let (fake, epic) = world_with_choices();
    let radio_story = created(&fake, "OPS", "Story", "Escalate", &json!({}));
    let browser_bug = created(&fake, "CASE1", "Bug", "Menu breaks", &json!({}));
    let mut ui = Ui::signed_in_with(cx, &fake);
    theme(&mut ui, mode);
    let story = vec![
        ("priority", Picks("", "down enter"), json!("High")),
        ("assignee", Picks("omar", "enter"), json!("Omar Haddad")),
        ("parent", Picks("checkout", "enter"), json!(epic)),
        ("labels", Ticks("tria", "enter"), json!(["triaged"])),
        ("Reviewer", Picks("omar", "enter"), json!("Omar Haddad")),
        ("QA engineer", Picks("omar", "enter"), json!("Omar Haddad")),
        ("Approvers", Ticks("omar", "enter"), json!(["Omar Haddad"])),
        ("Story Points", Types("8"), json!(8)),
        ("components", Ticks("audit", "enter"), json!(["Audit"])),
        ("fixVersions", Ticks("2027", "enter"), json!(["2027.01"])),
        ("duedate", Types("2026-12-15"), json!("2026-12-15")),
    ];
    let task = vec![
        ("Regions", Ticks("apac", "enter"), json!(["APAC"])),
        ("Go-live", Types("2026-12-16"), json!("2026-12-16")),
        ("Ticket ref", Types("OPS-12"), json!("OPS-12")),
        (
            "Runbook",
            Types("https://a.test/run"),
            json!("https://a.test/run"),
        ),
    ];
    let bug = vec![("Severity", Picks("", "down enter"), json!("S2 Major"))];
    let radio = vec![
        ("Escalation", Picks("", "down enter"), json!("Urgent")),
        ("Regions", Ticks("", "down enter"), json!(["APAC"])),
    ];
    let checkbox = vec![("Browsers", Ticks("fire", "enter"), json!(["Firefox"]))];
    for (project, key, fields) in [
        ("CASE", "CASE-2", story),
        ("CASE", "CASE-3", task),
        ("CASE", "CASE-5", bug),
        ("OPS", radio_story.as_str(), radio),
        ("CASE1", browser_bug.as_str(), checkbox),
    ] {
        open_issue_by_keyboard(&mut ui, project, key);
        for (at, (field, keyed, stored)) in fields.into_iter().enumerate() {
            let id = if field.starts_with(char::is_uppercase) {
                screen_field(&fake, key, field)
            } else {
                field.to_owned()
            };
            let opener = if at % 2 == 0 { "enter" } else { "space" };
            edit_by_keyboard(&mut ui, (key, &id), opener, &keyed);
            assert_eq!(
                gist(&stored_field(&fake, key, &id)),
                stored,
                "{key} {field}"
            );
        }
        ui.press("escape");
        assert!(!ui.has("issue-pane"), "{key}");
    }
}

#[gpui::test]
fn the_keyboard_alone_edits_every_property_in_light(cx: &mut TestAppContext) {
    assert_keyboard_alone_edits_every_property(cx, THEMES[0]);
}

#[gpui::test]
fn the_keyboard_alone_edits_every_property_in_dark(cx: &mut TestAppContext) {
    assert_keyboard_alone_edits_every_property(cx, THEMES[1]);
}

fn assert_keyboard_alone_retries_cancels_and_clears(cx: &mut TestAppContext, mode: ThemeMode) {
    let (fake, points) = story_with_points(5);
    scenarios::with_create_people(&fake);
    set_stored(
        &fake,
        "CASE-2",
        "assignee",
        &json!({"accountId": "acc-omar"}),
    );
    let mut ui = Ui::signed_in_with(cx, &fake);
    theme(&mut ui, mode);
    open_issue_by_keyboard(&mut ui, "CASE", "CASE-2");

    fake.refuse_next(Call::AssignablePeople, 500);
    open_by_keyboard(&mut ui, "assignee", "enter");
    assert!(ui.has("prop-list-error"));
    ui.tab_to("prop-list-retry");
    ui.activate("enter");
    assert!(!ui.has("prop-list-error"));
    assert!(!list_rows(&mut ui).is_empty());
    ui.press("escape");
    assert_no_picker(&mut ui, "after Try again");
    assert_eq!(ui.writes(), 0);

    open_by_keyboard(&mut ui, "assignee", "space");
    for _ in 0..list_rows(&mut ui).len() {
        if highlighted(&mut ui) == "Unassigned" {
            break;
        }
        ui.press("up");
    }
    assert_eq!(highlighted(&mut ui), "Unassigned");
    ui.press("enter");
    assert_eq!(stored_field(&fake, "CASE-2", "assignee"), Value::Null);

    open_by_keyboard(&mut ui, &points, "enter");
    retype_line(&mut ui, "9");
    ui.press("escape");
    assert_eq!(ui.focused_id(), Some(value_button(&points)));
    assert_eq!(stored_field(&fake, "CASE-2", &points), 5);

    open_by_keyboard(&mut ui, &points, "space");
    retype_line(&mut ui, "");
    ui.press("enter");
    assert_eq!(stored_field(&fake, "CASE-2", &points), Value::Null);
    assert_eq!(ui.writes(), 2);
}

#[gpui::test]
fn the_keyboard_alone_retries_cancels_and_clears_in_light(cx: &mut TestAppContext) {
    assert_keyboard_alone_retries_cancels_and_clears(cx, THEMES[0]);
}

#[gpui::test]
fn the_keyboard_alone_retries_cancels_and_clears_in_dark(cx: &mut TestAppContext) {
    assert_keyboard_alone_retries_cancels_and_clears(cx, THEMES[1]);
}
