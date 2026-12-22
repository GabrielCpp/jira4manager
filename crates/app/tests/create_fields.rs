#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{Role, TestAppContext};
use j4m_core::copy;
use jira_api::local_jira::{Call, FakeJira};
use support::{
    THEMES, Ui, choose, create_by_keyboard, created_key, creates, field_id, field_input, open_as,
    picker, theme,
};

mod support;

fn open_by_click(ui: &mut Ui<'_>, name: &str) -> String {
    let id = picker(ui, name);
    ui.click(&id);
    assert!(
        ui.has("create-list-search"),
        "the list for {name} is closed"
    );
    id
}

fn option_labels(ui: &mut Ui<'_>) -> Vec<String> {
    ui.option_nodes()
        .into_iter()
        .map(|node| node.label)
        .collect()
}

fn tab_to(ui: &mut Ui<'_>, id: &str) {
    for _ in 0..40 {
        if ui.focused_id().as_deref() == Some(id) {
            return;
        }
        ui.press("tab");
    }
    panic!("{id} is not reachable by Tab");
}

#[gpui::test]
fn a_story_draws_a_control_per_kind_and_a_picker_for_each_person_and_reference_row(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Story");
    let priority = picker(&mut ui, "Priority");
    assert_eq!(ui.node(&priority).role, Role::ComboBox);
    assert_eq!(ui.label(&priority), "Priority: Medium");
    for name in ["Story Points", "Due date", "Acceptance criteria"] {
        let id = field_input(&mut ui, name);
        assert_eq!(ui.node(&id).role, Role::TextInput, "{name}");
        assert_eq!(ui.label(&id), name);
    }
    for (name, shown) in [
        ("Assignee", copy::UNASSIGNED),
        ("Reviewer", copy::NONE),
        ("Parent", copy::NO_EPIC),
        ("Sprint", copy::BACKLOG),
    ] {
        let id = picker(&mut ui, name);
        assert_eq!(ui.node(&id).role, Role::ComboBox, "{name}");
        assert_eq!(
            ui.label(&id),
            copy::field_value_label(name, shown),
            "{name}"
        );
    }
    let team = field_id(&mut ui, "Team");
    let locked: Vec<String> = ui
        .nodes()
        .iter()
        .filter(|node| node.label == copy::SET_IN_BROWSER)
        .map(|node| node.id.clone())
        .collect();
    assert_eq!(locked, [format!("create-field-{team}-lock")]);
    ui.assert_unique_ids();
}

#[gpui::test]
fn a_field_of_no_supported_kind_shows_the_lock_and_nothing_else(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ui.press("c");
    ui.await_has("create-fields");
    let root = field_id(&mut ui, "Root cause");
    let lock = ui.node(&format!("create-field-{root}-lock"));
    assert_eq!(lock.label, copy::SET_IN_BROWSER);
    assert!(lock.handler.is_none());
    assert!(!ui.has(&format!("create-field-{root}-picker")));
    assert!(!ui.has(&format!("create-field-{root}-input")));
    let severity = field_id(&mut ui, "Severity");
    assert!(!ui.has(&format!("create-field-{severity}-lock")));
    assert_eq!(
        ui.nodes()
            .iter()
            .filter(|node| node.label == copy::SET_IN_BROWSER)
            .count(),
        2
    );
    let team = field_id(&mut ui, "Team");
    assert!(ui.has(&format!("create-field-{team}-lock")));
}

