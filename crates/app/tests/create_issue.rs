#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{Role, TestAppContext};
use gpui_component::theme::{Theme, ThemeMode};
use j4m_app::strings;
use j4m_core::copy;
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;
use jira_api::world::{MANAGER_ID, MANAGER_NAME};
use support::{Ui, choose, create_by_keyboard, creates, retry_by_keyboard, screen_reads, type_id};

mod support;

const THEMES: [ThemeMode; 2] = [ThemeMode::Light, ThemeMode::Dark];

fn ready_on_task(ui: &mut Ui<'_>) {
    ui.press("c");
    ui.await_has("create-submit");
    choose(ui, "Task");
    assert_eq!(ui.label("create-line"), "CASE · Task");
}

fn theme(ui: &mut Ui<'_>, mode: ThemeMode) {
    ui.cx.update(|_, app| Theme::change(mode, None, app));
    ui.settle();
}

#[gpui::test]
fn c_opens_one_dialog_naming_the_project_and_reads_its_screens(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    assert!(!ui.has("create-dialog"));
    let before = (
        ui.rig.requests_of(Call::CreatableTypes).len(),
        ui.rig.requests_of(Call::Boards).len(),
        ui.rig.requests_of(Call::ProjectStatuses).len(),
    );
    ui.press("c");
    assert!(ui.has("create-dialog"));
    assert_eq!(ui.node("create-dialog").role, Role::Dialog);
    assert!(ui.label("create-dialog").contains("Case Platform"));
    assert_eq!(ui.node("create-title").role, Role::Heading);
    let after = (
        ui.rig.requests_of(Call::CreatableTypes).len(),
        ui.rig.requests_of(Call::Boards).len(),
        ui.rig.requests_of(Call::ProjectStatuses).len(),
    );
    assert_eq!(after.0, before.0 + 1);
    assert_eq!(after.1, before.1 + 1);
    assert_eq!(after.2, before.2 + 1);
    assert_eq!(creates(&ui), 0);
    ui.press("c");
    assert_eq!(ui.rig.requests_of(Call::CreatableTypes).len(), after.0);
    assert_eq!(ui.create_summary_value(), "c");
}

#[gpui::test]
fn the_toolbar_button_opens_the_dialog(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ui.click("issues-new-issue");
    assert!(ui.has("create-dialog"));
    assert_eq!(ui.node("issues-new-issue").label, copy::NEW_ISSUE);
}

#[gpui::test]
fn the_empty_state_button_opens_the_dialog(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenario::with_project_without_open_issues(&fake);
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert!(!ui.node("issues-new").disabled);
    ui.click("issues-new");
    assert!(ui.has("create-dialog"));
}

#[gpui::test]
fn c_typed_in_summary_stays_a_letter(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ui.press("c");
    ui.await_has("create-submit");
    assert!(ui.create_summary_focused());
    ui.type_text("cat");
    assert_eq!(ui.create_summary_value(), "cat");
}

#[gpui::test]
fn loading_keeps_focus_and_text_and_holds_create(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::CreatableTypes);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.press("c");
    assert!(ui.has("create-loading"));
    assert!(ui.create_summary_focused());
    ui.type_text("Fix login");
    ui.press("ctrl-enter");
    assert_eq!(ui.create_summary_value(), "Fix login");
    assert!(ui.create_summary_focused());
    assert!(ui.node("create-submit").disabled);
    assert_eq!(creates(&ui), 0);
    held.release();
    ui.settle();
    assert!(!ui.has("create-loading"));
    assert!(!ui.node("create-submit").disabled);
    assert_eq!(ui.create_summary_value(), "Fix login");
}

#[gpui::test]
fn try_again_by_keyboard_keeps_focus_in_the_issues_dialog(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    fake.refuse_next(Call::CreatableTypes, 500);
    ui.press("c");

    retry_by_keyboard(&mut ui);

    assert_eq!(ui.focused_id().as_deref(), Some("create-summary"));
}

#[gpui::test]
fn a_failed_types_read_shows_the_error_with_try_again(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    fake.refuse_next(Call::CreatableTypes, 500);
    ui.press("c");
    assert_eq!(ui.node("create-load-error").role, Role::Alert);
    assert!(ui.node("create-submit").disabled);
    ui.click("create-retry");
    assert!(!ui.has("create-load-error"));
    assert!(!ui.node("create-submit").disabled);
}

