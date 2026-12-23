#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use gpui_component::theme::{Theme, ThemeMode};
use j4m_core::copy;
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;
use support::board::{
    await_backlog, await_loaded, card, column_body, menu_open, mix_world, opened_backlog, row_of,
    signed_in_to_board, ticked,
};
use support::epics::{edit_world, editing};
use support::screen_fields::without_edit_field;
use support::{LIST_SEARCH, Setup, Ui, none, value_button};

mod support;

const OPEN: &str = if cfg!(target_os = "macos") {
    "cmd-k"
} else {
    "ctrl-k"
};
const DIALOG: &str = "command-palette";
const SEARCH: &str = "palette-search";

fn option(id: &str) -> String {
    format!("palette-option-{id}")
}

fn commands(ui: &mut Ui<'_>) -> Vec<String> {
    ui.labels_of(DIALOG, Role::ListBoxOption)
}

fn command_ids(ui: &mut Ui<'_>) -> Vec<String> {
    ui.ids_of(DIALOG, Role::ListBoxOption)
}

fn assert_open_in(ui: &mut Ui<'_>) {
    ui.press(OPEN);
    assert!(ui.has(DIALOG));
    assert_eq!(ui.node(DIALOG).role, Role::Dialog);
    assert_eq!(ui.node(DIALOG).label, copy::PALETTE);
    assert_eq!(ui.focused_id().as_deref(), Some(SEARCH));
}

#[gpui::test]
fn palette_opens_in_issues_with_the_search_box_focused(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    none(ui.find(DIALOG));
    assert_open_in(&mut ui);
    ui.assert_unique_ids();
}

#[gpui::test]
fn palette_opens_in_epics(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_to_epics(cx, &FakeJira::mockup_world());
    assert_open_in(&mut ui);
}

#[gpui::test]
fn palette_opens_in_the_board_and_the_backlog(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    assert_open_in(&mut ui);
    ui.press("escape");
    ui.show_backlog();
    await_backlog(&mut ui);
    assert_open_in(&mut ui);
}

#[gpui::test]
fn palette_lists_each_command_with_its_shortcut_on_the_right(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.press(OPEN);
    let ids = command_ids(&mut ui);
    assert!(ids.contains(&option("new-issue")), "{ids:?}");
    let new_issue = ui.node(&option("new-issue"));
    assert_eq!(new_issue.label, "New issue");
    assert_eq!(new_issue.shortcut.as_deref(), Some("C"));
    assert_eq!(new_issue.role, Role::ListBoxOption);
}

#[gpui::test]
fn palette_opens_and_closes_without_a_request(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.rig.jira.clear_requests();
    ui.press(OPEN);
    ui.type_text("boa");
    ui.press("escape");
    assert_eq!(ui.rig.jira.requests().len(), 0);
}

#[gpui::test]
fn palette_boa_enter_lands_on_the_board(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.press(OPEN);
    ui.type_text("boa");
    assert_eq!(commands(&mut ui)[0], "Go to Board");
    ui.press("enter");
    none(ui.find(DIALOG));
    await_loaded(&mut ui);
    assert!(ui.has("board-tabs"));
}

#[gpui::test]
fn palette_escape_returns_focus_to_the_row_that_held_it(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.tab_to("issue-CASE-3");
    ui.press(OPEN);
    ui.press("escape");
    none(ui.find(DIALOG));
    assert_eq!(ui.focused_id().as_deref(), Some("issue-CASE-3"));
}

#[gpui::test]
fn palette_scrim_click_closes_it_and_returns_focus(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.tab_to("issue-CASE-3");
    ui.press(OPEN);
    ui.pointer_click("palette-scrim");
    none(ui.find(DIALOG));
    assert_eq!(ui.focused_id().as_deref(), Some("issue-CASE-3"));
}

#[gpui::test]
fn palette_click_inside_the_card_keeps_it_open(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.press(OPEN);
    ui.pointer_click("palette-hint");
    assert!(ui.has(DIALOG));
}

#[gpui::test]
fn palette_chord_while_open_closes_it(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.tab_to("issue-CASE-3");
    ui.press(OPEN);
    ui.press(OPEN);
    none(ui.find(DIALOG));
    assert_eq!(ui.focused_id().as_deref(), Some("issue-CASE-3"));
}

#[gpui::test]
fn palette_escape_keeps_an_open_pane_open(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.open_issue("CASE-3");
    ui.press(OPEN);
    ui.press("escape");
    assert!(ui.has("issue-pane"));
    assert_eq!(ui.pane_key().as_deref(), Some("CASE-3"));
}

