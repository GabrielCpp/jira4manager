#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use j4m_core::snapshot::ViewKind;
use j4m_core::{Intent, PAUSE, copy};
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;
use jira_api::world::MANAGER_NAME;
use support::large::{LARGE, far, opened};
use support::{Ui, open_as, open_pill_in, picker, pill_id, value_nodes};

mod support;

const TODO_HEADER: &str = "group-to-do-to-do";

fn picked() -> FakeJira {
    let fake = far();
    scenario::large_picks(&fake, LARGE);
    fake
}

fn value_id(ui: &mut Ui<'_>, slug: &str, text: &str) -> String {
    value_nodes(ui, slug)
        .into_iter()
        .find(|node| node.label == text || node.label.starts_with(&format!("{text}, ")))
        .unwrap_or_else(|| panic!("expected a {slug} value named {text}"))
        .id
}

fn to_do_dimmed(ui: &mut Ui<'_>) -> bool {
    ui.node(TODO_HEADER).pending
}

#[gpui::test]
fn a_pick_by_keyboard_keeps_the_list_open_and_the_focus_while_the_group_dims(
    cx: &mut TestAppContext,
) {
    let fake = picked();
    let mut ui = opened(cx, &fake);
    let name_before = ui.node(&pill_id("assignee")).label;

    ui.tab_to(&pill_id("assignee"));
    ui.activate("enter");
    assert_eq!(ui.node(&pill_id("assignee")).expanded, Some(true));
    let manager = value_id(&mut ui, "assignee", MANAGER_NAME);
    ui.tab_to(&manager);
    let held = fake.hold(Call::SearchToDo);
    ui.activate("space");

    assert_eq!(ui.focused_id().as_deref(), Some(manager.as_str()));
    assert!(ui.has("issues-pill-assignee-list"));
    assert!(to_do_dimmed(&mut ui));
    assert_eq!(ui.label("issues-count"), copy::FILTERING);
    assert_eq!(ui.node("issues-count").role, Role::Status);
    assert_ne!(ui.node(&pill_id("assignee")).label, name_before);
    assert!(
        ui.node(&pill_id("assignee"))
            .label
            .contains(MANAGER_NAME.split(' ').next().unwrap())
    );

    ui.advance(PAUSE);
    held.release();
    ui.settle();
    assert!(!to_do_dimmed(&mut ui));
    assert_ne!(ui.label("issues-count"), copy::FILTERING);
    assert_eq!(ui.focused_id().as_deref(), Some(manager.as_str()));
    assert!(ui.has("issues-pill-assignee-list"));

    ui.activate("enter");
    assert!(to_do_dimmed(&mut ui));
    assert_eq!(ui.focused_id().as_deref(), Some(manager.as_str()));

    ui.press("escape");
    assert!(!ui.has("issues-pill-assignee-list"));
    assert_eq!(
        ui.focused_id().as_deref(),
        Some(pill_id("assignee").as_str())
    );
}

#[gpui::test]
fn a_picker_opened_as_an_older_snapshot_lands_still_takes_the_focus(cx: &mut TestAppContext) {
    let fake = picked();
    let mut ui = opened(cx, &fake);

    ui.click_then_draw_an_older_snapshot(&pill_id("priority"));

    assert_eq!(
        ui.focused_id().as_deref(),
        Some("issues-pill-priority-search")
    );
    ui.press("escape");
    assert!(!ui.has("issues-pill-priority-list"));
}

#[gpui::test]
fn a_picker_closed_before_it_is_drawn_leaves_the_create_list_closing_as_focus_leaves(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    let pill = pill_id("priority");
    for view_left in [false, true] {
        ui.click_without_a_draw(&pill);
        if view_left {
            for view in [ViewKind::Epics, ViewKind::Issues] {
                ui.before_a_draw(|rig| rig.handle.send(Intent::ShowView { view }));
            }
        } else {
            ui.click_without_a_draw(&pill);
            assert!(ui.before_a_draw(|_| {}) >= 2);
        }
        assert!(!ui.has("issues-pill-priority-list"));
        open_as(&mut ui, "Story");
        let priority = picker(&mut ui, "Priority");
        ui.click(&priority);
        assert!(ui.has("create-list-search"));

        ui.focus_node("create-summary");

        assert!(!ui.has("create-list-search"), "view left {view_left}");
        ui.press("escape");
        assert!(!ui.has("create-dialog"));
    }
}

#[gpui::test]
fn every_pill_and_clear_filters_stay_reachable_by_tab_while_a_pick_dims_the_groups(
    cx: &mut TestAppContext,
) {
    let fake = picked();
    let mut ui = opened(cx, &fake);
    open_pill_in(&mut ui, "issues", "assignee");
    let manager = value_id(&mut ui, "assignee", MANAGER_NAME);
    let held = fake.hold(Call::SearchToDo);
    ui.click(&manager);
    assert!(to_do_dimmed(&mut ui));

    for slug in ["epic", "label", "assignee", "priority", "status"] {
        ui.tab_to(&pill_id(slug));
        assert_eq!(ui.node(&pill_id(slug)).role, Role::Button, "{slug}");
    }
    ui.tab_to("issues-clear-filters");
    held.release();
    ui.settle();
}

#[gpui::test]
fn the_count_tooltip_lists_the_picks_of_each_filtered_group_with_the_approximate_note(
    cx: &mut TestAppContext,
) {
    let fake = picked();
    let mut ui = opened(cx, &fake);
    open_pill_in(&mut ui, "issues", "assignee");
    let manager = value_id(&mut ui, "assignee", MANAGER_NAME);
    ui.click(&manager);
    ui.advance(PAUSE);
    ui.settle();

    ui.tab_to("issues-count");

    let jql = ui.label("issues-count-jql");
    assert!(jql.contains("assignee in ("), "{jql}");
    assert!(jql.contains("statusCategory = \"To Do\""), "{jql}");
    assert_eq!(
        ui.label("issues-count-jql-note"),
        copy::JIRA_COUNT_APPROXIMATE
    );
}