#[gpui::test]
fn a_project_with_no_standard_type_shows_only_the_none_text_and_cancel(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.offer_only("CASE", &["Epic"]);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.press("c");
    assert_eq!(ui.node("create-none").role, Role::Status);
    for id in [
        "create-summary",
        "create-description",
        "create-line",
        "create-landing",
        "create-submit",
    ] {
        assert!(!ui.has(id), "{id} should be hidden");
    }
    ui.press("ctrl-enter");
    assert_eq!(creates(&ui), 0);
    ui.click("create-cancel");
    assert!(!ui.has("create-dialog"));
}

#[gpui::test]
fn escape_and_cancel_close_and_the_next_open_starts_empty(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ready_on_task(&mut ui);
    ui.type_text("Draft");
    ui.focus_create_description();
    ui.type_text("Notes");
    assert_eq!(ui.create_description_value(), "Notes");
    ui.press("escape");
    assert!(!ui.has("create-dialog"));
    assert_eq!(creates(&ui), 0);
    ui.press("c");
    ui.await_has("create-submit");
    assert_eq!(ui.create_summary_value(), "");
    assert_eq!(ui.create_description_value(), "");
    assert_eq!(ui.label("create-line"), "CASE · Bug");
    assert!(ui.create_summary_focused());
    ui.type_text("Again");
    ui.click("create-cancel");
    assert!(!ui.has("create-dialog"));
    ui.press("c");
    assert_eq!(ui.create_summary_value(), "");
}

#[gpui::test]
fn a_ready_task_dialog_shows_description_and_landing(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ready_on_task(&mut ui);
    assert!(ui.has("create-description"));
    assert_eq!(ui.node("create-description").role, Role::TextInput);
    assert_eq!(
        ui.label("create-landing"),
        "Created in CASE. It lands in the backlog."
    );
}

#[gpui::test]
fn a_blank_summary_marks_the_field_and_sends_nothing(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ready_on_task(&mut ui);
    ui.type_text("   ");
    ui.click("create-submit");
    assert_eq!(creates(&ui), 0);
    assert!(ui.node("create-summary").invalid);
    assert_eq!(ui.node("create-mark").role, Role::Alert);
    ui.type_text("a");
    assert!(!ui.has("create-mark"));
}

#[gpui::test]
fn ctrl_enter_creates_one_issue_and_the_toast_opens_it(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ready_on_task(&mut ui);
    ui.type_text("Write the checklist");
    ui.focus_create_description();
    ui.type_text("Ship");
    ui.press("ctrl-enter");
    assert!(!ui.has("create-dialog"));
    assert_eq!(creates(&ui), 1);
    let toast = ui.message().unwrap();
    assert!(toast.starts_with("Created CASE-"));
    assert!(ui.has("message-open"));
    assert!(!ui.has("message-dismiss"));
    assert_eq!(ui.node("message-open").label, strings::OPEN);
    ui.click("message-open");
    assert!(ui.message().is_none());
    let key = ui.pane_key().unwrap();
    assert!(toast.contains(&key));
    assert_eq!(ui.label("pane-title"), "Write the checklist");
    assert_eq!(ui.rig.requests_of(Call::SearchOpen).len(), 1);
}

#[gpui::test]
fn the_toast_clears_after_four_seconds_and_a_second_create_restarts_it(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ready_on_task(&mut ui);
    ui.type_text("First");
    ui.press("ctrl-enter");
    let first = ui.message().unwrap();
    ui.advance(Duration::from_secs(3));
    assert_eq!(ui.message().as_deref(), Some(first.as_str()));
    ready_on_task(&mut ui);
    ui.type_text("Second");
    ui.press("ctrl-enter");
    let second = ui.message().unwrap();
    assert_ne!(first, second);
    ui.advance(Duration::from_secs(3));
    assert_eq!(ui.message().as_deref(), Some(second.as_str()));
    ui.advance(Duration::from_secs(2));
    assert!(ui.message().is_none());
}

#[gpui::test]
fn in_flight_the_busy_mark_holds_and_a_second_press_sends_nothing(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::CreateIssue);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ready_on_task(&mut ui);
    ui.type_text("Held");
    ui.click("create-submit");
    assert!(ui.node("create-submit").pending);
    assert!(ui.node("create-cancel").disabled);
    ui.press("ctrl-enter");
    ui.press("escape");
    assert!(ui.has("create-dialog"));
    assert_eq!(creates(&ui), 1);
    held.release();
    ui.settle();
    assert!(!ui.has("create-dialog"));
    assert_eq!(creates(&ui), 1);
}