#[gpui::test]
fn palette_opens_while_the_statuses_of_the_pane_hold_the_focus(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.open_issue("CASE-3");
    ui.press("s");
    assert_eq!(ui.focused_id().as_deref(), Some("status-options"));
    assert_open_in(&mut ui);
}

#[gpui::test]
fn palette_is_inert_over_the_create_dialog(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.click("issues-new-issue");
    assert!(ui.has("create-dialog"));
    ui.press(OPEN);
    none(ui.find(DIALOG));
    assert!(ui.has("create-dialog"));
}

#[gpui::test]
fn palette_letters_type_into_the_box_and_run_nothing(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.press(OPEN);
    ui.type_text("cjmx");
    assert_eq!(ui.palette_text(), "cjmx");
    none(ui.find("create-dialog"));
}

#[gpui::test]
fn palette_tab_keeps_focus_in_the_search_box(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.press(OPEN);
    ui.press("tab");
    assert_eq!(ui.focused_id().as_deref(), Some(SEARCH));
    ui.press("shift-tab");
    assert_eq!(ui.focused_id().as_deref(), Some(SEARCH));
}

#[gpui::test]
fn palette_no_match_names_the_text_and_keeps_it_in_the_box(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.press(OPEN);
    ui.type_text("zzq");
    assert_eq!(ui.label("palette-nothing"), "Nothing matches \"zzq\"");
    assert_eq!(ui.palette_text(), "zzq");
}

#[gpui::test]
fn palette_switch_theme_flips_the_theme_for_the_session(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let before = ui.cx.update(|_, app| Theme::global(app).mode);
    ui.press(OPEN);
    ui.type_text("switch");
    ui.press("enter");
    let after = ui.cx.update(|_, app| Theme::global(app).mode);
    assert_ne!(before, after);
    assert!(matches!(after, ThemeMode::Dark | ThemeMode::Light));
}

fn run(ui: &mut Ui<'_>, typed: &str) {
    ui.press(OPEN);
    ui.type_text(typed);
    ui.press("enter");
    none(ui.find(DIALOG));
}

fn offered(ui: &mut Ui<'_>) -> Vec<String> {
    ui.press(OPEN);
    let ids = command_ids(ui);
    ui.press("escape");
    ids.into_iter()
        .filter_map(|id| id.strip_prefix("palette-option-").map(str::to_owned))
        .collect()
}

#[gpui::test]
fn palette_move_to_and_select_run_what_m_and_x_run_in_a_scrum_backlog(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened_backlog(cx, &fake);
    let offered_none = offered(&mut ui);
    assert!(!offered_none.contains(&"move-to".to_owned()));
    assert!(!offered_none.contains(&"select".to_owned()));
    ui.pointer_click_id(&row_of(&mix.keys[0]));
    ui.press(OPEN);
    assert_eq!(ui.node(&option("move-to")).shortcut.as_deref(), Some("M"));
    assert_eq!(ui.node(&option("select")).shortcut.as_deref(), Some("X"));
    ui.press("escape");
    run(&mut ui, "select");
    assert_eq!(ticked(&mut ui), [mix.keys[0].clone()]);
    ui.press("escape");
    run(&mut ui, "move to");
    assert!(menu_open(&mut ui));
}

#[gpui::test]
fn palette_move_to_and_select_are_absent_in_issues_epics_and_the_board(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    let ids = offered(&mut ui);
    assert!(!ids.contains(&"move-to".to_owned()), "{ids:?}");
    assert!(!ids.contains(&"select".to_owned()), "{ids:?}");
    ui.show_epics("CASE");
    let ids = offered(&mut ui);
    assert!(!ids.contains(&"move-to".to_owned()), "{ids:?}");
    ui.show_board("CASE");
    await_loaded(&mut ui);
    let ids = offered(&mut ui);
    assert!(!ids.contains(&"move-to".to_owned()), "{ids:?}");
    assert!(!ids.contains(&"select".to_owned()), "{ids:?}");
}

#[gpui::test]
fn palette_focus_filter_closes_it_and_focuses_the_box(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    run(&mut ui, "focus");
    assert_eq!(ui.focused_id().as_deref(), Some("issues-filter-text"));
}

