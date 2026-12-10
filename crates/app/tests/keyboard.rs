#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use j4m_core::test_support::jira_with_open_issues;
use support::Ui;

mod support;

fn ids(items: &[&str]) -> Vec<Option<String>> {
    items.iter().map(|id| Some((*id).to_string())).collect()
}

#[gpui::test]
fn keyboard_tab_reaches_every_project_switch_group_header_and_issue_row(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let mut expected = ui.ids_of("sidebar", Role::ListItem);
    assert_eq!(
        expected[..3],
        ["project-CASE", "project-CASE-issues", "project-CASE-epics"]
    );
    expected.push("sign-out".to_string());
    expected.push("refresh".to_string());
    expected.push("issues-show-done".to_string());
    expected.push("issues-new-issue".to_string());
    expected.extend(
        [
            "issues-type-all",
            "issues-type-10100",
            "issues-type-10101",
            "issues-type-10102",
            "issues-pill-epic",
            "issues-pill-label",
            "issues-pill-assignee",
            "issues-pill-priority",
            "issues-pill-status",
            "issues-filter-text",
            "issue-list",
        ]
        .map(String::from),
    );
    for group in ui.groups() {
        expected.push(group.clone());
        expected.extend(
            ui.rows_in(&group)
                .into_iter()
                .map(|key| format!("issue-{key}")),
        );
    }
    let order: Vec<&str> = expected.iter().map(String::as_str).collect();
    assert_eq!(ui.tab_stops(order.len()), ids(&order));
}

#[gpui::test]
fn keyboard_tab_goes_from_the_list_to_the_pane_controls(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.open_issue("CASE-3");
    let last = ui.rows().pop().unwrap();
    ui.tab_to(&format!("issue-{last}"));
    for id in ["pane-header", "pane-open-in-browser"] {
        ui.press("tab");
        assert_eq!(ui.focused_id().as_deref(), Some(id));
    }
    ui.press("tab");
    assert_eq!(ui.focused_id().as_deref(), Some("pane-close"));
}

#[gpui::test]
fn keyboard_enter_on_a_focused_project_row_loads_it(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.tab_to("project-CASE1");
    ui.activate("enter");
    assert_eq!(ui.current_projects(), ["CASE1"]);
    assert_eq!(ui.rows(), ["CASE1-1"]);
}

#[gpui::test]
fn keyboard_enter_on_a_focused_issue_row_opens_the_pane(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.tab_to("issue-CASE-3");
    ui.activate("enter");
    assert_eq!(ui.selected_rows(), ["CASE-3"]);
    assert!(ui.has("issue-pane"));
}

#[gpui::test]
fn keyboard_space_on_a_focused_issue_row_opens_the_pane(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.tab_to("issue-CASE-4");
    ui.activate("space");
    assert_eq!(ui.selected_rows(), ["CASE-4"]);
    assert!(ui.has("issue-pane"));
}

#[gpui::test]
fn keyboard_space_on_a_focused_project_row_switches_to_it(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.tab_to("project-OPS");
    ui.activate("space");
    assert_eq!(ui.current_projects(), ["OPS"]);
}

#[gpui::test]
fn keyboard_arrows_do_not_move_between_project_rows(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.tab_to("project-CASE");
    ui.press("down");
    assert_eq!(ui.focused_id().as_deref(), Some("project-CASE"));
    ui.press("up");
    assert_eq!(ui.focused_id().as_deref(), Some("project-CASE"));
    assert_eq!(ui.current_projects(), ["CASE"]);
}

#[gpui::test]
fn keyboard_enter_and_space_open_a_row_that_arrived_on_a_later_page(cx: &mut TestAppContext) {
    let fake = jira_with_open_issues("CASE", 102);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.await_rows(102);
    let rows = ui.loaded_rows();
    ui.scroll_to_end();
    let enter = format!("issue-{}", rows[100]);
    ui.tab_to(&enter);
    ui.activate("enter");
    assert_eq!(ui.selected_rows(), [rows[100].clone()]);
    assert!(ui.has("issue-pane"));
    let space = format!("issue-{}", rows[101]);
    ui.tab_to(&space);
    ui.activate("space");
    assert_eq!(ui.selected_rows(), [rows[101].clone()]);
    assert!(ui.has("issue-pane"));
}