#[gpui::test]
fn a_refused_create_keeps_the_dialog_and_the_text(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::CreateIssue, 400);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ready_on_task(&mut ui);
    ui.type_text("Refused");
    ui.press("ctrl-enter");
    assert!(ui.has("create-dialog"));
    assert_eq!(ui.node("create-error").role, Role::Alert);
    assert_eq!(ui.create_summary_value(), "Refused");
    assert!(!ui.node("create-submit").pending);
}

#[gpui::test]
fn five_second_holds_keep_the_window_live(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let types = fake.hold(Call::CreatableTypes);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.press("c");
    ui.advance(Duration::from_secs(5));
    ui.type_text("abc");
    ui.press("tab");
    assert!(!ui.create_summary_focused());
    assert_eq!(ui.create_summary_value(), "abc");
    types.release();
    ui.settle();
    assert_eq!(ui.create_summary_value(), "abc");
    ui.press("tab");
    assert!(ui.focused_id().is_some());
    ui.focus_create_description();
    ui.press("tab");
    assert_eq!(ui.create_description_value(), "");
    assert_eq!(
        ui.focused_id().as_deref(),
        Some("create-field-reporter-picker")
    );
}

#[gpui::test]
fn every_control_has_a_role_a_label_and_a_unique_id_in_both_themes(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ready_on_task(&mut ui);
    for mode in THEMES {
        theme(&mut ui, mode);
        ui.assert_unique_ids();
        for node in ui.within("create") {
            assert!(!node.label.is_empty(), "{} has no label", node.id);
        }
        for id in [
            "create-dialog",
            "create-types",
            "create-summary",
            "create-description",
            "create-line",
            "create-landing",
            "create-cancel",
            "create-submit",
        ] {
            assert!(ui.has(id), "{id} is missing");
        }
    }
}

#[gpui::test]
fn a_screen_reader_hears_which_type_is_chosen(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ui.press("c");
    ui.await_has("create-submit");
    let types = |ui: &mut Ui| {
        ui.nodes()
            .into_iter()
            .filter(|node| node.id.starts_with("create-type-"))
            .collect::<Vec<_>>()
    };
    let task = types(&mut ui)
        .into_iter()
        .find(|node| node.label == "Task")
        .unwrap()
        .id;
    ui.click(&task);
    for node in types(&mut ui) {
        assert_eq!(node.toggled, Some(node.id == task), "{}", node.label);
    }
}

#[gpui::test]
fn the_dialog_works_by_keyboard_alone(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ui.press("c");
    ui.await_has("create-submit");
    ui.type_text("Keyboard only");
    let task = ui
        .nodes()
        .into_iter()
        .find(|node| node.id.starts_with("create-type-") && node.label == "Task")
        .unwrap()
        .id;
    ui.tab_to(&task);
    ui.activate("enter");
    assert_eq!(ui.label("create-line"), "CASE · Task");
    ui.press("ctrl-enter");
    assert!(!ui.has("create-dialog"));
    assert_eq!(creates(&ui), 1);
}

#[gpui::test]
fn the_pane_draws_the_bold_the_description_carried(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ready_on_task(&mut ui);
    ui.type_text("Marks");
    ui.focus_create_description();
    ui.type_text("# Plan");
    ui.press("ctrl-enter");
    ui.click("message-open");
    assert!(ui.has("description"));
    assert_eq!(ui.label("description-block-0"), "Plan");
}

#[gpui::test]
fn the_pane_shows_bold_words_without_their_markers(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ready_on_task(&mut ui);
    ui.type_text("Bold");
    ui.focus_create_description();
    ui.type_text("Ship **now**");
    ui.press("ctrl-enter");
    ui.click("message-open");
    assert_eq!(ui.label("description-block-0"), "Ship now");
}

#[gpui::test]
fn escape_closes_the_dialog_in_the_none_state(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.offer_only("CASE", &["Epic"]);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.press("c");
    assert!(ui.has("create-none"));
    ui.press("escape");
    assert!(!ui.has("create-dialog"));
}

#[gpui::test]
fn tab_and_shift_tab_stay_inside_the_dialog(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ui.press("c");
    ui.await_has("create-submit");
    for key in ["tab", "shift-tab"] {
        let mut wrapped = false;
        for _ in 0..40 {
            ui.press(key);
            if let Some(id) = ui.focused_id() {
                assert!(id.starts_with("create-"), "{key} reached {id}");
                wrapped |= id.starts_with("create-type-");
            }
        }
        assert!(wrapped, "{key} never wrapped to the type choice");
    }
}

