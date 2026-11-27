#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{Role, TestAppContext};
use j4m_app::strings;
use j4m_core::copy;
use jira_api::JiraError;
use jira_api::fake::scenarios::{self, EpicEditProject};
use jira_api::fake::world::MANAGER_NAME;
use jira_api::fake::{Call, FakeJira, ScreenKind, status_400};
use serde_json::{Value, json};
use support::epics::{
    assert_epic_marked, assert_epic_unmarked, await_gone, edit_world, editing, empty_world,
    focus_is, row, row_mark, rows_in_group,
};
use support::{
    LIST_SEARCH, SITE, TOKEN, Ui, assert_named, assert_no_token, assert_saving, assert_settled,
    assert_toast_clears_at_four_seconds, edit_stored, line_input, list_labels, list_rows, none,
    open_property, pick_row, retype_line, retype_title, reveal_empty_fields, save_line, save_title,
    screen_field, stored_field, value_button,
};

mod support;

const DESCRIPTION: &str = "description";
const EDIT: &str = "description-edit";
const FIELD: &str = "description-editor-field";
const WRITE: &str = "description-editor-write";
const PREVIEW_TAB: &str = "description-editor-preview-tab";
const PREVIEW: &str = "description-editor-preview";
const CANCEL: &str = "description-editor-cancel";
const SAVE: &str = "description-editor-save";
const LINE: &str = "empty-fields";
const BAD_DATE: &str = "Enter a valid date.";

fn pane_title(ui: &mut Ui<'_>) -> String {
    ui.label("pane-title")
}

fn epic_label(key: &str) -> String {
    format!("{} {key}", strings::EPIC_PANE)
}

fn row_text(ui: &mut Ui<'_>, key: &str) -> String {
    ui.label(&row(key))
}

fn shown_row(key: &str, summary: &str, status: &str) -> String {
    format!("{key} {summary} {status}")
}

fn count(ui: &mut Ui<'_>) -> String {
    ui.label("epics-count")
}

fn browse(key: &str) -> String {
    format!("{SITE}/browse/{key}")
}

fn move_to(ui: &mut Ui<'_>, status: &str) {
    assert!(ui.pick(status), "{status} cannot be picked");
}

fn property_names(ui: &mut Ui<'_>) -> Vec<String> {
    ui.labels_of("properties", Role::ListItem)
        .into_iter()
        .map(|label| label.split(':').next().unwrap().to_owned())
        .collect()
}

fn ids_starting(ui: &mut Ui<'_>, prefix: &str) -> Vec<String> {
    ui.nodes()
        .into_iter()
        .map(|node| node.id)
        .filter(|id| id.starts_with(prefix))
        .collect()
}

fn pick_manager(ui: &mut Ui<'_>) {
    let label = list_labels(ui)
        .into_iter()
        .find(|label| label.starts_with(MANAGER_NAME))
        .unwrap_or_else(|| panic!("{MANAGER_NAME} is not listed"));
    pick_row(ui, &label);
}

fn row_assignee(ui: &mut Ui<'_>, key: &str) -> (String, Option<String>) {
    let node = ui.node(&format!("{}-assignee", row(key)));
    (node.label, node.tooltip)
}

