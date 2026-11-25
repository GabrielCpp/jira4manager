#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{Role, TestAppContext};
use j4m_core::copy;
use jira_api::fake::scenarios::{with_create_people, with_epic};
use jira_api::fake::{Call, FakeJira};
use serde_json::json;
use support::{
    THEMES, TOKEN, Ui, click_option, created_key, creates, edit_stored, open_as, open_list, picker,
    stored_issue, theme,
};

mod support;

fn world() -> FakeJira {
    let fake = FakeJira::mockup_world();
    with_epic(&fake, "CASE");
    with_create_people(&fake);
    fake
}

fn options(ui: &mut Ui<'_>) -> Vec<String> {
    ui.option_nodes()
        .into_iter()
        .map(|node| node.label)
        .collect()
}

fn summary(ui: &mut Ui<'_>, text: &str) {
    ui.focus_node("create-summary");
    ui.type_text(text);
}

#[gpui::test]
fn the_assignee_list_shows_loading_while_the_read_is_out_and_search_stays_usable(
    cx: &mut TestAppContext,
) {
    let fake = world();
    let held = fake.hold(Call::AssignablePeople);
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Story");
    let id = picker(&mut ui, "Assignee");
    ui.click(&id);
    assert_eq!(ui.label("create-list-loading"), copy::LOADING);
    assert_eq!(ui.node("create-list-loading").role, Role::Status);
    assert_eq!(ui.focused_id().as_deref(), Some("create-list-search"));
    held.release();
    ui.settle();
    assert!(!ui.has("create-list-loading"));
    let shown = options(&mut ui);
    assert_eq!(shown[0], copy::UNASSIGNED);
    assert!(shown.iter().any(|label| label.starts_with("Ana Ruiz")));
}

#[gpui::test]
fn two_people_with_one_name_are_two_rows_and_the_chosen_one_is_created(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Story");
    let reviewer = open_list(&mut ui, "Reviewer");
    assert_eq!(ui.label("create-list-nothing"), copy::TYPE_TO_SEARCH_PEOPLE);
    ui.type_text("Dana");
    ui.settle();
    assert_eq!(
        options(&mut ui),
        ["Dana Lee, dana.lee@example.com", "Dana Lee, acc-dana"]
    );
    ui.assert_unique_ids();
    click_option(&mut ui, "Dana Lee, acc-dana");
    assert!(!ui.has("create-list-search"));
    assert_eq!(ui.focused_id().as_deref(), Some(reviewer.as_str()));
    let detail = reviewer.replace("-picker", "-detail");
    assert_eq!(ui.label(&detail), "acc-dana");
    summary(&mut ui, "Two Danas");
    ui.press("ctrl-enter");
    assert!(!ui.has("create-dialog"));
    let key = created_key(&mut ui);
    let stored = stored_issue(&fake, &key);
    assert!(stored.to_string().contains("acc-dana-2"), "{stored}");
    assert!(!stored.to_string().contains("acc-dana-1"), "{stored}");
}

#[gpui::test]
fn a_new_label_is_offered_ticked_kept_and_made_by_the_create(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Story");
    let labels = open_list(&mut ui, "Labels");
    ui.type_text("j4m-new");
    ui.settle();
    assert_eq!(options(&mut ui), [copy::create_label("j4m-new")]);
    click_option(&mut ui, &copy::create_label("j4m-new"));
    assert!(ui.has("create-list-search"));
    assert_eq!(ui.label(&labels), "Labels: j4m-new");
    assert_eq!(options(&mut ui), ["j4m-new"]);
    ui.press("escape");
    summary(&mut ui, "Labelled");
    ui.press("ctrl-enter");
    let key = created_key(&mut ui);
    assert!(stored_issue(&fake, &key).to_string().contains("j4m-new"));
    let listed = fake.with_world(|world| world.labels(Some("J4M"))).unwrap();
    assert!(listed.body.to_string().contains("j4m-new"), "{listed:?}");
}

#[gpui::test]
fn a_label_with_a_space_shows_the_note_and_chooses_nothing(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &world());
    open_as(&mut ui, "Story");
    let labels = open_list(&mut ui, "Labels");
    ui.type_text("two words");
    ui.settle();
    assert_eq!(ui.label("create-list-spaces"), copy::LABEL_NO_SPACES);
    assert_eq!(ui.node("create-list-spaces").role, Role::Note);
    assert!(ui.option_nodes().is_empty());
    ui.press("enter");
    assert_eq!(ui.label(&labels), "Labels");
}

