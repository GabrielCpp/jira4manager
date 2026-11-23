#![allow(clippy::unwrap_used)]

use gpui::{ClipboardItem, Role, TestAppContext};
use j4m_core::copy;
use jira_api::IssueType;
use jira_api::fake::{Call, FakeJira, scenarios};
use support::{Ui, none};

mod support;

const CALLS: [Call; 10] = [
    Call::Myself,
    Call::Projects,
    Call::CreatableTypes,
    Call::ProjectStatuses,
    Call::Search,
    Call::SearchEpics,
    Call::ReadIssue,
    Call::ReadStatus,
    Call::Transitions,
    Call::RunTransition,
];

fn counts(ui: &Ui<'_>) -> Vec<usize> {
    CALLS
        .iter()
        .map(|call| ui.rig.requests_of(*call).len())
        .collect()
}

fn chip(ui: &mut Ui<'_>, name: &str) -> String {
    ui.within("issues-filters")
        .into_iter()
        .find(|node| node.id.starts_with("issues-type-") && node.label == name)
        .unwrap_or_else(|| panic!("expected a chip named {name}"))
        .id
}

fn choose(ui: &mut Ui<'_>, name: &str) {
    let id = chip(ui, name);
    ui.click(&id);
}

fn sorted(mut keys: Vec<String>) -> Vec<String> {
    keys.sort();
    keys
}

fn all_case_rows() -> Vec<String> {
    [
        "CASE-1", "CASE-2", "CASE-3", "CASE-4", "CASE-5", "CASE-7", "CASE-8",
    ]
    .map(String::from)
    .to_vec()
}

fn chips(ui: &mut Ui<'_>) -> Vec<(String, bool)> {
    ui.by_role("issues-filters", Role::Button)
        .into_iter()
        .filter(|node| node.id.starts_with("issues-type-"))
        .map(|node| (node.label, node.selected))
        .collect()
}

#[gpui::test]
fn filters_bar_offers_the_standard_types_in_jira_order_with_all_types_selected(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in(cx);
    assert_eq!(
        chips(&mut ui),
        [
            ("All types".to_string(), true),
            ("Bug".to_string(), false),
            ("Story".to_string(), false),
            ("Task".to_string(), false),
        ]
    );
    assert_eq!(ui.node("issues-type-all").role, Role::Button);
    for absent in ["Epic", "Sub-task"] {
        assert!(ui.ids_labelled(absent).is_empty(), "{absent} is offered");
    }
}

#[gpui::test]
fn filters_each_project_shows_its_own_types(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.offer_only("CASE1", &["Story"]);
    fake.with_world(|world| {
        world.add_issue("CASE1", "Bug", "Portal login fails", "Backlog", "High");
        world.add_issue("CASE1", "Task", "Tidy the portal copy", "Backlog", "Low");
    });
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CASE1");
    let names: Vec<String> = chips(&mut ui).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["All types", "Story"]);
    assert!(ui.node("issues-type-all").selected);
}

#[gpui::test]
fn filters_offered_types_are_chips_in_their_own_names_and_nothing_is_fetched(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let kinds = ["Bug", "incident", "2nd line"]
        .iter()
        .enumerate()
        .map(|(at, name)| IssueType {
            id: format!("{}", 9000 + at),
            name: (*name).to_string(),
            hierarchy_level: Some(0),
            subtask: false,
        })
        .collect();
    fake.offer_types("CASE", kinds);
    let mut ui = Ui::signed_in_with(cx, &fake);
    let after_open = counts(&ui);
    let names: Vec<String> = chips(&mut ui).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["All types", "Bug", "incident", "2nd line"]);
    let letters: Vec<String> = ui
        .within("issues-filters")
        .into_iter()
        .filter(|node| node.id.starts_with("issues-letter-"))
        .map(|node| node.label)
        .collect();
    assert_eq!(letters, ["A", "B", "I", "2"]);
    ui.redraw();
    assert_eq!(counts(&ui), after_open);
}