fn allowed_priorities(fake: &FakeJira, key: &str) -> Vec<String> {
    let answer = fake
        .with_world(|world| world.read_issue(key, Some("*all"), Some("editmeta")))
        .unwrap_or_else(|refusal| panic!("{key} is not stored: {refusal:?}"));
    answer.body["editmeta"]["fields"]["priority"]["allowedValues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value["name"].as_str().unwrap().to_owned())
        .collect()
}

fn set_status(fake: &FakeJira, key: &str, status: &str) {
    fake.with_world(|world| status.clone_into(&mut world.issue_mut(key).unwrap().status));
}

fn assert_node(ui: &mut Ui<'_>, id: &str, role: Role, label: &str) {
    let node = ui.node(id);
    assert_eq!((node.role, node.label.as_str()), (role, label), "{id}");
}

#[gpui::test]
fn the_title_opens_on_a_click_and_cancels_on_esc(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let mut ui = editing(cx, &fake, &epics.plain);
    let sent = fake.requests().len();

    ui.pointer_click("pane-title");

    assert!(ui.title_focused());
    assert_eq!(ui.title_value(), "Intake form v2");
    assert_node(
        &mut ui,
        "pane-title-field",
        Role::TextInput,
        strings::TITLE_FIELD,
    );

    ui.type_text(" and more");
    ui.press("escape");

    assert!(!ui.has("pane-title-field"));
    assert_eq!(pane_title(&mut ui), "Intake form v2");
    assert_eq!(
        row_text(&mut ui, &epics.plain),
        shown_row(&epics.plain, "Intake form v2", "To Do")
    );
    assert_eq!(fake.requests().len(), sent);
    assert_eq!(ui.label("epic-pane"), epic_label(&epics.plain));
    ui.press("escape");
    assert!(!ui.has("epic-pane"));
}

#[gpui::test]
fn the_title_opens_and_saves_by_enter_alone(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let mut ui = editing(cx, &fake, &epics.plain);
    ui.tab_to("pane-title");

    ui.activate("enter");

    assert!(ui.title_focused());
    assert_eq!(ui.title_value(), "Intake form v2");

    retype_title(&mut ui, "Intake revamp");
    ui.press("enter");

    assert!(!ui.has("pane-title-field"));
    assert_eq!(pane_title(&mut ui), "Intake revamp");
    assert_eq!(
        row_text(&mut ui, &epics.plain),
        shown_row(&epics.plain, "Intake revamp", "To Do")
    );
    assert_eq!(
        ui.edit_bodies(),
        [json!({"fields": {"summary": "Intake revamp"}})]
    );
}

#[gpui::test]
fn a_pending_title_shows_in_pane_row_and_chip_then_the_row_heads_its_group(
    cx: &mut TestAppContext,
) {
    let (fake, epics) = edit_world();
    let key = epics.full.clone();
    let mut ui = editing(cx, &fake, &key);
    let before = ui.epic_rows();
    assert!(
        rows_in_group(&mut ui, "To Do")
            .iter()
            .position(|listed| *listed == key)
            .unwrap()
            >= 2
    );
    let held = fake.hold(Call::EditIssue);

    save_title(&mut ui, "Intake revamp");

    assert_eq!(pane_title(&mut ui), "Intake revamp");
    assert_epic_marked(&mut ui, &key);
    assert_eq!(ui.label("pane-title-saving"), strings::SAVING);
    assert_eq!(
        row_text(&mut ui, &key),
        shown_row(&key, "Intake revamp", "To Do")
    );
    assert_eq!(ui.epic_rows(), before);

    ui.click("project-CASE-issues");

    let chip = ui.node(&format!("issue-{}-epic", epics.child));
    assert_eq!(
        chip.tooltip,
        Some(copy::epic_chip_text(&key, "Intake revamp"))
    );

    ui.show_epics("CASE");
    ui.click(&row(&key));
    assert_epic_marked(&mut ui, &key);
    assert_eq!(ui.label("pane-title-saving"), strings::SAVING);
    held.release();
    await_gone(&mut ui, &row_mark(&key));

    assert_epic_unmarked(&mut ui, &key);
    assert_eq!(rows_in_group(&mut ui, "To Do").first(), Some(&key));
    assert_eq!(ui.label(&format!("{}-age", row(&key))), copy::JUST_NOW);
    assert_eq!(pane_title(&mut ui), "Intake revamp");
    assert_eq!(ui.label("pane-updated"), copy::UPDATED_JUST_NOW);

    ui.click("project-CASE-issues");

    let chip = ui.node(&format!("issue-{}-epic", epics.child));
    assert_eq!(
        chip.tooltip,
        Some(copy::epic_chip_text(&key, "Intake revamp"))
    );
}

#[gpui::test]
fn the_description_editor_saves_by_ctrl_enter_and_shows_the_text_at_once(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let key = epics.plain.clone();
    let mut ui = editing(cx, &fake, &key);
    let held = fake.hold(Call::EditIssue);
    ui.open_editor(DESCRIPTION);
    assert!(ui.editor_focused());
    ui.type_markdown("One sitting only");
    ui.click(PREVIEW_TAB);
    assert_eq!(ui.label("description-preview-block-0"), "One sitting only");
    assert!(!ui.has(FIELD));
    ui.click(WRITE);
    assert_eq!(ui.editor_text(), "One sitting only");
    ui.focus_node(FIELD);

    ui.press("ctrl-enter");

    assert!(!ui.has(FIELD));
    assert_eq!(ui.label("description-block-0"), "One sitting only");
    assert_epic_marked(&mut ui, &key);
    assert_eq!(ui.label("description-saving"), strings::SAVING);

    held.release();
    await_gone(&mut ui, &row_mark(&key));
    assert_epic_unmarked(&mut ui, &key);
    ui.click("epic-pane-close");
    ui.click(&row(&key));

    assert_eq!(ui.label("description-block-0"), "One sitting only");
}

#[gpui::test]
fn the_description_sends_nothing_on_cancel_or_unchanged_and_clears_when_emptied(
    cx: &mut TestAppContext,
) {
    let (fake, epics) = edit_world();
    let mut ui = editing(cx, &fake, &epics.plain);
    let shown = ui.label("description-block-0");

    ui.open_editor(DESCRIPTION);
    ui.type_markdown("Thrown away");
    ui.click(CANCEL);

    assert!(!ui.has(FIELD));
    assert_eq!(ui.label("description-block-0"), shown);
    assert_eq!(ui.writes(), 0);

    ui.open_editor(DESCRIPTION);
    ui.press("ctrl-enter");

    assert!(!ui.has(FIELD));
    assert_eq!(ui.label("description-block-0"), shown);
    assert!(!ui.has(&row_mark(&epics.plain)));
    assert_eq!(ui.writes(), 0);

    ui.open_editor(DESCRIPTION);
    ui.type_markdown("");
    ui.click(SAVE);

    assert_eq!(ui.label("description-empty"), copy::NO_DESCRIPTION);
    assert_eq!(ui.label(EDIT), copy::add_label(copy::DESCRIPTION));
    assert_eq!(stored_field(&fake, &epics.plain, DESCRIPTION), Value::Null);
    assert_eq!(ui.writes(), 1);
}

#[gpui::test]
fn a_locked_description_draws_placeholders_and_no_edit_and_is_never_sent(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let key = epics.locked.clone();
    let stored = stored_field(&fake, &key, DESCRIPTION);
    let mut ui = editing(cx, &fake, &key);
    let placeholders: Vec<String> = ui
        .shown_within(DESCRIPTION)
        .into_iter()
        .filter(|(role, _)| *role == Role::Group)
        .map(|(_, label)| label)
        .collect();
    assert_eq!(
        placeholders,
        ["Panel", "Table", "Image"].map(copy::not_shown)
    );
    let note = ui.label("description-lock");
    for kind in ["panel", "table", "image"] {
        assert!(note.to_lowercase().contains(kind), "{note}");
    }
    assert!(!ui.has(EDIT));
    ui.click("description-lock-open");
    assert_eq!(ui.opened_url(), Some(browse(&key)));

    save_title(&mut ui, "Panel epic revamp");
    open_property(&mut ui, "priority");
    pick_row(&mut ui, "Highest");
    move_to(&mut ui, "In Progress");
    await_gone(&mut ui, &row_mark(&key));

    assert_eq!(ui.label("description-lock"), note);
    assert!(!ui.has(EDIT));
    assert_eq!(ui.edit_bodies().len(), 2);
    for body in ui.edit_bodies() {
        assert!(body["fields"].get(DESCRIPTION).is_none(), "{body}");
        assert!(body["update"].get(DESCRIPTION).is_none(), "{body}");
    }
    for request in ui.rig.requests_of(Call::RunTransition) {
        assert!(!request.detail.contains(DESCRIPTION), "{request:?}");
    }
    assert_eq!(stored_field(&fake, &key, DESCRIPTION), stored);
}

#[gpui::test]
fn add_writes_the_first_description_of_an_epic(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let key = epics.bare.clone();
    let mut ui = editing(cx, &fake, &key);
    assert_eq!(ui.label("description-empty"), copy::NO_DESCRIPTION);
    assert_eq!(ui.label(EDIT), copy::add_label(copy::DESCRIPTION));
    let held = fake.hold(Call::EditIssue);

    ui.save_content(DESCRIPTION, "First words");

    assert_eq!(ui.label("description-block-0"), "First words");
    assert!(!ui.has("description-empty"));
    assert_epic_marked(&mut ui, &key);
    assert_eq!(ui.label("description-saving"), strings::SAVING);

    held.release();
    await_gone(&mut ui, &row_mark(&key));
    assert_eq!(ui.label(EDIT), copy::edit_label(copy::DESCRIPTION));
    ui.click("epic-pane-close");
    ui.click(&row(&key));

    assert_eq!(ui.label("description-block-0"), "First words");
    assert_eq!(ui.label(EDIT), copy::edit_label(copy::DESCRIPTION));
}

#[gpui::test]
fn each_paragraph_field_has_a_section_that_saves_alone(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let key = epics.full.clone();
    let criteria = screen_field(&fake, &key, "Acceptance criteria");
    let criteria_prefix = format!("paragraph-{criteria}");
    let environment = "paragraph-environment";
    let mut ui = editing(cx, &fake, &key);
    assert_eq!(
        ui.label(&format!("{criteria_prefix}-heading")),
        "Acceptance criteria"
    );
    assert_eq!(
        ui.label(&format!("{criteria_prefix}-block-0")),
        "Reviewers see cases by age."
    );
    assert_eq!(
        ui.label(&format!("{criteria_prefix}-edit")),
        copy::edit_label("Acceptance criteria")
    );
    assert_eq!(ui.label(&format!("{environment}-heading")), "Environment");
    assert_eq!(ui.label(&format!("{environment}-empty")), "Empty");
    assert_eq!(
        ui.label(&format!("{environment}-edit")),
        copy::add_label("Environment")
    );
    let description = ui.bounds(DESCRIPTION);
    let first = ui.bounds(&criteria_prefix);
    let second = ui.bounds(environment);
    assert!(description.bottom() <= first.top());
    assert!(first.bottom() <= second.top());

    ui.save_content(&criteria_prefix, "Sorted by age");
    await_gone(&mut ui, &row_mark(&key));

    assert_eq!(
        ui.label(&format!("{criteria_prefix}-block-0")),
        "Sorted by age"
    );
    assert_eq!(ui.label(&format!("{environment}-empty")), "Empty");

    ui.save_content(environment, "Staging only");
    await_gone(&mut ui, &row_mark(&key));

    assert_eq!(ui.label(&format!("{environment}-block-0")), "Staging only");
    assert_eq!(
        ui.label(&format!("{environment}-edit")),
        copy::edit_label("Environment")
    );
    let sent: Vec<Vec<String>> = ui
        .edit_bodies()
        .iter()
        .map(|body| {
            body["fields"]
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect()
        })
        .collect();
    assert_eq!(sent, [vec![criteria], vec!["environment".to_owned()]]);

    ui.click(&row(&epics.valued));

    assert_eq!(ui.label("epic-pane"), epic_label(&epics.valued));
    assert!(ui.has("properties"));
    none(ids_starting(&mut ui, "paragraph-"));
}

#[gpui::test]
fn the_status_list_holds_jiras_offer_and_a_pick_heads_the_new_group(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let key = epics.chain.clone();
    set_status(&fake, &epics.plain, "In Progress");
    fake.with_world(|world| {
        let newer = world.issue(&key).unwrap().updated + 1;
        world.issue_mut(&epics.plain).unwrap().updated = newer;
    });
    let mut ui = editing(cx, &fake, &key);
    ui.press("s");
    focus_is(&mut ui, "status-options");
    assert_eq!(ui.option_names(), ["In Progress"]);
    let held = fake.hold(Call::RunTransition);

    ui.press("tab");
    ui.activate("enter");

    assert_eq!(ui.label("pane-status"), "In Progress");
    assert_epic_marked(&mut ui, &key);
    assert_eq!(
        rows_in_group(&mut ui, "In Progress"),
        [key.clone(), epics.plain.clone()]
    );
    assert!(!rows_in_group(&mut ui, "To Do").contains(&key));

    held.release();
    await_gone(&mut ui, &row_mark(&key));

    assert_epic_unmarked(&mut ui, &key);
    assert_eq!(ui.label("pane-status"), "In Progress");
    assert_eq!(
        rows_in_group(&mut ui, "In Progress"),
        [key.clone(), epics.plain.clone()]
    );
    assert_eq!(ui.option_names(), ["Done"]);
}

#[gpui::test]
fn a_blocking_screen_sends_nothing_and_its_toast_lasts_four_seconds(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let key = epics.plain.clone();
    set_status(&fake, &key, "In Progress");
    fake.screen("Done", ScreenKind::RequiredPair);
    let mut ui = editing(cx, &fake, &key);
    let rows = ui.epic_rows();
    let shown = count(&mut ui);

    move_to(&mut ui, "Done");

    assert_eq!(
        ui.message(),
        Some(format!(
            "Jira asks for Resolution, Fix versions to move {key} to Done."
        ))
    );
    assert_eq!(ui.node("message").role, Role::Alert);
    assert_node(
        &mut ui,
        "message-open-in-browser",
        Role::Button,
        "Finish in the browser",
    );
    assert_node(&mut ui, "message-dismiss", Role::Button, strings::DISMISS);
    assert_epic_unmarked(&mut ui, &key);
    assert_eq!(ui.label("pane-status"), "In Progress");
    assert_eq!((ui.epic_rows(), count(&mut ui)), (rows, shown));
    assert_eq!(ui.rig.requests_of(Call::RunTransition).len(), 0);
    assert_toast_clears_at_four_seconds(&mut ui, "epic-pane");
    assert!(!ui.has("message-open-in-browser"));
}

#[gpui::test]
fn a_screen_stop_clears_on_finish_and_on_another_epic(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let key = epics.plain.clone();
    set_status(&fake, &key, "In Progress");
    fake.screen("Done", ScreenKind::RequiredPair);
    let mut ui = editing(cx, &fake, &key);
    move_to(&mut ui, "Done");

    ui.click("message-open-in-browser");

    assert_eq!(ui.opened_urls(), [browse(&key)]);
    assert_eq!(ui.message(), None);
    assert!(!ui.has("message-open-in-browser"));

    move_to(&mut ui, "Done");
    assert!(ui.has("message-open-in-browser"));
    fake.screen("Done", ScreenKind::Defaulted);
    ui.click(&row(&epics.bare));

    assert_eq!(ui.label("epic-pane"), epic_label(&epics.bare));
    assert_eq!(ui.message(), None);
    assert!(!ui.has("message-open-in-browser"));

    move_to(&mut ui, "Done");
    await_gone(&mut ui, &row_mark(&epics.bare));

    assert_eq!(ui.label("pane-status"), "Done");
    assert_eq!(ui.message(), None);
    assert!(!ui.has(&row(&epics.bare)));
    assert_eq!(ui.rig.requests_of(Call::RunTransition).len(), 1);
}

#[gpui::test]
fn a_refused_transition_puts_the_row_back_in_its_place(cx: &mut TestAppContext) {
    for target in ["In Progress", "Done"] {
        let (fake, epics) = edit_world();
        let key = epics.cascade.clone();
        let mut ui = editing(cx, &fake, &key);
        let rows = ui.epic_rows();
        let to_do = rows_in_group(&mut ui, "To Do");
        assert_eq!(to_do[2], key, "{target}");
        let shown = count(&mut ui);
        assert_eq!(shown, copy::epic_count(10, false), "{target}");
        fake.refuse_next(Call::RunTransition, 500);
        let held = fake.hold(Call::RunTransition);

        move_to(&mut ui, target);

        assert_eq!(ui.label("pane-status"), target, "{target}");
        assert!(ui.has("pane-saving"), "{target}");
        if target == "Done" {
            assert!(!ui.has(&row(&key)), "{target}");
            assert_eq!(count(&mut ui), copy::epic_count(9, false), "{target}");
        } else {
            assert_eq!(
                rows_in_group(&mut ui, target),
                std::slice::from_ref(&key),
                "{target}"
            );
            assert_epic_marked(&mut ui, &key);
        }

        held.release();
        await_gone(&mut ui, "pane-saving");

        assert_epic_unmarked(&mut ui, &key);
        assert_eq!(ui.label("pane-status"), "To Do", "{target}");
        assert_eq!(ui.epic_rows(), rows, "{target}");
        assert_eq!(rows_in_group(&mut ui, "To Do"), to_do, "{target}");
        assert_eq!(count(&mut ui), shown, "{target}");
        let text = ui.message().unwrap();
        assert!(
            text.contains(&key) && text.contains("HTTP 500"),
            "{target}: {text}"
        );
        assert_toast_clears_at_four_seconds(&mut ui, "epic-pane");
        ui.advance(Duration::from_secs(60));
        assert_eq!(ui.rig.requests_of(Call::RunTransition).len(), 1, "{target}");
    }
}

#[gpui::test]
fn a_move_into_done_leaves_the_list_and_a_move_back_returns_it(cx: &mut TestAppContext) {
    let fake = empty_world();
    let keys = scenarios::open_epics(&fake, "CASE", 2);
    let key = keys[0].clone();
    set_status(&fake, &keys[1], "In Progress");
    let mut ui = editing(cx, &fake, &key);
    assert_eq!(count(&mut ui), "2 epics");
    let held = fake.hold(Call::RunTransition);

    move_to(&mut ui, "Done");

    assert_eq!(ui.epic_rows(), [keys[1].clone()]);
    assert_eq!(count(&mut ui), "1 epic");
    assert_eq!(ui.label("epic-pane"), epic_label(&key));
    assert_eq!(ui.label("pane-status"), "Done");
    assert!(ui.has("pane-saving"));

    held.release();
    await_gone(&mut ui, "pane-saving");
    assert_eq!(ui.epic_rows(), [keys[1].clone()]);
    assert_eq!(ui.label("pane-status"), "Done");

    ui.click("epics-show-done");

    assert_eq!(rows_in_group(&mut ui, "Done"), std::slice::from_ref(&key));

    ui.click("epics-show-done");

    assert_eq!(ui.epic_rows(), [keys[1].clone()]);
    let held = fake.hold(Call::RunTransition);

    move_to(&mut ui, "In Progress");

    assert_eq!(
        rows_in_group(&mut ui, "In Progress"),
        [key.clone(), keys[1].clone()]
    );
    assert_eq!(count(&mut ui), "2 epics");

    held.release();
    await_gone(&mut ui, "pane-saving");
    assert_eq!(
        rows_in_group(&mut ui, "In Progress"),
        [key.clone(), keys[1].clone()]
    );
    assert_eq!(ui.epic_rows(), [keys[0].clone(), keys[1].clone()]);
    assert_eq!(count(&mut ui), "2 epics");
}

#[gpui::test]
fn the_assignee_picker_assigns_and_unassigns_the_epic(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let key = epics.full.clone();
    let mut ui = editing(cx, &fake, &key);

    ui.press("a");

    focus_is(&mut ui, LIST_SEARCH);
    assert_eq!(
        list_labels(&mut ui).first().map(String::as_str),
        Some(copy::UNASSIGNED)
    );
    ui.type_text("Ana");
    ui.advance(Duration::from_secs(1));
    assert!(
        ui.rig
            .requests_of(Call::AssignablePeople)
            .iter()
            .all(|request| request.target == key)
    );
    let held = fake.hold(Call::EditIssue);

    pick_manager(&mut ui);

    assert_saving(&mut ui, "assignee", &format!("Assignee: {MANAGER_NAME}"));
    assert_epic_marked(&mut ui, &key);
    assert_eq!(row_assignee(&mut ui, &key).1.as_deref(), Some(MANAGER_NAME));

    held.release();
    await_gone(&mut ui, &row_mark(&key));
    assert_epic_unmarked(&mut ui, &key);
    assert_settled(&mut ui, "assignee", &format!("Assignee: {MANAGER_NAME}"));

    ui.press("a");
    assert_eq!(
        list_labels(&mut ui).first().map(String::as_str),
        Some(copy::UNASSIGNED)
    );
    let held = fake.hold(Call::EditIssue);

    pick_row(&mut ui, copy::UNASSIGNED);

    assert_saving(&mut ui, "assignee", "Assignee: Unassigned");
    assert_epic_marked(&mut ui, &key);
    assert_eq!(row_assignee(&mut ui, &key).0, copy::UNASSIGNED);

    held.release();
    await_gone(&mut ui, &row_mark(&key));
    assert_epic_unmarked(&mut ui, &key);
    assert_settled(&mut ui, "assignee", "Assignee: Unassigned");
    assert_eq!(row_assignee(&mut ui, &key).0, copy::UNASSIGNED);
}

#[gpui::test]
fn the_priority_picker_lists_the_screens_values_and_the_row_shows_none(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let key = epics.full.clone();
    let offered = allowed_priorities(&fake, &key);
    let mut ui = editing(cx, &fake, &key);
    let sent = fake.requests().len();
    let row_before = row_text(&mut ui, &key);

    ui.press("p");

    focus_is(&mut ui, LIST_SEARCH);
    assert_eq!(list_labels(&mut ui), offered);
    assert_eq!(fake.requests().len(), sent);
    let held = fake.hold(Call::EditIssue);

    pick_row(&mut ui, "Highest");

    assert_saving(&mut ui, "priority", "Priority: Highest");
    assert_epic_marked(&mut ui, &key);
    assert_eq!(row_text(&mut ui, &key), row_before);
    none(ui.find(&format!("{}-priority", row(&key))));

    held.release();
    await_gone(&mut ui, &row_mark(&key));
    ui.click("epic-pane-close");
    ui.click(&row(&key));

    assert_settled(&mut ui, "priority", "Priority: Highest");
    assert_eq!(row_text(&mut ui, &key), row_before);
}

#[gpui::test]
fn a_field_off_the_screen_has_no_row_and_its_key_does_nothing(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let mut ui = editing(cx, &fake, &epics.lean);
    for field in ["priority", "assignee", "labels", "parent"] {
        none(ui.find(&format!("prop-{field}")));
    }
    assert_eq!(property_names(&mut ui), ["Status", "Due date"]);
    let sent = fake.requests().len();
    let focus = ui.focused_id();

    for key in ["p", "a", "l", "e"] {
        ui.press(key);

        assert!(!ui.has(LIST_SEARCH), "{key}");
        none(list_rows(&mut ui));
        assert_eq!(ui.focused_id(), focus, "{key}");
        assert_eq!(ui.label("epic-pane"), epic_label(&epics.lean), "{key}");
    }
    assert_eq!(fake.requests().len(), sent);
}

#[gpui::test]
fn the_column_lists_the_leads_then_the_filled_fields_in_screen_order(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let mut ui = editing(cx, &fake, &epics.valued);

    assert_eq!(
        property_names(&mut ui),
        [
            "Status",
            "Priority",
            "Assignee",
            "Labels",
            "Due date",
            "Story Points"
        ]
    );
    none(ids_starting(&mut ui, "paragraph-"));
}

#[gpui::test]
fn a_locked_value_shows_a_lock_and_opens_the_epic_in_the_browser(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let cause = screen_field(&fake, &epics.cascade, "Root cause");
    let sprint = screen_field(&fake, &epics.sprinted, "Sprint");
    let mut ui = editing(cx, &fake, &epics.cascade);
    let lock = format!("prop-{cause}-lock");
    let node = ui.node(&lock);
    assert_eq!(node.role, Role::Button);
    assert!(node.label.starts_with("Root cause: "), "{}", node.label);
    assert!(node.label.contains("locked"), "{}", node.label);
    none(ui.find(&value_button(&cause)));
    let sent = fake.requests().len();

    ui.click(&lock);

    assert_eq!(ui.opened_urls(), [browse(&epics.cascade)]);
    assert_eq!(fake.requests().len(), sent);
    assert!(!ui.has(LIST_SEARCH));

    ui.click(&row(&epics.sprinted));
    assert_eq!(ui.label("epic-pane"), epic_label(&epics.sprinted));
    let lock = format!("prop-{sprint}-lock");
    let node = ui.node(&lock);
    assert_eq!(node.role, Role::Button);
    assert!(node.label.starts_with("Sprint: "), "{}", node.label);
    assert!(node.label.contains("locked"), "{}", node.label);
    none(ui.find(&value_button(&sprint)));
    none(ui.find("prop-parent"));
    let sent = fake.requests().len();

    ui.tab_to(&lock);
    ui.activate("enter");

    assert_eq!(
        ui.opened_urls(),
        [browse(&epics.cascade), browse(&epics.sprinted)]
    );
    assert_eq!(fake.requests().len(), sent);
    assert!(!ui.has(LIST_SEARCH));
}

#[gpui::test]
fn the_empty_fields_line_counts_reveals_and_folds_the_other_empty_fields(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let reviewer = screen_field(&fake, &epics.full, "Reviewer");
    let mut ui = editing(cx, &fake, &epics.full);
    assert_eq!(ui.label(LINE), "2 empty fields");
    assert_eq!(ui.node(LINE).expanded, Some(false));
    let folded = property_names(&mut ui);
    none(ui.find("prop-duedate"));
    none(ui.find(&format!("prop-{reviewer}")));

    ui.click(LINE);

    assert_eq!(ui.label(LINE), copy::HIDE_EMPTY_FIELDS);
    assert_eq!(ui.node(LINE).expanded, Some(true));
    let names = property_names(&mut ui);
    assert_eq!(names[..folded.len()], folded[..]);
    assert_eq!(names[folded.len()..], ["Due date", "Reviewer"]);
    for field in ["duedate", reviewer.as_str()] {
        assert!(ui.node(&value_button(field)).handler.is_some(), "{field}");
    }

    ui.click(LINE);

    assert_eq!(ui.label(LINE), "2 empty fields");
    assert_eq!(property_names(&mut ui), folded);

    ui.click(&row(&epics.one_empty));
    assert_eq!(ui.label("epic-pane"), epic_label(&epics.one_empty));
    assert_eq!(ui.label(LINE), "1 empty field");

    ui.click(&row(&epics.valued));
    assert_eq!(ui.label("epic-pane"), epic_label(&epics.valued));
    assert!(ui.has("prop-duedate"));
    none(ui.find(LINE));
}

#[gpui::test]
fn the_key_hints_end_the_column_and_name_only_the_keys_that_act(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let mut ui = editing(cx, &fake, &epics.full);
    assert_node(
        &mut ui,
        "pane-key-hints",
        Role::Label,
        "Keys: S status, A assignee, P priority, L labels",
    );
    let hints = ui.bounds("pane-key-hints");
    for id in ["prop-status", "prop-labels", LINE] {
        let above = ui.bounds(id);
        assert!(above.bottom() <= hints.top(), "{id}");
        assert!(above.left() < hints.right(), "{id}");
    }
    let column = ui.bounds("pane-properties");
    assert!(hints.left() >= column.left() && hints.right() <= column.right());

    ui.click(&row(&epics.lean));

    assert_eq!(ui.label("epic-pane"), epic_label(&epics.lean));
    assert_eq!(ui.label("pane-key-hints"), "Keys: S status");
}

#[gpui::test]
fn the_marks_show_while_a_write_runs_and_clear_on_confirm_and_undo(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let key = epics.full.clone();
    let mut ui = editing(cx, &fake, &key);
    assert_epic_unmarked(&mut ui, &key);
    let held = fake.hold(Call::EditIssue);

    save_line(&mut ui, "duedate", "2027-02-01");

    assert_epic_marked(&mut ui, &key);
    held.release();
    await_gone(&mut ui, &row_mark(&key));
    assert_epic_unmarked(&mut ui, &key);
    assert_settled(&mut ui, "duedate", "Due date: Feb 1, 2027");

    fake.fail_next(Call::EditIssue, status_400(&[], &[("duedate", BAD_DATE)]));
    let held = fake.hold(Call::EditIssue);

    save_line(&mut ui, "duedate", "2027-03-01");

    assert_epic_marked(&mut ui, &key);
    held.release();
    await_gone(&mut ui, &row_mark(&key));
    assert_epic_unmarked(&mut ui, &key);
    assert_settled(&mut ui, "duedate", "Due date: Feb 1, 2027");
}

#[gpui::test]
fn refusal_toasts_name_the_epic_and_each_lasts_four_seconds(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let key = epics.full.clone();
    let mut ui = editing(cx, &fake, &key);
    reveal_empty_fields(&mut ui);
    let due = ui.label(&value_button("duedate"));
    let priority = ui.label(&value_button("priority"));
    let row_before = row_text(&mut ui, &key);
    fake.fail_next(Call::EditIssue, status_400(&[], &[("duedate", BAD_DATE)]));

    save_line(&mut ui, "duedate", "2027-02-01");

    assert_eq!(
        ui.message(),
        Some(format!(
            "{key} Due date not saved: Enter a valid date. (HTTP 400)"
        ))
    );
    assert_eq!(ui.node("message").role, Role::Alert);
    assert_eq!(ui.label(&value_button("duedate")), due);
    assert_eq!(row_text(&mut ui, &key), row_before);
    assert_epic_unmarked(&mut ui, &key);
    assert_toast_clears_at_four_seconds(&mut ui, "epic-pane");

    fake.fail_next(Call::EditIssue, JiraError::status(500, Vec::new()));
    open_property(&mut ui, "priority");
    pick_row(&mut ui, "Highest");

    assert_eq!(
        ui.message(),
        Some(format!("{key} Priority not saved: Jira answered 500."))
    );
    assert_eq!(ui.label(&value_button("priority")), priority);
    assert_eq!(row_text(&mut ui, &key), row_before);
    assert_epic_unmarked(&mut ui, &key);
    assert_toast_clears_at_four_seconds(&mut ui, "epic-pane");
}

#[gpui::test]
fn a_later_success_clears_the_refusal_still_on_screen(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let key = epics.full.clone();
    let mut ui = editing(cx, &fake, &key);
    fake.fail_next(Call::EditIssue, JiraError::status(500, Vec::new()));
    open_property(&mut ui, "priority");
    pick_row(&mut ui, "Highest");
    assert!(ui.has("message-dismiss"));
    let held = fake.hold(Call::EditIssue);

    open_property(&mut ui, "priority");
    pick_row(&mut ui, "Highest");

    assert!(ui.has("message-dismiss"));
    held.release();
    await_gone(&mut ui, &row_mark(&key));
    assert_eq!(ui.message(), None);
    assert_settled(&mut ui, "priority", "Priority: Highest");
}

fn refuse_a_title_and_leave<'c>(
    cx: &'c mut TestAppContext,
    fake: &FakeJira,
    epics: &EpicEditProject,
) -> Ui<'c> {
    let mut ui = editing(cx, fake, &epics.full);
    fake.fail_next(Call::EditIssue, JiraError::status(500, Vec::new()));
    let held = fake.hold(Call::EditIssue);
    save_title(&mut ui, "Never kept");
    ui.click(&row(&epics.plain));
    held.release();
    await_gone(&mut ui, &row_mark(&epics.full));
    ui
}