#[gpui::test]
fn palette_clear_filters_is_listed_only_while_a_filter_is_on(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    assert!(!offered(&mut ui).contains(&"clear-filters".to_owned()));
    ui.tick_type("Task");
    assert!(offered(&mut ui).contains(&"clear-filters".to_owned()));
    run(&mut ui, "clear");
    assert_eq!(ui.label("issues-type"), "Type");
    assert!(!offered(&mut ui).contains(&"clear-filters".to_owned()));
}

#[gpui::test]
fn palette_clear_filters_is_offered_for_a_text_alone_and_for_a_person_alone(
    cx: &mut TestAppContext,
) {
    let fake = support::people::site();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.settle();
    ui.press("/");
    ui.type_text("export");
    ui.advance(j4m_core::PAUSE);
    ui.settle();
    assert!(offered(&mut ui).contains(&"clear-filters".to_owned()));
    run(&mut ui, "clear");
    assert_eq!(ui.filter_value(), "");
    assert!(!offered(&mut ui).contains(&"clear-filters".to_owned()));

    support::people::tick(&mut ui, "Carol Diaz");
    ui.click(support::people::BUTTON);
    ui.advance(j4m_core::PAUSE);
    ui.settle();
    assert!(offered(&mut ui).contains(&"clear-filters".to_owned()));
    run(&mut ui, "clear");
    assert_eq!(ui.label("issues-assignee"), "Assignee");
}

#[gpui::test]
fn palette_open_in_browser_needs_an_issue_and_hands_the_opener_its_address(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in(cx);
    assert!(!offered(&mut ui).contains(&"open-in-browser".to_owned()));
    ui.open_issue("CASE-3");
    assert!(offered(&mut ui).contains(&"open-in-browser".to_owned()));
    run(&mut ui, "browser");
    assert_eq!(
        ui.opened_urls(),
        ["https://acme-labs.atlassian.net/browse/CASE-3"]
    );
    assert!(ui.has("issue-pane"));
}

#[gpui::test]
fn palette_names_the_done_toggle_from_its_state_and_runs_the_button_path(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.press(OPEN);
    assert_eq!(ui.node(&option("show-done")).label, copy::SHOW_DONE_COMMAND);
    ui.type_text("done");
    ui.press("enter");
    assert!(ui.rows().contains(&"CASE-6".to_owned()));
    ui.press(OPEN);
    assert_eq!(ui.node(&option("show-done")).label, copy::HIDE_DONE_COMMAND);
}

#[gpui::test]
fn palette_lists_the_last_two_commands_first_newest_first(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    run(&mut ui, "done");
    run(&mut ui, "switch");
    ui.press(OPEN);
    let ids = command_ids(&mut ui);
    assert_eq!(ids[..2], [option("switch-theme"), option("show-done")]);
    let groups: Vec<String> = ui
        .ids_of(DIALOG, Role::Heading)
        .into_iter()
        .filter(|id| id.starts_with("palette-group-"))
        .collect();
    assert_eq!(groups, ["palette-group-recent", "palette-group-commands"]);
}

#[gpui::test]
fn palette_go_to_project_lists_the_sidebar_projects_and_switches_like_a_click(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in(cx);
    ui.press(OPEN);
    ui.type_text("go to project");
    ui.press("enter");
    assert!(ui.has(DIALOG));
    let projects = ui.ids_of(DIALOG, Role::ListBoxOption);
    assert!(projects.contains(&option("CASE1")), "{projects:?}");
    ui.type_text("1");
    ui.press("enter");
    none(ui.find(DIALOG));
    assert_eq!(ui.current_projects(), ["CASE1"]);
}

#[gpui::test]
fn palette_go_to_backlog_is_absent_on_a_kanban_board_without_one(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = signed_in_to_board(cx, &fake, "OPS");
    assert!(!offered(&mut ui).contains(&"go-backlog".to_owned()));
}

#[gpui::test]
fn palette_arrow_keys_move_the_highlight_and_enter_runs_it(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.press(OPEN);
    ui.type_text("go to");
    let first = ui.node("palette-options").active_descendant;
    assert!(first.is_some());
    ui.press("down");
    let second = ui.node("palette-options").active_descendant;
    assert_ne!(first, second);
    ui.press("up");
    assert_eq!(ui.node("palette-options").active_descendant, first);
    ui.press("down");
    ui.press("enter");
    none(ui.find(DIALOG));
}