#[gpui::test]
fn filters_choosing_a_type_narrows_the_list_and_the_count(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    choose(&mut ui, "Bug");
    assert_eq!(ui.rows(), ["CASE-5"]);
    assert_eq!(ui.label("issues-count"), "1 issue");
    let selected: Vec<String> = chips(&mut ui)
        .into_iter()
        .filter(|(_, selected)| *selected)
        .map(|(name, _)| name)
        .collect();
    assert_eq!(selected, ["Bug"]);
    choose(&mut ui, "Task");
    assert_eq!(sorted(ui.rows()), ["CASE-1", "CASE-3", "CASE-8"]);
    choose(&mut ui, "All types");
    assert_eq!(sorted(ui.rows()), all_case_rows());
}

#[gpui::test]
fn filters_a_type_with_no_loaded_issue_is_still_offered_and_shows_filtered_empty(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| world.issues.retain(|issue| issue.issue_type != "Bug"));
    let mut ui = Ui::signed_in_with(cx, &fake);
    choose(&mut ui, "Bug");
    let bug = chip(&mut ui, "Bug");
    assert!(ui.node(&bug).selected);
    assert_eq!(ui.label("issues-no-match"), copy::NO_MATCH);
    assert_eq!(ui.label("issues-no-match-hint"), copy::NO_MATCH_HINT);
    assert_eq!(ui.label("issues-no-match-clear"), copy::CLEAR_FILTERS);
    none(ui.rows());
}

#[gpui::test]
fn filters_the_box_carries_its_label_and_the_slash_hint(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let node = ui.node("issues-filter-text");
    assert_eq!(node.label, copy::FILTER_PLACEHOLDER);
    assert_eq!(node.role, Role::TextInput);
    assert_eq!(ui.filter_placeholder(), copy::FILTER_PLACEHOLDER);
    assert_eq!(ui.filter_value(), "");
    assert_eq!(ui.node("issues-filter-hint").label, "/");
}

#[gpui::test]
fn filters_slash_from_the_list_focuses_the_box_and_types_nothing(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.press("j");
    ui.press("/");
    assert_eq!(ui.focused_id().as_deref(), Some("issues-filter-text"));
    assert_eq!(ui.filter_value(), "");
    assert_eq!(ui.rows().len(), 7);
}

#[gpui::test]
fn filters_slash_from_a_chip_focuses_the_box(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let bug = chip(&mut ui, "Bug");
    ui.tab_to(&bug);
    assert_eq!(ui.focused_id().as_deref(), Some(bug.as_str()));
    ui.press("/");
    assert_eq!(ui.focused_id().as_deref(), Some("issues-filter-text"));
    assert_eq!(ui.filter_value(), "");
}

#[gpui::test]
fn filters_slash_and_the_list_keys_type_themselves_in_the_box(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.focus_filter();
    ui.type_text("a");
    ui.press("/");
    assert_eq!(ui.filter_value(), "a/");
    assert_eq!(ui.focused_id().as_deref(), Some("issues-filter-text"));
    ui.type_text("jk");
    assert_eq!(ui.filter_value(), "a/jk");
    assert_eq!(ui.selected_rows().len(), 0);
}

#[gpui::test]
fn filters_escape_in_the_box_moves_focus_to_the_list_and_keeps_text_and_pane(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in(cx);
    ui.open_issue("CASE-3");
    ui.filter_typing("arch");
    assert_eq!(ui.rows(), ["CASE-3"]);
    ui.press("escape");
    assert_eq!(ui.focused_id().as_deref(), Some("issue-list"));
    assert_eq!(ui.filter_value(), "arch");
    assert_eq!(ui.pane_key().as_deref(), Some("CASE-3"));
    ui.press("tab");
    assert_eq!(
        ui.focused_id().as_deref(),
        Some("group-to-do-to-do"),
        "the next tab reaches the first group header"
    );
}

#[gpui::test]
fn filters_blank_only_text_is_no_filter_and_the_box_keeps_the_blanks(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.filter_typing("   ");
    assert_eq!(ui.filter_value(), "   ");
    assert_eq!(sorted(ui.rows()), all_case_rows());
    assert!(!ui.has("issues-clear-filters"));
}

