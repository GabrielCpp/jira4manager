#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use j4m_core::copy;
use j4m_core::snapshot::Category;
use j4m_core::test_support::jira_with_open_issues;
use jira_api::local_jira::{Call, FakeGroup, FakeJira};
use jira_api::scenario;
use jira_api::world::MANAGER_ID;
use support::{Ui, none};

mod support;

#[gpui::test]
fn grouped_header_shows_the_name_count_icon_and_expanded_state(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let header = ui.node("group-in-progress-in-progress");
    assert_eq!(header.role, Role::Button);
    assert_eq!(header.label, "In progress, 3 issues, expanded");
    let icon = ui.node("group-in-progress-in-progress-icon");
    assert_eq!(icon.label, copy::category_label(Category::InProgress));
    assert_eq!(
        ui.label("group-to-do-to-do-icon"),
        copy::category_label(Category::ToDo)
    );
    assert_eq!(
        ui.rows_in("group-in-progress-in-progress"),
        ["CASE-2", "CASE-4", "CASE-8"]
    );
    assert!(ui.row_label("CASE-4").ends_with(" In Review"));
}

#[gpui::test]
fn grouped_unlisted_status_sits_in_the_group_of_its_category(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenario::with_unlisted_status(&fake, "CASE", "Blocked");
    let blocked = fake.with_world(|world| {
        world
            .issues
            .iter()
            .find(|issue| issue.status == "Blocked")
            .map(|issue| issue.key.clone())
            .unwrap()
    });
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("issues-show-done");
    assert_eq!(
        ui.groups(),
        [
            "group-in-progress-in-progress",
            "group-to-do-to-do",
            "group-done-done"
        ]
    );
    assert!(
        ui.rows_in("group-in-progress-in-progress")
            .contains(&blocked),
        "{blocked} is not in the In progress group"
    );
    assert!(ui.row_label(&blocked).ends_with(" Blocked"));
}

#[gpui::test]
fn grouped_backlog_and_to_do_are_one_to_do_group(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| {
        let _ = world.add_issue("CASE1", "Task", "Triage the portal inbox", "To Do", "Low");
    });
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CASE1");
    let labels = ui.group_labels();
    assert_eq!(labels, ["To do, 2 issues, expanded"]);
    for id in ui.groups() {
        assert_eq!(
            ui.label(&format!("{id}-icon")),
            copy::category_label(Category::ToDo)
        );
    }
}

#[gpui::test]
fn grouped_row_shows_labels_epic_chip_avatar_and_age(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let epic = fake.with_world(|world| {
        let epic = world.add_issue("CASE", "Epic", "Case intake overhaul", "To Do", "Medium");
        let issue = world.issue_mut("CASE-4").unwrap();
        issue.labels = vec!["alpha".into(), "beta".into(), "gamma".into()];
        issue.parent = Some(epic.clone());
        issue.assignee = Some(MANAGER_ID.to_owned());
        epic
    });
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert_eq!(
        ui.row_label("CASE-4"),
        "CASE-4 Route cases to the review queue In Review"
    );
    assert_eq!(ui.label("issue-CASE-4-label-0"), "Filter by label alpha");
    assert_eq!(ui.label("issue-CASE-4-label-1"), "Filter by label beta");
    assert!(!ui.has("issue-CASE-4-label-2"));
    let chip = ui.node("issue-CASE-4-epic");
    assert_eq!(chip.role, Role::Button);
    assert_eq!(chip.label, copy::open_epic_label(&epic));
    assert_eq!(
        chip.description,
        Some(format!("{epic} Case intake overhaul"))
    );
    let avatar = ui.node("issue-CASE-4-assignee");
    assert_eq!(avatar.label, "A");
    assert_eq!(avatar.description.as_deref(), Some("Ana Ruiz"));
    assert_eq!(ui.label("issue-CASE-4-age"), "2h");
    assert!(!ui.has("issue-CASE-2-epic"));
    assert_eq!(ui.label("issue-CASE-2-assignee"), copy::UNASSIGNED);
    assert_eq!(ui.node("issue-CASE-2-assignee").description, None);
}

#[gpui::test]
fn grouped_header_click_collapses_only_its_own_group(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let first = "group-in-progress-in-progress";
    let second = "group-to-do-to-do";
    let other = ui.rows_in(second);
    ui.click(first);
    assert_eq!(ui.label(first), "In progress, 3 issues, collapsed");
    none(ui.rows_in(first));
    assert_eq!(ui.rows_in(second), other);
    assert_eq!(ui.label(second), "To do, 4 issues, expanded");
    ui.click(first);
    assert_eq!(ui.label(first), "In progress, 3 issues, expanded");
    assert_eq!(ui.rows_in(first), ["CASE-2", "CASE-4", "CASE-8"]);
}

#[gpui::test]
fn grouped_show_done_is_off_and_disabled_while_the_skeleton_shows(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::ProjectStatuses);
    let mut ui = Ui::signed_in_with(cx, &fake);
    let switch = ui.node("issues-show-done");
    assert_eq!(switch.role, Role::Switch);
    assert_eq!(switch.label, copy::SHOW_DONE);
    assert!(!switch.selected);
    assert!(switch.disabled);
    held.release();
    ui.await_has("issue-CASE-2");
    assert!(!ui.node("issues-show-done").disabled);
    assert!(!ui.node("issues-show-done").selected);
}

#[gpui::test]
fn grouped_show_done_stays_disabled_on_the_error_until_try_again_succeeds(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_to_a_failed_list(cx);
    assert!(ui.node("issues-show-done").disabled);
    ui.click("issues-retry");
    assert!(!ui.node("issues-show-done").disabled);
}