fn field_ids(ui: &mut Ui<'_>) -> Vec<String> {
    ui.nodes()
        .into_iter()
        .filter(|node| node.id.starts_with("create-field-"))
        .map(|node| node.id)
        .collect()
}

#[gpui::test]
fn the_first_types_screen_draws_with_its_header_and_required_marks(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ui.press("c");
    ui.await_has("create-fields");

    assert_eq!(ui.label("create-line"), "CASE · Bug");
    assert_eq!(
        ui.label("create-fields-header"),
        "Fields on the CASE create screen for a Bug · * required"
    );
    assert_eq!(ui.node("create-fields").role, Role::List);
    let ids = field_ids(&mut ui);
    assert_eq!(
        ids.first().map(String::as_str),
        Some("create-field-reporter")
    );
    assert!(ids.contains(&"create-field-customfield_10005".to_owned()));
    assert!(ids.contains(&"create-field-priority".to_owned()));
    for owned in ["summary", "description", "issuetype", "project"] {
        assert!(
            !ui.has(&format!("create-field-{owned}")),
            "{owned} is listed"
        );
    }
    assert_eq!(
        ui.label("create-field-customfield_10005"),
        "Severity, required"
    );
    assert_eq!(ui.label("create-field-reporter"), "Reporter");
    assert_eq!(ui.node("create-field-reporter").role, Role::ListItem);
    assert_eq!(ui.label("create-field-priority"), "Priority");
    assert_eq!(ui.node("create-field-priority").role, Role::ListItem);
}

#[gpui::test]
fn a_reporter_default_reads_set_by_jira_never_blocks_create_and_jira_stores_its_default(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ready_on_task(&mut ui);
    ui.await_has("create-fields");
    ui.settle();
    for mode in THEMES {
        theme(&mut ui, mode);
        assert_eq!(
            ui.label("create-field-reporter-picker"),
            copy::field_value_label("Reporter", copy::SET_BY_JIRA)
        );
        assert_eq!(ui.node("create-field-reporter-picker").role, Role::ComboBox);
    }
    assert_eq!(ui.label("create-field-reporter"), "Reporter");
    assert_eq!(
        ui.label("create-fields-header"),
        "Fields on the CASE create screen for a Task"
    );
    assert!(!ui.node("create-submit").disabled);
    ui.type_text("Only a summary");
    let stored = create_by_keyboard(&mut ui, &fake);
    assert_eq!(stored["fields"]["reporter"]["accountId"], MANAGER_ID);
    assert_eq!(stored["fields"]["reporter"]["displayName"], MANAGER_NAME);
}

#[gpui::test]
fn choosing_another_type_shows_that_types_own_list(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ui.press("c");
    ui.await_has("create-fields");
    let bug = field_ids(&mut ui);

    choose(&mut ui, "Task");
    ui.await_has("create-fields");

    assert_eq!(ui.label("create-line"), "CASE · Task");
    assert_eq!(
        ui.label("create-fields-header"),
        "Fields on the CASE create screen for a Task"
    );
    let task = field_ids(&mut ui);
    assert_ne!(bug, task);
    assert!(!ui.has("create-field-customfield_10005"));
    assert!(ui.has("create-field-duedate"));
}

#[gpui::test]
fn a_switch_keeps_summary_and_description_and_reads_again_on_each_choice(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ui.press("c");
    ui.await_has("create-fields");
    ui.type_text("Fix login");
    ui.focus_create_description();
    ui.type_text("Steps");
    let first = screen_reads(&ui);

    choose(&mut ui, "Task");
    choose(&mut ui, "Bug");
    choose(&mut ui, "Bug");

    assert_eq!(screen_reads(&ui), first + 2);
    assert_eq!(ui.create_summary_value(), "Fix login");
    assert_eq!(ui.create_description_value(), "Steps");
    assert_eq!(creates(&ui), 0);
}

#[gpui::test]
fn a_held_read_replaces_the_list_with_the_loading_state_and_keeps_create_unavailable(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.press("c");
    ui.await_has("create-fields");
    let held = fake.hold(Call::CreateFields);

    choose(&mut ui, "Story");

    assert_eq!(ui.label("create-line"), "CASE · Story");
    assert!(ui.has("create-loading"));
    assert!(!ui.has("create-fields"));
    assert!(ui.node("create-submit").disabled);
    ui.type_text("Typed while loading");
    assert_eq!(ui.create_summary_value(), "Typed while loading");
    held.release();
    ui.settle();
    assert!(!ui.has("create-loading"));
    assert!(ui.has("create-fields"));
    assert!(!ui.node("create-submit").disabled);
}

