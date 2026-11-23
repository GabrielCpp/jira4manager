#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use j4m_core::copy;
use j4m_core::snapshot::Category;
use j4m_core::test_support::jira_with_open_issues;
use jira_api::fake::world::MANAGER_ID;
use jira_api::fake::{Call, FakeJira, scenarios};
use support::{Ui, none};

mod support;

#[gpui::test]
fn grouped_header_shows_the_name_count_icon_and_expanded_state(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let header = ui.node("group-in-progress-in-progress");
    assert_eq!(header.role, Role::Button);
    assert_eq!(header.label, "In Progress, 2 issues, expanded");
    let icon = ui.node("group-in-progress-in-progress-icon");
    assert_eq!(icon.label, copy::category_label(Category::InProgress));
    assert_eq!(
        ui.label("group-to-do-to-do-icon"),
        copy::category_label(Category::ToDo)
    );
    assert_eq!(
        ui.rows_in("group-in-progress-in-progress"),
        ["CASE-2", "CASE-8"]
    );
}

#[gpui::test]
fn grouped_unlisted_status_sits_between_to_do_and_done(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::with_unlisted_status(&fake, "CASE", "Blocked");
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("issues-show-done");
    let groups = ui.groups();
    let blocked = groups.iter().position(|id| id.contains("blocked")).unwrap();
    let done = groups.iter().position(|id| id.ends_with("-done")).unwrap();
    let last_to_do = groups
        .iter()
        .rposition(|id| id.starts_with("group-to-do"))
        .unwrap();
    assert!(last_to_do < blocked && blocked < done, "{groups:?}");
    assert_eq!(
        ui.label(&format!("{}-icon", groups[blocked])),
        copy::category_label(Category::Unknown)
    );
}

#[gpui::test]
fn grouped_backlog_and_to_do_are_two_groups_of_one_category(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| {
        let _ = world.add_issue("CASE1", "Task", "Triage the portal inbox", "To Do", "Low");
    });
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CASE1");
    let labels = ui.group_labels();
    assert_eq!(
        labels,
        ["Backlog, 1 issue, expanded", "To Do, 1 issue, expanded"]
    );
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
    assert_eq!(ui.label("issue-CASE-4-label-0"), "alpha");
    assert_eq!(ui.label("issue-CASE-4-label-1"), "beta");
    assert!(!ui.has("issue-CASE-4-label-2"));
    let chip = ui.node("issue-CASE-4-epic");
    assert_eq!(chip.label, "Case intake overhaul");
    assert_eq!(chip.tooltip.as_deref(), Some(epic.as_str()));
    let avatar = ui.node("issue-CASE-4-assignee");
    assert_eq!(avatar.label, "A");
    assert_eq!(avatar.tooltip.as_deref(), Some("Ana Ruiz"));
    assert_eq!(ui.label("issue-CASE-4-age"), "2h");
    assert!(!ui.has("issue-CASE-2-epic"));
    assert_eq!(ui.label("issue-CASE-2-assignee"), copy::UNASSIGNED);
    assert_eq!(ui.node("issue-CASE-2-assignee").tooltip, None);
}

#[gpui::test]
fn grouped_header_click_collapses_only_its_own_group(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let first = "group-in-progress-in-progress";
    let second = "group-to-do-to-do";
    let other = ui.rows_in(second);
    ui.click(first);
    assert_eq!(ui.label(first), "In Progress, 2 issues, collapsed");
    none(ui.rows_in(first));
    assert_eq!(ui.rows_in(second), other);
    assert_eq!(ui.label(second), "To Do, 4 issues, expanded");
    ui.click(first);
    assert_eq!(ui.label(first), "In Progress, 2 issues, expanded");
    assert_eq!(ui.rows_in(first), ["CASE-2", "CASE-8"]);
}

#[gpui::test]
fn grouped_show_done_is_off_and_disabled_while_the_skeleton_shows(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::Search);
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
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::Search, 503);
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert!(ui.has("issues-error"));
    assert!(ui.node("issues-show-done").disabled);
    ui.click("issues-retry");
    assert!(!ui.node("issues-show-done").disabled);
}

#[gpui::test]
fn grouped_count_follows_show_done_and_the_project(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::with_done_issue(&fake, "CASE");
    scenarios::with_no_open_issues_in(&fake, "OPS");
    let held = fake.hold(Call::Search);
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
    let first = fake.hold(Call::Search);
    let mut ui = Ui::signed_in_with(cx, &fake);
    let third = fake.hold(Call::Search);
    first.release();
    ui.await_rows(100);
    let count_after_one = ui.label("issues-count");
    assert_eq!(count_after_one, "100 issues");
    assert_eq!(ui.label("issues-more"), copy::LOADING_MORE_ISSUES);
    third.release();
    ui.await_rows(250);
    assert_eq!(ui.label("issues-count"), "250 issues");
    assert!(!ui.has("issues-more"));
    let counted: usize = ui.groups().iter().map(|id| ui.rows_in(id).len()).sum();
    assert_eq!(counted, 250);
}

#[gpui::test]
fn grouped_empty_open_list_gives_way_to_a_done_group_when_show_done_is_on(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::with_no_open_issues_in(&fake, "CASE1");
    scenarios::with_done_issue(&fake, "CASE1");
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CASE1");
    assert_eq!(
        ui.label("issues-empty"),
        copy::no_open_issues_in("Case Portal")
    );
    assert!(ui.node("issues-new").disabled);
    assert!(!ui.node("issues-show-done").disabled);
    ui.click("issues-show-done");
    assert!(!ui.has("issues-empty"));
    assert_eq!(ui.group_labels(), ["Done, 2 issues, expanded"]);
}

#[gpui::test]
fn grouped_keyboard_collapses_and_expands_a_focused_header(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let header = "group-in-progress-in-review";
    ui.tab_to(header);
    ui.activate("enter");
    assert_eq!(ui.label(header), "In Review, 1 issue, collapsed");
    none(ui.rows_in(header));
    ui.activate("space");
    assert_eq!(ui.label(header), "In Review, 1 issue, expanded");
    assert_eq!(ui.rows_in(header), ["CASE-4"]);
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

const DONE_JQL: &str = "project = CASE AND issuetype in (10100, 10101, 10102) AND statusCategory = Done AND updated >= -30d ORDER BY priority DESC, updated DESC";

#[gpui::test]
fn grouped_show_done_switch_is_pending_until_the_done_read_answers(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold_where(Call::Search, DONE_JQL);
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert!(!ui.node("issues-show-done").pending);
    ui.click_without_settling("issues-show-done");
    ui.settle();
    let switch = ui.node("issues-show-done");
    assert!(switch.pending);
    assert!(!switch.selected);
    assert!(!switch.disabled);
    held.release();
    ui.settle();
    let switch = ui.node("issues-show-done");
    assert!(!switch.pending);
    assert!(switch.selected);
}

#[gpui::test]
fn grouped_chevron_names_the_header_state_and_follows_a_toggle(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let header = "group-in-progress-in-review";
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
    scenarios::with_priorityless_issue(&fake, "CASE");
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