#[gpui::test]
fn palette_is_inert_over_a_move_menu(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened_backlog(cx, &fake);
    ui.pointer_click_id(&row_of(&mix.keys[0]));
    ui.press("m");
    assert!(menu_open(&mut ui));
    ui.press(OPEN);
    none(ui.find(DIALOG));
    assert!(menu_open(&mut ui));
    ui.press("escape");
    ui.press(OPEN);
    assert!(ui.has(DIALOG));
}

#[gpui::test]
fn palette_is_inert_over_an_open_type_list(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.click("issues-type");
    assert!(!ui.type_options().is_empty());
    ui.press(OPEN);
    none(ui.find(DIALOG));
    assert!(!ui.type_options().is_empty());
}

#[gpui::test]
fn palette_is_inert_during_a_card_drag(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let first = scenario::card_move_rank(&fake)[0].clone();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    ui.drag_start(&card(&first));
    ui.drag_over(&column_body(2));
    assert!(ui.dragging());
    ui.press(OPEN);
    none(ui.find(DIALOG));
    assert!(ui.dragging());
}

#[gpui::test]
fn palette_leaves_the_shortcuts_alone_while_closed(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.press(OPEN);
    ui.press("escape");
    ui.press("/");
    assert_eq!(ui.focused_id().as_deref(), Some("issues-filter-text"));
    ui.press("escape");
    ui.tab_to("issue-CASE-3");
    ui.press("c");
    assert!(ui.has("create-dialog"));
}

#[gpui::test]
fn palette_roles_labels_and_ids_are_unique_and_named(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.press(OPEN);
    ui.assert_unique_ids();
    assert_eq!(ui.node(SEARCH).role, Role::TextInput);
    assert_eq!(ui.node(SEARCH).label, copy::PALETTE_COMMANDS);
    for node in ui.within(DIALOG) {
        assert!(!node.label.is_empty(), "{} has no label", node.id);
    }
}

#[gpui::test]
fn palette_footer_names_the_selected_issue_and_is_absent_without_one(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.press(OPEN);
    none(ui.find("palette-footer"));
    ui.press("escape");
    ui.open_issue("CASE-3");
    ui.press(OPEN);
    assert_eq!(ui.label("palette-footer"), "Issue commands apply to CASE-3");
}

const ISSUE_IDS: [&str; 5] = [
    "change-status",
    "assign",
    "change-priority",
    "set-epic",
    "edit-labels",
];

const LEADS: [(&str, &str, &str, &str); 4] = [
    ("assign", "a", "assignee", "Assignee"),
    ("priority", "p", "priority", "Priority"),
    ("set epic", "e", "parent", "Epic"),
    ("labels", "l", "labels", "Labels"),
];

fn issue_offers(ui: &mut Ui<'_>) -> Vec<String> {
    offered(ui)
        .into_iter()
        .filter(|id| ISSUE_IDS.contains(&id.as_str()))
        .collect()
}

fn issue_world() -> FakeJira {
    let fake = FakeJira::mockup_world();
    scenario::with_create_people(&fake);
    fake
}

#[gpui::test]
fn palette_lists_the_five_issue_commands_under_on_key_above_the_view_commands(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in(cx);
    ui.open_issue("CASE-3");
    ui.press(OPEN);

    let ids = command_ids(&mut ui);
    let expected: Vec<String> = ISSUE_IDS.iter().map(|id| option(id)).collect();
    assert_eq!(ids[..5], expected);
    assert!(ids[5..].contains(&option("go-issues")));
    let labels = commands(&mut ui);
    assert_eq!(
        labels[..5],
        [
            "Change status",
            "Assign",
            "Change priority",
            "Set epic",
            "Edit labels"
        ]
    );
    for (id, shortcut) in ISSUE_IDS.iter().zip(["S", "A", "P", "E", "L"]) {
        let node = ui.node(&option(id));
        assert_eq!(node.role, Role::ListBoxOption);
        assert_eq!(node.shortcut.as_deref(), Some(shortcut));
    }
    assert_eq!(ui.label("palette-group-issue"), "On CASE-3");
    assert_eq!(ui.label("palette-group-commands"), "Commands");
    assert_eq!(ui.label("palette-footer"), "Issue commands apply to CASE-3");
    ui.assert_unique_ids();
}

#[gpui::test]
fn palette_lists_none_of_the_five_with_no_issue_selected_or_open(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    assert_eq!(issue_offers(&mut ui), Vec::<String>::new());
    ui.press(OPEN);
    ui.type_text("status");
    assert!(!ui.has(&option("change-status")));
    ui.press("escape");
    ui.show_board("CASE");
    await_loaded(&mut ui);
    assert_eq!(issue_offers(&mut ui), Vec::<String>::new());
}