#[gpui::test]
fn filters_each_keystroke_narrows_the_list_and_the_box_keeps_focus_and_caret(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in(cx);
    ui.focus_filter();
    let mut expected = Vec::new();
    for (typed, rows) in [("a", 7), ("at", 1), ("att", 1), ("atta", 1)] {
        let next = &typed[typed.len() - 1..];
        ui.type_text(next);
        expected.push(typed.to_string());
        assert_eq!(ui.filter_value(), typed);
        assert_eq!(ui.focused_id().as_deref(), Some("issues-filter-text"));
        assert_eq!(ui.rows().len(), rows, "after {typed:?}");
    }
    assert_eq!(ui.rows(), ["CASE-5"]);
}

#[gpui::test]
fn filters_a_collapsed_group_stays_collapsed_through_the_filters(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.click("group-in-progress-in-progress");
    assert_eq!(ui.rows_in("group-in-progress-in-progress").len(), 0);
    ui.filter_typing("checklist");
    assert_eq!(ui.rows(), ["CASE-1"]);
    assert!(!ui.has("group-in-progress-in-progress"));
    ui.click("issues-clear-filters");
    assert!(
        ui.node("group-in-progress-in-progress")
            .label
            .ends_with("collapsed")
    );
    assert_eq!(ui.rows_in("group-in-progress-in-progress").len(), 0);
    assert_eq!(ui.rows_in("group-to-do-to-do").len(), 4);
}

#[gpui::test]
fn filters_show_done_keeps_the_filters_and_narrows_the_done_issues(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    choose(&mut ui, "Task");
    ui.filter_typing("e");
    let before = ui.rows();
    ui.click("issues-show-done");
    assert!(ui.rows().contains(&"CASE-6".to_string()), "{:?}", ui.rows());
    let task = chip(&mut ui, "Task");
    assert!(ui.node(&task).selected);
    assert_eq!(ui.filter_value(), "e");
    ui.click("issues-show-done");
    assert_eq!(ui.rows(), before);
    assert_eq!(ui.filter_value(), "e");
}

#[gpui::test]
fn filters_clear_shows_only_while_a_filter_is_active(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    assert!(!ui.has("issues-clear-filters"));
    choose(&mut ui, "Bug");
    assert_eq!(ui.label("issues-clear-filters"), copy::CLEAR_FILTERS);
    choose(&mut ui, "All types");
    assert!(!ui.has("issues-clear-filters"));
    ui.filter_typing("x");
    assert!(ui.has("issues-clear-filters"));
    ui.press("backspace");
    assert_eq!(ui.filter_value(), "");
    assert!(!ui.has("issues-clear-filters"));
}

#[gpui::test]
fn filters_clear_restores_everything_but_show_done_and_focuses_the_list(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.click("issues-show-done");
    choose(&mut ui, "Bug");
    ui.filter_typing("attach");
    assert_eq!(ui.rows(), ["CASE-5"]);
    ui.click("issues-clear-filters");
    assert!(ui.node("issues-type-all").selected);
    assert_eq!(ui.filter_value(), "");
    assert!(ui.node("issues-show-done").selected);
    assert!(!ui.has("issues-clear-filters"));
    assert_eq!(ui.rows().len(), 8);
    assert_eq!(ui.focused_id().as_deref(), Some("issue-list"));
}

#[gpui::test]
fn filters_the_filtered_empty_button_clears_and_focuses_the_list(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.filter_typing("zzzz");
    assert_eq!(ui.label("issues-no-match"), copy::NO_MATCH);
    assert!(!ui.has("issues-empty"));
    ui.click("issues-no-match-clear");
    assert_eq!(sorted(ui.rows()), all_case_rows());
    assert_eq!(ui.filter_value(), "");
    assert!(!ui.has("issues-no-match"));
    assert_eq!(ui.focused_id().as_deref(), Some("issue-list"));
}