#[gpui::test]
fn a_failed_read_shows_the_error_the_chosen_rows_and_try_again_reads_afresh(
    cx: &mut TestAppContext,
) {
    let fake = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Story");
    let labels = open_list(&mut ui, "Labels");
    ui.type_text("bug");
    ui.settle();
    ui.press("down");
    ui.press("enter");
    ui.press("escape");
    fake.refuse_next(Call::Labels, 403);
    ui.click(&labels);
    ui.settle();
    assert!(
        ui.label("create-list-error")
            .starts_with("Jira answered 403")
    );
    assert_eq!(ui.node("create-list-error").role, Role::Alert);
    assert!(!ui.label("create-list-error").contains(TOKEN));
    assert_eq!(ui.node("create-list-retry").label, "Try again");
    assert_eq!(options(&mut ui), ["bug"]);
    assert!(ui.has("create-dialog"));
    ui.click("create-list-retry");
    ui.settle();
    assert!(!ui.has("create-list-error"));
    assert_eq!(ui.label(&labels), "Labels: bug");
}

#[gpui::test]
fn the_multi_footer_counts_ticks_and_clear_empties_them(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &world());
    open_as(&mut ui, "Story");
    let approvers = open_list(&mut ui, "Approvers");
    assert_eq!(ui.label("create-list-footer"), copy::PICK_ONE_OR_MORE);
    assert!(!ui.has("create-list-clear"));
    assert_eq!(ui.label("create-list-hint"), copy::ENTER_TOGGLES);
    ui.type_text("o");
    ui.settle();
    ui.press("enter");
    ui.press("down");
    ui.press("enter");
    assert_eq!(ui.label("create-list-footer"), copy::selected_count(2));
    assert_eq!(ui.node("create-list-clear").role, Role::Button);
    ui.click("create-list-clear");
    assert_eq!(ui.label("create-list-footer"), copy::PICK_ONE_OR_MORE);
    assert!(ui.has("create-list-search"));
    assert_eq!(ui.label(&approvers), "Approvers");
}

#[gpui::test]
fn a_single_list_shows_no_footer_and_says_enter_chooses(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &world());
    open_as(&mut ui, "Story");
    open_list(&mut ui, "Assignee");
    assert!(!ui.has("create-list-footer"));
    assert_eq!(ui.label("create-list-hint"), copy::ENTER_CHOOSES);
}

#[gpui::test]
fn components_and_versions_list_the_screens_options_with_no_read(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Story");
    open_list(&mut ui, "Components");
    assert_eq!(
        options(&mut ui),
        ["Attachments", "Audit", "Intake", "Review queue"]
    );
    ui.press("escape");
    open_list(&mut ui, "Fix versions");
    assert_eq!(options(&mut ui), ["2026.12", "2027.01"]);
    assert_eq!(
        ui.rig.requests_of(Call::AssignablePeople).len()
            + ui.rig.requests_of(Call::People).len()
            + ui.rig.requests_of(Call::Labels).len(),
        0
    );
}

#[gpui::test]
fn the_parent_list_holds_the_open_epics_and_the_new_row_shows_the_one_sent(
    cx: &mut TestAppContext,
) {
    let fake = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Story");
    open_list(&mut ui, "Parent");
    let shown = options(&mut ui);
    assert_eq!(shown[0], copy::NO_EPIC);
    assert!(shown[1].ends_with("Case intake overhaul"), "{shown:?}");
    click_option(&mut ui, &shown[1]);
    summary(&mut ui, "Under the epic");
    ui.press("ctrl-enter");
    let key = created_key(&mut ui);
    assert!(
        stored_issue(&fake, &key)
            .to_string()
            .contains("Case intake overhaul")
    );
    assert_eq!(creates(&ui), 1);
}