#[gpui::test]
fn a_later_success_removes_the_line_of_a_refusal_read_on_return(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let mut ui = refuse_a_title_and_leave(cx, &fake, &epics);
    ui.click(&row(&epics.full));
    ui.settle();
    support::some(ids_starting(&mut ui, "pane-save-failure"));

    open_property(&mut ui, "priority");
    pick_row(&mut ui, "Highest");
    await_gone(&mut ui, &row_mark(&epics.full));

    none(ids_starting(&mut ui, "pane-save-failure"));
}

#[gpui::test]
fn the_pane_and_the_row_show_the_value_jira_kept_and_updated_just_now(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let key = epics.plain.clone();
    let mut ui = editing(cx, &fake, &key);
    assert_ne!(ui.label("pane-updated"), "Updated just now");
    let read = fake.hold(Call::ReadSummary);
    save_title(&mut ui, "Intake revamp");
    assert_eq!(pane_title(&mut ui), "Intake revamp");
    edit_stored(
        &fake,
        &key,
        &json!({"fields": {"summary": "Intake revamp!"}}),
    );

    read.release();
    await_gone(&mut ui, &row_mark(&key));

    assert_eq!(pane_title(&mut ui), "Intake revamp!");
    assert_eq!(
        row_text(&mut ui, &key),
        shown_row(&key, "Intake revamp!", "To Do")
    );
    assert_eq!(ui.label("pane-updated"), "Updated just now");
    let line = ui.bounds("pane-updated");
    let column = ui.bounds("pane-properties");
    assert!(line.left() >= column.left() && line.right() <= column.right());
    assert!(ui.bounds("prop-status").bottom() <= line.top());
    assert!(line.bottom() <= ui.bounds("pane-key-hints").top());
}