#[gpui::test]
fn palette_change_status_opens_the_workflows_picker_and_a_pick_changes_it_as_s_does(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::RunTransition);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-3");
    let sent = fake.requests().len();

    ui.press(OPEN);
    ui.type_text("status");
    assert_eq!(fake.requests().len(), sent);
    ui.press("enter");

    none(ui.find(DIALOG));
    assert_eq!(ui.focused_id().as_deref(), Some("status-options"));
    assert_eq!(ui.option_names(), ["In Progress", "In Review", "Done"]);
    assert_eq!(fake.requests().len(), sent);
    assert!(ui.pick("In Progress"));
    ui.settle();
    assert!(ui.has("issue-CASE-3-saving"));
    assert!(ui.has("pane-saving"));
    support::assert_second_status_pick_is_refused_while_saving(&mut ui);
    held.release();
    ui.settle();
    assert!(!ui.has("pane-saving"));
    assert_eq!(ui.label("pane-status"), "In Progress");
}

#[gpui::test]
fn palette_change_status_refused_rolls_back_with_the_toast_s_gives(cx: &mut TestAppContext) {
    let mut ui = support::refusing_status_change(cx);
    run(&mut ui, "status");

    support::pick_and_settle(&mut ui, "In Progress");

    support::assert_status_rolled_back_with_the_toast(&mut ui);
}

#[gpui::test]
fn palette_esc_in_the_status_picker_hands_the_keyboard_to_the_list_as_after_s(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-4");
    run(&mut ui, "status");
    assert_eq!(ui.focused_id().as_deref(), Some("status-options"));

    ui.press("escape");

    assert!(!ui.has("issue-pane"));
    ui.press("j");
    ui.press("enter");
    assert!(ui.has("issue-pane"));
}

#[gpui::test]
fn palette_lead_commands_open_the_picker_their_key_opens_and_esc_returns_the_same_focus(
    cx: &mut TestAppContext,
) {
    for (typed, key, field, name) in LEADS {
        let fake = issue_world();
        let mut ui = Ui::signed_in_with(cx, &fake);
        ui.open_issue("CASE-2");
        ui.press(key);
        assert_eq!(ui.focused_id().as_deref(), Some(LIST_SEARCH), "{key}");
        let by_key = support::list_labels(&mut ui);
        ui.press("escape");
        let after_key = ui.focused_id();
        assert_eq!(after_key, Some(value_button(field)), "{key}");
        let sent = fake.requests().len();

        run(&mut ui, typed);

        assert_eq!(ui.focused_id().as_deref(), Some(LIST_SEARCH), "{typed}");
        assert_eq!(ui.label(LIST_SEARCH), copy::list_search_label(name));
        assert_eq!(support::list_labels(&mut ui), by_key, "{typed}");
        assert_eq!(ui.pane_key().as_deref(), Some("CASE-2"));
        ui.press("escape");
        assert_eq!(ui.focused_id(), after_key, "{typed}");
        assert_eq!(ui.writes(), 0, "{typed}");
        assert!(fake.requests().len() >= sent);
        ui.cx.update(|window, _| window.remove_window());
    }
}

#[gpui::test]
fn palette_a_lead_pick_writes_one_field_of_one_issue(cx: &mut TestAppContext) {
    let fake = issue_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-2");
    run(&mut ui, "priority");
    let first = support::list_labels(&mut ui)
        .into_iter()
        .find(|label| label != "None")
        .unwrap();

    support::pick_row(&mut ui, &first);
    ui.settle();

    let bodies = ui.edit_bodies();
    assert_eq!(bodies.len(), 1);
    assert_eq!(
        bodies[0]["fields"].as_object().map(serde_json::Map::len),
        Some(1)
    );
    assert!(bodies[0]["fields"]["priority"].is_object());
    assert_eq!(ui.rig.requests_of(Call::EditIssue)[0].target, "CASE-2");
}

#[gpui::test]
fn palette_a_highlighted_row_opens_its_pane_then_the_status_picker(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.press("j");
    let key = ui.selected_rows().remove(0);
    assert!(!ui.has("issue-pane"));
    let held = fake.hold_on(Call::ReadIssue, &key);

    ui.press(OPEN);
    assert_eq!(
        ui.label("palette-footer"),
        format!("Issue commands apply to {key}")
    );
    ui.type_text("status");
    ui.press("enter");

    none(ui.find(DIALOG));
    assert_eq!(ui.pane_key().as_deref(), Some(key.as_str()));
    assert_ne!(ui.focused_id().as_deref(), Some("status-options"));
    held.release();
    ui.settle();
    assert_eq!(ui.focused_id().as_deref(), Some("status-options"));
    assert_ne!(ui.option_names(), Vec::<String>::new());
}