#[gpui::test]
fn the_sprint_list_marks_the_active_sprint_and_the_footer_and_toast_name_the_choice(
    cx: &mut TestAppContext,
) {
    let fake = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Story");
    assert_eq!(ui.label("create-landing"), copy::landing_backlog("CASE"));
    open_list(&mut ui, "Sprint");
    assert_eq!(
        options(&mut ui),
        [
            copy::BACKLOG,
            &format!("Sprint 14, {}", copy::ACTIVE_SPRINT),
            "Sprint 15",
            "Sprint 16"
        ]
    );
    click_option(&mut ui, "Sprint 15");
    assert_eq!(
        ui.label("create-landing"),
        copy::landing_sprint("CASE", "Sprint 15")
    );
    summary(&mut ui, "Into the sprint");
    ui.press("ctrl-enter");
    let key = created_key(&mut ui);
    assert_eq!(
        ui.message().unwrap(),
        copy::created_in_sprint(&key, "Sprint 15")
    );
    assert!(stored_issue(&fake, &key).to_string().contains("Sprint 15"));
}

#[gpui::test]
fn a_sprint_read_the_site_refuses_shows_no_scrum_board_with_backlog_above(cx: &mut TestAppContext) {
    let fake = world();
    fake.refuse_next(Call::Sprints, 400);
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Story");
    open_list(&mut ui, "Sprint");
    assert_eq!(ui.label("create-list-nothing"), copy::NO_SCRUM_BOARD);
    assert_eq!(options(&mut ui), [copy::BACKLOG]);
    assert!(!ui.has("create-list-error"));
}

#[gpui::test]
fn closing_the_dialog_drops_the_picks_and_a_new_one_starts_at_the_defaults(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in_with(cx, &world());
    open_as(&mut ui, "Story");
    let labels = open_list(&mut ui, "Labels");
    ui.type_text("keep-me");
    ui.settle();
    click_option(&mut ui, &copy::create_label("keep-me"));
    ui.press("escape");
    assert_eq!(ui.label(&labels), "Labels: keep-me");
    ui.press("escape");
    assert!(!ui.has("create-dialog"));
    open_as(&mut ui, "Story");
    let labels = picker(&mut ui, "Labels");
    assert_eq!(ui.label(&labels), "Labels");
}

#[gpui::test]
fn a_picker_opens_no_list_while_its_create_is_held(cx: &mut TestAppContext) {
    let fake = world();
    let held = fake.hold(Call::CreateIssue);
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Story");
    summary(&mut ui, "Locked");
    ui.press("ctrl-enter");
    assert_eq!(creates(&ui), 1);
    let labels = picker(&mut ui, "Labels");
    ui.click(&labels);
    assert!(!ui.has("create-list-search"));
    held.release();
    ui.settle();
    assert!(!ui.has("create-dialog"));
}

#[gpui::test]
fn a_five_second_people_read_keeps_the_window_live(cx: &mut TestAppContext) {
    let fake = world();
    let held = fake.hold(Call::AssignablePeople);
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Story");
    let assignee = picker(&mut ui, "Assignee");
    ui.click(&assignee);
    ui.advance(Duration::from_secs(5));
    assert!(ui.has("create-list-loading"));
    let before = ui.focused_id();
    ui.press("tab");
    assert_ne!(ui.focused_id(), before);
    held.release();
    ui.settle();
}

#[gpui::test]
fn every_control_and_row_has_a_role_a_label_and_a_unique_id_in_both_themes(
    cx: &mut TestAppContext,
) {
    let fake = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Story");
    for mode in THEMES {
        theme(&mut ui, mode);
        open_list(&mut ui, "Reviewer");
        ui.type_text("Dana");
        ui.settle();
        ui.assert_unique_ids();
        for node in ui.option_nodes() {
            assert_eq!(node.role, Role::ListBoxOption);
            assert_ne!(node.label, "");
        }
        ui.press("escape");
        let approvers = open_list(&mut ui, "Approvers");
        ui.type_text("o");
        ui.settle();
        ui.press("enter");
        for id in [
            "create-list-footer",
            "create-list-clear",
            "create-list-hint",
        ] {
            assert!(!ui.node(id).label.is_empty(), "{id}");
        }
        ui.assert_unique_ids();
        ui.click("create-list-clear");
        ui.press("escape");
        assert_eq!(ui.focused_id().as_deref(), Some(approvers.as_str()));
        fake.refuse_next(Call::Labels, 403);
        open_list(&mut ui, "Labels");
        assert_eq!(ui.node("create-list-error").role, Role::Alert);
        assert_eq!(ui.node("create-list-retry").role, Role::Button);
        ui.assert_unique_ids();
        ui.press("escape");
    }
}