fn narrow(cx: &mut TestAppContext) -> (FakeJira, EpicEditProject, Ui<'_>) {
    let (fake, epics) = edit_world();
    let mut ui = editing(cx, &fake, &epics.full);
    ui.resize(860., 800.);
    (fake, epics, ui)
}

#[gpui::test]
fn the_narrow_pane_keeps_three_controls_under_the_title(cx: &mut TestAppContext) {
    let (_, epics, mut ui) = narrow(cx);

    none(ui.find("properties"));
    none(ui.find("pane-key-hints"));
    none(ui.find("epics"));
    assert_eq!(ui.label("epic-pane"), epic_label(&epics.full));
    let inside: Vec<String> = ui
        .within("epic-controls")
        .into_iter()
        .map(|node| node.id)
        .collect();
    for id in ["status-options", "prop-assignee", "prop-priority"] {
        assert!(inside.iter().any(|found| found == id), "{id}: {inside:?}");
    }
    none(ui.find("prop-labels"));
    let title = ui.bounds("pane-title");
    let controls = ui.bounds("epic-controls");
    let description = ui.bounds(DESCRIPTION);
    assert!(title.bottom() <= controls.top());
    assert!(controls.bottom() <= description.top());
    let status = ui.bounds("prop-status");
    for id in ["prop-assignee", "prop-priority"] {
        let other = ui.bounds(id);
        assert_eq!(other.top(), status.top(), "{id} is on another line");
        assert!(other.left() > status.left(), "{id}");
    }
    assert!(ui.bounds("prop-assignee").left() < ui.bounds("prop-priority").left());
    ui.assert_unique_ids();

    ui.resize(861., 800.);
    assert!(ui.has("properties"));
    none(ui.find("epic-controls"));
}