#[gpui::test]
fn palette_a_highlighted_row_opens_its_pane_then_the_lead_picker(cx: &mut TestAppContext) {
    let fake = issue_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.press("j");
    let key = ui.selected_rows().remove(0);
    run(&mut ui, "assign");
    assert_eq!(ui.pane_key().as_deref(), Some(key.as_str()));
    assert_eq!(ui.focused_id().as_deref(), Some(LIST_SEARCH));
    assert_eq!(ui.label(LIST_SEARCH), copy::list_search_label("Assignee"));
}

#[gpui::test]
fn palette_several_ticked_backlog_rows_leave_the_highlighted_row_the_one_target(
    cx: &mut TestAppContext,
) {
    let (fake, mix) = mix_world();
    scenario::with_create_people(&fake);
    let mut ui = opened_backlog(cx, &fake);
    for key in &mix.keys[..3] {
        ui.pointer_click_id(&row_of(key));
        ui.press("x");
    }
    assert_eq!(ticked(&mut ui).len(), 3);
    let target = mix.keys[3].clone();
    ui.pointer_click_id(&row_of(&target));

    ui.press(OPEN);
    assert_eq!(
        ui.label("palette-footer"),
        format!("Issue commands apply to {target}")
    );
    ui.press("escape");
    run(&mut ui, "assign");

    assert_eq!(ui.pane_key().as_deref(), Some(target.as_str()));
    assert_eq!(ui.focused_id().as_deref(), Some(LIST_SEARCH));
    let person = support::list_labels(&mut ui)
        .into_iter()
        .find(|label| label.contains('@'))
        .unwrap();
    support::pick_row(&mut ui, &person);
    ui.settle();
    let writes = ui.rig.requests_of(Call::EditIssue);
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].target, target);
    assert_eq!(ticked(&mut ui).len(), 3);
}

#[gpui::test]
fn palette_without_an_edit_screen_field_the_command_is_not_listed(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let rig = without_edit_field(Setup::new().jira(&fake).start(), "priority");
    let mut ui = rig.open(cx);
    ui.sign_in();
    ui.open_issue("CASE-2");
    assert!(ui.has("properties"));

    let offered_now = issue_offers(&mut ui);
    assert!(
        !offered_now.contains(&"change-priority".to_owned()),
        "{offered_now:?}"
    );
    for kept in ["change-status", "assign", "set-epic", "edit-labels"] {
        assert!(offered_now.contains(&kept.to_owned()), "{kept}");
    }
    ui.press("escape");
    assert!(!ui.has("issue-pane"));
    assert_eq!(ui.selected_rows(), ["CASE-2"]);
    let offered_after = issue_offers(&mut ui);
    assert!(
        !offered_after.contains(&"change-priority".to_owned()),
        "{offered_after:?}"
    );
    assert!(offered_after.contains(&"assign".to_owned()));
}

#[gpui::test]
fn palette_a_pane_that_failed_to_read_lists_none_but_names_its_issue(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = support::failed_pane(cx, &fake, "CASE-4");

    ui.press(OPEN);

    for id in ISSUE_IDS {
        assert!(!ui.has(&option(id)), "{id}");
    }
    assert_eq!(ui.label("palette-footer"), "Issue commands apply to CASE-4");
}

#[gpui::test]
fn palette_set_epic_is_absent_for_an_epic_and_edit_labels_kept_at_every_width(
    cx: &mut TestAppContext,
) {
    let (fake, epics) = edit_world();
    let mut ui = editing(cx, &fake, &epics.full);
    let wide = issue_offers(&mut ui);
    assert!(!wide.contains(&"set-epic".to_owned()), "{wide:?}");
    for kept in ["change-status", "assign", "change-priority", "edit-labels"] {
        assert!(wide.contains(&kept.to_owned()), "{kept}");
    }

    ui.resize(720., 800.);
    let narrow = issue_offers(&mut ui);
    assert!(narrow.contains(&"edit-labels".to_owned()), "{narrow:?}");
    assert!(narrow.contains(&"assign".to_owned()));
}