#[gpui::test]
fn filters_an_empty_project_shows_the_empty_message_never_filtered_empty(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::with_project_without_open_issues(&fake);
    let mut ui = Ui::signed_in_with(cx, &fake);
    choose(&mut ui, "Bug");
    assert!(ui.has("issues-empty"));
    assert!(ui.has("issues-new"));
    assert!(!ui.has("issues-no-match"));
}

#[gpui::test]
fn filters_a_project_switch_clears_them_and_nothing_is_saved(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    choose(&mut ui, "Bug");
    ui.filter_typing("attach");
    ui.click("project-CASE1");
    assert!(ui.node("issues-type-all").selected);
    assert_eq!(ui.filter_value(), "");
    assert!(!ui.has("issues-clear-filters"));
    ui.click("project-CASE");
    assert!(ui.node("issues-type-all").selected);
    assert_eq!(ui.filter_value(), "");
    assert_eq!(sorted(ui.rows()), all_case_rows());
    let saved = ui.rig.config.current();
    assert!(
        !format!("{saved:?}").to_lowercase().contains("attach"),
        "{saved:?}"
    );
}

#[gpui::test]
fn filters_are_disabled_under_the_skeleton_and_slash_does_nothing(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::Search);
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert!(ui.node("issues-type-all").disabled);
    assert!(ui.node("issues-filter-text").disabled);
    assert!(!ui.has("issues-clear-filters"));
    let before = ui.focused_id();
    ui.press("/");
    assert_eq!(ui.focused_id(), before);
    assert_eq!(ui.filter_value(), "");
    let order = ui.tab_stops(8);
    assert!(
        !order.contains(&Some("issues-type-all".to_string())),
        "{order:?}"
    );
    assert!(
        !order.contains(&Some("issues-filter-text".to_string())),
        "{order:?}"
    );
    held.release();
    ui.await_rows(7);
    assert!(!ui.node("issues-type-all").disabled);
    assert!(!ui.node("issues-filter-text").disabled);
}

#[gpui::test]
fn filters_are_disabled_under_the_load_error_and_return_with_try_again(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::Search, 503);
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert!(ui.has("issues-error"));
    assert!(ui.node("issues-type-all").disabled);
    assert!(ui.node("issues-filter-text").disabled);
    ui.press("/");
    assert_ne!(ui.focused_id().as_deref(), Some("issues-filter-text"));
    ui.click("issues-retry");
    assert!(!ui.node("issues-filter-text").disabled);
}

#[gpui::test]
fn filters_stay_operable_under_the_show_done_banner(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    let held = fake.hold(Call::Search);
    ui.click_without_settling("issues-show-done");
    ui.redraw();
    choose(&mut ui, "Task");
    ui.filter_typing("e");
    assert!(!ui.node("issues-clear-filters").disabled);
    assert!(!ui.node("issues-filter-text").disabled);
    held.release();
    ui.settle();
}

#[gpui::test]
fn filters_no_change_sends_a_request(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let before = counts(&ui);
    for name in ["Bug", "Story", "Task", "All types"] {
        choose(&mut ui, name);
        assert_eq!(counts(&ui), before, "after choosing {name}");
    }
    ui.focus_filter();
    for text in ["c", "a", "s", "e"] {
        ui.type_text(text);
        assert_eq!(counts(&ui), before, "after typing {text:?}");
    }
    for _ in 0..4 {
        ui.press("backspace");
    }
    choose(&mut ui, "Bug");
    ui.click("issues-clear-filters");
    assert_eq!(counts(&ui), before);
}

#[gpui::test]
fn filters_every_control_has_a_role_a_label_and_one_id(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    choose(&mut ui, "Bug");
    let nodes = ui.within("issues-filters");
    let mut ids: Vec<String> = nodes.iter().map(|node| node.id.clone()).collect();
    ids.sort();
    let mut unique = ids.clone();
    unique.dedup();
    assert_eq!(ids, unique);
    for id in [
        "issues-type-all",
        "issues-filter-text",
        "issues-clear-filters",
    ] {
        let node = ui.node(id);
        assert_ne!(node.label.len(), 0, "{id} has no label");
    }
    assert_eq!(ui.node("issues-clear-filters").role, Role::Button);
    let bug = chip(&mut ui, "Bug");
    assert!(ui.node(&bug).selected);
    assert!(!ui.node("issues-type-all").selected);
}