#[gpui::test]
fn a_failed_read_shows_the_error_and_try_again_reads_the_same_type(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.press("c");
    ui.await_has("create-fields");
    fake.fail_next(Call::CreateFields, jira_api::JiraError::Unreachable);

    choose(&mut ui, "Story");
    ui.settle();

    assert!(ui.has("create-load-error"));
    assert!(!ui.has("create-fields"));
    assert!(ui.node("create-submit").disabled);
    let before = screen_reads(&ui);
    ui.click("create-retry");
    ui.settle();
    assert_eq!(screen_reads(&ui), before + 1);
    assert!(!ui.has("create-load-error"));
    assert_eq!(ui.label("create-line"), "CASE · Story");
    assert!(ui.has("create-fields"));
}

#[gpui::test]
fn arrow_keys_on_the_type_choice_choose_at_once_wrap_and_keep_focus(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ui.press("c");
    ui.await_has("create-fields");
    let bug = type_id(&mut ui, "Bug");
    let story = type_id(&mut ui, "Story");
    let task = type_id(&mut ui, "Task");
    ui.tab_to(&bug);
    let start = screen_reads(&ui);

    ui.press("right");
    assert_eq!(ui.label("create-line"), "CASE · Story");
    assert_eq!(ui.focused_id().as_deref(), Some(story.as_str()));
    ui.press("down");
    assert_eq!(ui.label("create-line"), "CASE · Task");
    assert_eq!(ui.focused_id().as_deref(), Some(task.as_str()));
    ui.press("right");
    assert_eq!(ui.label("create-line"), "CASE · Bug");
    assert_eq!(ui.focused_id().as_deref(), Some(bug.as_str()));
    ui.press("left");
    assert_eq!(ui.label("create-line"), "CASE · Task");
    ui.press("up");
    assert_eq!(ui.label("create-line"), "CASE · Story");
    ui.settle();

    assert_eq!(screen_reads(&ui), start + 5);
    assert_eq!(ui.focused_id().as_deref(), Some(story.as_str()));
    assert!(ui.has("create-fields"));
}

#[gpui::test]
fn arrow_keys_in_summary_choose_nothing(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ui.press("c");
    ui.await_has("create-fields");
    let before = screen_reads(&ui);

    ui.press("right");
    ui.press("down");

    assert_eq!(ui.label("create-line"), "CASE · Bug");
    assert_eq!(screen_reads(&ui), before);
}

#[gpui::test]
fn a_choice_while_a_create_is_in_flight_does_nothing(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::CreateIssue);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ready_on_task(&mut ui);
    ui.await_has("create-fields");
    ui.type_text("Held");
    let task = type_id(&mut ui, "Task");
    ui.click("create-submit");
    let before = screen_reads(&ui);
    assert!(ui.node(&task).disabled);

    let story = type_id(&mut ui, "Story");
    assert!(!ui.click_without_settling(&story));

    assert_eq!(ui.label("create-line"), "CASE · Task");
    assert_eq!(screen_reads(&ui), before);
    held.release();
    ui.settle();
}

#[gpui::test]
fn a_five_second_fields_read_keeps_the_window_live(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.press("c");
    ui.await_has("create-fields");
    let held = fake.hold(Call::CreateFields);
    choose(&mut ui, "Story");

    ui.advance(Duration::from_secs(5));
    ui.type_text("abc");
    ui.press("tab");

    assert_eq!(ui.create_summary_value(), "abc");
    assert!(!ui.create_summary_focused());
    assert!(ui.has("create-loading"));
    held.release();
    ui.settle();
    assert_eq!(ui.create_summary_value(), "abc");
}

#[gpui::test]
fn the_rows_have_roles_labels_and_unique_ids_in_both_themes(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ui.press("c");
    ui.await_has("create-fields");
    for mode in THEMES {
        theme(&mut ui, mode);
        ui.assert_unique_ids();
        let nodes = ui.nodes();
        let rows = nodes.iter().filter(|n| {
            n.id.strip_prefix("create-field-")
                .is_some_and(|rest| !rest.contains('-'))
        });
        let radios = nodes.iter().filter(|n| n.id.starts_with("create-type-"));
        let mut seen = 0;
        for node in rows {
            seen += 1;
            assert!(!node.label.is_empty(), "{} has no label", node.id);
            assert_eq!(node.role, Role::ListItem);
        }
        assert!(seen > 0);
        for node in radios {
            assert_eq!(node.role, Role::RadioButton);
            assert_ne!(node.label, "");
        }
    }
}