#[gpui::test]
fn a_list_opens_by_click_enter_space_or_down_and_chooses_by_keyboard(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Story");
    let id = picker(&mut ui, "Priority");
    for opener in ["click", "enter", "space", "down"] {
        match opener {
            "click" => ui.click(&id),
            "enter" | "space" => {
                ui.focus_node(&id);
                ui.activate(if opener == "enter" { "enter" } else { "space" });
            }
            _ => {
                ui.focus_node(&id);
                ui.press("down");
            }
        }
        assert!(ui.has("create-list-search"), "{opener} did not open it");
        assert_eq!(ui.focused_id().as_deref(), Some("create-list-search"));
        assert_eq!(
            option_labels(&mut ui),
            ["None", "Highest", "High", "Medium", "Low", "Lowest"]
        );
        ui.press("escape");
        assert!(!ui.has("create-list-search"));
        assert_eq!(ui.focused_id().as_deref(), Some(id.as_str()));
    }
    ui.focus_node(&id);
    ui.press("down");
    ui.type_text("hi");
    assert_eq!(option_labels(&mut ui), ["Highest", "High"]);
    ui.press("down");
    ui.press("enter");
    assert!(!ui.has("create-list-search"));
    assert_eq!(ui.label(&id), "Priority: High");
    assert_eq!(ui.focused_id().as_deref(), Some(id.as_str()));
    assert!(ui.has("create-dialog"));
}

#[gpui::test]
fn the_list_marks_the_current_value_and_none_clears_an_optional_field(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Story");
    let id = open_by_click(&mut ui, "Priority");
    let current: Vec<String> = ui
        .option_nodes()
        .into_iter()
        .filter(|node| node.selected)
        .map(|node| node.label)
        .collect();
    assert_eq!(current, ["Medium"]);
    ui.press("up");
    ui.press("up");
    ui.press("up");
    ui.press("up");
    ui.press("enter");
    assert_eq!(ui.label(&id), "Priority: None");
    assert_eq!(ui.node(&id).role, Role::ComboBox);
}

fn group_options(ui: &mut Ui<'_>, name: &str) -> Vec<(String, String, bool)> {
    let prefix = format!("create-field-{}-option-", field_id(ui, name));
    ui.nodes()
        .into_iter()
        .filter(|node| node.id.starts_with(&prefix))
        .map(|node| {
            let chosen = node.selected || node.toggled == Some(true);
            (node.id, node.label, chosen)
        })
        .collect()
}

fn chosen_labels(ui: &mut Ui<'_>, name: &str) -> Vec<String> {
    group_options(ui, name)
        .into_iter()
        .filter(|(_, _, chosen)| *chosen)
        .map(|(_, label, _)| label)
        .collect()
}

fn click_option(ui: &mut Ui<'_>, name: &str, label: &str) {
    let id = group_options(ui, name)
        .into_iter()
        .find(|(_, option, _)| option == label)
        .unwrap()
        .0;
    ui.click(&id);
}

#[gpui::test]
fn a_radio_chooses_one_value_and_a_checkbox_ticks_only_its_own_box(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ui.click("project-OPS");
    open_as(&mut ui, "Story");
    assert_eq!(chosen_labels(&mut ui, "Escalation"), ["Routine"]);
    click_option(&mut ui, "Escalation", "Urgent");
    assert_eq!(chosen_labels(&mut ui, "Escalation"), ["Urgent"]);
    ui.press("escape");

    ui.click("project-CASE1");
    open_as(&mut ui, "Bug");
    assert_eq!(chosen_labels(&mut ui, "Browsers"), Vec::<String>::new());
    click_option(&mut ui, "Browsers", "Chrome");
    assert_eq!(chosen_labels(&mut ui, "Browsers"), ["Chrome"]);
    click_option(&mut ui, "Browsers", "Firefox");
    assert_eq!(chosen_labels(&mut ui, "Browsers"), ["Chrome", "Firefox"]);
    click_option(&mut ui, "Browsers", "Chrome");
    assert_eq!(chosen_labels(&mut ui, "Browsers"), ["Firefox"]);
}

#[gpui::test]
fn a_multi_list_ticks_under_the_highlight_stays_open_and_shows_every_tick(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Task");
    let id = open_by_click(&mut ui, "Regions");
    assert!(ui.node("create-list-options").multiselectable);
    ui.press("enter");
    ui.press("down");
    ui.press("enter");
    assert!(ui.has("create-list-search"));
    assert_eq!(ui.label(&id), "Regions: EMEA, APAC");
    ui.press("up");
    ui.press("enter");
    assert_eq!(ui.label(&id), "Regions: APAC");
    ui.press("escape");
    assert_eq!(ui.focused_id().as_deref(), Some(id.as_str()));
}