#[gpui::test]
fn the_narrow_pane_opens_its_controls_by_key_and_ignores_l(cx: &mut TestAppContext) {
    let (fake, epics, mut ui) = narrow(cx);

    ui.press("s");
    focus_is(&mut ui, "status-options");

    for (key, field) in [("a", "assignee"), ("p", "priority")] {
        ui.press(key);

        focus_is(&mut ui, LIST_SEARCH);
        support::some(list_rows(&mut ui));
        assert!(
            ui.within("epic-controls")
                .iter()
                .any(|node| node.id == LIST_SEARCH),
            "{key}"
        );
        ui.press("escape");
        assert!(!ui.has(LIST_SEARCH), "{key}");
        focus_is(&mut ui, &value_button(field));
        assert_eq!(ui.label("epic-pane"), epic_label(&epics.full), "{key}");
    }
    let sent = fake.requests().len();
    let focus = ui.focused_id();

    ui.press("l");

    assert!(!ui.has(LIST_SEARCH));
    none(list_rows(&mut ui));
    assert_eq!(ui.focused_id(), focus);
    assert_eq!(fake.requests().len(), sent);
}

fn assert_inside_the_window(ui: &mut Ui<'_>, ids: &[&str], width: f32) {
    for id in ids {
        let bounds = ui.bounds(id);
        assert!(
            bounds.right() <= gpui::px(width),
            "{id} ends at {:?} in a window {width} wide",
            bounds.right()
        );
    }
}