#[gpui::test]
fn grouped_count_follows_show_done_and_the_project(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenario::with_done_issue(&fake, "CASE");
    scenario::with_no_open_issues_in(&fake, "OPS");
    let held = fake.hold(Call::ProjectStatuses);
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert!(!ui.has("issues-count"));
    held.release();
    ui.await_has("issues-count");
    assert_eq!(ui.label("issues-count"), "7 issues");
    ui.click("issues-show-done");
    assert_eq!(ui.label("issues-count"), "9 issues");
    ui.click("project-CASE1");
    assert_eq!(ui.label("issues-count"), "1 issue");
    ui.click("project-OPS");
    assert_eq!(ui.label("issues-count"), "0 issues");
}

#[gpui::test]
fn grouped_later_pages_merge_into_the_groups_with_a_loading_line(cx: &mut TestAppContext) {
    let fake = jira_with_open_issues("CASE", 250);
    let second = fake.hold_group_page(FakeGroup::InProgress, "CASE", 2);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.await_rows(100);
    assert_eq!(ui.label("issues-count-text"), copy::COUNTING);
    ui.scroll_to_end();
    assert_eq!(ui.label("progress-loading"), copy::LOADING_MORE_ISSUES);
    second.release();
    ui.await_rows(250);
    assert_eq!(ui.label("issues-count"), "250 issues");
    ui.scroll_to_end();
    assert!(!ui.has("progress-loading"));
    assert_eq!(ui.loaded_rows().len(), 250);
}

#[gpui::test]
fn grouped_empty_open_list_gives_way_to_the_to_do_empty_line_and_a_done_group_when_show_done_is_on(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    scenario::with_no_open_issues_in(&fake, "CASE1");
    scenario::with_done_issue(&fake, "CASE1");
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CASE1");
    assert_eq!(
        ui.label("issues-empty"),
        copy::no_open_issues_in("Case Portal")
    );
    assert!(!ui.node("issues-new").disabled);
    assert!(!ui.node("issues-show-done").disabled);
    ui.click("issues-show-done");
    assert!(!ui.has("issues-empty"));
    assert_eq!(
        ui.group_labels(),
        ["To do, 0 issues, expanded", "Done, 2 issues, expanded"]
    );
    assert_eq!(ui.label("todo-empty"), copy::NO_TO_DO_ISSUES);
    assert_eq!(ui.rows_in("group-done-done").len(), 2);
}

#[gpui::test]
fn grouped_keyboard_collapses_and_expands_a_focused_header(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let header = "group-in-progress-in-progress";
    ui.tab_to(header);
    ui.activate("enter");
    assert_eq!(ui.label(header), "In progress, 3 issues, collapsed");
    none(ui.rows_in(header));
    ui.activate("space");
    assert_eq!(ui.label(header), "In progress, 3 issues, expanded");
    assert_eq!(ui.rows_in(header), ["CASE-2", "CASE-4", "CASE-8"]);
    let nodes = ui.within("issues");
    let mut ids: Vec<&str> = nodes.iter().map(|node| node.id.as_str()).collect();
    ids.sort_unstable();
    let before = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), before);
    for node in nodes
        .iter()
        .filter(|node| node.id.starts_with("group-") || node.id.starts_with("issue-"))
    {
        assert!(!node.label.is_empty(), "{} has no label", node.id);
    }
}

#[gpui::test]
fn grouped_show_done_adds_the_done_group_with_its_own_loading_line(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold_group_page(FakeGroup::Done, "CASE", 1);
    let mut ui = Ui::signed_in_with(cx, &fake);
    let open = ui.rows();
    ui.click("issues-show-done");
    let switch = ui.node("issues-show-done");
    assert!(switch.pending);
    assert!(switch.selected);
    assert!(!switch.disabled);
    assert_eq!(switch.label, copy::SHOWING_DONE);
    assert_eq!(
        ui.groups(),
        [
            "group-in-progress-in-progress",
            "group-to-do-to-do",
            "group-done-done"
        ]
    );
    let loading = ui.node("done-loading");
    assert_eq!(loading.role, Role::Status);
    assert_eq!(loading.label, copy::LOADING_MORE_ISSUES);
    none(ui.rows_in("group-done-done"));
    assert_eq!(ui.rows(), open);
    assert!(!ui.has("issues-loading"));
    held.release();
    ui.settle();
    assert!(!ui.has("done-loading"));
    assert_eq!(ui.rows_in("group-done-done"), ["CASE-6"]);
    assert!(!ui.node("issues-show-done").pending);
}

#[gpui::test]
fn grouped_chevron_names_the_header_state_and_follows_a_toggle(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let header = "group-in-progress-in-progress";
    let chevron = format!("{header}-chevron");
    assert_eq!(ui.label(&chevron), "expanded");
    ui.click(header);
    assert_eq!(ui.label(&chevron), "collapsed");
    ui.click(header);
    assert_eq!(ui.label(&chevron), "expanded");
}

#[gpui::test]
fn grouped_row_shows_its_priority_and_issue_type_when_it_has_them(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenario::with_priorityless_issue(&fake, "CASE");
    let mut ui = Ui::signed_in_with(cx, &fake);
    let (priority, kind) = fake.with_world(|world| {
        let issue = world.issue("CASE-4").unwrap();
        (issue.priority.clone().unwrap(), issue.issue_type.clone())
    });
    assert_eq!(ui.label("issue-CASE-4-priority"), priority);
    assert_eq!(ui.label("issue-CASE-4-type"), kind);
    let bare = fake.with_world(|world| {
        world
            .issues
            .iter()
            .find(|issue| issue.summary == "Triage the inbox")
            .map(|issue| issue.key.clone())
            .unwrap()
    });
    assert!(!ui.has(&format!("issue-{bare}-priority")));
    assert!(ui.has(&format!("issue-{bare}-type")));
}