#[gpui::test]
fn no_match_shows_no_matches_and_enter_chooses_nothing(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Story");
    let id = open_by_click(&mut ui, "Priority");
    ui.type_text("zzz");
    assert_eq!(ui.label("create-list-nothing"), copy::NO_MATCHES);
    ui.press("enter");
    assert!(ui.has("create-list-search"));
    assert_eq!(ui.label(&id), "Priority: Medium");
}

#[gpui::test]
fn esc_a_click_outside_and_tab_close_only_the_list_and_return_focus(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Story");
    ui.type_text("Fix login");
    let id = picker(&mut ui, "Priority");
    for closer in ["escape", "outside", "tab"] {
        open_by_click(&mut ui, "Priority");
        ui.type_text("hi");
        match closer {
            "outside" => ui.pointer_click_id("create-title"),
            key => ui.press(key),
        }
        assert!(!ui.has("create-list-search"), "{closer} left it open");
        assert!(ui.has("create-dialog"));
        assert_eq!(ui.create_summary_value(), "Fix login");
        assert_eq!(ui.label(&id), "Priority: Medium");
        assert_eq!(ui.focused_id().as_deref(), Some(id.as_str()), "{closer}");
    }
}

#[gpui::test]
fn tab_scrolls_a_field_below_the_fold_into_the_dialog_and_back_up_to_summary(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ui.resize(1280., 480.);
    open_as(&mut ui, "Task");
    let runbook = field_input(&mut ui, "Runbook");
    let footer = ui.bounds("create-submit");
    let summary_top = ui.bounds("create-summary").top();
    assert!(ui.bounds(&runbook).bottom() > footer.top());

    tab_to(&mut ui, &runbook);

    let field = ui.bounds(&runbook);
    assert!(
        field.bottom() <= footer.top(),
        "{runbook} ends at {:?} under the footer at {:?}",
        field.bottom(),
        footer.top()
    );
    for _ in 0..40 {
        if ui.focused_id().as_deref() == Some("create-summary") {
            break;
        }
        ui.press("shift-tab");
    }
    assert_eq!(ui.focused_id().as_deref(), Some("create-summary"));
    assert_eq!(ui.bounds("create-summary").top(), summary_top);
}

#[gpui::test]
fn a_mouse_scroll_of_the_dialog_stays_where_the_wheel_left_it(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ui.resize(1280., 480.);
    open_as(&mut ui, "Task");
    ui.focus_node("create-summary");
    let top = ui.bounds("create-summary").top();
    let over = ui.bounds("create-fields-header").center();

    ui.cx.simulate_event(gpui::ScrollEvent {
        position: over,
        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-120.))),
        ..Default::default()
    });
    ui.settle();

    assert!(ui.bounds("create-summary").top() < top);
}

#[gpui::test]
fn opening_a_list_closes_the_other_and_ctrl_enter_inside_one_creates(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Task");
    ui.type_summary("Fix login");
    open_by_click(&mut ui, "Priority");
    let regions = picker(&mut ui, "Regions");
    ui.click(&regions);
    assert_eq!(
        ui.nodes()
            .iter()
            .filter(|node| node.id == "create-list-search")
            .count(),
        1
    );
    ui.press("ctrl-enter");
    assert!(!ui.has("create-list-search"));
    assert_eq!(creates(&ui), 1);
}

#[gpui::test]
fn enter_in_a_line_sends_nothing_and_in_a_paragraph_adds_a_line_break(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Story");
    ui.type_summary("Fix login");
    let points = field_input(&mut ui, "Story Points");
    ui.type_into(&points, "8");
    ui.press("enter");
    assert_eq!(creates(&ui), 0);
    assert_eq!(ui.field_text(&points), "8");
    let criteria = field_input(&mut ui, "Acceptance criteria");
    ui.type_into(&criteria, "a");
    ui.press("enter");
    ui.type_text("b");
    assert_eq!(ui.field_text(&criteria), "a\nb");
    assert_eq!(creates(&ui), 0);
    ui.press("ctrl-enter");
    assert_eq!(creates(&ui), 1);
}