#[gpui::test]
fn the_pane_beside_the_list_ends_inside_a_window_just_above_the_narrow_width(
    cx: &mut TestAppContext,
) {
    let (fake, epics) = edit_world();
    let mut ui = editing(cx, &fake, &epics.full);

    for width in [861., 940., 1040., 1041.] {
        ui.resize(width, 800.);

        assert_inside_the_window(
            &mut ui,
            &[
                "epic-pane",
                "pane-properties",
                "epic-pane-close",
                "prop-priority",
            ],
            width,
        );
        assert!(ui.bounds("prop-priority").bottom() <= gpui::px(800.));
        let (main, properties) = (ui.bounds("epic-pane-main"), ui.bounds("pane-properties"));
        let stacked = properties.top() >= main.bottom();
        let beside = properties.left() >= main.right();
        assert_eq!(
            (stacked, beside),
            (width < 1041., width >= 1041.),
            "{width}"
        );
    }
}

fn long_description(fake: &FakeJira, key: &str) {
    let lines: Vec<Value> = (1..=60)
        .map(|line| {
            json!({"type": "paragraph", "content": [{"type": "text", "text": format!("Line {line}")}]})
        })
        .collect();
    edit_stored(
        fake,
        key,
        &json!({"fields": {"description": {"type": "doc", "version": 1, "content": lines}}}),
    );
}

fn long_epic(cx: &mut TestAppContext) -> Ui<'_> {
    let (fake, epics) = edit_world();
    long_description(&fake, &epics.full);
    editing(cx, &fake, &epics.full)
}

fn scroll_main_to_the_end(ui: &mut Ui<'_>) {
    ui.tab_to("epic-pane-main");
    for _ in 0..12 {
        ui.press("pagedown");
    }
    ui.redraw();
}

#[gpui::test]
fn widening_a_scrolled_pane_never_moves_the_main_column_for_a_column_control(
    cx: &mut TestAppContext,
) {
    let mut ui = long_epic(cx);
    ui.resize(860., 500.);
    scroll_main_to_the_end(&mut ui);
    ui.resize(1280., 500.);
    ui.tab_to("prop-priority-value");
    let before = ui.bounds("pane-title").top();

    for _ in 0..2 {
        ui.press("tab");
        ui.redraw();

        assert_eq!(
            ui.bounds("pane-title").top(),
            before,
            "{:?}",
            ui.focused_id()
        );
    }
}

#[gpui::test]
fn crossing_the_narrow_width_keeps_the_focused_control(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let mut ui = editing(cx, &fake, &epics.full);

    for id in ["prop-priority-value", "prop-assignee-value"] {
        ui.resize(1280., 800.);
        ui.tab_to(id);

        for width in [860., 861.] {
            ui.resize(width, 800.);

            focus_is(&mut ui, id);
        }
    }
    ui.press("s");
    for width in [860., 861.] {
        ui.resize(width, 800.);

        focus_is(&mut ui, "status-options");
    }
    ui.tab_to("prop-labels-value");

    ui.resize(860., 800.);

    focus_is(&mut ui, "epic-pane");
}

#[gpui::test]
fn s_brings_the_status_picker_into_view(cx: &mut TestAppContext) {
    let mut ui = long_epic(cx);
    for width in [860., 1280.] {
        ui.resize(width, 500.);
        scroll_main_to_the_end(&mut ui);

        ui.press("s");
        ui.redraw();

        focus_is(&mut ui, "status-options");
        let main = ui.bounds("epic-pane-main");
        let picker = ui.bounds("status-options");
        assert!(
            picker.top() >= main.top() && picker.bottom() <= main.bottom(),
            "{width}: {picker:?} outside {main:?}"
        );
    }
}