#[gpui::test]
fn a_keyboard_only_walk_fills_a_person_a_label_and_a_sprint_and_creates(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Story");
    summary(&mut ui, "By keyboard");
    let assignee = picker(&mut ui, "Assignee");
    ui.focus_node(&assignee);
    ui.press("down");
    ui.settle();
    ui.type_text("Ana");
    ui.settle();
    ui.press("enter");
    assert!(ui.label(&assignee).starts_with("Assignee: Ana Ruiz"));
    let sprint = picker(&mut ui, "Sprint");
    ui.focus_node(&sprint);
    ui.press("down");
    ui.settle();
    ui.type_text("15");
    ui.press("enter");
    assert_eq!(ui.label(&sprint), "Sprint: Sprint 15");
    ui.press("ctrl-enter");
    assert!(!ui.has("create-dialog"));
    assert_eq!(creates(&ui), 1);
}

fn assert_dialog_search_holds_the_keyboard(ui: &mut Ui<'_>, context: &str) {
    assert_eq!(
        ui.focused_id().as_deref(),
        Some("create-list-search"),
        "{context}"
    );
}

#[gpui::test]
fn a_press_or_a_button_inside_the_dialogs_list_leaves_the_keyboard_in_its_search(
    cx: &mut TestAppContext,
) {
    let fake = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Story");

    open_list(&mut ui, "Approvers");
    for part in ["create-list-hint", "create-list-footer", "create-list"] {
        ui.pointer_click_corner(part);
        assert_dialog_search_holds_the_keyboard(&mut ui, part);
    }
    ui.type_text("o");
    ui.press("enter");
    ui.press("tab");
    assert_eq!(ui.focused_id().as_deref(), Some("create-list-clear"));
    ui.activate("enter");
    assert!(!ui.has("create-list-clear"));
    assert_dialog_search_holds_the_keyboard(&mut ui, "after Clear");
    ui.press("escape");

    fake.refuse_next(Call::Labels, 403);
    open_list(&mut ui, "Labels");
    ui.press("tab");
    assert_eq!(ui.focused_id().as_deref(), Some("create-list-retry"));
    assert!(ui.has("create-list-search"));
    ui.activate("enter");
    assert!(!ui.has("create-list-error"));
    assert_dialog_search_holds_the_keyboard(&mut ui, "after Try again");
}

#[gpui::test]
fn the_dialogs_highlighted_row_stays_in_view(cx: &mut TestAppContext) {
    let fake = world();
    let labels: Vec<String> = (10..45).map(|at| format!("area-{at}")).collect();
    edit_stored(&fake, "CASE-4", &json!({"fields": {"labels": labels}}));
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Story");
    open_list(&mut ui, "Labels");
    assert!(options(&mut ui).len() > 30);

    for (key, steps) in [("down", 30), ("up", 30), ("down", 20)] {
        for step in 1..=steps {
            ui.press(key);
            let row = ui.node("create-list-options").active_descendant.unwrap();
            let row = ui.bounds(&row);
            let view = ui.bounds("create-list-options");
            assert!(
                row.top() >= view.top() && row.bottom() <= view.bottom(),
                "{key} {step}: the row at {row:?} is outside {view:?}"
            );
        }
    }
}

#[gpui::test]
fn each_dialog_row_tells_whether_it_is_chosen_in_the_state_its_role_has(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &world());
    open_as(&mut ui, "Story");

    open_list(&mut ui, "Priority");
    for row in ui.option_nodes() {
        assert_eq!(row.role, Role::ListBoxOption, "{}", row.label);
        assert_eq!(row.selected, row.label == "Medium", "{}", row.label);
        assert_eq!(row.toggled, None, "{}", row.label);
    }
    ui.press("escape");

    open_list(&mut ui, "Components");
    click_option(&mut ui, "Audit");
    for row in ui.option_nodes() {
        assert_eq!(row.role, Role::CheckBox, "{}", row.label);
        assert_eq!(row.toggled, Some(row.label == "Audit"), "{}", row.label);
    }
}