#[gpui::test]
fn an_invalid_number_and_date_are_marked_together_with_no_request(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Story");
    ui.type_summary("Fix login");
    let points = field_input(&mut ui, "Story Points");
    let due = field_input(&mut ui, "Due date");
    ui.type_into(&points, "1e5");
    ui.type_into(&due, "2023-02-29");
    assert!(!ui.has(&points.replace("-input", "-mark")));
    ui.press("ctrl-enter");
    assert_eq!(creates(&ui), 0);
    assert_eq!(
        ui.label(&points.replace("-input", "-mark")),
        "Story Points must be a number"
    );
    assert_eq!(
        ui.label(&due.replace("-input", "-mark")),
        "Due date must be a date as YYYY-MM-DD"
    );
    assert!(!ui.has("create-error"));
    assert!(ui.node(&points).invalid && ui.node(&due).invalid);
    assert_eq!(ui.focused_id().as_deref(), Some(points.as_str()));
    ui.type_text("5");
    assert!(!ui.has(&points.replace("-input", "-mark")));
    assert!(ui.has(&due.replace("-input", "-mark")));
}

#[gpui::test]
fn the_values_chosen_are_on_the_issue_jira_stored(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Story");
    ui.type_summary("Estimate the lookup");
    let id = open_by_click(&mut ui, "Priority");
    ui.type_text("highest");
    ui.press("enter");
    assert_eq!(ui.label(&id), "Priority: Highest");
    let points = field_input(&mut ui, "Story Points");
    ui.type_into(&points, "  -7.5 ");
    let due = field_input(&mut ui, "Due date");
    ui.type_into(&due, "2024-02-29");
    let criteria = field_input(&mut ui, "Acceptance criteria");
    ui.type_into(&criteria, "# Done when\n\n- it ships");
    let stored = create_by_keyboard(&mut ui, &fake);
    let fields = &stored["fields"];
    assert_eq!(fields["priority"]["name"], "Highest");
    assert_eq!(fields["duedate"], "2024-02-29");
    let story_points = fields
        .as_object()
        .unwrap()
        .iter()
        .find(|(_, value)| value.as_f64() == Some(-7.5))
        .map(|(name, _)| name.clone());
    assert!(story_points.is_some(), "{fields}");
    assert!(fields.to_string().contains("Done when"));
    assert!(fields.to_string().contains("it ships"));
}

#[gpui::test]
fn a_priority_default_is_sent_and_the_new_row_shows_the_priority_sent(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Story");
    ui.type_summary("Default priority");
    ui.press("ctrl-enter");
    assert!(!ui.has("create-dialog"));
    let key = created_key(&mut ui);
    assert_eq!(ui.label(&format!("issue-{key}-priority")), "Medium");
}

#[gpui::test]
fn controls_refuse_changes_while_a_create_is_in_flight_and_take_them_again_after(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::CreateIssue);
    fake.refuse_next(Call::CreateIssue, 400);
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Story");
    ui.type_summary("Fix login");
    let points = field_input(&mut ui, "Story Points");
    ui.type_into(&points, "8");
    let priority = picker(&mut ui, "Priority");
    ui.focus_node("create-description");
    ui.type_text("Why");
    let criteria = field_input(&mut ui, "Acceptance criteria");
    ui.type_into(&criteria, "Done when");
    let chosen_type = |ui: &mut Ui<'_>| {
        ui.nodes()
            .into_iter()
            .find(|node| node.id.starts_with("create-type-") && node.selected)
            .map(|node| node.label)
    };
    assert_eq!(chosen_type(&mut ui).as_deref(), Some("Story"));
    ui.focus_node("create-summary");
    ui.press("ctrl-enter");
    assert_eq!(creates(&ui), 1);
    ui.type_text("more");
    assert_eq!(ui.create_summary_value(), "Fix login");
    ui.focus_node("create-description");
    ui.type_text("more");
    assert_eq!(ui.create_description_value(), "Why");
    ui.focus_node(&criteria);
    ui.type_text("more");
    assert_eq!(ui.field_text(&criteria), "Done when");
    let task = ui
        .nodes()
        .into_iter()
        .find(|node| node.id.starts_with("create-type-") && node.label == "Task")
        .unwrap();
    assert!(task.disabled);
    assert_eq!(chosen_type(&mut ui).as_deref(), Some("Story"));
    ui.focus_node(&points);
    ui.type_text("9");
    assert_eq!(ui.field_text(&points), "8");
    ui.click(&priority);
    assert!(!ui.has("create-list-search"));
    ui.advance(Duration::from_secs(5));
    let before = ui.focused_id();
    ui.press("tab");
    assert_ne!(ui.focused_id(), before);
    held.release();
    ui.settle();
    assert!(ui.has("create-error"));
    assert_eq!(ui.field_text(&points), "8");
    ui.focus_node(&points);
    ui.type_text("9");
    assert_eq!(ui.field_text(&points), "89");
}

