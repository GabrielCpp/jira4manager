#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use j4m_core::copy;
use jira_api::local_jira::{Call, FakeJira};
use support::{Ui, none};

mod support;

const OPEN_ECHO: &str = "project = CASE AND issuetype in standardIssueTypes() AND statusCategory != Done ORDER BY priority DESC, updated DESC";

fn counts(ui: &Ui<'_>) -> Vec<usize> {
    Call::ALL
        .iter()
        .map(|call| ui.rig.requests_of(*call).len())
        .collect()
}

fn options(ui: &mut Ui<'_>) -> Vec<(String, bool)> {
    ui.type_options()
        .into_iter()
        .map(|node| (node.label, node.selected))
        .collect()
}

#[gpui::test]
fn the_bar_offers_the_text_box_the_six_pickers_and_the_switch_and_nothing_else(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in(cx);

    let mut ids: Vec<String> = ui
        .within("issues-filters")
        .into_iter()
        .map(|node| node.id)
        .collect();
    ids.sort();

    assert_eq!(
        ids,
        [
            "issues-assignee",
            "issues-epic",
            "issues-filter-text",
            "issues-filters",
            "issues-label",
            "issues-priority",
            "issues-show-done",
            "issues-status",
            "issues-type"
        ]
    );
    assert_eq!(ui.label("issues-type"), copy::TYPE_BUTTON);
    assert_eq!(ui.node("issues-type").role, Role::Button);
    assert_eq!(ui.node("issues-type").expanded, Some(false));
    assert_eq!(ui.label("issues-show-done"), "Show done issues");
    for gone in ["issues-pill-epic", "issues-type-all"] {
        none(ui.find(gone));
    }
}

#[gpui::test]
fn the_button_opens_the_types_in_jira_order_and_marks_itself_open(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);

    ui.click("issues-type");

    assert_eq!(
        options(&mut ui),
        [
            ("Bug".to_string(), false),
            ("Story".to_string(), false),
            ("Task".to_string(), false)
        ]
    );
    let button = ui.node("issues-type");
    assert_eq!(button.expanded, Some(true));
    assert_eq!(button.toggled, Some(true));
    let list = ui.node("issues-type-options");
    assert_eq!(list.role, Role::ListBox);
    assert!(list.multiselectable);
    for option in ui.type_options() {
        assert_eq!(option.role, Role::ListBoxOption, "{}", option.id);
    }
    let bug = ui.type_option("Bug");
    assert_eq!(ui.label(&bug), "Bug");
    for absent in ["Epic", "Sub-task"] {
        assert!(!options(&mut ui).iter().any(|(name, _)| name == absent));
    }
}

#[gpui::test]
fn escape_closes_the_list_and_returns_focus_to_the_button(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.click("issues-type");
    let bug = ui.type_option("Bug");
    ui.focus_node(&bug);

    ui.press("escape");

    assert!(!ui.has("issues-type-options"));
    assert_eq!(ui.focused_id().as_deref(), Some("issues-type"));
    assert_eq!(ui.node("issues-type").expanded, Some(false));
}

#[gpui::test]
fn a_click_outside_closes_the_list_and_leaves_focus_alone(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.click("issues-type");
    ui.focus_node("issue-list");

    ui.pointer_click("issues-indicator");

    assert!(!ui.has("issues-type-options"));
    assert_ne!(ui.focused_id().as_deref(), Some("issues-type"));
}

#[gpui::test]
fn down_and_up_move_focus_between_the_options_and_enter_and_space_tick(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.focus_node("issues-type");
    ui.activate("enter");
    let [bug, story, task] = ["Bug", "Story", "Task"].map(|name| ui.type_option(name));

    ui.press("down");
    assert_eq!(ui.focused_id().as_deref(), Some(bug.as_str()));
    ui.press("down");
    assert_eq!(ui.focused_id().as_deref(), Some(story.as_str()));
    ui.press("down");
    ui.press("down");
    assert_eq!(ui.focused_id().as_deref(), Some(task.as_str()));
    ui.press("up");
    assert_eq!(ui.focused_id().as_deref(), Some(story.as_str()));

    ui.activate("enter");
    assert!(ui.node(&story).selected);
    ui.activate("space");
    assert!(!ui.node(&story).selected);
    ui.press("escape");
    assert_eq!(ui.focused_id().as_deref(), Some("issues-type"));
}

#[gpui::test]
fn a_tick_waits_for_the_pause_then_narrows_the_list_and_the_button_names_the_types(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    let all = ui.rows();
    ui.click("issues-type");
    let before = counts(&ui);
    let bug = ui.type_option("Bug");

    ui.click(&bug);

    assert!(ui.node(&bug).selected);
    assert_eq!(ui.label(&bug), "Bug");
    assert_eq!(ui.label("issues-type"), "Type: Bug");
    assert_eq!(counts(&ui), before);
    assert_eq!(ui.rows(), all);
    let held = fake.hold(Call::SearchOpen);
    ui.advance(j4m_core::PAUSE);
    assert_eq!(ui.label("issues-count"), copy::FILTERING);
    assert!(ui.node("issues-lists").pending);
    held.release();
    ui.settle();

    assert!(ui.rows().len() < all.len());
    assert!(!ui.node("issues-lists").pending);
    assert_eq!(ui.label("issues-type-clear"), "Remove Type filter");
}