#[gpui::test]
fn back_from_the_narrow_pane_shows_the_edited_epic_selected(cx: &mut TestAppContext) {
    let (_, epics, mut ui) = narrow(cx);
    let key = epics.full.clone();
    save_title(&mut ui, "Intake revamp");
    ui.press("a");
    pick_manager(&mut ui);
    move_to(&mut ui, "In Progress");
    await_gone(&mut ui, "pane-saving");

    ui.click("epic-pane-back");

    assert!(!ui.has("epic-pane"));
    assert_eq!(
        row_text(&mut ui, &key),
        shown_row(&key, "Intake revamp", "In Progress")
    );
    assert_eq!(row_assignee(&mut ui, &key).1.as_deref(), Some(MANAGER_NAME));
    assert_eq!(
        rows_in_group(&mut ui, "In Progress"),
        std::slice::from_ref(&key)
    );
    assert_eq!(ui.selected_epics(), [key]);
}

#[gpui::test]
fn a_late_refusal_leaves_the_epic_now_open_as_it_was(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let key = epics.full.clone();
    let mut ui = editing(cx, &fake, &key);
    fake.fail_next(Call::EditIssue, JiraError::status(500, Vec::new()));
    let held = fake.hold(Call::EditIssue);
    save_title(&mut ui, "Never kept");
    ui.click(&row(&epics.plain));
    assert_eq!(ui.label("epic-pane"), epic_label(&epics.plain));
    assert_eq!(pane_title(&mut ui), "Intake form v2");
    assert!(!ui.has("pane-title-saving"));
    assert!(!ui.has("pane-saving"));
    assert!(ui.has(&row_mark(&key)));
    let pane = |ui: &mut Ui<'_>| -> Vec<(String, String)> {
        ui.within("epic-pane")
            .into_iter()
            .map(|node| (node.id, node.label))
            .collect()
    };
    let before = pane(&mut ui);

    held.release();
    await_gone(&mut ui, &row_mark(&key));

    assert_eq!(pane(&mut ui), before);
    assert_eq!(ui.selected_epics(), std::slice::from_ref(&epics.plain));
    assert_eq!(
        row_text(&mut ui, &key),
        shown_row(&key, "Full screen epic", "To Do")
    );
    let toast = ui.message().unwrap();
    assert!(toast.starts_with(&format!("{key} ")), "{toast}");

    ui.click(&row(&key));

    assert_eq!(pane_title(&mut ui), "Full screen epic");
    assert_eq!(ui.label("pane-save-failure-0"), "Title not saved: HTTP 500");
    assert_eq!(ui.node("pane-save-failure-0").role, Role::Alert);
}

#[gpui::test]
fn a_late_refusal_leaves_the_issues_view_as_it_was_but_for_the_chip(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let key = epics.full.clone();
    let mut ui = editing(cx, &fake, &key);
    fake.fail_next(Call::EditIssue, JiraError::status(500, Vec::new()));
    let held = fake.hold(Call::EditIssue);
    save_title(&mut ui, "Never kept");
    ui.click(&row(&epics.plain));
    ui.click("project-CASE-issues");
    let chip = format!("issue-{}-epic", epics.child);
    assert_eq!(
        ui.node(&chip).tooltip,
        Some(copy::epic_chip_text(&key, "Never kept"))
    );
    let rows = ui.rows();
    let pane = ui.pane_key();

    held.release();
    ui.await_has("message-dismiss");
    ui.settle();

    assert_eq!((ui.rows(), ui.pane_key()), (rows, pane));
    assert!(!ui.has("epic-pane"));
    assert_eq!(
        ui.node(&chip).tooltip,
        Some(copy::epic_chip_text(&key, "Full screen epic"))
    );
    let toast = ui.message().unwrap();
    assert!(toast.starts_with(&format!("{key} ")), "{toast}");

    ui.show_epics("CASE");
    assert_eq!(
        row_text(&mut ui, &key),
        shown_row(&key, "Full screen epic", "To Do")
    );
    ui.click(&row(&key));

    assert_eq!(pane_title(&mut ui), "Full screen epic");
    assert_eq!(ui.label("pane-save-failure-0"), "Title not saved: HTTP 500");
}

fn assert_the_window_takes_keys(ui: &mut Ui<'_>, key: &str, other: &str, issues: [&str; 2]) {
    let mark = row_mark(key);
    ui.click(&row(key));
    ui.press("j");
    let moved = ui.selected_epics();
    assert_eq!(moved.len(), 1);
    assert_ne!(moved, [key.to_owned()]);
    ui.press("k");
    assert_eq!(ui.selected_epics(), [key.to_owned()]);
    ui.click(&row(other));
    assert_eq!(ui.label("epic-pane"), epic_label(other));
    assert!(ui.has(&mark));

    ui.click("project-CASE-issues");
    ui.filter_typing("claim");
    assert_eq!(ui.filter_value(), "claim");
    assert_eq!(ui.rows().len(), 2);
    ui.press("escape");
    ui.click(&format!("issue-{}", issues[0]));
    ui.press("j");
    let moved = ui.selected_rows();
    ui.press("k");
    assert_ne!(ui.selected_rows(), moved);
    ui.click(&format!("issue-{}", issues[1]));
    assert_eq!(ui.pane_key().as_deref(), Some(issues[1]));
    ui.filter_typing("");
    ui.press("ctrl-a backspace");
    ui.press("escape");

    ui.show_epics("CASE");
    assert!(ui.has(&mark), "the write is no longer held");
}

#[gpui::test]
fn the_window_keeps_drawing_while_a_field_write_is_held(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let issues = claims(&fake);
    let key = epics.full.clone();
    let mut ui = editing(cx, &fake, &key);
    let held = fake.hold(Call::EditIssue);
    save_title(&mut ui, "Intake revamp");

    assert_the_window_takes_keys(&mut ui, &key, &epics.valued, [&issues[0], &issues[1]]);

    held.release();
    await_gone(&mut ui, &row_mark(&key));
}

#[gpui::test]
fn the_window_keeps_drawing_while_a_transition_is_held(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let issues = claims(&fake);
    let key = epics.cascade.clone();
    let mut ui = editing(cx, &fake, &key);
    let held = fake.hold(Call::RunTransition);
    move_to(&mut ui, "In Progress");

    assert_the_window_takes_keys(&mut ui, &key, &epics.valued, [&issues[0], &issues[1]]);

    held.release();
    await_gone(&mut ui, &row_mark(&key));
}

fn claims(fake: &FakeJira) -> [String; 2] {
    ["Sort the claim queue", "Close the claim form"].map(|summary| {
        fake.with_world(|world| world.add_issue("CASE", "Task", summary, "To Do", "Medium"))
    })
}