#[gpui::test]
fn a_radio_and_a_checkbox_refuse_a_click_while_a_create_is_in_flight(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::CreateIssue);
    fake.refuse_next(Call::CreateIssue, 400);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-OPS");
    open_as(&mut ui, "Story");
    ui.type_summary("Page the on-call");
    ui.press("ctrl-enter");
    assert_eq!(creates(&ui), 1);

    click_option(&mut ui, "Escalation", "Urgent");
    assert_eq!(chosen_labels(&mut ui, "Escalation"), ["Routine"]);
    held.release();
    ui.settle();
    click_option(&mut ui, "Escalation", "Urgent");
    assert_eq!(chosen_labels(&mut ui, "Escalation"), ["Urgent"]);
}

#[gpui::test]
fn a_switch_keeps_the_value_of_a_shared_field_and_forgets_one_the_screen_lacks(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Story");
    let id = open_by_click(&mut ui, "Priority");
    ui.type_text("low");
    ui.press("enter");
    let criteria = field_input(&mut ui, "Acceptance criteria");
    ui.type_into(&criteria, "Remember me");
    choose(&mut ui, "Task");
    ui.await_has(&id);
    ui.settle();
    assert_eq!(ui.label(&id), "Priority: Low");
    choose(&mut ui, "Story");
    ui.await_has(&id);
    ui.settle();
    let criteria = field_input(&mut ui, "Acceptance criteria");
    assert_eq!(ui.field_text(&criteria), "");
    assert_eq!(ui.label(&id), "Priority: Low");
}

#[gpui::test]
fn closing_and_opening_again_starts_each_field_at_jiras_default(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Story");
    let id = open_by_click(&mut ui, "Priority");
    ui.type_text("low");
    ui.press("enter");
    ui.press("escape");
    assert!(!ui.has("create-dialog"));
    assert_eq!(creates(&ui), 0);
    open_as(&mut ui, "Story");
    assert_eq!(ui.label(&id), "Priority: Medium");
}

fn sweep(ui: &mut Ui<'_>) -> Vec<(String, Role)> {
    ui.assert_unique_ids();
    let mut seen = Vec::new();
    for node in ui.nodes() {
        if !node.id.starts_with("create-field-") && !node.id.starts_with("create-list-") {
            continue;
        }
        assert!(!node.label.is_empty(), "{} has no label", node.id);
        let expected: &[Role] = if node.id.ends_with("-picker") {
            &[Role::ComboBox]
        } else if node.id.ends_with("-input") || node.id == "create-list-search" {
            &[Role::TextInput]
        } else if node.id.ends_with("-lock") {
            &[Role::Label]
        } else if node.id.ends_with("-mark") {
            &[Role::Alert]
        } else if node.id.ends_with("-options") && node.id.starts_with("create-field-") {
            &[Role::RadioGroup, Role::Group]
        } else if node.id.contains("-option-") && node.id.starts_with("create-field-") {
            &[Role::RadioButton, Role::CheckBox]
        } else if node.id.starts_with("create-list-option-") {
            &[Role::ListBoxOption, Role::CheckBox]
        } else {
            continue;
        };
        assert!(
            expected.contains(&node.role),
            "{} has role {:?}, expected one of {expected:?}",
            node.id,
            node.role
        );
        seen.push((node.id, node.role));
    }
    seen
}

