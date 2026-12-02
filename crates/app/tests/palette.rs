#![allow(clippy::unwrap_used)]

use gpui::{AppContext as _, Role, TestAppContext};
use gpui_component::theme::{Theme, ThemeMode};
use j4m_core::copy;
use jira_api::fake::{FakeJira, scenarios};
use support::board::{
    await_backlog, await_loaded, card, column_body, menu_open, mix_world, opened_backlog, row_of,
    signed_in_to_board, ticked,
};
use support::{Ui, none};

mod support;

const OPEN: &str = "ctrl-k";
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

fn search_text(ui: &mut Ui<'_>) -> String {
    let state = ui
        .cx
        .read_entity(&ui.shell, |shell, _| shell.palette_search().clone());
    ui.cx
        .read_entity(&state, |state, _| state.value().to_string())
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
    assert_eq!(search_text(&mut ui), "cjmx");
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
    assert_eq!(search_text(&mut ui), "zzq");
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
    ui.type_text("e");
    assert_eq!(ui.filter_value(), "e");
}

#[gpui::test]
fn palette_clear_filters_is_listed_only_while_a_filter_is_on(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    assert!(!offered(&mut ui).contains(&"clear-filters".to_owned()));
    let task = ui.chip("Task");
    ui.click(&task);
    assert!(offered(&mut ui).contains(&"clear-filters".to_owned()));
    run(&mut ui, "clear");
    assert!(!ui.node(&task).selected);
    assert!(!offered(&mut ui).contains(&"clear-filters".to_owned()));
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
fn palette_is_inert_over_an_open_pill_list(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.click("issues-pill-label");
    let values = |ui: &mut Ui<'_>| {
        ui.within("issues-filters")
            .into_iter()
            .filter(|node| node.id.starts_with("issues-pill-label-value-"))
            .count()
    };
    assert!(values(&mut ui) > 0);
    ui.press(OPEN);
    none(ui.find(DIALOG));
    assert!(values(&mut ui) > 0);
}

#[gpui::test]
fn palette_is_inert_during_a_card_drag(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let first = scenarios::card_move_rank(&fake)[0].clone();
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
fn palette_over_the_filter_box_keeps_its_text_and_gives_focus_back(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.focus_filter();
    ui.type_text("ab");
    ui.press(OPEN);
    ui.type_text("zz");
    ui.press("escape");
    assert_eq!(ui.filter_value(), "ab");
    assert_eq!(ui.focused_id().as_deref(), Some("issues-filter-text"));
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