#[gpui::test]
fn the_title_and_the_description_editor_work_by_keyboard_alone(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let key = epics.full.clone();
    let criteria = screen_field(&fake, &key, "Acceptance criteria");
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    ui.advance(Duration::from_secs(600));
    ui.tab_to(&row(&key));
    ui.activate("enter");
    ui.await_has("properties");
    assert_eq!(ui.label("epic-pane"), epic_label(&key));
    assert_named(&mut ui);

    ui.tab_to("epic-pane-open-in-browser");
    assert_node(
        &mut ui,
        "epic-pane-open-in-browser",
        Role::Button,
        strings::OPEN_IN_BROWSER,
    );
    ui.activate("space");
    assert_eq!(ui.opened_urls(), [browse(&key)]);

    ui.tab_to("pane-title");
    ui.activate("space");
    assert!(ui.title_focused());
    assert_node(
        &mut ui,
        "pane-title-field",
        Role::TextInput,
        strings::TITLE_FIELD,
    );
    assert_named(&mut ui);
    ui.press("escape");
    assert!(!ui.has("pane-title-field"));

    ui.tab_to(EDIT);
    assert_node(
        &mut ui,
        EDIT,
        Role::Button,
        &copy::add_label(copy::DESCRIPTION),
    );
    ui.activate("enter");
    assert!(ui.editor_focused());
    assert_named(&mut ui);
    assert_node(&mut ui, FIELD, Role::TextInput, copy::DESCRIPTION);
    assert_eq!(ui.node("description-editor-tabs").role, Role::TabList);
    for (id, label) in [(WRITE, copy::WRITE), (PREVIEW_TAB, copy::PREVIEW)] {
        assert_node(&mut ui, id, Role::Tab, label);
    }
    ui.tab_to(PREVIEW_TAB);
    ui.activate("enter");
    assert_node(&mut ui, PREVIEW, Role::Document, copy::PREVIEW);
    assert_named(&mut ui);
    ui.tab_to(WRITE);
    ui.activate("space");
    assert!(ui.has(FIELD));
    ui.tab_to(SAVE);
    assert_eq!(ui.node(SAVE).role, Role::Button);
    ui.tab_to(CANCEL);
    assert_node(&mut ui, CANCEL, Role::Button, strings::CANCEL);
    ui.activate("enter");
    assert!(!ui.has(FIELD));

    ui.tab_to(EDIT);
    ui.activate("space");
    ui.press("escape");
    assert!(!ui.has(FIELD));
    assert!(ui.has("epic-pane"));

    for (prefix, label) in [
        (
            format!("paragraph-{criteria}"),
            copy::edit_label("Acceptance criteria"),
        ),
        (
            "paragraph-environment".to_owned(),
            copy::add_label("Environment"),
        ),
    ] {
        let button = format!("{prefix}-edit");
        ui.tab_to(&button);
        assert_node(&mut ui, &button, Role::Button, &label);
        ui.activate("enter");
        assert!(ui.has(&format!("{prefix}-editor-field")), "{prefix}");
        assert_named(&mut ui);
        ui.press("escape");
        assert!(!ui.has(&format!("{prefix}-editor-field")), "{prefix}");
    }
    assert_eq!(ui.writes(), 0);
}

#[gpui::test]
fn the_pickers_and_the_column_work_by_keyboard_alone(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let key = epics.full.clone();
    fake.with_world(|world| {
        world.issue_mut(&epics.child).unwrap().labels =
            vec!["intake".to_owned(), "triage".to_owned()];
    });
    let mut ui = editing(cx, &fake, &key);

    for field in ["priority", "assignee", "labels"] {
        let button = value_button(field);
        ui.tab_to(&button);
        assert_eq!(ui.node(&button).role, Role::ComboBox, "{field}");
        ui.activate("enter");
        focus_is(&mut ui, LIST_SEARCH);
        assert_named(&mut ui);
        support::some(list_rows(&mut ui));
        let first = support::highlighted_row(&mut ui);
        ui.press("down");
        assert_ne!(support::highlighted_row(&mut ui), first, "{field}");
        ui.press("up");
        assert_eq!(support::highlighted_row(&mut ui), first, "{field}");
        ui.press("escape");
        assert!(!ui.has(LIST_SEARCH), "{field}");
        focus_is(&mut ui, &button);
    }
    assert_eq!(ui.writes(), 0);

    ui.tab_to(LINE);
    assert_eq!(ui.node(LINE).role, Role::Button);
    ui.activate("space");
    assert_eq!(ui.node(LINE).expanded, Some(true));
    assert_named(&mut ui);
    ui.tab_to(&value_button("duedate"));
    ui.activate("enter");
    assert_node(&mut ui, &line_input("duedate"), Role::TextInput, "Due date");
    assert_named(&mut ui);
    retype_line(&mut ui, "2027-02-01");
    ui.press("escape");
    assert!(!ui.has(&line_input("duedate")));
    assert_eq!(ui.writes(), 0);

    assert_node(
        &mut ui,
        "pane-key-hints",
        Role::Label,
        "Keys: S status, A assignee, P priority, L labels",
    );
    assert_eq!(ui.node("pane-updated").role, Role::Label);
    assert!(ui.label("pane-updated").starts_with("Updated "));

    ui.tab_to(&value_button("priority"));
    ui.activate("space");
    let held = fake.hold(Call::EditIssue);
    ui.press("down");
    ui.press("enter");
    assert_eq!(ui.writes(), 1);
    assert_epic_marked(&mut ui, &key);
    assert_named(&mut ui);
    held.release();
    await_gone(&mut ui, &row_mark(&key));

    ui.press("s");
    focus_is(&mut ui, "status-options");
    let option = ui.options().remove(0);
    assert_eq!(option.role, Role::ListBoxOption);
    ui.press("tab");
    focus_is(&mut ui, &option.id);
    ui.activate("space");
    await_gone(&mut ui, "pane-saving");
    assert_eq!(ui.label("pane-status"), option.label);

    ui.tab_to("epic-pane-close");
    ui.activate("enter");
    assert!(!ui.has("epic-pane"));
}

#[gpui::test]
fn a_refusal_and_finish_in_the_browser_are_stated_and_reached_by_keyboard(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let key = epics.plain.clone();
    fake.screen("Done", ScreenKind::RequiredPair);
    let mut ui = editing(cx, &fake, &key);
    fake.refuse_next(Call::EditIssue, 500);
    save_title(&mut ui, "Intake revamp");
    assert_eq!(ui.node("message").role, Role::Alert);
    assert!(ui.label("message").contains("not saved"));
    assert_named(&mut ui);
    ui.tab_to("message-dismiss");
    ui.activate("enter");
    assert_eq!(ui.message(), None);

    move_to(&mut ui, "Done");
    assert_named(&mut ui);
    ui.tab_to("message-open-in-browser");
    assert_node(
        &mut ui,
        "message-open-in-browser",
        Role::Button,
        "Finish in the browser",
    );
    ui.activate("enter");

    assert_eq!(ui.opened_urls(), [browse(&key)]);
    assert_eq!(ui.message(), None);
}

#[gpui::test]
fn no_refusal_on_screen_holds_the_token(cx: &mut TestAppContext) {
    let (fake, epics) = edit_world();
    let key = epics.plain.clone();
    let echo = || JiraError::status(400, vec![format!("bad token {TOKEN}")]);
    let mut ui = editing(cx, &fake, &key);

    fake.fail_next(Call::EditIssue, echo());
    save_title(&mut ui, "Intake revamp");
    assert!(ui.label("message").contains("bad token"));
    assert_no_token(&mut ui);
    ui.click("message-dismiss");

    fake.fail_next(Call::RunTransition, echo());
    move_to(&mut ui, "In Progress");
    ui.await_has("message-dismiss");
    assert!(ui.label("message").contains("bad token"));
    assert_no_token(&mut ui);
    ui.click("message-dismiss");

    fake.fail_next(Call::EditIssue, echo());
    let held = fake.hold(Call::EditIssue);
    save_title(&mut ui, "Intake revamp");
    ui.click(&row(&epics.bare));
    held.release();
    ui.await_has("message-dismiss");
    assert_no_token(&mut ui);
    ui.click(&row(&key));

    assert!(ui.label("pane-save-failure-0").contains("bad token"));
    assert_no_token(&mut ui);
}