#[gpui::test]
fn filters_pasted_newlines_become_blanks_and_case_folds_by_unicode(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| {
        world.add_issue("CASE", "Task", "Été", "To Do", "Low");
    });
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.focus_filter();
    ui.cx
        .write_to_clipboard(ClipboardItem::new_string("login\nfails".to_string()));
    ui.press("ctrl-v");
    assert_eq!(ui.filter_value(), "login fails");
    assert_eq!(ui.rows().len(), 0);
    ui.press("ctrl-a");
    ui.type_text("ÉTÉ");
    assert_eq!(ui.rows(), ["CASE-9"]);
}

const OPEN_ECHO: &str = "project = CASE AND issuetype in standardIssueTypes() AND statusCategory != Done ORDER BY priority DESC, updated DESC";

#[gpui::test]
fn filters_tab_reaches_the_count_after_the_list_and_focus_opens_its_tooltip(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in(cx);
    assert!(!ui.has("issues-count-jql"));
    let order = ui.tab_stops(40);
    let at = |id: &str| order.iter().position(|stop| stop.as_deref() == Some(id));
    let count = at("issues-count").expect("the count is a tab stop");
    assert!(count > at("issues-filter-text").unwrap());
    assert!(count > at("issue-list").unwrap());
    assert_eq!(ui.focused_id().as_deref(), order[39].as_deref());
    ui.tab_to("issues-count");
    assert_eq!(ui.node("issues-count-jql").label, OPEN_ECHO);
    assert_eq!(ui.node("issues-count-jql").role, Role::Tooltip);
}

#[gpui::test]
fn filters_hover_opens_the_tooltip_and_leaving_closes_it(cx: &mut TestAppContext) {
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
fn filters_the_tooltip_changes_live_and_sends_only_the_show_done_read(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.tab_to("issues-count");
    let before = counts(&ui);
    choose(&mut ui, "Bug");
    assert_eq!(
        ui.node("issues-count-jql").label,
        "project = CASE AND issuetype = Bug AND statusCategory != Done ORDER BY priority DESC, updated DESC"
    );
    assert_eq!(counts(&ui), before);
    ui.click("issues-show-done");
    assert_eq!(
        ui.node("issues-count-jql").label,
        "project = CASE AND issuetype = Bug AND (statusCategory != Done OR (statusCategory = Done AND updated >= -30d)) ORDER BY priority DESC, updated DESC"
    );
    let after = counts(&ui);
    let search = CALLS.iter().position(|call| *call == Call::Search).unwrap();
    for (at, (was, now)) in before.iter().zip(&after).enumerate() {
        if at == search {
            assert!(now > was, "the Show done read went missing");
        } else {
            assert_eq!(now, was, "{:?}", CALLS[at]);
        }
    }
}

#[gpui::test]
fn filters_escape_closes_the_tooltip_keeps_focus_and_the_pane_and_it_reopens_on_return(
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
fn filters_the_tooltip_closes_when_focus_leaves_the_count(cx: &mut TestAppContext) {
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
fn filters_slash_from_the_count_closes_the_tooltip_and_focuses_the_box(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.tab_to("issues-count");
    assert!(ui.has("issues-count-jql"));
    ui.press("/");
    assert_eq!(ui.focused_id().as_deref(), Some("issues-filter-text"));
    assert!(!ui.has("issues-count-jql"));
    assert_eq!(ui.filter_value(), "");
}

#[gpui::test]
fn filters_the_tooltip_shows_at_no_other_time(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    choose(&mut ui, "Bug");
    ui.filter_typing("att");
    ui.click("issues-show-done");
    ui.press("escape");
    assert!(!ui.has("issues-count-jql"));
}