#[gpui::test]
fn remove_type_filter_restores_the_rows_and_focuses_the_button(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let all = ui.rows();
    ui.tick_type("Bug");
    assert!(ui.rows().len() < all.len());

    ui.click("issues-type-clear");
    ui.advance(j4m_core::PAUSE);
    ui.settle();

    assert_eq!(ui.rows().len(), all.len());
    assert!(!ui.has("issues-type-clear"));
    assert_eq!(ui.label("issues-type"), copy::TYPE_BUTTON);
    assert_eq!(ui.focused_id().as_deref(), Some("issues-type"));
}

#[gpui::test]
fn the_button_is_disabled_under_the_skeleton_and_slash_does_nothing(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::ProjectStatuses);
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert!(ui.node("issues-type").disabled);
    let before = ui.focused_id();

    ui.press("/");

    assert_eq!(ui.focused_id(), before);
    held.release();
    ui.await_rows(7);
    assert!(!ui.node("issues-type").disabled);
}

#[gpui::test]
fn slash_focuses_the_text_box(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);

    ui.press("/");

    assert_eq!(ui.focused_id().as_deref(), Some("issues-filter-text"));
}

#[gpui::test]
fn tab_reaches_the_count_after_the_list_and_focus_opens_its_tooltip(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    assert!(!ui.has("issues-count-jql"));
    let order = ui.tab_stops(40);
    let at = |id: &str| order.iter().position(|stop| stop.as_deref() == Some(id));
    let count = at("issues-count").expect("the count is a tab stop");
    assert!(count > at("issues-type").unwrap());
    assert!(count > at("issue-list").unwrap());
    ui.tab_to("issues-count");
    assert_eq!(ui.node("issues-count-jql").label, OPEN_ECHO);
    assert_eq!(ui.node("issues-count-jql").role, Role::Tooltip);
}

#[gpui::test]
fn hover_opens_the_tooltip_and_leaving_closes_it(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.hover("issues-count");
    assert_eq!(ui.node("issues-count-jql").label, OPEN_ECHO);
    ui.leave();
    assert!(!ui.has("issues-count-jql"));
    ui.tab_to("issues-count");
    ui.hover("issues-count");
    ui.leave();
    assert!(ui.has("issues-count-jql"));
}

#[gpui::test]
fn the_tooltip_follows_the_answer_on_screen(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.tick_type("Bug");
    ui.tab_to("issues-count");
    assert_eq!(
        ui.node("issues-count-jql").label,
        "project = CASE AND issuetype = \"Bug\" AND statusCategory != Done ORDER BY priority DESC, updated DESC"
    );
    let before = counts(&ui);
    ui.click("issues-show-done");
    assert_eq!(
        ui.node("issues-count-jql").label,
        "project = CASE AND issuetype = \"Bug\" AND (statusCategory != Done OR (statusCategory = Done AND updated >= -30d)) ORDER BY priority DESC, updated DESC"
    );
    let search = Call::ALL
        .iter()
        .position(|call| *call == Call::Search)
        .unwrap();
    for (at, (was, now)) in before.iter().zip(counts(&ui)).enumerate() {
        let expected = if at == search { was + 1 } else { *was };
        assert_eq!(now, expected, "{:?}", Call::ALL[at]);
    }
}

#[gpui::test]
fn escape_closes_the_tooltip_keeps_focus_and_the_pane_and_it_reopens_on_return(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in(cx);
    ui.open_issue("CASE-3");
    ui.tab_to("issues-count");
    assert!(ui.has("issues-count-jql"));
    ui.press("escape");
    assert!(!ui.has("issues-count-jql"));
    assert_eq!(ui.focused_id().as_deref(), Some("issues-count"));
    assert_eq!(ui.pane_key().as_deref(), Some("CASE-3"));
    ui.press("tab");
    ui.tab_to("issues-count");
    assert!(ui.has("issues-count-jql"));
}

#[gpui::test]
fn the_tooltip_closes_when_focus_leaves_the_count(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.tab_to("issues-count");
    assert!(ui.has("issues-count-jql"));
    ui.press("tab");
    assert_ne!(ui.focused_id().as_deref(), Some("issues-count"));
    assert!(!ui.has("issues-count-jql"));
    ui.press("shift-tab");
    assert_eq!(ui.focused_id().as_deref(), Some("issues-count"));
    assert!(ui.has("issues-count-jql"));
    ui.press("shift-tab");
    assert!(!ui.has("issues-count-jql"));
}

#[gpui::test]
fn slash_from_the_count_closes_the_tooltip_and_focuses_the_text_box(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.tab_to("issues-count");
    assert!(ui.has("issues-count-jql"));
    ui.press("/");
    assert_eq!(ui.focused_id().as_deref(), Some("issues-filter-text"));
    assert!(!ui.has("issues-count-jql"));
}

#[gpui::test]
fn the_tooltip_shows_at_no_other_time(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.tick_type("Bug");
    ui.click("issues-show-done");
    ui.press("escape");
    assert!(!ui.has("issues-count-jql"));
}