fn chosen_radios(ui: &mut Ui<'_>) -> Vec<(String, Option<bool>)> {
    ui.nodes()
        .into_iter()
        .filter(|node| node.id.starts_with("create-field-") && node.role == Role::RadioButton)
        .map(|node| (node.id, node.toggled))
        .collect()
}

fn roles(seen: &[(String, Role)], suffix: &str) -> usize {
    seen.iter().filter(|(id, _)| id.contains(suffix)).count()
}

#[gpui::test]
fn every_control_and_option_has_a_role_a_label_and_a_unique_id_in_both_themes(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Bug");
    let bug = sweep(&mut ui);
    assert!(roles(&bug, "-lock") == 2 && roles(&bug, "-picker") >= 1 && roles(&bug, "-input") >= 1);

    ui.press("escape");
    open_as(&mut ui, "Story");
    ui.type_summary("Count the cases");
    let points = field_input(&mut ui, "Story Points");
    ui.type_into(&points, "1e5");
    ui.press("ctrl-enter");
    open_by_click(&mut ui, "Priority");
    for mode in THEMES {
        theme(&mut ui, mode);
        let story = sweep(&mut ui);
        assert!(roles(&story, "-mark") == 1 && roles(&story, "create-list-option-") >= 2);
        assert!(story.iter().any(|(id, _)| id == "create-list-search"));
    }

    ui.press("escape");
    ui.press("escape");
    ui.click("project-OPS");
    open_as(&mut ui, "Story");
    let ops = sweep(&mut ui);
    let groups = |role: Role| {
        ops.iter()
            .filter(|(id, found)| id.ends_with("-options") && *found == role)
            .count()
    };
    assert!(roles(&ops, "-option-") >= 3);
    assert_eq!((groups(Role::RadioGroup), groups(Role::Group)), (1, 1));
    ui.press("escape");

    ui.click("project-CASE1");
    open_as(&mut ui, "Bug");
    let portal = sweep(&mut ui);
    assert!(roles(&portal, "-option-") >= 4);
    open_by_click(&mut ui, "Assignee");
    for mode in THEMES {
        theme(&mut ui, mode);
        sweep(&mut ui);
    }
}

#[gpui::test]
fn a_screen_reader_hears_which_option_of_a_radio_field_is_chosen(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ui.click("project-OPS");
    open_as(&mut ui, "Story");
    let radios = chosen_radios(&mut ui);
    assert!(radios.len() >= 2);
    let (picked, _) = radios.last().unwrap().clone();
    ui.click(&picked);
    for (id, toggled) in chosen_radios(&mut ui) {
        assert_eq!(toggled, Some(id == picked), "{id}");
    }
}

#[gpui::test]
fn the_whole_create_works_by_keyboard_alone(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Story");
    ui.type_summary("Keyboard only");
    let id = picker(&mut ui, "Priority");
    let points = field_input(&mut ui, "Story Points");
    tab_to(&mut ui, &id);
    ui.activate("enter");
    ui.type_text("lowest");
    ui.press("enter");
    assert_eq!(ui.label(&id), "Priority: Lowest");
    tab_to(&mut ui, &points);
    ui.type_text("5");
    ui.press("ctrl-enter");
    assert_eq!(creates(&ui), 1);
    assert!(!ui.has("create-dialog"));
}

#[gpui::test]
fn a_five_second_fields_read_keeps_tab_moving_between_the_controls(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Story");
    let held = fake.hold(Call::CreateFields);
    choose(&mut ui, "Task");
    ui.advance(Duration::from_secs(5));
    let before = ui.focused_id();
    ui.press("tab");
    assert_ne!(ui.focused_id(), before);
    held.release();
    ui.settle();
    assert!(ui.has("create-fields"));
}
